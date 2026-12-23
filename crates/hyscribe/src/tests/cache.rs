// SPDX-License-Identifier: AGPL-3.0-or-later

//! The object cache across processes (ADR 0026): a write committed by
//! another HyScribe process of the installation shows once it replaced the
//! stamp file, and `hyscribe cache flush` shows a write made by SQL.

use super::*;

/// `publish_future_post` for post 1, due long ago, as `wp_schedule_single_event()`
/// stores it; the key is `md5( serialize( array( 1 ) ) )`.
const CRON: &str = "a:2:{i:1000000000;a:1:{s:19:\"publish_future_post\";a:1:{\
    s:32:\"d4745e82aecb406b29b31e88c9ff0e4a\";a:2:{s:8:\"schedule\";b:0;\
    s:4:\"args\";a:1:{i:0;i:1;}}}}s:7:\"version\";i:2;}";

/// Whether the home page is titled `name`.
fn named(port: u16, name: &str) -> bool {
    let home = http_get(port, "/");
    assert!(home.starts_with("HTTP/1.1 200"), "{home}");
    home.contains(&format!("<title>{name}"))
}

/// The site title changed by SQL, as an operator would, unseen by HyScribe.
fn blogname(name: &str) {
    saves_scalar(&format!(
        "UPDATE wp_options SET option_value = '{name}' WHERE option_name = 'blogname'"
    ));
}

#[test]
fn another_process_s_write_shows_once_the_stamp_changes() {
    let _saves = SAVES.lock().unwrap_or_else(|e| e.into_inner());
    saves_with(&[
        "UPDATE wp_posts SET post_status = 'future' WHERE ID = 1".into(),
        format!("UPDATE wp_options SET option_value = '{CRON}' WHERE option_name = 'cron'"),
    ]);
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    let mut env = site_env(home);
    for (key, value) in [
        ("MODE", "primary"),
        ("DB_NAME", "wordpress_saves"),
        ("DISABLE_WP_CRON", "true"),
        ("OBJECT_CACHE", "on"),
        ("OBJECT_CACHE_TTL", "86400"),
    ] {
        env.insert(key.into(), value.into());
    }
    let run = |args: &[&str]| run_as(args, env.clone(), home, USER, child_server());
    let started = run(&["service", "start"]);
    let _stop = Stopping(home);
    assert_eq!(started.code, 0, "{}", started.err);
    logged(home, "listening on");
    let port = site_port(home);
    let post = "/?p=1";
    for _ in 0..2 {
        assert!(!http_get(port, post).starts_with("HTTP/1.1 200"));
        assert!(named(port, "HyScribe Default Install"));
    }

    blogname("By SQL");
    assert!(named(port, "HyScribe Default Install"));
    child_run("cron run", &env, home);
    assert!(home.join("cache/object-cache.stamp").exists());
    let published = http_get(port, post);
    assert!(published.starts_with("HTTP/1.1 200"), "{published}");
    assert!(published.contains("Hello world!"), "{published}");
    assert!(named(port, "By SQL"));

    blogname("Flushed");
    assert!(named(port, "By SQL"));
    child_run("cache flush", &env, home);
    assert!(named(port, "Flushed"));
    assert_eq!(run(&["service", "stop"]).code, 0);
}

/// A command run in a process of its own, `hyscribe cron run` or `cache
/// flush`, replaces the stamp file, which an extension's `init` that read its
/// own tables is loaded again by, and which is written and looked at with the
/// object cache off as well.
#[test]
fn a_command_of_another_process_counts_as_a_write_with_the_cache_off() {
    let _saves = SAVES.lock().unwrap_or_else(|e| e.into_inner());
    let _cache = lock_cache();
    saves_with(&[
        "UPDATE wp_posts SET post_status = 'future' WHERE ID = 1".into(),
        format!("UPDATE wp_options SET option_value = '{CRON}' WHERE option_name = 'cron'"),
    ]);
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    let mut env = site_env(home);
    for (key, value) in [
        ("MODE", "primary"),
        ("DB_NAME", "wordpress_saves"),
        ("DISABLE_WP_CRON", "true"),
        ("OBJECT_CACHE", "off"),
    ] {
        env.insert(key.into(), value.into());
    }
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let database = hyscribe_config::Database {
        name: "wordpress_saves".into(),
        ..hyscribe_testkit::fixture_database()
    };
    let db = runtime
        .block_on(hyscribe_db::Db::connect(&database))
        .unwrap();
    db.configure_cache(Some(hyscribe_db::cache::Settings {
        on: false,
        bytes: 1 << 20,
        ttl: std::time::Duration::from_secs(60),
        stamp: Some(home.join("cache/object-cache.stamp")),
        clock: std::time::Instant::now,
        wall: std::time::SystemTime::now,
        track_commits: false,
    }));
    let before = db.outside_writes();
    assert_eq!(db.outside_writes(), before);
    child_run("cron run", &env, home);
    assert_eq!(db.outside_writes(), before + 1);
    child_run("cache flush", &env, home);
    assert_eq!(db.outside_writes(), before + 2);
    db.configure_cache(None);
}
