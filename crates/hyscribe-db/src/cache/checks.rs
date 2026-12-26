// SPDX-License-Identifier: AGPL-3.0-or-later

//! The object cache against the database (ADR 0026): stale and uncommitted
//! reads under concurrent writers, secrets, isolation, bounds and the time
//! to live for writes made without HyScribe's writer.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

use hyscribe_config::{Database, Mode};
use hyscribe_model::{PostQuery, StatusFilter};

use super::*;
use crate::tests::fixture_config;
use crate::write::Meta;
use crate::write::tests::ONE_AT_A_TIME;
use crate::{Db, Writer};

pub(crate) fn on(bytes: usize) -> Settings {
    Settings {
        on: true,
        bytes,
        ttl: Duration::from_secs(60),
        stamp: None,
        track_commits: true,
        clock: Instant::now,
        wall: std::time::SystemTime::now,
    }
}

fn saves_config() -> Database {
    Database {
        name: "wordpress_saves".into(),
        ..fixture_config()
    }
}

/// A fresh `wordpress_saves`, with a reader and a writer sharing one cache
/// of their own, apart from every other test's.
pub(crate) async fn saves(settings: Settings) -> (Db, Writer) {
    let config = saves_config();
    hyscribe_testkit::writes::load_default_install(&config)
        .await
        .unwrap();
    let site = Arc::new(Site::new(settings));
    let db = Db::connect(&config).await.unwrap();
    let db = Db {
        site: Arc::clone(&site),
        ..db
    };
    let mut writer = Writer::open(&config, Mode::Primary).await.unwrap().unwrap();
    writer.site = site;
    (db, writer)
}

/// The number in a value written as `v<n>`, 0 for the fixture's.
fn version(value: &[u8]) -> u64 {
    let text = std::str::from_utf8(value).unwrap();
    assert!(
        !text.starts_with("uncommitted"),
        "served uncommitted {text}"
    );
    text.strip_prefix('v').map_or(0, |n| n.parse().unwrap())
}

async fn blogname(db: &Db) -> u64 {
    version(&db.option("blogname").await.unwrap().unwrap())
}

async fn marker(db: &Db) -> u64 {
    version(&db.post_meta(1, "hyscribe_cache").await.unwrap().unwrap())
}

/// Readers race committing writers, writers that roll back and flushes:
/// a read started after a commit returned always sees it or later, and
/// nothing a rolled back action wrote is ever answered.
#[tokio::test(flavor = "multi_thread", worker_threads = 6)]
async fn no_stale_or_uncommitted_read_under_concurrent_writes() {
    let _one = ONE_AT_A_TIME.lock().await;
    let (db, writer) = saves(on(1 << 20)).await;
    let writer = Arc::new(writer);
    let mut setup = writer.begin().await.unwrap();
    setup
        .add_meta(Meta::Post, 1, "hyscribe_cache", Some(b"v0"))
        .await
        .unwrap();
    setup.commit().await.unwrap();
    let committed = Arc::new(AtomicU64::new(0));
    let done = Arc::new(AtomicBool::new(false));
    const WRITES: u64 = 150;

    let mut readers = Vec::new();
    for _ in 0..4 {
        let (db, committed, done) = (db.clone(), Arc::clone(&committed), Arc::clone(&done));
        readers.push(tokio::spawn(async move {
            let mut reads = 0u64;
            while !done.load(Ordering::SeqCst) {
                let floor = committed.load(Ordering::SeqCst);
                let (name, meta) = (blogname(&db).await, marker(&db).await);
                assert!(name >= floor && meta >= floor, "{name} {meta} < {floor}");
                reads += 1;
                // A hit awaits nothing, so the reader lets the others run.
                tokio::task::yield_now().await;
            }
            reads
        }));
    }
    let rolled_back = {
        let (writer, done) = (Arc::clone(&writer), Arc::clone(&done));
        tokio::spawn(async move {
            let mut n = 0;
            while !done.load(Ordering::SeqCst) {
                let mut write = writer.begin().await.unwrap();
                let value = format!("uncommitted{n}");
                write
                    .update_option("blogname", value.as_bytes())
                    .await
                    .unwrap();
                write
                    .update_meta(Meta::Post, 1, "hyscribe_cache", Some(value.as_bytes()))
                    .await
                    .unwrap();
                tokio::task::yield_now().await;
                sqlx::query("ROLLBACK")
                    .execute(write.tx.conn())
                    .await
                    .unwrap();
                n += 1;
            }
        })
    };
    let flusher = {
        let (db, done) = (db.clone(), Arc::clone(&done));
        tokio::spawn(async move {
            while !done.load(Ordering::SeqCst) {
                db.flush();
                tokio::time::sleep(Duration::from_millis(7)).await;
            }
        })
    };
    for n in 1..=WRITES {
        let value = format!("v{n}");
        let mut write = writer.begin().await.unwrap();
        write
            .update_option("blogname", value.as_bytes())
            .await
            .unwrap();
        write
            .update_meta(Meta::Post, 1, "hyscribe_cache", Some(value.as_bytes()))
            .await
            .unwrap();
        write.commit().await.unwrap();
        committed.store(n, Ordering::SeqCst);
        assert_eq!((blogname(&db).await, marker(&db).await), (n, n));
    }
    done.store(true, Ordering::SeqCst);
    let mut reads = 0;
    for reader in readers {
        reads += reader.await.unwrap();
    }
    rolled_back.await.unwrap();
    flusher.await.unwrap();
    assert_eq!((blogname(&db).await, marker(&db).await), (WRITES, WRITES));
    let stats = db.cache_stats();
    assert!(reads > WRITES && stats.hits > 0, "{reads} reads, {stats:?}");
}

/// A read that took its generation before a commit and kept its answer
/// after it is never answered, whatever order the steps take.
#[tokio::test]
async fn a_read_overtaken_by_a_commit_is_not_kept() {
    let _one = ONE_AT_A_TIME.lock().await;
    let (db, writer) = saves(on(1 << 20)).await;
    let tables = Tables::NONE.with(Table::Options);
    let read = || {
        let mut sql =
            crate::Sql::new("SELECT option_value FROM {prefix}options WHERE option_name = ?");
        sql.bind(crate::Bind::Text("blogname".into()));
        sql
    };
    let key = || Key::new(&read().text, &read().binds);
    let before = db.site.before(tables);
    let old = db.fetch(read(), false).await.unwrap();
    let mut write = writer.begin().await.unwrap();
    write.update_option("blogname", b"v1").await.unwrap();
    write.commit().await.unwrap();
    db.site.store(key(), tables, before, old);
    assert!(db.site.lookup(&key(), tables).is_none());
    assert_eq!(blogname(&db).await, 1);

    let before = db.site.before(tables);
    let mut write = writer.begin().await.unwrap();
    write.update_option("blogname", b"v2").await.unwrap();
    let late = db.fetch(read(), false).await.unwrap();
    write.commit().await.unwrap();
    db.site.store(key(), tables, before, late);
    assert!(db.site.lookup(&key(), tables).is_none());
    assert_eq!(blogname(&db).await, 2);
}

/// What an action writes is seen inside it only: the cache keeps the
/// committed rows while it runs, and nothing moves when it rolls back or
/// its commit is refused.
#[tokio::test]
async fn nothing_uncommitted_is_served() {
    let _one = ONE_AT_A_TIME.lock().await;
    let (db, writer) = saves(on(1 << 20)).await;
    assert_eq!(blogname(&db).await, 0);
    let options = Tables::NONE.with(Table::Options);
    let generation = db.site.generation(options);
    let mut write = writer.begin().await.unwrap();
    write
        .update_option("blogname", b"uncommitted")
        .await
        .unwrap();
    let inside = write.option_value("blogname").await.unwrap();
    assert_eq!(inside.as_deref(), Some(&b"uncommitted"[..]));
    assert_eq!((blogname(&db).await, blogname(&db).await), (0, 0));
    sqlx::query("ROLLBACK")
        .execute(write.tx.conn())
        .await
        .unwrap();
    assert_eq!(db.site.generation(options), generation);
    assert_eq!(blogname(&db).await, 0);

    let mut write = writer.begin().await.unwrap();
    write.fail_after(1);
    write
        .update_option("blogname", b"uncommitted")
        .await
        .unwrap();
    assert!(write.failure().is_ok());
    assert!(write.update_option("admin_email", b"x").await.is_err());
    assert!(write.failure().is_err());
    assert!(write.commit().await.is_err());
    assert_eq!(db.site.generation(options), generation);
    assert_eq!(blogname(&db).await, 0);
    assert!(db.cache_stats().hits >= 3);
}

/// Every key the cache holds, with its bound values, and every value, as
/// bytes; each key passes the statement check again.
fn contents(site: &Site) -> Vec<Vec<u8>> {
    let store = lock(&site.store);
    let mut held = Vec::new();
    for (key, entry) in store.entries.iter() {
        assert!(readable(&key.text, &key.binds).is_some(), "{key:?}");
        held.push(format!("{key:?}").into_bytes());
        let values = entry.records.iter().flat_map(|record| record.cells());
        held.extend(values.filter_map(|(_, value)| value.map(<[u8]>::to_vec)));
    }
    held
}

fn holds(held: &[Vec<u8>], needle: &[u8]) -> bool {
    held.iter()
        .any(|value| value.windows(needle.len()).any(|w| w == needle))
}

/// Passwords, reset keys, session tokens and application passwords stay
/// out of the cache, however they are read; the reads still answer.
#[tokio::test]
async fn secrets_never_enter_the_cache() {
    let _one = ONE_AT_A_TIME.lock().await;
    let (db, writer) = saves(on(8 << 20)).await;
    let mut write = writer.begin().await.unwrap();
    for key in ["session_tokens", "_application_passwords"] {
        let value = format!("secret-{key}");
        write
            .add_meta(Meta::User, 1, key, Some(value.as_bytes()))
            .await
            .unwrap();
    }
    write.commit().await.unwrap();
    sqlx::query("UPDATE wp_users SET user_activation_key = '1:secret-reset-key' WHERE ID = 1")
        .execute(&writer.pool)
        .await
        .unwrap();
    db.flush();
    let pass: Vec<u8> = sqlx::query_scalar("SELECT user_pass FROM wp_users WHERE ID = 1")
        .fetch_one(&writer.pool)
        .await
        .unwrap();

    for _ in 0..2 {
        for field in [crate::UserField::Login, crate::UserField::Email] {
            let value: &[u8] = match field {
                crate::UserField::Login => b"admin",
                crate::UserField::Email => b"admin@default-install.test",
            };
            let found = db.credentials(field, value).await.unwrap().unwrap();
            assert_eq!(found.pass, pass);
        }
        for key in ["session_tokens", "_application_passwords"] {
            let value = db.user_meta(1, key).await.unwrap().unwrap();
            assert_eq!(value, format!("secret-{key}").as_bytes());
            assert_eq!(db.users_meta(key).await.unwrap().len(), 1);
        }
        db.user(1).await.unwrap().unwrap();
        db.users_meta("nickname").await.unwrap();
        db.user_meta(1, "nickname").await.unwrap();
        db.autoload_options().await.unwrap();
    }
    let held = contents(&db.site);
    assert!(!held.is_empty());
    for secret in [
        &pass[..],
        b"user_pass",
        b"user_activation_key",
        b"secret-reset-key",
        b"session_tokens",
        b"secret-session_tokens",
        b"_application_passwords",
        b"secret-_application_passwords",
    ] {
        assert!(!holds(&held, secret), "{secret:?}");
    }
    assert!(db.cache_stats().refused >= 12);
}

/// A private post is answered to its author only, from the cache too:
/// every bound value is part of the key.
#[tokio::test]
async fn one_users_answer_never_answers_another() {
    let _one = ONE_AT_A_TIME.lock().await;
    let (db, writer) = saves(on(1 << 20)).await;
    sqlx::query("UPDATE wp_posts SET post_status = 'private' WHERE ID = 1")
        .execute(&writer.pool)
        .await
        .unwrap();
    db.flush();
    let query = |me| PostQuery {
        post_types: vec!["post".into()],
        statuses: vec![
            StatusFilter {
                status: "publish".into(),
                author: None,
                post_type: None,
            },
            StatusFilter {
                status: "private".into(),
                author: Some(me),
                post_type: None,
            },
        ],
        limit: 10,
        ..PostQuery::default()
    };
    for _ in 0..2 {
        for (me, seen) in [(1, true), (2, false), (1, true)] {
            let posts = db.posts(&query(me)).await.unwrap();
            assert_eq!(posts.iter().any(|post| post.id == 1), seen, "user {me}");
        }
    }
    assert!(db.cache_stats().hits >= 4);
}

/// Sites on one server, by database and by prefix, keep their own
/// answers, as do two addresses of the same server.
#[tokio::test]
async fn one_sites_answer_never_answers_another() {
    let _one = ONE_AT_A_TIME.lock().await;
    let (saves, writer) = saves(on(1 << 20)).await;
    for statement in [
        "DROP TABLE IF EXISTS other_options",
        "CREATE TABLE other_options LIKE wp_options",
        "INSERT INTO other_options SELECT * FROM wp_options",
        "UPDATE other_options SET option_value = 'v7' WHERE option_name = 'blogname'",
        "UPDATE wp_options SET option_value = 'v3' WHERE option_name = 'blogname'",
    ] {
        sqlx::query(sqlx::AssertSqlSafe(statement))
            .execute(&writer.pool)
            .await
            .unwrap();
    }
    flush(&saves_config());
    let other = Database {
        prefix: hyscribe_config::Prefix::new("other_").unwrap(),
        ..saves_config()
    };
    let sites = [
        (Db::connect(&fixture_config()).await.unwrap(), 0),
        (Db::connect(&saves_config()).await.unwrap(), 3),
        (Db::connect(&other).await.unwrap(), 7),
    ];
    let local = Database {
        host: "localhost".into(),
        ..saves_config()
    };
    assert!(!Arc::ptr_eq(&Site::of(&local), &Site::of(&saves_config())));
    let port = Database {
        port: fixture_config().port + 1,
        ..saves_config()
    };
    assert!(!Arc::ptr_eq(&Site::of(&port), &Site::of(&saves_config())));
    let socket = Database {
        socket: Some("/tmp/x.sock".into()),
        ..saves_config()
    };
    assert!(!Arc::ptr_eq(&Site::of(&socket), &Site::of(&saves_config())));
    for _ in 0..2 {
        for (db, wanted) in &sites {
            assert_eq!(blogname(db).await, *wanted);
        }
    }
    drop(saves);
    sqlx::query("DROP TABLE other_options")
        .execute(&writer.pool)
        .await
        .unwrap();
}

/// Crafted reads, many keys, long bound values and large answers, keep
/// the cache within its size, every entry weighed at least by its bytes.
#[tokio::test]
async fn crafted_reads_stay_within_the_size() {
    let _one = ONE_AT_A_TIME.lock().await;
    let size = 256 << 10;
    let (db, writer) = saves(on(size)).await;
    let large = "x".repeat(2 << 20);
    sqlx::query("UPDATE wp_posts SET post_content = ? WHERE ID = 1")
        .bind(&large)
        .execute(&writer.pool)
        .await
        .unwrap();
    db.flush();
    let post = db.post(1).await.unwrap().unwrap();
    assert_eq!(post.content.len(), large.len());
    assert_eq!(db.cache_stats().entries, 0);
    for n in 0..2000 {
        let search = format!("{n:04}{}", "s".repeat(1000));
        db.option(&search).await.unwrap();
        let stats = db.cache_stats();
        assert!(stats.bytes <= size, "{stats:?}");
    }
    let refused = db.cache_stats().refused;
    db.option(&"k".repeat(size / 16)).await.unwrap();
    let stats = db.cache_stats();
    assert_eq!(stats.refused, refused + 1);
    assert!(stats.evicted > 0 && stats.entries > 0, "{stats:?}");

    let store = lock(&db.site.store);
    let mut total = 0;
    for (key, entry) in store.entries.iter() {
        let weight = ENTRY + key.weight() + Record::weight(&entry.records);
        assert_eq!(entry.weight, weight);
        total += entry.weight;
    }
    assert_eq!(total, store.bytes);
}

/// A write made without HyScribe's writer (PHP, WP-CLI, a manual SQL
/// edit) shows once the time to live has passed, and at once after a
/// flush.
#[tokio::test]
async fn a_direct_sql_write_shows_within_the_time_to_live() {
    static START: LazyLock<Instant> = LazyLock::new(Instant::now);
    static LATER: AtomicU64 = AtomicU64::new(0);
    fn clock() -> Instant {
        *START + Duration::from_millis(LATER.load(Ordering::SeqCst))
    }
    let _one = ONE_AT_A_TIME.lock().await;
    let (db, writer) = saves(Settings {
        clock,
        ..on(1 << 20)
    })
    .await;
    assert_eq!(blogname(&db).await, 0);
    let manual = |value: &'static str| {
        let pool = writer.pool.clone();
        async move {
            sqlx::query("UPDATE wp_options SET option_value = ? WHERE option_name = 'blogname'")
                .bind(value)
                .execute(&pool)
                .await
                .unwrap();
        }
    };
    manual("v1").await;
    LATER.store(60_000, Ordering::SeqCst);
    assert_eq!(blogname(&db).await, 0);
    LATER.store(60_001, Ordering::SeqCst);
    assert_eq!(blogname(&db).await, 1);
    manual("v2").await;
    assert_eq!(blogname(&db).await, 1);
    db.flush();
    assert_eq!(blogname(&db).await, 2);
}

/// The cache-on runs set `OBJECT_CACHE` through cargo's `[env]`, which
/// reaches the compiler too: the test process must see what the build saw.
#[test]
fn the_environment_of_the_build_reaches_the_tests() {
    let built = option_env!("OBJECT_CACHE");
    assert_eq!(std::env::var("OBJECT_CACHE").ok().as_deref(), built);
    assert_eq!(Settings::environment().on, built == Some("on"));
}

/// Statements built from every pairing of hostile fragments: none panics,
/// none naming a secret or a volatile function anywhere is kept, and a
/// kept one depends on each core table it names.
#[test]
fn statement_checks_hold_for_hostile_text() {
    let fragments = [
        "SELECT a FROM {prefix}options",
        " JOIN {prefix}usermeta m",
        " WHERE x = '",
        "'",
        "\\'",
        "\"",
        "\"it's\"",
        "/* ' */",
        "-- '\n",
        "# '\n",
        "`{prefix}posts`",
        "{prefix}",
        "{prefix}hyscribe_log",
        "{prefix}Posts",
        "{prefix}posts",
        " now() ",
        "Rand()",
        "sysdate",
        "@@time_zone",
        "user_pass",
        "USER_PASS",
        "session_tokens",
        "é{prefix}terms",
        "information_schema.tables",
        "mysql.user",
    ];
    let binds = [
        vec![],
        vec![crate::Bind::Text("session_tokens".into())],
        vec![crate::Bind::Bytes(b"_application_passwords".to_vec())],
        vec![crate::Bind::Text("nickname".into()), crate::Bind::Int(1)],
        vec![crate::Bind::Text("SESSION_TOKENS".into())],
        vec![crate::Bind::Text("session_tokens  ".into())],
        vec![crate::Bind::Text("session%".into())],
        vec![crate::Bind::Bytes(b"_Application_Passwords".to_vec())],
    ];
    let refused = |upper: &str| {
        SECRETS
            .iter()
            .any(|s| upper.contains(&s.to_ascii_uppercase()))
            || VOLATILE.iter().any(|v| upper.contains(v))
            || ["INFORMATION_SCHEMA", "MYSQL."]
                .iter()
                .any(|s| upper.contains(s))
    };
    for a in fragments {
        for b in fragments {
            for c in fragments {
                let sql = [a, b, c].concat();
                for bound in &binds {
                    let Some(tables) = readable(&sql, bound) else {
                        continue;
                    };
                    assert!(!refused(&sql.to_ascii_uppercase()), "{sql}");
                    assert!(!tables.is_empty(), "{sql}");
                    for table in tables.tables() {
                        assert!(sql.contains(&format!("{{prefix}}{}", table.name())));
                    }
                    // MySQL matches meta keys ignoring case and trailing spaces, and by LIKE.
                    let nickname = crate::Bind::Text("nickname".into());
                    assert!(bound.first().is_none_or(|b| *b == nickname), "{bound:?}");
                }
            }
        }
    }
}

/// A quoted `{prefix}user-settings` is text, not a table: the statement is
/// kept under the one table it names. An extension's own table, whatever
/// else the statement names, is never kept.
#[tokio::test]
async fn quoted_text_is_no_table_and_an_extension_s_table_is_never_kept() {
    let _one = ONE_AT_A_TIME.lock().await;
    let (db, _writer) = saves(on(1 << 20)).await;
    let caps = "SELECT meta_value FROM {prefix}usermeta WHERE meta_key = '{prefix}user-settings'";
    assert_eq!(
        readable(caps, &[]),
        Some(Tables::NONE.with(Table::Usermeta))
    );
    let own = "SELECT ID FROM {prefix}posts p JOIN {prefix}ext_items e ON e.id = p.ID";
    assert_eq!(readable(own, &[]), None);
    let kept = || async {
        db.all(crate::Sql::new(
            "SELECT meta_value FROM {prefix}usermeta WHERE meta_key = '{prefix}user-settings'",
        ))
        .await
        .unwrap()
        .len()
    };
    let hits = db.cache_stats().hits;
    let first = kept().await;
    assert_eq!(kept().await, first);
    assert_eq!(db.cache_stats().hits, hits + 1);
    hyscribe_testkit::writes::run_sql(
        &saves_config(),
        "CREATE TABLE wp_ext_items (id bigint unsigned NOT NULL, PRIMARY KEY (id))".into(),
    )
    .await
    .unwrap();
    let items = || async {
        db.all(crate::Sql::new("SELECT id FROM {prefix}ext_items"))
            .await
            .unwrap()
            .len()
    };
    let before = db.cache_stats();
    assert_eq!((items().await, items().await), (0, 0));
    let after = db.cache_stats();
    assert_eq!(after.refused, before.refused + 2);
    assert_eq!((after.hits, after.entries), (before.hits, before.entries));
    let drop = "DROP TABLE wp_ext_items".to_string();
    hyscribe_testkit::writes::run_sql(&saves_config(), drop)
        .await
        .unwrap();
}

/// A table that is missing is an error each time it is read, before and
/// after the installer creates other tables, and once it is created it
/// reads and is kept.
#[tokio::test]
async fn a_missing_table_errors_until_it_is_created() {
    let _one = ONE_AT_A_TIME.lock().await;
    let (db, _writer) = saves(on(1 << 20)).await;
    let links = || async {
        db.all(crate::Sql::new("SELECT link_id FROM {prefix}links"))
            .await
    };
    let missing = || async {
        db.all(crate::Sql::new("SELECT id FROM {prefix}ext_missing"))
            .await
    };
    assert!(links().await.is_ok() && links().await.is_ok());
    let drop = "DROP TABLE wp_links".to_string();
    hyscribe_testkit::writes::run_sql(&saves_config(), drop)
        .await
        .unwrap();
    // This site is the test's own, apart from the one `run_sql` empties.
    db.flush();
    assert!(links().await.is_err() && missing().await.is_err());
    let mut installer = crate::Installer::open(&saves_config()).await.unwrap();
    let table = "CREATE TABLE `{prefix}links` (`link_id` bigint(20) unsigned NOT NULL \
                 AUTO_INCREMENT, PRIMARY KEY (`link_id`)) ENGINE=InnoDB;";
    installer.create(table).await.unwrap();
    assert!(missing().await.is_err() && missing().await.is_err());
    let hits = db.cache_stats().hits;
    assert!(links().await.unwrap().is_empty() && links().await.unwrap().is_empty());
    assert_eq!(db.cache_stats().hits, hits + 1);
}

/// A comment of `kind` on the fixture's first post.
fn of_type(kind: &str, content: &str) -> crate::write::CommentFields {
    crate::write::CommentFields {
        post_id: 1,
        author: b"WooCommerce".to_vec(),
        author_email: b"shop@example.test".to_vec(),
        author_url: Vec::new(),
        author_ip: Vec::new(),
        date: "2026-10-28 08:08:15".into(),
        date_gmt: "2026-10-28 08:08:15".into(),
        content: content.as_bytes().to_vec(),
        karma: 0,
        approved: "1".into(),
        agent: Vec::new(),
        comment_type: kind.into(),
        parent: 0,
        user_id: 0,
    }
}

/// The action sees its uncommitted comments and the site's current private
/// types. Only the reads through `WP_Comment_Query` apply that filter.
#[tokio::test]
async fn private_comment_types_on_the_write_connection() {
    use crate::Unapproved;

    let _one = ONE_AT_A_TIME.lock().await;
    let (db, writer) = saves(on(1 << 20)).await;
    let mut write = writer.begin().await.unwrap();
    let held = crate::write::CommentFields {
        approved: "0".into(),
        user_id: 7,
        ..of_type("order_note", "held")
    };
    write.insert_comment(&held).await.unwrap();
    let reply = crate::write::CommentFields {
        parent: 1,
        ..of_type("order_note", "reply")
    };
    let reply = write.insert_comment(&reply).await.unwrap();
    for kind in ["shop_log", "note"] {
        write.insert_comment(&of_type(kind, kind)).await.unwrap();
    }
    db.set_private_comment_types(&["order_note".into(), "shop_log".into()]);
    let end = "2026-10-29 00:00:00";
    let user = Some(Unapproved::User(7));
    let email = Some(Unapproved::Email(&held.author_email));
    assert_eq!(write.comment_counts(0).await.unwrap(), [1, 0, 0, 0, 0]);
    assert_eq!(write.comment_counts(1).await.unwrap(), [1, 0, 0, 0, 0]);
    assert!(write.comment_child_ids(&[1]).await.unwrap().is_empty());
    // Pagination asks for all types, so the core note still counts.
    assert_eq!(write.comments_before(1, end, None).await.unwrap(), 2);
    assert_eq!(write.comments_before(1, end, user).await.unwrap(), 2);
    assert_eq!(write.comments_before(1, end, email).await.unwrap(), 2);
    assert_eq!(write.approved_comment_count(1).await.unwrap(), 3);
    assert_eq!(write.comments_waiting().await.unwrap(), 1);

    db.set_private_comment_types(&[]);
    assert_eq!(write.comment_counts(0).await.unwrap(), [3, 1, 0, 0, 0]);
    assert_eq!(write.comment_counts(1).await.unwrap(), [3, 1, 0, 0, 0]);
    assert_eq!(write.comment_child_ids(&[1]).await.unwrap(), [reply]);
    assert_eq!(write.comments_before(1, end, None).await.unwrap(), 3);
    assert_eq!(write.comments_before(1, end, user).await.unwrap(), 4);
    assert_eq!(write.comments_before(1, end, email).await.unwrap(), 4);
}

/// The comment types an extension keeps private are left out of every list,
/// feed, count and query that leaves out notes, as soon as they are set
/// and no longer once they are cleared, and a name that is not a bare
/// type name is ignored.
#[tokio::test]
async fn private_comment_types_are_left_out_of_every_comment_answer() {
    use hyscribe_model::{CommentQuery, CommentRow};
    let _one = ONE_AT_A_TIME.lock().await;
    let (db, writer) = saves(on(1 << 20)).await;
    let mut write = writer.begin().await.unwrap();
    let kept = write.insert_comment(&of_type("order_note", "secret")).await;
    let kept = kept.unwrap();
    let held = crate::write::CommentFields {
        approved: "0".into(),
        author_email: b"held@example.test".to_vec(),
        ..of_type("order_note", "held secret")
    };
    let held = write.insert_comment(&held).await.unwrap();
    write.commit().await.unwrap();
    let ids = |rows: Vec<hyscribe_model::Comment>| rows.iter().map(|c| c.id).collect::<Vec<_>>();
    let shown = async |db: &Db| {
        let filter = crate::CommentFilter {
            approved: &["0", "1"],
            user: None,
            types: &[],
            search: None,
            post: 0,
        };
        let listed = db
            .list_comments(&filter, &[("comment_ID", false)], 50, 0)
            .await;
        let queried = db.comment_query(&CommentQuery::default()).await.unwrap();
        let ids_of = |rows: &[CommentRow]| {
            let mut ids: Vec<u64> = rows.iter().map(|r| r.comment.id).collect();
            ids.sort_unstable();
            ids
        };
        let query = CommentQuery {
            types: vec!["order_note".into()],
            ..CommentQuery::default()
        };
        (
            ids(db.comments(1).await.unwrap()),
            ids(db
                .held_comments(1, b"held@example.test", None)
                .await
                .unwrap()),
            ids(db.feed_comments(None, 50).await.unwrap()),
            ids(db.feed_comments(Some(1), 50).await.unwrap()),
            ids(db.recent_comments(50).await.unwrap()),
            ids(db
                .archive_feed_comments(&PostQuery::default(), 50)
                .await
                .unwrap()),
            listed
                .unwrap()
                .iter()
                .map(|(c, _)| c.id)
                .collect::<Vec<_>>(),
            db.count_comments(&crate::CommentFilter {
                approved: &["0", "1"],
                user: None,
                types: &[],
                search: None,
                post: 0,
            })
            .await
            .unwrap(),
            db.comment_counts(0, 0).await.unwrap(),
            ids_of(&queried),
            db.count_comment_query(&CommentQuery::default())
                .await
                .unwrap(),
            ids_of(&db.comment_query(&query).await.unwrap()),
        )
    };
    let held_by_none = async |db: &Db| ids(db.user_held_comments(1, 0).await.unwrap());
    // Core shows them: they are comments of a type it does not know.
    let before = shown(&db).await;
    assert!(before.0.contains(&kept) && before.1 == [held]);
    assert!(before.2.contains(&kept) && before.3.contains(&kept) && before.4.contains(&kept));
    assert!(before.5.contains(&kept) && before.6.contains(&kept) && before.9.contains(&kept));
    assert_eq!(before.11, [kept, held]);
    assert_eq!(held_by_none(&db).await, [held]);
    assert_eq!(before.8[0], 2);
    // Kept private, they are gone from all of it, and the one comment of
    // the fixture stays.
    db.set_private_comment_types(&["order_note".into()]);
    assert_eq!(db.private_comment_types(), ["order_note"]);
    let after = shown(&db).await;
    assert_eq!(after.0, [1]);
    assert!(after.1.is_empty());
    assert_eq!(after.2, [1]);
    assert_eq!(after.3, [1]);
    assert_eq!(after.4, [1]);
    assert_eq!(after.5, [1]);
    assert_eq!(after.6, [1]);
    assert_eq!(after.7, 1);
    assert_eq!(after.8[0], 1);
    assert_eq!(after.8[1], 0);
    assert_eq!(after.9, [1]);
    assert_eq!(after.10, 1);
    assert!(after.11.is_empty());
    assert!(held_by_none(&db).await.is_empty());
    // Asked for by its ID, `get_comment()` finds it.
    let one = |by_id| CommentQuery {
        include: vec![kept],
        by_id,
        ..CommentQuery::default()
    };
    assert_eq!(db.comment_query(&one(true)).await.unwrap().len(), 1);
    assert!(db.comment_query(&one(false)).await.unwrap().is_empty());
    // A name that is not a bare type name is dropped, with the rest kept.
    db.set_private_comment_types(&[
        "x' OR '1'='1".into(),
        "Upper".into(),
        String::new(),
        "a".repeat(21),
        "order_note".into(),
    ]);
    assert_eq!(db.private_comment_types(), ["order_note"]);
    assert_eq!(shown(&db).await, after);
    // None again: shown as before.
    db.set_private_comment_types(&[]);
    assert!(db.private_comment_types().is_empty());
    assert_eq!(shown(&db).await, before);
}
