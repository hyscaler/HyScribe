// SPDX-License-Identifier: AGPL-3.0-or-later

//! Runs over `wordpress_saves`, whose default install has two of
//! HyScribe's events due and PHP's own lock from its last run.

use super::*;
use crate::tests::{SAVES, lock_cache, saves_with};

/// The lock PHP left in the fixture, as a time.
const PHP_LOCK: f64 = 1_793_088_495.516_314;

fn primary(extra: &[(&str, &str)]) -> Config {
    let db = hyscribe_testkit::fixture_database();
    let port = db.port.to_string();
    let mut values: std::collections::HashMap<String, String> = [
        ("DB_HOST", db.host.as_str()),
        ("DB_PORT", &port),
        ("DB_NAME", "wordpress_saves"),
        ("DB_USER", &db.user),
        ("DB_PASSWORD", db.password.expose()),
        ("MODE", "primary"),
    ]
    .iter()
    .map(|(k, v)| (k.to_string(), v.to_string()))
    .collect();
    values.extend(extra.iter().map(|(k, v)| (k.to_string(), v.to_string())));
    hyscribe_config::from_map(&values).unwrap()
}

/// The messages `pre_wp_mail` saw, who and what, as a relay would.
#[derive(Default)]
struct Relay(std::sync::Mutex<Vec<(String, String)>>);

impl hyscribe_mail::Hooks for Relay {
    fn pre_wp_mail(&self, atts: &hyscribe_mail::Mail) -> Option<bool> {
        let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
        let seen = (text(&atts.to), text(&atts.subject));
        self.0.lock().unwrap().push(seen);
        Some(true)
    }
}

/// The service's site over the default install.
fn served(config: &Config, home: &Path) -> Arc<hyscribe_http::Site> {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    Arc::new(runtime.block_on(site(config, home)).unwrap())
}

/// A mailer that sends nothing and the relay that records what it was given.
fn relay() -> (Arc<hyscribe_mail::Mailer>, Arc<Relay>) {
    let mail = hyscribe_config::Mail {
        smtp: None,
        from: None,
    };
    let relay = Arc::new(Relay::default());
    let (mailer, _) = hyscribe_mail::Mailer::new(&mail, b"http://127.0.0.1:8081", relay.clone());
    (Arc::new(mailer), relay)
}

#[test]
fn the_configuration_decides_whether_cron_runs() {
    let home = Path::new("/srv/hyscribe");
    let (lines, plain) = settings(&primary(&[]), home);
    assert_eq!(lines, [] as [String; 0]);
    let plain = plain.unwrap();
    assert_eq!(plain.uploads, home.join("uploads"));
    assert_eq!(plain.constants, hyscribe_config::Constants::default());
    assert_eq!(plain.home_url, None);
    let overridden = primary(&[("WP_HOME", "https://staging.example")]);
    let configured = settings(&overridden, home).1.unwrap();
    assert_eq!(
        configured.home_url.as_deref(),
        Some("https://staging.example")
    );
    // An object cache beside an existing site's uploads.
    let site = tempfile::tempdir().unwrap();
    let uploads = site.path().join("uploads");
    let config = primary(&[("UPLOADS_DIR", uploads.to_str().unwrap())]);
    assert_eq!(settings(&config, home).1.unwrap().uploads, uploads);
    std::fs::write(site.path().join("object-cache.php"), "<?php").unwrap();
    let cache = format!(
        "cron: off, since {}/object-cache.php is a persistent object cache that keeps \
         PHP's cron lock out of the database",
        site.path().display()
    );
    assert_eq!(settings_of(&config).1, Err(cache));
    let (lines, got) = settings_of(&primary(&[("ALTERNATE_WP_CRON", "true")]));
    let ignored = "cron: ALTERNATE_WP_CRON is ignored; HyScribe makes no loopback request";
    assert_eq!((lines, got.is_ok()), (vec![ignored.to_string()], true));
    // The service's task also stops for DISABLE_WP_CRON, which `cron run` ignores.
    let disabled = primary(&[("DISABLE_WP_CRON", "true")]);
    assert!(settings(&disabled, home).1.is_ok());
    let _saves = SAVES
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    saves_with(&[]);
    let site = served(&primary(&[]), home);
    let (lines, task) = service(&disabled, home, &site);
    let line = "cron: DISABLE_WP_CRON is set; run ./hyscribe cron run from the system's cron";
    assert_eq!((lines, task.is_none()), (vec![line.to_string()], true));
    let shadow = primary(&[("MODE", "shadow"), ("DISABLE_WP_CRON", "true")]);
    let (lines, task) = service(&shadow, home, &site);
    assert_eq!(lines, [SHADOW]);
    assert!(task.is_none());
    let task = service(&primary(&[]), home, &site).1.unwrap();
    assert!(task.mailer.is_some() && task.site.is_some());
}

/// [`settings`] with the settings left out.
fn settings_of(config: &Config) -> (Vec<String>, Result<(), String>) {
    let (lines, settings) = settings(config, Path::new("/"));
    (lines, settings.map(drop))
}

/// Runs `test` with a writer over `wordpress_saves` after `sql`.
fn with_saves(sql: &[&str], test: impl AsyncFnOnce(&Writer, &Settings)) {
    with_saves_in(Path::new("/nonexistent"), sql, test);
}

/// [`with_saves`] for an installation in `home`.
fn with_saves_in(home: &Path, sql: &[&str], test: impl AsyncFnOnce(&Writer, &Settings)) {
    // Its commits follow the process-wide cache settings.
    let _cache = lock_cache();
    saves_with(
        &sql.iter()
            .map(std::string::ToString::to_string)
            .collect::<Vec<_>>(),
    );
    // As `cron run` and the service, whose extension events need it.
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();
    let config = primary(&[]);
    let settings = settings(&config, home).1.unwrap();
    runtime.block_on(async {
        let writer = Writer::open(&config.database, Mode::Primary).await;
        test(&writer.unwrap().unwrap(), &settings).await;
    });
}

/// The log of one run at `time`.
async fn logged(writer: &Writer, settings: &Settings, time: f64) -> String {
    let mut out = Vec::new();
    once(writer, settings, &|| time, &mut out).await;
    String::from_utf8(out).unwrap()
}

/// `cron run` is another process to a service: it replaces the stamp, and
/// the service's next read of what it wrote misses and shows it.
#[test]
fn a_cron_run_replaces_the_stamp_and_a_service_then_misses() {
    let _saves = SAVES
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let _cache = lock_cache();
    saves_with(&[]);
    let home = tempfile::tempdir().unwrap();
    let config = primary(&[]);
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let db = runtime.block_on(hyscribe_db::Db::connect(&config.database));
    let db = db.unwrap();
    // A command that serves nothing keeps no answers, whatever `.env` says.
    crate::object_cache(&config, home.path(), false);
    assert!(!db.cache_stats().on);
    crate::object_cache(&config, home.path(), true);
    assert!(db.cache_stats().on);
    let cron = async || db.option("cron").await.unwrap();
    let before = runtime.block_on(hyscribe_testkit::cache::cached(&db, &cron));
    let stamp = home.path().join("cache/object-cache.stamp");
    assert!(!stamp.exists());
    let misses = db.cache_stats().misses;
    run(&config, home.path(), &mut Vec::new()).unwrap();
    assert!(stamp.exists());
    assert_ne!(runtime.block_on(cron()), before);
    assert!(db.cache_stats().misses > misses);
    hyscribe_db::cache::configure(hyscribe_db::cache::Settings::environment());
}

/// A command that keeps no answers itself marks each commit for the
/// service first: with the rows or the pages cached, one it cannot mark is
/// not sent, and with neither it needs no mark.
#[test]
fn a_command_writes_nothing_it_cannot_mark_for_the_service() {
    let _saves = SAVES
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let _cache = lock_cache();
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let home = tempfile::tempdir().unwrap();
    std::fs::write(home.path().join("cache"), "no folder").unwrap();
    for (rows, pages) in [("on", "off"), ("off", "on"), ("off", "off")] {
        saves_with(&[]);
        let config = primary(&[("OBJECT_CACHE", rows), ("PAGE_CACHE", pages)]);
        crate::object_cache(&config, home.path(), false);
        let db = runtime.block_on(hyscribe_db::Db::connect(&config.database));
        let db = db.unwrap();
        let before = runtime.block_on(db.option("cron")).unwrap();
        run(&config, home.path(), &mut Vec::new()).unwrap();
        let after = runtime.block_on(db.option("cron")).unwrap();
        let cached = (rows, pages) != ("off", "off");
        assert_eq!(before == after, cached, "{rows} {pages}");
    }
}

#[test]
fn each_run_is_logged() {
    let _saves = SAVES
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    with_saves(&[], async |writer, settings| {
        // Before any event is due, nothing; PHP's lock held, a wait.
        assert_eq!(logged(writer, settings, 1_000.0).await, "");
        let locked = logged(writer, settings, PHP_LOCK + 1.0).await;
        assert_eq!(locked, "cron: another process holds the lock; waiting\n");
        let ran = logged(writer, settings, PHP_LOCK + 61.0).await;
        assert_eq!(
            ran,
            "cron: wp_privacy_delete_old_export_files ran\n\
             cron: wp_privacy_personal_data_cleanup_requests ran\n"
        );
    });
    // A job HyScribe does not port, and a lock another process takes.
    let failing = [
        "UPDATE wp_posts SET post_type = 'product', post_status = 'future' WHERE ID = 1",
        "DELETE FROM wp_options WHERE option_name = '_transient_doing_cron'",
        "INSERT INTO wp_options (option_name, option_value, autoload) \
         VALUES ('_transient_timeout_doing_cron', '1', 'off')",
    ];
    with_saves(&failing, async |writer, settings| {
        let mut write = writer.begin().await.unwrap();
        let none = hyscribe_phpser::Value::Array(Vec::new());
        let post = hyscribe_phpser::Value::Array(vec![(
            hyscribe_phpser::Key::Int(0),
            hyscribe_phpser::Value::Int(1),
        )]);
        let schedule = hyscribe_write::cron::wp_schedule_event;
        let first = 1_793_088_000;
        schedule(&mut write, first, "weekly", "publish_future_post", &post)
            .await
            .unwrap();
        let hook = "delete_expired_transients";
        schedule(&mut write, first + 1, "daily", hook, &none)
            .await
            .unwrap();
        write.commit().await.unwrap();
        let log = logged(writer, settings, PHP_LOCK + 61.0).await;
        assert!(
            log.starts_with(
                "cron: publish_future_post failed and is tried again in the next run; its events stay: \
                 Unported(\"a post type no active extension registers\")\n\
                 cron: delete_expired_transients ran\n\
                 cron: another process took the lock; stopped\n"
            ),
            "{log}"
        );
    });
    let broken = ["UPDATE wp_options SET option_value = 'x' WHERE option_name = 'db_version'"];
    with_saves(&broken, async |writer, settings| {
        let log = logged(writer, settings, PHP_LOCK + 61.0).await;
        assert!(
            log.starts_with("cron: stopped by a database error: Db("),
            "{log}"
        );
    });
}

/// Extensions are read from the active plugins option: where it cannot be
/// read none are had, and the run reports the database error.
#[test]
fn a_run_without_the_options_table_has_no_extensions() {
    let _saves = SAVES
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let gone = ["RENAME TABLE wp_options TO wp_options_gone"];
    with_saves(&gone, async |writer, settings| {
        assert!(active(writer.begin().await, settings).await.is_none());
        let log = logged(writer, settings, PHP_LOCK + 61.0).await;
        assert!(
            log.starts_with("cron: stopped by a database error: Db("),
            "{log}"
        );
    });
}

/// A begun action whose reads fail gives the run no extensions.
#[test]
fn extensions_are_none_where_the_active_plugins_cannot_be_read() {
    let _saves = SAVES
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    with_saves(&[], async |writer, settings| {
        for budget in 0..2 {
            let mut write = writer.begin().await.unwrap();
            write.fail_after(budget);
            assert!(active(Ok(write), settings).await.is_none(), "{budget}");
        }
        assert!(active(writer.begin().await, settings).await.is_some());
    });
}

#[test]
fn the_task_runs_until_it_is_stopped() {
    let _saves = SAVES
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    with_saves(&[], async |writer, settings| {
        let stop = tokio::sync::Notify::new();
        let mut out = Vec::new();
        let stopping = async {
            tokio::time::sleep(Duration::from_millis(500)).await;
            stop.notify_one();
        };
        let period = Duration::from_millis(10);
        tokio::join!(task(writer, settings, (period, &stop), &mut out), stopping);
        let out = String::from_utf8(out).unwrap();
        assert!(
            out.starts_with("cron: wp_privacy_delete_old_export_files ran\n"),
            "{out}"
        );
    });
}

/// A hook whose job fails is run again by the next run, as PHP's
/// `wp-cron.php` does; only the run it failed in leaves it.
#[test]
fn a_hook_that_failed_runs_again_in_a_later_run() {
    let _saves = SAVES
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let failing = [
        "UPDATE wp_posts SET post_type = 'product', post_status = 'future' WHERE ID = 1",
        "DELETE FROM wp_options WHERE option_name = '_transient_doing_cron'",
    ];
    with_saves(&failing, async |writer, settings| {
        let mut write = writer.begin().await.unwrap();
        let post = hyscribe_phpser::Value::Array(vec![(
            hyscribe_phpser::Key::Int(0),
            hyscribe_phpser::Value::Int(1),
        )]);
        let schedule = hyscribe_write::cron::wp_schedule_event;
        schedule(
            &mut write,
            1_793_088_000,
            "weekly",
            "publish_future_post",
            &post,
        )
        .await
        .unwrap();
        write.commit().await.unwrap();
        let stop = tokio::sync::Notify::new();
        let mut out = Vec::new();
        let stopping = async {
            tokio::time::sleep(Duration::from_millis(1_000)).await;
            stop.notify_one();
        };
        let period = Duration::from_millis(10);
        tokio::join!(task(writer, settings, (period, &stop), &mut out), stopping);
        let out = String::from_utf8(out).unwrap();
        let failures = out.matches("cron: publish_future_post failed").count();
        assert!(failures >= 2, "{failures} in {out}");
    });
}

/// A run fires the due events of an active, approved extension's hooks.
#[test]
fn a_run_fires_the_active_extensions_events() {
    let _saves = SAVES
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let home = tempfile::tempdir().unwrap();
    let folder = home.path().join("plugins/hyscribe-test");
    std::fs::create_dir_all(&folder).unwrap();
    let manifest = include_bytes!("../../../hyscribe-ext/guest/hyscribe.ext.toml");
    std::fs::write(folder.join("hyscribe.ext.toml"), manifest).unwrap();
    std::fs::write(
        folder.join("extension.wasm"),
        crate::tests::guest::component(),
    )
    .unwrap();
    let file = "hyscribe-test/hyscribe-test.php";
    let found = hyscribe_ext::installed::find(&home.path().join("plugins"), file).unwrap();
    crate::tests::approve_every(&found);
    let active = [
        "UPDATE wp_options SET option_value = 'a:1:{i:0;s:31:\"hyscribe-test/hyscribe-test.php\";}' \
         WHERE option_name = 'active_plugins'",
    ];
    with_saves_in(home.path(), &active, async |writer, settings| {
        let mut write = writer.begin().await.unwrap();
        let none = hyscribe_phpser::Value::Array(Vec::new());
        let at = (1_793_088_000, 1_793_088_000);
        hyscribe_write::cron::wp_schedule_single_event(&mut write, at, "ext_event", &none)
            .await
            .unwrap();
        write.commit().await.unwrap();
        let log = logged(writer, settings, PHP_LOCK + 61.0).await;
        assert!(log.contains("cron: ext_event ran\n"), "{log}");
        let mut write = writer.begin().await.unwrap();
        let ran = write.option_value("ext_ran").await.unwrap();
        assert_eq!(ran.as_deref(), Some(&b"none"[..]));
    });
}

/// The core jobs reach the posts of the types the active extensions
/// register: a scheduled one is published, old ones in the trash and old
/// auto-drafts deleted. One of a type nobody registers stays, and stops
/// neither the job nor the other events.
#[test]
fn the_jobs_reach_an_extension_s_posts() {
    let _saves = SAVES
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let home = tempfile::tempdir().unwrap();
    let folder = home.path().join("plugins/hyscribe-test");
    std::fs::create_dir_all(&folder).unwrap();
    let manifest = include_bytes!("../../../hyscribe-ext/guest/hyscribe.ext.toml");
    std::fs::write(folder.join("hyscribe.ext.toml"), manifest).unwrap();
    std::fs::write(
        folder.join("extension.wasm"),
        crate::tests::guest::component(),
    )
    .unwrap();
    let file = "hyscribe-test/hyscribe-test.php";
    let found = hyscribe_ext::installed::find(&home.path().join("plugins"), file).unwrap();
    crate::tests::approve_every(&found);
    let post = |(id, status, kind): (u64, &str, &str)| {
        format!(
            "INSERT INTO wp_posts (ID, post_author, post_date, post_date_gmt, post_content, \
             post_title, post_excerpt, post_status, post_name, to_ping, pinged, post_modified, \
             post_modified_gmt, post_content_filtered, post_type) VALUES ({id}, 1, \
             '2020-01-01 00:00:00', '2020-01-01 00:00:00', '', 'Kept {id}', '', '{status}', \
             'kept-{id}', '', '', '2020-01-01 00:00:00', '2020-01-01 00:00:00', '', '{kind}')"
        )
    };
    let posts = [
        (9001, "future", "nobody"),
        (9002, "future", "ext_ticket"),
        (9003, "trash", "nobody"),
        (9004, "trash", "ext_ticket"),
        (9005, "auto-draft", "nobody"),
        (9006, "auto-draft", "ext_ticket"),
    ];
    let mut sql: Vec<String> = posts.map(post).into();
    sql.extend(
        [
            "UPDATE wp_options SET option_value = 'a:1:{i:0;s:31:\"hyscribe-test/hyscribe-test.php\";}' \
             WHERE option_name = 'active_plugins'",
            "INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('ext_screens', '1', 'on')",
            "INSERT INTO wp_postmeta (post_id, meta_key, meta_value) VALUES \
             (9003, '_wp_trash_meta_time', '1000000000'), (9004, '_wp_trash_meta_time', '1000000000')",
        ]
        .map(String::from),
    );
    let sql: Vec<&str> = sql.iter().map(String::as_str).collect();
    with_saves_in(home.path(), &sql, async |writer, settings| {
        let mut write = writer.begin().await.unwrap();
        let first = 1_793_088_000;
        for id in [9001, 9002] {
            let id = (
                hyscribe_phpser::Key::Int(0),
                hyscribe_phpser::Value::Int(id),
            );
            let id = hyscribe_phpser::Value::Array(vec![id]);
            let schedule = hyscribe_write::cron::wp_schedule_single_event;
            schedule(&mut write, (first, first), "publish_future_post", &id)
                .await
                .unwrap();
        }
        let none = hyscribe_phpser::Value::Array(Vec::new());
        for hook in ["wp_scheduled_delete", "wp_scheduled_auto_draft_delete"] {
            let schedule = hyscribe_write::cron::wp_schedule_event;
            schedule(&mut write, first, "daily", hook, &none)
                .await
                .unwrap();
        }
        write.commit().await.unwrap();
        let log = logged(writer, settings, PHP_LOCK + 61.0).await;
        for ran in [
            "cron: publish_future_post failed",
            "cron: publish_future_post ran\n",
            "cron: wp_scheduled_delete ran\n",
            "cron: wp_scheduled_auto_draft_delete ran\n",
        ] {
            assert_eq!(log.matches(ran).count(), 1, "{ran}: {log}");
        }
        let mut write = writer.begin().await.unwrap();
        let mut left = Vec::new();
        for (id, ..) in posts {
            left.push(write.post(id).await.unwrap().map(|post| post.status));
        }
        let left: Vec<_> = left.iter().map(Option::as_deref).collect();
        assert_eq!(
            left,
            [
                Some("future"),
                Some("publish"),
                Some("trash"),
                None,
                Some("auto-draft"),
                None
            ]
        );
    });
}

/// An extension's event mails through the cron's transport: its mail is
/// sent when its callback has run, and the cron of `hyscribe cron run`,
/// which has no site, makes its own.
#[test]
fn an_extension_s_event_mails_through_the_cron_s_transport() {
    let _saves = SAVES
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let home = tempfile::tempdir().unwrap();
    let folder = home.path().join("plugins/hyscribe-test");
    std::fs::create_dir_all(&folder).unwrap();
    let manifest = include_bytes!("../../../hyscribe-ext/guest/hyscribe.ext.toml");
    std::fs::write(folder.join("hyscribe.ext.toml"), manifest).unwrap();
    std::fs::write(
        folder.join("extension.wasm"),
        crate::tests::guest::component(),
    )
    .unwrap();
    let file = "hyscribe-test/hyscribe-test.php";
    let found = hyscribe_ext::installed::find(&home.path().join("plugins"), file).unwrap();
    crate::tests::approve_every(&found);
    let sql = [
        "UPDATE wp_options SET option_value = 'a:1:{i:0;s:31:\"hyscribe-test/hyscribe-test.php\";}' \
         WHERE option_name = 'active_plugins'",
        "INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('ext_hooks', 'mail', 'yes')",
    ];
    saves_with(&sql.map(String::from));
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();
    let config = primary(&[]);
    let mut settings = settings(&config, home.path()).1.unwrap();
    let (mailer, relay) = relay();
    settings.mailer = Some(mailer);
    runtime.block_on(async {
        let writer = Writer::open(&config.database, Mode::Primary).await;
        let writer = writer.unwrap().unwrap();
        let mut write = writer.begin().await.unwrap();
        let none = hyscribe_phpser::Value::Array(Vec::new());
        let at = (1_793_088_000, 1_793_088_000);
        hyscribe_write::cron::wp_schedule_single_event(&mut write, at, "ext_event", &none)
            .await
            .unwrap();
        write.commit().await.unwrap();
        let log = logged(&writer, &settings, PHP_LOCK + 61.0).await;
        assert!(log.contains("cron: ext_event ran\n"), "{log}");
        let mut seen = relay.0.lock().unwrap().clone();
        seen.sort();
        let sent = |n: usize| (format!("n{n}@example.test"), format!("Event {n}"));
        assert_eq!(seen, [sent(0), sent(1)]);
    });
}

/// A bucket's configuration over the database of `primary`.
fn in_a_bucket(endpoint: Option<&str>) -> Config {
    let mut config = primary(&[
        ("STORAGE", "s3"),
        ("STORAGE_BUCKET", "cron-bucket"),
        ("STORAGE_REGION", "us-east-1"),
        ("STORAGE_ACCESS_KEY_ID", "id"),
        ("STORAGE_SECRET_ACCESS_KEY", "secret"),
    ]);
    if let (Some(endpoint), hyscribe_config::storage::Storage::S3(bucket)) =
        (endpoint, &mut config.storage)
    {
        bucket.endpoint = Some(endpoint.into());
    }
    config
}

/// The jobs reach the site's uploads store, which a bucket makes as well as
/// the folder; one that cannot be made is reported as the run's error.
#[test]
fn the_jobs_get_the_uploads_store_the_site_has() {
    let home = Path::new("/srv/hyscribe");
    assert!(settings(&in_a_bucket(None), home).1.is_ok());
    hyscribe_storage::minio::with_minio(|| {
        let refused = settings(&in_a_bucket(Some("http://8.8.8.8")), home).1;
        assert_eq!(
            refused.err().as_deref(),
            Some("cron: STORAGE_ENDPOINT cannot be used")
        );
    });
}

/// `cron run` stops before the first event when the site its extensions
/// read cannot be had: no database, no options or no uploads store.
#[test]
fn a_run_without_its_site_stops_before_the_first_event() {
    let _saves = SAVES
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let _cache = lock_cache();
    let home = Path::new("/nonexistent");
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let told = |config: &Config| runtime.block_on(site(config, home)).err().unwrap();
    let down = told(&primary(&[("DB_PORT", "1")]));
    assert!(
        down.starts_with("cannot connect to the database: "),
        "{down}"
    );
    saves_with(&["DROP TABLE wp_options".to_string()]);
    let mut out = Vec::new();
    let ran = run(&primary(&[]), home, &mut out).unwrap_err();
    assert!(ran.starts_with("cannot read the site options: "), "{ran}");
    assert_eq!(out, b"");
    saves_with(&[]);
    let refused = told(&in_a_bucket(Some("http://8.8.8.8")));
    assert_eq!(refused, "STORAGE_ENDPOINT cannot be used");
}

/// An expired attachment in the trash is deleted by the daily job with its
/// files, and a comment in the trash with it; the next run finds nothing.
#[test]
fn the_trash_is_emptied_with_an_attachment_s_files() {
    let _saves = SAVES
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let home = tempfile::tempdir().unwrap();
    let month = home.path().join("uploads/2026/05");
    std::fs::create_dir_all(&month).unwrap();
    std::fs::write(month.join("a.png"), b"abc").unwrap();
    let sql = [
        "INSERT INTO wp_posts (ID, post_author, post_date, post_date_gmt, post_content, \
         post_title, post_excerpt, post_status, post_name, to_ping, pinged, post_modified, \
         post_modified_gmt, post_content_filtered, post_parent, guid, post_type, \
         post_mime_type) VALUES (9001, 1, '2026-01-01 00:00:00', '2026-01-01 00:00:00', '', \
         'A file', '', 'trash', 'a-file', '', '', '2026-01-01 00:00:00', \
         '2026-01-01 00:00:00', '', 0, 'http://127.0.0.1:8081/a.png', 'attachment', \
         'image/png')",
        "INSERT INTO wp_postmeta (post_id, meta_key, meta_value) VALUES \
         (9001, '_wp_attached_file', '2026/05/a.png'), \
         (9001, '_wp_trash_meta_status', 'inherit'), \
         (9001, '_wp_trash_meta_time', '1000000000')",
        "INSERT INTO wp_comments (comment_ID, comment_post_ID, comment_author, comment_date, \
         comment_date_gmt, comment_content, comment_approved) VALUES (9002, 1, 'A reader', \
         '2026-01-01 00:00:00', '2026-01-01 00:00:00', 'A comment.', 'trash')",
        "INSERT INTO wp_commentmeta (comment_id, meta_key, meta_value) VALUES \
         (9002, '_wp_trash_meta_status', '1'), (9002, '_wp_trash_meta_time', '1000000000')",
    ];
    with_saves_in(home.path(), &sql, async |writer, settings| {
        let mut write = writer.begin().await.unwrap();
        let none = hyscribe_phpser::Value::Array(Vec::new());
        let first = 1_793_088_000;
        let schedule = hyscribe_write::cron::wp_schedule_event;
        schedule(&mut write, first, "daily", "wp_scheduled_delete", &none)
            .await
            .unwrap();
        write.commit().await.unwrap();
        let log = logged(writer, settings, PHP_LOCK + 61.0).await;
        assert!(log.contains("cron: wp_scheduled_delete ran\n"), "{log}");
        assert!(!month.join("a.png").exists());
        let mut write = writer.begin().await.unwrap();
        assert!(write.post(9001).await.unwrap().is_none());
        assert!(write.comment(9002).await.unwrap().is_none());
        // Run again a day on: the job has nothing to delete and is clean.
        drop(write);
        let again = logged(writer, settings, PHP_LOCK + 61.0 + 86_400.0).await;
        assert!(again.contains("cron: wp_scheduled_delete ran\n"), "{again}");
        assert!(!again.contains("failed"), "{again}");
    });
}
