// SPDX-License-Identifier: AGPL-3.0-or-later

use std::time::Duration;

use hyscribe_model::PostQuery;
use sqlx::{Executor, Row};

use super::*;
use crate::Writer;
use crate::cache::checks::{on, saves};
use crate::write::tests::ONE_AT_A_TIME;

/// A request's reader over one connection, whose server counts the
/// statements it runs, and the site's writer.
pub(crate) async fn request() -> (Db, Writer) {
    requested(on(1 << 20)).await
}

async fn requested(settings: crate::cache::Settings) -> (Db, Writer) {
    let (db, writer) = saves(settings).await;
    let pool = db.pool.options().clone().min_connections(0);
    let options = (*db.pool.connect_options()).clone();
    let pool = pool.max_connections(1).connect_with(options).await.unwrap();
    // Its only connection is held by no request.
    let holds = Arc::new(tokio::sync::Semaphore::new(0));
    (Db { pool, holds, ..db }.for_request(), writer)
}

/// How many prepared statements the connection of `db` has run.
async fn ran(db: &Db) -> u64 {
    let mut conn = db.pool.acquire().await.unwrap();
    let status = sqlx::raw_sql("SHOW SESSION STATUS LIKE 'Com_stmt_execute'");
    let row = conn.fetch_one(status).await.unwrap();
    row.get::<String, _>(1).parse().unwrap()
}

/// `read` of `db`, and how many statements it took.
async fn counted<T>(db: &Db, read: impl Future<Output = Result<T, DbError>>) -> (T, u64) {
    let before = ran(db).await;
    let answer = read.await.unwrap();
    (answer, ran(db).await - before)
}

fn text(value: &str) -> Option<Vec<u8>> {
    Some(value.as_bytes().to_vec())
}

async fn set(writer: &Writer, name: &str, value: &str) {
    let mut write = writer.begin().await.unwrap();
    write.update_option(name, value.as_bytes()).await.unwrap();
    write.commit().await.unwrap();
}

async fn add(writer: &Writer, name: &str, value: &str) {
    let mut write = writer.begin().await.unwrap();
    write
        .add_option(name, value.as_bytes(), "off")
        .await
        .unwrap();
    write.commit().await.unwrap();
}

#[tokio::test]
async fn a_request_reads_its_options_once() {
    let _one = ONE_AT_A_TIME.lock().await;
    let (db, writer) = request().await;
    add(&writer, "ext_off", "1").await;
    let autoloaded = counted(&db, db.option("blogname")).await;
    assert_eq!(autoloaded.1, 1);
    assert_eq!(counted(&db, db.option("blogname")).await, (autoloaded.0, 0));
    assert_eq!(counted(&db, db.option("posts_per_page")).await.1, 0);
    // One not autoloaded, and one that is not there.
    assert_eq!(counted(&db, db.option("ext_off")).await, (text("1"), 1));
    assert_eq!(counted(&db, db.option("ext_off")).await, (text("1"), 0));
    assert_eq!(counted(&db, db.option("ext_none")).await, (None, 1));
    assert_eq!(counted(&db, db.option("ext_none")).await, (None, 0));
    // The clones of the request share what it read; another request has not.
    let shared = db.clone();
    assert_eq!(counted(&db, shared.option("ext_none")).await.1, 0);
    let other = db.for_request();
    assert_eq!(counted(&db, other.option("blogname")).await.1, 1);
    // Nor does it read what the pages of other requests share.
    let page = db.of_page();
    page.option("blogname").await.unwrap();
    let other = page.for_request();
    assert_eq!(counted(&db, other.option("blogname")).await.1, 1);
    assert_eq!(format!("{:?}", Kept::default()), "Kept");
}

#[tokio::test]
async fn a_committed_write_is_read_at_once() {
    let _one = ONE_AT_A_TIME.lock().await;
    let (db, writer) = request().await;
    add(&writer, "ext_off", "1").await;
    db.option("blogname").await.unwrap();
    db.option("ext_off").await.unwrap();
    let pair = ("_transient_ext", "_transient_timeout_ext");
    assert_eq!(db.option_pair(pair.0, pair.1).await.unwrap().2, None);
    db.meta_values(Meta::Post, 1, "ext_key").await.unwrap();
    // One rolled back is never seen.
    let mut write = writer.begin().await.unwrap();
    write.update_option("ext_off", b"lost").await.unwrap();
    drop(write);
    assert_eq!(db.option("ext_off").await.unwrap(), text("1"));
    set(&writer, "ext_off", "2").await;
    set(&writer, "blogname", "Renamed").await;
    add(&writer, "_transient_ext", "kept").await;
    let mut write = writer.begin().await.unwrap();
    let value = Some(&b"new"[..]);
    write
        .add_meta(Meta::Post, 1, "ext_key", value)
        .await
        .unwrap();
    write.commit().await.unwrap();
    assert_eq!(db.option("ext_off").await.unwrap(), text("2"));
    assert_eq!(db.option("blogname").await.unwrap(), text("Renamed"));
    let found = db.option_pair(pair.0, pair.1).await.unwrap();
    assert_eq!(found.2, text("kept"));
    let values = db.meta_values(Meta::Post, 1, "ext_key").await.unwrap();
    assert_eq!(values, [text("new")]);
}

/// As `$wpdb` keeps them: what a write by array checks its values against.
#[tokio::test]
async fn a_table_s_columns_are_read_once() {
    let _one = ONE_AT_A_TIME.lock().await;
    let (db, _) = request().await;
    let (columns, statements) = counted(&db, db.columns("wp_options")).await;
    assert_eq!(statements, 1);
    assert!(columns.iter().any(|(name, ..)| name == "option_name"));
    assert_eq!(counted(&db, db.columns("wp_options")).await, (columns, 0));
    assert_eq!(counted(&db, db.columns("wp_posts")).await.1, 1);
    // A table that is not there is asked for again.
    let before = ran(&db).await;
    for _ in 0..2 {
        assert!(db.columns("wp_none").await.is_err());
    }
    assert_eq!(ran(&db).await - before, 2);
}

#[tokio::test]
async fn transients_are_read_once() {
    let _one = ONE_AT_A_TIME.lock().await;
    let (db, writer) = request().await;
    add(&writer, "_transient_ext", "kept").await;
    let pair = || db.option_pair("_transient_ext", "_transient_timeout_ext");
    let (found, first) = counted(&db, pair()).await;
    assert_eq!((found.2.clone(), first), (text("kept"), 1));
    assert_eq!(counted(&db, pair()).await, (found, 0));
}

/// Keys, sessions and roles are read from the database each time, and stay
/// out of what the request keeps of a user's metadata.
#[tokio::test]
async fn secrets_are_never_kept() {
    let _one = ONE_AT_A_TIME.lock().await;
    let (db, writer) = request().await;
    let mut write = writer.begin().await.unwrap();
    let token = Some(&b"token"[..]);
    for meta in [Meta::User, Meta::Post] {
        write
            .add_meta(meta, 1, "session_tokens", token)
            .await
            .unwrap();
    }
    write.commit().await.unwrap();
    for _ in 0..2 {
        let roles = counted(&db, db.option("wp_user_roles")).await;
        assert!(roles.0.is_some());
        assert_eq!(roles.1, 1);
        let session = "_transient_session_x";
        let pair = db.option_pair(session, "_transient_timeout_session_x");
        assert_eq!(counted(&db, pair).await.1, 1);
        let tokens = db.meta_values(Meta::User, 1, "session_tokens");
        assert_eq!(counted(&db, tokens).await, (vec![text("token")], 1));
        // Its statement names no secret; its answer holds one.
        let (rows, ran) = counted(&db, db.posts_meta(&[1])).await;
        assert!(rows.iter().any(|row| row.1 == b"session_tokens"));
        assert_eq!(ran, 1);
        let one = counted(&db, db.post_meta(1, "session_tokens")).await;
        assert_eq!(one, (text("token"), 1));
    }
    db.meta_values(Meta::User, 1, "nickname").await.unwrap();
    db.option("blogname").await.unwrap();
    let held = &db.kept.as_ref().unwrap().held;
    let rows = lock(held).meta[&(Table::Usermeta, 1)].1.clone();
    assert!(rows.iter().any(|(key, _)| key == b"nickname"));
    assert!(rows.iter().all(|(key, _)| !named(key)));
    let options = lock(held).autoloaded.clone().unwrap().1;
    assert!(options.keys().all(|name| !named(name.as_bytes())));
}

/// `update_meta_cache()`: the metadata of the posts a query answered comes
/// with the first of them read, each object's rows apart and in order.
#[tokio::test]
async fn the_metadata_of_a_query_is_read_together() {
    let _one = ONE_AT_A_TIME.lock().await;
    let (db, writer) = request().await;
    let mut write = writer.begin().await.unwrap();
    for (post, value) in [(1, "a"), (2, "b"), (1, "c")] {
        let value = Some(value.as_bytes());
        write
            .add_meta(Meta::Post, post, "ext_key", value)
            .await
            .unwrap();
    }
    write
        .add_meta(Meta::Post, 2, "ext_null", None)
        .await
        .unwrap();
    write
        .add_meta(Meta::Term, 1, "ext_key", token("t"))
        .await
        .unwrap();
    write.commit().await.unwrap();
    let query = PostQuery {
        post_types: vec!["post".into(), "page".into()],
        limit: 10,
        ..PostQuery::default()
    };
    let mut allowance = crate::Allowance {
        time: Duration::from_secs(30),
        until: None,
    };
    let posts = db.posts_by(&query, &mut allowance).await.unwrap();
    let ids: Vec<u64> = posts.iter().map(|post| post.id).collect();
    assert_eq!(counted(&db, db.post(1)).await.1, 0);
    let absent = counted(&db, db.post(999)).await;
    assert_eq!(absent, (None, 1));
    assert_eq!(counted(&db, db.post(999)).await, (None, 0));
    assert!(ids.contains(&1) && ids.contains(&2), "{ids:?}");
    let of = |post| db.meta_values(Meta::Post, post, "ext_key");
    // A term with a post's ID is not one of them.
    let term = db.meta_values(Meta::Term, 1, "ext_key");
    assert_eq!(counted(&db, term).await, (vec![text("t")], 1));
    assert_eq!(counted(&db, of(2)).await, (vec![text("b")], 1));
    assert_eq!(counted(&db, of(1)).await, (vec![text("a"), text("c")], 0));
    let null = db.meta_values(Meta::Post, 2, "ext_null");
    assert_eq!(counted(&db, null).await, (vec![None], 0));
    // One not queried is read alone, once.
    assert_eq!(counted(&db, of(99)).await, (Vec::new(), 1));
    assert_eq!(counted(&db, of(99)).await, (Vec::new(), 0));
}

fn token(value: &str) -> Option<&[u8]> {
    Some(value.as_bytes())
}

#[test]
fn a_query_s_posts_wait_in_groups_that_are_bounded() {
    let posts = |ids: std::ops::RangeInclusive<u64>| -> Vec<Post> {
        let post = |id| Post {
            id,
            ..Post::default()
        };
        ids.map(post).collect()
    };
    let kept = Kept::default();
    kept.queried(0, &posts(7..=7));
    assert!(lock(&kept.held).queried.iter().all(Vec::is_empty));
    kept.queried(0, &posts(1..=GROUP as u64 + 2));
    let sizes = |kept: &Kept| -> Vec<usize> {
        let held = lock(&kept.held);
        // The metadata and the terms of the posts wait apart.
        assert_eq!(held.queried[META], held.queried[TERM]);
        held.queried[TERM].iter().map(Vec::len).collect()
    };
    assert_eq!(sizes(&kept), [GROUP, 2]);
    for _ in 0..GROUPS {
        kept.queried(0, &posts(1..=3));
    }
    assert_eq!(sizes(&kept), [3; GROUPS]);
}

#[test]
fn what_is_kept_is_bounded() {
    let kept = Kept::default();
    let key = Key::new("SELECT 1", &[Bind::Text("1".into())]);
    let nothing: Arc<[Record]> = Arc::default();
    let answer = ENTRY + key.weight();
    kept.answered(key, 7, &nothing);
    assert_eq!(lock(&kept.held).bytes, answer);
    let post = Post {
        content: vec![b'c'; 10],
        title: vec![b't'; 5],
        excerpt: vec![b'e'; 3],
        ..Post::default()
    };
    kept.queried(7, &[post]);
    let mut held = lock(&kept.held);
    let bytes = answer + ENTRY + 18 + size_of::<Post>();
    assert_eq!(held.bytes, bytes);
    held.meta.insert((Table::Postmeta, 1), (0, Arc::default()));
    held.terms.insert(1, (0, Arc::default()));
    assert!(held.room(MOST - bytes));
    // An answer too large alone is not kept, and drops nothing.
    assert!(!held.room(MOST + 1));
    let sizes = |held: &Held| {
        let read = [held.answers.len(), held.meta.len()];
        (held.bytes, read, held.terms.len(), held.posts.len())
    };
    assert_eq!(sizes(&held), (MOST, [1, 1], 1, 1));
    assert!(held.room(1));
    assert_eq!(sizes(&held), (1, [0, 0], 0, 0));
    assert!(held.room(MOST - 1));
    // One that takes all the room there is is kept.
    assert!(Held::default().room(MOST));
}

/// An answer too large to keep is not put.
#[test]
fn what_has_no_room_is_not_put() {
    let mut held = Held::default();
    let mut put = Vec::new();
    for bytes in [MOST + 1, 5, MOST + 2, 6] {
        held.keep(bytes, |_| put.push(bytes));
    }
    assert_eq!((put, held.bytes), (vec![5, 6], 11));
}

fn none_known(_: u64) -> bool {
    false
}

/// A read the database fails is told each time, and what was kept before
/// it is still answered.
#[tokio::test]
async fn a_failed_read_is_told_and_nothing_is_kept_of_it() {
    let _one = ONE_AT_A_TIME.lock().await;
    let (db, writer) = request().await;
    let blogname = db.option("blogname").await.unwrap();
    let moved = async |from: &str, to: &str| {
        let tables = ["options", "posts", "postmeta", "terms", "term_taxonomy"];
        for table in tables.into_iter().chain(["term_relationships"]) {
            let sql = format!("RENAME TABLE wp_{table}{from} TO wp_{table}{to}");
            let sql = sqlx::raw_sql(sqlx::AssertSqlSafe(sql));
            sql.execute(&writer.pool).await.unwrap();
        }
    };
    let fresh = db.for_request();
    let page = db.of_page();
    let failed = async || {
        for _ in 0..2 {
            assert!(db.option("ext_off").await.is_err());
            assert!(fresh.option("blogname").await.is_err());
            let pair = db.option_pair("_transient_ext", "_transient_timeout_ext");
            assert!(pair.await.is_err());
            assert!(db.post(1).await.is_err());
            assert!(db.meta_values(Meta::Post, 1, "ext_key").await.is_err());
            assert!(page.option("blogname").await.is_err());
            assert!(db.post_terms(1, "category").await.is_err());
            for taxonomy in [Some("category"), None] {
                assert!(db.above(1, taxonomy, none_known).await.is_err());
            }
        }
        db.option("blogname").await.unwrap()
    };
    moved("", "_moved").await;
    let kept = tokio::time::timeout(Duration::from_secs(60), failed()).await;
    moved("_moved", "").await;
    assert_eq!(kept.unwrap(), blogname);
    assert_eq!(db.option("ext_off").await.unwrap(), None);
    assert_eq!(fresh.option("blogname").await.unwrap(), blogname);
    assert!(db.post(1).await.unwrap().is_some());
    for (taxonomy, slug) in [(Some("category"), "uncategorized"), (None, "hello-world")] {
        let chain = db.above(1, taxonomy, none_known).await.unwrap();
        assert_eq!(chain, [(1, Some((slug.as_bytes().to_vec(), 0)))]);
    }
}

/// `get_the_terms()` of a query's posts reads the terms of them all, in
/// every taxonomy, with the first; another post's are read alone, once.
#[tokio::test]
async fn the_terms_of_a_query_are_read_together() {
    let _one = ONE_AT_A_TIME.lock().await;
    let (db, writer) = request().await;
    let tag = sqlx::raw_sql(
        "INSERT INTO wp_terms (term_id, name, slug) VALUES (90, 'Zed', 'zed'), (91, 'Ay', 'ay'); \
         INSERT INTO wp_term_taxonomy (term_taxonomy_id, term_id, taxonomy, description) \
         VALUES (90, 90, 'post_tag', 'abc'), (91, 91, 'post_tag', ''); \
         INSERT INTO wp_term_relationships (object_id, term_taxonomy_id) \
         VALUES (1, 90), (1, 91), (2, 91)",
    );
    tag.execute(&writer.pool).await.unwrap();
    let page = db.of_page();
    let named = async |db: &Db, post, taxonomy: &'static str| -> (Vec<String>, u64) {
        let (terms, ran) = counted(db, db.post_terms(post, taxonomy)).await;
        let names = terms
            .iter()
            .map(|term| String::from_utf8(term.slug.clone()).unwrap());
        (names.collect(), ran)
    };
    let slugs = |slugs: &[&str]| -> Vec<String> { slugs.iter().map(ToString::to_string).collect() };
    let posts = PostQuery {
        post_types: vec!["post".into(), "page".into()],
        limit: 10,
        ..PostQuery::default()
    };
    let mut allowance = crate::Allowance {
        time: Duration::from_secs(30),
        until: None,
    };
    let found = db.posts_by(&posts, &mut allowance).await.unwrap();
    assert!(found.len() > 1);
    // The page has the posts the extension's query found, and their groups.
    for reads in [&db, &page] {
        assert_eq!(counted(reads, reads.post(1)).await.1, 0);
        let tags = named(reads, 1, "post_tag").await;
        assert_eq!(tags, (slugs(&["ay", "zed"]), 1));
        let kept = (slugs(&["uncategorized"]), 0);
        assert_eq!(named(reads, 1, "category").await, kept);
        assert_eq!(named(reads, 2, "post_tag").await, (slugs(&["ay"]), 0));
        assert_eq!(named(reads, 2, "category").await, (Vec::new(), 0));
        assert_eq!(named(reads, 98, "category").await, (Vec::new(), 1));
        assert_eq!(named(reads, 98, "post_tag").await, (Vec::new(), 0));
        // Each post's metadata, by one key or whole, is one read of all.
        let values = reads.meta_values(Meta::Post, 1, "ext_key");
        assert_eq!(counted(reads, values).await.1, 1);
        let one = reads.post_meta(2, "_wp_page_template");
        assert_eq!(counted(reads, one).await, (text("default"), 0));
    }
    let kept = Kept::default();
    kept.terms(&page, 1).await.unwrap();
    let terms = [
        ("post_tag", "Ay"),
        ("category", "Uncategorized"),
        ("post_tag", "Zedabc"),
    ];
    let terms = terms.map(|(taxonomy, texts)| ENTRY + taxonomy.len() + texts.len());
    let bytes = lock(&kept.held).bytes;
    assert_eq!(bytes, ENTRY + terms.iter().sum::<usize>());
}

/// The reads of a page: each selection once a request, whether the object
/// cache is on or off, and never one of the extensions' from it.
#[tokio::test]
async fn a_request_reads_each_row_once() {
    let _one = ONE_AT_A_TIME.lock().await;
    let (db, writer) = request().await;
    let off = crate::cache::Settings {
        on: false,
        ..on(1 << 20)
    };
    db.configure_cache(Some(off));
    let page = db.of_page();
    let other = db.for_request().of_page();
    for reads in [&db, &page] {
        for ran in [1, 0] {
            assert_eq!(counted(reads, reads.term(1, "category")).await.1, ran);
            assert_eq!(
                counted(reads, reads.has_posts(1, &[("post".into(), true)]))
                    .await
                    .1,
                ran
            );
            let signed = reads.user_meta(1, "nickname");
            assert_eq!(counted(reads, signed).await, (text("admin"), ran));
            assert_eq!(counted(reads, reads.post(1)).await.1, ran);
            assert_eq!(counted(reads, reads.post(997)).await, (None, ran));
        }
        // A secret is read each time.
        for _ in 0..2 {
            let role = reads.user_meta(1, "wp_capabilities");
            assert_eq!(counted(reads, role).await.1, 1);
        }
    }
    // Another request has nothing of this one's.
    assert_eq!(counted(&other, other.term(1, "category")).await.1, 1);
    db.configure_cache(Some(on(1 << 20)));
    // The object cache answers the page, and not the extensions.
    let site = Db {
        kept: None,
        ..db.clone()
    };
    site.term(1, "category").await.unwrap();
    assert_eq!(counted(&page, page.term(1, "category")).await.1, 0);
    assert_eq!(counted(&db, db.term(1, "category")).await.1, 1);
    let options = page.autoload_options().await.unwrap();
    assert!(options.contains_key("blogname"));
    assert_eq!(counted(&page, page.option("blogname")).await.1, 0);
    // The site's settings outlive this test: the next ones write rows the
    // object cache does not hear of.
    db.configure_cache(None);
    drop(writer);
}

/// What `db` and its page read of the rows the writes below change, their
/// answers kept by then.
pub(crate) async fn state(db: &Db) -> [String; 6] {
    let page = db.of_page();
    let one = async |db: &Db| {
        let post = db.post(1).await.unwrap().unwrap();
        let terms = db.post_terms(1, "category").await.unwrap();
        let term = db.term(1, "category").await.unwrap().unwrap();
        [
            db.option("blogname").await.unwrap(),
            Some(post.title),
            db.post_meta(1, "ext_key").await.unwrap(),
            Some([terms[0].name.clone(), term.name].concat()),
            db.meta_values(Meta::Term, 1, "ext_key")
                .await
                .unwrap()
                .pop()
                .flatten(),
            db.user_meta(1, "nickname").await.unwrap(),
        ]
        .map(|value| String::from_utf8(value.unwrap_or_default()).unwrap())
    };
    let answers = one(db).await;
    assert_eq!(one(&page).await, answers);
    answers
}

/// The metadata [`changes`] writes over.
pub(crate) async fn keyed(writer: &Writer) {
    let mut write = writer.begin().await.unwrap();
    for meta in [Meta::Post, Meta::Term] {
        let first = token("first");
        write.add_meta(meta, 1, "ext_key", first).await.unwrap();
    }
    write.commit().await.unwrap();
}

/// The statements that give the rows [`state`] reads the value `to`, but a
/// user's, which no extension writes with SQL.
pub(crate) fn changes(to: &str) -> [(usize, String); 5] {
    [
        (
            0,
            format!("UPDATE wp_options SET option_value = '{to}' WHERE option_name = 'blogname'"),
        ),
        (
            1,
            format!("UPDATE wp_posts SET post_title = '{to}' WHERE ID = 1"),
        ),
        (
            2,
            format!(
                "UPDATE wp_postmeta SET meta_value = '{to}' WHERE post_id = 1 AND meta_key = 'ext_key'"
            ),
        ),
        (
            3,
            format!("UPDATE wp_terms SET name = '{to}' WHERE term_id = 1"),
        ),
        (
            4,
            format!(
                "UPDATE wp_termmeta SET meta_value = '{to}' WHERE term_id = 1 AND meta_key = 'ext_key'"
            ),
        ),
    ]
}

/// A write of a row a request holds is read at once: an extension's SQL on
/// its own account and in an action, whatever table it names.
#[tokio::test]
async fn an_extension_s_sql_is_read_at_once() {
    use crate::statement::tests::{BOUNDS, core_write};
    let _one = ONE_AT_A_TIME.lock().await;
    let (db, writer) = request().await;
    keyed(&writer).await;
    // An extension's own account, as its writes run there.
    let account = Db {
        pool: writer.pool.clone(),
        kept: None,
        ..db.clone()
    };
    for on_own in [true, false] {
        for (row, sql) in changes(if on_own { "own" } else { "act" }) {
            let before = state(&db).await;
            let statement = core_write(&sql);
            if on_own {
                account.extension("shop", &statement, BOUNDS).await.unwrap();
            } else {
                let mut write = writer.begin().await.unwrap();
                write.extension("shop", &statement, BOUNDS).await.unwrap();
                // Nobody else reads it before the commit.
                assert_eq!(state(&db).await, before, "{sql}");
                write.commit().await.unwrap();
            }
            let after = state(&db).await;
            for (at, (before, after)) in before.iter().zip(&after).enumerate() {
                assert_eq!(before != after, at == row, "{sql}: {before} {after}");
            }
        }
    }
}

/// What an action rolls back was never read by the request.
#[tokio::test]
async fn a_write_rolled_back_is_not_read() {
    let _one = ONE_AT_A_TIME.lock().await;
    let (db, writer) = request().await;
    let before = state(&db).await;
    let mut write = writer.begin().await.unwrap();
    write.update_option("blogname", b"gone").await.unwrap();
    write
        .add_meta(Meta::Post, 1, "ext_key", token("gone"))
        .await
        .unwrap();
    assert_eq!(state(&db).await, before);
    write.rollback().await;
    assert_eq!(state(&db).await, before);
}

/// The core's own writes, each through the writer, are read at once.
#[tokio::test]
async fn the_core_s_writes_are_read_at_once() {
    let _one = ONE_AT_A_TIME.lock().await;
    let (db, writer) = request().await;
    let before = state(&db).await;
    set(&writer, "blogname", "core").await;
    let mut write = writer.begin().await.unwrap();
    for (meta, key) in [
        (Meta::Post, "ext_key"),
        (Meta::Term, "ext_key"),
        (Meta::User, "nick"),
    ] {
        write.add_meta(meta, 1, key, token("core")).await.unwrap();
    }
    write.commit().await.unwrap();
    let after = state(&db).await;
    assert_eq!([&after[0], &after[2], &after[4]], ["core"; 3]);
    assert_eq!([&after[1], &after[3]], [&before[1], &before[3]]);
    assert_eq!(db.user_meta(1, "nick").await.unwrap(), text("core"));
    assert_eq!(counted(&db, db.user_meta(1, "nick")).await.1, 0);
    // A change made without HyScribe is told by a flush.
    let outside = "UPDATE wp_posts SET post_title = 'outside' WHERE ID = 1";
    sqlx::raw_sql(outside).execute(&writer.pool).await.unwrap();
    assert_eq!(state(&db).await, after);
    db.flush();
    assert_eq!(state(&db).await[1], "outside");
}

/// While a commit may still land nothing kept is answered, and nothing read
/// then is kept.
#[tokio::test]
async fn a_commit_not_yet_answered_is_waited_out() {
    let _one = ONE_AT_A_TIME.lock().await;
    let (db, _writer) = request().await;
    let reads = async || {
        let mut ran = Vec::new();
        for reads in [&db, &db.of_page()] {
            ran.push(counted(reads, reads.term(1, "category")).await.1);
            ran.push(counted(reads, reads.post_terms(1, "category")).await.1);
            ran.push(counted(reads, reads.post_meta(1, "ext_key")).await.1);
        }
        ran
    };
    db.site.hold();
    assert_eq!(reads().await, [1; 6]);
    assert_eq!(reads().await, [1; 6]);
    db.site.settle();
    // The object cache is not on for the first, and has nothing yet.
    assert_eq!(reads().await, [1; 6]);
    assert_eq!(reads().await, [0; 6]);
    db.site.hold();
    assert_eq!(reads().await, [1; 6]);
    db.site.settle();
}

/// A stored option and a transient's pair take their name, value and entries.
#[tokio::test]
async fn an_option_and_a_pair_take_their_bytes() {
    let _one = ONE_AT_A_TIME.lock().await;
    let (db, writer) = request().await;
    let (off, transient) = ("ext_off", "_transient_ext");
    let timeout = "_transient_timeout_ext";
    add(&writer, off, "12345").await;
    add(&writer, transient, "a transient").await;
    add(&writer, timeout, "2000000000").await;
    let kept = db.kept.clone().unwrap();
    let bytes = || lock(&kept.held).bytes;
    assert_eq!(db.option(off).await.unwrap(), text("12345"));
    let option = bytes();
    // The statement, the name bound and the row's own.
    assert!(option > ENTRY + off.len() + "12345".len(), "{option}");
    let pair = db.option_pair(transient, timeout).await.unwrap();
    assert_eq!((pair.1, pair.2), (text("2000000000"), text("a transient")));
    let texts = transient.len() + timeout.len() + "a transient".len() + "2000000000".len();
    assert!(bytes() > option + ENTRY + texts);
}

/// An object's metadata takes each row's key, value and entry; the page and
/// its extensions run their statements on one connection.
#[tokio::test]
async fn metadata_takes_its_bytes_and_the_page_shares_the_connection() {
    let _one = ONE_AT_A_TIME.lock().await;
    let (db, writer) = request().await;
    let mut write = writer.begin().await.unwrap();
    for value in [token("12345"), None] {
        let added = write.add_meta(Meta::Term, 1, "ext_key", value).await;
        added.unwrap();
    }
    write.commit().await.unwrap();
    let kept = db.kept.clone().unwrap();
    let before = lock(&kept.held).bytes;
    let values = db.meta_values(Meta::Term, 1, "ext_key").await.unwrap();
    assert_eq!(values, [text("12345"), None]);
    let rows = 2 * (ENTRY + "ext_key".len()) + "12345".len();
    assert_eq!(lock(&kept.held).bytes - before, ENTRY + rows);
    let page = kept.page.as_ref().unwrap();
    assert!(Arc::ptr_eq(&kept.session, &page.session));
}

/// The terms and the posts above another are read once in a request, up to
/// the top, a missing one or a loop, and again once one is written.
#[tokio::test]
async fn what_is_above_is_read_once() {
    let _one = ONE_AT_A_TIME.lock().await;
    let (db, writer) = request().await;
    let rows = "INSERT INTO wp_terms (term_id, name, slug) VALUES \
         (901, 'a', 'a'), (902, 'b', 'b'), (903, 'c', 'c'), (904, 'd', 'd'); \
         INSERT INTO wp_term_taxonomy (term_taxonomy_id, term_id, taxonomy, description, parent) \
         VALUES (901, 901, 'category', '', 0), (902, 902, 'category', '', 901), \
         (903, 903, 'category', '', 904), (904, 904, 'category', '', 903); \
         UPDATE wp_posts SET post_parent = 2 WHERE ID = 1; \
         UPDATE wp_posts SET post_parent = 999 WHERE ID = 2";
    sqlx::raw_sql(rows).execute(&writer.pool).await.unwrap();
    let named = |name: &str, parent: u64| Some((name.as_bytes().to_vec(), parent));
    let category = Some("category");
    let any = none_known;
    for (id, taxonomy, chain) in [
        (
            902,
            category,
            vec![(902, named("b", 901)), (901, named("a", 0))],
        ),
        (
            903,
            category,
            vec![(903, named("c", 904)), (904, named("d", 903))],
        ),
        (902, Some("post_tag"), vec![(902, None)]),
        (0, category, vec![]),
        (
            1,
            None,
            vec![
                (1, named("hello-world", 2)),
                (2, named("sample-page", 999)),
                (999, None),
            ],
        ),
    ] {
        let read = chain.len() as u64;
        let first = counted(&db, db.above(id, taxonomy, any)).await;
        assert_eq!(first, (chain.clone(), read), "{id}");
        let again = counted(&db, db.above(id, taxonomy, any)).await;
        assert_eq!(again, (chain, 0), "{id}");
    }
    // The walk stops at one the caller knows.
    let up_to = db.above(902, category, |id| id == 901).await.unwrap();
    assert_eq!(up_to, [(902, named("b", 901))]);
    let mut write = writer.begin().await.unwrap();
    let renamed =
        crate::statement::tests::core_write("UPDATE wp_terms SET slug = 'top' WHERE term_id = 901");
    write
        .extension("shop", &renamed, crate::statement::tests::BOUNDS)
        .await
        .unwrap();
    write.commit().await.unwrap();
    let read = counted(&db, db.above(902, category, any)).await;
    assert_eq!(
        read,
        (vec![(902, named("b", 901)), (901, named("top", 0))], 2)
    );
    // Each takes its name and two entries, its row being kept already.
    let other = db.for_request();
    for id in [901, 902] {
        other.term(id, "category").await.unwrap();
    }
    let kept = other.kept.clone().unwrap();
    let before = lock(&kept.held).bytes;
    other.above(902, category, any).await.unwrap();
    let taken = lock(&kept.held).bytes - before;
    assert_eq!(taken, 4 * ENTRY + "b".len() + "top".len());
    // Without a request the object cache alone answers.
    let plain = Db { kept: None, ..db };
    let read = counted(&plain, plain.above(902, category, any)).await;
    assert_eq!(
        read,
        (vec![(902, named("b", 901)), (901, named("top", 0))], 2)
    );
}

/// A write of another process, which the stamp file tells, is read at once.
#[tokio::test]
async fn another_process_s_write_is_read_at_once() {
    let _one = ONE_AT_A_TIME.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let settings = || crate::cache::Settings {
        stamp: Some(dir.path().join("stamp")),
        ..on(1 << 20)
    };
    let (db, mut writer) = requested(settings()).await;
    writer.site = Arc::new(crate::cache::Site::new(settings()));
    set(&writer, "blogname", "one").await;
    assert_eq!(state(&db).await[0], "one");
    assert_eq!(state(&db).await[0], "one");
    set(&writer, "blogname", "two").await;
    assert_eq!(state(&db).await[0], "two");
}
