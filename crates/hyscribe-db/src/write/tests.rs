// SPDX-License-Identifier: AGPL-3.0-or-later

//! The writer against the default install fixture: every action is rolled
//! back, so the read tests keep seeing the fixture as built.

use super::*;
use crate::Db;
use crate::dialect::WORDPRESS_SQL_MODE;
use crate::tests::fixture_config;
use hyscribe_config::Secret;
use sqlx::Row as _;

/// `db` loaded afresh with the default install. The testkit's flush reaches
/// its own build of this crate, so this one's cache is emptied here.
async fn fresh_saves(db: &Database) {
    hyscribe_testkit::writes::load_default_install(db)
        .await
        .unwrap();
    crate::cache::flush(db);
}

/// An ID no row has: rolled back inserts still move the auto increment
/// counters, so a small one is reached after enough tests.
const MISSING: u64 = 1 << 40;

/// Write tests run one at a time, so no action waits on another's rows
/// and the engine test's table is never written meanwhile. The installer's
/// tests hold it too: they drop the tables of `wordpress_saves`.
pub(crate) static ONE_AT_A_TIME: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

async fn writer() -> Writer {
    Writer::open(&fixture_config(), Mode::Primary)
        .await
        .unwrap()
        .unwrap()
}

/// The JSON array `sql` selects for `id`, read inside the action, with
/// MySQL's microseconds of a date left out as MariaDB writes it.
async fn json(write: &mut Write<'_>, sql: &'static str, id: u64) -> String {
    let row = sqlx::query(sql)
        .bind(id)
        .fetch_one(write.tx.conn())
        .await
        .unwrap();
    let json: String = row.try_get_unchecked(0).unwrap();
    json.replace(".000000\"", "\"")
}

fn sorted(mut ids: Vec<u64>) -> Vec<u64> {
    ids.sort_unstable();
    ids
}

const POST: &str = "SELECT JSON_ARRAY(post_author, post_date, post_date_gmt, post_content, \
     post_content_filtered, post_title, post_excerpt, post_status, post_type, comment_status, \
     ping_status, post_password, post_name, to_ping, pinged, post_modified, post_modified_gmt, \
     post_parent, menu_order, post_mime_type, guid) FROM wp_posts WHERE ID = ?";

const POST_STATE: &str =
    "SELECT JSON_ARRAY(post_name, guid, post_status, comment_count) FROM wp_posts WHERE ID = ?";

/// The fixture's first post, as PHP wrote it.
fn hello() -> PostFields {
    PostFields {
        author: 1,
        date: "2026-10-27 08:08:15".into(),
        date_gmt: "2026-10-27 08:08:15".into(),
        content: b"<!-- wp:paragraph -->\n<p>Welcome to WordPress. This is your first post. \
            Edit or delete it, then start writing!</p>\n<!-- /wp:paragraph -->"
            .to_vec(),
        content_filtered: Vec::new(),
        title: b"Hello world!".to_vec(),
        excerpt: Vec::new(),
        status: "publish".into(),
        post_type: "post".into(),
        comment_status: "open".into(),
        ping_status: "open".into(),
        password: Vec::new(),
        name: b"hello-world".to_vec(),
        to_ping: Vec::new(),
        pinged: Vec::new(),
        modified: "2026-10-27 08:08:15".into(),
        modified_gmt: "2026-10-27 08:08:15".into(),
        parent: 0,
        menu_order: 0,
        mime_type: String::new(),
        guid: b"http://default-install.test/?p=1".to_vec(),
    }
}

/// A post with a different value in each column.
fn draft() -> PostFields {
    PostFields {
        author: 2,
        date: "2026-11-01 10:00:01".into(),
        date_gmt: "0000-00-00 00:00:00".into(),
        content: "Café ✓".as_bytes().to_vec(),
        content_filtered: b"filtered".to_vec(),
        title: b"Title".to_vec(),
        excerpt: b"Excerpt".to_vec(),
        status: "draft".into(),
        post_type: "page".into(),
        comment_status: "closed".into(),
        ping_status: "closed-ping".into(),
        password: b"secret".to_vec(),
        name: b"name".to_vec(),
        to_ping: b"http://a.test".to_vec(),
        pinged: b"http://b.test".to_vec(),
        modified: "2026-11-02 10:00:02".into(),
        modified_gmt: "2026-11-02 05:00:03".into(),
        parent: 3,
        menu_order: -4,
        mime_type: "text/plain".into(),
        guid: b"http://default-install.test/?page_id=9".to_vec(),
    }
}

#[tokio::test]
async fn shadow_mode_has_no_writer() {
    // Not even a connection: an unreachable database does not matter.
    let config = Database {
        port: 1,
        ..fixture_config()
    };
    assert!(Writer::open(&config, Mode::Shadow).await.unwrap().is_none());
    let err = Writer::open(&config, Mode::Primary).await.err().unwrap();
    assert!(!err.to_string().contains("reference-only"), "{err}");
}

#[tokio::test]
async fn reads_go_through_the_read_user() {
    let read_only = Database {
        read_user: Some("wordpress_read".into()),
        read_password: Secret::new("reference-only"),
        ..fixture_config()
    };
    let current = "SELECT CURRENT_USER()";
    let db = Db::connect(&read_only).await.unwrap();
    assert_eq!(
        db.option("blogname").await.unwrap().unwrap(),
        b"HyScribe Default Install"
    );
    let user: String = sqlx::query_scalar(current)
        .fetch_one(&db.pool)
        .await
        .unwrap();
    assert_eq!(user, "wordpress_read@%");
    // Out of the read only session too, the read user cannot write.
    let mut conn = db.pool.acquire().await.unwrap().detach();
    sqlx::query("SET SESSION TRANSACTION READ WRITE")
        .execute(&mut conn)
        .await
        .unwrap();
    let delete = "DELETE FROM wp_options WHERE option_name = 'hyscribe_none'";
    let err = sqlx::query(delete).execute(&mut conn).await.unwrap_err();
    assert!(err.to_string().contains("command denied"), "{err}");

    // Without a read user, reads are the main user's, read only.
    let db = Db::connect(&fixture_config()).await.unwrap();
    let user: String = sqlx::query_scalar(current)
        .fetch_one(&db.pool)
        .await
        .unwrap();
    assert_eq!(user, "wordpress@%");
    let err = sqlx::query(delete).execute(&db.pool).await.unwrap_err();
    assert!(err.to_string().contains("READ ONLY"), "{err}");

    // The writer is the main user, whatever the read user.
    let writer = Writer::open(&read_only, Mode::Primary)
        .await
        .unwrap()
        .unwrap();
    let user: String = sqlx::query_scalar(current)
        .fetch_one(&writer.pool)
        .await
        .unwrap();
    assert_eq!(user, "wordpress@%");
}

/// `wpdb::set_sql_mode()`'s filter, for the expected values.
fn without_incompatible(modes: &str) -> String {
    const INCOMPATIBLE: [&str; 7] = [
        "NO_ZERO_DATE",
        "ONLY_FULL_GROUP_BY",
        "STRICT_TRANS_TABLES",
        "STRICT_ALL_TABLES",
        "TRADITIONAL",
        "ANSI",
        "NO_BACKSLASH_ESCAPES",
    ];
    modes
        .split(',')
        .filter(|mode| !mode.is_empty() && !INCOMPATIBLE.contains(mode))
        .collect::<Vec<_>>()
        .join(",")
}

#[tokio::test]
async fn the_writer_and_the_reader_take_wordpress_sql_modes() {
    let modes = "SELECT @@SESSION.sql_mode";
    let db = Db::connect(&fixture_config()).await.unwrap();
    let global = "SELECT @@GLOBAL.sql_mode";
    let server: String = sqlx::query_scalar(global)
        .fetch_one(&db.pool)
        .await
        .unwrap();
    assert!(server.contains("STRICT_TRANS_TABLES"), "{server}");
    let read: String = sqlx::query_scalar(modes).fetch_one(&db.pool).await.unwrap();
    let writer = writer().await;
    let mut conn = writer.pool.acquire().await.unwrap().detach();
    let session: String = sqlx::query_scalar(modes)
        .fetch_one(&mut conn)
        .await
        .unwrap();
    // The driver's own modes are added to the server's, then filtered.
    assert_eq!(read, session);
    assert_eq!(session, without_incompatible(&session));
    assert!(!session.contains("STRICT_TRANS_TABLES"), "{session}");

    for set in [
        "SET SESSION sql_mode = 'ANSI,TRADITIONAL,ONLY_FULL_GROUP_BY,NO_ZERO_IN_DATE'",
        "SET SESSION sql_mode = 'NO_ZERO_DATE,STRICT_ALL_TABLES,NO_BACKSLASH_ESCAPES'",
        "SET SESSION sql_mode = ''",
    ] {
        sqlx::query(set).execute(&mut conn).await.unwrap();
        let before: String = sqlx::query_scalar(modes)
            .fetch_one(&mut conn)
            .await
            .unwrap();
        sqlx::query(WORDPRESS_SQL_MODE)
            .execute(&mut conn)
            .await
            .unwrap();
        let after: String = sqlx::query_scalar(modes)
            .fetch_one(&mut conn)
            .await
            .unwrap();
        assert_eq!(after, without_incompatible(&before), "{before}");
    }
}

#[tokio::test]
async fn only_committed_work_leaves_the_action() {
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = writer().await;
    let sent = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let send = |n| {
        let sent = sent.clone();
        async move { sent.lock().unwrap().push(n) }
    };
    let mut write = writer.begin().await.unwrap();
    write.after_commit(send(1));
    write.savepoint().await.unwrap();
    write.after_commit(send(2));
    write.savepoint().await.unwrap();
    write.after_commit(send(3));
    write.release().await.unwrap();
    write.rollback_to().await.unwrap();
    write.savepoint().await.unwrap();
    write.after_commit(send(4));
    write.release().await.unwrap();
    assert!(sent.lock().unwrap().is_empty());
    write.commit().await.unwrap();
    let mut write = writer.begin().await.unwrap();
    write.after_commit(send(5));
    write.rollback().await;
    let mut write = writer.begin().await.unwrap();
    write.after_commit(send(6));
    write.fail_after(0);
    assert!(write.comment(1).await.is_err());
    assert!(write.commit().await.is_err());
    assert_eq!(*sent.lock().unwrap(), [1, 4]);
}

#[tokio::test]
async fn an_action_commits_or_rolls_back_as_a_whole() {
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = writer().await;
    let key = "hyscribe_commit_test";
    let mut write = writer.begin().await.unwrap();
    write
        .add_meta(Meta::Term, 1, key, Some(b"a"))
        .await
        .unwrap();
    write
        .add_meta(Meta::Term, 1, key, Some(b"b"))
        .await
        .unwrap();
    drop(write);
    let mut write = writer.begin().await.unwrap();
    assert!(
        write
            .meta_ids_of_key(Meta::Term, key)
            .await
            .unwrap()
            .is_empty()
    );

    let first = write
        .add_meta(Meta::Term, 1, key, Some(b"a"))
        .await
        .unwrap();
    let second = write
        .add_meta(Meta::Term, 1, key, Some(b"b"))
        .await
        .unwrap();
    write.commit().await.unwrap();
    let mut write = writer.begin().await.unwrap();
    let kept = sorted(write.meta_ids_of_key(Meta::Term, key).await.unwrap());
    assert_eq!(kept, [first, second]);
    // Leave the fixture as built.
    assert_eq!(write.delete_meta(Meta::Term, &kept).await.unwrap(), 2);
    write.commit().await.unwrap();
}

/// The write oracle's way: actions on a connection in a transaction the
/// caller never commits.
#[tokio::test]
async fn an_action_in_the_callers_transaction_is_rolled_back_with_it() {
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = writer().await;
    let key = "hyscribe_nested_test";
    let mut conn = writer.pool.acquire().await.unwrap();
    let mut outer = sqlx::Connection::begin(&mut *conn).await.unwrap();
    let mut write = writer.begin_on(&mut outer).await.unwrap();
    let kept = write
        .add_meta(Meta::Term, 1, key, Some(b"kept"))
        .await
        .unwrap();
    write.commit().await.unwrap();
    let mut write = writer.begin_on(&mut outer).await.unwrap();
    write
        .add_meta(Meta::Term, 1, key, Some(b"dropped"))
        .await
        .unwrap();
    drop(write);
    // A committed action is seen in the caller's transaction, a dropped one
    // is not.
    let mut write = writer.begin_on(&mut outer).await.unwrap();
    assert_eq!(
        write.meta_ids_of_key(Meta::Term, key).await.unwrap(),
        [kept]
    );
    drop(write);
    drop(outer);
    drop(conn);
    let mut write = writer.begin().await.unwrap();
    assert!(
        write
            .meta_ids_of_key(Meta::Term, key)
            .await
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn writes_are_refused_unless_db_version_is_supported() {
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = writer().await;
    assert!(writer.begin().await.is_ok());
    let set = "UPDATE wp_options SET option_value = ? WHERE option_name = 'db_version'";
    for (value, refused) in [
        ("61834", true),
        ("61832", true),
        ("70000", true),
        ("new", true),
        ("61833", false),
        ("64486", false),
        ("64487", true),
    ] {
        let mut tx = writer.pool.begin().await.unwrap();
        sqlx::query(set)
            .bind(value)
            .execute(&mut *tx)
            .await
            .unwrap();
        let result = Write::start(Held::Borrowed(&writer), Ok(Tx::Own(tx))).await;
        assert_eq!(result.is_err(), refused, "{value}");
        if let Err(err) = result {
            assert_eq!(
                err.to_string(),
                format!(
                    "the database's db_version ({value}) is not one this release writes to \
                     (61833 or 64486), so HyScribe writes nothing to it"
                )
            );
        }
    }
    let mut tx = writer.pool.begin().await.unwrap();
    sqlx::query("DELETE FROM wp_options WHERE option_name = 'db_version'")
        .execute(&mut *tx)
        .await
        .unwrap();
    let err = Write::start(Held::Borrowed(&writer), Ok(Tx::Own(tx)))
        .await
        .err()
        .unwrap();
    assert!(err.to_string().contains("(missing)"), "{err}");
    let err = Write::start(Held::Borrowed(&writer), Err(sqlx::Error::PoolClosed))
        .await
        .err()
        .unwrap();
    assert!(err.to_string().contains("closed"), "{err}");
}

/// The start checks: nothing refused on the fixture, and every write on a
/// database whose `db_version` cannot be read.
#[tokio::test]
async fn the_writer_lists_what_it_refuses() {
    assert!(writer().await.refusals().await.is_empty());
    let config = Database {
        prefix: Prefix::new("missing_").unwrap(),
        ..fixture_config()
    };
    let missing = Writer::open(&config, Mode::Primary).await.unwrap().unwrap();
    let refusals = missing.refusals().await;
    assert_eq!(refusals.len(), 1);
    assert!(refusals[0].contains("missing_options"), "{refusals:?}");
}

#[tokio::test]
async fn writes_to_a_myisam_table_are_refused() {
    let _one = ONE_AT_A_TIME.lock().await;
    let admin = writer().await;
    let engine = |engine: &'static str| sqlx::query(engine).execute(&admin.pool);
    engine("ALTER TABLE wp_links ENGINE=MyISAM").await.unwrap();
    let tried = async {
        let writer = writer().await;
        let refusals = writer.refusals().await;
        let mut write = writer.begin().await.unwrap();
        let links = write.reassign_links(1, 2).await.map(|_| ());
        // The refusal ends the action.
        let after = write.set_post_guid(1, b"g").await;
        assert_eq!(
            after.err().map(|e| e.to_string()),
            links.clone().err().map(|e| e.to_string())
        );
        let mut write = writer.begin().await.unwrap();
        let posts = write.set_post_guid(1, b"g").await;
        (
            refusals,
            links.map_err(|err| err.to_string()),
            posts.map_err(|err| err.to_string()),
        )
    };
    let (refusals, links, posts) = tokio::spawn(tried).await.unwrap_or_else(|_| {
        let panicked = Err("the attempt panicked".into());
        (Vec::new(), panicked, Err(String::new()))
    });
    // Restore the fixture before anything is asserted.
    engine("ALTER TABLE wp_links ENGINE=InnoDB").await.unwrap();
    let refused = "wp_links uses the MyISAM engine, which cannot roll back, so HyScribe does \
                   not write to it; convert it with ALTER TABLE wp_links ENGINE=InnoDB";
    assert_eq!(refusals, [refused]);
    assert_eq!(links, Err(refused.into()));
    // The other tables still take writes.
    assert_eq!(posts, Ok(1));
}

#[tokio::test]
async fn writes_posts() {
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = writer().await;
    let mut write = writer.begin().await.unwrap();
    let id = write.insert_post(&hello()).await.unwrap();
    assert!(id > 3);
    // The row PHP wrote for the same post.
    assert_eq!(
        json(&mut write, POST, id).await,
        json(&mut write, POST, 1).await
    );

    assert_eq!(write.update_post(id, &draft()).await.unwrap(), 1);
    assert_eq!(
        json(&mut write, POST, id).await,
        r#"[2, "2026-11-01 10:00:01", "0000-00-00 00:00:00", "Café ✓", "filtered", "Title", "Excerpt", "draft", "page", "closed", "closed-ping", "secret", "name", "http://a.test", "http://b.test", "2026-11-02 10:00:02", "2026-11-02 05:00:03", 3, -4, "text/plain", "http://default-install.test/?page_id=9"]"#
    );
    assert_eq!(write.set_post_name(id, b"slug").await.unwrap(), 1);
    assert_eq!(write.set_post_guid(id, b"http://g.test/").await.unwrap(), 1);
    assert_eq!(write.set_comment_count(id, 5).await.unwrap(), 1);
    assert_eq!(
        json(&mut write, POST_STATE, id).await,
        r#"["slug", "http://g.test/", "draft", 5]"#
    );
    assert_eq!(write.update_post(999_999, &draft()).await.unwrap(), 0);

    let child = PostFields {
        parent: id,
        post_type: "revision".into(),
        ..hello()
    };
    let first = write.insert_post(&child).await.unwrap();
    let second = write.insert_post(&child).await.unwrap();
    assert_eq!(second, first + 1);
    let children = write.child_ids(id, "revision").await.unwrap();
    assert_eq!(sorted(children), [first, second]);
    assert!(write.child_ids(id, "page").await.unwrap().is_empty());
    assert_eq!(write.reparent_posts(id, "page", 7).await.unwrap(), 0);
    assert_eq!(write.reparent_posts(id, "revision", 7).await.unwrap(), 2);
    assert_eq!(
        sorted(write.child_ids(7, "revision").await.unwrap()),
        [first, second]
    );

    // Attaching changes the attachments' parents only, and counts the rows changed.
    let media = |parent| PostFields {
        parent,
        post_type: "attachment".into(),
        ..hello()
    };
    let loose = write.insert_post(&media(0)).await.unwrap();
    let kept = write.insert_post(&media(9)).await.unwrap();
    let ids = [loose, kept, id];
    assert_eq!(write.set_attachments_parent(&ids, 9).await.unwrap(), 1);
    assert_eq!(write.set_attachments_parent(&ids, 9).await.unwrap(), 0);
    assert_eq!(write.set_attachments_parent(&ids, 0).await.unwrap(), 2);
    assert_eq!(write.set_attachments_parent(&[], 0).await.unwrap(), 0);
    write.delete_post(loose).await.unwrap();
    write.delete_post(kept).await.unwrap();

    let types = ["post", "page", "attachment", "revision"];
    let mine = sorted(write.author_post_ids_of_types(1, &types).await.unwrap());
    assert_eq!(mine, [1, 2, 3, first, second]);
    assert_eq!(write.reassign_posts(1, 6).await.unwrap(), 5);
    let theirs = write.author_post_ids_of_types(6, &types).await.unwrap();
    assert_eq!(sorted(theirs), mine);
    let mine = write.author_post_ids_of_types(1, &types).await.unwrap();
    assert!(mine.is_empty());

    assert_eq!(write.delete_post(first).await.unwrap(), 1);
    assert_eq!(write.delete_post(first).await.unwrap(), 0);
    assert_eq!(write.child_ids(7, "revision").await.unwrap(), [second]);
}

/// A revision of the fixture's first post saved at `date`.
fn revision(date: &str) -> PostFields {
    PostFields {
        parent: 1,
        post_type: "revision".into(),
        status: "inherit".into(),
        name: b"1-revision-v1".to_vec(),
        date: date.into(),
        ..hello()
    }
}

#[tokio::test]
async fn reads_posts_inside_an_action() {
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = writer().await;
    let mut write = writer.begin().await.unwrap();
    let shown = |post: Option<PostFields>| format!("{post:?}");
    assert_eq!(shown(write.post(1).await.unwrap()), shown(Some(hello())));
    assert!(write.post(MISSING).await.unwrap().is_none());
    assert_eq!(write.insert_post_with_id(990, &draft()).await.unwrap(), 990);
    assert_eq!(shown(write.post(990).await.unwrap()), shown(Some(draft())));

    assert!(
        write
            .post_name_used(b"hello-world", "post", 0)
            .await
            .unwrap()
    );
    assert!(
        !write
            .post_name_used(b"hello-world", "post", 1)
            .await
            .unwrap()
    );
    assert!(
        !write
            .post_name_used(b"hello-world", "page", 0)
            .await
            .unwrap()
    );
    assert!(write.any_post_name_used(b"sample-page", 0).await.unwrap());
    assert!(!write.any_post_name_used(b"sample-page", 2).await.unwrap());
    let used = async |write: &mut Write<'_>, parent, id| {
        write
            .sibling_name_used(b"sample-page", ("page", parent), id)
            .await
            .unwrap()
    };
    assert!(used(&mut write, 0, 0).await);
    assert!(!used(&mut write, 1, 0).await);
    assert!(!used(&mut write, 0, 2).await);
    assert!(
        !write
            .sibling_name_used(b"sample-page", ("post", 0), 0)
            .await
            .unwrap()
    );

    assert!(write.published_post_exists().await.unwrap());
    assert_eq!(write.status_post_ids("page", "publish").await.unwrap(), [2]);
    let mut trashed = write.post(1).await.unwrap().unwrap();
    trashed.status = "trash".into();
    write.update_post(1, &trashed).await.unwrap();
    assert!(!write.published_post_exists().await.unwrap());
    assert_eq!(write.status_post_ids("post", "trash").await.unwrap(), [1]);
    assert_eq!(
        write
            .trashed_post_ids_named(b"hello-world", 0)
            .await
            .unwrap(),
        [1]
    );
    assert!(
        write
            .trashed_post_ids_named(b"hello-world", 1)
            .await
            .unwrap()
            .is_empty()
    );

    let old = write
        .insert_post(&revision("2026-01-01 00:00:00"))
        .await
        .unwrap();
    let new = write
        .insert_post(&revision("2026-02-01 00:00:00"))
        .await
        .unwrap();
    let tie = write
        .insert_post(&revision("2026-02-01 00:00:00"))
        .await
        .unwrap();
    let other = PostFields {
        status: "draft".into(),
        ..revision("2026-03-01 00:00:00")
    };
    write.insert_post(&other).await.unwrap();
    assert_eq!(write.revision_ids(1).await.unwrap(), [tie, new, old]);

    let named = |name: &[u8], author: u64, date: &str| PostFields {
        name: name.to_vec(),
        author,
        ..revision(date)
    };
    let mine_old = write
        .insert_post(&named(b"1-autosave-v1", 7, "2026-04-01 00:00:00"))
        .await
        .unwrap();
    let mine_new = write
        .insert_post(&named(b"1-autosave-v1", 7, "2026-05-01 00:00:00"))
        .await
        .unwrap();
    write
        .insert_post(&named(b"1-autosave-v1", 8, "2026-06-01 00:00:00"))
        .await
        .unwrap();
    write
        .insert_post(&named(b"1-revision-v1", 7, "2026-07-01 00:00:00"))
        .await
        .unwrap();
    assert_ne!(mine_old, mine_new);
    assert_eq!(
        write.autosave_id(1, b"1-autosave-v1", 7).await.unwrap(),
        Some(mine_new)
    );
    assert_eq!(
        write.autosave_id(1, b"1-autosave-v1", 9).await.unwrap(),
        None
    );
    assert_eq!(
        write.autosave_id(2, b"1-autosave-v1", 7).await.unwrap(),
        None
    );

    assert_eq!(
        write.post_comments(1).await.unwrap(),
        [(1, "1".to_string())]
    );
    assert!(write.post_comments(2).await.unwrap().is_empty());
    // A spent statement budget fails the reads too.
    write.fail_after(0);
    assert!(write.post(1).await.is_err());
    assert!(write.post_comments(1).await.is_err());
    assert!(write.object_terms(1, "category").await.is_err());
    assert!(write.has_note_children(1).await.is_err());
}

const COMMENT: &str = "SELECT JSON_ARRAY(comment_post_ID, comment_author, \
     comment_author_email, comment_author_url, comment_author_IP, comment_date, comment_date_gmt, \
     comment_content, comment_karma, comment_approved, comment_agent, comment_type, \
     comment_parent, user_id) FROM wp_comments WHERE comment_ID = ?";

const APPROVED: &str = "SELECT JSON_ARRAY(comment_approved) FROM wp_comments WHERE comment_ID = ?";

/// The fixture's comment, as PHP wrote it.
fn commenter() -> CommentFields {
    CommentFields {
        post_id: 1,
        author: b"A WordPress Commenter".to_vec(),
        author_email: b"wapuu@wordpress.example".to_vec(),
        author_url: b"https://wordpress.org/".to_vec(),
        author_ip: Vec::new(),
        date: "2026-10-27 08:08:15".into(),
        date_gmt: "2026-10-27 08:08:15".into(),
        content: b"Hi, this is a comment.\nTo get started with moderating, editing, and deleting \
            comments, please visit the Comments screen in the dashboard.\nCommenter avatars come \
            from <a href=\"https://gravatar.com/\">Gravatar</a>."
            .to_vec(),
        karma: 0,
        approved: "1".into(),
        agent: Vec::new(),
        comment_type: "comment".into(),
        parent: 0,
        user_id: 0,
    }
}

#[tokio::test]
async fn writes_comments() {
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = writer().await;
    let mut write = writer.begin().await.unwrap();
    assert_eq!(write.approved_comment_count(1).await.unwrap(), 1);
    assert!(write.comment_for_update(0).await.unwrap().is_none());
    assert!(!write.held);
    let first = write.comment_for_update(1).await.unwrap().unwrap();
    assert_eq!(first.approved, "1");
    assert!(write.held);
    assert!(write.comment_for_update(0).await.unwrap().is_none());
    assert!(write.held);
    let id = write.insert_comment(&commenter()).await.unwrap();
    assert!(id > 1);
    assert_eq!(
        json(&mut write, COMMENT, id).await,
        json(&mut write, COMMENT, 1).await
    );
    assert_eq!(write.approved_comment_count(1).await.unwrap(), 2);
    // Notes are not counted.
    let note = CommentFields {
        comment_type: "note".into(),
        ..commenter()
    };
    let note = write.insert_comment(&note).await.unwrap();
    assert_eq!(write.approved_comment_count(1).await.unwrap(), 2);
    assert_eq!(write.post_comment_ids(1).await.unwrap(), [note, id, 1]);

    let changed = CommentFields {
        post_id: 2,
        author: b"Ann".to_vec(),
        author_email: b"ann@a.test".to_vec(),
        author_url: b"http://a.test".to_vec(),
        author_ip: b"192.0.2.1".to_vec(),
        date: "2026-11-01 10:00:01".into(),
        date_gmt: "2026-11-01 05:00:02".into(),
        content: "Merci ✓".as_bytes().to_vec(),
        karma: -3,
        approved: "0".into(),
        agent: b"Agent".to_vec(),
        comment_type: "pingback".into(),
        parent: 1,
        user_id: 4,
    };
    assert_eq!(write.update_comment(id, &changed).await.unwrap(), 1);
    assert_eq!(
        json(&mut write, COMMENT, id).await,
        r#"[2, "Ann", "ann@a.test", "http://a.test", "192.0.2.1", "2026-11-01 10:00:01", "2026-11-01 05:00:02", "Merci ✓", -3, "0", "Agent", "pingback", 1, 4]"#
    );
    assert_eq!(write.update_comment(999_999, &changed).await.unwrap(), 0);

    assert_eq!(write.set_comment_status(id, "spam").await.unwrap(), 1);
    assert_eq!(json(&mut write, APPROVED, id).await, r#"["spam"]"#);
    assert_eq!(write.trash_post_comments(1).await.unwrap(), 2);
    assert_eq!(
        json(&mut write, APPROVED, note).await,
        r#"["post-trashed"]"#
    );
    assert_eq!(write.set_comments_status(&[1, note], "1").await.unwrap(), 2);
    assert_eq!(write.set_comments_status(&[], "1").await.unwrap(), 0);
    assert_eq!(json(&mut write, APPROVED, 1).await, r#"["1"]"#);
    assert_eq!(json(&mut write, APPROVED, note).await, r#"["1"]"#);

    assert_eq!(write.reparent_comments(1, 9).await.unwrap(), 1);
    assert!(json(&mut write, COMMENT, id).await.ends_with(", 9, 4]"));
    assert_eq!(write.delete_comment(note).await.unwrap(), 1);
    assert_eq!(write.delete_comment(note).await.unwrap(), 0);
    assert_eq!(write.post_comment_ids(1).await.unwrap(), [1]);
}

/// `get_page_of_comment()`'s count: approved top level comments before a
/// date, and the held ones of a user or an author's email.
#[tokio::test]
async fn comments_before_a_date_include_the_held_of_one_commenter() {
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = writer().await;
    let mut write = writer.begin().await.unwrap();
    let comment = |approved: &str, parent, user_id, email: &str, date: &str| CommentFields {
        approved: approved.into(),
        parent,
        user_id,
        author_email: email.as_bytes().to_vec(),
        date_gmt: date.into(),
        ..commenter()
    };
    let rows = [
        comment("1", 0, 0, "a@example.test", "2026-10-28 00:00:00"),
        comment("0", 0, 7, "Held@Example.test", "2026-10-28 00:00:01"),
        comment("0", 0, 0, "held@example.test", "2026-10-28 00:00:02"),
        comment("0", 0, 0, "other@example.test", "2026-10-28 00:00:03"),
        comment("0", 1, 7, "held@example.test", "2026-10-28 00:00:04"),
        comment("spam", 0, 7, "held@example.test", "2026-10-28 00:00:05"),
    ];
    for row in &rows {
        write.insert_comment(row).await.unwrap();
    }
    let end = "2026-10-29 00:00:00";
    let count =
        async |write: &mut Write<'_>, date, who| write.comments_before(1, date, who).await.unwrap();
    // The fixture's comment and the first are approved.
    assert_eq!(count(&mut write, end, None).await, 2);
    assert_eq!(count(&mut write, end, Some(Unapproved::User(7))).await, 3);
    assert_eq!(count(&mut write, end, Some(Unapproved::User(8))).await, 2);
    let email = |email| Some(Unapproved::Email(email));
    assert_eq!(count(&mut write, end, email(b"held@example.test")).await, 4);
    assert_eq!(
        count(&mut write, end, email(b"nobody@example.test")).await,
        2
    );
    // Strictly before the date.
    let date = "2026-10-28 00:00:02";
    assert_eq!(
        count(&mut write, date, email(b"held@example.test")).await,
        3
    );
    assert_eq!(
        write
            .comments_before(2, end, email(b"held@example.test"))
            .await
            .unwrap(),
        0
    );
}

#[tokio::test]
async fn reads_for_comment_writes() {
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = writer().await;
    let mut write = writer.begin().await.unwrap();
    let fixture = commenter();
    assert_eq!(write.comment(1).await.unwrap().unwrap(), fixture);
    assert_eq!(write.comment(999_999).await.unwrap(), None);
    let negative = CommentFields {
        karma: -3,
        parent: 1,
        user_id: 1,
        date: "0000-00-00 00:00:00".into(),
        ..commenter()
    };
    let id = write.insert_comment(&negative).await.unwrap();
    assert_eq!(write.comment(id).await.unwrap().unwrap(), negative);

    let (author, email) = (&fixture.author[..], &fixture.author_email[..]);
    let duplicate = async |write: &mut Write<'_>, parent, email, content: &[u8]| {
        let found = write.duplicate_comment((1, parent), author, email, content);
        found.await.unwrap()
    };
    assert_eq!(
        duplicate(&mut write, 0, Some(email), &fixture.content).await,
        Some(1)
    );
    assert_eq!(
        duplicate(&mut write, 0, None, &fixture.content).await,
        Some(1)
    );
    assert_eq!(
        duplicate(&mut write, 0, Some(b"x"), &fixture.content).await,
        None
    );
    assert_eq!(
        duplicate(&mut write, 1, None, &fixture.content).await,
        Some(id)
    );
    assert_eq!(duplicate(&mut write, 0, None, b"other").await, None);
    // Text that is not valid UTF-8 matches nothing, in any of the queries.
    assert_eq!(
        duplicate(&mut write, 0, Some(b"\xff"), &fixture.content).await,
        None
    );
    assert_eq!(duplicate(&mut write, 0, None, b"\xff").await, None);
    for (author, email) in [(&b"\xff"[..], email), (author, b"\xff")] {
        let approved = write.author_has_approved_comment(author, email).await;
        assert!(!approved.unwrap());
    }
    for (ip, email) in [(&b"\xff"[..], email), (b"127.0.0.1", b"\xff")] {
        let last = write.last_comment_date("2026-01-01 00:00:00", (0, ip), email);
        assert_eq!(last.await.unwrap(), None);
    }
    assert_eq!(write.user_id_by_email(b"\xff").await.unwrap(), None);
    write.set_comment_status(1, "trash").await.unwrap();
    assert_eq!(duplicate(&mut write, 0, None, &fixture.content).await, None);
    write.set_comment_status(1, "1").await.unwrap();

    assert!(
        write
            .author_has_approved_comment(author, email)
            .await
            .unwrap()
    );
    assert!(
        !write
            .author_has_approved_comment(author, b"x")
            .await
            .unwrap()
    );
    assert!(write.user_has_approved_comment(1).await.unwrap());
    assert!(!write.user_has_approved_comment(2).await.unwrap());
    write.set_comment_status(id, "0").await.unwrap();
    assert!(!write.user_has_approved_comment(1).await.unwrap());

    let since = "2026-10-27 08:08:15";
    let found = Some("2026-10-27 08:08:15".to_string());
    let later = "2026-10-27 08:08:16";
    for (since, user, email, last) in [
        (since, (0, &b""[..]), &b"x"[..], &found),
        (since, (0, b"x"), email, &found),
        (since, (1, b"x"), b"x", &found),
        (since, (2, b""), b"x", &None),
        (later, (0, b""), email, &None),
    ] {
        let date = write.last_comment_date(since, user, email).await.unwrap();
        assert_eq!(&date, last, "{since} {user:?}");
    }

    let note = |approved: &str, date: &str| CommentFields {
        comment_type: "note".into(),
        approved: approved.into(),
        parent: id,
        date_gmt: date.into(),
        ..commenter()
    };
    let older = write
        .insert_comment(&note("1", "2026-01-01 00:00:01"))
        .await
        .unwrap();
    let newer = write
        .insert_comment(&note("0", "2026-01-01 00:00:02"))
        .await
        .unwrap();
    write
        .insert_comment(&note("spam", "2026-01-01 00:00:03"))
        .await
        .unwrap();
    let reply = CommentFields {
        comment_type: "comment".into(),
        ..note("1", "2026-01-01 00:00:04")
    };
    let reply = write.insert_comment(&reply).await.unwrap();
    assert_eq!(write.child_note_ids(id).await.unwrap(), [newer, older]);
    // Notes of any status are replies to a note, comments are none.
    assert!(write.has_note_children(id).await.unwrap());
    assert!(!write.has_note_children(older).await.unwrap());
    let comment = CommentFields {
        comment_type: "comment".into(),
        parent: older,
        ..note("1", "2026-01-01 00:00:04")
    };
    let comment = write.insert_comment(&comment).await.unwrap();
    assert!(!write.has_note_children(older).await.unwrap());
    write.delete_comment(comment).await.unwrap();
    // The replies of comments, the notes left out.
    assert_eq!(write.comment_child_ids(&[id, 2]).await.unwrap(), [reply]);
    // Reactions, approved or not, newest first, and not counted.
    let reaction = |approved: &str, date: &str| CommentFields {
        comment_type: "reaction".into(),
        ..note(approved, date)
    };
    let first = write
        .insert_comment(&reaction("1", "2026-01-01 00:00:05"))
        .await
        .unwrap();
    let second = write
        .insert_comment(&reaction("1", "2026-01-01 00:00:06"))
        .await
        .unwrap();
    let held = write
        .insert_comment(&reaction("0", "2026-01-01 00:00:07"))
        .await
        .unwrap();
    assert_eq!(write.reaction_ids(id, true).await.unwrap(), [second, first]);
    assert_eq!(
        write.reaction_ids(id, false).await.unwrap(),
        [held, second, first]
    );
    assert_eq!(write.approved_comment_count(1).await.unwrap(), 2);

    // Each status counted on its post and on every post, notes left out.
    let (on_post, every) = (
        write.comment_counts(2).await.unwrap(),
        write.comment_counts(0).await.unwrap(),
    );
    let mut trashed = 0;
    for approved in ["1", "0", "spam", "trash", "post-trashed"] {
        let comment = CommentFields {
            post_id: 2,
            approved: approved.into(),
            date_gmt: "2001-01-01 00:00:00".into(),
            ..commenter()
        };
        trashed = write.insert_comment(&comment).await.unwrap();
    }
    let note = CommentFields {
        post_id: 2,
        ..note("1", "2001-01-01 00:00:00")
    };
    write.insert_comment(&note).await.unwrap();
    assert_eq!(
        write.comment_counts(2).await.unwrap(),
        on_post.map(|n| n + 1)
    );
    assert_eq!(write.comment_counts(0).await.unwrap(), every.map(|n| n + 1));
    assert_eq!(write.comment_counts(3).await.unwrap(), [0; 5]);
    let trash = write
        .comment_ids_before("TRASH", "2001-01-01 00:00:01")
        .await
        .unwrap();
    let trash_id = trashed - 1;
    assert!(
        trash.contains(&trash_id) && !trash.contains(&trashed),
        "{trash:?}"
    );
    let same = write
        .comment_ids_before("trash", "2001-01-01 00:00:00")
        .await
        .unwrap();
    assert!(!same.contains(&trash_id));

    assert_eq!(write.post_author(1).await.unwrap(), Some(1));
    assert_eq!(write.post_author(999_999).await.unwrap(), None);
    let admin = b"admin@default-install.test";
    assert_eq!(write.user_id_by_email(admin).await.unwrap(), Some(1));
    assert_eq!(write.user_id_by_email(b"x").await.unwrap(), None);

    let meta = Meta::Comment;
    assert_eq!(write.meta_value(meta, id, "k").await.unwrap(), None);
    write.add_meta(meta, id, "k", Some(b"first")).await.unwrap();
    write
        .add_meta(meta, id, "k", Some(b"second"))
        .await
        .unwrap();
    let other = write.add_meta(meta, id, "other", Some(b"x")).await.unwrap();
    let first = write.meta_value(meta, id, "k").await.unwrap();
    assert_eq!(first.as_deref(), Some(&b"first"[..]));
    let row = write.meta_row(meta, other).await.unwrap();
    assert_eq!(row, Some((id, b"other".to_vec(), Some(b"x".to_vec()))));
    let set = write.set_meta_row(meta, other, "named", None).await;
    assert_eq!(set.unwrap(), 1);
    let row = write.meta_row(meta, other).await.unwrap();
    assert_eq!(row, Some((id, b"named".to_vec(), None)));
    assert_eq!(write.meta_row(meta, 999_999).await.unwrap(), None);
}

const USER: &str = "SELECT JSON_ARRAY(user_login, user_pass, user_nicename, user_email, \
     user_url, user_registered, user_activation_key, user_status, display_name) FROM wp_users \
     WHERE ID = ?";

/// The fixture's user, as PHP wrote it.
fn admin() -> UserFields {
    UserFields {
        pass: "$wp$2y$12$oTWwBUm/cGYLVYatp9uRquXfzapyeNrt0SakypqV5OhX9dDbTRA5C".into(),
        nicename: b"admin".to_vec(),
        email: b"admin@default-install.test".to_vec(),
        url: b"http://default-install.test".to_vec(),
        registered: "2026-10-27 08:08:15".into(),
        activation_key: String::new(),
        display_name: b"admin".to_vec(),
    }
}

#[tokio::test]
async fn writes_users() {
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = writer().await;
    let mut write = writer.begin().await.unwrap();
    let id = write.insert_user(b"admin", &admin()).await.unwrap();
    // The action lists the user it added, in time; one cut there goes on.
    let query = hyscribe_model::UserQuery {
        include: vec![id],
        limit: Some(1),
        ..Default::default()
    };
    let second = std::time::Duration::from_secs(1);
    let (users, found) = write.listed_users(&query, true, second).await.unwrap();
    assert_eq!((users[0].id, found), (id, 1));
    let (users, found) = write.listed_users(&query, false, second).await.unwrap();
    assert_eq!((users.len(), found), (1, 0));
    let late = write.listed_users(&query, true, std::time::Duration::ZERO);
    assert!(late.await.unwrap_err().0.contains("past its time"));
    assert!(id > 1);
    assert_eq!(
        json(&mut write, USER, id).await,
        json(&mut write, USER, 1).await
    );

    let changed = UserFields {
        pass: "$wp$hash".into(),
        nicename: b"ann".to_vec(),
        email: b"ann@a.test".to_vec(),
        url: b"http://a.test".to_vec(),
        registered: "2026-11-01 10:00:01".into(),
        activation_key: "1700000000:key".into(),
        display_name: "Ann ✓".as_bytes().to_vec(),
    };
    assert_eq!(write.update_user(id, &changed).await.unwrap(), 1);
    assert_eq!(
        json(&mut write, USER, id).await,
        r#"["admin", "$wp$hash", "ann", "ann@a.test", "http://a.test", "2026-11-01 10:00:01", "1700000000:key", 0, "Ann ✓"]"#
    );
    assert_eq!(write.update_user(999_999, &changed).await.unwrap(), 0);

    // The nicename and display name follow the login where they equal the
    // old one as the collation compares, here without case.
    let shown = UserFields {
        nicename: b"Admin".to_vec(),
        display_name: b"Ann Admin".to_vec(),
        ..changed.clone()
    };
    assert_eq!(write.update_user(id, &shown).await.unwrap(), 1);
    let new = (&b"Robert B"[..], &b"robert-b"[..]);
    write.rename_user(id, b"admin", new).await.unwrap();
    assert_eq!(
        json(&mut write, USER, id).await,
        r#"["Robert B", "$wp$hash", "robert-b", "ann@a.test", "http://a.test", "2026-11-01 10:00:01", "1700000000:key", 0, "Ann Admin"]"#
    );
    // The reset key alone is emptied, whoever the user.
    assert_eq!(write.clear_activation_key(id).await.unwrap(), 1);
    assert_eq!(
        json(&mut write, USER, id).await,
        r#"["Robert B", "$wp$hash", "robert-b", "ann@a.test", "http://a.test", "2026-11-01 10:00:01", "", 0, "Ann Admin"]"#
    );
    assert_eq!(write.clear_activation_key(999_999).await.unwrap(), 0);
    // A key set alone writes its column only.
    assert_eq!(
        write
            .set_activation_key(id, "1700000001:new")
            .await
            .unwrap(),
        1
    );
    assert_eq!(
        json(&mut write, USER, id).await,
        r#"["Robert B", "$wp$hash", "robert-b", "ann@a.test", "http://a.test", "2026-11-01 10:00:01", "1700000001:new", 0, "Ann Admin"]"#
    );
    assert_eq!(write.set_activation_key(999_999, "x").await.unwrap(), 0);
    // Another user's login is never matched by ID.
    write.rename_user(1, b"Robert B", new).await.unwrap();
    assert_eq!(write.user_id_by_login(b"admin").await.unwrap(), Some(1));

    sqlx::query("INSERT INTO wp_links (link_owner) VALUES (?), (?)")
        .bind(id)
        .bind(id)
        .execute(write.tx.conn())
        .await
        .unwrap();
    assert_eq!(write.reassign_links(id, 1).await.unwrap(), 2);
    assert_eq!(write.reassign_links(id, 1).await.unwrap(), 0);
    assert_eq!(write.delete_user(id).await.unwrap(), 1);
    assert_eq!(write.delete_user(id).await.unwrap(), 0);
}

const OPTION: &str =
    "SELECT JSON_ARRAY(option_name, option_value, autoload) FROM wp_options WHERE option_id = ?";

#[tokio::test]
async fn writes_options() {
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = writer().await;
    let mut write = writer.begin().await.unwrap();
    let name = "hyscribe_test";
    assert_eq!(
        write
            .add_option(name, "a ✓".as_bytes(), "off")
            .await
            .unwrap(),
        1
    );
    let id: u64 = sqlx::query_scalar("SELECT option_id FROM wp_options WHERE option_name = ?")
        .bind(name)
        .fetch_one(write.tx.conn())
        .await
        .unwrap();
    assert_eq!(
        json(&mut write, OPTION, id).await,
        r#"["hyscribe_test", "a ✓", "off"]"#
    );
    assert_eq!(
        write.option_for_update("HYSCRIBE_TEST").await.unwrap(),
        Some((name.into(), "a ✓".as_bytes().to_vec(), "off".into()))
    );
    assert_eq!(
        write.option_for_update("hyscribe_none").await.unwrap(),
        None
    );
    // Adding it again replaces it, in the same row.
    assert_eq!(write.add_option(name, b"b", "on").await.unwrap(), 2);
    assert_eq!(
        json(&mut write, OPTION, id).await,
        r#"["hyscribe_test", "b", "on"]"#
    );
    assert_eq!(write.update_option(name, b"c").await.unwrap(), 1);
    assert_eq!(
        json(&mut write, OPTION, id).await,
        r#"["hyscribe_test", "c", "on"]"#
    );
    assert_eq!(
        write
            .update_option_autoload(name, b"d", "auto-off")
            .await
            .unwrap(),
        1
    );
    assert_eq!(
        json(&mut write, OPTION, id).await,
        r#"["hyscribe_test", "d", "auto-off"]"#
    );
    assert_eq!(
        write.option_autoload(name).await.unwrap().as_deref(),
        Some("auto-off")
    );
    assert_eq!(write.option_autoload("hyscribe_none").await.unwrap(), None);
    // A transient's two options come from one statement, whichever exist.
    let pair = write.option_pair(name, "hyscribe_none").await.unwrap();
    assert_eq!(pair, (Some("auto-off".into()), None, Some(b"d".to_vec())));
    write.add_option("hyscribe_t", b"9", "off").await.unwrap();
    let pair = write.option_pair(name, "hyscribe_t").await.unwrap();
    let both = (
        Some("auto-off".into()),
        Some(b"9".to_vec()),
        Some(b"d".to_vec()),
    );
    assert_eq!(pair, both);
    let pair = write
        .option_pair("hyscribe_none", "hyscribe_t")
        .await
        .unwrap();
    assert_eq!(pair, (None, Some(b"9".to_vec()), None));
    // A row the collation matches by accent is neither of the two names.
    let pair = write
        .option_pair("hyscribe_t\u{e9}st", "hyscribe_none")
        .await
        .unwrap();
    assert_eq!(pair, (None, None, None));
    write.delete_option("hyscribe_t").await.unwrap();
    // The options whose names start with a prefix, by name, and no other.
    write
        .add_option("hyscribe_test2", b"e", "on")
        .await
        .unwrap();
    let found = write.options_starting("hyscribe_test").await.unwrap();
    let names: Vec<&str> = found.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(names, ["hyscribe_test", "hyscribe_test2"]);
    assert_eq!(found[1].1, b"e");
    assert!(
        write
            .options_starting("hyscribe_test2x")
            .await
            .unwrap()
            .is_empty()
    );
    assert_eq!(write.update_option("hyscribe_none", b"x").await.unwrap(), 0);
    assert_eq!(
        write
            .update_option_autoload("hyscribe_none", b"x", "on")
            .await
            .unwrap(),
        0
    );
    assert_eq!(write.delete_option(name).await.unwrap(), 1);
    assert_eq!(write.delete_option(name).await.unwrap(), 0);
}

const TERM: &str = "SELECT JSON_ARRAY(name, slug, term_group) FROM wp_terms WHERE term_id = ?";

const TAXONOMY: &str = "SELECT JSON_ARRAY(term_id, taxonomy, description, parent, count) \
     FROM wp_term_taxonomy WHERE term_taxonomy_id = ?";

/// As JSON text: MySQL's `JSON_ARRAYAGG()` takes no `ORDER BY`.
const ORDERS: &str = "SELECT CONCAT('[', GROUP_CONCAT(CONCAT('[', term_taxonomy_id, ', ', \
     term_order, ']') ORDER BY term_taxonomy_id SEPARATOR ', '), ']') \
     FROM wp_term_relationships WHERE object_id = ?";

#[tokio::test]
async fn writes_terms() {
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = writer().await;
    let mut write = writer.begin().await.unwrap();
    let term = write
        .insert_term(b"Uncategorized", b"uncategorized", 0)
        .await
        .unwrap();
    assert!(term > 1);
    assert_eq!(
        json(&mut write, TERM, term).await,
        json(&mut write, TERM, 1).await
    );
    let tt = write
        .insert_term_taxonomy((term, "category"), b"", 0)
        .await
        .unwrap();
    assert!(tt > 1);
    assert_eq!(
        json(&mut write, TAXONOMY, tt).await,
        format!(r#"[{term}, "category", "", 0, 0]"#)
    );

    assert_eq!(
        write
            .update_term(term, "Café ✓".as_bytes(), b"cafe", 2)
            .await
            .unwrap(),
        1
    );
    assert_eq!(
        json(&mut write, TERM, term).await,
        r#"["Café ✓", "cafe", 2]"#
    );
    assert_eq!(write.update_term(999_999, b"x", b"x", 0).await.unwrap(), 0);
    assert_eq!(write.set_term_slug(term, b"cafe-2").await.unwrap(), 1);
    assert_eq!(
        json(&mut write, TERM, term).await,
        r#"["Café ✓", "cafe-2", 2]"#
    );
    let update = write.update_term_taxonomy(tt, (term, "post_tag"), b"About", 1);
    assert_eq!(update.await.unwrap(), 1);
    assert_eq!(
        json(&mut write, TAXONOMY, tt).await,
        format!(r#"[{term}, "post_tag", "About", 1, 0]"#)
    );
    assert_eq!(write.reparent_terms("category", 1, 3).await.unwrap(), 0);
    assert_eq!(write.reparent_terms("post_tag", 1, 3).await.unwrap(), 1);
    assert_eq!(write.set_term_count(tt, 4).await.unwrap(), 1);
    assert_eq!(
        json(&mut write, TAXONOMY, tt).await,
        format!(r#"[{term}, "post_tag", "About", 3, 4]"#)
    );
    assert_eq!(write.term_taxonomy_count(term).await.unwrap(), 1);
    let second = write
        .insert_term_taxonomy((term, "category"), b"", 0)
        .await
        .unwrap();
    assert_eq!(write.term_taxonomy_count(term).await.unwrap(), 2);

    // The counts, as PHP recomputes them.
    assert_eq!(
        write
            .term_post_count(1, &["publish"], &["post"])
            .await
            .unwrap(),
        1
    );
    assert_eq!(write.add_relationship(2, 1).await.unwrap(), 1);
    assert_eq!(
        write
            .term_post_count(1, &["publish"], &["post"])
            .await
            .unwrap(),
        1
    );
    assert_eq!(
        write
            .term_post_count(1, &["publish"], &["post", "page"])
            .await
            .unwrap(),
        2
    );
    assert_eq!(write.term_object_count(1).await.unwrap(), 2);
    assert_eq!(write.term_object_count(999_999).await.unwrap(), 0);
    assert_eq!(
        write
            .term_post_count(1, &["draft"], &["post", "page"])
            .await
            .unwrap(),
        0
    );
    assert_eq!(write.term_post_count(1, &[], &["post"]).await.unwrap(), 0);
    assert_eq!(
        write.term_post_count(1, &["publish"], &[]).await.unwrap(),
        0
    );
    assert_eq!(write.add_relationship(1, tt).await.unwrap(), 1);
    assert_eq!(write.add_relationship(1, second).await.unwrap(), 1);
    assert_eq!(
        write.remove_relationships(1, &[tt, second]).await.unwrap(),
        2
    );
    assert_eq!(write.remove_relationships(1, &[]).await.unwrap(), 0);
    assert_eq!(json(&mut write, ORDERS, 1).await, "[[1, 0]]");

    assert_eq!(write.delete_term_taxonomy(tt).await.unwrap(), 1);
    assert_eq!(write.delete_term_taxonomy(tt).await.unwrap(), 0);
    assert_eq!(write.term_taxonomy_count(term).await.unwrap(), 1);
    assert_eq!(write.delete_term(term).await.unwrap(), 1);
    assert_eq!(write.delete_term(term).await.unwrap(), 0);
}

#[tokio::test]
async fn counts_attachments_for_a_term_taxonomy() {
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = writer().await;
    let mut write = writer.begin().await.unwrap();
    let draft_parent = write
        .insert_post(&PostFields {
            status: "draft".into(),
            ..hello()
        })
        .await
        .unwrap();
    let attachment = |status: &str, parent: u64| PostFields {
        post_type: "attachment".into(),
        status: status.into(),
        parent,
        ..hello()
    };
    let of_published = write.insert_post(&attachment("inherit", 1)).await.unwrap();
    let of_draft = write
        .insert_post(&attachment("inherit", draft_parent))
        .await
        .unwrap();
    let orphan = write.insert_post(&attachment("inherit", 0)).await.unwrap();
    let published = write.insert_post(&attachment("publish", 0)).await.unwrap();
    let term = write.insert_term(b"Photos", b"photos", 0).await.unwrap();
    let tt = write
        .insert_term_taxonomy((term, "ext_media"), b"", 0)
        .await
        .unwrap();
    for object in [of_published, of_draft, orphan, published, 1] {
        write.add_relationship(object, tt).await.unwrap();
    }
    assert_eq!(
        write.term_attachment_count(tt, &["publish"]).await.unwrap(),
        2
    );
    assert_eq!(
        write.term_attachment_count(tt, &["draft"]).await.unwrap(),
        1
    );
    assert_eq!(
        write
            .term_attachment_count(tt, &["publish", "draft"])
            .await
            .unwrap(),
        3
    );
    assert_eq!(
        write.term_attachment_count(tt, &["inherit"]).await.unwrap(),
        3
    );
    assert_eq!(write.term_attachment_count(tt, &[]).await.unwrap(), 0);
    assert_eq!(
        write
            .term_attachment_count(MISSING, &["publish"])
            .await
            .unwrap(),
        0
    );
}

#[tokio::test]
async fn reads_terms_inside_the_action() {
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = writer().await;
    let mut write = writer.begin().await.unwrap();
    let uncategorized = TermRow {
        term_id: 1,
        name: b"Uncategorized".to_vec(),
        slug: b"uncategorized".to_vec(),
        term_group: 0,
        term_taxonomy_id: 1,
        description: Vec::new(),
        parent: 0,
        count: 1,
    };
    assert_eq!(
        write.term_in("category", 1).await.unwrap(),
        Some(uncategorized.clone())
    );
    assert_eq!(write.term_in("post_tag", 1).await.unwrap(), None);
    let news = write.insert_term(b"News", b"news", 3).await.unwrap();
    let news_tt = write
        .insert_term_taxonomy((news, "category"), b"What", 1)
        .await
        .unwrap();
    let alpha = write.insert_term(b"Alpha", b"alpha", 0).await.unwrap();
    let alpha_tt = write
        .insert_term_taxonomy((alpha, "category"), b"", 1)
        .await
        .unwrap();
    let id = |term: Option<TermRow>| term.map(|term| term.term_id);

    // Names and slugs compare under the column's collation.
    let found = write.term_by_slug("category", Some("NEWS")).await.unwrap();
    let found = found.unwrap();
    assert_eq!(
        (found.term_id, found.term_taxonomy_id, found.term_group),
        (news, news_tt, 3)
    );
    assert_eq!((found.parent, &found.description[..]), (1, &b"What"[..]));
    let first = write.term_by_slug("category", None).await.unwrap();
    assert_eq!(first, Some(uncategorized.clone()));
    assert_eq!(write.term_by_slug("post_tag", None).await.unwrap(), None);
    let named = write.term_by_name("category", "news").await.unwrap();
    assert_eq!(id(named), Some(news));
    assert_eq!(write.term_by_name("category", "").await.unwrap(), None);
    let under = write.terms_under("category", 1, None).await.unwrap();
    let under: Vec<u64> = under.into_iter().map(|term| term.term_id).collect();
    assert_eq!(under, [alpha, news]);
    let named = write
        .terms_under("category", 1, Some("NEWS"))
        .await
        .unwrap();
    assert_eq!(named.len(), 1);
    let top = write.terms_under("category", 0, None).await.unwrap();
    assert_eq!(top, [uncategorized]);

    let newer = write.insert_term(b"News", b"news", 0).await.unwrap();
    let newer_tt = write
        .insert_term_taxonomy((newer, "category"), b"", 1)
        .await
        .unwrap();
    let older = write
        .older_duplicate(("category", 1), "news", (newer, newer_tt))
        .await
        .unwrap();
    assert_eq!(id(older), Some(news));
    for (place, slug, ids) in [
        (("category", 1), "news", (news, news_tt)),
        (("category", 0), "news", (newer, newer_tt)),
        (("post_tag", 1), "news", (newer, newer_tt)),
        (("category", 1), "missing", (newer, newer_tt)),
        (("category", 1), "news", (newer, news_tt)),
    ] {
        let older = write.older_duplicate(place, slug, ids).await.unwrap();
        assert_eq!(older, None);
    }

    assert!(write.term_exists(1).await.unwrap());
    assert!(!write.term_exists(MISSING).await.unwrap());
    for (slug, name, matches) in [
        (Some("uncategorized"), "x", true),
        (Some("x"), "Uncategorized", true),
        (Some("x"), "y", false),
        (None, "y", true),
    ] {
        assert_eq!(write.term_matches(slug, name).await.unwrap(), matches);
    }
    assert!(write.slug_taken("alpha", 0).await.unwrap());
    assert!(!write.slug_taken("alpha", alpha).await.unwrap());
    assert!(!write.slug_taken("nope", 0).await.unwrap());

    assert_eq!(write.object_terms(1, "category").await.unwrap(), [(1, 1)]);
    write.add_relationship(1, alpha_tt).await.unwrap();
    let terms = write.object_terms(1, "category").await.unwrap();
    assert_eq!(terms, [(1, 1), (alpha, alpha_tt)]);
    assert!(write.object_terms(1, "post_tag").await.unwrap().is_empty());
    assert!(write.has_relationship(1, alpha_tt).await.unwrap());
    assert!(!write.has_relationship(2, alpha_tt).await.unwrap());
    write.add_relationship(2, alpha_tt).await.unwrap();
    assert_eq!(write.term_object_ids(alpha_tt).await.unwrap(), [1, 2]);
    assert_eq!(write.max_term_group().await.unwrap(), 3);
    let parents = write.term_parents("category").await.unwrap();
    assert_eq!(parents, [(1, 0), (news, 1), (alpha, 1), (newer, 1)]);
    assert!(write.term_parents("post_tag").await.unwrap().is_empty());

    // Menu items linking to a term or a post; a post, a custom link and an
    // auto-draft do not.
    let menu_item = PostFields {
        post_type: "nav_menu_item".into(),
        ..hello()
    };
    let unsaved = PostFields {
        status: "auto-draft".into(),
        ..menu_item.clone()
    };
    let news_text = news.to_string();
    let mut items = Vec::new();
    for (post, kind) in [
        (&hello(), &b"taxonomy"[..]),
        (&menu_item, b"custom"),
        (&unsaved, b"taxonomy"),
        (&menu_item, b"taxonomy"),
        (&menu_item, b"post_type"),
    ] {
        let item = write.insert_post(post).await.unwrap();
        for (key, value) in [
            ("_menu_item_object_id", news_text.as_bytes()),
            ("_menu_item_type", kind),
            ("_menu_item_object", b"category"),
        ] {
            write
                .add_meta(Meta::Post, item, key, Some(value))
                .await
                .unwrap();
        }
        items.push(item);
    }
    for (id, taxonomy, linked) in [
        (news, Some("category"), &items[3..4]),
        (news, Some("post_tag"), &[]),
        (alpha, Some("category"), &[]),
        (news, None, &items[4..]),
        (alpha, None, &[]),
    ] {
        let found = write.linked_menu_items(id, taxonomy).await.unwrap();
        assert_eq!(found, linked, "{taxonomy:?}");
    }
    // Only a draft item orphaned before the time is one to delete.
    let draft = PostFields {
        status: "draft".into(),
        ..menu_item.clone()
    };
    for (post, time) in [(&draft, "99"), (&draft, "100"), (&menu_item, "5")] {
        let item = write.insert_post(post).await.unwrap();
        let time = Some(time.as_bytes());
        write
            .add_meta(Meta::Post, item, "_menu_item_orphaned", time)
            .await
            .unwrap();
        items.push(item);
    }
    let orphaned = write.orphaned_menu_items(100).await.unwrap();
    assert_eq!(orphaned, items[5..6]);

    let default = write.option_value("default_category").await.unwrap();
    assert_eq!(default.as_deref(), Some(&b"1"[..]));
    assert_eq!(write.option_value("hyscribe_missing").await.unwrap(), None);
}

#[tokio::test]
async fn writes_meta() {
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = writer().await;
    let mut write = writer.begin().await.unwrap();
    // The rows PHP wrote for the same meta.
    let template = write
        .add_meta(Meta::Post, 2, "_wp_page_template", Some(b"default"))
        .await
        .unwrap();
    let post_row =
        "SELECT JSON_ARRAY(post_id, meta_key, meta_value) FROM wp_postmeta WHERE meta_id = ?";
    assert_eq!(
        json(&mut write, post_row, template).await,
        json(&mut write, post_row, 1).await
    );
    let nickname = write
        .add_meta(Meta::User, 1, "nickname", Some(b"admin"))
        .await
        .unwrap();
    let user_row =
        "SELECT JSON_ARRAY(user_id, meta_key, meta_value) FROM wp_usermeta WHERE umeta_id = ?";
    assert_eq!(
        json(&mut write, user_row, nickname).await,
        json(&mut write, user_row, 1).await
    );

    let kinds = [
        (Meta::Post, post_row),
        (
            Meta::Comment,
            "SELECT JSON_ARRAY(comment_id, meta_key, meta_value) FROM wp_commentmeta WHERE meta_id = ?",
        ),
        (
            Meta::Term,
            "SELECT JSON_ARRAY(term_id, meta_key, meta_value) FROM wp_termmeta WHERE meta_id = ?",
        ),
        (Meta::User, user_row),
    ];
    let key = "hyscribe_key";
    for (meta, row) in kinds {
        let one = write.add_meta(meta, 1, key, Some(b"one")).await.unwrap();
        let two = write
            .add_meta(meta, 1, key, Some("two ✓".as_bytes()))
            .await
            .unwrap();
        let other = write.add_meta(meta, 2, key, Some(b"one")).await.unwrap();
        assert_eq!(
            json(&mut write, row, two).await,
            r#"[1, "hyscribe_key", "two ✓"]"#
        );
        assert_eq!(
            sorted(write.meta_ids(meta, 1, key).await.unwrap()),
            [one, two]
        );
        assert!(write.meta_ids(meta, 3, key).await.unwrap().is_empty());
        let valued = write.meta_ids_valued(meta, (1, key), b"one").await.unwrap();
        assert_eq!(valued, [one]);
        assert_eq!(
            sorted(write.meta_ids_of_key(meta, key).await.unwrap()),
            [one, two, other]
        );
        let valued = write
            .meta_ids_of_key_valued(meta, key, b"one")
            .await
            .unwrap();
        assert_eq!(sorted(valued), [one, other]);
        let all = write.object_meta_ids(meta, 1).await.unwrap();
        assert!(all.contains(&one) && all.contains(&two) && !all.contains(&other));

        let from = write
            .update_meta_from(meta, (1, key), b"one", Some(b"uno"))
            .await
            .unwrap();
        assert_eq!(from, 1);
        assert_eq!(
            json(&mut write, row, one).await,
            r#"[1, "hyscribe_key", "uno"]"#
        );
        assert_eq!(
            json(&mut write, row, other).await,
            r#"[2, "hyscribe_key", "one"]"#
        );
        assert_eq!(
            write
                .update_meta(meta, 1, key, Some(b"both"))
                .await
                .unwrap(),
            2
        );
        assert_eq!(
            json(&mut write, row, two).await,
            r#"[1, "hyscribe_key", "both"]"#
        );
        assert_eq!(write.delete_meta(meta, &[one, two]).await.unwrap(), 2);
        assert_eq!(write.delete_meta(meta, &[]).await.unwrap(), 0);
        assert_eq!(write.meta_ids_of_key(meta, key).await.unwrap(), [other]);
    }
}

/// Every write method on a site whose tables are missing, so each fails:
/// the error paths, and for the portability guard every write statement.
pub(crate) async fn every_write() -> Vec<DbError> {
    let mut config = fixture_config();
    config.prefix = Prefix::new("missing_").unwrap();
    let writer = Writer::open(&config, Mode::Primary).await.unwrap().unwrap();
    let mut errors = vec![writer.begin().await.err().unwrap()];
    let mut w = Write {
        writer: Held::Borrowed(&writer),
        savepoints: Vec::new(),
        after_commit: Vec::new(),
        tx: Tx::Own(writer.pool.begin().await.unwrap()),
        budget: None,
        failed: None,
        changes: crate::cache::Changes::default(),
        core: crate::Wrote::default(),
        posts: Default::default(),
        held: false,
        server: None,
        by: None,
    };
    // Each statement runs: the error one leaves would stop the next.
    macro_rules! alone {
        ($call:expr) => {{
            let err = $call;
            w.failed = None;
            err
        }};
    }
    let post = hello();
    let comment = commenter();
    let user = admin();
    let meta = Meta::Post;
    let ids = [
        alone!(w.child_ids(1, "page").await.err()),
        alone!(w.child_term_taxonomy_ids(1).await.err()),
        alone!(w.post_comment_ids(1).await.err()),
        alone!(w.meta_ids(meta, 1, "k").await.err()),
        alone!(w.meta_ids_valued(meta, (1, "k"), b"v").await.err()),
        alone!(w.meta_ids_of_key(meta, "k").await.err()),
        alone!(w.meta_ids_of_key_valued(meta, "k", b"v").await.err()),
        alone!(w.object_meta_ids(meta, 1).await.err()),
        alone!(w.trashed_post_ids_named(b"n", 1).await.err()),
        alone!(w.status_post_ids("post", "trash").await.err()),
        alone!(w.custom_css_post_id(b"n").await.err()),
        alone!(w.revision_ids(1).await.err()),
        alone!(w.autosave_id(1, b"n", 1).await.err()),
        alone!(w.object_meta(meta, 1).await.err()),
        alone!(w.user(1).await.err()),
        alone!(w.user_id_by_login(b"u").await.err()),
        alone!(w.user_id_by_email(b"e").await.err()),
        alone!(w.nicename_owner(b"n", b"u").await.err()),
        alone!(w.author_post_ids_of_types(1, &["post"]).await.err()),
        alone!(w.owner_link_ids(1).await.err()),
    ];
    let post_reads = [
        alone!(w.post(1).await.err()),
        alone!(w.post_comments(1).await.err()),
        alone!(w.post_name_used(b"n", "post", 1).await.err()),
        alone!(w.any_post_name_used(b"n", 1).await.err()),
        alone!(w.sibling_name_used(b"n", ("page", 0), 1).await.err()),
        alone!(w.published_post_exists().await.err()),
        alone!(w.insert_post_with_id(990, &post).await.err()),
    ];
    let counts = [
        alone!(w.approved_comment_count(1).await.err()),
        alone!(w.comments_waiting().await.err()),
        alone!(w.comment_counts(1).await.err()),
        alone!(w.comment_ids_before("trash", "2001-01-01").await.err()),
        alone!(w.comment_child_ids(&[1]).await.err()),
        alone!(w.term_taxonomy_count(1).await.err()),
        alone!(w.term_post_count(1, &["publish"], &["post"]).await.err()),
        alone!(w.term_attachment_count(1, &["publish"]).await.err()),
        alone!(w.user_count().await.err()),
    ];
    let writes = [
        alone!(w.insert_post(&post).await.err()),
        alone!(w.update_post(1, &post).await.err()),
        alone!(w.set_post_name(1, b"n").await.err()),
        alone!(w.set_post_guid(1, b"g").await.err()),
        alone!(w.set_comment_count(1, 1).await.err()),
        alone!(w.reparent_posts(1, "page", 0).await.err()),
        alone!(w.set_attachments_parent(&[1], 0).await.err()),
        alone!(w.reassign_posts(1, 2).await.err()),
        alone!(w.delete_post(1).await.err()),
        alone!(w.insert_comment(&comment).await.err()),
        alone!(w.update_comment(1, &comment).await.err()),
        alone!(w.set_comment_status(1, "1").await.err()),
        alone!(w.set_comments_status(&[1], "1").await.err()),
        alone!(w.trash_post_comments(1).await.err()),
        alone!(w.reparent_comments(1, 0).await.err()),
        alone!(w.delete_comment(1).await.err()),
        alone!(w.insert_user(b"u", &user).await.err()),
        alone!(w.update_user(1, &user).await.err()),
        alone!(w.rename_user(1, b"u", (b"v", b"v")).await.err()),
        alone!(w.clear_activation_key(1).await.err()),
        alone!(w.set_activation_key(1, "k").await.err()),
        alone!(w.reassign_links(1, 2).await.err()),
        alone!(w.delete_link(1).await.err()),
        alone!(w.delete_user(1).await.err()),
        alone!(w.add_option("o", b"v", "on").await.err()),
        alone!(w.update_option("o", b"v").await.err()),
        alone!(w.update_option_autoload("o", b"v", "on").await.err()),
        alone!(w.delete_option("o").await.err()),
        alone!(w.option_autoload("o").await.err()),
        alone!(w.option_pair("o", "p").await.err()),
        alone!(w.add_meta(meta, 1, "k", Some(b"v")).await.err()),
        alone!(w.update_meta(meta, 1, "k", Some(b"v")).await.err()),
        alone!(
            w.update_meta_from(meta, (1, "k"), b"p", Some(b"v"))
                .await
                .err()
        ),
        alone!(w.delete_meta(meta, &[1]).await.err()),
        alone!(w.insert_term(b"n", b"s", 0).await.err()),
        alone!(w.update_term(1, b"n", b"s", 0).await.err()),
        alone!(w.set_term_slug(1, b"s").await.err()),
        alone!(w.delete_term(1).await.err()),
        alone!(w.insert_term_taxonomy((1, "category"), b"", 0).await.err()),
        alone!(
            w.update_term_taxonomy(1, (1, "category"), b"", 0)
                .await
                .err()
        ),
        alone!(w.reparent_terms("category", 1, 0).await.err()),
        alone!(w.set_term_count(1, 1).await.err()),
        alone!(w.delete_term_taxonomy(1).await.err()),
        alone!(w.add_relationship(1, 1).await.err()),
        alone!(w.remove_relationships(1, &[1]).await.err()),
    ];
    let since = "2026-01-01 00:00:00";
    let reads = [
        alone!(w.comment(1).await.err()),
        alone!(
            w.duplicate_comment((1, 0), b"a", Some(b"e"), b"c")
                .await
                .err()
        ),
        alone!(w.duplicate_comment((1, 0), b"a", None, b"c").await.err()),
        alone!(w.user_has_approved_comment(1).await.err()),
        alone!(w.comments_before(1, since, None).await.err()),
        alone!(
            w.comments_before(1, since, Some(Unapproved::User(1)))
                .await
                .err()
        ),
        alone!(
            w.comments_before(1, since, Some(Unapproved::Email(b"e")))
                .await
                .err()
        ),
        alone!(w.author_has_approved_comment(b"a", b"e").await.err()),
        alone!(w.last_comment_date(since, (0, b"ip"), b"e").await.err()),
        alone!(w.last_comment_date(since, (1, b""), b"e").await.err()),
        alone!(w.child_note_ids(1).await.err()),
        alone!(w.reaction_ids(1, true).await.err()),
        alone!(w.reaction_ids(1, false).await.err()),
        alone!(w.post_author(1).await.err()),
        alone!(w.user_id_by_email(b"e").await.err()),
        alone!(w.meta_value(meta, 1, "k").await.err()),
        alone!(w.meta_row(meta, 1).await.err()),
        alone!(w.set_meta_row(meta, 1, "k", None).await.err()),
        alone!(w.term_in("category", 1).await.err()),
        alone!(w.term_by_slug("category", None).await.err()),
        alone!(w.term_by_name("category", "n").await.err()),
        alone!(w.terms_under("category", 0, None).await.err()),
        alone!(w.older_duplicate(("category", 0), "s", (2, 2)).await.err()),
        alone!(w.term_exists(1).await.err()),
        alone!(w.term_matches(None, "n").await.err()),
        alone!(w.slug_taken("s", 0).await.err()),
        alone!(w.object_terms(1, "category").await.err()),
        alone!(w.has_relationship(1, 1).await.err()),
        alone!(w.term_object_ids(1).await.err()),
        alone!(w.max_term_group().await.err()),
        alone!(w.term_parents("category").await.err()),
        alone!(
            w.term_ids(&hyscribe_model::TermQuery::default())
                .await
                .err()
        ),
        alone!(w.linked_menu_items(1, Some("category")).await.err()),
        alone!(w.orphaned_menu_items(1).await.err()),
        alone!(w.option_value("o").await.err()),
    ];
    for error in ids
        .into_iter()
        .chain(counts)
        .chain(post_reads)
        .chain(writes)
        .chain(reads)
    {
        errors.push(error.expect("a missing table fails"));
    }
    errors
}

#[tokio::test]
async fn every_write_fails_without_its_table() {
    for err in every_write().await {
        assert!(err.to_string().contains("missing_"), "{err}");
    }
}

/// The reads the write functions make inside an action.
#[tokio::test]
async fn reads_inside_an_action() {
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = writer().await;
    let mut write = writer.begin().await.unwrap();
    assert_eq!(write.prefix(), "wp_");
    let (login, admin) = write.user(1).await.unwrap().unwrap();
    assert_eq!(login, b"admin");
    assert_eq!(admin.email, b"admin@default-install.test");
    assert_eq!(admin.registered, "2026-10-27 08:08:15");
    assert_eq!(admin.display_name, b"admin");
    assert!(admin.pass.starts_with("$wp$"));
    assert!(write.user(999_999).await.unwrap().is_none());
    assert_eq!(write.user_id_by_login(b"admin").await.unwrap(), Some(1));
    assert_eq!(write.user_id_by_login(b"nobody").await.unwrap(), None);
    let email = b"admin@default-install.test";
    assert_eq!(write.user_id_by_email(email).await.unwrap(), Some(1));
    assert_eq!(write.user_id_by_email(b"no@a.test").await.unwrap(), None);
    assert_eq!(
        write.nicename_owner(b"admin", b"other").await.unwrap(),
        Some(1)
    );
    assert_eq!(
        write.nicename_owner(b"admin", b"admin").await.unwrap(),
        None
    );
    assert_eq!(write.user_count().await.unwrap(), 1);
    let types = write
        .author_post_ids_of_types(1, &["page", "attachment"])
        .await;
    assert_eq!(sorted(types.unwrap()), [2, 3]);
    assert!(
        write
            .author_post_ids_of_types(2, &["post"])
            .await
            .unwrap()
            .is_empty()
    );
    sqlx::query("INSERT INTO wp_links (link_owner) VALUES (5), (5), (6)")
        .execute(write.tx.conn())
        .await
        .unwrap();
    let links = write.owner_link_ids(5).await.unwrap();
    assert_eq!(links.len(), 2);
    assert_eq!(write.delete_link(links[0]).await.unwrap(), 1);
    assert_eq!(write.delete_link(links[0]).await.unwrap(), 0);
    assert_eq!(write.owner_link_ids(5).await.unwrap(), [links[1]]);
    assert_eq!(write.owner_link_ids(6).await.unwrap().len(), 1);
    let blogname = write.option_value("blogname").await.unwrap();
    assert_eq!(blogname.unwrap(), b"HyScribe Default Install");
    assert!(
        write
            .option_value("no_such_option")
            .await
            .unwrap()
            .is_none()
    );
    let meta = write.object_meta(Meta::User, 1).await.unwrap();
    assert_eq!(meta[0], (b"nickname".to_vec(), Some(b"admin".to_vec())));
    assert_eq!(meta.len(), 16);
    write
        .add_meta(Meta::Post, 1, "hyscribe_test", Some(b"v"))
        .await
        .unwrap();
    let meta = write.object_meta(Meta::Post, 1).await.unwrap();
    assert_eq!(
        meta.last().unwrap(),
        &(b"hyscribe_test".to_vec(), Some(b"v".to_vec()))
    );
}

/// A row with a NULL `meta_key` does not break reading the object's other
/// meta rows, through either the writer or the read connection.
#[tokio::test]
async fn object_meta_tolerates_null_meta_key() {
    let _one = ONE_AT_A_TIME.lock().await;
    let config = Database {
        name: "wordpress_saves".into(),
        ..fixture_config()
    };
    fresh_saves(&config).await;
    let writer = Writer::open(&config, Mode::Primary).await.unwrap().unwrap();
    sqlx::query(
        "INSERT INTO wp_postmeta (post_id, meta_key, meta_value) \
         VALUES (1, NULL, 'orphan'), (1, 'kept', 'value'), (1, 'empty', NULL)",
    )
    .execute(&writer.pool)
    .await
    .unwrap();
    let db = Db::connect(&config).await.unwrap();
    let read = db.object_meta(Meta::Post, 1).await.unwrap();
    let mut write = writer.begin().await.unwrap();
    let written = write.object_meta(Meta::Post, 1).await.unwrap();
    for rows in [&read, &written] {
        assert!(rows.contains(&(Vec::new(), Some(b"orphan".to_vec()))));
        assert!(rows.contains(&(b"kept".to_vec(), Some(b"value".to_vec()))));
        assert!(rows.contains(&(b"empty".to_vec(), None)));
    }
}

/// An option's value in `wordpress_saves`, read outside any action.
async fn saved_option(writer: &Writer, name: &str) -> String {
    let query = sqlx::query_scalar("SELECT option_value FROM wp_options WHERE option_name = ?");
    query.bind(name).fetch_one(&writer.pool).await.unwrap()
}

/// A deadlock with another client (as PHP WordPress writing the same
/// rows) rolls the action's whole transaction back: no later statement of
/// the action runs, so none commits on its own, and its connection is
/// left with no transaction open.
#[tokio::test]
async fn a_deadlocked_action_runs_nothing_after() {
    let _one = ONE_AT_A_TIME.lock().await;
    let db = Database {
        name: "wordpress_saves".into(),
        ..fixture_config()
    };
    fresh_saves(&db).await;
    let writer = Writer::open(&db, Mode::Primary).await.unwrap().unwrap();
    let mut conn = writer.pool.acquire().await.unwrap();
    let mut write = writer.begin_on(&mut conn).await.unwrap();
    write.update_option("blogname", b"action").await.unwrap();
    // The other client: more rows written, so the engine rolls the action
    // back rather than it.
    let mut other = writer.pool.begin().await.unwrap();
    let set = "UPDATE wp_options SET option_value = 'other' WHERE option_name = ?";
    sqlx::query("UPDATE wp_posts SET post_content = 'other'")
        .execute(&mut *other)
        .await
        .unwrap();
    sqlx::query(set)
        .bind("blogdescription")
        .execute(&mut *other)
        .await
        .unwrap();
    let (deadlocked, waited) = tokio::join!(
        write.update_option("blogdescription", b"action"),
        sqlx::query(set).bind("blogname").execute(&mut *other)
    );
    let err = deadlocked.unwrap_err().to_string();
    assert!(err.contains("Deadlock found"), "{err}");
    waited.unwrap();
    drop(other);
    // The same error, and nothing run.
    let later = write.update_option("date_format", b"later").await;
    assert_eq!(saved_option(&writer, "date_format").await, "F j, Y");
    assert_eq!(later.unwrap_err().to_string(), err);
    assert_eq!(write.commit().await.unwrap_err().to_string(), err);
    assert_eq!(
        saved_option(&writer, "blogname").await,
        "HyScribe Default Install"
    );
    let autocommit: i64 = sqlx::query_scalar("SELECT @@autocommit")
        .fetch_one(&mut *conn)
        .await
        .unwrap();
    assert_eq!(autocommit, 1);
    // MySQL has no such variable.
    let open = sqlx::query_scalar("SELECT @@in_transaction")
        .fetch_one(&mut *conn)
        .await;
    assert!(open.map_or(hyscribe_testkit::mysql(), |open: u64| open == 0));
}

/// Runs an update of two options in `write` that deadlocks with another
/// client, who has written more, so the server rolls `write` back: the
/// other client commits, and the update's answer is returned.
async fn deadlock(writer: &Writer, write: &mut Write<'_>) -> Result<(), DbError> {
    let mut other = writer.pool.begin().await.unwrap();
    let set = "UPDATE wp_options SET option_value = 'other' WHERE option_name = ?";
    sqlx::query("UPDATE wp_posts SET post_content = 'other'")
        .execute(&mut *other)
        .await
        .unwrap();
    // The update goes through the names in order, so it holds the first.
    sqlx::query(set)
        .bind("blogname")
        .execute(&mut *other)
        .await
        .unwrap();
    let both = sqlx::query(
        "UPDATE wp_options SET option_value = 'action' \
         WHERE option_name IN ('blogdescription', 'blogname') ORDER BY option_name",
    );
    let (ran, ()) = tokio::join!(write.run(Table::Options, both), async {
        tokio::time::sleep(Duration::from_millis(500)).await;
        sqlx::query(set)
            .bind("blogdescription")
            .execute(&mut *other)
            .await
            .unwrap();
        other.commit().await.unwrap();
    });
    ran.map(drop)
}

/// A deadlock of an action's first write undid nothing: the write runs again
/// in a new transaction, within the savepoints open, and commits.
#[tokio::test]
async fn a_first_write_that_deadlocks_runs_again() {
    let _one = ONE_AT_A_TIME.lock().await;
    let db = Database {
        name: "wordpress_saves".into(),
        ..fixture_config()
    };
    fresh_saves(&db).await;
    let writer = Writer::open(&db, Mode::Primary).await.unwrap().unwrap();
    let mut write = writer.begin().await.unwrap();
    // A row that is not there is not locked.
    assert!(write.option_for_update("absent").await.unwrap().is_none());
    write.savepoint().await.unwrap();
    write.savepoint().await.unwrap();
    deadlock(&writer, &mut write).await.unwrap();
    write.update_option("date_format", b"later").await.unwrap();
    write.release().await.unwrap();
    write.release().await.unwrap();
    // Nothing is committed before the action is.
    assert_eq!(saved_option(&writer, "blogname").await, "other");
    write.commit().await.unwrap();
    assert_eq!(saved_option(&writer, "blogname").await, "action");
    assert_eq!(saved_option(&writer, "date_format").await, "later");
    fresh_saves(&db).await;
    let mut write = writer.begin().await.unwrap();
    write.savepoint().await.unwrap();
    deadlock(&writer, &mut write).await.unwrap();
    write.rollback_to().await.unwrap();
    write.commit().await.unwrap();
    assert_eq!(saved_option(&writer, "blogname").await, "other");
}

/// A first write that deadlocks each time runs five times, and is answered
/// with the deadlock when the fifth does too, or when no new transaction
/// starts.
#[tokio::test]
async fn a_first_write_that_keeps_deadlocking_ends() {
    let _one = ONE_AT_A_TIME.lock().await;
    let db = Database {
        name: "wordpress_saves".into(),
        ..fixture_config()
    };
    let writer = Writer::open(&db, Mode::Primary).await.unwrap().unwrap();
    let mut conn = writer.pool.acquire().await.unwrap();
    let run = async |conn: &mut crate::Connection, sql: &'static str| {
        sqlx::raw_sql(sql).execute(conn).await.map(drop)
    };
    let drop_it = "DROP PROCEDURE IF EXISTS hs_deadlocks";
    run(&mut conn, drop_it).await.unwrap();
    let deadlocks = "CREATE PROCEDURE hs_deadlocks(IN most INT) BEGIN \
         SET @hs_runs = @hs_runs + 1; \
         IF @hs_runs <= most THEN \
         SIGNAL SQLSTATE '40001' SET MYSQL_ERRNO = 1213, MESSAGE_TEXT = 'Deadlock found'; \
         END IF; END";
    run(&mut conn, deadlocks).await.unwrap();
    let mut ended = Vec::new();
    for (before, most, after) in [
        ("DO 0", 4, "ROLLBACK"),
        ("DO 0", 5, "ROLLBACK"),
        // No transaction starts within a distributed one.
        ("XA START 'hs'", 1, "XA END 'hs'; XA ROLLBACK 'hs'"),
    ] {
        run(&mut conn, "SET @hs_runs = 0").await.unwrap();
        run(&mut conn, before).await.unwrap();
        let call = sqlx::query("CALL hs_deadlocks(?)").bind(most);
        let done = super::first_write(&mut conn, call, 1).await;
        let runs = sqlx::query_scalar::<_, i64>("SELECT CAST(@hs_runs AS SIGNED)");
        let runs = runs.fetch_one(&mut *conn).await.unwrap();
        // Only a transaction started again has the savepoint.
        let savepoint = run(&mut conn, "ROLLBACK TO SAVEPOINT hyscribe_1").await;
        let why = done.map_err(|err| err.to_string());
        ended.push((why.map(drop), runs, savepoint.is_ok()));
        run(&mut conn, after).await.unwrap();
    }
    run(&mut conn, drop_it).await.unwrap();
    let told = |at: usize, why: &str| {
        let (done, _, _) = &ended[at];
        done.as_ref().is_err_and(|err| err.contains(why))
    };
    assert_eq!(ended[0], (Ok(()), 5, true));
    assert!(told(1, "Deadlock found"), "{ended:?}");
    assert_eq!((ended[1].1, ended[1].2), (5, true));
    assert!(told(2, "XAER_RMFAIL"), "{ended:?}");
    assert_eq!((ended[2].1, ended[2].2), (1, false));
}

/// Any other error of a first write is answered as it is: a new transaction
/// would commit the one that is open.
#[tokio::test]
async fn a_first_write_with_another_error_does_not_run_again() {
    let _one = ONE_AT_A_TIME.lock().await;
    let db = Database {
        name: "wordpress_saves".into(),
        ..fixture_config()
    };
    fresh_saves(&db).await;
    let writer = Writer::open(&db, Mode::Primary).await.unwrap().unwrap();
    let mut conn = writer.pool.acquire().await.unwrap();
    for sql in [
        "START TRANSACTION",
        "UPDATE wp_options SET option_value = 'open' WHERE option_name = 'blogname'",
    ] {
        sqlx::raw_sql(sql).execute(&mut *conn).await.unwrap();
    }
    let twice = "INSERT INTO wp_options (option_name, option_value) VALUES ('siteurl', '')";
    let err = super::first_write(&mut conn, sqlx::query(twice), 0).await;
    assert!(err.unwrap_err().to_string().contains("Duplicate entry"));
    sqlx::raw_sql("ROLLBACK").execute(&mut *conn).await.unwrap();
    assert_ne!(saved_option(&writer, "blogname").await, "open");
}

/// An action that already wrote, or locked a row it read, lost that to the
/// deadlock: it fails as a whole.
#[tokio::test]
async fn a_deadlock_after_a_write_or_a_locked_read_fails_the_action() {
    let _one = ONE_AT_A_TIME.lock().await;
    let db = Database {
        name: "wordpress_saves".into(),
        ..fixture_config()
    };
    for before in ["write", "option", "post"] {
        fresh_saves(&db).await;
        let writer = Writer::open(&db, Mode::Primary).await.unwrap().unwrap();
        let mut write = writer.begin().await.unwrap();
        match before {
            "write" => {
                write.update_option("date_format", b"kept").await.unwrap();
            }
            "option" => {
                let row = write.option_for_update("date_format").await.unwrap();
                assert!(row.is_some());
            }
            _ => {
                // The other client writes every post, so it would wait for this one.
                write.post_for_update(9999).await.unwrap();
                assert!(!write.held);
                write.post_for_update(1).await.unwrap().unwrap();
                assert!(write.held);
                continue;
            }
        }
        let err = deadlock(&writer, &mut write).await.unwrap_err();
        assert!(err.to_string().contains("Deadlock found"), "{err}");
        assert!(write.commit().await.is_err());
        assert_eq!(saved_option(&writer, "date_format").await, "F j, Y");
        assert_eq!(saved_option(&writer, "blogname").await, "other");
    }
}

/// Two actions adding one option while a third, which added it, is undone:
/// both add it, though the server deadlocks them over the gap it leaves.
#[tokio::test]
async fn actions_adding_an_option_another_took_back_both_succeed() {
    let _one = ONE_AT_A_TIME.lock().await;
    let db = Database {
        name: "wordpress_saves".into(),
        ..fixture_config()
    };
    fresh_saves(&db).await;
    let writer = Writer::open(&db, Mode::Primary).await.unwrap().unwrap();
    for round in 0..5 {
        let name = format!("deadlock_{round}");
        let mut undone = writer.begin().await.unwrap();
        undone.add_option(&name, b"undone", "auto").await.unwrap();
        let add = async |value: &'static [u8]| {
            let mut write = writer.begin().await.unwrap();
            write.add_option(&name, value, "auto").await.unwrap();
            write.commit().await.unwrap();
        };
        tokio::join!(add(b"one"), add(b"two"), async {
            tokio::time::sleep(Duration::from_millis(300)).await;
            undone.rollback().await;
        });
        let saved = saved_option(&writer, &name).await;
        assert!(["one", "two"].contains(&saved.as_str()), "{saved}");
    }
}

/// An option another client (PHP WordPress) changes and commits
/// between the action's read and its write is read as committed and
/// written over, the last save winning as in PHP, instead of failing with
/// error 1020 under the snapshot isolation the fixture's MariaDB has on.
#[tokio::test]
async fn a_row_changed_by_another_client_is_written_over() {
    let _one = ONE_AT_A_TIME.lock().await;
    let db = Database {
        name: "wordpress_saves".into(),
        ..fixture_config()
    };
    fresh_saves(&db).await;
    let writer = Writer::open(&db, Mode::Primary).await.unwrap().unwrap();
    let isolation: String = sqlx::query_scalar("SELECT @@transaction_isolation")
        .fetch_one(&writer.pool)
        .await
        .unwrap();
    assert_eq!(isolation, "READ-COMMITTED");
    // MySQL has no snapshot isolation to turn off.
    let snapshot = sqlx::query_as(
        "SELECT @@GLOBAL.innodb_snapshot_isolation, @@SESSION.innodb_snapshot_isolation",
    )
    .fetch_one(&writer.pool)
    .await;
    assert!(snapshot.map_or(hyscribe_testkit::mysql(), |s: (i64, i64)| s == (1, 0)));
    let mut write = writer.begin().await.unwrap();
    write.option_value("cron").await.unwrap();
    let set = "UPDATE wp_options SET option_value = 'other' WHERE option_name = 'cron'";
    sqlx::query(set).execute(&writer.pool).await.unwrap();
    // Each statement reads what is committed, as PHP's do; its save wins.
    let read = write.option_value("cron").await.unwrap();
    assert_eq!(read.as_deref(), Some(&b"other"[..]));
    write.update_option("cron", b"action").await.unwrap();
    write.commit().await.unwrap();
    assert_eq!(saved_option(&writer, "cron").await, "action");
}

/// A writer's connection that fails to set its session reports the error.
#[tokio::test]
async fn a_lost_connection_fails_the_session_setting() {
    let writer = writer().await;
    let mut conn = writer.pool.acquire().await.unwrap();
    let id: u64 = sqlx::query_scalar("SELECT CONNECTION_ID()")
        .fetch_one(&mut *conn)
        .await
        .unwrap();
    let kill = sqlx::raw_sql(sqlx::AssertSqlSafe(format!("KILL {id}")));
    kill.execute(&writer.pool).await.unwrap();
    assert!(crate::dialect::last_save_wins(&mut conn).await.is_err());
    assert!(crate::dialect::read_committed(&mut conn).await.is_err());
    conn.detach();
}

/// Each statement fails once the budget a test sets is spent.
#[tokio::test]
async fn a_spent_budget_fails_every_statement() {
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = writer().await;
    let mut w = writer.begin().await.unwrap();
    w.fail_after(1);
    assert!(w.option_value("blogname").await.unwrap().is_some());
    let spent = [
        w.option_value("o").await.err(),
        w.option_autoload("o").await.err(),
        w.option_pair("o", "p").await.err(),
        w.user(1).await.err(),
        w.object_meta(Meta::User, 1).await.err(),
        w.user_count().await.err(),
        w.owner_link_ids(1).await.err(),
        w.delete_option("o").await.err(),
        w.comment(1).await.err(),
        w.last_comment_date("2026-01-01 00:00:00", (0, b""), b"")
            .await
            .err(),
        w.meta_value(Meta::Comment, 1, "k").await.err(),
        w.term_in("category", 1).await.err(),
    ];
    for err in spent {
        assert_eq!(
            err.unwrap().to_string(),
            "the test's statement budget is spent"
        );
    }
}

/// The addresses the configuration sets, by option name, and none for
/// another option or a writer without them.
#[tokio::test]
async fn an_action_knows_the_configured_addresses() {
    let urls = vec![("home", "http://h.test".to_string())];
    let configured = writer().await.with_urls(urls);
    let write = configured.begin().await.unwrap();
    assert_eq!(write.configured("home"), Some("http://h.test"));
    assert_eq!(write.configured("siteurl"), None);
    let plain = writer().await;
    assert_eq!(plain.begin().await.unwrap().configured("home"), None);
}

/// `WP_Query`'s posts read inside an action: every status or all but some,
/// the whole title, meta clauses of each comparison joined either way,
/// sticky posts first, and the count of every page.
#[tokio::test]
async fn queries_posts_inside_an_action() {
    use hyscribe_model::{
        Clause, MetaCast, MetaClause, MetaCompare, MetaQuery, MetaTest, OrderBy, PostQuery,
    };
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = writer().await;
    let mut write = writer.begin().await.unwrap();
    write.insert_post_with_id(991, &draft()).await.unwrap();
    for (post, value) in [(1, "Apple_1"), (2, "banana"), (991, "cherry%")] {
        let value = Some(value.as_bytes());
        write.add_meta(Meta::Post, post, "_k", value).await.unwrap();
    }
    for (post, value) in [(1, "9.6"), (1, "1"), (2, "10"), (991, "-2")] {
        let value = Some(value.as_bytes());
        write.add_meta(Meta::Post, post, "_n", value).await.unwrap();
    }
    for (post, value) in [(1, "2026-03-01 09:00:00"), (2, "2026-01-05 21:30:00")] {
        let value = Some(value.as_bytes());
        write.add_meta(Meta::Post, post, "_d", value).await.unwrap();
    }
    let any = PostQuery {
        limit: 10,
        order: vec![(OrderBy::Id, true)],
        statuses_out: Some(Vec::new()),
        ..PostQuery::default()
    };
    let category = hyscribe_model::TermQuery {
        taxonomy: "category".into(),
        ..hyscribe_model::TermQuery::default()
    };
    assert_eq!(write.term_ids(&category).await.unwrap(), [(1, 1)]);
    let mut ids = async |query: PostQuery| {
        let posts = write.query_posts(&query).await.unwrap();
        posts.iter().map(|post| post.id).collect::<Vec<u64>>()
    };
    assert_eq!(ids(any.clone()).await, [1, 2, 3, 991]);
    let published = PostQuery {
        statuses_out: Some(vec!["draft".into()]),
        ..any.clone()
    };
    assert_eq!(ids(published).await, [1, 2]);
    let titled = PostQuery {
        title: Some("title".into()),
        ..any.clone()
    };
    assert_eq!(ids(titled).await, [991]);
    let row = |test, cast| MetaClause {
        key: "_k".into(),
        test,
        cast,
    };
    let clause = |compare, value: &str| row(MetaTest::Is(compare, value.into()), MetaCast::Char);
    let meta = |any: bool, clauses: Vec<MetaClause>| MetaQuery {
        any,
        clauses: clauses.into_iter().map(Clause::One).collect(),
    };
    let cases = [
        (vec![clause(MetaCompare::Equal, "banana")], vec![2]),
        (vec![clause(MetaCompare::NotEqual, "banana")], vec![1, 991]),
        (vec![clause(MetaCompare::Like, "e_1")], vec![1]),
        (vec![clause(MetaCompare::Like, "y%")], vec![991]),
        (vec![clause(MetaCompare::NotLike, "an")], vec![1, 991]),
        (vec![clause(MetaCompare::Regexp, "^b")], vec![2]),
        (vec![clause(MetaCompare::NotRegexp, "^b")], vec![1, 991]),
        (vec![row(MetaTest::Exists, MetaCast::Char)], vec![1, 2, 991]),
    ];
    for (clauses, found) in cases {
        let query = PostQuery {
            meta: Some(meta(false, clauses)),
            ..any.clone()
        };
        assert_eq!(ids(query).await, found);
    }
    let of = |key: &str, test, cast| MetaClause {
        key: key.into(),
        test,
        cast,
    };
    let is = |compare, value: &str| MetaTest::Is(compare, value.into());
    let texts = |values: &[&str]| values.iter().map(|v| v.to_string()).collect::<Vec<_>>();
    let range = |yes, low: &str, high: &str| MetaTest::Between(yes, [low.into(), high.into()]);
    use MetaCompare::{AtLeast, AtMost, Equal, Less, More};
    let cases = [
        (of("_n", MetaTest::Missing, MetaCast::Char), vec![3]),
        (of("_n", is(More, "9.6"), MetaCast::Char), vec![]),
        (of("_n", is(More, "9"), MetaCast::Signed), vec![2]),
        (of("_n", is(AtLeast, "9"), MetaCast::Signed), vec![1, 2]),
        (of("_n", is(Less, "1"), MetaCast::Signed), vec![991]),
        (of("_n", is(AtMost, "1"), MetaCast::Signed), vec![1, 991]),
        (of("_n", is(More, "10"), MetaCast::Unsigned), vec![991]),
        (
            of("_n", is(Equal, "10"), MetaCast::Decimal(4, 0)),
            vec![1, 2],
        ),
        (of("_n", is(Equal, "9.6"), MetaCast::Decimal(4, 1)), vec![1]),
        (of("_d", is(Equal, "2026-01-05"), MetaCast::Date), vec![2]),
        (
            of("_d", is(Equal, "2026-01-05 21:30:00"), MetaCast::DateTime),
            vec![2],
        ),
        (of("_d", is(Less, "10:00:00"), MetaCast::Time), vec![1]),
        (
            of(
                "_n",
                MetaTest::In(true, texts(&["10", "1"])),
                MetaCast::Char,
            ),
            vec![1, 2],
        ),
        (
            of(
                "_n",
                MetaTest::In(false, texts(&["10", "1"])),
                MetaCast::Char,
            ),
            vec![1, 991],
        ),
        (of("_n", range(true, "5", "9"), MetaCast::Signed), vec![1]),
        (
            of("_n", range(false, "0", "9"), MetaCast::Signed),
            vec![2, 991],
        ),
    ];
    for (clause, found) in cases {
        let told = format!("{clause:?}");
        let query = PostQuery {
            meta: Some(meta(false, vec![clause])),
            ..any.clone()
        };
        assert_eq!(ids(query).await, found, "{told}");
    }
    // The first row of the key that meets the clause sorts the post.
    let ones = MetaTest::Is(MetaCompare::Less, "5".into());
    let sorted = [
        (
            MetaTest::Exists,
            OrderBy::Meta(1),
            MetaCast::Char,
            vec![991, 2, 1],
        ),
        (
            MetaTest::Exists,
            OrderBy::Meta(1),
            MetaCast::Signed,
            vec![991, 1, 2],
        ),
        (
            MetaTest::Exists,
            OrderBy::MetaNumber(1),
            MetaCast::Char,
            vec![991, 1, 2],
        ),
        (ones, OrderBy::Meta(1), MetaCast::Signed, vec![991, 1]),
    ];
    for (test, by, cast, found) in sorted {
        let exists = clause(MetaCompare::NotEqual, "");
        let query = PostQuery {
            meta: Some(meta(false, vec![exists, of("_n", test, cast)])),
            order: vec![(by, true)],
            ..any.clone()
        };
        assert_eq!(ids(query).await, found, "{by:?} {cast:?}");
    }
    let past = PostQuery {
        meta: Some(meta(false, vec![clause(MetaCompare::NotEqual, "")])),
        order: vec![(OrderBy::Meta(1), true), (OrderBy::Id, false)],
        ..any.clone()
    };
    assert_eq!(ids(past).await, [991, 2, 1]);
    let either = [
        clause(MetaCompare::Equal, "banana"),
        clause(MetaCompare::Regexp, "^c"),
    ];
    let query = PostQuery {
        meta: Some(meta(true, either.to_vec())),
        ..any.clone()
    };
    assert_eq!(ids(query).await, [2, 991]);
    let both = PostQuery {
        meta: Some(meta(false, either.to_vec())),
        ..any.clone()
    };
    assert!(ids(both).await.is_empty());
    let stuck = PostQuery {
        post_types: vec!["post".into(), "page".into()],
        sticky: vec![991, 2, MISSING],
        limit: 2,
        ..any.clone()
    };
    assert_eq!(ids(stuck).await, [2, 1]);
    assert_eq!(write.count_query_posts(&any).await.unwrap(), 4);
    drop(write);
    // A failed statement fails the query, the sticky posts' as the first.
    for budget in 0..2 {
        let mut write = writer.begin().await.unwrap();
        write.fail_after(budget);
        let stuck = PostQuery {
            sticky: vec![MISSING],
            ..any.clone()
        };
        assert!(write.query_posts(&stuck).await.is_err());
    }
}

/// An own table is another installation's core table when that
/// installation's `options` and `posts` are both there.
#[tokio::test]
async fn own_tables_of_another_installation() {
    let _one = ONE_AT_A_TIME.lock().await;
    let db = Database {
        name: "wordpress_saves".into(),
        ..fixture_config()
    };
    fresh_saves(&db).await;
    let writer = Writer::open(&db, Mode::Primary).await.unwrap().unwrap();
    let run = async |sql: &str| {
        sqlx::raw_sql(sqlx::AssertSqlSafe(sql.to_string()))
            .execute(&writer.pool)
            .await
            .unwrap();
    };
    run("DROP TABLE IF EXISTS wp_shop_options, wp_shop_posts").await;
    let own = ["log".to_string(), "shop_links".to_string()];
    let mut write = writer.begin().await.unwrap();
    assert_eq!(write.other_installation(&own).await.unwrap(), None);
    run("CREATE TABLE wp_shop_options (a int)").await;
    assert_eq!(write.other_installation(&own).await.unwrap(), None);
    run("CREATE TABLE wp_shop_posts (a int)").await;
    let found = write.other_installation(&own).await.unwrap();
    assert_eq!(found.as_deref(), Some("shop_links"));
    drop(write);
    let mut write = writer.begin().await.unwrap();
    write.fail_after(0);
    assert!(write.other_installation(&own).await.is_err());
    drop(write);
    run("DROP TABLE wp_shop_options, wp_shop_posts").await;
}

/// A key is found by its hash with whether its user exists, and its nonces
/// and last access alone are written.
#[tokio::test]
async fn api_keys_of_the_shop() {
    let _one = ONE_AT_A_TIME.lock().await;
    let db = Database {
        name: "wordpress_saves".into(),
        ..fixture_config()
    };
    fresh_saves(&db).await;
    let writer = Writer::open(&db, Mode::Primary).await.unwrap().unwrap();
    let run = async |sql: &'static str| {
        sqlx::raw_sql(sql).execute(&writer.pool).await.unwrap();
    };
    run(include_str!("../../../../reference/clients/content.sql")).await;
    run(include_str!("../../../../reference/clients/keys.sql")).await;
    let mut write = writer.begin().await.unwrap();
    let first = "8e2757cfe8e0129e2db097ebf4648e49394b3d34c824a0ecaebcea2366a3472f";
    let key = write.api_key(first).await.unwrap().unwrap();
    let expected = ApiKey {
        key_id: 1,
        user_id: 1,
        permissions: b"read_write".to_vec(),
        consumer_secret: format!("cs_{}", "a".repeat(40)).into_bytes(),
        nonces: Vec::new(),
        user_exists: true,
    };
    assert_eq!(key, expected);
    let gone = "a08e44623ad218daece1dd5bb3219eb5acd3e682e5ba7634c17ca2479efecba0";
    let gone = write.api_key(gone).await.unwrap().unwrap();
    assert_eq!(
        (gone.key_id, gone.user_id, gone.user_exists),
        (4, 99, false)
    );
    assert_eq!(write.api_key("ck_1").await.unwrap(), None);
    write.api_key_nonces(1, b"a:0:{}").await.unwrap();
    write
        .api_key_access(1, "2026-12-22 01:02:03")
        .await
        .unwrap();
    let written = "SELECT JSON_ARRAY(nonces, CAST(last_access AS CHAR), \
         (SELECT COUNT(*) FROM wp_woocommerce_api_keys WHERE last_access IS NOT NULL)) \
         FROM wp_woocommerce_api_keys WHERE key_id = ?";
    assert_eq!(
        json(&mut write, written, 1).await.replace(", ", ","),
        r#"["a:0:{}","2026-12-22 01:02:03",2]"#
    );
    drop(write);
    let mut write = writer.begin().await.unwrap();
    write.fail_after(0);
    assert!(write.api_key(first).await.is_err());
    drop(write);
    run("DROP TABLE wp_woocommerce_api_keys").await;
}

/// A reset key set alone marks its table for the object cache but names
/// nothing a page shows; emptying it as a login does, or a whole row's
/// update, still does.
#[tokio::test]
async fn a_reset_key_alone_is_unseen() {
    use crate::cache::Tables;
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = writer().await;
    let mut write = writer.begin().await.unwrap();
    write.set_activation_key(1, "1700000002:k").await.unwrap();
    let users = Tables::NONE.with(Table::Users);
    let marked = (write.changes.tables, write.changes.unnamed);
    assert_eq!(marked, (users, Tables::NONE));
    write.clear_activation_key(1).await.unwrap();
    assert_eq!(write.changes.unnamed, users);
}

/// The site hears what each committed action wrote, and nothing of an
/// action dropped or failed (ADR 0026).
#[tokio::test]
async fn a_commit_tells_the_site_what_it_wrote() {
    use crate::cache::{Changes, Tables};
    let _one = ONE_AT_A_TIME.lock().await;
    let key = "hyscribe_change_test";
    let db = Db::connect(&fixture_config()).await.unwrap();
    let heard = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let kept = std::sync::Arc::clone(&heard);
    db.on_change(Box::new(move |changes: &Changes| {
        if changes.meta_keys.iter().any(|(_, k)| k == key) || changes.loud {
            kept.lock().unwrap().push(changes.clone());
        }
    }));
    let writer = writer().await;
    let mut write = writer.begin().await.unwrap();
    write
        .add_meta(Meta::Term, 1, key, Some(b"a"))
        .await
        .unwrap();
    drop(write);
    let mut write = writer.begin().await.unwrap();
    write
        .add_meta(Meta::Term, 1, key, Some(b"a"))
        .await
        .unwrap();
    write.fail_after(0);
    assert!(write.update_option(key, b"b").await.is_err());
    assert!(write.commit().await.is_err());
    assert!(heard.lock().unwrap().is_empty());

    let mut write = writer.begin().await.unwrap();
    let id = write
        .add_meta(Meta::Term, 1, key, Some(b"a"))
        .await
        .unwrap();
    write
        .update_meta(Meta::Term, 1, key, Some(b"b"))
        .await
        .unwrap();
    write
        .update_meta_from(Meta::Term, (1, key), b"b", Some(b"c"))
        .await
        .unwrap();
    assert_eq!(write.update_option(key, b"b").await.unwrap(), 0);
    write
        .update_option_autoload(key, b"b", "off")
        .await
        .unwrap();
    write.delete_option(key).await.unwrap();
    write.add_option(key, b"b", "off").await.unwrap();
    write.delete_option(key).await.unwrap();
    assert_eq!(write.delete_meta(Meta::Term, &[id]).await.unwrap(), 1);
    write.commit().await.unwrap();
    let mut conn = writer.pool.acquire().await.unwrap();
    let mut outer = sqlx::Connection::begin(&mut *conn).await.unwrap();
    let mut write = writer.begin_on(&mut outer).await.unwrap();
    write
        .add_meta(Meta::Term, 1, key, Some(b"a"))
        .await
        .unwrap();
    write.commit().await.unwrap();
    drop(outer);
    let termmeta = Tables::NONE.with(Table::Termmeta);
    assert_eq!(
        *heard.lock().unwrap(),
        [Changes {
            tables: termmeta.with(Table::Options),
            unnamed: termmeta,
            options: vec![key.into()],
            meta_keys: vec![(Table::Termmeta, key.into())],
            loud: false,
        }]
    );
    db.flush();
    assert_eq!(heard.lock().unwrap().len(), 2);
    crate::cache::flush(&fixture_config());
    assert_eq!(heard.lock().unwrap()[2], Changes::everything());
}

/// The table each writer statement writes, which its caller marks for the
/// object cache.
#[cfg(debug_assertions)]
#[test]
fn a_statement_writes_the_table_after_its_verb() {
    for (sql, table) in [
        ("INSERT INTO wp_posts (ID) VALUES (?)", Some("posts")),
        (
            "UPDATE wp_term_taxonomy SET count = ?",
            Some("term_taxonomy"),
        ),
        (
            "DELETE FROM wp_postmeta WHERE meta_id IN (?)",
            Some("postmeta"),
        ),
        (
            "DELETE a, b FROM wp_options a, wp_options b",
            Some("options"),
        ),
        ("UPDATE wp_links\nSET link_owner = ?", Some("links")),
        ("UPDATE other_posts SET post_title = ?", None),
        ("SELECT 1 FROM wp_posts", None),
    ] {
        assert_eq!(written(sql, "wp_"), table, "{sql}");
    }
}

/// A statement marked with a table it does not write fails in debug
/// builds, so a wrong mark fails every test that writes through it.
#[cfg(debug_assertions)]
#[test]
#[should_panic(expected = "UPDATE wp_posts SET post_title = ?")]
fn a_statement_marked_with_another_table_fails() {
    let query = sqlx::query("UPDATE wp_posts SET post_title = ?").bind("a");
    let _ = marked(Table::Postmeta, query, "wp_");
}

/// A site of its own, its cache on, and a count of what it was told.
pub(crate) fn told_site() -> (Arc<crate::cache::Site>, Arc<std::sync::Mutex<usize>>) {
    use crate::cache::{Settings, Site};
    let site = Arc::new(Site::new(Settings {
        on: true,
        bytes: 1 << 20,
        ttl: std::time::Duration::from_secs(600),
        stamp: None,
        track_commits: true,
        clock: std::time::Instant::now,
        wall: std::time::SystemTime::now,
    }));
    let told = Arc::new(std::sync::Mutex::new(0));
    let heard = Arc::clone(&told);
    site.listen(Box::new(move |_: &crate::cache::Changes| {
        *heard.lock().unwrap() += 1;
    }));
    (site, told)
}

/// A change of posts.
fn posts_changed() -> crate::cache::Changes {
    let mut changes = crate::cache::Changes::default();
    changes.unnamed(Table::Posts);
    changes
}

/// Whether an answer of posts read at `before` is kept, under key `n`.
fn kept(site: &crate::cache::Site, n: u64, before: crate::cache::Before) -> bool {
    use crate::cache::{Key, Tables};
    let key = || Key::new("SELECT", &[crate::Bind::Int(n)]);
    let tables = Tables::NONE.with(Table::Posts);
    site.store(key(), tables, before, Arc::from(Vec::new()));
    site.lookup(&key(), tables).is_some()
}

/// The commit's caller, polled once so its task starts, then dropped.
async fn left(waiting: impl Future<Output = Result<(), DbError>>) {
    let mut waiting = std::pin::pin!(waiting);
    std::future::poll_fn(|cx| {
        assert!(waiting.as_mut().poll(cx).is_pending());
        std::task::Poll::Ready(())
    })
    .await;
}

/// Waits for `site` to settle, ten seconds at most on the runtime's clock.
async fn settles(site: &crate::cache::Site) {
    let mut left = 10_000;
    while site.unsettled() && left > 0 {
        left -= 1;
        tokio::time::sleep(std::time::Duration::from_millis(1)).await;
    }
    assert!(!site.unsettled());
}

/// The database says whether its site holds a commit that may still land.
#[tokio::test]
async fn the_database_tells_of_an_unsettled_commit() {
    let config = Database {
        prefix: Prefix::new("unsettled_").unwrap(),
        ..fixture_config()
    };
    let db = Db::connect(&config).await.unwrap();
    assert!(!db.unsettled());
    db.site.hold();
    assert!(db.unsettled());
    db.site.settle();
    assert!(!db.unsettled());
}

/// An action that wrote nothing tells the site nothing; one that wrote does.
#[tokio::test]
async fn an_action_that_wrote_nothing_tells_nothing() {
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = writer().await;
    let heard = Arc::new(std::sync::Mutex::new(Vec::new()));
    let hearing = Arc::clone(&heard);
    writer
        .site
        .listen(Box::new(move |changes: &crate::cache::Changes| {
            hearing.lock().unwrap().push(changes.clone());
        }));
    writer.begin().await.unwrap().commit().await.unwrap();
    let mut write = writer.begin().await.unwrap();
    write
        .add_option("hyscribe_told", b"1", "off")
        .await
        .unwrap();
    write.delete_option("hyscribe_told").await.unwrap();
    write.commit().await.unwrap();
    let heard = heard.lock().unwrap();
    assert!(!heard.is_empty());
    assert!(!heard.contains(&crate::cache::Changes::default()));
}

/// A commit whose caller left, as at the time limit, that lands long after:
/// announced when the caller leaves and again when it lands, and no answer
/// is kept in between, nor one read before it landed.
#[tokio::test(start_paused = true)]
async fn a_commit_landing_late_leaves_no_stale_answer() {
    let (site, told) = told_site();
    let posts = crate::cache::Tables::NONE.with(Table::Posts);
    let (land, landing) = tokio::sync::oneshot::channel();
    let commit = async move { landing.await.unwrap() };
    left(carried(
        Box::pin(commit),
        Arc::clone(&site),
        posts_changed(),
    ))
    .await;
    assert_eq!(*told.lock().unwrap(), 1);
    tokio::time::sleep(std::time::Duration::from_secs(30)).await;
    let early = site.before(posts);
    assert!(!kept(&site, 1, site.before(posts)));
    land.send(Ok(())).unwrap();
    settles(&site).await;
    assert_eq!(*told.lock().unwrap(), 2);
    assert!(!kept(&site, 2, early), "read before it landed");
    assert!(kept(&site, 3, site.before(posts)));
}

/// A commit the server answered, even with an error, has ended: it is
/// told once its caller has left, and answers are kept again.
#[tokio::test]
async fn a_server_s_answer_settles_a_commit() {
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = writer().await;
    let (site, told) = told_site();
    let refused = || sqlx::query("SELECT no_such_column").execute(&writer.pool);
    let message = refused().await.unwrap_err().to_string();
    let answered = refused().await.map(drop);
    let err = carried(
        Box::pin(async move { answered }),
        Arc::clone(&site),
        posts_changed(),
    )
    .await;
    assert_eq!(err.unwrap_err().to_string(), message);
    assert!(!site.unsettled());
    let (land, landing) = tokio::sync::oneshot::channel();
    let commit = async move { landing.await.unwrap() };
    left(carried(
        Box::pin(commit),
        Arc::clone(&site),
        posts_changed(),
    ))
    .await;
    land.send(refused().await.map(drop)).unwrap();
    settles(&site).await;
    assert_eq!(*told.lock().unwrap(), 3);
}

/// A service that was already running and one starting during the commit
/// both see the mark before the first poll, even if the writer disappears.
#[tokio::test(start_paused = true)]
async fn a_lost_connection_leaves_its_tables_marked_across_processes() {
    use crate::cache::{Key, Settings, Site, Tables};

    static AT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1_000_000_000);
    fn wall() -> std::time::SystemTime {
        let millis = AT.load(std::sync::atomic::Ordering::SeqCst);
        std::time::SystemTime::UNIX_EPOCH + Duration::from_millis(millis)
    }
    let dir = tempfile::tempdir().unwrap();
    let settings = Settings {
        stamp: Some(dir.path().join("object-cache.stamp")),
        on: true,
        track_commits: true,
        bytes: 1 << 20,
        ttl: Duration::from_secs(600),
        clock: std::time::Instant::now,
        wall,
    };
    let service = Arc::new(Site::new(settings.clone()));
    let writer = Arc::new(Site::new(settings.clone()));
    let posts = Tables::NONE.with(Table::Posts);
    assert!(kept(&service, 1, service.before(posts)));
    let reader = Arc::clone(&service);
    let lost = async move {
        let key = Key::new("SELECT", &[crate::Bind::Int(1)]);
        assert!(reader.lookup(&key, posts).is_none());
        assert!(reader.unsettled());
        Err(sqlx::Error::Io(std::io::ErrorKind::ConnectionReset.into()))
    };
    let result = carried(Box::pin(lost), Arc::clone(&writer), posts_changed()).await;
    assert!(result.is_err());
    tokio::time::sleep(UNANSWERED - Duration::from_secs(1)).await;
    assert!(!kept(&writer, 2, writer.before(posts)));
    drop(writer);
    service.changed(&Changes::everything());
    let restarted = Site::new(settings);
    for site in [&*service, &restarted] {
        assert!(site.unsettled());
        assert!(!kept(site, 3, site.before(posts)));
        let options = Tables::NONE.with(Table::Options);
        let key = || Key::new("SELECT", &[]);
        site.store(key(), options, site.before(options), Arc::from([]));
        assert!(site.lookup(&key(), options).is_some());
    }
    // The hold is bounded: the mark is cleared, and every process forgets.
    tokio::time::sleep(Duration::from_secs(2)).await;
    AT.store(1_000_000_000 + 61_000, std::sync::atomic::Ordering::SeqCst);
    for site in [&*service, &restarted] {
        site.refresh();
        assert!(!site.unsettled());
        assert!(kept(site, 4, site.before(posts)));
    }
}

/// A commit whose mark could not be made was never sent: nothing is told.
#[tokio::test]
async fn a_mark_that_fails_announces_nothing() {
    use crate::cache::{Settings, Site};

    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("file");
    std::fs::write(&file, "blocked").unwrap();
    let site = Arc::new(Site::new(Settings {
        stamp: Some(file.join("stamp")),
        on: true,
        track_commits: true,
        ..Settings::environment()
    }));
    let told = Arc::new(std::sync::Mutex::new(0));
    let heard = Arc::clone(&told);
    site.listen(Box::new(move |_: &crate::cache::Changes| {
        *heard.lock().unwrap() += 1;
    }));
    let result = carried(
        Box::pin(async { Ok(()) }),
        Arc::clone(&site),
        posts_changed(),
    )
    .await;
    assert!(result.is_err());
    assert_eq!(*told.lock().unwrap(), 0);
}

/// An exit leaves no task to announce the end. Another writer finishing
/// on the same table must not clear that commit's mark.
#[tokio::test(start_paused = true)]
async fn another_commit_cannot_settle_a_writer_that_exited() {
    use crate::cache::{Settings, Site, Tables};

    let dir = tempfile::tempdir().unwrap();
    let settings = Settings {
        stamp: Some(dir.path().join("object-cache.stamp")),
        ..Settings::environment()
    };
    let writer = Arc::new(Site::new(Settings {
        on: false,
        track_commits: true,
        ..settings.clone()
    }));
    let service = Arc::new(Site::new(Settings {
        on: true,
        track_commits: true,
        ..settings
    }));
    let posts = Tables::NONE.with(Table::Posts);
    let (land, landing) = tokio::sync::oneshot::channel();
    let commit = async move { landing.await.unwrap() };
    left(carried(
        Box::pin(commit),
        Arc::clone(&writer),
        posts_changed(),
    ))
    .await;
    tokio::time::sleep(UNANSWERED * 2).await;
    service.refresh();
    assert!(service.unsettled());
    let early = service.before(posts);
    let other = carried(
        Box::pin(async { Ok(()) }),
        Arc::clone(&service),
        posts_changed(),
    );
    other.await.unwrap();
    assert!(!kept(&service, 1, service.before(posts)));
    land.send(Ok(())).unwrap();
    tokio::time::sleep(Duration::from_secs(1)).await;
    service.refresh();
    assert!(!service.unsettled());
    assert!(!kept(&service, 2, early));
    assert!(kept(&service, 3, service.before(posts)));
}

/// A stamp that cannot be published must stop a cached writer before
/// sending COMMIT. With both caches off the same writer needs no mark.
#[tokio::test]
async fn only_a_cached_installation_needs_a_mark_before_commit() {
    use crate::cache::{Settings, Site};

    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("file");
    std::fs::write(&file, "blocked").unwrap();
    for track_commits in [true, false] {
        let site = Arc::new(Site::new(Settings {
            stamp: Some(file.join("stamp")),
            on: false,
            track_commits,
            ..Settings::environment()
        }));
        let (sent, received) = tokio::sync::oneshot::channel();
        let commit = async move {
            sent.send(()).unwrap();
            Ok(())
        };
        let result = carried(Box::pin(commit), site, posts_changed()).await;
        assert_eq!(result.is_ok(), !track_commits);
        assert_eq!(received.await.is_ok(), !track_commits);
    }
}

/// A commit that lost its connection may still land, so answers wait for
/// [`UNANSWERED`], whether its caller waited or left, and the change is
/// told again then.
#[tokio::test(start_paused = true)]
async fn an_unanswered_commit_holds_answers_back_for_a_while() {
    let (site, told) = told_site();
    let lost = || async { Err(sqlx::Error::Io(std::io::ErrorKind::ConnectionReset.into())) };
    assert!(
        carried(Box::pin(lost()), Arc::clone(&site), posts_changed())
            .await
            .is_err()
    );
    assert!(site.unsettled());
    let (land, landing) = tokio::sync::oneshot::channel();
    let commit = async move { landing.await.unwrap() };
    left(carried(
        Box::pin(commit),
        Arc::clone(&site),
        posts_changed(),
    ))
    .await;
    land.send(lost().await).unwrap();
    tokio::time::sleep(UNANSWERED - std::time::Duration::from_secs(1)).await;
    assert!(site.unsettled());
    assert_eq!(*told.lock().unwrap(), 3);
    tokio::time::sleep(std::time::Duration::from_secs(2)).await;
    assert!(!site.unsettled());
    assert_eq!(
        *told.lock().unwrap(),
        5,
        "told again once it can no longer land"
    );
}

/// A commit with no answer holds answers back for [`UNANSWERED`] at most,
/// and is still awaited: what was kept meanwhile goes when it lands.
#[tokio::test(start_paused = true)]
async fn a_commit_answered_after_minutes_leaves_no_stale_answer() {
    let (site, told) = told_site();
    let posts = crate::cache::Tables::NONE.with(Table::Posts);
    let (land, landing) = tokio::sync::oneshot::channel();
    let commit = async move { landing.await.unwrap() };
    left(carried(
        Box::pin(commit),
        Arc::clone(&site),
        posts_changed(),
    ))
    .await;
    tokio::time::sleep(UNANSWERED - std::time::Duration::from_secs(1)).await;
    assert!(site.unsettled());
    let early = site.before(posts);
    tokio::time::sleep(UNANSWERED * 5).await;
    assert!(!site.unsettled(), "not held back for good");
    assert_eq!(*told.lock().unwrap(), 2);
    assert!(!kept(&site, 1, early), "read while it was held back");
    let late = site.before(posts);
    assert!(kept(&site, 2, site.before(posts)));
    land.send(Ok(())).unwrap();
    tokio::time::sleep(std::time::Duration::from_secs(1)).await;
    assert_eq!(*told.lock().unwrap(), 3);
    assert!(!kept(&site, 3, late), "read before it landed");
    assert!(!site.unsettled());
}

/// A caller still waiting past [`UNANSWERED`] gets the commit's own answer,
/// and one that leaves then holds nothing back, as the end is still told.
#[tokio::test(start_paused = true)]
async fn a_caller_waiting_past_the_hold_is_answered() {
    let (site, told) = told_site();
    let slow = || async {
        tokio::time::sleep(UNANSWERED * 2).await;
        Ok(())
    };
    let answer = carried(Box::pin(slow()), Arc::clone(&site), posts_changed()).await;
    assert!(answer.is_ok());
    assert_eq!((*told.lock().unwrap(), site.unsettled()), (2, false));
    let waiting = carried(Box::pin(slow()), Arc::clone(&site), posts_changed());
    let waited = tokio::time::timeout(UNANSWERED + UNANSWERED / 2, waiting).await;
    assert!(waited.is_err());
    assert_eq!((*told.lock().unwrap(), site.unsettled()), (3, false));
    tokio::time::sleep(UNANSWERED).await;
    assert_eq!((*told.lock().unwrap(), site.unsettled()), (4, false));
}

/// A commit whose task is lost, as by a panic, settles as one that lost its
/// connection: the change is told and told again after [`UNANSWERED`].
#[tokio::test(start_paused = true)]
async fn a_commit_whose_task_is_lost_settles() {
    let (site, told) = told_site();
    let commit = async { panic!("lost") };
    assert!(
        carried(Box::pin(commit), Arc::clone(&site), posts_changed())
            .await
            .is_err()
    );
    assert!(site.unsettled());
    assert_eq!(*told.lock().unwrap(), 1);
    tokio::time::sleep(UNANSWERED + std::time::Duration::from_secs(1)).await;
    assert!(!site.unsettled());
    assert_eq!(*told.lock().unwrap(), 2);
}

/// An action on the caller's transaction rolls back to its savepoint and
/// leaves the caller's transaction open.
#[tokio::test]
async fn a_savepoint_action_rolls_back_alone() {
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = writer().await;
    let mut conn = writer.pool.acquire().await.unwrap();
    let mut outer = sqlx::Connection::begin(&mut *conn).await.unwrap();
    let mut write = writer.begin_on(&mut outer).await.unwrap();
    write
        .add_option("hyscribe_undone", b"1", "off")
        .await
        .unwrap();
    write.rollback().await;
    let sql = "SELECT COUNT(*) FROM wp_options WHERE option_name = 'hyscribe_undone'";
    let left: i64 = sqlx::query_scalar(sql)
        .fetch_one(&mut *outer)
        .await
        .unwrap();
    assert_eq!(left, 0);
}

/// A commit's task that is lost answers an error.
#[tokio::test]
async fn a_lost_commit_task_is_an_error() {
    let task = tokio::spawn(std::future::pending());
    task.abort();
    assert!(joined(task.await).unwrap_err().0.contains("cancelled"));
}

/// The action's post cache gives back the row and count it was given, and
/// nothing once the post leaves it.
#[tokio::test]
async fn the_post_cache_keeps_and_gives_up_a_row() {
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = writer().await;
    let mut write = writer.begin().await.unwrap();
    assert!(write.cached_post(7).is_none());
    write.cache_post(7, (hello(), 3));
    assert_eq!(write.cached_post(7).map(|(_, count)| *count), Some(3));
    assert_eq!(write.uncache_post(7).map(|(_, count)| count), Some(3));
    assert!(write.cached_post(7).is_none());
}

/// The statements of the database upgrade: what exists, what is inserted,
/// the magpie caches deleted and the links asked after, all rolled back.
#[tokio::test]
async fn the_upgrade_statements_read_and_write_the_options() {
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = writer().await;
    let mut write = writer.begin().await.unwrap();
    let names = ["db_version", "hyscribe_no_such_option"];
    assert_eq!(
        write.existing_options(&names).await.unwrap(),
        ["db_version"]
    );
    assert_eq!(write.insert_options(&[]).await.unwrap(), 0);
    let added = [
        ("hyscribe_upgrade_a", b"x".to_vec(), "on"),
        ("hyscribe_upgrade_b", b"y".to_vec(), "off"),
    ];
    assert_eq!(write.insert_options(&added).await.unwrap(), 2);
    let names = ["hyscribe_upgrade_a", "hyscribe_upgrade_b"];
    assert_eq!(write.existing_options(&names).await.unwrap().len(), 2);
    let magpie = format!("rss_{}", "0123456789abcdef".repeat(2));
    let ts = format!("{magpie}_ts");
    let caches = [
        (magpie.as_str(), b"1".to_vec(), "off"),
        (ts.as_str(), b"2".to_vec(), "off"),
        ("rss_short", b"3".to_vec(), "off"),
    ];
    assert_eq!(write.insert_options(&caches).await.unwrap(), 3);
    assert_eq!(write.delete_magpie_options().await.unwrap(), 2);
    assert_eq!(
        write
            .existing_options(&[&magpie, &ts, "rss_short"])
            .await
            .unwrap(),
        ["rss_short"]
    );
    assert!(!write.has_links().await.unwrap());
    sqlx::query("INSERT INTO wp_links (link_url) VALUES ('http://example.org/')")
        .execute(write.tx.conn())
        .await
        .unwrap();
    assert!(write.has_links().await.unwrap());
}

/// `holds()` says of every searched column what its type keeps: the largest
/// value it lets through reads back whole, and one more is cut.
#[tokio::test]
async fn a_searched_column_holds_what_its_type_keeps() {
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = writer().await;
    let mut write = writer.begin().await.unwrap();
    let types = "SELECT CAST(column_type AS CHAR) FROM information_schema.columns \
                 WHERE table_schema = DATABASE() AND table_name = ? AND column_name = ?";
    for column in SEARCH_COLUMNS {
        let kind: String = sqlx::query_scalar(types)
            .bind(format!("wp_{}", column.table))
            .bind(column.column.as_ref())
            .fetch_one(write.tx.conn())
            .await
            .unwrap();
        let most = match kind.as_str() {
            "longtext" => {
                assert!(column.holds(&[b'a'; 70_000]), "{}", column.column);
                continue;
            }
            "text" => 65_535,
            kind => {
                let size = kind.strip_prefix("varchar(").unwrap();
                let most = size.strip_suffix(')').unwrap().parse().unwrap();
                // Characters, not bytes.
                assert!(column.holds("\u{e9}".repeat(most).as_bytes()));
                most
            }
        };
        assert!(column.holds(&vec![b'a'; most]), "{}", column.column);
        assert!(!column.holds(&vec![b'a'; most + 1]), "{}", column.column);
    }
}

/// The statements of `hyscribe search-replace`: every column's read runs,
/// the pattern matches literally, rows come in ID order after a given one,
/// and a write reads back, all rolled back.
#[tokio::test]
async fn the_search_replace_statements_read_and_write_each_column() {
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = writer().await;
    let mut write = writer.begin().await.unwrap();
    for column in SEARCH_COLUMNS {
        let none = ("hyscribe-no-such-text", "hyscribe-no-such-text");
        assert!(
            write
                .rows_holding(column, none, 0, 5)
                .await
                .unwrap()
                .is_empty()
        );
    }
    let column = |name: &str| SEARCH_COLUMNS.iter().find(|c| c.column == name).unwrap();
    assert!(column("guid").identity);
    assert!(!column("post_content").identity);
    let content = column("post_content");
    let welcome = ("welcome to wordpress", "welcome to wordpress");
    let found = write.rows_holding(content, welcome, 0, 10).await.unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].0, 1);
    assert!(String::from_utf8_lossy(&found[0].1).contains("Welcome to WordPress"));
    assert!(
        write
            .rows_holding(content, welcome, 1, 10)
            .await
            .unwrap()
            .is_empty()
    );
    let title = column("post_title");
    assert_eq!(write.set_column(title, 1, b"50%_|x").await.unwrap(), 1);
    let literal = |text| (text, text);
    let held = |rows: Vec<(u64, Vec<u8>)>| rows.into_iter().map(|row| row.0).collect::<Vec<_>>();
    for (text, ids) in [
        ("0%_|x", vec![1]),
        ("5_", vec![]),
        ("%", vec![1]),
        ("|", vec![1]),
    ] {
        let rows = write
            .rows_holding(title, literal(text), 0, 10)
            .await
            .unwrap();
        assert_eq!(held(rows), ids, "{text}");
    }
    let rows = write
        .rows_holding(title, literal("0%_|x"), 0, 10)
        .await
        .unwrap();
    assert_eq!(rows[0].1, b"50%_|x");
    let many = write.rows_holding(title, literal("a"), 0, 1).await.unwrap();
    assert_eq!(many.len(), 1);
    write.fail_after(0);
    assert!(write.rows_holding(title, welcome, 0, 10).await.is_err());
}

/// A plugin's table is read by the names the database lists, whatever they
/// hold, and one that cannot be gone through row by row is refused.
#[tokio::test]
async fn a_plugin_s_table_is_searched_by_its_schema() {
    let _one = ONE_AT_A_TIME.lock().await;
    let config = Database {
        name: "wordpress_saves".into(),
        ..fixture_config()
    };
    fresh_saves(&config).await;
    let writer = Writer::open(&config, Mode::Primary).await.unwrap().unwrap();
    let run = async |sql: &str| {
        let sql = sqlx::AssertSqlSafe(sql.to_string());
        sqlx::raw_sql(sql).execute(&writer.pool).await.unwrap();
    };
    let dropped = "DROP TABLE IF EXISTS wp_hs_own, wp_hs_pair, wp_hs_word, wp_hs_flat, wp_hs_below";
    run("DROP VIEW IF EXISTS wp_hs_view").await;
    run(dropped).await;
    for sql in [
        "CREATE TABLE wp_hs_own (`id``s` INT UNSIGNED NOT NULL AUTO_INCREMENT PRIMARY KEY, \
         `a ``note` VARCHAR(20), small TINYTEXT, body MEDIUMTEXT, code CHAR(20), raw BLOB, \
         n INT, shout VARCHAR(40) GENERATED ALWAYS AS (UPPER(small)) STORED) \
         ENGINE=InnoDB DEFAULT CHARSET=utf8mb4",
        "INSERT INTO wp_hs_own (`a ``note`, small, body) VALUES \
         ('http://old.test', 'none', NULL), ('x', 'http://old.test', 'http://old.test')",
        "CREATE TABLE wp_hs_pair (a INT NOT NULL, b INT NOT NULL, c TEXT, PRIMARY KEY (a, b))",
        "CREATE TABLE wp_hs_word (a VARCHAR(20) NOT NULL PRIMARY KEY, c TEXT)",
        "CREATE TABLE wp_hs_flat (a INT NOT NULL PRIMARY KEY, c TEXT) ENGINE=MyISAM",
        "CREATE TABLE wp_hs_below (a INT NOT NULL PRIMARY KEY, c TEXT)",
        "INSERT INTO wp_hs_below VALUES (0, 'http://old.test'), (1, 'http://old.test')",
        "CREATE VIEW wp_hs_view AS SELECT small FROM wp_hs_own",
    ] {
        run(sql).await;
    }
    let mut write = writer.begin().await.unwrap();
    let columns = write.plugin_columns("hs_own").await.unwrap();
    let names: Vec<&str> = columns.iter().map(|c| c.column.as_ref()).collect();
    assert_eq!(names, ["a `note", "small", "body"]);
    for (column, most) in columns.iter().zip([20, 255, 16_777_215]) {
        assert!(!column.identity);
        assert_eq!(column.table, "hs_own");
        assert!(column.holds(&vec![b'a'; most]), "{most}");
        assert!(!column.holds(&vec![b'a'; most + 1]), "{most}");
    }
    assert!(columns[0].holds("\u{e9}".repeat(20).as_bytes()));
    assert!(!columns[1].holds("\u{e9}".repeat(200).as_bytes()));
    let old = ("http://old.test", "http://old.test");
    for (column, id) in columns.iter().zip([1, 2, 2]) {
        let rows = write.rows_holding(column, old, 0, 10).await.unwrap();
        assert_eq!(rows, [(id, b"http://old.test".to_vec())]);
        assert_eq!(write.set_column(column, id, b"new").await.unwrap(), 1);
        let rows = write.rows_holding(column, ("new", "new"), 0, 10).await;
        assert_eq!(rows.unwrap(), [(id, b"new".to_vec())]);
    }
    for (name, why) in [
        ("hs_none", "is not a table of this site"),
        ("hs_pair", "has no primary key of one integer column"),
        ("hs_word", "has no primary key of one integer column"),
        ("hs_view", "has no primary key of one integer column"),
        ("hs_flat", "uses an engine that cannot roll back"),
        ("hs_below", "has a row whose key is below 1"),
    ] {
        let refused = write.plugin_columns(name).await.unwrap_err();
        assert!(
            refused.0.starts_with(&format!("wp_{name} {why}")),
            "{refused}"
        );
    }
    drop(write);
    for left in 0..2 {
        let mut write = writer.begin().await.unwrap();
        write.fail_after(left);
        assert!(write.plugin_columns("hs_own").await.is_err(), "{left}");
    }
    run("DROP VIEW wp_hs_view").await;
    run(dropped).await;
}

/// Comments of every type and status, as `reference/comment-types/golden.sh`
/// has PHP 7.2 read them: notes and reactions are left out of the comment
/// template, the feeds, the latest comments, the counts, the pending counts,
/// the comments list, the last modified date and a comment's replies.
#[tokio::test]
async fn reads_leave_out_notes_and_reactions() {
    use crate::CommentFilter;
    use hyscribe_model::{PostQuery, TermFilter};
    let _one = ONE_AT_A_TIME.lock().await;
    let db = Database {
        name: "wordpress_saves".into(),
        ..fixture_config()
    };
    fresh_saves(&db).await;
    let golden = include_str!("../../tests/golden/comment-types.tsv");
    let writer = Writer::open(&db, Mode::Primary).await.unwrap().unwrap();
    let mut cases = std::collections::HashMap::new();
    let mut email = String::new();
    for line in golden.lines() {
        let f: Vec<&str> = line.split('\t').collect();
        match f[0] {
            "row" => {
                email = f[7].to_string();
                sqlx::query(
                    "INSERT INTO wp_comments (comment_ID, comment_post_ID, comment_author, \
                     comment_author_email, comment_date, comment_date_gmt, comment_content, \
                     comment_approved, comment_type, comment_parent) \
                     VALUES (?, ?, 'Reader', ?, ?, ?, 'Text', ?, ?, ?)",
                )
                .bind(f[1])
                .bind(f[2])
                .bind(f[7])
                .bind(f[5])
                .bind(f[5])
                .bind(f[4])
                .bind(f[3])
                .bind(f[6])
                .execute(&writer.pool)
                .await
                .unwrap();
            }
            _ => {
                cases.insert(f[1], f[2]);
            }
        }
    }
    crate::cache::flush(&db);
    let read = Db::connect(&db).await.unwrap();
    let ids = |comments: Vec<hyscribe_model::Comment>| {
        comments
            .iter()
            .map(|c| c.id.to_string())
            .collect::<Vec<_>>()
            .join(",")
    };
    let joined = |numbers: &[u64]| {
        numbers
            .iter()
            .map(u64::to_string)
            .collect::<Vec<_>>()
            .join(",")
    };
    let pending = read.pending_comments_of(&[1, 2]).await.unwrap();
    let pending_of = |post: u64| pending.iter().find(|p| p.0 == post).map_or(0, |p| p.1);
    assert_eq!(
        format!("{},{}", pending_of(1), pending_of(2)),
        cases["pending-of"]
    );
    assert_eq!(
        read.pending_comments(1).await.unwrap().to_string(),
        cases["pending-1"]
    );
    assert_eq!(
        read.pending_comments(2).await.unwrap().to_string(),
        cases["pending-2"]
    );
    assert_eq!(ids(read.comments(1).await.unwrap()), cases["comments-1"]);
    let held = read.held_comments(1, email.as_bytes(), None).await.unwrap();
    assert_eq!(ids(held), cases["held-1"]);
    assert_eq!(
        ids(read.recent_comments(100).await.unwrap()),
        cases["recent"]
    );
    assert_eq!(
        ids(read.feed_comments(None, 10).await.unwrap()),
        cases["feed-all"]
    );
    let archive = |search: &[&str], category: Option<u64>| PostQuery {
        post_types: vec!["post".into(), "page".into()],
        search: search.iter().map(|s| (*s).to_owned()).collect(),
        terms: category
            .map(|id| TermFilter {
                taxonomy: "category".into(),
                terms: vec![id],
                exclude: false,
            })
            .into_iter()
            .collect(),
        ..PostQuery::default()
    };
    let searched = read
        .archive_feed_comments(&archive(&["hello"], None), 10)
        .await;
    assert_eq!(ids(searched.unwrap()), cases["feed-search"]);
    let categorized = read.archive_feed_comments(&archive(&[], Some(1)), 10).await;
    assert_eq!(ids(categorized.unwrap()), cases["feed-category"]);
    // The first four of `wp_count_comments()`, and `get_comment_count()`'s
    // five of a write, for every post and for post 1.
    for (post, count, all) in [(0, "count-0", "count-all-0"), (1, "count-1", "count-all-1")] {
        let counts = read.comment_counts(1, post).await.unwrap();
        assert_eq!(joined(&counts[..4]), cases[count]);
        let mut write = writer.begin().await.unwrap();
        let five = write.comment_counts(post).await.unwrap();
        assert_eq!(
            joined(&five),
            cases[all].split(',').take(5).collect::<Vec<_>>().join(",")
        );
    }
    let list = async |filter: CommentFilter<'_>| {
        let rows = read
            .list_comments(
                &filter,
                &[("comment_date_gmt", true), ("comment_ID", true)],
                100,
                0,
            )
            .await
            .unwrap();
        ids(rows.into_iter().map(|(comment, _)| comment).collect())
    };
    let every = CommentFilter {
        approved: &["0", "1"],
        user: None,
        types: &[],
        search: None,
        post: 0,
    };
    assert_eq!(
        list(CommentFilter { post: 0, ..every }).await,
        cases["list-all"]
    );
    assert_eq!(
        list(CommentFilter { post: 1, ..every }).await,
        cases["list-post-1"]
    );
    let pingbacks = CommentFilter {
        types: &["pingback"],
        ..every
    };
    assert_eq!(list(pingbacks).await, cases["list-pingback"]);
    assert_eq!(
        read.count_comments(&every).await.unwrap().to_string(),
        cases["list-count"]
    );
    assert_eq!(
        read.last_comment_modified().await.unwrap().as_deref(),
        Some(cases["last-modified"])
    );
    let mut write = writer.begin().await.unwrap();
    let children = sorted(write.comment_child_ids(&[1001, 1002]).await.unwrap());
    let mut expected: Vec<u64> = cases["children"]
        .split(',')
        .map(|id| id.parse().unwrap())
        .collect();
    expected.sort_unstable();
    assert_eq!(children, expected);
}

/// The candidates of `get_page_by_path()` as an action reads them, a
/// published one first.
#[tokio::test]
async fn named_pages_and_posts_are_read_inside_an_action() {
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = writer().await;
    let mut write = writer.begin().await.unwrap();
    let names = [b"sample-page".to_vec(), b"hello-world".to_vec()];
    let pages = write.named_pages(&names).await.unwrap();
    assert_eq!(pages.iter().map(|p| p.id).collect::<Vec<_>>(), [2]);
    let posts = write.named_posts(&names).await.unwrap();
    assert_eq!(posts.iter().map(|p| p.id).collect::<Vec<_>>(), [1]);
}

/// The server's `VERSION()`, read inside the action, the same the reader
/// answers, as the weekly Site Health check counts the server with it.
#[tokio::test]
async fn an_action_knows_the_server_version() {
    let writer = writer().await;
    let db = Db::connect(&fixture_config()).await.unwrap();
    let expected = db.server().await.unwrap().0;
    let mut write = writer.begin().await.unwrap();
    assert_eq!(write.server_version().await.unwrap(), expected);
    // A spent statement budget fails it, as it fails every read.
    write.fail_after(0);
    assert!(write.server_version().await.is_err());
}

/// Only who wrote the comment goes, of that comment alone.
#[tokio::test]
async fn an_anonymized_comment_keeps_its_text() {
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = writer().await;
    let mut write = writer.begin().await.unwrap();
    let given = CommentFields {
        author: b"Name".to_vec(),
        author_email: b"a@example.test".to_vec(),
        author_url: b"http://a.test".to_vec(),
        author_ip: b"203.0.113.7".to_vec(),
        agent: b"Agent".to_vec(),
        user_id: 1,
        ..commenter()
    };
    let id = write.insert_comment(&given).await.unwrap();
    let other = write.insert_comment(&given).await.unwrap();
    let stored = write.comment(id).await.unwrap().unwrap();
    let changed = write
        .anonymize_comment(id, "Anonymous", b"203.0.113.0")
        .await;
    assert_eq!(changed.unwrap(), 1);
    let ours = CommentFields {
        author: b"Anonymous".to_vec(),
        author_email: Vec::new(),
        author_url: Vec::new(),
        author_ip: b"203.0.113.0".to_vec(),
        agent: Vec::new(),
        user_id: 0,
        ..stored.clone()
    };
    assert_eq!(write.comment(id).await.unwrap().unwrap(), ours);
    assert_eq!(write.comment(other).await.unwrap().unwrap(), stored);
}

/// The options HyScribe reads from the loaded set are loaded when their
/// rows are stored with autoload off, no other off row is, and a write by
/// HyScribe or one made directly in the database shows on the next read.
#[tokio::test]
async fn options_stored_with_autoload_off_are_loaded_when_the_host_reads_them() {
    let _one = ONE_AT_A_TIME.lock().await;
    let config = Database {
        name: "wordpress_saves".into(),
        ..fixture_config()
    };
    fresh_saves(&config).await;
    let writer = Writer::open(&config, Mode::Primary).await.unwrap().unwrap();
    let db = Db::connect(&config).await.unwrap();
    let mut write = writer.begin().await.unwrap();
    let big = vec![b'x'; 100_000];
    for (name, value, flag) in [
        ("show_on_front", &b"page"[..], "off"),
        ("page_on_front", b"7", "no"),
        ("widget_text", b"w", "off"),
        ("theme_mods_ipsum", b"t", "auto-off"),
        ("mods_Old Theme", b"m", "off"),
        ("hyscribe_unrelated_off", &big[..], "off"),
        ("wp_user_roles", b"roles", "off"),
    ] {
        write.add_option(name, value, flag).await.unwrap();
    }
    write.commit().await.unwrap();
    let options = db.autoload_options().await.unwrap();
    assert_eq!(options["show_on_front"], b"page");
    assert_eq!(options["page_on_front"], b"7");
    assert_eq!(options["widget_text"], b"w");
    assert_eq!(options["theme_mods_ipsum"], b"t");
    assert_eq!(options["mods_Old Theme"], b"m");
    assert!(!options.contains_key("hyscribe_unrelated_off"));
    assert!(!options.contains_key("wp_user_roles"));
    assert!(options.contains_key("blogname"));
    let mut write = writer.begin().await.unwrap();
    write
        .update_option("show_on_front", b"posts")
        .await
        .unwrap();
    write.commit().await.unwrap();
    let options = db.autoload_options().await.unwrap();
    assert_eq!(options["show_on_front"], b"posts");
    let direct =
        "UPDATE wp_options SET option_value = 'direct' WHERE option_name = 'page_on_front'";
    sqlx::query(direct).execute(&writer.pool).await.unwrap();
    db.flush();
    let options = db.autoload_options().await.unwrap();
    assert_eq!(options["page_on_front"], b"direct");
}

/// The newest `custom_css` post of the theme's name, of any status.
#[tokio::test]
async fn finds_the_newest_additional_css_post() {
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = writer().await;
    let mut write = writer.begin().await.unwrap();
    let css = |name: &str, date: &str| PostFields {
        post_type: "custom_css".into(),
        status: "draft".into(),
        name: name.as_bytes().to_vec(),
        date: date.into(),
        ..hello()
    };
    assert_eq!(write.custom_css_post_id(b"themeq").await.unwrap(), None);
    let old = write
        .insert_post(&css("themeq", "2020-01-01 00:00:00"))
        .await
        .unwrap();
    let new = write
        .insert_post(&css("themeq", "2021-01-01 00:00:00"))
        .await
        .unwrap();
    write
        .insert_post(&css("other", "2022-01-01 00:00:00"))
        .await
        .unwrap();
    assert_ne!(old, new);
    assert_eq!(
        write.custom_css_post_id(b"themeq").await.unwrap(),
        Some(new)
    );
}
