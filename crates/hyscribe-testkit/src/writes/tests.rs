// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;

/// The number of changes the object cache of `db`'s site hears from now on.
async fn heard(db: &hyscribe_config::Database) -> std::sync::Arc<std::sync::atomic::AtomicUsize> {
    let count = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let kept = std::sync::Arc::clone(&count);
    let site = hyscribe_db::Db::connect(db).await.unwrap();
    site.on_change(Box::new(move |changes| {
        assert_eq!(*changes, hyscribe_db::cache::Changes::everything());
        kept.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    }));
    count
}

/// The scratch database loads, and a database that cannot take the
/// fixture, or cannot be reached, is an error. Each load, even one that
/// fails part way, empties the object cache of its database.
#[tokio::test]
async fn the_default_install_loads_afresh() {
    let saves = hyscribe_config::Database {
        name: "wordpress_saves".into(),
        ..crate::fixture_database()
    };
    let loads = heard(&saves).await;
    load_default_install(&saves).await.unwrap();
    assert_eq!(loads.load(std::sync::atomic::Ordering::SeqCst), 1);
    let read_only = hyscribe_config::Database {
        user: "wordpress_read".into(),
        name: "wordpress".into(),
        ..saves.clone()
    };
    let refused = heard(&read_only).await;
    assert!(load_default_install(&read_only).await.is_err());
    let closed = hyscribe_config::Database {
        port: 1,
        ..saves.clone()
    };
    assert!(load_default_install(&closed).await.is_err());
    // The Theme Test Data, with the terms of one name told apart: after the
    // default install, as both load into the one scratch database.
    let dump = std::fs::read_to_string(THEME_TEST_DATA).unwrap();
    load_theme_test_data(&saves, &dump).await.unwrap();
    assert!(load_theme_test_data(&read_only, &dump).await.is_err());
    assert!(load_theme_test_data(&closed, &dump).await.is_err());
    // Its RSS blocks then read the test site.
    point_feeds_at_test_site(&saves).await.unwrap();
    assert!(point_feeds_at_test_site(&read_only).await.is_err());
    assert!(point_feeds_at_test_site(&closed).await.is_err());
    assert_eq!(loads.load(std::sync::atomic::Ordering::SeqCst), 3);
    assert_eq!(refused.load(std::sync::atomic::Ordering::SeqCst), 3);
}

/// An install that is not in the fixtures, or a database that refuses it, is an error.
#[tokio::test]
async fn an_install_that_cannot_load_is_an_error() {
    let closed = hyscribe_config::Database {
        port: 1,
        ..crate::fixture_database()
    };
    let missing = load_install(&closed, "0.0.0").await.unwrap_err();
    assert!(missing.contains("0.0.0"), "{missing}");
    assert!(load_install(&closed, "7.2").await.is_err());
}

/// The first column of every row, and an error for a statement that fails
/// or a database that is not there.
#[tokio::test]
async fn rows_are_read_as_text() {
    let db = crate::fixture_database();
    let rows = read_sql(&db, "SELECT 'a', 1; SELECT 2 UNION SELECT 3".into());
    assert_eq!(rows.await.unwrap(), ["a", "2", "3"]);
    assert!(read_sql(&db, "SELECT nothing".into()).await.is_err());
    let closed = hyscribe_config::Database { port: 1, ..db };
    assert!(read_sql(&closed, "SELECT 1".into()).await.is_err());
}

async fn run(conn: &mut MySqlConnection, sql: &'static str) -> Result<(), String> {
    sqlx::raw_sql(sql)
        .execute(conn)
        .await
        .map(drop)
        .map_err(sql_error)
}

async fn run_with(conn: &mut MySqlConnection, sql: &'static str, id: u64) -> Result<(), String> {
    let done = sqlx::query(sql).bind(id).execute(conn).await;
    done.map(drop).map_err(sql_error)
}

/// Ends its own connection.
const KILL: &str = "KILL CONNECTION_ID()";

/// A setup running `sql`. Its type, and [`then`]'s, is the same for every
/// `sql`, so one instance of the generic helpers sees every path.
fn steps(
    sql: &'static [&'static str],
) -> impl AsyncFnOnce(&mut MySqlConnection) -> Result<(), String> {
    async move |conn: &mut MySqlConnection| {
        for sql in sql {
            let ran = run(conn, sql).await;
            // The connection goes before the server answers.
            if *sql != KILL {
                ran?;
            }
        }
        Ok(())
    }
}

/// An action running `sql`.
fn then(
    sql: &'static [&'static str],
) -> impl AsyncFnOnce(&mut MySqlConnection, ()) -> Result<(), String> {
    async move |conn: &mut MySqlConnection, ()| steps(sql)(conn).await
}

const RENAME: &[&str] =
    &["UPDATE wp_options SET option_value = 'A renamed site' WHERE option_name = 'blogname'"];

const POST: &str = "INSERT INTO wp_posts (post_author, post_date, post_date_gmt, post_content, \
    post_title, post_excerpt, post_status, comment_status, ping_status, post_password, post_name, \
    to_ping, pinged, post_modified, post_modified_gmt, post_content_filtered, post_parent, guid, \
    menu_order, post_type, post_mime_type, comment_count) VALUES (1, UTC_TIMESTAMP(), \
    UTC_TIMESTAMP(), 'Its content.', 'A write oracle post', '', ?, ?, ?, '', ?, '', '', \
    UTC_TIMESTAMP(), UTC_TIMESTAMP(), '', ?, '', 0, ?, '', 0)";

/// PHP's `wp_insert_post()` of a post (or of a revision of `parent`) in raw SQL.
async fn insert_post(conn: &mut MySqlConnection, parent: u64) -> Result<u64, String> {
    let (status, open, name, kind) = match parent {
        0 => ("publish", "open", "a-write-oracle-post".to_string(), "post"),
        _ => (
            "inherit",
            "closed",
            format!("{parent}-revision-v1"),
            "revision",
        ),
    };
    let done = sqlx::query(POST)
        .bind(status)
        .bind(open)
        .bind(open)
        .bind(name)
        .bind(parent)
        .bind(kind)
        .execute(&mut *conn)
        .await
        .map_err(sql_error)?;
    let id = done.last_insert_id();
    run_with(
        conn,
        "UPDATE wp_posts SET guid = CONCAT('http://127.0.0.1:8081/?p=', ID) WHERE ID = ?",
        id,
    )
    .await?;
    Ok(id)
}

#[tokio::test]
async fn raw_writes_match_php_goldens() {
    check_writes(
        &crate::fixture_database(),
        "update-option",
        steps(&[]),
        then(RENAME),
    )
    .await
    .unwrap();
    check_writes(
        &crate::fixture_database(),
        "insert-category",
        steps(&[]),
        then(&[
            "INSERT INTO wp_terms (name, slug, term_group) VALUES ('News', 'news', 0)",
            "INSERT INTO wp_term_taxonomy (term_id, taxonomy, description, parent, count) \
             VALUES (LAST_INSERT_ID(), 'category', 'What is new.', 0, 0)",
            "INSERT INTO wp_options (option_name, option_value, autoload) \
             VALUES ('category_children', 'a:0:{}', 'auto')",
        ]),
    )
    .await
    .unwrap();
    // The setup's rows are new too: their IDs come first.
    let setup = async |conn: &mut MySqlConnection| {
        let id = insert_post(conn, 0).await?;
        for sql in [
            "INSERT INTO wp_postmeta (post_id, meta_key, meta_value) VALUES (?, '_pingme', '1')",
            "INSERT INTO wp_postmeta (post_id, meta_key, meta_value) VALUES (?, '_encloseme', '1')",
            "INSERT INTO wp_term_relationships (object_id, term_taxonomy_id) VALUES (?, 1)",
        ] {
            run_with(conn, sql, id).await?;
        }
        run(
            conn,
            "UPDATE wp_term_taxonomy SET count = 2 WHERE term_taxonomy_id = 1",
        )
        .await?;
        Ok(id)
    };
    check_writes(
        &crate::fixture_database(),
        "trash-post",
        setup,
        async |conn, id| {
            for sql in [
                "INSERT INTO wp_postmeta (post_id, meta_key, meta_value) \
             VALUES (?, '_wp_trash_meta_status', 'publish')",
                "INSERT INTO wp_postmeta (post_id, meta_key, meta_value) \
             VALUES (?, '_wp_trash_meta_time', UNIX_TIMESTAMP())",
                "INSERT INTO wp_postmeta (post_id, meta_key, meta_value) \
             VALUES (?, '_wp_desired_post_slug', 'a-write-oracle-post')",
                "UPDATE wp_posts SET post_status = 'trash', \
             post_name = 'a-write-oracle-post__trashed' WHERE ID = ?",
            ] {
                run_with(conn, sql, id).await?;
            }
            insert_post(conn, id).await?;
            run(
                conn,
                "UPDATE wp_term_taxonomy SET count = 1 WHERE term_taxonomy_id = 1",
            )
            .await
        },
    )
    .await
    .unwrap();
}

/// A check a minute after the process's first counts its times from before
/// that one.
#[tokio::test]
async fn times_from_before_the_wait_are_masked() {
    let mut conn = MySqlConnection::connect_with(&options(&crate::fixture_database()))
        .await
        .unwrap();
    let asked = sqlx::raw_sql("SET @asked = UNIX_TIMESTAMP() - 60");
    asked.execute(&mut conn).await.unwrap();
    let earlier = then(&[
        "UPDATE wp_posts SET post_modified = UTC_TIMESTAMP() - INTERVAL 65 SECOND, \
         comment_count = UNIX_TIMESTAMP() - 65 WHERE ID = 1",
    ]);
    let lines = changed_rows(&mut conn, steps(&[]), earlier).await.unwrap();
    let values: Vec<&[u8]> = lines
        .iter()
        .map(|line| line.rsplit(|&b| b == b'\t').next().unwrap())
        .collect();
    assert_eq!(values, [&b"%now%"[..], b"%unix%"]);
}

/// A time from five seconds before the run, such as one a test read
/// before connecting, is the run's.
#[tokio::test]
async fn times_from_five_seconds_before_the_run_are_masked() {
    let mut conn = MySqlConnection::connect_with(&options(&crate::fixture_database()))
        .await
        .unwrap();
    let earlier = then(&[
        "UPDATE wp_posts SET post_modified = UTC_TIMESTAMP() - INTERVAL 5 SECOND, \
         comment_count = UNIX_TIMESTAMP() - 5 WHERE ID = 1",
    ]);
    let lines = changed_rows(&mut conn, steps(&[]), earlier).await.unwrap();
    let values: Vec<&[u8]> = lines
        .iter()
        .map(|line| line.rsplit(|&b| b == b'\t').next().unwrap())
        .collect();
    assert_eq!(values, [&b"%now%"[..], b"%unix%"]);
}

#[tokio::test]
async fn reports_differences_by_table_and_column() {
    let wrong = then(&[
        "UPDATE wp_options SET option_value = 'Wrong\\tname' WHERE option_name = 'blogname'",
        "DELETE FROM wp_term_relationships WHERE object_id = 1",
    ]);
    let report = check_writes(
        &crate::fixture_database(),
        "update-option",
        steps(&[]),
        wrong,
    )
    .await
    .unwrap_err();
    assert_eq!(
        report,
        "update-option:\n\
         wp_options option_value (~ blogname): PHP \"HyScribe Default Install -> A renamed site\", \
         HyScribe \"HyScribe Default Install -> Wrong\\\\tname\"\n\
         wp_term_relationships object_id (- 1,1): PHP nothing, HyScribe \"1\"\n\
         wp_term_relationships term_order (- 1,1): PHP nothing, HyScribe \"0\"\n\
         wp_term_relationships term_taxonomy_id (- 1,1): PHP nothing, HyScribe \"1\""
    );
    // Nothing was kept: the same action still matches.
    check_writes(
        &crate::fixture_database(),
        "update-option",
        steps(&[]),
        then(RENAME),
    )
    .await
    .unwrap();
}

#[tokio::test]
async fn reports_failures() {
    let missing = check_writes(
        &crate::fixture_database(),
        "no-such-action",
        steps(&[]),
        then(RENAME),
    )
    .await
    .unwrap_err();
    assert!(missing.contains("no-such-action.tsv"), "{missing}");
    let failed = check_writes(
        &crate::fixture_database(),
        "update-option",
        steps(&[]),
        then(&["UPDATE wp_no_such_table SET x = 1"]),
    )
    .await
    .unwrap_err();
    assert!(failed.contains("wp_no_such_table"), "{failed}");
    let setup = check_writes(
        &crate::fixture_database(),
        "update-option",
        steps(&["SELECT * FROM wp_no_such_setup"]),
        then(RENAME),
    )
    .await;
    let setup = setup.unwrap_err();
    assert!(setup.contains("wp_no_such_setup"), "{setup}");
    let mut closed = crate::fixture_database();
    closed.port = 1;
    let refused = check_writes(&closed, "update-option", steps(&[]), then(RENAME));
    let refused = refused.await.unwrap_err();
    assert!(refused.starts_with(crate::NO_FIXTURE_DATABASE), "{refused}");
    let mut conn = MySqlConnection::connect_with(&options(&crate::fixture_database()))
        .await
        .unwrap();
    // Killing its own connection fails the statement too.
    run(&mut conn, KILL).await.unwrap_err();
    let gone = changed_rows(&mut conn, steps(&[]), then(RENAME)).await;
    assert!(gone.is_err(), "{gone:?}");
}

#[tokio::test]
async fn reports_database_errors_after_the_start() {
    // The setup succeeds with the connection gone, so the snapshot after it fails.
    let mut conn = MySqlConnection::connect_with(&options(&crate::fixture_database()))
        .await
        .unwrap();
    let report = changed_rows(&mut conn, steps(&[KILL]), then(&[])).await;
    assert!(report.is_err(), "{report:?}");
}

#[test]
fn masks_password_hashes_and_transient_expiries() {
    let masks = Masks {
        start: (0, Vec::new()),
        end: (0, Vec::new()),
        new: NewIds::new(),
    };
    let users = &TABLES[9];
    let hash = "$wp$2y$12$AcR1MJvv/EqV00wDAwU9hOfvyPBz2LDs7JdSwTxTWj1XcAYchMKii";
    assert_eq!(
        masks.mask(users, "user_pass", hash.as_bytes()),
        b"%password%"
    );
    for kept in [
        &hash.replace("ii", "i"),
        &hash.replace('A', "!"),
        &hash.replace("$12$", "$10$"),
    ] {
        assert_eq!(
            masks.mask(users, "user_pass", kept.as_bytes()),
            kept.as_bytes()
        );
    }
    let options = &TABLES[8];
    let row = |name: &str| {
        let row: Row = vec![
            ("option_name".to_string(), name.as_bytes().to_vec()),
            ("option_value".to_string(), b"1794686138".to_vec()),
        ];
        BTreeMap::from([(b"k".to_vec(), row)])
    };
    let value = |name: &str, table: &Table| {
        let rows = masked(&masks, table, &row(name));
        rows.into_values().next().unwrap()[1].1.clone()
    };
    assert_eq!(value("_transient_timeout_a", options), b"%expiry%");
    assert_eq!(value("_site_transient_timeout_a", options), b"%expiry%");
    assert_eq!(value("_transient_a", options), b"1794686138");
    assert_eq!(value("_transient_timeout_a", users), b"1794686138");
}

#[test]
fn masks_times_and_new_ids() {
    let new = NewIds::from([(("wp_posts", b"12".to_vec()), b"%wp_posts:1%".to_vec())]);
    let masks = Masks {
        start: (1_793_999_995, b"2026-11-14 09:59:55".to_vec()),
        end: (1_794_000_002, b"2026-11-14 10:00:02".to_vec()),
        new,
    };
    let posts = &TABLES[0];
    let mask = |column: &str, value: &str| {
        String::from_utf8(masks.mask(posts, column, value.as_bytes())).unwrap()
    };
    assert_eq!(mask("post_date", "2026-11-14 09:59:55"), "%now%");
    assert_eq!(mask("post_date", "2026-11-14 10:00:02"), "%now%");
    assert_eq!(
        mask("post_date", "2026-11-14 10:00:03"),
        "2026-11-14 10:00:03"
    );
    assert_eq!(
        mask("post_date", "2026-11-14 09:59:54"),
        "2026-11-14 09:59:54"
    );
    assert_eq!(
        mask("post_date", "2026-11-14 10:00:011"),
        "2026-11-14 10:00:011"
    );
    assert_eq!(
        mask("post_date", "2026-11-14T10:00:01"),
        "2026-11-14T10:00:01"
    );
    assert_eq!(
        mask("post_date", "2026/11/14 10:00:01"),
        "2026/11/14 10:00:01"
    );
    assert_eq!(
        mask("post_date", "2026-11-14 10-00:01"),
        "2026-11-14 10-00:01"
    );
    assert_eq!(
        mask("post_date", "2026-11-14 1a:00:01"),
        "2026-11-14 1a:00:01"
    );
    assert_eq!(
        mask(
            "meta",
            "1794000000:1 1794000002 1794000003 1793999995 1793999994 01794000001"
        ),
        "%unix%:1 %unix% 1794000003 %unix% 1793999994 01794000001"
    );
    assert_eq!(mask("ID", "12"), "%wp_posts:1%");
    assert_eq!(mask("ID", "120"), "120");
    assert_eq!(mask("post_parent", "3"), "3");
    assert_eq!(mask("post_author", "12"), "12");
    assert_eq!(mask("post_content", "12"), "12");
    assert_eq!(
        mask("guid", "http://h:8081/?p=12"),
        "http://h:8081/?p=%wp_posts:1%"
    );
    assert_eq!(
        mask("post_name", "12-revision-v1"),
        "%wp_posts:1%-revision-v1"
    );
    assert_eq!(mask("post_name", "a-12b"), "a-%wp_posts:1%b");
}

#[test]
fn masks_term_ids_in_term_maps() {
    let new = NewIds::from([
        (("wp_terms", b"2".to_vec()), b"%wp_terms:1%".to_vec()),
        (("wp_terms", b"3".to_vec()), b"%wp_terms:2%".to_vec()),
    ]);
    let masks = Masks {
        start: (0, Vec::new()),
        end: (0, Vec::new()),
        new,
    };
    let (terms, options) = (&TABLES[4], &TABLES[8]);
    let mask = |table, column: &str, value: &str| {
        String::from_utf8(masks.mask(table, column, value.as_bytes())).unwrap()
    };
    assert_eq!(mask(terms, "slug", "2"), "%wp_terms:1%");
    assert_eq!(mask(terms, "slug", "kid-2"), "kid-2");
    let map = mask(
        options,
        "option_value",
        "a:2:{i:3;a:1:{i:0;i:2;}i:2;a:0:{}}",
    );
    assert_eq!(
        map,
        "a:2:{i:%wp_terms:2%;a:1:{i:0;i:%wp_terms:1%;}i:%wp_terms:1%;a:0:{}}"
    );
    assert_eq!(
        mask(options, "option_value", "a:1:{i:4;a:1:{i:2;i:5;}}"),
        "a:1:{i:4;a:1:{i:2;i:5;}}"
    );
    // Other values keep their digits.
    for value in [
        "a:1:{i:0;i:2;}",
        "a:1:{s:1:\"x\";a:0:{}}",
        "a:1:{i:2;a:1:{i:0;s:1:\"2\";}}",
        "a:1:{i:2;a:1:{s:1:\"k\";i:2;}}",
        "i:2;",
        "2",
    ] {
        assert_eq!(mask(options, "option_value", value), value);
    }
}

/// Only a comment's `_wp_trash_meta_children` has its replies' IDs masked.
#[test]
fn masks_the_replies_in_comment_meta_only() {
    let new = NewIds::from([(("wp_comments", b"9".to_vec()), b"%wp_comments:1%".to_vec())]);
    let masks = Masks {
        start: (0, Vec::new()),
        end: (0, Vec::new()),
        new,
    };
    let list = b"a:1:{i:0;i:9;}".to_vec();
    let table = |name: &str| TABLES.iter().find(|table| table.name == name).unwrap();
    let row = |key: &str| -> Row {
        vec![
            ("meta_id".into(), b"1".to_vec()),
            ("meta_key".into(), key.as_bytes().to_vec()),
            ("meta_value".into(), list.clone()),
        ]
    };
    let value = |name: &str, key: &str| {
        let rows = BTreeMap::from([(b"1".to_vec(), row(key))]);
        let masked = masked(&masks, table(name), &rows);
        let (_, row) = masked.into_iter().next().unwrap();
        String::from_utf8(row.into_iter().find(|(c, _)| c == "meta_value").unwrap().1).unwrap()
    };
    assert_eq!(
        value("wp_commentmeta", "_wp_trash_meta_children"),
        "a:1:{i:0;i:%wp_comments:1%;}"
    );
    assert_eq!(value("wp_commentmeta", "other"), "a:1:{i:0;i:9;}");
    assert_eq!(
        value("wp_postmeta", "_wp_trash_meta_children"),
        "a:1:{i:0;i:9;}"
    );
}

/// The options that hold classic menus have the new ones masked, and an
/// integer's digits alone are read as one.
#[test]
fn masks_the_new_menus_in_their_options() {
    let new = NewIds::from([
        (("wp_terms", b"7".to_vec()), b"%wp_terms:1%".to_vec()),
        (("wp_posts", b"9".to_vec()), b"%wp_posts:1%".to_vec()),
    ]);
    let masks = Masks {
        start: (0, Vec::new()),
        end: (0, Vec::new()),
        new,
    };
    let value = |name: &str, key: (&str, &str), column: &str, value: &str| {
        let table = TABLES.iter().find(|table| table.name == name).unwrap();
        let row: Row = vec![
            (key.0.to_string(), key.1.as_bytes().to_vec()),
            (column.to_string(), value.as_bytes().to_vec()),
        ];
        let rows = BTreeMap::from([(b"1".to_vec(), row)]);
        let rows = masked(&masks, table, &rows);
        let row = rows.values().next().unwrap().clone();
        String::from_utf8(row.get(1).unwrap().1.clone()).unwrap()
    };
    let option =
        |name, text: &str| value("wp_options", ("option_name", name), "option_value", text);
    let mods = "a:1:{s:1:\"x\";i:7;s:1:\"i\";i:8;s:5:\"ai:7;\"}";
    let masked = mods.replace("\";i:7;", "\";i:%wp_terms:1%;");
    assert_eq!(option("theme_mods_x", mods), masked);
    assert_eq!(option("nav_menu_options", mods), masked);
    assert_eq!(option("other", mods), mods);
    let meta = |table, key, text| value(table, ("meta_key", key), "meta_value", text);
    let edited = "nav_menu_recently_edited";
    assert_eq!(meta("wp_usermeta", edited, "7"), "%wp_terms:1%");
    assert_eq!(meta("wp_usermeta", "other", "7"), "7");
    assert_eq!(meta("wp_postmeta", edited, "7"), "7");
    for key in ["_menu_item_menu_item_parent", "_menu_item_object_id"] {
        assert_eq!(meta("wp_postmeta", key, "9"), "%wp_posts:1%");
    }
}

#[test]
fn escapes_as_php_does() {
    assert_eq!(escape(None), b"\\N");
    assert_eq!(escape(Some(b"a\\b\tc\nd\re")), b"a\\\\b\\tc\\nd\\re");
    assert_eq!(escape(Some(b"\\N")), b"\\\\N");
}

#[test]
fn compares_lines_with_golden() {
    let golden = b"# comment\n\nt\tk\t+\tc\tv\nt\tk\t~\td\ta\tb\n";
    let ours = [b"t\tk\t+\tc\tv".to_vec(), b"t\tk\t~\td\ta\tb".to_vec()];
    assert_eq!(differences(golden, &ours), [] as [String; 0]);
    assert_eq!(
        differences(golden, &ours[..1]),
        ["t d (~ k): PHP \"a -> b\", HyScribe nothing"]
    );
    assert_eq!(
        differences(b"t\tk\t+\tc\tw", &ours[..1]),
        ["t c (+ k): PHP \"w\", HyScribe \"v\""]
    );
    assert_eq!(
        differences(b"short", &[]),
        ["short  ( ): PHP \"\", HyScribe nothing"]
    );
}

/// A reset key's fast hash is `$generic$` and the 40 characters after it,
/// as `reference/writes/run.php` masks it.
#[test]
fn fast_hashes_are_masked() {
    let key = format!("1:$generic${}tail", "a".repeat(40));
    assert_eq!(fast_hashes(key.as_bytes()), b"1:%fasthash%tail");
    assert_eq!(fast_hashes(b"$generic$short"), b"%fasthash%");
}

#[test]
fn masks_admin_email_keys_and_a_new_policy_page() {
    let new = NewIds::from([(("wp_posts", b"12".to_vec()), b"%wp_posts:1%".to_vec())]);
    let masks = Masks {
        start: (0, Vec::new()),
        end: (0, Vec::new()),
        new,
    };
    let value = |table: &Table, name: &str, value: &str| {
        let row: Row = vec![
            ("option_name".to_string(), name.as_bytes().to_vec()),
            ("option_value".to_string(), value.as_bytes().to_vec()),
        ];
        let rows = masked(&masks, table, &BTreeMap::from([(b"k".to_vec(), row)]));
        String::from_utf8(rows.into_values().next().unwrap()[1].1.clone()).unwrap()
    };
    let (options, users) = (&TABLES[8], &TABLES[9]);
    let key = "a:2:{s:4:\"hash\";s:32:\"0123456789abcdef0123456789abcdef\";s:1:\"x\";s:32:\"0123456789abcdef0123456789abcdeF\";}";
    assert_eq!(
        value(options, "adminhash", key),
        "a:2:{s:4:\"hash\";s:32:\"%hash%\";s:1:\"x\";s:32:\"0123456789abcdef0123456789abcdeF\";}"
    );
    let short = "s:32:\"0123456789abcdef0123456789abcdef";
    assert_eq!(value(options, "adminhash", short), short);
    assert_eq!(value(options, "other", key), key);
    assert_eq!(value(users, "adminhash", key), key);
    assert_eq!(
        value(options, "wp_page_for_privacy_policy", "12"),
        "%wp_posts:1%"
    );
    assert_eq!(value(options, "wp_page_for_privacy_policy", "3"), "3");
    assert_eq!(value(options, "page_on_front", "12"), "12");
}

#[test]
fn masks_the_times_events_are_rescheduled_to() {
    let masks = Masks {
        start: (1_793_999_995, Vec::new()),
        end: (1_794_000_002, Vec::new()),
        new: NewIds::new(),
    };
    let value = |name: &str, value: &str| {
        let row: Row = vec![
            ("option_name".to_string(), name.as_bytes().to_vec()),
            ("option_value".to_string(), value.as_bytes().to_vec()),
        ];
        let rows = masked(&masks, &TABLES[8], &BTreeMap::from([(b"k".to_vec(), row)]));
        String::from_utf8(rows.into_values().next().unwrap()[1].1.clone()).unwrap()
    };
    let times = "i:1794003600;i:1794043202;i:1794086395;i:1794604800;\
                 i:1794003603;i:1794003594;i:3600;i:17940036000;";
    assert_eq!(
        value("cron", times),
        "i:%unix+3600%;i:%unix+43200%;i:%unix+86400%;i:%unix+604800%;\
         i:1794003603;i:1794003594;i:3600;i:17940036000;"
    );
    assert_eq!(value("other", "i:1794003600;"), "i:1794003600;");
}

/// An upload's folder of the month and its sizes in bytes are masked in
/// posts' GUIDs and meta values and in options' values (a theme mod keeps an
/// upload's URL), and nowhere else.
#[test]
fn masks_upload_folders_and_sizes() {
    let masks = Masks {
        start: (0, b"2026-11-17 01:02:03".to_vec()),
        end: (0, b"2026-11-17 01:02:04".to_vec()),
        new: NewIds::new(),
    };
    let (posts, meta, options) = (&TABLES[0], &TABLES[1], &TABLES[8]);
    let guid = b"http://example.test/wp-content/uploads/2026/11/a.jpg";
    assert_eq!(
        masks.mask(posts, "guid", guid),
        b"http://example.test/wp-content/uploads/%ym%/a.jpg"
    );
    let stored =
        b"a:2:{s:4:\"file\";s:13:\"2026/11/a.jpg\";s:8:\"filesize\";i:4096;}s:8:\"filesize\";i:";
    assert_eq!(
        masks.mask(meta, "meta_value", stored),
        b"a:2:{s:4:\"file\";s:13:\"%ym%/a.jpg\";s:8:\"filesize\";i:%filesize%;}s:8:\"filesize\";i:%filesize%"
    );
    assert_eq!(masks.mask(posts, "post_name", b"2026/11/"), b"2026/11/");
    assert_eq!(masks.mask(options, "option_value", b"2026/11/"), b"%ym%/");
    assert_eq!(masks.mask(options, "option_name", b"2026/11/"), b"2026/11/");
}

/// A new ID is masked as a whole number only: the same digits in a dotted
/// number, such as the site's address, are left.
#[test]
fn ids_are_masked_as_whole_numbers() {
    let new = NewIds::from([
        (("wp_posts", b"127".to_vec()), b"%wp_posts:1%".to_vec()),
        (("wp_posts", b"1".to_vec()), b"%wp_posts:2%".to_vec()),
    ]);
    let masks = Masks {
        start: (0, Vec::new()),
        end: (0, Vec::new()),
        new,
    };
    let posts = &TABLES[0];
    let guid = |id: &str| format!("http://127.0.0.1:8081/?p={id}");
    let mask = |value: &str| masks.mask(posts, "guid", value.as_bytes());
    assert_eq!(mask(&guid("127")), guid("%wp_posts:1%").into_bytes());
    assert_eq!(mask(&guid("1")), guid("%wp_posts:2%").into_bytes());
    assert_eq!(mask("1.127 127. .1"), b"1.127 %wp_posts:1%. .%wp_posts:2%");
}

/// A post's `_thumbnail_id` naming a post of the action is masked, as a
/// cover picture's; a user's `_new_email` key is; no other meta is.
#[test]
fn masks_thumbnails_of_new_posts_and_new_email_keys() {
    let new = NewIds::from([(("wp_posts", b"12".to_vec()), b"%wp_posts:1%".to_vec())]);
    let masks = Masks {
        start: (0, Vec::new()),
        end: (0, Vec::new()),
        new,
    };
    let value = |table: &Table, key: &str, value: &str| {
        let row: Row = vec![
            ("meta_key".to_string(), key.as_bytes().to_vec()),
            ("meta_value".to_string(), value.as_bytes().to_vec()),
        ];
        let rows = masked(&masks, table, &BTreeMap::from([(b"k".to_vec(), row)]));
        String::from_utf8(rows.into_values().next().unwrap()[1].1.clone()).unwrap()
    };
    let (posts, comments, users) = (&TABLES[1], &TABLES[3], &TABLES[10]);
    assert_eq!(value(posts, "_thumbnail_id", "12"), "%wp_posts:1%");
    assert_eq!(value(posts, "_thumbnail_id", "3"), "3");
    assert_eq!(value(posts, "_other", "12"), "12");
    assert_eq!(value(comments, "_thumbnail_id", "12"), "12");
    let key = "a:1:{s:4:\"hash\";s:32:\"0123456789abcdef0123456789abcdef\";}";
    let hashed = "a:1:{s:4:\"hash\";s:32:\"%hash%\";}";
    assert_eq!(value(users, "_new_email", key), hashed);
    assert_eq!(value(users, "_other", key), key);
    assert_eq!(value(posts, "_new_email", key), key);
}

/// The replies of a trashed note are masked where they are comments of the
/// action, and nowhere else: not a key, not a count, not another value.
#[test]
fn the_replies_a_note_was_trashed_with_are_masked() {
    let token = |id: &[u8]| (id == b"976").then(|| b"%wp_comments:2%".to_vec());
    let masked = |text: &str| String::from_utf8(replies_masked(text.as_bytes(), token)).unwrap();
    assert_eq!(
        masked("a:3:{i:0;i:976;i:976;i:975;i:2;i:976;}"),
        "a:3:{i:0;i:%wp_comments:2%;i:976;i:975;i:2;i:%wp_comments:2%;}"
    );
    // A text that is no list of integers is left as it is.
    for text in [
        "",
        "976",
        "i:976;",
        "a:1:{i:0;s:3:\"976\";}",
        "{i:0;i:;}",
        "{i:x;i:1;}",
        "x:i:0;i:976;",
        "i:0;i:976;",
    ] {
        assert_eq!(masked(text), text);
    }
    assert_eq!(
        serialized_int(b"i:12;rest"),
        Some((&b"12"[..], &b"rest"[..]))
    );
    assert_eq!(serialized_int(b"i:;"), None);
    assert_eq!(serialized_int(b"i:12"), None);
}

/// An image edit's suffix is `-` and 13 digits before a closing quote;
/// anything shorter, longer or not digits is no suffix.
#[test]
fn an_edit_suffix_is_thirteen_digits_before_a_quote() {
    assert_eq!(
        suffixed(b"-1766000000123\"rest"),
        Some((false, &b"\"rest"[..]))
    );
    assert_eq!(suffixed(b"-e1766000000123.jpg"), Some((true, &b".jpg"[..])));
    assert_eq!(suffixed(b"-e1766000000123\""), Some((true, &b"\""[..])));
    assert_eq!(
        suffixed(b"-e1766000000123-150x150.jpg"),
        Some((true, &b"-150x150.jpg"[..]))
    );
    assert_eq!(suffixed(b"-1766000000123.jpg"), None);
    assert_eq!(suffixed(b"-e1766000000123x"), None);
    assert_eq!(suffixed(b"-176600000012\""), None);
    assert_eq!(suffixed(b"-17660000001234\""), None);
    assert_eq!(suffixed(b"-17660000001a3\""), None);
    assert_eq!(suffixed(b"1766000000123\""), None);
    assert_eq!(suffixed(b"-1766000000123x"), None);
}

/// A changeset's setting saved within the run is `%now%`; one saved before
/// it, cut short or not closed after its time is left as it is.
#[test]
fn a_setting_saved_within_the_run_is_masked_in_a_changeset() {
    let masks = Masks {
        start: (1_793_999_995, b"2026-11-14 09:59:55".to_vec()),
        end: (1_794_000_002, b"2026-11-14 10:00:02".to_vec()),
        new: NewIds::default(),
    };
    let saved = |date: &str, close: &str| {
        let json = format!("{{\"date_modified_gmt\": \"{date}{close}}}");
        String::from_utf8(masks.dated(json.as_bytes())).unwrap()
    };
    assert_eq!(
        saved("2026-11-14 10:00:01", "\""),
        "{\"date_modified_gmt\": \"%now%\"}"
    );
    for (date, close) in [
        ("2026-11-14 09:00:00", "\""),
        ("2026-11-14 10:00:01", "x\""),
        ("2026-11-14 10:00:0", ""),
    ] {
        let given = format!("{{\"date_modified_gmt\": \"{date}{close}}}");
        assert_eq!(saved(date, close), given, "{date}{close}");
    }
}

/// The ID of the custom CSS post in a theme's mods is a token for a post the
/// action made, and is left as it is for any other or none.
#[test]
fn the_custom_css_post_is_masked_only_when_the_action_made_it() {
    let mods = b"a:1:{s:18:\"custom_css_post_id\";i:7;}".as_slice();
    let made = |id: &[u8]| (id == b"7").then(|| b"%wp_posts:1%".to_vec());
    let masked = css_masked(mods, &made);
    assert_eq!(masked, b"a:1:{s:18:\"custom_css_post_id\";i:%wp_posts:1%;}");
    assert_eq!(css_masked(mods, &|_| None), mods);
    assert_eq!(css_masked(b"a:0:{}", &made), b"a:0:{}");
    let unnumbered = b"a:1:{s:18:\"custom_css_post_id\";b:0;}".as_slice();
    assert_eq!(css_masked(unnumbered, &made), unnumbered);
}

/// A setup kept in the database fails with the database, and so does the
/// action after it; neither leaves a transaction open.
#[tokio::test]
async fn a_kept_setup_reports_its_failures() {
    let connect = async || {
        MySqlConnection::connect_with(&options(&crate::fixture_database()))
            .await
            .unwrap()
    };
    let mut conn = connect().await;
    let setup = changed_rows_after_kept(
        &mut conn,
        steps(&["SELECT * FROM wp_no_such_setup"]),
        then(&[]),
    )
    .await;
    assert!(setup.unwrap_err().contains("wp_no_such_setup"));
    let action = then(&["UPDATE wp_no_such_table SET x = 1"]);
    let failed = changed_rows_after_kept(&mut conn, steps(&[]), action).await;
    assert!(failed.unwrap_err().contains("wp_no_such_table"));
    // With the connection gone after the setup, no transaction can begin.
    let mut conn = connect().await;
    let gone = changed_rows_after_kept(&mut conn, steps(&[KILL]), then(&[])).await;
    assert!(gone.is_err(), "{gone:?}");
    let mut conn = connect().await;
    let kept = changed_rows_after_kept(&mut conn, steps(&[]), then(RENAME)).await;
    assert!(kept.is_ok(), "{kept:?}");
    // The rolled back rows are locked until the connection goes.
    conn.close().await.unwrap();
    let db = crate::fixture_database();
    let checked = check_writes_after_kept(&db, "update-option", steps(&[]), then(RENAME));
    assert_eq!(checked.await, Ok(()));
}
