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
async fn request() -> (Db, Writer) {
    let (db, writer) = saves(on(1 << 20)).await;
    let pool = db.pool.options().clone().min_connections(0);
    let options = (*db.pool.connect_options()).clone();
    let pool = pool.max_connections(1).connect_with(options).await.unwrap();
    (Db { pool, ..db }.for_request(), writer)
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
    write
        .add_meta(Meta::User, 1, "session_tokens", token)
        .await
        .unwrap();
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
    }
    db.meta_values(Meta::User, 1, "nickname").await.unwrap();
    db.option("blogname").await.unwrap();
    let held = &db.kept.as_ref().unwrap().0;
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
    assert!(lock(&kept.0).queried.is_empty());
    kept.queried(0, &posts(1..=GROUP as u64 + 2));
    let sizes =
        |kept: &Kept| -> Vec<usize> { lock(&kept.0).queried.iter().map(Vec::len).collect() };
    assert_eq!(sizes(&kept), [GROUP, 2]);
    for _ in 0..GROUPS {
        kept.queried(0, &posts(1..=3));
    }
    assert_eq!(sizes(&kept), [3; GROUPS]);
}

#[test]
fn what_is_kept_is_bounded() {
    let mut held = Held::default();
    held.options.insert("a".into(), (0, None));
    held.pairs.insert("b".into(), (0, OptionPair::default()));
    held.meta.insert((Table::Postmeta, 1), (0, Arc::default()));
    let post = Post {
        content: vec![b'c'; 10],
        title: vec![b't'; 5],
        excerpt: vec![b'e'; 3],
        ..Post::default()
    };
    held.post(0, 1, Some(post));
    assert_eq!(held.bytes, ENTRY + 18 + size_of::<Post>());
    held.post(0, 2, None);
    assert_eq!(held.bytes, 2 * ENTRY + 18 + size_of::<Post>());
    assert!(held.room(MOST - held.bytes));
    // An answer too large alone is not kept, and drops nothing.
    assert!(!held.room(MOST + 1));
    let sizes = |held: &Held| {
        let named = [held.options.len(), held.pairs.len()];
        (held.bytes, named, held.meta.len(), held.posts.len())
    };
    assert_eq!(sizes(&held), (MOST, [1, 1], 1, 2));
    assert!(held.room(1));
    assert_eq!(sizes(&held), (1, [0, 0], 0, 0));
    assert!(held.room(MOST - 1));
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

/// A read the database fails is told each time, and what was kept before
/// it is still answered.
#[tokio::test]
async fn a_failed_read_is_told_and_nothing_is_kept_of_it() {
    let _one = ONE_AT_A_TIME.lock().await;
    let (db, writer) = request().await;
    let blogname = db.option("blogname").await.unwrap();
    let moved = async |from: &str, to: &str| {
        for table in ["options", "posts", "postmeta"] {
            let sql = format!("RENAME TABLE wp_{table}{from} TO wp_{table}{to}");
            let sql = sqlx::raw_sql(sqlx::AssertSqlSafe(sql));
            sql.execute(&writer.pool).await.unwrap();
        }
    };
    let fresh = db.for_request();
    let failed = async || {
        for _ in 0..2 {
            assert!(db.option("ext_off").await.is_err());
            assert!(fresh.option("blogname").await.is_err());
            let pair = db.option_pair("_transient_ext", "_transient_timeout_ext");
            assert!(pair.await.is_err());
            assert!(db.post(1).await.is_err());
            assert!(db.meta_values(Meta::Post, 1, "ext_key").await.is_err());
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
    let bytes = || lock(&kept.0).bytes;
    assert_eq!(db.option(off).await.unwrap(), text("12345"));
    let option = ENTRY + off.len() + "12345".len();
    assert_eq!(bytes(), option);
    let pair = db.option_pair(transient, timeout).await.unwrap();
    assert_eq!((pair.1, pair.2), (text("2000000000"), text("a transient")));
    let pair = 2 * ENTRY + transient.len() + "a transient".len() + "2000000000".len();
    assert_eq!(bytes(), option + pair);
}
