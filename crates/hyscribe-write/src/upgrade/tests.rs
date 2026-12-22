// SPDX-License-Identifier: AGPL-3.0-or-later

//! The upgrade against what PHP 7.2's `wp_upgrade()` writes
//! (`reference/writes/actions-upgrade.php`), from each 7.0 and 7.1 install.

use hyscribe_config::{Database, Mode};
use hyscribe_db::{Connection, Writer};
use hyscribe_phpser::Value;
use hyscribe_testkit::writes::{check_writes, load_install};

use super::*;
use crate::now;
use crate::options::{Autoload, set_transient, update_option};
use crate::tests::SAVES;

/// `wordpress_saves`, holding the install `version` afresh.
async fn saves(version: &str) -> Database {
    let db = Database {
        name: hyscribe_testkit::saves::name().into(),
        ..hyscribe_testkit::fixture_database()
    };
    load_install(&db, version).await.unwrap();
    // The oracle's `prepare` step: PHP's first page views leave pattern
    // caches and the core block CSS list, which the cases set when needed.
    let clean = "DELETE FROM wp_options WHERE option_name LIKE '%wp\\_theme\\_files\\_patterns-%' \
         OR option_name LIKE '%wp\\_core\\_block\\_css\\_files'";
    hyscribe_testkit::writes::run_sql(&db, clean.to_string())
        .await
        .unwrap();
    db
}

/// The names of `options` but the caches PHP's page views leave.
fn lived(options: &[(String, Vec<u8>)]) -> Vec<String> {
    let mut names: Vec<String> = options
        .iter()
        .map(|(name, _)| name.clone())
        .filter(|name| {
            !name.contains("wp_theme_files_patterns-") && !name.ends_with("wp_core_block_css_files")
        })
        .collect();
    names.sort();
    names
}

/// The default install again, as the tests that follow expect to find it.
async fn restore() {
    let db = Database {
        name: hyscribe_testkit::saves::name().into(),
        ..hyscribe_testkit::fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&db)
        .await
        .unwrap();
}

/// The golden `name`: `setup`, then the upgrade at the oracle's time, each
/// as one action over `db`.
async fn check_case(db: &Database, name: &str, setup: impl AsyncFnOnce(&mut Write<'_>), run: bool) {
    let writer = Writer::open(db, Mode::Primary).await.unwrap().unwrap();
    let setup = async |conn: &mut Connection| {
        let mut write = writer.begin_on(conn).await.unwrap();
        setup(&mut write).await;
        write.commit().await.unwrap();
        Ok::<_, String>(())
    };
    let action = async |conn: &mut Connection, ()| {
        let mut write = writer.begin_on(conn).await.unwrap();
        if run {
            upgrade(&mut write, now()).await.unwrap();
        } else {
            delete_site_transient(&mut write, "update_core")
                .await
                .unwrap();
        }
        write.commit().await.unwrap();
        Ok(())
    };
    check_writes(db, name, setup, action).await.unwrap();
}

use crate::options::delete_site_transient;

/// The options of a site that has lived: old ones, a default deleted, an
/// expired transient, the core block CSS list, a widgets plugin.
async fn legacy(write: &mut Write<'_>) {
    let one = Value::String(b"1".to_vec());
    let cache = Value::String(b"cache".to_vec());
    let rss = |letter: &str| format!("rss_{}", letter.repeat(32));
    update_option(write, "can_compress_scripts", &one, None)
        .await
        .unwrap();
    update_option(write, &rss("a"), &cache, None).await.unwrap();
    update_option(write, &format!("{}_ts", rss("b")), &cache, None)
        .await
        .unwrap();
    update_option(write, "rss_other", &Value::String(b"kept".to_vec()), None)
        .await
        .unwrap();
    update_option(write, "use_bbcode", &one, None)
        .await
        .unwrap();
    update_option(write, "link_manager_enabled", &Value::Int(1), None)
        .await
        .unwrap();
    let plugins = ["a/a.php", "widgets.php", "b/b.php"];
    let plugins = plugins.iter().zip(0..);
    let plugins = plugins.map(|(name, at)| (Key::Int(at), Value::String(name.as_bytes().to_vec())));
    let plugins = Value::Array(plugins.collect());
    update_option(write, "active_plugins", &plugins, None)
        .await
        .unwrap();
    let files = Value::Array(vec![(Key::Int(0), Value::String(b"a.css".to_vec()))]);
    set_transient(write, "wp_core_block_css_files", &files, 86_400)
        .await
        .unwrap();
    let x = Value::String(b"x".to_vec());
    update_option(write, "_transient_old", &x, Some(Autoload::Off))
        .await
        .unwrap();
    let past = Value::Int(now() - 100);
    update_option(write, "_transient_timeout_old", &past, Some(Autoload::Off))
        .await
        .unwrap();
    let y = Value::String(b"y".to_vec());
    update_option(write, "_transient_new", &y, Some(Autoload::Off))
        .await
        .unwrap();
    let future = Value::Int(now() + 1000);
    update_option(
        write,
        "_transient_timeout_new",
        &future,
        Some(Autoload::Off),
    )
    .await
    .unwrap();
    for name in [
        "blogdescription",
        "comment_previously_approved",
        "wp_attachment_pages_enabled",
        "initial_db_version",
        "wp_random_base",
        "fresh_site",
    ] {
        delete_option(write, name).await.unwrap();
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn the_upgrade_writes_what_php_writes() {
    let _saves = SAVES.lock().await;
    let db = saves("7.1.3").await;
    check_case(&db, "admin-upgrade", async |_| {}, true).await;
    restore().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_old_site_is_cleaned_as_php_cleans_it() {
    let _saves = SAVES.lock().await;
    let db = saves("7.1.3").await;
    check_case(&db, "admin-upgrade-legacy", legacy, true).await;
    restore().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_site_at_7_2_is_left_alone() {
    let _saves = SAVES.lock().await;
    let db = saves("7.1.3").await;
    let writer = Writer::open(&db, Mode::Primary).await.unwrap().unwrap();
    let mut write = writer.begin().await.unwrap();
    assert_eq!(
        upgrade(&mut write, now()).await.unwrap(),
        Upgraded::From(61833)
    );
    assert_eq!(upgrade(&mut write, now()).await.unwrap(), Upgraded::Current);
    write.commit().await.unwrap();
    check_case(&db, "admin-upgrade-current", async |_| {}, true).await;
    restore().await;
}

/// `upgrade.php` deletes the cached update check on each view.
#[tokio::test(flavor = "multi_thread")]
async fn the_page_deletes_the_update_check() {
    let _saves = SAVES.lock().await;
    let db = saves("7.1.3").await;
    let set = async |write: &mut Write<'_>| {
        let found = Value::Object {
            class: b"stdClass".to_vec(),
            properties: vec![(Key::String(b"last_checked".to_vec()), Value::Int(1))],
        };
        crate::options::set_site_transient(write, "update_core", &found, 0)
            .await
            .unwrap();
    };
    check_case(&db, "admin-upgrade-page", set, false).await;
    restore().await;
}

/// Each 7.0 and 7.1 install is upgraded to the same options as the
/// compatibility fixture, which PHP's upgrade of the 7.1.3 install made.
#[tokio::test(flavor = "multi_thread")]
async fn every_install_upgrades_to_the_fixture() {
    let _saves = SAVES.lock().await;
    let fixture = options_of("7.1.3-upgraded-7.2").await;
    for version in ["7.0.0", "7.0.7", "7.1.3", "7.1.5"] {
        let db = saves(version).await;
        let writer = Writer::open(&db, Mode::Primary).await.unwrap().unwrap();
        let mut write = writer.begin().await.unwrap();
        assert_eq!(
            upgrade(&mut write, now()).await.unwrap(),
            Upgraded::From(61833)
        );
        write.commit().await.unwrap();
        let mut ours = options_of_db(&db).await;
        // The install's own rows: its version and its time's.
        let installed = options_of(version).await;
        for (name, value) in &mut ours {
            if let Some((_, was)) = installed.iter().find(|(n, _)| n == name) {
                if ["db_version", "wp_random_base", "db_upgraded"].contains(&name.as_str()) {
                    continue;
                }
                assert_eq!(was, value, "{version} {name}");
            }
        }
        let names = lived;
        // 7.0 and 7.1 installs carry the same option names.
        assert_eq!(names(&ours), names(&fixture), "{version}");
        let version_of = |options: &[(String, Vec<u8>)]| {
            options
                .iter()
                .find(|(n, _)| n == "db_version")
                .map(|(_, v)| v.clone())
        };
        assert_eq!(version_of(&ours), Some(b"64486".to_vec()), "{version}");
        let random = ours.iter().find(|(n, _)| n == "wp_random_base");
        assert_eq!(
            random.map(|(_, v)| v.as_slice()),
            Some(&b""[..]),
            "{version}"
        );
        let initial = ours.iter().find(|(n, _)| n == "initial_db_version");
        assert_eq!(
            initial.map(|(_, v)| v.as_slice()),
            Some(&b"61833"[..]),
            "{version}"
        );
    }
    restore().await;
}

/// An error at any step leaves the database as it was.
#[tokio::test(flavor = "multi_thread")]
async fn a_failure_at_each_step_stops_the_upgrade() {
    let _saves = SAVES.lock().await;
    let db = saves("7.1.3").await;
    // A blank address makes the upgrade write `home` too.
    let blank = "UPDATE wp_options SET option_value = '' WHERE option_name IN ('home', 'siteurl')";
    hyscribe_testkit::writes::run_sql(&db, blank.to_string())
        .await
        .unwrap();
    let writer = Writer::open(&db, Mode::Primary).await.unwrap().unwrap();
    for budget in 0.. {
        let mut write = writer.begin().await.unwrap();
        legacy(&mut write).await;
        write.fail_after(budget);
        if upgrade(&mut write, now()).await.is_ok() {
            break;
        }
    }
    restore().await;
}

async fn options_of(version: &str) -> Vec<(String, Vec<u8>)> {
    let dump = hyscribe_testkit::default_install(version).unwrap();
    dump.table("wp_options")
        .map(|row| {
            let name = String::from_utf8_lossy(row[1].as_text().unwrap()).into_owned();
            (name, row[2].as_text().unwrap().to_vec())
        })
        .collect()
}

async fn options_of_db(db: &Database) -> Vec<(String, Vec<u8>)> {
    let writer = Writer::open(db, Mode::Primary).await.unwrap().unwrap();
    let mut write = writer.begin().await.unwrap();
    let mut all = Vec::new();
    for prefix in [""] {
        for (name, value) in write.options_starting(prefix).await.unwrap() {
            all.push((name, value));
        }
    }
    all
}

/// An initial version is the old one, or this release's when there is none.
#[test]
fn the_initial_version_is_the_old_one_or_this() {
    let site = Site {
        url: "http://example.org",
        theme: "t",
        now: 0,
    };
    let initial = |old| {
        let found = defaults(&site, old).into_iter();
        match found
            .into_iter()
            .find(|(name, _)| *name == "initial_db_version")
        {
            Some((_, Int(version))) => version,
            _ => panic!("no initial version"),
        }
    };
    assert_eq!(initial(61833), 61833);
    assert_eq!(initial(0), DB_VERSION as i64);
    assert_eq!(initial(DB_VERSION as i64), DB_VERSION as i64);
}

/// Defaults the options lack are made as PHP makes them, a blank home is updated
/// to the site's address, here blank too, and active plugins that are no list are left alone.
#[tokio::test(flavor = "multi_thread")]
async fn missing_defaults_are_made_as_php_makes_them() {
    let _saves = SAVES.lock().await;
    let db = saves("7.1.3").await;
    let sql = "DELETE FROM wp_options WHERE option_name IN ('wp_force_deactivated_plugins', 'moderation_keys'); \
               UPDATE wp_options SET option_value = '' WHERE option_name IN ('home', 'siteurl'); \
               UPDATE wp_options SET option_value = 'x' WHERE option_name = 'active_plugins'";
    hyscribe_testkit::writes::run_sql(&db, sql.to_string())
        .await
        .unwrap();
    let writer = Writer::open(&db, Mode::Primary).await.unwrap().unwrap();
    let mut write = writer.begin().await.unwrap();
    upgrade(&mut write, now()).await.unwrap();
    let home = get_option(&mut write, "home").await.unwrap();
    assert!(home.is_empty());
    let plugins = get_option(&mut write, "active_plugins").await.unwrap();
    assert_eq!(plugins, Value::String(b"x".to_vec()));
    write.commit().await.unwrap();
    let reads = hyscribe_db::Db::connect(&db).await.unwrap();
    let autoloaded = reads.autoload_options().await.unwrap();
    assert_eq!(
        autoloaded
            .get("wp_force_deactivated_plugins")
            .map(Vec::as_slice),
        Some(&b"a:0:{}"[..])
    );
    assert!(!autoloaded.contains_key("moderation_keys"));
    let all = options_of_db(&db).await;
    assert!(all.iter().any(|(name, _)| name == "moderation_keys"));
    restore().await;
}
