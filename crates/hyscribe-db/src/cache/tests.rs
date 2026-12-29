// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;
use crate::tests::fixture_config;

fn settings(on: bool) -> Settings {
    Settings {
        on,
        bytes: 1 << 20,
        ttl: Duration::from_secs(60),
        stamp: None,
        track_commits: true,
        clock: Instant::now,
        wall: std::time::SystemTime::now,
    }
}

#[test]
fn tables_are_named_as_wordpress_names_them() {
    for table in Table::ALL {
        assert_eq!(Table::named(table.name()), Some(table));
    }
    assert_eq!(Table::named("term_taxonomy"), Some(Table::TermTaxonomy));
    assert_eq!(Table::named("hyscribe_log"), None);
}

#[test]
fn a_set_holds_the_tables_added() {
    let set = Tables::NONE.with(Table::Posts).with(Table::Links);
    assert!(set.contains(Table::Posts) && set.contains(Table::Links));
    assert!(!set.contains(Table::Postmeta));
    assert!(!set.is_empty() && Tables::NONE.is_empty());
    assert_eq!(
        set.tables().collect::<Vec<_>>(),
        [Table::Posts, Table::Links]
    );
    assert_eq!(set.with(Table::Options).tables().count(), 3);
    assert_eq!(Tables::ALL.tables().collect::<Vec<_>>(), Table::ALL);
}

#[test]
fn changes_note_each_name_once() {
    let mut changes = Changes::default();
    changes.option("blogname");
    changes.option("blogname");
    changes.meta_key(Table::Postmeta, "_edit_lock");
    changes.meta_key(Table::Postmeta, "_edit_lock");
    changes.meta_key(Table::Usermeta, "_edit_lock");
    changes.unnamed(Table::Posts);
    assert_eq!(
        changes,
        Changes {
            tables: Tables::NONE
                .with(Table::Options)
                .with(Table::Postmeta)
                .with(Table::Usermeta)
                .with(Table::Posts),
            unnamed: Tables::NONE.with(Table::Posts),
            options: vec!["blogname".into()],
            meta_keys: vec![
                (Table::Postmeta, "_edit_lock".into()),
                (Table::Usermeta, "_edit_lock".into())
            ],
            loud: false,
        }
    );
    changes.loud();
    assert_eq!(
        (changes.tables, changes.unnamed),
        (Tables::ALL, Tables::ALL)
    );
    assert!(changes.loud);
    assert_eq!(changes.options, ["blogname"]);
    let everything = Changes::everything();
    assert_eq!(
        (everything.tables, everything.unnamed),
        (Tables::ALL, Tables::ALL)
    );
    assert!(everything.loud && everything.options.is_empty());
}

#[test]
fn a_change_moves_the_generations_of_its_tables_and_is_heard() {
    let site = Site::new(settings(true));
    let heard = Arc::new(Mutex::new(Vec::new()));
    let kept = Arc::clone(&heard);
    site.listen(Box::new(move |changes| {
        kept.lock().unwrap().push(changes.clone());
    }));
    let posts = Tables::NONE.with(Table::Posts);
    let options = Tables::NONE.with(Table::Options);
    let both = posts.with(Table::Options);
    assert_eq!(site.generation(both), 0);
    let mut changes = Changes::default();
    changes.unnamed(Table::Posts);
    site.changed(&changes);
    site.changed(&changes);
    assert_eq!(
        (
            site.generation(posts),
            site.generation(options),
            site.generation(both)
        ),
        (2, 0, 2)
    );
    site.changed(&Changes::everything());
    assert_eq!(site.generation(both), 4);
    assert_eq!(
        *heard.lock().unwrap(),
        [changes.clone(), changes, Changes::everything()]
    );
    assert!(format!("{site:?}").starts_with("Site { generations: ["));
}

#[test]
fn each_site_has_its_own_state() {
    let config = fixture_config();
    assert!(Arc::ptr_eq(
        &Site::of(&config),
        &Site::of(&fixture_config())
    ));
    let mut other = fixture_config();
    other.prefix = hyscribe_config::Prefix::new("other_").unwrap();
    assert!(!Arc::ptr_eq(&Site::of(&config), &Site::of(&other)));
    let mut other = fixture_config();
    other.name = "wordpress_saves".into();
    assert!(!Arc::ptr_eq(&Site::of(&config), &Site::of(&other)));
}

/// A reader whose site has `settings`, apart from every other site.
async fn cached(settings: Settings) -> crate::Db {
    let db = crate::tests::fixture().await;
    crate::Db {
        site: Arc::new(Site::new(settings)),
        ..db
    }
}

/// A reader with an object cache of its own.
pub(crate) async fn caching() -> crate::Db {
    cached(settings(true)).await
}

fn sql(text: &'static str) -> crate::Sql {
    crate::Sql::new(text)
}

#[test]
fn only_reads_of_core_tables_without_secrets_or_the_clock_are_kept() {
    let posts = Tables::NONE.with(Table::Posts);
    assert_eq!(readable("SELECT ID FROM {prefix}posts", &[]), Some(posts));
    let joined =
        "SELECT 1 FROM {prefix}terms t JOIN {prefix}term_taxonomy tt WHERE x = '{prefix}nickname'";
    let terms = Tables::NONE.with(Table::Terms).with(Table::TermTaxonomy);
    assert_eq!(readable(joined, &[]), Some(terms));
    let escaped = "SELECT 1 FROM {prefix}posts WHERE a = 'it\\'s {prefix}x' AND b = '{prefix}y'";
    assert_eq!(readable(escaped, &[]), Some(posts));
    let tick = "SELECT 1 FROM {prefix}posts WHERE a = '`'";
    assert_eq!(readable(tick, &[]), Some(posts));
    for refused in [
        "SELECT VERSION()",
        "SELECT 1 FROM {prefix}hyscribe_log",
        "SELECT 1 FROM {prefix}posts, {prefix}",
        "SELECT ID, user_pass FROM {prefix}users",
        "SELECT 1 FROM {prefix}usermeta WHERE meta_key = 'session_tokens'",
        "SELECT 1 FROM {prefix}posts WHERE post_date < now()",
        "SELECT 1 FROM {prefix}posts ORDER BY RAND()",
        "SELECT \"it's\", NOW() FROM {prefix}options",
        "SELECT 1 FROM {prefix}options, information_schema.TABLES",
        "SELECT @@version FROM {prefix}options",
        "SELECT 1 FROM {prefix}posts JOIN (SELECT a FROM `wp_postmeta`) AS j",
    ] {
        assert_eq!(readable(refused, &[]), None, "{refused}");
    }
    let meta = "SELECT meta_value FROM {prefix}usermeta WHERE meta_key = ?";
    let usermeta = Some(Tables::NONE.with(Table::Usermeta));
    assert_eq!(readable(meta, &[Bind::Text("nickname".into())]), usermeta);
    assert_eq!(
        readable(meta, &[Bind::Int(1), Bind::Maybe(None), Bind::Signed(-1)]),
        usermeta
    );
    for secret in [
        "session_tokens",
        "_application_passwords",
        "SESSION_TOKENS ",
        "session%",
        "wp_capabilities",
        "WP_User_Level",
    ] {
        assert_eq!(readable(meta, &[Bind::Text(secret.into())]), None);
        assert_eq!(readable(meta, &[Bind::Bytes(secret.into())]), None);
    }
    assert_eq!(readable("SELECT USER_PASS FROM {prefix}users", &[]), None);
    let like = "SELECT 1 FROM {prefix}usermeta WHERE meta_key LIKE ?";
    assert_eq!(readable(like, &[Bind::Text("%".into())]), None);
    let posts_like = "SELECT 1 FROM {prefix}posts WHERE post_name LIKE ?";
    assert_eq!(
        readable(posts_like, &[Bind::Text("a%".into())]),
        Some(posts)
    );
    assert_eq!(unquoted("a'b\\'c'd''e"), "ade");
}

#[test]
fn a_key_weighs_its_text_and_values() {
    let key = Key::new(
        "SELECT",
        &[
            Bind::Text("ab".into()),
            Bind::Bytes(vec![1]),
            Bind::Int(1),
            Bind::Maybe(Some(1)),
            Bind::Signed(1),
        ],
    );
    assert_eq!(key.weight(), 6 + 5 * BOUND + 3);
}

#[test]
fn settings_follow_the_configuration() {
    let config = ObjectCache {
        on: None,
        size_mib: 2,
        ttl_seconds: 5,
    };
    let stamp = Some(PathBuf::from("/x"));
    let settings = Settings::new(config, Mode::Primary, stamp.clone());
    assert!(settings.on);
    assert_eq!(
        (settings.bytes, settings.ttl, settings.stamp),
        (2 << 20, Duration::from_secs(5), stamp)
    );
    assert!(!Settings::new(config, Mode::Shadow, None).on);
    let environment = Settings::environment();
    let wanted = std::env::var("OBJECT_CACHE").is_ok_and(|v| v == "on");
    assert_eq!(environment.on, wanted);
    assert_eq!(environment.stamp, None);
}

/// Settings go to the sites made before and after; only the time to live
/// changes here, as other tests share the sites.
#[test]
fn configured_settings_go_to_every_site() {
    let mut config = fixture_config();
    config.prefix = hyscribe_config::Prefix::new("configured_").unwrap();
    let before = Site::of(&fixture_config());
    configure(Settings {
        ttl: Duration::from_secs(7),
        ..Settings::environment()
    });
    let site = Site::of(&config);
    let ttls = (site.stats().ttl, before.stats().ttl);
    configure(Settings::environment());
    assert_eq!(ttls, (Duration::from_secs(7), Duration::from_secs(7)));
    assert_eq!(before.stats().ttl, Duration::from_secs(60));
    let stamped = Site::new(settings(true));
    let path = std::env::temp_dir().join(format!("hyscribe-reset-{}", std::process::id()));
    std::fs::write(&path, "x").unwrap();
    stamped.reset(Settings {
        stamp: Some(path.clone()),
        ..settings(true)
    });
    assert_eq!(*lock(&stamped.stamp), stamp_of(&path));
    std::fs::remove_file(&path).unwrap();
    let heard = Arc::new(AtomicU64::new(0));
    let count = Arc::clone(&heard);
    Site::of(&config).listen(Box::new(move |_| {
        count.fetch_add(1, Ordering::SeqCst);
    }));
    let again = config.clone();
    Site::of(&config).listen(Box::new(move |changes| {
        if changes.loud && !changes.options.is_empty() {
            flush(&again);
        }
    }));
    flush(&config);
    assert_eq!(heard.load(Ordering::SeqCst), 1);
    let mut nested = Changes::everything();
    nested.option("blogname");
    Site::of(&config).changed(&nested);
    assert_eq!(heard.load(Ordering::SeqCst), 3);
}

#[test]
fn the_least_recently_used_go_first() {
    let mut store = Store::default();
    for (n, weight) in [(1, 10), (2, 20), (3, 30)] {
        let entry = Entry {
            records: Arc::from(Vec::new()),
            generation: 0,
            born: Instant::now(),
            weight,
        };
        store.entries.insert(Key::new("k", &[Bind::Int(n)]), entry);
        store.bytes += weight;
    }
    store.entries.to_back(&Key::new("k", &[Bind::Int(1)]));
    assert_eq!(store.evict(60), 0);
    assert_eq!(store.evict(40), 1);
    assert_eq!(store.bytes, 40);
    assert!(store.entries.contains_key(&Key::new("k", &[Bind::Int(1)])));
    store.remove(&Key::new("absent", &[]));
    assert_eq!(store.bytes, 40);
    store.clear();
    assert_eq!((store.entries.len(), store.bytes), (0, 0));
}

/// Answers are kept, answered again, dropped when their tables change,
/// and never kept when a table changed while the statement ran.
#[tokio::test]
async fn reads_are_answered_until_their_tables_change() {
    let db = cached(settings(true)).await;
    let read = || sql("SELECT ID FROM {prefix}posts WHERE ID = 1");
    let first = db.all(read()).await.unwrap();
    let again = db.all(read()).await.unwrap();
    assert!(Arc::ptr_eq(&first, &again));
    let stats = db.cache_stats();
    assert_eq!((stats.hits, stats.misses, stats.entries), (1, 1, 1));
    assert!(stats.bytes > ENTRY);

    let mut options = Changes::default();
    options.option("blogname");
    db.site.changed(&options);
    assert!(Arc::ptr_eq(&first, &db.all(read()).await.unwrap()));
    let mut posts = Changes::default();
    posts.unnamed(Table::Posts);
    db.site.changed(&posts);
    let bytes = db.cache_stats().bytes;
    let fresh = db.all(read()).await.unwrap();
    assert!(!Arc::ptr_eq(&first, &fresh));
    let stats = db.cache_stats();
    assert_eq!((stats.entries, stats.bytes), (1, bytes));

    let tables = Tables::NONE.with(Table::Posts);
    let key = Key::new("SELECT 2", &[]);
    let before = db.site.before(tables);
    db.site.changed(&posts);
    db.site.store(key, tables, before, Arc::clone(&fresh));
    assert!(db.site.lookup(&Key::new("SELECT 2", &[]), tables).is_none());
    assert_eq!(db.cache_stats().entries, 1);

    db.flush();
    let stats = db.cache_stats();
    assert_eq!((stats.entries, stats.bytes), (0, 0));
    db.all(sql("SELECT VERSION() AS v")).await.unwrap();
    assert_eq!(db.cache_stats().refused, 1);
    assert!(
        db.all(sql("SELECT nothing FROM {prefix}posts"))
            .await
            .is_err()
    );
}

#[tokio::test]
async fn an_answer_older_than_its_time_to_live_is_read_again() {
    static NOW: LazyLock<Instant> = LazyLock::new(Instant::now);
    static LATER: AtomicU64 = AtomicU64::new(0);
    fn clock() -> Instant {
        *NOW + Duration::from_secs(LATER.load(Ordering::SeqCst))
    }
    let db = cached(Settings {
        clock,
        ..settings(true)
    })
    .await;
    let read = || sql("SELECT ID FROM {prefix}posts WHERE ID = 1");
    let first = db.all(read()).await.unwrap();
    LATER.store(60, Ordering::SeqCst);
    assert!(Arc::ptr_eq(&first, &db.all(read()).await.unwrap()));
    LATER.store(61, Ordering::SeqCst);
    assert!(!Arc::ptr_eq(&first, &db.all(read()).await.unwrap()));
}

#[tokio::test]
async fn nothing_is_kept_when_off_or_too_large() {
    let db = cached(settings(false)).await;
    let read = || sql("SELECT ID FROM {prefix}posts WHERE ID = 1");
    db.all(read()).await.unwrap();
    db.all(read()).await.unwrap();
    assert_eq!(
        db.cache_stats(),
        Stats {
            size: 1 << 20,
            ttl: Duration::from_secs(60),
            ..Stats::default()
        }
    );

    let db = cached(Settings {
        bytes: 16 * (ENTRY + 400),
        ..settings(true)
    })
    .await;
    db.all(sql("SELECT post_content FROM {prefix}posts"))
        .await
        .unwrap();
    let stats = db.cache_stats();
    assert_eq!((stats.entries, stats.refused), (0, 1));
    for id in 1..=100 {
        let mut read = sql("SELECT ID FROM {prefix}posts WHERE ID = ?");
        read.bind(Bind::Int(id));
        db.all(read).await.unwrap();
    }
    let stats = db.cache_stats();
    assert!(stats.evicted > 0 && stats.bytes <= stats.size, "{stats:?}");
}

/// Another process's write, through the stamp file, empties the cache;
/// this process's own writes replace the file without emptying it twice.
#[tokio::test]
async fn the_stamp_file_carries_writes_between_processes() {
    let dir = std::env::temp_dir().join(format!("hyscribe-stamp-{}", std::process::id()));
    let path = dir.join("cache").join("object-cache.stamp");
    let db = cached(Settings {
        stamp: Some(path.clone()),
        ..settings(true)
    })
    .await;
    let read = || sql("SELECT ID FROM {prefix}posts WHERE ID = 1");
    db.all(read()).await.unwrap();
    db.refresh();
    assert_eq!(db.cache_stats().entries, 1);
    let mut options = Changes::default();
    options.option("blogname");
    db.site.changed(&options);
    assert!(path.exists());
    db.all(read()).await.unwrap();
    assert_eq!(db.cache_stats().hits, 1);

    let other = Site::new(Settings {
        stamp: Some(path.clone()),
        ..settings(true)
    });
    other.changed(&options);
    assert_eq!(db.outside_writes(), 1);
    assert_eq!(db.outside_writes(), 1);
    assert_eq!(db.cache_stats().entries, 0);
    // Seen by this process's own commit first, it still counts.
    other.changed(&options);
    db.site.changed(&options);
    assert_eq!(db.outside_writes(), 2);
    db.all(read()).await.unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
    db.all(read()).await.unwrap();
    assert_eq!(db.cache_stats().entries, 1);

    let blocked = Site::new(Settings {
        stamp: Some(dir.join("file").join("stamp")),
        ..settings(true)
    });
    std::fs::write(&dir, "not a folder").unwrap();
    blocked.changed(&options);
    std::fs::remove_file(&dir).unwrap();
    assert_eq!(
        write_stamp(Path::new("/"), &None, &Pending::default()),
        None
    );
}

/// The stamp is written and looked at with the object cache off as well, so
/// a write of another process is counted either way.
#[tokio::test]
async fn another_process_s_write_is_counted_with_the_cache_off() {
    let dir = std::env::temp_dir().join(format!("hyscribe-stamp-off-{}", std::process::id()));
    let path = dir.join("cache").join("object-cache.stamp");
    let off = || Settings {
        stamp: Some(path.clone()),
        ..settings(false)
    };
    let db = cached(off()).await;
    let other = Site::new(off());
    let mut options = Changes::default();
    options.option("blogname");
    assert_eq!(db.outside_writes(), 0);
    other.changed(&options);
    assert_eq!(db.outside_writes(), 1);
    db.site.changed(&options);
    assert_eq!(db.outside_writes(), 1);
    // An action over the same site counts the same.
    other.changed(&options);
    let config = hyscribe_testkit::fixture_database();
    let opened = crate::write::Writer::open(&config, hyscribe_config::Mode::Primary).await;
    let mut writer = opened.unwrap().unwrap();
    writer.site = Arc::clone(&db.site);
    assert_eq!(writer.begin().await.unwrap().outside_writes(), 2);
    // An action and a page view count the extensions' writes together.
    writer.begin().await.unwrap().written().write("one");
    assert_eq!(db.written().of("one"), 1);
    assert_eq!(db.outside_writes(), 2);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// The answer decides too: a secret's row or column is never kept, however
/// the statement named it, on either engine's collation.
#[tokio::test]
async fn an_answer_holding_a_secret_is_never_kept() {
    let db = cached(settings(true)).await;
    let made = "SELECT REPLACE(?, 'x', '') AS meta_key FROM {prefix}posts LIMIT 1";
    let option = "SELECT REPLACE(?, 'x', '') AS OPTION_NAME FROM {prefix}posts LIMIT 1";
    let plain = "SELECT REPLACE(?, 'x', '') AS User_Pa FROM {prefix}posts LIMIT 1";
    for (text, bind) in [
        (made, "SESxSION_tokens "),
        (option, "_applicxation_passwords"),
        (made, "wp_capabilitiexs"),
        (made, "wp_user_lexvel"),
        (plain, "y"),
    ] {
        let mut sql = sql(text);
        sql.bind(Bind::Text(bind.into()));
        db.all(sql).await.unwrap();
    }
    let stats = db.cache_stats();
    assert_eq!((stats.entries, stats.refused), (1, 4), "{stats:?}");
    let rows = sqlx::query("SELECT 1 AS `User_Pass`, NULL AS meta_key")
        .fetch_all(&db.pool)
        .await
        .unwrap();
    assert!(holds_secret(&Record::all(&rows)));
    let rows = sqlx::query("SELECT 'blogname' AS option_name, NULL AS meta_key")
        .fetch_all(&db.pool)
        .await
        .unwrap();
    assert!(!holds_secret(&Record::all(&rows)));
}

/// A process's own commit never hides another's: the writer checks the
/// stamp under the writers' lock before it replaces it.
#[tokio::test]
async fn a_commit_does_not_hide_another_process_s_commit() {
    let dir = std::env::temp_dir().join(format!("hyscribe-turns-{}", std::process::id()));
    let stamped = || Settings {
        stamp: Some(dir.join("object-cache.stamp")),
        ..settings(true)
    };
    let service = cached(stamped()).await;
    let cron = Site::new(stamped());
    let read = || sql("SELECT ID FROM {prefix}posts WHERE ID = 1");
    service.all(read()).await.unwrap();
    let mut posts = Changes::default();
    posts.unnamed(Table::Posts);
    cron.changed(&posts);
    let mut options = Changes::default();
    options.option("blogname");
    service.site.changed(&options);
    assert_eq!(service.cache_stats().entries, 0);
    service.all(read()).await.unwrap();
    assert_eq!(service.cache_stats().hits, 0);
    assert!(dir.join("object-cache.lock").exists());
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A site's own settings take over until given back to the process's.
#[tokio::test]
async fn a_site_runs_with_its_own_settings_until_given_back() {
    let db = cached(settings(false)).await;
    db.configure_cache(Some(settings(true)));
    assert!(db.cache_stats().on);
    db.configure_cache(None);
    assert_eq!(db.cache_stats().on, process().on);
}

/// An entry of exactly a sixteenth of the size is kept; one byte more is not.
#[tokio::test]
async fn an_entry_of_a_sixteenth_of_the_size_is_kept() {
    let read = || sql("SELECT ID FROM {prefix}posts WHERE ID = 1");
    let measure = cached(settings(true)).await;
    measure.all(read()).await.unwrap();
    let weight = measure.cache_stats().bytes;
    for (bytes, kept) in [(16 * weight, 1), (16 * weight - 1, 0)] {
        let db = cached(Settings {
            bytes,
            ..settings(true)
        })
        .await;
        db.all(read()).await.unwrap();
        assert_eq!(db.cache_stats().entries, kept, "{bytes}");
    }
}

/// A stamp replaced with the same time and length is still told apart.
#[cfg(unix)]
#[test]
fn a_stamp_replaced_alike_is_another() {
    let dir = std::env::temp_dir().join(format!("hyscribe-alike-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("stamp");
    std::fs::write(&path, "1").unwrap();
    let modified = std::fs::metadata(&path).unwrap().modified().unwrap();
    let before = stamp_of(&path).unwrap();
    let temp = dir.join("temp");
    std::fs::write(&temp, "2").unwrap();
    std::fs::File::options()
        .write(true)
        .open(&temp)
        .unwrap()
        .set_modified(modified)
        .unwrap();
    std::fs::rename(&temp, &path).unwrap();
    let after = stamp_of(&path).unwrap();
    assert_eq!(before.map(|s| (s.0, s.1)), after.map(|s| (s.0, s.1)));
    assert_ne!(before, after);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// The autoloaded options are kept without the role definitions, with the
/// cache on and off, and decoded again only when the answer is read again.
#[tokio::test]
async fn role_definitions_are_never_kept_with_the_autoloaded_options() {
    let plain = crate::tests::fixture().await;
    let db = cached(settings(true)).await;
    let expected = plain.autoload_options().await.unwrap();
    assert!(!expected.contains_key("wp_user_roles"));
    assert!(expected.contains_key("blogname"));
    let first = db.autoload_options().await.unwrap();
    assert_eq!(first, expected);
    let stats = db.cache_stats();
    let again = db.autoload_options().await.unwrap();
    assert!(Arc::ptr_eq(&first, &again));
    assert_eq!(db.cache_stats().hits, stats.hits + 1);
    db.flush();
    let read = db.autoload_options().await.unwrap();
    assert!(!Arc::ptr_eq(&first, &read));
    assert_eq!(read, expected);
    let off = cached(settings(false)).await;
    let read = off.autoload_options().await.unwrap();
    assert_eq!(read, expected);
    assert!(!Arc::ptr_eq(&read, &off.autoload_options().await.unwrap()));
    let meta = "SELECT option_value FROM {prefix}options WHERE option_name = ?";
    assert_eq!(readable(meta, &[Bind::Text("WP_USER_ROLES ".into())]), None);
}

/// No answer is kept while a commit whose end was not seen may still land,
/// however long ago it began.
#[test]
fn answers_wait_while_a_commit_may_land() {
    static START: LazyLock<Instant> = LazyLock::new(Instant::now);
    static LATER: AtomicU64 = AtomicU64::new(0);
    fn clock() -> Instant {
        *START + Duration::from_secs(LATER.load(Ordering::SeqCst))
    }
    let site = Site::new(Settings {
        clock,
        ..settings(true)
    });
    let tables = Tables::NONE.with(Table::Posts);
    let keep = |n: u64| {
        let key = Key::new("SELECT", &[Bind::Int(n)]);
        site.store(key, tables, site.before(tables), Arc::from(Vec::new()));
        site.stats().entries
    };
    site.hold();
    site.hold();
    assert_eq!(keep(1), 0);
    LATER.store(600, Ordering::SeqCst);
    assert_eq!(keep(2), 0);
    site.settle();
    assert_eq!(keep(3), 0);
    site.settle();
    assert_eq!(keep(4), 1);
}

/// A stamp whose folder is a file cannot be read, which is not idle.
#[test]
fn only_a_missing_stamp_is_idle() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(stamp_of(&dir.path().join("stamp")), Ok(None));
    let file = dir.path().join("file");
    std::fs::write(&file, "").unwrap();
    assert!(stamp_of(&file.join("stamp")).is_err());
}

/// The mark before a commit forgets nothing of this process's; the answer
/// to the commit, and an announcement, forget what changed.
#[test]
fn only_a_settled_change_is_forgotten() {
    let dir = tempfile::tempdir().unwrap();
    let site = Site::new(Settings {
        stamp: Some(dir.path().join("stamp")),
        ..settings(true)
    });
    let posts = Tables::NONE.with(Table::Posts);
    let mut changes = Changes::default();
    changes.unnamed(Table::Posts);
    let path = site.sending(&changes).unwrap().unwrap();
    assert_eq!(site.generation(posts), 0);
    site.answered(&changes, &path);
    assert_eq!(site.generation(posts), 1);
    site.changed(&changes);
    assert_eq!(site.generation(posts), 2);
}

/// Each stamp is dated past the last, to the nanosecond, even when the
/// last is dated ahead of the clock.
#[test]
fn each_stamp_is_dated_past_the_last() {
    let dir = std::env::temp_dir().join(format!("hyscribe-dated-{}", std::process::id()));
    let path = dir.join("stamp");
    let first = write_stamp(&path, &None, &Pending::default());
    let second = write_stamp(&path, &first, &Pending::default());
    let time = |stamp: &Stamp| stamp.and_then(|(modified, _, _)| modified).unwrap();
    assert!(time(&second) > time(&first));
    let ahead = SystemTime::now() + Duration::from_secs(3600);
    let after = write_stamp(&path, &Some((Some(ahead), 0, 0)), &Pending::default());
    assert_eq!(time(&after), ahead + Duration::from_nanos(1));
    std::fs::remove_dir_all(&dir).unwrap();
}

/// The stamp's folder, the stamp and the writers' lock are the service's
/// alone, whatever the umask.
#[cfg(unix)]
#[test]
fn the_stamp_is_its_owner_s_alone() {
    use std::os::unix::fs::PermissionsExt;
    hyscribe_testkit::clear_umask();
    let dir = std::env::temp_dir().join(format!("hyscribe-modes-{}", std::process::id()));
    let path = dir.join("cache").join("object-cache.stamp");
    assert!(writers_turn(&path).is_some());
    // A temporary file left by an earlier process of this id, wider than
    // 0600 or a link to another file, is removed and made new.
    let temp = path.with_extension(format!("{}.tmp", std::process::id()));
    let target = dir.join("target");
    std::fs::write(&target, "theirs").unwrap();
    std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o644)).unwrap();
    std::os::unix::fs::symlink(&target, &temp).unwrap();
    assert!(write_stamp(&path, &None, &Pending::default()).is_some());
    let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
    assert!(
        std::fs::symlink_metadata(&path)
            .unwrap()
            .file_type()
            .is_file()
    );
    assert_eq!(std::fs::read(&target).unwrap(), b"theirs");
    assert_eq!(mode(&target), 0o644);
    std::fs::write(&temp, "left").unwrap();
    std::fs::set_permissions(&temp, std::fs::Permissions::from_mode(0o644)).unwrap();
    assert!(write_stamp(&path, &None, &Pending::default()).is_some());
    assert_eq!(mode(&dir.join("cache")), 0o700);
    assert_eq!(
        (mode(&path), mode(&path.with_extension("lock"))),
        (0o600, 0o600)
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

/// The decoded options leave with the answer they came from.
mod decoded_options {
    use super::*;

    fn decode(_: &[Record]) -> Result<Options, ()> {
        Ok(Options::new())
    }

    fn kept(site: &Site) -> bool {
        lock(&site.alloptions).is_some()
    }

    fn tables() -> Tables {
        Tables::NONE.with(Table::Options)
    }

    fn key(n: u64) -> Key {
        Key::new("SELECT", &[Bind::Int(n)])
    }

    /// Stores an answer under `n` as a read does and decodes its options
    /// from the one reference that read holds.
    fn read(site: &Site, n: u64) -> Arc<Options> {
        let records: Arc<[Record]> = Arc::from(Vec::new());
        site.store(
            key(n),
            tables(),
            site.before(tables()),
            Arc::clone(&records),
        );
        site.alloptions(records, decode).unwrap()
    }

    /// Decodes the options of an answer the store does not hold.
    fn unstored(site: &Site) -> Arc<Options> {
        site.alloptions(Arc::from(Vec::new()), decode).unwrap()
    }

    #[test]
    fn a_flush_clears_them() {
        let site = Site::new(settings(true));
        read(&site, 1);
        assert!(kept(&site));
        site.changed(&Changes::everything());
        assert!(!kept(&site));
    }

    #[test]
    fn a_site_configured_off_holds_none() {
        let site = Site::new(settings(true));
        read(&site, 1);
        assert!(kept(&site));
        site.configure(Some(settings(false)));
        assert!(!kept(&site));
        unstored(&site);
        assert!(!kept(&site));
    }

    #[test]
    fn an_answer_the_store_refused_is_not_kept() {
        let site = Site::new(Settings {
            bytes: 16,
            ..settings(true)
        });
        read(&site, 1);
        assert_eq!(site.stats().refused, 1);
        assert!(!kept(&site));
    }

    #[test]
    fn eviction_drops_them() {
        let site = Site::new(Settings {
            bytes: 3200,
            ..settings(true)
        });
        read(&site, 0);
        assert!(kept(&site));
        let mut n = 1;
        while site.stats().evicted == 0 {
            let records = Arc::from(Vec::new());
            site.store(key(n), tables(), site.before(tables()), records);
            n += 1;
        }
        assert!(!kept(&site));
    }

    #[test]
    fn expiry_drops_them() {
        static START: LazyLock<Instant> = LazyLock::new(Instant::now);
        static LATER: AtomicU64 = AtomicU64::new(0);
        fn clock() -> Instant {
            *START + Duration::from_secs(LATER.load(Ordering::SeqCst))
        }
        let site = Site::new(Settings {
            clock,
            ..settings(true)
        });
        read(&site, 1);
        assert!(kept(&site));
        LATER.store(61, Ordering::SeqCst);
        assert!(site.lookup(&key(1), tables()).is_none());
        assert!(!kept(&site));
    }

    #[test]
    fn the_same_answer_is_reused_and_another_replaces_it() {
        let site = Site::new(settings(true));
        let first = read(&site, 1);
        let again = site.lookup(&key(1), tables()).unwrap();
        let reused = site.alloptions(again, decode).unwrap();
        assert!(Arc::ptr_eq(&first, &reused));
        let other = read(&site, 2);
        assert!(!Arc::ptr_eq(&first, &other));
    }

    /// Decoding holds no lock, so a decoder may itself ask for options.
    #[test]
    fn decoding_holds_no_lock() {
        let site = Site::new(settings(false));
        let options = site
            .alloptions(Arc::from(Vec::new()), |_| {
                unstored(&site);
                Ok::<_, ()>(Options::new())
            })
            .unwrap();
        assert!(options.is_empty());
    }

    #[test]
    fn a_failed_decode_keeps_nothing() {
        let site = Site::new(settings(true));
        read(&site, 1);
        let failed = site.alloptions(Arc::from(Vec::new()), |_| Err("no"));
        assert_eq!(failed.unwrap_err(), "no");
        assert!(kept(&site));
        site.changed(&Changes::everything());
        let failed = site.alloptions(Arc::from(Vec::new()), |_| Err("no"));
        assert!(failed.is_err());
        assert!(!kept(&site));
    }
}

/// A link planted at the lock's path is not followed: no file is made at its
/// target, and a file already there is not locked.
#[cfg(unix)]
#[test]
fn the_writers_lock_does_not_follow_a_link() {
    let dir = tempfile::tempdir().unwrap();
    let dir = dir.path();
    let path = dir.join("cache").join("object-cache.stamp");
    std::fs::create_dir_all(dir.join("cache")).unwrap();
    let lock = path.with_extension("lock");
    let target = dir.join("target");
    std::os::unix::fs::symlink(&target, &lock).unwrap();
    assert!(writers_turn(&path).is_none());
    assert!(!target.exists());
    std::fs::write(&target, "kept").unwrap();
    assert!(writers_turn(&path).is_none());
    assert_eq!(std::fs::read(&target).unwrap(), b"kept");
    std::fs::remove_file(&lock).unwrap();
    assert!(writers_turn(&path).is_some());
    assert!(writers_turn(&path).is_some());
}

fn posts_changes() -> Changes {
    let mut changes = Changes::default();
    changes.unnamed(Table::Posts);
    changes
}

/// A stamp of a length that is neither empty nor the counts' holds every
/// table, as one that cannot be read, and the next commit replaces it.
#[test]
fn a_stamp_of_an_unknown_length_holds_every_table_until_a_write_heals_it() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("stamp");
    let options = Tables::NONE.with(Table::Options);
    let at = |path: &Path| {
        let settings = Settings {
            stamp: Some(path.to_path_buf()),
            ..settings(true)
        };
        Site::new(settings).waiting(options)
    };
    std::fs::write(&path, "short").unwrap();
    assert!(at(&path));
    std::fs::write(&path, "").unwrap();
    assert!(!at(&path));
    let site = Site::new(Settings {
        stamp: Some(path.clone()),
        ..settings(true)
    });
    std::fs::write(&path, "short").unwrap();
    let marked = site.sending(&posts_changes()).unwrap().unwrap();
    assert!(
        Site::new(Settings {
            stamp: Some(path.clone()),
            ..settings(true)
        })
        .waiting(options)
    );
    site.answered(&posts_changes(), &marked);
    let len = std::fs::metadata(&path).unwrap().len();
    assert!(len > 5, "a valid stamp of its own");
    site.flushed();
    assert_eq!(std::fs::metadata(&path).unwrap().len(), 0);
}

/// A commit answered after the stamp was deleted still writes a stamp, so
/// the other processes forget.
#[test]
fn an_answer_after_the_stamp_was_deleted_is_still_told() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("stamp");
    let settings = Settings {
        stamp: Some(path.clone()),
        ..settings(true)
    };
    let (service, writer) = (Site::new(settings.clone()), Site::new(settings));
    let changes = posts_changes();
    let marked = writer.sending(&changes).unwrap().unwrap();
    std::fs::remove_file(&path).unwrap();
    service.refresh();
    assert!(!service.unsettled());
    writer.answered(&changes, &marked);
    assert!(path.exists());
    let before = service.generation(Tables::NONE.with(Table::Posts));
    service.refresh();
    assert_eq!(
        service.generation(Tables::NONE.with(Table::Posts)),
        before + 1
    );
}

/// A flush clears the marks of commits that never got an answer.
#[test]
fn a_flush_clears_the_marks() {
    let dir = tempfile::tempdir().unwrap();
    let shared = Settings {
        stamp: Some(dir.path().join("stamp")),
        ..settings(true)
    };
    let (service, writer) = (Site::new(shared.clone()), Site::new(shared));
    writer.sending(&posts_changes()).unwrap();
    service.refresh();
    assert!(service.unsettled());
    writer.flushed();
    service.refresh();
    assert!(!service.unsettled());
    let off = Site::new(Settings {
        stamp: None,
        ..settings(true)
    });
    off.flushed();
}

/// A stamp that cannot be read is read again at the next look.
#[cfg(unix)]
#[test]
fn an_unreadable_stamp_is_read_again() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("stamp");
    let site = Site::new(Settings {
        stamp: Some(path.clone()),
        ..settings(true)
    });
    site.sending(&posts_changes()).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o000)).unwrap();
    if std::fs::File::open(&path).is_ok() {
        return;
    }
    let other = Site::new(Settings {
        stamp: Some(path.clone()),
        ..settings(true)
    });
    let options = Tables::NONE.with(Table::Options);
    assert!(other.waiting(options));
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
    other.refresh();
    assert!(!other.waiting(options));
}

/// A wall clock a test moves, one for each test.
macro_rules! wall {
    ($name:ident) => {
        mod $name {
            use std::sync::atomic::{AtomicU64, Ordering};
            use std::time::{Duration, SystemTime};
            static AT: AtomicU64 = AtomicU64::new(1_000_000_000);
            pub fn now() -> SystemTime {
                SystemTime::UNIX_EPOCH + Duration::from_millis(AT.load(Ordering::SeqCst))
            }
            pub fn set(millis: u64) {
                AT.store(millis, Ordering::SeqCst);
            }
        }
    };
}

/// Two sites of one stamp on the wall clock `now`.
fn pair(dir: &Path, now: fn() -> SystemTime) -> (Site, Site) {
    let settings = Settings {
        stamp: Some(dir.join("stamp")),
        wall: now,
        ..settings(true)
    };
    (Site::new(settings.clone()), Site::new(settings))
}

fn keep(site: &Site, n: u64) -> bool {
    let tables = Tables::NONE.with(Table::Posts);
    let key = || Key::new("SELECT", &[Bind::Int(n)]);
    site.store(key(), tables, site.before(tables), Arc::from(Vec::new()));
    site.lookup(&key(), tables).is_some()
}

wall!(ending);

/// A mark holds its table for the hold only, and the first look past it
/// forgets what was cached before the commit, which may have landed.
#[test]
fn a_mark_ends_by_itself() {
    let dir = tempfile::tempdir().unwrap();
    let (service, writer) = pair(dir.path(), ending::now);
    let hold = HOLD;
    let start = 1_000_000_000;
    assert!(keep(&service, 1));
    writer.sending(&posts_changes()).unwrap();
    service.refresh();
    assert!(service.unsettled());
    assert!(!keep(&service, 2));
    ending::set(start + hold - 1);
    service.refresh();
    assert!(service.unsettled());
    assert_eq!(service.outside(), 1);
    ending::set(start + hold);
    service.refresh();
    assert!(!service.unsettled());
    // The commit may have landed, so it counts as an outside write, once.
    assert_eq!(service.outside(), 2);
    assert_eq!(service.outside(), 2);
    assert!(
        service
            .lookup(
                &Key::new("SELECT", &[Bind::Int(1)]),
                Tables::NONE.with(Table::Posts)
            )
            .is_none()
    );
    assert!(keep(&service, 3));
    let restarted = Site::new(Settings {
        stamp: Some(dir.path().join("stamp")),
        wall: ending::now,
        ..settings(true)
    });
    assert!(!restarted.unsettled());
}

wall!(restarting);

/// A mark made after the hold ran out starts the count again at 1, so one
/// answer settles it.
#[test]
fn a_mark_after_the_hold_starts_at_one() {
    let dir = tempfile::tempdir().unwrap();
    let (service, writer) = pair(dir.path(), restarting::now);
    let changes = posts_changes();
    writer.sending(&changes).unwrap();
    restarting::set(1_000_000_000 + HOLD + 1);
    let path = writer.sending(&changes).unwrap().unwrap();
    writer.answered(&changes, &path);
    service.refresh();
    assert!(!service.unsettled());
}

wall!(behind);

/// A clock set back leaves no hold longer than the hold from the first look.
#[test]
fn a_clock_set_back_holds_no_longer() {
    let dir = tempfile::tempdir().unwrap();
    let (service, writer) = pair(dir.path(), behind::now);
    writer.sending(&posts_changes()).unwrap();
    let back = 1_000_000_000 - 100 * HOLD;
    behind::set(back);
    service.refresh();
    assert!(service.unsettled());
    behind::set(back + HOLD);
    service.refresh();
    assert!(!service.unsettled());
}

/// The count and end of each table's mark in the stamp, in [`Table::ALL`]'s
/// order.
fn marks(dir: &Path) -> Vec<(u32, u64)> {
    let bytes = std::fs::read(dir.join("stamp")).unwrap();
    let (marks, _) = bytes.as_chunks::<12>();
    marks
        .iter()
        .map(|mark| (count_of(mark), end_of(mark)))
        .collect()
}

/// The mark of the posts table in the stamp.
fn posts_mark(dir: &Path) -> (u32, u64) {
    let marks = marks(dir);
    let at = Table::ALL
        .iter()
        .position(|t| posts_changes().tables.contains(*t));
    marks[at.unwrap()]
}

wall!(counting);

/// A mark made while the table is held counts one more and holds for the
/// hold from the new mark; one made exactly when the hold ends starts again
/// at 1.
#[test]
fn a_mark_while_held_counts_and_one_at_its_end_restarts() {
    let dir = tempfile::tempdir().unwrap();
    let (_, writer) = pair(dir.path(), counting::now);
    let changes = posts_changes();
    let start = 1_000_000_000;
    writer.sending(&changes).unwrap();
    assert_eq!(posts_mark(dir.path()), (1, start + HOLD));
    counting::set(start + 1);
    writer.sending(&changes).unwrap();
    assert_eq!(posts_mark(dir.path()), (2, start + 1 + HOLD));
    counting::set(start + 1 + HOLD);
    writer.sending(&changes).unwrap();
    assert_eq!(posts_mark(dir.path()), (1, start + 1 + 2 * HOLD));
}

wall!(healing);

/// A stamp that cannot be told holds every table for the hold from the
/// look that found it, and the tables a commit leaves alone keep that.
#[test]
fn an_unknown_stamp_holds_the_other_tables_for_the_hold() {
    let dir = tempfile::tempdir().unwrap();
    let (_, writer) = pair(dir.path(), healing::now);
    let start = 2_000_000_000;
    healing::set(start);
    std::fs::write(dir.path().join("stamp"), "short").unwrap();
    let changes = posts_changes();
    writer.sending(&changes).unwrap();
    let marks = marks(dir.path());
    assert_eq!(marks.len(), Table::ALL.len());
    for (table, mark) in Table::ALL.into_iter().zip(marks) {
        let held = changes.tables.contains(table);
        assert_eq!(mark, (if held { 2 } else { 1 }, start + HOLD), "{table:?}");
    }
}

wall!(edge);

/// A hold counts as over at the instant it ends: a look at that instant
/// waits for nothing, though the site last looked before.
#[test]
fn a_hold_is_over_at_its_end() {
    let dir = tempfile::tempdir().unwrap();
    let (service, writer) = pair(dir.path(), edge::now);
    let posts = Tables::NONE.with(Table::Posts);
    writer.sending(&posts_changes()).unwrap();
    service.refresh();
    assert!(service.waiting(posts));
    edge::set(1_000_000_000 + HOLD - 1);
    assert!(service.waiting(posts));
    edge::set(1_000_000_000 + HOLD);
    assert!(!service.waiting(posts));
}

/// A table is held while its count is over 0 and its end is ahead, and
/// never for longer than a hold from now.
#[test]
fn a_table_is_held_only_while_counted_and_ahead() {
    let now = 5_000;
    let held = |count, end| {
        let mut counts = Pending::default();
        counts[0] = entry(count, end);
        until_of(&counts, now)[0]
    };
    assert_eq!(held(1, now + 1), now + 1);
    assert_eq!(held(1, now), 0);
    assert_eq!(held(1, now - 1), 0);
    assert_eq!(held(0, now + 1), 0);
    assert_eq!(held(0, now), 0);
    assert_eq!(held(1, now + HOLD + 1), now + HOLD);
    assert_eq!(held(1, now + HOLD), now + HOLD);
    assert_eq!(until_of(&Pending::default(), now), Until::default());
}

/// A stamp longer than the counts is of an unknown length, even though its
/// first bytes could be read: every table is held for a hold from now.
#[test]
fn a_stamp_of_another_length_holds_every_table() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("stamp");
    let now = 7_000;
    let size = size_of::<Pending>();
    let mut counts = Pending::default();
    counts[0] = entry(1, now + 1);
    let mut bytes = counts.as_flattened().to_vec();
    bytes.push(0);
    std::fs::write(&path, &bytes).unwrap();
    assert_eq!(observe(&path, now).1, [now + HOLD; Table::ALL.len()]);
    std::fs::write(&path, &bytes[..size - 1]).unwrap();
    assert_eq!(observe(&path, now).1, [now + HOLD; Table::ALL.len()]);
    std::fs::write(&path, &bytes[..size]).unwrap();
    let until = observe(&path, now).1;
    assert_eq!(until[0], now + 1);
    assert_eq!(until[1], 0);
}

/// A stamp that cannot be replaced, here a folder in its place, fails the
/// mark of a commit and makes an answer forget everything.
#[test]
fn a_stamp_that_cannot_be_replaced_is_not_marked() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("stamp");
    std::fs::create_dir(&path).unwrap();
    assert_eq!(write_stamp(&path, &None, &Pending::default()), None);
    let site = Site::new(Settings {
        stamp: Some(path.clone()),
        ..settings(true)
    });
    let changes = posts_changes();
    assert!(site.sending(&changes).is_err());
    let posts = Tables::NONE.with(Table::Posts);
    let before = site.generation(posts);
    site.answered(&changes, &path);
    assert_eq!(site.generation(posts), before + 1);
}

/// A clear over a stamp that cannot be told replaces it with an empty one,
/// holding no table.
#[test]
fn a_clear_over_a_damaged_stamp_leaves_it_idle() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("stamp");
    std::fs::write(&path, "short").unwrap();
    let site = Site::new(Settings {
        stamp: Some(path.clone()),
        ..settings(true)
    });
    site.flushed();
    assert_eq!(std::fs::metadata(&path).unwrap().len(), 0);
    assert!(!site.waiting(Tables::ALL));
}

/// An extension's writes count for it alone, a table change for each, and
/// one site's for no other.
#[test]
fn the_extensions_writes_are_counted_for_their_site() {
    let site = Site::new(settings(false));
    site.written.write("one");
    site.written.write("one");
    site.written.change();
    let of = |site: &Site| ["one", "two"].map(|slug| site.written.of(slug));
    assert_eq!(of(&site), [3, 1]);
    assert_eq!(of(&Site::new(settings(false))), [0, 0]);
}
