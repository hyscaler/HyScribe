// SPDX-License-Identifier: AGPL-3.0-or-later

//! These tests read the default install fixture from a live MariaDB:
//! start it with `reference/default-install/db.sh up` (CI does).

use super::*;
use hyscribe_config::{Mode, Secret, SslMode};
use hyscribe_model::{
    CommentQuery, FormatFilter, MetaQuery, StatusFilter, Term, TermFilter, TermOrder, TermQuery,
    TimeCondition, User, UserQuery,
};

/// The approved and pending comments.
const PENDING: CommentFilter<'static> = CommentFilter {
    approved: &["0", "1"],
    user: None,
    types: &[],
    search: None,
    post: 0,
};

/// Every user.
const EVERYONE: UserFilter<'static> = UserFilter {
    caps_key: "wp_capabilities",
    roles: &[],
    include: &[],
    search: None,
    all_private: true,
    me: 1,
};

/// The newest comments first.
const NEWEST: &[(&str, bool)] = &[("comment_date_gmt", true), ("comment_ID", true)];

/// The main query's statement without extension clauses.
fn posts_sql(query: &PostQuery) -> Sql {
    super::posts_sql(query, None)
}

/// PHP's `absint()`: leading digits, sign ignored, zero without digits.
#[test]
fn absints() {
    assert_eq!(absint(b""), 0);
    assert_eq!(absint(b"abc"), 0);
    assert_eq!(absint(b"42"), 42);
    assert_eq!(absint(b"  -7x"), 7);
    assert_eq!(absint(b"+008"), 8);
    assert_eq!(absint(b"99999999999999999999999"), u64::MAX);
}

/// The export's reads over the default install fixture: the whole set,
/// each filter on its own, and the terms and comments of one post.
#[tokio::test]
async fn export_reads() {
    let db = Db::connect(&fixture_config()).await.unwrap();
    let types = ["post", "page", "attachment"];
    // The read takes no order of its own; the test compares sets.
    let mut ids = db
        .export_ids(&types, None, None, None, None, None)
        .await
        .unwrap();
    ids.sort_unstable();
    assert!(ids.contains(&1), "{ids:?}");
    assert!(ids.contains(&2), "{ids:?}");
    let mut published: Vec<u64> = db
        .export_posts(&ids)
        .await
        .unwrap()
        .into_iter()
        .filter(|post| post.status == "publish")
        .map(|post| post.id)
        .collect();
    published.sort_unstable();
    let mut filtered = db
        .export_ids(&types, Some("publish"), None, None, None, None)
        .await
        .unwrap();
    filtered.sort_unstable();
    assert_eq!(filtered, published);
    let mut by_author = db
        .export_ids(&types, None, Some(1), None, None, None)
        .await
        .unwrap();
    by_author.sort_unstable();
    assert_eq!(by_author, ids);
    assert_eq!(
        db.export_ids(&types, None, Some(999), None, None, None)
            .await
            .unwrap(),
        Vec::<u64>::new()
    );
    assert_eq!(
        db.export_ids(&types, None, None, Some("2099-01-01"), None, None)
            .await
            .unwrap(),
        Vec::<u64>::new()
    );
    let mut until = db
        .export_ids(&types, None, None, None, Some("2099-01-01"), None)
        .await
        .unwrap();
    until.sort_unstable();
    assert_eq!(until, ids);
    let uncategorized = db.export_terms(&["category"]).await.unwrap();
    let category = db
        .category_taxonomy_id(uncategorized[0].1.id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(db.category_taxonomy_id(9999).await.unwrap(), None);
    assert!(db.export_thumbnail_ids(&[]).await.unwrap().is_empty());
    assert_eq!(
        db.export_ids(&["post"], None, None, None, None, Some(category))
            .await
            .unwrap(),
        [1]
    );
    assert_eq!(
        db.export_ids(&["post"], None, None, None, None, Some(9999))
            .await
            .unwrap(),
        Vec::<u64>::new()
    );
    assert_eq!(
        db.export_ids(&[], None, None, None, None, None)
            .await
            .unwrap(),
        []
    );
    for extra in db.export_attachment_ids(&ids).await.unwrap() {
        assert!(ids.contains(&extra), "{extra}");
    }
    assert_eq!(db.export_attachment_ids(&[]).await.unwrap(), []);
    assert_eq!(db.export_thumbnail_ids(&ids).await.unwrap(), []);
    let authors = db.export_authors(&ids).await.unwrap();
    assert_eq!(authors.len(), ids.len());
    assert!(authors.iter().all(|author| *author == 1));
    assert_eq!(
        db.export_authors(&[]).await.unwrap(),
        [1],
        "no ids asks for the authors of every post, as PHP does"
    );
    let terms = db.export_terms(&[]).await.unwrap();
    assert_eq!(terms.len(), 1, "{terms:?}");
    let (taxonomy, term) = &terms[0];
    assert_eq!(taxonomy, "category");
    assert_eq!(term.slug, b"uncategorized");
    assert_eq!(db.export_terms(&["category"]).await.unwrap(), terms);
    assert_eq!(db.export_terms(&["nope"]).await.unwrap(), []);
    let of_post = db
        .export_post_terms(1, &["category", "post_tag"])
        .await
        .unwrap();
    assert_eq!(of_post, terms);
    assert_eq!(db.export_post_terms(1, &["post_tag"]).await.unwrap(), []);
    assert_eq!(db.export_post_terms(1, &[]).await.unwrap(), []);
    assert_eq!(db.export_post_terms(2, &["category"]).await.unwrap(), []);
    assert_eq!(
        db.object_meta(crate::Meta::Term, category).await.unwrap(),
        []
    );
    assert!(
        db.object_meta(crate::Meta::Comment, 1)
            .await
            .unwrap()
            .iter()
            .all(|(key, _)| !key.is_empty())
    );
    let comments = db.export_comments(1).await.unwrap();
    assert_eq!(comments.len(), 1);
    let (comment, approved) = &comments[0];
    assert_eq!(comment.author, "A WordPress Commenter".as_bytes());
    assert_eq!(approved, b"1");
    let posts = db.export_posts(&ids).await.unwrap();
    assert_eq!(posts.len(), ids.len());
    assert!(
        posts
            .iter()
            .any(|post| post.id == 1 && post.status == "publish")
    );
    assert_eq!(db.export_posts(&[]).await.unwrap(), []);
}

/// The export's reads of rows the default install lacks: the thumbnails
/// the Theme Test Data's posts store, and a comment's meta.
#[tokio::test]
async fn export_reads_thumbnails_and_meta() {
    let ttd = named("wordpress_ttd").await;
    let ids = ttd
        .export_ids(&["post", "page"], None, None, None, None, None)
        .await
        .unwrap();
    let thumbnails = ttd.export_thumbnail_ids(&ids).await.unwrap();
    assert!(
        !thumbnails.is_empty() && !thumbnails.contains(&0),
        "{thumbnails:?}"
    );
    let terms = named("wordpress_terms").await;
    assert_eq!(
        terms.object_meta(crate::Meta::Comment, 3).await.unwrap(),
        [
            (b"_wp_trash_meta_status".to_vec(), Some(b"1".to_vec())),
            (
                b"_wp_trash_meta_time".to_vec(),
                Some(b"1793145600".to_vec())
            ),
        ]
    );
}

/// Over TCP, a statement never waits behind the closing of another: a
/// connection prepares a busy page's without closing one, and closes them
/// once it is back in its pool. Of every pool, encrypted or not.
#[tokio::test]
async fn no_statement_waits_behind_a_closed_one() {
    use crate::dialect::{Access, Dialect, MySql};
    use sqlx::Connection;
    let secure = Database {
        ssl_mode: hyscribe_config::SslMode::Required,
        ..fixture_config()
    };
    for (config, access) in [
        (fixture_config(), Access::Account),
        (fixture_config(), Access::Write),
        (secure, Access::Read),
    ] {
        let pool = MySql::connect(&config, access).await.unwrap();
        for uses in 0..3 {
            let started = std::time::Instant::now();
            for statement in 0..300 {
                let sql = format!("SELECT {uses} + {statement}");
                let query = sqlx::query(sqlx::AssertSqlSafe(sql));
                query.execute(&pool).await.unwrap();
            }
            // Behind 300 closed ones it takes over 12 seconds.
            let took = started.elapsed();
            assert!(took < std::time::Duration::from_secs(6), "{took:?}");
        }
        let conn = pool.acquire().await.unwrap();
        let kept = conn.cached_statements_size();
        assert!(kept <= 257, "{kept}");
        drop(conn);
        // At the limit a connection keeps its statements, over it none.
        let limit = 256;
        for (more, left) in [(0, limit), (1, 0)] {
            let mut conn = pool.acquire().await.unwrap();
            let id = connection_id(&mut conn).await;
            conn.clear_cached_statements().await.unwrap();
            for statement in 0..limit + more {
                let sql = format!("SELECT {statement} + 0.5");
                let query = sqlx::query(sqlx::AssertSqlSafe(sql));
                query.execute(&mut *conn).await.unwrap();
            }
            assert_eq!(conn.cached_statements_size(), limit + more);
            drop(conn);
            let returned = async {
                loop {
                    let mut conn = pool.acquire().await.unwrap();
                    if connection_id(&mut conn).await == id {
                        break conn.cached_statements_size();
                    }
                }
            };
            let returned = tokio::time::timeout(std::time::Duration::from_secs(5), returned).await;
            assert_eq!(returned.unwrap(), left);
        }
    }
}

/// The server's ID of `conn`, asked without a prepared statement.
async fn connection_id(conn: &mut sqlx::MySqlConnection) -> u64 {
    let row = sqlx::Executor::fetch_one(conn, sqlx::raw_sql("SELECT CONNECTION_ID()"));
    sqlx::Row::get(&row.await.unwrap(), 0)
}

pub(crate) fn fixture_config() -> Database {
    hyscribe_testkit::fixture_database()
}

pub(crate) async fn fixture() -> Db {
    named(&fixture_config().name).await
}

/// The fixture database `name`.
async fn named(name: &str) -> Db {
    let config = Database {
        name: name.into(),
        ..fixture_config()
    };
    Db::connect(&config)
        .await
        .expect(hyscribe_testkit::NO_FIXTURE_DATABASE)
}

/// The time limit, in seconds, the server holds the statements of a
/// session of `pool` to; 0 for none.
async fn session_limit(pool: &sqlx::Pool<Backend>) -> f64 {
    let sql = match hyscribe_testkit::mysql() {
        true => "SELECT @@SESSION.max_execution_time / 1000e0",
        false => "SELECT @@SESSION.max_statement_time",
    };
    sqlx::query_scalar(sql).fetch_one(pool).await.unwrap()
}

/// A read with no end: four copies of a thousand rows joined, 10^12 rows
/// counted.
fn endless() -> Sql {
    Sql::new(
        "WITH d (n) AS (SELECT 0 UNION ALL SELECT 1 UNION ALL SELECT 2 UNION ALL SELECT 3 \
         UNION ALL SELECT 4 UNION ALL SELECT 5 UNION ALL SELECT 6 UNION ALL SELECT 7 \
         UNION ALL SELECT 8 UNION ALL SELECT 9), \
         t (n) AS (SELECT a.n FROM d a, d b, d c) \
         SELECT COUNT(*) AS found FROM t a, t b, t c, t e",
    )
}

/// A read of a request's pool is stopped by the server at the limit it was
/// given, fails as a database error does, and leaves its connection, the
/// pool's only one, answering the next read; the limit stays the pool's
/// after an extension's statement with a shorter one of its own. The
/// unlimited reads have none, and their pool opens no connection before a
/// read needs it.
#[tokio::test]
async fn request_reads_stop_at_their_time() {
    let limit = std::time::Duration::from_millis(200);
    let db = Db::connect_timed(&fixture_config(), limit, 1)
        .await
        .unwrap();
    assert_eq!(db.time_limit(), Some(limit));
    assert_eq!(db.pool.options().get_max_connections(), 1);
    assert_eq!(db.long.size(), 0, "the long reads' pool connects when used");
    let guard = std::time::Duration::from_secs(120);
    let cut = tokio::time::timeout(guard, db.all(endless())).await;
    let cut = cut.expect("the server's limit stops the read");
    let message = cut.unwrap_err().to_string();
    assert!(
        message.contains("max_statement_time") || message.contains("execution time"),
        "{message}"
    );
    let name = Some(b"HyScribe Default Install".to_vec());
    assert_eq!(db.option("blogname").await.unwrap(), name);
    assert_eq!(session_limit(&db.pool).await, 0.2);
    let bounds = hyscribe_sqlcheck::Bounds {
        time: std::time::Duration::from_millis(50),
        rows: 10,
        bytes: 1 << 20,
    };
    let one = crate::statement::Parts {
        sql: "SELECT 1",
        typed: None,
        params: &[],
        checked: None,
        by: None,
    };
    db.unchecked(one, bounds).await.unwrap();
    assert_eq!(session_limit(&db.pool).await, 0.2);
    let many = vec![Sql::new("SELECT 1 AS found")];
    db.timed(many, bounds.time).await.unwrap();
    assert_eq!(session_limit(&db.pool).await, 0.2);
    let long = db.unlimited();
    assert_eq!(long.time_limit(), None);
    assert_eq!(long.pool.options().get_max_connections(), 2);
    assert_eq!(session_limit(&long.pool).await, 0.0);
    assert_eq!(long.option("blogname").await.unwrap(), name);
    // A plain read pool has no limit, and is its own unlimited pool.
    let plain = fixture().await;
    assert_eq!(plain.time_limit(), None);
    assert_eq!(plain.unlimited().time_limit(), None);
    assert_eq!(session_limit(&plain.pool).await, 0.0);
    assert_eq!(plain.pool.options().get_max_connections(), 8);
}

#[test]
fn the_prefix_goes_into_sql() {
    assert_eq!(
        Prefix::default().sql("SELECT * FROM {prefix}posts").0,
        "SELECT * FROM wp_posts"
    );
}

#[tokio::test]
async fn reads_the_default_install() {
    let db = fixture().await;
    // Another post's slug, in any case, as `wp_unique_post_slug()` checks it.
    assert!(db.post_name_taken("Hello-World", 2).await.unwrap());
    assert!(!db.post_name_taken("hello-world", 1).await.unwrap());
    // Its type's own, or its siblings' in a hierarchical type.
    let taken = |name, post, parent| db.post_slug_taken(name, post, parent);
    assert!(taken("hello-world", (2, "post"), None).await.unwrap());
    assert!(!taken("hello-world", (1, "post"), None).await.unwrap());
    assert!(!taken("hello-world", (2, "page"), None).await.unwrap());
    assert!(taken("sample-page", (1, "page"), Some(0)).await.unwrap());
    assert!(!taken("sample-page", (1, "page"), Some(1)).await.unwrap());
    let entries = db.post_meta_entries(2).await.unwrap();
    assert!(
        entries
            .iter()
            .any(|(_, key, value)| { key == b"_wp_page_template" && value == b"default" })
    );
    // Every key of the fixture is a protected one.
    assert_eq!(db.post_meta_keys().await.unwrap(), Vec::<Vec<u8>>::new());
    assert_eq!(
        db.post_pings(1).await.unwrap(),
        Some((Vec::new(), Vec::new()))
    );
    assert_eq!(db.post_pings(99_999).await.unwrap(), None);
    let options = db.autoload_options().await.unwrap();
    assert!(
        options
            .iter()
            .any(|(name, value)| name == "blogname" && value == b"HyScribe Default Install")
    );
    assert!(
        options
            .iter()
            .any(|(name, value)| name == "template" && value == b"twentytwentyfive")
    );
    // Autoloaded serialized values come back byte for byte; the role
    // definitions are read by name.
    assert!(options["sidebars_widgets"].starts_with(b"a:"));
    assert!(!options.contains_key("wp_user_roles"));
    let roles = db.option("wp_user_roles").await.unwrap().unwrap();
    assert!(roles.starts_with(b"a:5:{s:13:\"administrator\""));
    let autoload = db.option_autoload("blogname").await.unwrap();
    assert_eq!(autoload.as_deref(), Some("on"));
    assert_eq!(db.option_autoload("no_such_option").await.unwrap(), None);
    let pair = db.option_pair("blogname", "no_such_option").await.unwrap();
    assert_eq!(pair.0.as_deref(), Some("on"));
    assert_eq!(pair.1, None);
    assert!(pair.2.is_some());
    let pair = db.option_pair("no_such_option", "blogname").await.unwrap();
    assert!(pair.0.is_none() && pair.2.is_none() && pair.1.is_some());

    let hello = db.post(1).await.unwrap().unwrap();
    assert_eq!(hello.title, b"Hello world!");
    assert_eq!(hello.name, b"hello-world");
    assert_eq!(
        (hello.status.as_str(), hello.post_type.as_str()),
        ("publish", "post")
    );
    assert_eq!(
        (
            hello.author,
            hello.parent,
            hello.menu_order,
            hello.comment_count
        ),
        (1, 0, 0, 1)
    );
    assert_eq!(hello.date.len(), "2026-10-27 08:08:04".len());
    assert_eq!(hello.date_gmt.len(), hello.date.len());
    assert!(hello.content.starts_with(b"<!-- wp:paragraph -->"));
    assert_eq!(hello.excerpt, b"");
    assert_eq!(hello.guid, b"http://default-install.test/?p=1");
    assert_eq!(db.post(999).await.unwrap(), None);

    let found = |terms: Vec<(String, Term)>| -> Vec<(String, Vec<u8>)> {
        terms
            .into_iter()
            .map(|(tax, term)| (tax, term.slug))
            .collect()
    };
    let uncategorized = vec![("category".to_string(), b"uncategorized".to_vec())];
    assert_eq!(
        found(db.find_terms(&[], &[1, 999]).await.unwrap()),
        uncategorized
    );
    assert_eq!(
        found(db.find_terms(&uncategorized, &[]).await.unwrap()),
        uncategorized
    );
    let tag = [("post_tag".to_string(), b"uncategorized".to_vec())];
    assert!(db.find_terms(&tag, &[]).await.unwrap().is_empty());
    // The terms with posts, as a taxonomy's sitemap pages them.
    let listed = db.terms_with_posts("category", 10, 0).await.unwrap();
    assert_eq!(listed.iter().map(|t| t.id).collect::<Vec<_>>(), [1]);
    assert!(
        db.terms_with_posts("category", 10, 1)
            .await
            .unwrap()
            .is_empty()
    );
    assert_eq!(db.count_terms_with_posts("category").await.unwrap(), 1);
    assert_eq!(db.count_terms_with_posts("post_tag").await.unwrap(), 0);
}

/// The time conditions over the fixture's post, written at 2026-10-27
/// 08:08:15, a Tuesday: week 43 counted from Sunday, 44 from Monday and 42
/// from Wednesday, as `reference/head/golden.sh` records them.
#[tokio::test]
async fn posts_match_time_conditions() {
    let db = fixture().await;
    let formatted = |format: &str, time: &str| TimeCondition::Formatted {
        format: format.into(),
        time: time.into(),
    };
    let week = |week, start_of_week| TimeCondition::Week {
        week,
        start_of_week,
    };
    for (condition, found) in [
        (TimeCondition::Hour(8), true),
        (TimeCondition::Hour(9), false),
        (TimeCondition::Minute(8), true),
        (TimeCondition::Second(15), true),
        (TimeCondition::Second(16), false),
        (formatted("%H.%i", "8.080000"), true),
        (formatted("0.%i%s", "0.081500"), true),
        (formatted("%H.%i", "8.090000"), false),
        (week(43, 0), true),
        (week(44, 1), true),
        (week(43, 1), false),
        (week(42, 3), true),
        (week(43, 3), false),
    ] {
        let query = PostQuery {
            time: vec![condition.clone()],
            ..PostQuery::default()
        };
        assert_eq!(!titles(&db, query).await.is_empty(), found, "{condition:?}");
    }
}

/// The first post, of 2026-10-27 08:08:15, a Tuesday, by each condition of
/// a `date_query`, and by each clause of a `tax_query` on its category.
#[tokio::test]
async fn posts_match_grouped_clauses() {
    use Comparison::{AtLeast, AtMost, Equal, Less, More, NotEqual};
    let db = fixture().await;
    let test = |check| DateTest {
        column: DateColumn::Date,
        check,
    };
    let part = |unit, compare| test(DateCheck::Part(unit, compare));
    let one = |unit, number| part(unit, DateCompare::One(Equal, number));
    let post = PostQuery {
        post_types: vec!["post".into()],
        include: Some(vec![1]),
        limit: 10,
        ..PostQuery::default()
    };
    let dates = db.posts(&post).await.unwrap();
    assert_eq!(dates[0].date, "2026-10-27 08:08:15");
    let group = |any, tests: &[DateTest]| Group {
        any,
        clauses: tests.iter().cloned().map(Clause::One).collect(),
    };
    let moment = |compare, date: &str| test(DateCheck::Moment(compare, date.into()));
    let clock = |compare, time: &str| {
        test(DateCheck::Formatted {
            format: "%H.%i".into(),
            compare,
            time: time.into(),
        })
    };
    let hour = |compare| part(DateUnit::Hour, compare);
    for (test, found) in [
        (one(DateUnit::Year, 2026), true),
        (one(DateUnit::Year, 2025), false),
        (one(DateUnit::Month, 10), true),
        (one(DateUnit::Week(1), 44), true),
        (one(DateUnit::DayOfYear, 300), true),
        (one(DateUnit::Day, 27), true),
        (one(DateUnit::DayOfWeek, 3), true),
        (one(DateUnit::DayOfWeekIso, 2), true),
        (one(DateUnit::DayOfWeekIso, 3), false),
        (one(DateUnit::Minute, 8), true),
        (one(DateUnit::Second, 15), true),
        (hour(DateCompare::One(NotEqual, 8)), false),
        (hour(DateCompare::One(More, 7)), true),
        (hour(DateCompare::One(AtLeast, 9)), false),
        (hour(DateCompare::One(Less, 9)), true),
        (hour(DateCompare::One(AtMost, 7)), false),
        (hour(DateCompare::In(vec![7, 8], true)), true),
        (hour(DateCompare::In(vec![7, 8], false)), false),
        (hour(DateCompare::Between(7, 8, true)), true),
        (hour(DateCompare::Between(7, 8, false)), false),
        (moment(Equal, "2026-10-27 08:08:15"), true),
        (moment(More, "2026-10-27 08:08:15"), false),
        (clock(AtLeast, "8.080000"), true),
        (clock(More, "8.080000"), false),
    ] {
        for column in [
            DateColumn::Date,
            DateColumn::DateGmt,
            DateColumn::Modified,
            DateColumn::ModifiedGmt,
        ] {
            let dates = group(
                false,
                &[DateTest {
                    column,
                    ..test.clone()
                }],
            );
            let query = PostQuery {
                dates: Some(dates),
                ..post.clone()
            };
            let ours = !db.posts(&query).await.unwrap().is_empty();
            assert_eq!(ours, found, "{column:?} {test:?}");
        }
    }
    let (yes, no) = (one(DateUnit::Hour, 8), one(DateUnit::Hour, 9));
    for (any, found) in [(true, true), (false, false)] {
        let mut dates = group(any, std::slice::from_ref(&no));
        let inner = group(false, std::slice::from_ref(&yes));
        dates.clauses.push(Clause::Group(inner));
        let query = PostQuery {
            dates: Some(dates),
            ..post.clone()
        };
        assert_eq!(!db.posts(&query).await.unwrap().is_empty(), found);
    }
    let exists = |taxonomy: &str, exists| TermTest::Exists(taxonomy.into(), exists);
    for (test, found) in [
        (TermTest::In(vec![1, 9]), true),
        (TermTest::In(Vec::new()), false),
        (TermTest::NotIn(vec![1]), false),
        (TermTest::NotIn(vec![9]), true),
        (TermTest::All(vec![1]), true),
        (TermTest::All(vec![1, 9]), false),
        (exists("category", true), true),
        (exists("category", false), false),
        (exists("post_tag", true), false),
        (exists("post_tag", false), true),
    ] {
        let query = PostQuery {
            tax: Some(Group {
                any: false,
                clauses: vec![Clause::One(test.clone())],
            }),
            ..post.clone()
        };
        let ours = !db.posts(&query).await.unwrap().is_empty();
        assert_eq!(ours, found, "{test:?}");
    }
    let terms = async |taxonomy: &str, taxonomy_ids: &[u64], limit| {
        let query = TermQuery {
            taxonomy: taxonomy.into(),
            taxonomy_ids: taxonomy_ids.to_vec(),
            limit,
            ..TermQuery::default()
        };
        db.term_ids(&query).await.unwrap()
    };
    assert_eq!(terms("category", &[], None).await, [(1, 1)]);
    assert_eq!(terms("category", &[1], Some(1)).await, [(1, 1)]);
    assert_eq!(terms("category", &[1], Some(0)).await, []);
    assert_eq!(terms("category", &[2], None).await, []);
    assert_eq!(terms("post_tag", &[1], None).await, []);
}

/// Titles of the posts `query` (with defaults for the rest) selects.
async fn titles(db: &Db, query: PostQuery) -> Vec<String> {
    let query = PostQuery {
        post_types: if query.post_types.is_empty() {
            vec!["post".into()]
        } else {
            query.post_types
        },
        limit: if query.limit == 0 { 10 } else { query.limit },
        ..query
    };
    db.posts(&query)
        .await
        .unwrap()
        .into_iter()
        .map(|p| String::from_utf8(p.title).unwrap())
        .collect()
}

#[tokio::test]
async fn post_lists() {
    let db = fixture().await;
    let all = || PostQuery::default();
    assert_eq!(titles(&db, all()).await, ["Hello world!"]);
    // The privacy policy page is a draft.
    assert_eq!(
        titles(
            &db,
            PostQuery {
                post_types: vec!["page".into()],
                ..all()
            }
        )
        .await,
        ["Sample Page"]
    );
    assert!(
        titles(&db, PostQuery { offset: 1, ..all() })
            .await
            .is_empty()
    );

    let both = || PostQuery {
        post_types: vec!["post".into(), "page".into()],
        ..all()
    };
    let search = |terms: &[&str]| PostQuery {
        search: terms.iter().map(|t| t.to_string()).collect(),
        order: vec![(OrderBy::Relevance, false), (OrderBy::Date, false)],
        ..both()
    };
    assert_eq!(titles(&db, search(&["hello"])).await, ["Hello world!"]);
    // An exact search matches whole titles only, case aside.
    let exact = |term: &str| PostQuery {
        exact: true,
        ..search(&[term])
    };
    assert!(titles(&db, exact("hello")).await.is_empty());
    assert_eq!(titles(&db, exact("hello WORLD!")).await, ["Hello world!"]);
    // Case-insensitive, in content too, and title matches first; the two
    // posts of one date tie, which each engine breaks its own way.
    let tied = [
        ["Hello world!", "Sample Page"],
        ["Sample Page", "Hello world!"],
    ];
    assert_eq!(
        titles(&db, search(&["WORDPRESS"])).await,
        tied[usize::from(hyscribe_testkit::mysql())]
    );
    assert_eq!(
        titles(&db, search(&["sample", "page"])).await,
        ["Sample Page"]
    );
    assert!(titles(&db, search(&["nothingmatches"])).await.is_empty());
    // A term after `-` excludes.
    assert!(titles(&db, search(&["hello", "-world"])).await.is_empty());
    assert_eq!(titles(&db, search(&["-world"])).await, ["Sample Page"]);
    assert_eq!(
        titles(
            &db,
            PostQuery {
                exclude: vec![1],
                ..both()
            }
        )
        .await,
        ["Sample Page"]
    );
    assert_eq!(
        titles(
            &db,
            PostQuery {
                include: Some(vec![2]),
                ..both()
            }
        )
        .await,
        ["Sample Page"]
    );
    assert!(
        titles(
            &db,
            PostQuery {
                include: Some(Vec::new()),
                ..both()
            }
        )
        .await
        .is_empty()
    );
    // Every page's posts, however many a page lists.
    let one = PostQuery { limit: 1, ..both() };
    assert_eq!(db.count_posts(&one).await.unwrap(), 2);
    let none = search(&["nothingmatches"]);
    assert_eq!(db.count_posts(&none).await.unwrap(), 0);
    // No types: any type.
    let any = db
        .posts(&PostQuery {
            include: Some(vec![1, 2]),
            limit: 10,
            ..PostQuery::default()
        })
        .await
        .unwrap();
    assert_eq!(any.len(), 2);
    // Wildcards are searched for literally.
    assert!(titles(&db, search(&["%"])).await.is_empty());
    assert!(titles(&db, search(&["_ello"])).await.is_empty());

    assert_eq!(
        titles(
            &db,
            PostQuery {
                terms: vec![TermFilter {
                    taxonomy: "category".into(),
                    terms: vec![1],
                    exclude: false,
                }],
                ..all()
            }
        )
        .await,
        ["Hello world!"]
    );
    assert!(
        titles(
            &db,
            PostQuery {
                terms: vec![TermFilter {
                    taxonomy: "category".into(),
                    terms: vec![999],
                    exclude: false,
                }],
                ..all()
            }
        )
        .await
        .is_empty()
    );

    let hello = db.post(1).await.unwrap().unwrap();
    let part =
        |range: std::ops::Range<usize>| hello.date.get(range).unwrap().parse::<u64>().unwrap();
    let (year, month, day) = (part(0..4), part(5..7), part(8..10));
    let dated = |year, month, day| PostQuery {
        year,
        month,
        day,
        ..all()
    };
    assert_eq!(
        titles(&db, dated(Some(year), Some(month), Some(day))).await,
        ["Hello world!"]
    );
    assert_eq!(
        titles(&db, dated(Some(year), None, None)).await,
        ["Hello world!"]
    );
    assert!(titles(&db, dated(Some(1999), None, None)).await.is_empty());
    assert!(
        titles(&db, dated(Some(year), Some(month % 12 + 1), None))
            .await
            .is_empty()
    );
    assert!(
        titles(&db, dated(Some(year), Some(month), Some(day % 28 + 1)))
            .await
            .is_empty()
    );
}

#[test]
fn like_patterns_escape_wildcards() {
    assert_eq!(like("a%b_c\\d"), "%a\\%b\\_c\\\\d%");
}

#[tokio::test]
async fn connections_are_read_only() {
    let db = fixture().await;
    let err =
        sqlx::query("UPDATE wp_options SET option_value = 'x' WHERE option_name = 'blogname'")
            .execute(&db.pool)
            .await
            .unwrap_err();
    assert!(err.to_string().contains("READ ONLY"), "{err}");
}

/// A socket `DB_HOST` connects through the socket, whatever the port: the
/// fixture's MariaDB exposes it on a bind mount.
#[cfg(unix)]
#[tokio::test]
async fn connects_through_a_socket() {
    let config = Database {
        host: "localhost".into(),
        port: 1,
        socket: Some(hyscribe_testkit::fixture_socket()),
        ..fixture_config()
    };
    let db = Db::connect(&config).await.unwrap();
    assert_eq!(
        db.option("blogname").await.unwrap().unwrap(),
        b"HyScribe Default Install"
    );
}

#[tokio::test]
async fn terms_are_searched_paged_and_counted() {
    let db = Db::connect(&fixture_config()).await.unwrap();
    assert_eq!(db.count_terms("category", None).await.unwrap(), 1);
    assert_eq!(db.count_terms("category", Some("CAT")).await.unwrap(), 1);
    assert_eq!(db.count_terms("category", Some("%")).await.unwrap(), 0);
    let query = |search: &str, offset| TermQuery {
        taxonomy: "category".into(),
        search: Some(search.into()),
        order: Some((TermOrder::Name, false)),
        limit: Some(1),
        offset,
        ..TermQuery::default()
    };
    let found = db.term_query(&query("uncat", 0)).await.unwrap();
    assert_eq!(found.iter().map(|term| term.id).collect::<Vec<_>>(), [1]);
    assert!(db.term_query(&query("uncat", 1)).await.unwrap().is_empty());
    // `name__like` finds a name, never a slug alone.
    for (name, found) in [("GORIZ", 1), ("ed", 1), ("%", 0), ("uncategorized-x", 0)] {
        let named = TermQuery {
            search: None,
            name_like: Some(name.into()),
            ..query("", 0)
        };
        assert_eq!(db.term_query(&named).await.unwrap().len(), found, "{name}");
    }
}

#[tokio::test]
async fn any_comment_is_read() {
    let db = Db::connect(&fixture_config()).await.unwrap();
    assert_eq!(db.any_comment(1).await.unwrap().map(|c| c.id), Some(1));
    assert!(db.any_comment(999).await.unwrap().is_none());
    // Held comments are in the Theme Test Data.
    let ttd = named("wordpress_ttd").await;
    assert_eq!(
        ttd.held_comment(27).await.unwrap().map(|c| c.post_id),
        Some(1148)
    );
    assert!(ttd.held_comment(1).await.unwrap().is_none());
    assert_eq!(db.comment_approved(1).await.unwrap().as_deref(), Some("1"));
    assert_eq!(db.comment_approved(999).await.unwrap(), None);
    // The fixture has no changeset.
    assert_eq!(
        db.changeset("11111111-1111-4111-8111-111111111111")
            .await
            .unwrap(),
        None
    );
    assert!(db.has_comment_types(&["", "comment"]).await.unwrap());
    assert!(!db.has_comment_types(&["pingback"]).await.unwrap());
}

/// The fixture's read user may only select; the main user may write.
#[tokio::test]
async fn privileges_are_those_of_the_connected_user() {
    let read = Database {
        read_user: Some("wordpress_read".into()),
        read_password: hyscribe_config::Secret::new("reference-only"),
        ..fixture_config()
    };
    let db = Db::connect(&read).await.unwrap();
    assert_eq!(db.privileges().await.unwrap(), ["SELECT", "USAGE"]);
    let privileges = fixture().await.privileges().await.unwrap();
    assert!(privileges.contains(&"INSERT".to_string()), "{privileges:?}");
    assert!(privileges.contains(&"USAGE".to_string()), "{privileges:?}");
}

#[tokio::test]
async fn a_term_s_taxonomy_is_its_only_one() {
    let db = Db::connect(&fixture_config()).await.unwrap();
    assert_eq!(
        db.term_taxonomy(1).await.unwrap().as_deref(),
        Some("category")
    );
    assert_eq!(db.term_taxonomy(999_999).await.unwrap(), None);
}

/// A call of every query, each failing against tables that do not exist,
/// with every piece the dialect writes.
async fn every_query() -> Vec<DbError> {
    let mut config = fixture_config();
    config.prefix = Prefix::new("missing_").unwrap();
    let db = Db::connect(&config).await.unwrap();
    let dated = PostQuery {
        year: Some(2026),
        month: Some(1),
        day: Some(1),
        time: vec![
            TimeCondition::Hour(1),
            TimeCondition::Minute(1),
            TimeCondition::Second(1),
            TimeCondition::Formatted {
                format: "%H.%i%s".into(),
                time: "1.0101".into(),
            },
            TimeCondition::Week {
                week: 1,
                start_of_week: 3,
            },
        ],
        order: vec![
            (OrderBy::Random, true),
            (OrderBy::Seeded(1), true),
            (OrderBy::Included, true),
            (OrderBy::Parents, true),
            (OrderBy::Names, true),
        ],
        names: vec!["x".into()],
        ..PostQuery::default()
    };
    let slugs = TermQuery {
        slugs: vec![b"x".to_vec()],
        order: Some((TermOrder::Slugs, false)),
        limit: Some(1),
        ..TermQuery::default()
    };
    let include = TermQuery {
        include: vec![1],
        order: Some((TermOrder::Include, false)),
        ..TermQuery::default()
    };
    let comments = CommentQuery {
        order: vec![(hyscribe_model::CommentOrder::Include, false)],
        limit: Some(1),
        ..CommentQuery::default()
    };
    let users = UserQuery {
        order: (hyscribe_model::UserOrder::Include, false),
        ..UserQuery::default()
    };
    let nicenames = UserQuery {
        order: (hyscribe_model::UserOrder::Nicenames, false),
        limit: Some(1),
        ..UserQuery::default()
    };
    let searched = PostQuery {
        search: vec!["x".into()],
        limit: 1,
        ..PostQuery::default()
    };
    let mut errors = vec![
        db.option_pair("a", "b").await.unwrap_err(),
        db.option_autoload("a").await.unwrap_err(),
        db.posts(&dated).await.unwrap_err(),
        db.guess_post("x", &["post"], (Some(1), Some(1), Some(1)))
            .await
            .unwrap_err(),
        db.old_slug_post("x", "post", (None, None, None))
            .await
            .unwrap_err(),
        db.old_date_post("x", "post", (Some(1), None, None))
            .await
            .unwrap_err(),
        db.date_counts("post", Period::Month).await.unwrap_err(),
        db.date_counts("post", Period::Day).await.unwrap_err(),
        db.date_counts("post", Period::Week(0)).await.unwrap_err(),
        db.date_counts("post", Period::Week(1)).await.unwrap_err(),
        db.date_counts("post", Period::Week(3)).await.unwrap_err(),
        db.term_query(&slugs).await.unwrap_err(),
        db.term_query_count(&slugs).await.unwrap_err(),
        db.term_query(&include).await.unwrap_err(),
        db.term_ids(&slugs).await.unwrap_err(),
        db.comment_query(&comments).await.unwrap_err(),
        db.user_query(&users).await.unwrap_err(),
        db.user_query(&nicenames).await.unwrap_err(),
        db.has_posts(1, &[("post".into(), true)]).await.unwrap_err(),
        db.post_months("post", false).await.unwrap_err(),
    ];
    errors.extend([
        db.autoload_options().await.unwrap_err(),
        db.post(1).await.unwrap_err(),
        db.posts(&PostQuery {
            post_types: vec!["post".into()],
            limit: 1,
            ..PostQuery::default()
        })
        .await
        .unwrap_err(),
        db.find_terms(&[], &[1]).await.unwrap_err(),
        db.terms_with_posts("category", 1, 0).await.unwrap_err(),
        db.count_terms_with_posts("category").await.unwrap_err(),
        db.option("blogname").await.unwrap_err(),
        db.post_meta(1, "x").await.unwrap_err(),
        db.post_meta_all(1, "x").await.unwrap_err(),
        db.post_terms(1, "category").await.unwrap_err(),
        db.posts_meta(&[1]).await.unwrap_err(),
        db.objects_terms(&[1]).await.unwrap_err(),
        db.export_ids(&["post"], None, None, None, None, None)
            .await
            .unwrap_err(),
        db.export_ids(
            &["post", "page"],
            Some("publish"),
            Some(1),
            Some("2026-01-01"),
            Some("2026-03-01"),
            Some(2),
        )
        .await
        .unwrap_err(),
        db.export_attachment_ids(&[1]).await.unwrap_err(),
        db.category_taxonomy_id(1).await.unwrap_err(),
        db.terms_in_order(Ok(vec![1]), &["category"])
            .await
            .unwrap_err(),
        db.export_thumbnail_ids(&[1]).await.unwrap_err(),
        db.export_authors(&[1]).await.unwrap_err(),
        db.export_terms(&[]).await.unwrap_err(),
        db.export_terms(&["category"]).await.unwrap_err(),
        db.export_post_terms(1, &["category"]).await.unwrap_err(),
        db.export_authors(&[]).await.unwrap_err(),
        db.object_meta(crate::Meta::Term, 1).await.unwrap_err(),
        db.object_meta(crate::Meta::Comment, 1).await.unwrap_err(),
        db.export_comments(1).await.unwrap_err(),
        db.export_posts(&[1]).await.unwrap_err(),
        db.pending_comments_of(&[1]).await.unwrap_err(),
        db.term(1, "category").await.unwrap_err(),
        db.term_taxonomy(1).await.unwrap_err(),
        db.any_comment(1).await.unwrap_err(),
        db.held_comment(1).await.unwrap_err(),
        db.comment_approved(1).await.unwrap_err(),
        db.changeset("x").await.unwrap_err(),
        db.has_comment_types(&["comment"]).await.unwrap_err(),
        db.count_terms("category", None).await.unwrap_err(),
        db.user(1).await.unwrap_err(),
        db.credentials(UserField::Login, b"admin")
            .await
            .unwrap_err(),
        db.user_meta(1, "use_ssl").await.unwrap_err(),
        db.list_users(&EVERYONE, &[], 1, 0).await.unwrap_err(),
        db.count_users(&EVERYONE).await.unwrap_err(),
        db.users_without_role("wp_capabilities", "administrator")
            .await
            .unwrap_err(),
        db.users_meta("wp_capabilities").await.unwrap_err(),
        db.attached_files(b"2026/11/a.jpg").await.unwrap_err(),
        db.post_authors("post").await.unwrap_err(),
        db.custom_headers("twentytwentyone").await.unwrap_err(),
        db.owns_content(1).await.unwrap_err(),
        db.posts_of_type("page").await.unwrap_err(),
        db.theme_posts("wp_template", "twentytwentyfive")
            .await
            .unwrap_err(),
        db.latest_revision(1).await.unwrap_err(),
        db.user_post_counts(&[1], true, 1).await.unwrap_err(),
        db.comments(1).await.unwrap_err(),
        db.older_comments(1, "").await.unwrap_err(),
        db.held_comments(1, b"e", None).await.unwrap_err(),
        db.user_held_comments(1, 1).await.unwrap_err(),
        db.comment(1).await.unwrap_err(),
        db.adjacent_post(&Post::default(), true, None, &[], &[])
            .await
            .unwrap_err(),
        db.feed_comments(None, 1).await.unwrap_err(),
        db.count_posts(&PostQuery {
            post_types: vec!["post".into()],
            ..PostQuery::default()
        })
        .await
        .unwrap_err(),
        db.main_posts(&PostQuery::default(), Some(&commented("missing_", true)))
            .await
            .unwrap_err(),
        db.main_posts_found(&searched, None).await.unwrap_err(),
        db.posts_found(&searched).await.unwrap_err(),
        db.last_comment_modified().await.unwrap_err(),
        db.comment_counts(1, 0).await.unwrap_err(),
        db.list_comments(&PENDING, NEWEST, 1, 0).await.unwrap_err(),
        db.count_comments(&PENDING).await.unwrap_err(),
        db.comment_meta(1, "_wp_trash_meta_status")
            .await
            .unwrap_err(),
        db.posts_by_status(&StatusQuery {
            status: "draft",
            author: Some(1),
            order: StatusOrder::DateAsc,
            limit: 1,
        })
        .await
        .unwrap_err(),
        db.last_post_modified(&[]).await.unwrap_err(),
        db.date_counts("post", Period::Year).await.unwrap_err(),
        db.recent_comments(1).await.unwrap_err(),
        db.cloud_terms("post_tag", 1).await.unwrap_err(),
        db.taxonomy_terms("category").await.unwrap_err(),
        db.term_query(&TermQuery::default()).await.unwrap_err(),
        db.object_terms(&TermQuery::default()).await.unwrap_err(),
        db.has_published_posts("post").await.unwrap_err(),
        db.multi_author().await.unwrap_err(),
        db.calendar_month("post", 2026, 10, 31).await.unwrap_err(),
        db.term_posts("category").await.unwrap_err(),
        db.archive_feed_comments(
            &PostQuery {
                post_types: vec!["post".into()],
                ..PostQuery::default()
            },
            1,
        )
        .await
        .unwrap_err(),
        db.status_counts("post", None).await.unwrap_err(),
        db.post_name_taken("hello-world", 2).await.unwrap_err(),
        db.post_slug_taken("hello-world", (2, "post"), None)
            .await
            .unwrap_err(),
        db.post_meta_entries(1).await.unwrap_err(),
        db.post_meta_keys().await.unwrap_err(),
        db.post_pings(1).await.unwrap_err(),
        db.own_posts("post", 1).await.unwrap_err(),
        db.sticky_count("post", &[1]).await.unwrap_err(),
        db.post_months("post", true).await.unwrap_err(),
        db.mime_types("attachment").await.unwrap_err(),
        db.pending_comments(1).await.unwrap_err(),
        db.users_with("wp_capabilities", &["administrator".into()])
            .await
            .unwrap_err(),
        db.comment_query(&CommentQuery::default())
            .await
            .unwrap_err(),
        db.count_comment_query(&CommentQuery::default())
            .await
            .unwrap_err(),
        db.user_query(&UserQuery::default()).await.unwrap_err(),
        db.count_user_query(&UserQuery::default())
            .await
            .unwrap_err(),
        db.user_registered(1).await.unwrap_err(),
        db.listed_users(&UserQuery::default(), true, SECOND)
            .await
            .unwrap_err(),
    ]);
    errors
}

#[tokio::test]
async fn errors_are_reported() {
    for err in every_query().await {
        assert!(
            [
                "missing_options",
                "missing_posts",
                "missing_terms",
                "missing_term_taxonomy",
                "missing_term_relationships",
                "missing_postmeta",
                "missing_users",
                "missing_usermeta",
                "missing_comments",
                "missing_commentmeta",
                "missing_termmeta"
            ]
            .iter()
            .any(|table| err.to_string().contains(table)),
            "{err}"
        );
    }

    let mut config = fixture_config();
    config.password = Secret::new("hunter2-wrong");
    let err = Db::connect(&config).await.unwrap_err();
    let message = err.to_string();
    assert!(message.contains("Access denied"), "{message}");
    assert!(!message.contains("hunter2"));
    let err: Box<dyn std::error::Error> = Box::new(err);
    assert!(err.source().is_none());
}

/// The server's version and the connection's collation; an error once the
/// connections are closed.
#[tokio::test]
async fn the_server_names_itself() {
    let db = fixture().await;
    let (version, collation) = db.server().await.unwrap();
    assert_eq!(
        version.contains("MariaDB"),
        !hyscribe_testkit::mysql(),
        "{version}"
    );
    assert!(collation.starts_with("utf8mb4_"), "{collation}");
    db.pool.close().await;
    assert!(db.server().await.is_err());
}

#[tokio::test]
async fn a_row_without_the_columns_fails_to_decode() {
    let db = fixture().await;
    let row = sqlx::query("SELECT 1 AS other")
        .fetch_one(&db.pool)
        .await
        .unwrap();
    let row = Record::of(&row);
    assert!(post(&row).is_err());
    assert!(date_count(&row).is_err());
    assert!(term_id(&row).is_err());
    assert!(object_term(&row).is_err());
    assert!(multiple_authors(std::slice::from_ref(&row)).is_err());
    assert!(term_id_pair(&row).is_err());
    assert!(thumbnail_ids(std::slice::from_ref(&row)).is_err());
    assert!(taxonomy_terms(std::slice::from_ref(&row)).is_err());
    let undecoded = Err(DbError("undecoded".into()));
    assert!(db.terms_in_order(undecoded, &[]).await.is_err());
    assert!(people::comment_row(&row).is_err());
    let missing = exact_meta(std::slice::from_ref(&row), "_ext_key").unwrap_err();
    assert!(missing.to_string().contains("meta_key"), "{missing}");
    let mut c = Columns::new(&row);
    let _ = (c.text("option_name"), c.bytes("option_value"));
    assert!(c.finish(()).is_err());
    let rows = sqlx::query("SELECT 1 AS post_author UNION ALL SELECT 2")
        .fetch_all(&db.pool)
        .await
        .unwrap();
    assert!(multiple_authors(&Record::all(&rows)).unwrap());
}

/// `DB_SSL_MODE` as MySQL's client takes it: TLS when offered or required
/// without a check, and a certificate checked against `DB_SSL_CA` or, without
/// it, the public authorities, which never signed the fixture's.
#[tokio::test]
async fn tls_modes_check_the_server_as_asked() {
    let connect = async |ssl_mode, ca: Option<std::path::PathBuf>| {
        let config = Database {
            ssl_mode,
            ssl_ca: ca,
            ..fixture_config()
        };
        Db::connect(&config).await.map(drop)
    };
    let ca = Some(hyscribe_testkit::fixture_ca());
    assert!(connect(SslMode::Preferred, None).await.is_ok());
    assert!(connect(SslMode::Required, None).await.is_ok());
    assert!(connect(SslMode::VerifyCa, ca.clone()).await.is_ok());
    assert!(connect(SslMode::VerifyIdentity, ca).await.is_ok());
    assert!(connect(SslMode::VerifyCa, None).await.is_err());
    assert!(connect(SslMode::VerifyIdentity, None).await.is_err());
    let missing = Some(std::path::PathBuf::from("/nonexistent/ca.pem"));
    assert!(connect(SslMode::VerifyCa, missing).await.is_err());
}

/// A term of an object whose row has the object's columns but not the term's
/// is an error, not a term of nothing.
#[tokio::test]
async fn an_object_term_row_without_its_term_fails_to_decode() {
    let db = fixture().await;
    let row = sqlx::query("SELECT 'category' AS taxonomy, 1 AS term_taxonomy_id, 2 AS object_id")
        .fetch_one(&db.pool)
        .await
        .unwrap();
    let error = object_term(&Record::of(&row)).unwrap_err().to_string();
    assert!(error.contains("term_id"), "{error}");
}

/// Integers decode by the type and signedness the server reports, which
/// MariaDB and MySQL give differently, and one out of range is an error.
#[tokio::test]
async fn integers_decode_whatever_type_the_server_reports() {
    let db = fixture().await;
    let row = sqlx::query(
        "SELECT YEAR(MAX(post_date)) AS y, CAST(-1 AS SIGNED) AS minus, \
         CAST(18446744073709551615 AS UNSIGNED) AS max, SUM(ID) AS total, COUNT(*) AS n, \
         'x' AS word, NULL AS nothing FROM wp_posts",
    )
    .fetch_one(&db.pool)
    .await
    .unwrap();
    let row = Record::of(&row);
    assert_eq!(integer::<u32>(&row, "y").unwrap(), 2026);
    assert_eq!(integer::<i64>(&row, "minus").unwrap(), -1);
    let wrapped = integer::<u64>(&row, "minus").unwrap_err().to_string();
    assert!(wrapped.contains("\"minus\": -1 is not a u64"), "{wrapped}");
    assert_eq!(integer::<u64>(&row, "max").unwrap(), u64::MAX);
    assert!(integer::<i64>(&row, "max").is_err());
    assert_eq!(integer::<u64>(&row, "total").unwrap(), 6);
    assert_eq!(integer::<u8>(&row, 4).unwrap(), 3);
    assert!(integer::<u64>(&row, "word").is_err());
    assert!(integer::<u64>(&row, "nothing").is_err());
    assert!(integer::<u64>(&row, "absent").is_err());
}

/// `has_password`: only protected posts, or only posts without a password.
#[tokio::test]
async fn has_password_keeps_or_leaves_out_protected_posts() {
    let criteria = |has_password| {
        let query = PostQuery {
            has_password,
            ..PostQuery::default()
        };
        posts_sql(&query).text
    };
    assert!(criteria(Some(true)).contains(" AND post_password != ''"));
    assert!(criteria(Some(false)).contains(" AND post_password = ''"));
    assert!(!criteria(None).contains("post_password "));
    // The default install protects no post.
    let db = fixture().await;
    let with = |has_password| PostQuery {
        has_password: Some(has_password),
        ..PostQuery::default()
    };
    assert!(titles(&db, with(true)).await.is_empty());
    assert_eq!(titles(&db, with(false)).await, ["Hello world!"]);
}

#[test]
fn order_follows_the_query() {
    let text = |order| {
        posts_sql(&PostQuery {
            order,
            search: vec!["x".into()],
            ..PostQuery::default()
        })
    };
    assert!(
        text(vec![])
            .text
            .ends_with("ORDER BY post_date DESC LIMIT ? OFFSET ?")
    );
    assert!(text(vec![]).text.contains(" AND post_password = ''"));
    let logged_in = PostQuery {
        search: vec!["x".into()],
        logged_in: true,
        ..PostQuery::default()
    };
    assert!(!posts_sql(&logged_in).text.contains("post_password = ''"));
    // A user's search finds their own protected posts and those of the
    // types whose others' posts they may edit; a list without a search
    // leaves protected posts in.
    let protected = |search: Vec<String>| PostQuery {
        search,
        logged_in: true,
        protected: Some(hyscribe_model::ProtectedPosts {
            author: 7,
            types: vec!["post".into(), "page".into()],
        }),
        ..PostQuery::default()
    };
    let clause = " AND (post_password = '' OR post_author = ? OR post_type IN ('', ?, ?))";
    assert!(
        posts_sql(&protected(vec!["x".into()]))
            .text
            .contains(clause)
    );
    assert!(
        !posts_sql(&protected(Vec::new()))
            .text
            .contains("post_password = ''")
    );
    // A status of one type, and of one author.
    let typed = StatusFilter {
        status: "private".into(),
        author: Some(7),
        post_type: Some("page".into()),
    };
    let sql = posts_sql(&PostQuery {
        statuses: vec![typed.clone()],
        ..PostQuery::default()
    });
    assert!(
        sql.text.starts_with(
            &select_posts(
                " FROM {prefix}posts WHERE (post_type = ? AND post_author = ? AND post_status = ?) "
            )
            .text
        )
    );
    let adjacent = adjacent_sql(&Post::default(), true, None, &[], &[typed]);
    assert!(adjacent.text.contains(
        "AND p.post_type = ? AND (post_type = ? AND post_author = ? AND post_status = ?) ORDER BY"
    ));
    assert!(
        !posts_sql(&PostQuery::default())
            .text
            .contains("post_password = ''")
    );
    let pages = text(vec![(OrderBy::MenuOrder, true), (OrderBy::Title, true)]);
    assert!(
        pages
            .text
            .ends_with("ORDER BY menu_order ASC, post_title ASC LIMIT ? OFFSET ?")
    );
    // The three search columns, then the limit and offset.
    assert_eq!(pages.binds.len(), 5);
    let relevance = text(vec![(OrderBy::Relevance, false), (OrderBy::Date, true)]);
    assert!(
        relevance
            .text
            .ends_with("ORDER BY post_title LIKE ? DESC, post_date ASC LIMIT ? OFFSET ?")
    );
    assert_eq!(relevance.binds.len(), 6);
    let columns = [
        (OrderBy::Modified, "post_modified"),
        (OrderBy::Name, "post_name"),
        (OrderBy::Author, "post_author"),
        (OrderBy::Parent, "post_parent"),
        (OrderBy::Type, "post_type"),
        (OrderBy::Id, "ID"),
        (OrderBy::CommentCount, "comment_count"),
    ];
    for (column, name) in columns {
        assert_eq!(order_column(column), Some(name));
    }
    let lists = posts_sql(&PostQuery {
        include: Some(vec![5, 3]),
        parents: vec![2],
        order: vec![
            (OrderBy::Included, true),
            (OrderBy::Parents, false),
            (OrderBy::Random, true),
            (OrderBy::Seeded(7), false),
        ],
        ..PostQuery::default()
    });
    assert!(lists.text.ends_with(
        "ORDER BY FIELD(ID, ?, ?) ASC, FIELD(post_parent, ?) DESC, RAND() ASC, RAND(?) DESC LIMIT ? OFFSET ?"
    ));
    let ints: Vec<u64> = lists
        .binds
        .iter()
        .filter_map(|b| match b {
            Bind::Int(n) => Some(*n),
            _ => None,
        })
        .collect();
    // The WHERE parents and IDs (0 first), then the FIELD lists.
    assert_eq!(ints, [2, 0, 5, 3, 5, 3, 2, 7, 0, 0]);
    let empty = posts_sql(&PostQuery {
        order: vec![(OrderBy::Included, true), (OrderBy::Parents, true)],
        ..PostQuery::default()
    });
    assert!(empty.text.contains("ORDER BY post_date ASC LIMIT"));
}

/// `WP_Query`'s `RAND(n)` order of the published posts and pages, as
/// `reference/query-order/golden.sh` records it.
#[tokio::test]
async fn seeded_orders_match_php() {
    let db = fixture().await;
    let golden = include_str!("../tests/golden/rand.tsv");
    for line in golden.lines() {
        let (seed, ids) = line.split_once('\t').unwrap();
        let posts = db
            .posts(&PostQuery {
                post_types: vec!["post".into(), "page".into()],
                order: vec![(OrderBy::Seeded(seed.parse().unwrap()), false)],
                limit: 10,
                ..PostQuery::default()
            })
            .await
            .unwrap();
        let ours: Vec<String> = posts.iter().map(|p| p.id.to_string()).collect();
        assert_eq!(ours.join(","), ids, "seed {seed}");
    }
    assert_eq!(golden.lines().count(), 4);
}

#[tokio::test]
async fn author_parent_and_term_filters() {
    let db = fixture().await;
    let query = |query: PostQuery| PostQuery {
        post_types: vec!["post".into(), "page".into()],
        order: vec![(OrderBy::Title, true)],
        limit: 10,
        ..query
    };
    let filter = |taxonomy: &str, terms: &[u64], exclude| TermFilter {
        taxonomy: taxonomy.into(),
        terms: terms.to_vec(),
        exclude,
    };
    let cases = [
        (PostQuery::default(), &["Hello world!", "Sample Page"][..]),
        (
            PostQuery {
                authors: vec![1],
                ..PostQuery::default()
            },
            &["Hello world!", "Sample Page"],
        ),
        (
            PostQuery {
                authors: vec![2, 3],
                ..PostQuery::default()
            },
            &[],
        ),
        (
            PostQuery {
                parents: vec![0],
                ..PostQuery::default()
            },
            &["Hello world!", "Sample Page"],
        ),
        (
            PostQuery {
                parents: vec![1],
                ..PostQuery::default()
            },
            &[],
        ),
        (
            PostQuery {
                terms: vec![filter("category", &[1], false)],
                ..PostQuery::default()
            },
            &["Hello world!"],
        ),
        (
            PostQuery {
                terms: vec![filter("category", &[1], true)],
                ..PostQuery::default()
            },
            &["Sample Page"],
        ),
        // Term 1 is no tag: IN finds nothing, NOT IN leaves everything.
        (
            PostQuery {
                terms: vec![filter("post_tag", &[1], false)],
                ..PostQuery::default()
            },
            &[],
        ),
        (
            PostQuery {
                terms: vec![filter("post_tag", &[], true)],
                ..PostQuery::default()
            },
            &["Hello world!", "Sample Page"],
        ),
    ];
    for (case, expected) in cases {
        let posts = db.posts(&query(case.clone())).await.unwrap();
        let titles: Vec<_> = posts
            .iter()
            .map(|p| String::from_utf8_lossy(&p.title).into_owned())
            .collect();
        assert_eq!(titles, expected, "{case:?}");
    }
    let descending = db
        .posts(&PostQuery {
            order: vec![(OrderBy::Title, false)],
            ..query(PostQuery::default())
        })
        .await
        .unwrap();
    assert_eq!(descending[0].title, b"Sample Page");
}

#[tokio::test]
async fn options_meta_and_terms() {
    let db = fixture().await;
    assert_eq!(
        db.option("blogname").await.unwrap(),
        Some(b"HyScribe Default Install".to_vec())
    );
    assert_eq!(db.option("no_such_option").await.unwrap(), None);
    let admin = db.user(1).await.unwrap().unwrap();
    assert_eq!((admin.id, &admin.display_name[..]), (1, &b"admin"[..]));
    assert_eq!(
        (
            &admin.login[..],
            &admin.email[..],
            &admin.first_name[..],
            &admin.last_name[..]
        ),
        (
            &b"admin"[..],
            &b"admin@default-install.test"[..],
            &b""[..],
            &b""[..]
        )
    );
    assert_eq!(db.user(99).await.unwrap(), None);
    // Logins and emails match as the collation compares, case aside.
    let login = db
        .credentials(UserField::Login, b"ADMIN")
        .await
        .unwrap()
        .unwrap();
    assert_eq!((login.id, &login.login[..]), (1, &b"admin"[..]));
    assert!(login.pass.starts_with(b"$wp$2y$"));
    let email = db
        .credentials(UserField::Email, b"Admin@Default-Install.test")
        .await
        .unwrap();
    assert_eq!(email.as_ref(), Some(&login));
    assert_eq!(
        db.credentials(UserField::Login, b"nobody").await.unwrap(),
        None
    );
    assert_eq!(
        db.credentials(UserField::Email, b"admin").await.unwrap(),
        None
    );
    let caps = db
        .user_meta(1, &format!("{}capabilities", db.prefix()))
        .await
        .unwrap();
    assert_eq!(
        caps.as_deref(),
        Some(&b"a:1:{s:13:\"administrator\";b:1;}"[..])
    );
    assert_eq!(
        db.user_meta(1, "use_ssl").await.unwrap().as_deref(),
        Some(&b"0"[..])
    );
    assert_eq!(db.user_meta(1, "no_such_meta").await.unwrap(), None);
    let comments = db.comments(1).await.unwrap();
    assert_eq!(comments.len(), 1);
    assert_eq!(db.comment(1).await.unwrap().as_ref(), comments.first());
    assert_eq!(db.comment(99).await.unwrap(), None);
    assert_eq!(
        (comments[0].id, comments[0].parent, &comments[0].author[..]),
        (1, 0, &b"A WordPress Commenter"[..])
    );
    assert!(comments[0].content.starts_with(b"Hi, this is a comment."));
    assert!(db.comments(2).await.unwrap().is_empty());
    // The fixture's comment is from 2026-10-27 08:08:15.
    assert_eq!(
        db.older_comments(1, "2026-10-27 08:08:16").await.unwrap(),
        1
    );
    assert_eq!(
        db.older_comments(1, "2026-10-27 08:08:15").await.unwrap(),
        0
    );
    assert_eq!(
        db.older_comments(2, "2027-01-01 00:00:00").await.unwrap(),
        0
    );
    // Nothing is held in the default install.
    assert!(
        db.held_comments(1, b"wapuu@wordpress.example", None)
            .await
            .unwrap()
            .is_empty()
    );
    assert!(
        db.held_comments(1, b"x", Some(-1))
            .await
            .unwrap()
            .is_empty()
    );
    assert!(db.user_held_comments(1, 1).await.unwrap().is_empty());
    assert_eq!(
        db.post_meta(2, "_wp_page_template").await.unwrap(),
        Some(b"default".to_vec())
    );
    assert_eq!(db.post_meta(1, "_thumbnail_id").await.unwrap(), None);
    assert_eq!(
        db.post_meta_all(2, "_wp_page_template").await.unwrap(),
        [Some(b"default".to_vec())]
    );
    assert!(
        db.post_meta_all(1, "_thumbnail_id")
            .await
            .unwrap()
            .is_empty()
    );
    let terms = db.post_terms(1, "category").await.unwrap();
    assert_eq!(
        terms,
        [Term {
            id: 1,
            name: b"Uncategorized".to_vec(),
            slug: b"uncategorized".to_vec(),
            description: Vec::new(),
            parent: 0,
            count: 1,
        }]
    );
    assert!(db.post_terms(1, "post_tag").await.unwrap().is_empty());
    // A list's meta and terms at once, as `update_post_caches()` reads them.
    assert_eq!(
        db.posts_meta(&[1, 2, 3]).await.unwrap(),
        [
            (2, b"_wp_page_template".to_vec(), Some(b"default".to_vec())),
            (3, b"_wp_page_template".to_vec(), Some(b"default".to_vec())),
        ]
    );
    assert_eq!(
        db.objects_terms(&[1, 2]).await.unwrap(),
        [(1, "category".to_string(), terms[0].clone())]
    );
    assert!(db.posts_meta(&[]).await.unwrap().is_empty());
    assert!(db.objects_terms(&[]).await.unwrap().is_empty());
    assert!(db.pending_comments_of(&[]).await.unwrap().is_empty());
    assert!(db.pending_comments_of(&[1]).await.unwrap().is_empty());
    assert_eq!(
        db.term(1, "category").await.unwrap(),
        terms.into_iter().next()
    );
    assert_eq!(db.term(1, "post_tag").await.unwrap(), None);
}

#[tokio::test]
async fn adjacent_posts() {
    let db = fixture().await;
    let hello = db.post(1).await.unwrap().unwrap();
    let at = |date: &str, id, post_type: &str| Post {
        id,
        date: date.into(),
        post_type: post_type.into(),
        ..Post::default()
    };
    let title = |found: Option<Post>| found.map(|p| String::from_utf8(p.title).unwrap());
    let later = at("2099-01-01 00:00:00", 999, "post");
    let earlier = at("2000-01-01 00:00:00", 999, "post");
    assert_eq!(
        title(
            db.adjacent_post(&later, true, None, &[], &[])
                .await
                .unwrap()
        )
        .as_deref(),
        Some("Hello world!")
    );
    assert_eq!(
        title(
            db.adjacent_post(&later, false, None, &[], &[])
                .await
                .unwrap()
        ),
        None
    );
    assert_eq!(
        title(
            db.adjacent_post(&earlier, false, None, &[], &[])
                .await
                .unwrap()
        )
        .as_deref(),
        Some("Hello world!")
    );
    assert_eq!(
        title(
            db.adjacent_post(&earlier, true, None, &[], &[])
                .await
                .unwrap()
        ),
        None
    );
    // The same date breaks ties by ID.
    let same_date = |id| at(&hello.date, id, "post");
    assert!(
        db.adjacent_post(&same_date(2), true, None, &[], &[])
            .await
            .unwrap()
            .is_some()
    );
    assert!(
        db.adjacent_post(&same_date(1), true, None, &[], &[])
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        db.adjacent_post(&same_date(0), false, None, &[], &[])
            .await
            .unwrap()
            .is_some()
    );
    // Only the post's type, published, sharing a term when asked.
    assert_eq!(
        db.adjacent_post(
            &at("2099-01-01 00:00:00", 999, "page"),
            true,
            None,
            &[],
            &[]
        )
        .await
        .unwrap()
        .map(|p| p.id),
        Some(2)
    );
    let in_terms =
        |ids: &'static [u64]| db.adjacent_post(&later, true, Some(("category", ids)), &[], &[]);
    assert!(in_terms(&[1]).await.unwrap().is_some());
    assert!(in_terms(&[99]).await.unwrap().is_none());
    assert!(
        db.adjacent_post(&later, true, Some(("post_tag", &[1])), &[], &[])
            .await
            .unwrap()
            .is_none()
    );
    // A post in one of the excluded terms is passed over, in any taxonomy.
    let without = |ids: &'static [u64]| db.adjacent_post(&later, true, None, ids, &[]);
    assert!(without(&[1]).await.unwrap().is_none());
    assert!(without(&[99, 98]).await.unwrap().is_some());
    let excluded = adjacent_sql(&later, true, Some(("category", &[1])), &[2, 3], &[]);
    assert!(excluded.text.contains(
        "AND tt.term_id IN (?, ?) AND p.ID NOT IN ( SELECT tr.object_id FROM {prefix}term_relationships tr \
         LEFT JOIN {prefix}term_taxonomy tt ON (tr.term_taxonomy_id = tt.term_taxonomy_id) \
         WHERE tt.term_id IN (?, ?) ) AND post_status = 'publish'"
    ));
    assert_eq!(excluded.binds.len(), 9);
}

/// The terms fixture adds a post a day after the default install's.
#[tokio::test]
async fn date_counts_group_published_posts() {
    let count = |year, month, day, posts| DateCount {
        year,
        month,
        day,
        posts,
        week: 0,
    };
    let week = |week, day, posts| DateCount {
        week,
        ..count(2026, 10, day, posts)
    };
    let db = fixture().await;
    assert_eq!(
        db.date_counts("post", Period::Month).await.unwrap(),
        [count(2026, 10, 0, 1)]
    );
    let db = Db::connect(&Database {
        name: "wordpress_terms".into(),
        ..fixture_config()
    })
    .await
    .unwrap();
    assert_eq!(
        db.date_counts("post", Period::Year).await.unwrap(),
        [count(2026, 0, 0, 2)]
    );
    // October has the two posts; November follows it, before nothing.
    assert!(db.has_published_posts("post").await.unwrap());
    assert!(!db.has_published_posts("attachment").await.unwrap());
    assert!(!db.multi_author().await.unwrap());
    let october = db.calendar_month("post", 2026, 10, 31).await.unwrap();
    assert_eq!(
        (october.previous, october.next, &october.days[..]),
        (None, None, &[27, 28][..])
    );
    // The same month of another type has none of the posts' days or months.
    let other = db.calendar_month("attachment", 2026, 10, 31).await.unwrap();
    assert_eq!(
        (other.previous, other.next, other.days.len()),
        (None, None, 0)
    );
    let november = db.calendar_month("post", 2026, 11, 30).await.unwrap();
    assert_eq!((november.previous, november.next), (Some((2026, 10)), None));
    // A month past 12 makes MariaDB's dates the zero date, as get_calendar()'s
    // literals do in PHP: nothing before, the first post after. MySQL refuses
    // such a literal, so PHP finds no post either side.
    let thirteenth = db.calendar_month("post", 2026, 13, 31).await.unwrap();
    let after = [Some((2026, 10)), None][usize::from(hyscribe_testkit::mysql())];
    assert_eq!(
        (thirteenth.previous, thirteenth.next, thirteenth.days.len()),
        (None, after, 0)
    );
    let september = db.calendar_month("post", 2026, 9, 30).await.unwrap();
    assert_eq!(
        (september.next, september.days.is_empty()),
        (Some((2026, 10)), true)
    );
    // The tag `foo` has a post, `empty` none.
    let tags = db.cloud_terms("post_tag", 45).await.unwrap();
    assert_eq!(
        tags.iter()
            .map(|t| (&t.slug[..], t.count))
            .collect::<Vec<_>>(),
        [(&b"foo"[..], 1)]
    );
    assert!(db.cloud_terms("post_tag", 0).await.unwrap().is_empty());
    // Every tag by name, the empty one too, and the posts in them.
    let tags = db.taxonomy_terms("post_tag").await.unwrap();
    assert_eq!(
        tags.iter()
            .map(|t| (&t.slug[..], t.count))
            .collect::<Vec<_>>(),
        [(&b"empty"[..], 0), (&b"foo"[..], 1)]
    );
    assert_eq!(db.term_posts("post_tag").await.unwrap(), [(2, 1)]);
    assert_eq!(
        db.date_counts("post", Period::Day).await.unwrap(),
        [count(2026, 10, 28, 1), count(2026, 10, 27, 1)]
    );
    // Tuesday the 27th and Wednesday the 28th: weeks from Sunday (and
    // from 7, which MySQL numbers as Sunday's), from Monday, and from
    // Wednesday, which splits them.
    for start in [0, 7] {
        assert_eq!(
            db.date_counts("post", Period::Week(start)).await.unwrap(),
            [week(43, 28, 2)]
        );
    }
    assert_eq!(
        db.date_counts("post", Period::Week(1)).await.unwrap(),
        [week(44, 28, 2)]
    );
    assert_eq!(
        db.date_counts("post", Period::Week(3)).await.unwrap(),
        [week(43, 28, 1), week(42, 27, 1)]
    );
}

#[tokio::test]
async fn last_post_modified() {
    let db = fixture().await;
    assert_eq!(
        db.last_post_modified(&[]).await.unwrap().as_deref(),
        Some("2026-10-27 08:08:15")
    );
}

#[tokio::test]
async fn feed_comments() {
    let db = fixture().await;
    let ids =
        |comments: Vec<hyscribe_model::Comment>| comments.iter().map(|c| c.id).collect::<Vec<_>>();
    assert_eq!(ids(db.feed_comments(None, 10).await.unwrap()), [1]);
    assert_eq!(ids(db.feed_comments(Some(1), 10).await.unwrap()), [1]);
    assert!(db.feed_comments(Some(2), 10).await.unwrap().is_empty());
    assert!(db.feed_comments(None, 0).await.unwrap().is_empty());
    assert_eq!(ids(db.recent_comments(5).await.unwrap()), [1]);
    assert!(db.recent_comments(0).await.unwrap().is_empty());
    assert_eq!(
        db.last_comment_modified().await.unwrap().as_deref(),
        Some("2026-10-27 08:08:15")
    );
}

#[tokio::test]
async fn archive_feed_comments() {
    let db = fixture().await;
    let ids =
        |comments: Vec<hyscribe_model::Comment>| comments.iter().map(|c| c.id).collect::<Vec<_>>();
    let query = |search: &[&str], category: Option<u64>| PostQuery {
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
    assert_eq!(
        ids(db
            .archive_feed_comments(&query(&["hello"], None), 10)
            .await
            .unwrap()),
        [1]
    );
    assert_eq!(
        ids(db
            .archive_feed_comments(&query(&[], Some(1)), 10)
            .await
            .unwrap()),
        [1]
    );
    assert!(
        db.archive_feed_comments(&query(&["nothingmatches"], None), 10)
            .await
            .unwrap()
            .is_empty()
    );
    assert!(
        db.archive_feed_comments(&query(&[], Some(1)), 0)
            .await
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn sticky_posts_come_first_and_formats_filter() {
    let db = fixture().await;
    let titles = |posts: Vec<Post>| {
        posts
            .iter()
            .map(|p| String::from_utf8_lossy(&p.title).into_owned())
            .collect::<Vec<_>>()
    };
    let query = |query: PostQuery| PostQuery {
        post_types: vec!["post".into(), "page".into()],
        order: vec![(OrderBy::Title, true)],
        ..query
    };
    let cases = [
        (
            PostQuery {
                limit: 10,
                sticky: vec![2],
                ..PostQuery::default()
            },
            &["Sample Page", "Hello world!"][..],
        ),
        // Missing from the page, so fetched.
        (
            PostQuery {
                limit: 1,
                sticky: vec![2],
                ..PostQuery::default()
            },
            &["Sample Page", "Hello world!"],
        ),
        (
            PostQuery {
                limit: 1,
                sticky: vec![2],
                exclude: vec![2],
                ..PostQuery::default()
            },
            &["Hello world!"],
        ),
        (
            PostQuery {
                limit: 10,
                sticky: vec![999],
                ..PostQuery::default()
            },
            &["Hello world!", "Sample Page"],
        ),
        (
            PostQuery {
                limit: 10,
                formats: Some(FormatFilter {
                    standard: true,
                    slugs: vec![],
                }),
                ..PostQuery::default()
            },
            &["Hello world!", "Sample Page"],
        ),
        (
            PostQuery {
                limit: 10,
                formats: Some(FormatFilter {
                    standard: false,
                    slugs: vec!["post-format-aside".into()],
                }),
                ..PostQuery::default()
            },
            &[],
        ),
        (
            PostQuery {
                limit: 10,
                formats: Some(FormatFilter {
                    standard: true,
                    slugs: vec!["post-format-aside".into()],
                }),
                ..PostQuery::default()
            },
            &["Hello world!", "Sample Page"],
        ),
    ];
    for (case, expected) in cases {
        assert_eq!(
            titles(db.posts(&query(case.clone())).await.unwrap()),
            expected,
            "{case:?}"
        );
    }
    // A sticky page is not fetched for a list of posts.
    let posts_only = PostQuery {
        post_types: vec!["post".into()],
        limit: 10,
        sticky: vec![2],
        ..PostQuery::default()
    };
    assert_eq!(
        titles(db.posts(&posts_only).await.unwrap()),
        ["Hello world!"]
    );
    // Sticky posts do not count toward `found_posts`.
    let one = query(PostQuery {
        limit: 1,
        sticky: vec![2],
        ..PostQuery::default()
    });
    assert_eq!(db.count_posts(&one).await.unwrap(), 2);
}

/// An attachment by its name, whatever its status; a post of that name is
/// none.
#[tokio::test]
async fn attachments_by_name() {
    let db = named("wordpress_ttd").await;
    let found = db
        .newest_by_name("canola2", "attachment")
        .await
        .unwrap()
        .unwrap();
    assert_eq!((found.id, found.post_type.as_str()), (611, "attachment"));
    assert!(
        db.newest_by_name("hello-world", "attachment")
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        db.newest_by_name("no-such", "attachment")
            .await
            .unwrap()
            .is_none()
    );
    let post = db.newest_by_name("hello-world", "post").await.unwrap();
    assert_eq!(post.map(|p| p.id), Some(1));
}

#[tokio::test]
async fn posts_by_name_path_and_guess() {
    let db = fixture().await;
    let id = |post: Option<Post>| post.map(|p| p.id);
    assert_eq!(id(db.post_by_name("hello-world").await.unwrap()), Some(1));
    // A page is no post, and a name must match whole.
    assert_eq!(id(db.post_by_name("sample-page").await.unwrap()), None);
    assert_eq!(id(db.post_by_name("hello").await.unwrap()), None);
    // Pages of any status, the draft privacy policy among them.
    let names = [
        b"sample-page".to_vec(),
        b"privacy-policy".to_vec(),
        b"hello-world".to_vec(),
    ];
    let mut pages: Vec<_> = db
        .named_pages(&names)
        .await
        .unwrap()
        .iter()
        .map(|p| (p.id, p.status.clone()))
        .collect();
    pages.sort();
    assert_eq!(
        pages,
        [(2, "publish".to_string()), (3, "draft".to_string())]
    );
    assert!(db.named_pages(&[]).await.unwrap().is_empty());
    // Posts the same way, a page named like a post not among them.
    let posts: Vec<_> = db
        .named_posts(&names)
        .await
        .unwrap()
        .iter()
        .map(|p| (p.id, p.post_type.clone()))
        .collect();
    assert_eq!(posts, [(1, "post".to_string())]);
    assert!(db.named_posts(&[]).await.unwrap().is_empty());
    // Any type by name: the pages are its candidates as `named_pages` has them.
    let by_type = |kind: &'static str| {
        let (db, names) = (db.clone(), names.clone());
        async move {
            let found = db.named_of(&names, kind).await.unwrap();
            found.iter().map(|p| p.id).collect::<Vec<_>>()
        }
    };
    assert_eq!(by_type("post").await, [1]);
    assert_eq!(by_type("page").await, [2, 3]);
    assert!(by_type("nothing").await.is_empty());
    // The highest post ID, which the random sample draws below.
    assert!(db.max_post_id().await.unwrap() >= 3);
    let guess = |name, types: &'static [&'static str], year| {
        let db = db.clone();
        async move {
            id(db
                .guess_post(name, types, (year, None, None))
                .await
                .unwrap())
        }
    };
    assert_eq!(guess("hel", &["post", "page"], None).await, Some(1));
    assert_eq!(guess("sam", &["post", "page"], None).await, Some(2));
    assert_eq!(guess("sam", &["post"], None).await, None);
    assert_eq!(guess("hel", &["post"], Some(2026)).await, Some(1));
    assert_eq!(guess("hel", &["post"], Some(1999)).await, None);
    // Drafts are not guessed, and `%` is no wildcard.
    assert_eq!(guess("privacy", &["page"], None).await, None);
    assert_eq!(guess("%", &["post", "page"], None).await, None);
    let date = db
        .guess_post("hel", &["post"], (Some(2026), Some(10), Some(27)))
        .await
        .unwrap();
    assert_eq!(id(date), Some(1));
    let date = db
        .guess_post("hel", &["post"], (None, Some(10), Some(28)))
        .await
        .unwrap();
    assert_eq!(id(date), None);
}

/// `author__not_in`: the default install's posts are all by user 1.
#[tokio::test]
async fn excluded_authors_leave_their_posts_out() {
    let db = fixture().await;
    let query = |excluded_authors: Vec<u64>| PostQuery {
        post_types: vec!["post".into(), "page".into()],
        excluded_authors,
        limit: 10,
        ..PostQuery::default()
    };
    assert!(db.posts(&query(vec![1])).await.unwrap().is_empty());
    assert_eq!(db.posts(&query(vec![2, 3])).await.unwrap().len(), 2);
}

/// Every order and clause of a term query is valid SQL; the one category
/// comes back.
#[tokio::test]
async fn term_queries_order_by_any_column() {
    let db = fixture().await;
    for order in [
        TermOrder::TermId,
        TermOrder::Name,
        TermOrder::Slug,
        TermOrder::TermGroup,
        TermOrder::Count,
        TermOrder::Parent,
        TermOrder::Taxonomy,
        TermOrder::TermTaxonomyId,
        TermOrder::Description,
        TermOrder::Include,
    ] {
        let query = TermQuery {
            taxonomy: "category".into(),
            include: vec![1, 2],
            parent: Some(0),
            nonempty: true,
            order: Some((order, order == TermOrder::Name)),
            limit: Some(5),
            ..TermQuery::default()
        };
        let terms = db.term_query(&query).await.unwrap();
        assert_eq!(
            terms.iter().map(|t| t.id).collect::<Vec<_>>(),
            [1],
            "{order:?}"
        );
    }
}

/// The REST API's term queries: excluded terms, slugs in their order, the
/// terms of a post, and their count.
#[tokio::test]
async fn term_queries_take_the_rest_arguments() {
    let db = fixture().await;
    let ids = |terms: Vec<Term>| terms.iter().map(|t| t.id).collect::<Vec<_>>();
    let query = TermQuery {
        taxonomy: "category".into(),
        slugs: vec![b"x".to_vec(), b"uncategorized".to_vec()],
        objects: vec![1],
        order: Some((TermOrder::Slugs, true)),
        ..TermQuery::default()
    };
    assert_eq!(ids(db.term_query(&query).await.unwrap()), [1]);
    assert_eq!(db.term_query_count(&query).await.unwrap(), 1);
    let excluded = TermQuery {
        exclude: vec![1],
        ..query.clone()
    };
    assert_eq!(
        ids(db.term_query(&excluded).await.unwrap()),
        Vec::<u64>::new()
    );
    assert_eq!(db.term_query_count(&excluded).await.unwrap(), 0);
    let elsewhere = TermQuery {
        objects: vec![2],
        ..query
    };
    assert_eq!(db.term_query_count(&elsewhere).await.unwrap(), 0);
}

/// The terms of objects come a row for each object, with the taxonomy of
/// each and its ID there, in the order asked.
#[tokio::test]
async fn the_terms_of_objects_name_their_objects() {
    let db = named("wordpress_ttd").await;
    let query = |taxonomies: &[&str], order| TermQuery {
        taxonomy: taxonomies[0].into(),
        taxonomies: taxonomies[1..]
            .iter()
            .map(|name| name.to_string())
            .collect(),
        objects: vec![1, 1016, 1011],
        order,
        ..TermQuery::default()
    };
    let both = query(&["category", "post_tag"], Some((TermOrder::TermId, true)));
    let rows = db.object_terms(&both).await.unwrap();
    let ids: Vec<u64> = rows.iter().map(|row| row.term.id).collect();
    assert!(ids.is_sorted_by(|a, b| a >= b), "{ids:?}");
    assert_eq!(rows.len() as u64, db.term_query_count(&both).await.unwrap());
    let mut objects: Vec<u64> = rows.iter().map(|row| row.object).collect();
    objects.sort_unstable();
    objects.dedup();
    assert!(objects.len() > 1, "{objects:?}");
    for taxonomy in ["category", "post_tag"] {
        let mut alone = db.object_terms(&query(&[taxonomy], None)).await.unwrap();
        assert!(!alone.is_empty(), "{taxonomy}");
        let mut among: Vec<_> = rows.iter().filter(|row| row.taxonomy == taxonomy).collect();
        among.sort_by_key(|row| (row.taxonomy_id, row.object));
        alone.sort_by_key(|row| (row.taxonomy_id, row.object));
        assert_eq!(alone.iter().collect::<Vec<_>>(), among);
    }
}

/// A term query by `name` finds the terms named so, as the column collates:
/// whatever the case, and only in the taxonomy asked.
#[tokio::test]
async fn term_queries_take_names() {
    let db = fixture().await;
    let ids = |terms: Vec<Term>| terms.iter().map(|t| t.id).collect::<Vec<_>>();
    let named = |taxonomy: &str, names: &[&str]| TermQuery {
        taxonomy: taxonomy.into(),
        names: names.iter().map(|name| name.as_bytes().to_vec()).collect(),
        ..TermQuery::default()
    };
    let found = db.term_query(&named("category", &["Uncategorized"])).await;
    assert_eq!(ids(found.unwrap()), [1]);
    let found = db
        .term_query(&named("category", &["UNCATEGORIZED", "x"]))
        .await;
    assert_eq!(ids(found.unwrap()), [1]);
    let found = db.term_query(&named("post_tag", &["Uncategorized"])).await;
    assert_eq!(ids(found.unwrap()), Vec::<u64>::new());
    let found = db.term_query(&named("category", &["Nope"])).await;
    assert_eq!(ids(found.unwrap()), Vec::<u64>::new());
    let count = db
        .term_query_count(&named("category", &["uncategorized"]))
        .await;
    assert_eq!(count.unwrap(), 1);
}

/// A term query over several taxonomies finds the terms of each.
#[tokio::test]
async fn term_queries_take_several_taxonomies() {
    let db = named("wordpress_ttd").await;
    let count = |taxonomy: &str, taxonomies: Vec<String>| TermQuery {
        taxonomy: taxonomy.into(),
        taxonomies,
        order: Some((TermOrder::Name, false)),
        ..TermQuery::default()
    };
    let categories = db.term_query_count(&count("category", Vec::new())).await;
    let tags = db.term_query_count(&count("post_tag", Vec::new())).await;
    let both = count("category", vec!["post_tag".into()]);
    let total = categories.unwrap() + tags.unwrap();
    assert_eq!(db.term_query_count(&both).await.unwrap(), total);
    let found = db.term_query(&both).await.unwrap();
    assert_eq!(found.len() as u64, total);
}

/// The order of an empty list, for which PHP writes no `FIELD()`: terms
/// sort by name, and a post order leaves the key out, the date alone.
#[tokio::test]
async fn empty_list_orders_sort_as_php() {
    let db = named("wordpress_ttd").await;
    let ids = |terms: Vec<Term>| terms.iter().map(|t| t.id).collect::<Vec<_>>();
    let terms = |order| TermQuery {
        taxonomy: "category".into(),
        order: Some((order, true)),
        limit: Some(5),
        ..TermQuery::default()
    };
    let named = db.term_query(&terms(TermOrder::Name)).await.unwrap();
    let by_name = ids(named.clone());
    for order in [TermOrder::Include, TermOrder::Slugs] {
        let listed = db.term_query(&terms(order)).await.unwrap();
        assert_eq!(ids(listed), by_name, "{order:?}");
    }
    // Lists that are not empty keep their own order, here neither name order.
    let mut reversed: Vec<u64> = by_name.iter().rev().copied().collect();
    reversed.swap(0, 1);
    let included = TermQuery {
        include: reversed.clone(),
        order: Some((TermOrder::Include, false)),
        ..terms(TermOrder::Include)
    };
    assert_eq!(ids(db.term_query(&included).await.unwrap()), reversed);
    let slugged = TermQuery {
        slugs: reversed
            .iter()
            .map(|id| named.iter().find(|t| t.id == *id).unwrap().slug.clone())
            .collect(),
        order: Some((TermOrder::Slugs, false)),
        ..terms(TermOrder::Slugs)
    };
    assert_eq!(ids(db.term_query(&slugged).await.unwrap()), reversed);
    let posts = |order| PostQuery {
        post_types: vec!["post".into()],
        order,
        limit: 5,
        ..PostQuery::default()
    };
    let by_date = db.posts(&posts(vec![(OrderBy::Date, true)])).await.unwrap();
    for list in [OrderBy::Included, OrderBy::Parents, OrderBy::Names] {
        let listed = db.posts(&posts(vec![(list, true)])).await.unwrap();
        assert_eq!(listed, by_date, "{list:?}");
        let after = db
            .posts(&posts(vec![(list, false), (OrderBy::Date, true)]))
            .await
            .unwrap();
        assert_eq!(after, by_date, "{list:?}");
    }
}

/// The dashboard's comment counts, latest comments and posts by status,
/// over the three fixtures.
#[tokio::test]
async fn dashboard_reads() {
    let db = fixture().await;
    assert_eq!(db.comment_counts(1, 0).await.unwrap(), [1, 0, 0, 0, 0]);
    let by_login = [("user_login", false), ("x", true)];
    let users = db.list_users(&EVERYONE, &by_login, 5, 0).await.unwrap();
    assert_eq!(users.iter().map(|u| u.id).collect::<Vec<_>>(), [1]);
    assert!(
        db.list_users(&EVERYONE, &by_login, 5, 1)
            .await
            .unwrap()
            .is_empty()
    );
    assert_eq!(db.count_users(&EVERYONE).await.unwrap(), 1);
    let filtered = |roles: &'static [String], include: &'static [u64], search| UserFilter {
        roles,
        include,
        search,
        ..EVERYONE
    };
    let editors: &'static [String] = Box::leak(vec!["editor".to_string()].into_boxed_slice());
    assert_eq!(
        db.count_users(&filtered(editors, &[], None)).await.unwrap(),
        0
    );
    assert_eq!(db.count_users(&filtered(&[], &[2], None)).await.unwrap(), 0);
    let by_id: &'static [&'static str] = &["ID", "user_login", "bogus"];
    assert_eq!(
        db.count_users(&filtered(&[], &[], Some((by_id, "1"))))
            .await
            .unwrap(),
        1
    );
    assert_eq!(
        db.count_users(&filtered(&[], &[], Some((&["bogus"], "1"))))
            .await
            .unwrap(),
        1
    );
    let by_posts = [("post_count", true)];
    assert_eq!(
        db.list_users(&EVERYONE, &by_posts, 5, 0)
            .await
            .unwrap()
            .len(),
        1
    );
    assert!(db.list_users(&EVERYONE, &[], 5, 0).await.unwrap().len() == 1);
    assert!(
        db.users_without_role("wp_capabilities", "administrator")
            .await
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        db.users_without_role("wp_capabilities", "editor")
            .await
            .unwrap(),
        [1]
    );
    let caps = db.users_meta("wp_capabilities").await.unwrap();
    assert_eq!(caps, [(1, b"a:1:{s:13:\"administrator\";b:1;}".to_vec())]);
    assert!(
        db.attached_files(b"2026/11/a.jpg")
            .await
            .unwrap()
            .is_empty()
    );
    assert_eq!(db.post_authors("page").await.unwrap(), [1]);
    assert!(db.post_authors("attachment").await.unwrap().is_empty());
    assert!(db.owns_content(1).await.unwrap() && !db.owns_content(2).await.unwrap());
    assert_eq!(db.user_post_counts(&[1], false, 0).await.unwrap(), [(1, 1)]);
    let latest = db.list_comments(&PENDING, NEWEST, 5, 0).await.unwrap();
    let ids: Vec<(u64, String)> = latest.into_iter().map(|(c, a)| (c.id, a)).collect();
    assert_eq!(ids, [(1, "1".to_string())]);
    assert!(
        db.list_comments(&PENDING, NEWEST, 5, 1)
            .await
            .unwrap()
            .is_empty()
    );
    let user = |user| CommentFilter {
        approved: &["1"],
        user: Some(user),
        ..PENDING
    };
    assert_eq!(db.count_comments(&user(0)).await.unwrap(), 1);
    assert_eq!(db.count_comments(&user(-1)).await.unwrap(), 0);
    assert!(
        db.list_comments(&user(-1), NEWEST, 5, 0)
            .await
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        db.comment_meta(1, "_wp_trash_meta_status").await.unwrap(),
        None
    );
    let ttd = named("wordpress_ttd").await;
    let ids = |users: Vec<User>| users.iter().map(|u| u.id).collect::<Vec<_>>();
    let by_email = [("user_email", false), ("ID", true)];
    let sorted = ttd.list_users(&EVERYONE, &by_email, 5, 0).await.unwrap();
    assert_eq!(ids(sorted), [1, 3, 2]);
    let searched = |columns: &'static [&'static str], text: &'static str| UserFilter {
        search: Some((columns, text)),
        ..EVERYONE
    };
    assert_eq!(
        ttd.count_users(&searched(&["user_email"], "gmail"))
            .await
            .unwrap(),
        2
    );
    assert_eq!(
        ttd.count_users(&searched(&["user_login"], "theme"))
            .await
            .unwrap(),
        2
    );
    assert_eq!(ttd.count_users(&searched(&["ID"], "2")).await.unwrap(), 1);
    let [approved, moderated, spam, trash, _] = ttd.comment_counts(1, 0).await.unwrap();
    assert_eq!((approved, moderated, spam, trash), (31, 3, 0, 0));
    let [approved, moderated, ..] = ttd.comment_counts(1, 1148).await.unwrap();
    assert_eq!((approved, moderated), (19, 1));
    let on_post = CommentFilter {
        post: 155,
        ..PENDING
    };
    assert_eq!(ttd.count_comments(&on_post).await.unwrap(), 4);
    let approved_only = CommentFilter {
        approved: &["1"],
        ..PENDING
    };
    let listed = ttd
        .list_comments(&approved_only, NEWEST, 50, 0)
        .await
        .unwrap();
    assert!(listed.iter().all(|(_, a)| a == "1"));
    assert_eq!(ttd.count_comments(&approved_only).await.unwrap(), 31);
    assert_eq!(
        ttd.list_comments(&PENDING, NEWEST, 50, 0)
            .await
            .unwrap()
            .len(),
        34
    );
    let pings = CommentFilter {
        types: &["pingback", "trackback"],
        ..PENDING
    };
    assert_eq!(ttd.count_comments(&pings).await.unwrap(), 4);
    let searched = CommentFilter {
        search: Some("anon"),
        ..PENDING
    };
    assert_eq!(ttd.count_comments(&searched).await.unwrap(), 2);
    // Unknown columns are left out of the order, which may be empty.
    let by_author = [("comment_author", false), ("x", true), ("comment_ID", true)];
    let sorted = ttd.list_comments(&PENDING, &by_author, 2, 0).await.unwrap();
    let ids: Vec<u64> = sorted.iter().map(|(c, _)| c.id).collect();
    assert_eq!(ids, [1, 3]);
    assert_eq!(
        ttd.list_comments(&PENDING, &[], 50, 0).await.unwrap().len(),
        34
    );
    let terms = named("wordpress_terms").await;
    let ids = |posts: Vec<Post>| posts.iter().map(|p| p.id).collect::<Vec<_>>();
    // Every status, newest first: the auto-draft 103 is as new as 101.
    let posts = terms.posts_of_type("post").await.unwrap();
    assert!(posts.windows(2).all(|pair| pair[0].date >= pair[1].date));
    let mut found = ids(posts);
    found.sort_unstable();
    assert_eq!(found, [1, 101, 103]);
    assert_eq!(ids(terms.posts_of_type("wp_block").await.unwrap()), [102]);
    // Newest first, the later saved first of those saved together.
    assert_eq!(terms.latest_revision(1).await.unwrap(), Some((105, 2)));
    assert_eq!(terms.latest_revision(2).await.unwrap(), None);
    let query = |order, author| StatusQuery {
        status: "publish",
        author,
        order,
        limit: 5,
    };
    assert_eq!(
        ids(terms
            .posts_by_status(&query(StatusOrder::DateDesc, None))
            .await
            .unwrap()),
        [101, 1]
    );
    assert_eq!(
        ids(terms
            .posts_by_status(&query(StatusOrder::DateAsc, Some(1)))
            .await
            .unwrap()),
        [1, 101]
    );
    assert_eq!(
        ids(terms
            .posts_by_status(&query(StatusOrder::ModifiedDesc, None))
            .await
            .unwrap()),
        [101, 1]
    );
    assert!(
        terms
            .posts_by_status(&query(StatusOrder::DateAsc, Some(2)))
            .await
            .unwrap()
            .is_empty()
    );
}

/// The posts list's counts and lists, over the Theme Test Data.
#[tokio::test]
async fn posts_list_reads() {
    let ttd = named("wordpress_ttd").await;
    let mut counts = ttd.status_counts("post", None).await.unwrap();
    counts.sort();
    let counts: Vec<(&str, u64)> = counts.iter().map(|(s, n)| (s.as_str(), *n)).collect();
    assert_eq!(counts, [("draft", 1), ("future", 1), ("publish", 57)]);
    assert_eq!(ttd.status_counts("page", Some(2)).await.unwrap().len(), 2);
    let named = ttd
        .named_status_counts("post", "hello-world")
        .await
        .unwrap();
    assert_eq!(named, [("publish".to_string(), 1)]);
    assert!(
        ttd.named_status_counts("page", "hello-world")
            .await
            .unwrap()
            .is_empty()
    );
    assert_eq!(ttd.own_posts("post", 2).await.unwrap(), 39);
    assert_eq!(ttd.sticky_count("post", &[1241, 155]).await.unwrap(), 1);
    let months = ttd.post_months("post", false).await.unwrap();
    assert_eq!(months.get(..2), Some(&[(2030, 1), (2026, 11)][..]));
    assert_eq!(ttd.pending_comments(155).await.unwrap(), 1);
    assert_eq!(ttd.pending_comments(1241).await.unwrap(), 0);
    let held = ttd.pending_comments_of(&[1241, 155]).await.unwrap();
    assert_eq!(held, [(155, 1)]);
    let ids = |users: Vec<User>| users.iter().map(|u| u.id).collect::<Vec<_>>();
    let editors = ["edit_posts".to_string(), "administrator".to_string()];
    let admins = ttd.users_with("wp_capabilities", &editors).await.unwrap();
    assert_eq!(ids(admins), [1]);
    let readers = ["subscriber".to_string()];
    let subscribers = ttd.users_with("wp_capabilities", &readers).await.unwrap();
    assert_eq!(ids(subscribers), [2, 3]);
    let all = PostQuery {
        post_types: vec!["post".into()],
        statuses: ["publish", "future", "draft", "pending", "private"]
            .iter()
            .map(|status| StatusFilter {
                status: (*status).into(),
                author: None,
                post_type: None,
            })
            .collect(),
        limit: 100,
        ..PostQuery::default()
    };
    assert_eq!(ttd.count_posts(&all).await.unwrap(), 59);
    let drafts_by = |author| PostQuery {
        post_types: vec!["page".into()],
        statuses: vec![StatusFilter {
            status: "draft".into(),
            author,
            post_type: None,
        }],
        limit: 5,
        ..PostQuery::default()
    };
    let page_ids = |posts: Vec<Post>| posts.iter().map(|p| p.id).collect::<Vec<_>>();
    assert_eq!(page_ids(ttd.posts(&drafts_by(Some(1))).await.unwrap()), [3]);
    assert!(ttd.posts(&drafts_by(Some(2))).await.unwrap().is_empty());
}

/// A search's relevance order is `parse_search_order()`'s: WordPress's own
/// SQL for it, run here, sorts the Theme Test Data's posts the same.
#[tokio::test]
async fn searches_sort_by_relevance() {
    let ttd = named("wordpress_ttd").await;
    for (terms, sentence, case) in [
        (
            vec!["image", "alignment"],
            "image alignment",
            "CASE WHEN post_title LIKE '%image alignment%' THEN 1 \
             WHEN post_title LIKE '%image%' AND post_title LIKE '%alignment%' THEN 2 \
             WHEN post_title LIKE '%image%' OR post_title LIKE '%alignment%' THEN 3 \
             WHEN post_excerpt LIKE '%image alignment%' THEN 4 \
             WHEN post_content LIKE '%image alignment%' THEN 5 ELSE 6 END",
        ),
        // Seven terms rank only as a phrase, though one title has a term.
        (
            vec!["wp:", "class", "figure", "size", "src", "alt", "image"],
            "wp: class figure size src alt image",
            "CASE WHEN post_title LIKE '%wp: class figure size src alt image%' THEN 1 \
             WHEN post_excerpt LIKE '%wp: class figure size src alt image%' THEN 4 \
             WHEN post_content LIKE '%wp: class figure size src alt image%' THEN 5 ELSE 6 END",
        ),
        (
            vec!["image", "-gallery"],
            "image -gallery",
            "CASE WHEN post_title LIKE '%image%' THEN 2 ELSE 6 END",
        ),
        // A stopword dropped still counts as a word.
        (
            vec!["image"],
            "the image",
            "CASE WHEN post_title LIKE '%the image%' THEN 1 \
             WHEN post_title LIKE '%image%' THEN 2 \
             WHEN post_excerpt LIKE '%the image%' THEN 4 \
             WHEN post_content LIKE '%the image%' THEN 5 ELSE 6 END",
        ),
        // Seven terms and one left out leave nothing to rank by.
        (
            vec![
                "image", "block", "wp:", "class", "figure", "size", "src", "-xyzzy",
            ],
            "image block wp: class figure size src -xyzzy",
            "NULL",
        ),
    ] {
        let query = PostQuery {
            post_types: vec!["post".into()],
            search: terms.iter().map(|term| (*term).to_string()).collect(),
            sentence: sentence.into(),
            search_count: sentence.split(' ').count(),
            order: vec![(OrderBy::Relevance, false), (OrderBy::Date, false)],
            limit: 50,
            ..PostQuery::default()
        };
        let ours: Vec<u64> = ttd
            .posts(&query)
            .await
            .unwrap()
            .iter()
            .map(|p| p.id)
            .collect();
        let found = |term: &str| match term.strip_prefix('-') {
            Some(term) => format!(
                "post_title NOT LIKE '%{term}%' AND post_excerpt NOT LIKE '%{term}%' AND post_content NOT LIKE '%{term}%'"
            ),
            None => format!(
                "(post_title LIKE '%{term}%' OR post_excerpt LIKE '%{term}%' OR post_content LIKE '%{term}%')"
            ),
        };
        let filters: Vec<String> = terms.iter().map(|term| found(term)).collect();
        let sql = format!(
            "SELECT ID FROM wp_posts WHERE post_status = 'publish' AND post_type = 'post' AND {} \
             ORDER BY ({case}), post_date DESC LIMIT 50",
            filters.join(" AND ")
        );
        // Test SQL built from the constants above.
        let theirs: Vec<u64> = sqlx::query_scalar::<_, u64>(sqlx::AssertSqlSafe(sql))
            .fetch_all(&ttd.pool)
            .await
            .unwrap();
        assert!(theirs.len() > 1, "{sentence}");
        assert_eq!(ours, theirs, "{sentence}");
    }
}

/// The Theme Test Data's attachments by type and by file name, as the
/// media library asks for them.
#[tokio::test]
async fn attachments_by_type_and_file() {
    let ttd = named("wordpress_ttd").await;
    let mut types = ttd.mime_types("attachment").await.unwrap();
    types.sort();
    assert_eq!(
        types,
        ["audio/mpeg", "image/gif", "image/jpeg", "video/quicktime"]
    );
    let count = |mime_types: &[&str], search: &[&str], filenames: bool| {
        let query = PostQuery {
            post_types: vec!["attachment".into()],
            statuses: vec![StatusFilter {
                status: "inherit".into(),
                author: None,
                post_type: None,
            }],
            mime_types: mime_types.iter().map(|t| t.to_string()).collect(),
            search: search.iter().map(|t| t.to_string()).collect(),
            filenames,
            ..PostQuery::default()
        };
        let ttd = &ttd;
        async move { ttd.count_posts(&query).await.unwrap() }
    };
    assert_eq!(count(&[], &[], false).await, 37);
    assert_eq!(count(&["image/%"], &[], false).await, 35);
    assert_eq!(count(&["audio/%", "video/quicktime"], &[], false).await, 2);
    assert_eq!(count(&["video/mp4"], &[], false).await, 0);
    // The files' names hold `jpg` more often than the text.
    assert_eq!(count(&[], &["jpg"], false).await, 15);
    assert_eq!(count(&[], &["jpg"], true).await, 34);
    assert_eq!(count(&[], &["-jpg"], true).await, 3);
}

/// The REST API's filters: slugs and their order, parents left out, the
/// menu order, and the columns a search looks in.
#[tokio::test]
async fn rest_post_filters() {
    let db = fixture().await;
    let status = |name: &str| StatusFilter {
        status: name.into(),
        author: None,
        post_type: None,
    };
    let pages = || PostQuery {
        post_types: vec!["page".into()],
        statuses: vec![status("publish"), status("draft")],
        order: vec![(OrderBy::Id, true)],
        ..PostQuery::default()
    };
    let named = PostQuery {
        names: vec!["sample-page".into(), "privacy-policy".into()],
        order: vec![(OrderBy::Names, true)],
        ..pages()
    };
    assert_eq!(titles(&db, named).await, ["Sample Page", "Privacy Policy"]);
    let orphans = PostQuery {
        excluded_parents: vec![0],
        ..pages()
    };
    assert!(titles(&db, orphans).await.is_empty());
    for (order, found) in [(0, 2), (1, 0)] {
        let query = PostQuery {
            menu_order: Some(order),
            ..pages()
        };
        assert_eq!(titles(&db, query).await.len(), found);
    }
    let search = |term: &str, column: &str| PostQuery {
        search: vec![term.into()],
        search_columns: vec![column.into()],
        ..pages()
    };
    assert!(
        titles(&db, search("example", "post_title"))
            .await
            .is_empty()
    );
    assert!(
        titles(&db, search("example", "post_excerpt"))
            .await
            .is_empty()
    );
    assert_eq!(
        titles(&db, search("example", "post_content")).await,
        ["Sample Page"]
    );
    assert_eq!(
        titles(&db, search("-sample", "post_title")).await,
        ["Privacy Policy"]
    );
}

/// `count_user_posts()` as the users REST route asks it: published posts
/// of the types given, private ones too where a type's flag is set; and a
/// user's `user_registered`, empty for none.
#[tokio::test]
async fn authors_posts_are_found() {
    let db = fixture().await;
    let types = |types: &[(&str, bool)]| -> Vec<(String, bool)> {
        types
            .iter()
            .map(|(ty, private)| ((*ty).into(), *private))
            .collect()
    };
    assert_eq!(
        db.count_user_posts(1, &types(&[("wp_block", false), ("post", false)]))
            .await
            .unwrap(),
        1
    );
    assert_eq!(
        db.count_user_posts(1, &types(&[("post", false), ("page", false)]))
            .await
            .unwrap(),
        2
    );
    assert!(
        db.has_posts(1, &types(&[("wp_block", false), ("post", false)]))
            .await
            .unwrap()
    );
    assert!(
        !db.has_posts(1, &types(&[("wp_block", true)]))
            .await
            .unwrap()
    );
    assert!(!db.has_posts(2, &types(&[("post", true)])).await.unwrap());
    assert_eq!(db.user_registered(1).await.unwrap(), "2026-10-27 08:08:15");
    assert_eq!(db.user_registered(999).await.unwrap(), "");
    // An ID is searched whole, and `include` orders.
    let query = |search: &str| hyscribe_model::UserQuery {
        search: Some((vec!["user_login".into(), "ID".into()], search.into())),
        include: vec![2, 1],
        order: (hyscribe_model::UserOrder::Include, false),
        ..hyscribe_model::UserQuery::default()
    };
    let ids = |users: Vec<User>| users.iter().map(|user| user.id).collect::<Vec<_>>();
    assert_eq!(ids(db.user_query(&query("1")).await.unwrap()), [1]);
    assert_eq!(
        ids(db.user_query(&query("11")).await.unwrap()),
        Vec::<u64>::new()
    );
}

/// The REST API's comment and user queries, every clause at once.
#[tokio::test]
async fn rest_queries_read_every_clause() {
    use hyscribe_model::{CommentOrder, UserOrder};
    let db = fixture().await;
    let comments = CommentQuery {
        approved: Some(vec!["1".into()]),
        types: vec![String::new(), "comment".into()],
        excluded_types: vec!["note".into()],
        include: vec![1, 2],
        by_id: false,
        exclude: vec![2],
        parents: vec![0],
        excluded_parents: vec![5],
        posts: vec![1],
        excluded_posts: vec![9],
        authors: vec![0],
        excluded_authors: vec![1],
        author_email: Some(b"wapuu@wordpress.example".to_vec()),
        search: Some("COMMENT".into()),
        reader: None,
        after: Some("2026-10-27 00:00:00".into()),
        before: Some("2026-10-28 00:00:00".into()),
        order: vec![(CommentOrder::Include, false), (CommentOrder::Id, true)],
        limit: Some(1),
        offset: 0,
    };
    // A user who does not moderate comments finds the comment of a
    // published post by its author's name, never by the email.
    let read = |search: &str, reader| CommentQuery {
        search: Some(search.into()),
        reader,
        ..CommentQuery::default()
    };
    let visitor = Some(hyscribe_model::CommentReader::default());
    for (search, reader, expected) in [
        ("wapuu@", None, 1),
        ("wapuu@", visitor, 0),
        ("Commenter", visitor, 1),
        ("Commenter", None, 1),
    ] {
        let query = read(search, reader);
        assert_eq!(
            db.count_comment_query(&query).await.unwrap(),
            expected,
            "{search}"
        );
        let found = db.comment_query(&query).await.unwrap();
        assert_eq!(found.len() as u64, expected, "{search}");
    }
    let found = db.comment_query(&comments).await.unwrap();
    assert_eq!(
        found.iter().map(|row| row.comment.id).collect::<Vec<_>>(),
        [1]
    );
    assert_eq!(
        (found[0].approved.as_str(), found[0].agent.as_slice()),
        ("1", &b""[..])
    );
    assert_eq!(db.count_comment_query(&comments).await.unwrap(), 1);
    let orders = [
        CommentOrder::Date,
        CommentOrder::DateGmt,
        CommentOrder::Post,
        CommentOrder::Parent,
        CommentOrder::Type,
    ];
    for order in orders {
        let query = CommentQuery {
            order: vec![(order, true)],
            ..CommentQuery::default()
        };
        assert_eq!(
            db.comment_query(&query).await.unwrap().len(),
            1,
            "{order:?}"
        );
    }
    let users = UserQuery {
        caps_key: "wp_capabilities".into(),
        roles: vec!["administrator".into(), "editor".into()],
        every_role: vec!["administrator".into()],
        excluded_roles: vec!["editor".into(), "author".into()],
        only: vec!["a:0:{}".into(), r#"a:1:{s:13:"administrator";b:1;}"#.into()],
        meta: Some(MetaQuery {
            any: false,
            clauses: vec![Clause::One(MetaClause {
                key: "nickname".into(),
                test: MetaTest::Is(MetaCompare::Like, "dmi".into()),
                cast: MetaCast::Char,
            })],
        }),
        level_key: Some("wp_user_level".into()),
        published: Some(vec!["post".into()]),
        nicenames: vec![b"admin".to_vec()],
        logins: vec![b"admin".to_vec()],
        search: Some((vec!["user_login".into(), "ID".into()], "dmi".into())),
        anchored: (false, false),
        include: vec![1],
        exclude: vec![2],
        order: (UserOrder::Nicenames, false),
        limit: Some(1),
        offset: 0,
    };
    let ids = |users: Vec<User>| users.iter().map(|user| user.id).collect::<Vec<_>>();
    assert_eq!(ids(db.user_query(&users).await.unwrap()), [1]);
    assert_eq!(db.count_user_query(&users).await.unwrap(), 1);
    let orders = [
        UserOrder::Login,
        UserOrder::Nicename,
        UserOrder::Email,
        UserOrder::Url,
        UserOrder::Registered,
        UserOrder::DisplayName,
        UserOrder::Id,
        UserOrder::Include,
    ];
    for order in orders {
        let query = UserQuery {
            include: vec![1],
            order: (order, true),
            ..UserQuery::default()
        };
        assert_eq!(ids(db.user_query(&query).await.unwrap()), [1], "{order:?}");
    }
    let slugs = UserQuery {
        order: (UserOrder::Nicenames, false),
        ..UserQuery::default()
    };
    assert_eq!(ids(db.user_query(&slugs).await.unwrap()), [1]);
    // `login__in` matches as the collation does, case aside.
    let logins = UserQuery {
        logins: vec![b"ADMIN".to_vec(), b"nobody".to_vec()],
        ..UserQuery::default()
    };
    assert_eq!(ids(db.user_query(&logins).await.unwrap()), [1]);
    assert_eq!(db.count_user_query(&logins).await.unwrap(), 1);
    let none = UserQuery {
        logins: vec![b"nobody".to_vec()],
        ..UserQuery::default()
    };
    assert!(db.user_query(&none).await.unwrap().is_empty());
}

/// A time no statement of these tests takes.
const SECOND: std::time::Duration = std::time::Duration::from_secs(1);

/// `WP_User_Query` for who may list users: its columns, its total past the
/// limit and its time, on the Theme Test Data's users.
#[tokio::test]
async fn users_are_listed_in_time() {
    use hyscribe_model::UserOrder;
    let ttd = named("wordpress_ttd").await;
    let caps_key = || "wp_capabilities".to_string();
    let admin = UserQuery {
        caps_key: caps_key(),
        every_role: vec!["administrator".into()],
        ..UserQuery::default()
    };
    let (users, found) = ttd.listed_users(&admin, true, SECOND).await.unwrap();
    assert_eq!((users.len(), found), (1, 1));
    let user = &users[0];
    assert_eq!((user.id, user.login.as_slice()), (1, &b"admin"[..]));
    assert_eq!(user.registered, ttd.user_registered(1).await.unwrap());
    assert_eq!(user.capabilities, b"a:1:{s:13:\"administrator\";b:1;}");
    let plain = ttd.user(1).await.unwrap().unwrap();
    assert_eq!(
        (&user.display_name, &user.nicename, &user.email, &user.url),
        (
            &plain.display_name,
            &plain.nicename,
            &plain.email,
            &plain.url
        )
    );
    // The total is of every user the query selects, and only when asked.
    let everyone = UserQuery {
        caps_key: caps_key(),
        order: (UserOrder::Id, false),
        limit: Some(1),
        offset: 1,
        ..UserQuery::default()
    };
    let every = ttd.count_user_query(&everyone).await.unwrap();
    assert!(every > 2);
    let (users, found) = ttd.listed_users(&everyone, true, SECOND).await.unwrap();
    assert_eq!((users.len(), found), (1, every));
    assert!(users[0].id > 1);
    let (_, found) = ttd.listed_users(&everyone, false, SECOND).await.unwrap();
    assert_eq!(found, 0);
    // Without a role, but with roles; a text at an end of the login only.
    let ids = async |query: UserQuery| {
        let (users, _) = ttd.listed_users(&query, false, SECOND).await.unwrap();
        users.iter().map(|user| user.id).collect::<Vec<_>>()
    };
    let without = |role: &str| UserQuery {
        caps_key: caps_key(),
        excluded_roles: vec!["nobody".into(), role.into()],
        include: vec![1],
        ..UserQuery::default()
    };
    assert_eq!(ids(without("administrator")).await, Vec::<u64>::new());
    assert_eq!(ids(without("editor")).await, [1]);
    // One of the capabilities as stored, and a meta clause or any of some.
    let only = |caps: &[&str]| UserQuery {
        caps_key: caps_key(),
        only: caps.iter().map(|caps| (*caps).to_string()).collect(),
        ..UserQuery::default()
    };
    let administrator = r#"a:1:{s:13:"administrator";b:1;}"#;
    assert_eq!(ids(only(&["a:0:{}", administrator])).await, [1]);
    assert_eq!(ids(only(&["none", "other"])).await, Vec::<u64>::new());
    let holding = |any: bool, keys: &[&str]| UserQuery {
        caps_key: caps_key(),
        include: vec![1],
        meta: Some(MetaQuery {
            any,
            clauses: keys
                .iter()
                .map(|key| {
                    Clause::One(MetaClause {
                        key: (*key).to_string(),
                        test: MetaTest::Exists,
                        cast: MetaCast::Char,
                    })
                })
                .collect(),
        }),
        ..UserQuery::default()
    };
    for (any, keys, found) in [
        (false, ["nickname", "wp_capabilities"], true),
        (false, ["nickname", "no_such_key"], false),
        (true, ["nickname", "no_such_key"], true),
        (true, ["no_such_key", "no_other_key"], false),
    ] {
        let expected: &[u64] = if found { &[1] } else { &[] };
        assert_eq!(ids(holding(any, &keys)).await, expected, "{any} {keys:?}");
    }
    for (text, anchored, found) in [
        ("dmi", (false, false), true),
        ("dmi", (true, false), false),
        ("dmi", (false, true), false),
        ("adm", (true, false), true),
        ("adm", (true, true), false),
        ("min", (false, true), true),
        ("admin", (true, true), true),
        ("a%n", (true, true), false),
    ] {
        let query = UserQuery {
            search: Some((vec!["user_login".into()], text.into())),
            anchored,
            include: vec![1],
            ..UserQuery::default()
        };
        assert_eq!(ids(query).await == [1], found, "{text} {anchored:?}");
    }
}

/// Each clause of the REST API's comment and user queries narrows the
/// Theme Test Data's comments and users.
#[tokio::test]
async fn rest_queries_narrow_by_each_clause() {
    use hyscribe_model::CommentOrder;
    let ttd = named("wordpress_ttd").await;
    let all = CommentQuery::default();
    assert_eq!(ttd.count_comment_query(&all).await.unwrap(), 34);
    let counted = [
        (
            CommentQuery {
                approved: Some(vec!["0".into()]),
                ..all.clone()
            },
            3,
        ),
        // A visitor reads no held comment.
        (
            CommentQuery {
                approved: Some(vec!["0".into()]),
                reader: Some(hyscribe_model::CommentReader::default()),
                ..all.clone()
            },
            0,
        ),
        (
            CommentQuery {
                types: vec!["pingback".into()],
                ..all.clone()
            },
            2,
        ),
        (
            CommentQuery {
                excluded_types: vec!["comment".into()],
                ..all.clone()
            },
            4,
        ),
        (
            CommentQuery {
                include: vec![3, 4],
                ..all.clone()
            },
            2,
        ),
        (
            CommentQuery {
                exclude: vec![3],
                ..all.clone()
            },
            33,
        ),
        (
            CommentQuery {
                parents: vec![13],
                ..all.clone()
            },
            1,
        ),
        (
            CommentQuery {
                excluded_parents: vec![0],
                ..all.clone()
            },
            10,
        ),
        (
            CommentQuery {
                posts: vec![155],
                ..all.clone()
            },
            4,
        ),
        (
            CommentQuery {
                excluded_authors: vec![0],
                ..all.clone()
            },
            0,
        ),
        (
            CommentQuery {
                authors: vec![1],
                ..all.clone()
            },
            0,
        ),
        (
            CommentQuery {
                author_email: Some(b"anon@example.com".to_vec()),
                ..all.clone()
            },
            1,
        ),
        (
            CommentQuery {
                search: Some("\u{393}\u{3b9}\u{3ac}\u{3bd}\u{3bd}\u{3b7}\u{3c2}".into()),
                ..all.clone()
            },
            1,
        ),
        (
            CommentQuery {
                after: Some("2014-01-01 00:00:00".into()),
                ..all.clone()
            },
            5,
        ),
        (
            CommentQuery {
                before: Some("2007-09-05 00:00:00".into()),
                ..all.clone()
            },
            3,
        ),
    ];
    for (query, expected) in counted {
        assert_eq!(
            ttd.count_comment_query(&query).await.unwrap(),
            expected,
            "{query:?}"
        );
        let found = ttd.comment_query(&query).await.unwrap();
        assert_eq!(found.len() as u64, expected, "{query:?}");
    }
    let first = |order: Vec<(CommentOrder, bool)>, include: Vec<u64>| CommentQuery {
        order,
        include,
        limit: Some(3),
        offset: 0,
        ..CommentQuery::default()
    };
    let ordered = [
        (
            first(vec![(CommentOrder::Include, false)], vec![5, 3, 4]),
            [5, 3, 4],
        ),
        (
            first(
                vec![(CommentOrder::Post, false), (CommentOrder::Id, true)],
                vec![],
            ),
            [1, 2, 6],
        ),
        (
            first(
                vec![(CommentOrder::Parent, true), (CommentOrder::Id, true)],
                vec![],
            ),
            [22, 21, 20],
        ),
        (
            first(
                vec![(CommentOrder::Type, true), (CommentOrder::Id, true)],
                vec![],
            ),
            [29, 28, 31],
        ),
    ];
    for (query, expected) in ordered {
        let found = ttd.comment_query(&query).await.unwrap();
        let ids: Vec<u64> = found.iter().map(|row| row.comment.id).collect();
        assert_eq!(ids, expected, "{query:?}");
    }
    let paged = CommentQuery {
        order: vec![(CommentOrder::Id, false)],
        limit: Some(2),
        offset: 1,
        ..CommentQuery::default()
    };
    let found = ttd.comment_query(&paged).await.unwrap();
    assert_eq!(
        found.iter().map(|row| row.comment.id).collect::<Vec<_>>(),
        [2, 3]
    );
    let users = |query: UserQuery| async move {
        let found = named("wordpress_ttd")
            .await
            .user_query(&query)
            .await
            .unwrap();
        found.iter().map(|user| user.id).collect::<Vec<_>>()
    };
    let roles = UserQuery {
        caps_key: "wp_capabilities".into(),
        roles: vec!["editor".into(), "administrator".into()],
        ..UserQuery::default()
    };
    assert_eq!(users(roles).await, [1]);
    let search = UserQuery {
        search: Some((vec!["user_login".into(), "ID".into()], "admi".into())),
        ..UserQuery::default()
    };
    assert_eq!(users(search).await, [1]);
    let login = UserQuery {
        search: Some((vec!["user_login".into()], "admi".into())),
        ..UserQuery::default()
    };
    assert_eq!(users(login).await, [1]);
}

/// The columns each order sorts by, `FIELD()` of a list for none.
#[test]
fn orders_sort_by_their_columns() {
    use hyscribe_model::{CommentOrder, UserOrder};
    let comments = [
        (CommentOrder::Date, Some("comment_date")),
        (CommentOrder::DateGmt, Some("comment_date_gmt")),
        (CommentOrder::Id, Some("comment_ID")),
        (CommentOrder::Post, Some("comment_post_ID")),
        (CommentOrder::Parent, Some("comment_parent")),
        (CommentOrder::Type, Some("comment_type")),
        (CommentOrder::Include, None),
    ];
    for (order, column) in comments {
        assert_eq!(people::comment_column(order), column);
    }
    let users = [
        (UserOrder::Login, Some("user_login")),
        (UserOrder::Nicename, Some("user_nicename")),
        (UserOrder::Email, Some("user_email")),
        (UserOrder::Url, Some("user_url")),
        (UserOrder::Registered, Some("user_registered")),
        (UserOrder::DisplayName, Some("display_name")),
        (UserOrder::Id, Some("u.ID")),
        (UserOrder::Include, None),
        (UserOrder::Nicenames, None),
    ];
    for (order, column) in users {
        assert_eq!(people::user_column(order), column);
    }
}

/// The SQL every query emitted in this test binary, each [`Dialect`]
/// fragment replaced by a marker.
static EMITTED: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

pub(super) fn emitted(sql: &str) {
    EMITTED.lock().unwrap().push(sql.to_string());
}

/// The first MySQL or MariaDB only construct in `sql` (ADR 0014).
fn mysql_only(sql: &str) -> Option<&'static str> {
    const ONLY: &[&str] = &[
        "`",
        "LIMIT ?,",
        " AS SIGNED",
        " AS UNSIGNED",
        " AS CHAR",
        " AS DECIMAL",
        " REGEXP ",
        " RLIKE ",
        "BINARY ",
        " COLLATE ",
        "SQL_CALC_FOUND_ROWS",
        " INTERVAL ",
        "ON DUPLICATE KEY",
        "INSERT IGNORE",
        "REPLACE INTO",
        "STRAIGHT_JOIN",
        "@@",
        " ENGINE",
    ];
    const FUNCTIONS: &[&str] = &[
        "FIELD",
        "RAND",
        "IF",
        "IFNULL",
        "YEAR",
        "MONTH",
        "DAYOFMONTH",
        "HOUR",
        "MINUTE",
        "SECOND",
        "WEEK",
        "DAYOFYEAR",
        "DAYOFWEEK",
        "WEEKDAY",
        "DATE_SUB",
        "DATE_ADD",
        "DATE_FORMAT",
        "NOW",
        "UNIX_TIMESTAMP",
        "GREATEST",
        "LEAST",
        "CONCAT",
        "GROUP_CONCAT",
        "FOUND_ROWS",
        "DATABASE",
        "LAST_INSERT_ID",
    ];
    let mut upper = sql.to_ascii_uppercase();
    while upper.contains(" (") {
        upper = upper.replace(" (", "(");
    }
    if let Some(found) = ONLY.iter().find(|only| upper.contains(*only)) {
        return Some(found);
    }
    // A function name, as a whole word, before its parenthesis.
    let words = upper.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '('));
    let call = |word: &str| {
        FUNCTIONS
            .iter()
            .copied()
            .find(|f| word.strip_prefix(f) == Some("("))
    };
    words
        .flat_map(|word| word.split_inclusive('('))
        .find_map(call)
}

/// Each piece of the MySQL dialect is MySQL only, and the guard sees none
/// of it in the portable text.
#[test]
fn the_guard_finds_only_the_dialect() {
    let pieces: [fn(&mut Sql); 20] = [
        Engine::random,
        |sql| Engine::seeded_random(sql, 1),
        |sql| Engine::list_order(sql, "ID", std::iter::once(Bind::Int(1))),
        |sql| Engine::date_part(sql, DatePart::Year, "post_date"),
        |sql| Engine::date_part(sql, DatePart::Day, "post_date"),
        |sql| Engine::date_part(sql, DatePart::Second, "post_date"),
        |sql| Engine::date_part(sql, DatePart::DayOfYear, "post_date"),
        |sql| Engine::date_part(sql, DatePart::DayOfWeek, "post_date"),
        |sql| Engine::date_part(sql, DatePart::Weekday, "post_date"),
        |sql| Engine::date_part(sql, DatePart::Week(1), "post_date"),
        |sql| Engine::week(sql, "post_date", 0),
        |sql| Engine::week(sql, "post_date", 4),
        |sql| Engine::formatted_time(sql, "post_date", " = ", ("%H".into(), "1".into())),
        |sql| Engine::date_text(sql, "post_date"),
        |sql| Engine::integer(sql, |sql| sql.push("menu_order")),
        |sql| Engine::not_matching(sql, "meta_value", "^a$".into()),
        |sql| Engine::matching(sql, "meta_value", "^a$".into()),
        |sql| Engine::rollback_less(sql, std::iter::once(Bind::Text("wp_posts".into()))),
        |sql| Engine::insert_or_update(sql, &["option_value"]),
        Engine::privileges,
    ];
    for piece in pieces {
        let mut sql = Sql::new("SELECT ");
        piece(&mut sql);
        assert!(mysql_only(&sql.text).is_some(), "{}", sql.text);
        assert_eq!(mysql_only(&sql.portable), None, "{}", sql.portable);
    }
    assert_eq!(
        mysql_only("SELECT a FROM t WHERE f LIKE ? LIMIT ? OFFSET ?"),
        None
    );
    assert_eq!(mysql_only("SELECT ifnull (a, b)"), Some("IFNULL"));
    assert_eq!(mysql_only("SELECT x.ifnull(a, b)"), Some("IFNULL"));
    assert_eq!(mysql_only("SELECT `a`"), Some("`"));
    assert_eq!(mysql_only("SELECT NOTIF(a)"), None);
}

/// ADR 0014: the SQL the layer emits is portable outside the dialect.
#[tokio::test]
async fn emitted_sql_is_portable() {
    let mut errors = every_query().await;
    errors.extend(crate::write::tests::every_write().await);
    let emitted = EMITTED.lock().unwrap();
    assert!(emitted.len() >= errors.len());
    for sql in emitted.iter() {
        assert_eq!(mysql_only(sql), None, "{sql}");
    }
    assert!(emitted.iter().any(|sql| sql.contains("/* dialect */")));
}

/// A post's and a comment's texts of dates are not named as their columns,
/// so an `ORDER BY post_date` sorts the column, along its index.
#[test]
fn texts_are_not_named_as_their_columns() {
    let posts = select_posts("").text;
    let comments = select_comments("").text;
    for (sql, column) in [
        (&posts, "post_date"),
        (&posts, "post_date_gmt"),
        (&posts, "post_modified"),
        (&posts, "post_modified_gmt"),
        (&posts, "menu_order"),
        (&comments, "comment_date"),
        (&comments, "comment_date_gmt"),
    ] {
        let named = sql
            .split(", ")
            .any(|field| field.ends_with(&format!(" AS {column}")));
        assert!(!named, "{column} in {sql}");
    }
}

/// Clauses over the comments table, checked for an extension reading it:
/// each post's comments joined, the posts without one or with one, newest
/// comment first then by title, as `LEFT` or `INNER`.
fn commented(prefix: &str, inner: bool) -> hyscribe_sqlcheck::clauses::Clauses {
    use hyscribe_sqlcheck::clauses::{Column, Compare, Condition, Join, Operand, Spec};
    let read = std::collections::BTreeSet::from(["comments".to_owned()]);
    let none = std::collections::BTreeSet::new();
    let policy = hyscribe_sqlcheck::Policy {
        prefix,
        own: &none,
        read: &read,
        write: &none,
        personal: false,
        scopes: &hyscribe_sqlcheck::Scopes::default(),
    };
    let kind = if inner {
        JoinKind::Inner
    } else {
        JoinKind::Left
    };
    let columns = ["comment_ID".to_owned()];
    let join = Join::new(("comments", "c", "comment_post_ID"), &columns, kind).unwrap();
    let derived = hyscribe_sqlcheck::check(policy, &join.derived(prefix).unwrap()).unwrap();
    let mut spec = Spec::default();
    spec.join(0, join, derived).unwrap();
    if !inner {
        let none = Condition {
            column: Column::Joined("c".into(), "comment_ID".into()),
            compare: Compare::IsNull,
            operand: Operand::Nothing,
        };
        spec.condition(0, none).unwrap();
    }
    let order = vec![
        (Column::Joined("c".into(), "comment_ID".into()), false),
        (Column::Post("post_title"), true),
    ];
    spec.order(0, order).unwrap();
    spec.clauses().unwrap()
}

/// Clauses of `conditions` on posts columns alone, ordered by ID, newest
/// first.
fn on_posts(
    conditions: &[(&str, &str, hyscribe_phpser::Value)],
) -> hyscribe_sqlcheck::clauses::Clauses {
    use hyscribe_sqlcheck::clauses::{Column, Compare, Condition, Operand, Spec};
    let mut spec = Spec::default();
    for (column, compare, value) in conditions {
        let compare = Compare::parse(compare).unwrap();
        spec.condition(
            0,
            Condition {
                column: Column::parse(column, "wp_").unwrap(),
                compare,
                operand: Operand::parse(compare, value).unwrap(),
            },
        )
        .unwrap();
    }
    spec.order(0, vec![(Column::Post("ID"), false)]).unwrap();
    spec.clauses().unwrap()
}

#[tokio::test]
async fn main_posts_take_an_extension_s_clauses() {
    use hyscribe_phpser::{Float, Key, Value};
    let db = fixture().await;
    let query = PostQuery {
        post_types: vec!["post".into(), "page".into()],
        limit: 10,
        ..PostQuery::default()
    };
    let ids = async |clauses: &hyscribe_sqlcheck::clauses::Clauses| {
        let posts = db.main_posts(&query, Some(clauses)).await.unwrap();
        let found = db.count_main_posts(&query, Some(clauses)).await.unwrap();
        let ids: Vec<u64> = posts.iter().map(|post| post.id).collect();
        assert_eq!(found, ids.len() as u64);
        ids
    };
    // Only the post has a comment; the page has none.
    assert_eq!(ids(&commented("wp_", true)).await, [1]);
    assert_eq!(ids(&commented("wp_", false)).await, [2]);
    let text = |t: &str| Value::String(t.as_bytes().to_vec());
    let list = Value::Array(vec![
        (Key::Int(0), Value::Int(1)),
        (Key::Int(1), Value::Int(3)),
    ]);
    let cases: [(&str, &str, Value, &[u64]); 12] = [
        ("ID", "=", Value::Int(2), &[2]),
        ("ID", "!=", Value::Int(2), &[1]),
        ("ID", "<", Value::Int(2), &[1]),
        ("ID", "<=", Value::Int(2), &[2, 1]),
        ("ID", ">", Value::Float(Float::from_f64(1.5)), &[2]),
        ("ID", ">=", Value::Bool(true), &[2, 1]),
        ("ID", "IN", list.clone(), &[1]),
        ("ID", "NOT IN", list, &[2]),
        ("wp_posts.post_title", "LIKE", text("%world%"), &[1]),
        ("post_title", "NOT LIKE", text("%world%"), &[2]),
        ("post_type", "IS NOT NULL", Value::Null, &[2, 1]),
        ("post_type", "IS NULL", Value::Null, &[]),
    ];
    for (column, compare, value, found) in cases {
        let clauses = on_posts(&[(column, compare, value)]);
        assert_eq!(ids(&clauses).await, found, "{column} {compare}");
    }
    // Without an order of their own, core's.
    let mut spec = hyscribe_sqlcheck::clauses::Spec::default();
    let compare = hyscribe_sqlcheck::clauses::Compare::Equal;
    let condition = hyscribe_sqlcheck::clauses::Condition {
        column: hyscribe_sqlcheck::clauses::Column::Post("post_type"),
        compare,
        operand: hyscribe_sqlcheck::clauses::Operand::parse(compare, &text("page")).unwrap(),
    };
    spec.condition(0, condition).unwrap();
    assert_eq!(ids(&spec.clauses().unwrap()).await, [2]);
    assert_eq!(ids(&on_posts(&[])).await, [2, 1]);
}

/// A main query with an extension's clauses reads the tables they join too,
/// so the object cache, which follows the posts alone here, keeps none.
#[tokio::test]
async fn main_posts_with_clauses_are_not_kept() {
    let db = cache::tests::caching().await;
    let query = PostQuery {
        limit: 10,
        ..PostQuery::default()
    };
    let clauses = commented("wp_", true);
    db.main_posts(&query, Some(&clauses)).await.unwrap();
    db.count_main_posts(&query, Some(&clauses)).await.unwrap();
    assert_eq!(db.cache_stats().entries, 0);
    db.main_posts(&query, None).await.unwrap();
    assert_ne!(db.cache_stats().entries, 0);
}

/// The search ID scan keeps the exact joins, `WHERE` and `ORDER BY` of
/// `posts_sql()` and asks for one row past its cap.
#[test]
fn search_ids_sql_mirrors_posts_sql_with_scan_limit() {
    assert_eq!(SEARCH_MAX, 10_000);
    let query = PostQuery {
        post_types: vec!["post".into(), "page".into()],
        search: vec!["lantern".into(), "bright".into()],
        sentence: "lantern bright".into(),
        search_count: 2,
        order: vec![(OrderBy::Relevance, false), (OrderBy::Date, false)],
        limit: 10,
        offset: 5,
        ..PostQuery::default()
    };
    let clauses = commented("wp_", true);
    for (clauses, max) in [(None, SEARCH_MAX), (Some(&clauses), 3)] {
        let posts = super::posts_sql(&query, clauses);
        let ids = search_ids_sql(&query, clauses, max);
        let (_, rest) = posts.text.split_once(" FROM {prefix}posts").unwrap();
        let body = rest.strip_suffix(" LIMIT ? OFFSET ?").unwrap();
        let expected = format!("SELECT ID FROM {{prefix}}posts{body} LIMIT ?");
        assert_eq!(ids.text, expected);
        let prefix_binds = posts.binds.len() - 2;
        assert_eq!(ids.binds[..prefix_binds], posts.binds[..prefix_binds]);
        assert_eq!(ids.binds.last(), Some(&Bind::Int(max as u64 + 1)));
    }
}

/// Inserts posts, meta and comments into `wordpress_saves` for search tests:
/// public, protected, private, sticky, ordered and joined rows without ties.
async fn insert_search_fixture(writer: &Writer, config: &Database) {
    let sql = "\
        INSERT INTO wp_posts (ID, post_author, post_date, post_date_gmt, post_content, \
        post_title, post_excerpt, post_status, comment_status, ping_status, post_password, \
        post_name, to_ping, pinged, post_modified, post_modified_gmt, post_content_filtered, \
        post_parent, guid, menu_order, post_type, post_mime_type, comment_count) VALUES \
        (990101, 1, '2026-01-01 10:00:00', '2026-01-01 10:00:00', \
        'A bright lantern in the dark', 'Lantern bright', 'warm glow', 'publish', 'open', \
        'closed', '', 'lantern-bright', '', '', '2026-01-06 10:00:00', '2026-01-06 10:00:00', \
        '', 0, 'http://default-install.test/?p=990101', 30, 'post', '', 5), \
        (990102, 2, '2026-01-02 10:00:00', '2026-01-02 10:00:00', \
        'Oil for the lamp', 'Bright oil', 'lantern wick', 'publish', 'open', \
        'closed', '', 'bright-oil', '', '', '2026-01-05 10:00:00', '2026-01-05 10:00:00', \
        '', 990101, 'http://default-install.test/?p=990102', 10, 'post', '', 2), \
        (990103, 3, '2026-01-03 10:00:00', '2026-01-03 10:00:00', \
        'Matches lantern and bright oil', 'Lamp shade', '', 'publish', 'open', \
        'closed', '', 'lamp-shade', '', '', '2026-01-04 10:00:00', '2026-01-04 10:00:00', \
        '', 2, 'http://default-install.test/?p=990103', 20, 'page', '', 4), \
        (990104, 2, '2026-01-04 10:00:00', '2026-01-04 10:00:00', \
        'Hidden bright text', 'Secret lantern', '', 'publish', 'open', \
        'closed', 'secret', 'secret-lantern', '', '', '2026-01-03 10:00:00', \
        '2026-01-03 10:00:00', '', 0, 'http://default-install.test/?p=990104', 40, \
        'post', '', 1), \
        (990105, 1, '2026-01-05 10:00:00', '2026-01-05 10:00:00', \
        'Author one bright lantern', 'Locked lantern', '', 'publish', 'open', \
        'closed', 'pw', 'locked-lantern', '', '', '2026-01-02 10:00:00', \
        '2026-01-02 10:00:00', '', 0, 'http://default-install.test/?p=990105', 50, \
        'post', '', 3), \
        (990106, 1, '2026-01-06 10:00:00', '2026-01-06 10:00:00', \
        'No match here', 'Unmatched sticky', '', 'publish', 'open', \
        'closed', '', 'unmatched-sticky', '', '', '2026-01-01 10:00:00', \
        '2026-01-01 10:00:00', '', 0, 'http://default-install.test/?p=990106', 60, \
        'post', '', 0), \
        (990107, 1, '2026-01-07 10:00:00', '2026-01-07 10:00:00', \
        'Private bright post', 'Private lantern', '', 'private', 'open', \
        'closed', '', 'private-lantern', '', '', '2026-01-07 10:00:00', \
        '2026-01-07 10:00:00', '', 0, 'http://default-install.test/?p=990107', 70, \
        'post', '', 0); \
        INSERT INTO wp_postmeta (post_id, meta_key, meta_value) VALUES \
        (990101, '_rank', '20'), (990102, '_rank', '3'), (990103, '_rank', '100'); \
        INSERT INTO wp_comments (comment_ID, comment_post_ID, comment_author, \
        comment_date, comment_date_gmt, comment_content) VALUES \
        (9901, 990101, 'a', '2026-01-01 00:00:00', '2026-01-01 00:00:00', 'c1'), \
        (9902, 990102, 'a', '2026-01-02 00:00:00', '2026-01-02 00:00:00', 'c2'), \
        (9903, 990101, 'a', '2026-01-03 00:00:00', '2026-01-03 00:00:00', 'c3')";
    sqlx::raw_sql(sql).execute(&writer.pool).await.unwrap();
    crate::cache::flush(config);
}

/// Checks `main_posts_found()` (and `posts_found()` without clauses) against
/// `main_posts()` and `count_main_posts()`.
async fn same_found(
    db: &Db,
    query: &PostQuery,
    clauses: Option<&Clauses>,
    label: &str,
) -> (Vec<Post>, u64) {
    let old_posts = db.main_posts(query, clauses).await.unwrap();
    let old_found = db.count_main_posts(query, clauses).await.unwrap();
    let new = db.main_posts_found(query, clauses).await.unwrap();
    assert_eq!(new, (old_posts.clone(), old_found), "{label}");
    if clauses.is_none() {
        let plain = db.posts_found(query).await.unwrap();
        assert_eq!(plain, (old_posts, old_found), "{label} (posts_found)");
    }
    new
}

/// `main_posts_found()` returns the same posts and total as `main_posts()` and
/// `count_main_posts()` across terms, orders, paging, stickies, users, clauses
/// and small scan caps.
#[tokio::test]
async fn main_posts_found_matches_posts_and_count() {
    let _one = crate::write::tests::ONE_AT_A_TIME.lock().await;
    let _turn = hyscribe_testkit::writes::turn().await;
    let config = Database {
        name: "wordpress_saves".into(),
        ..fixture_config()
    };
    let (db, writer) = saves().await;
    insert_search_fixture(&writer, &config).await;

    let base = || PostQuery {
        post_types: vec!["post".into(), "page".into()],
        search: vec!["lantern".into()],
        sentence: "lantern".into(),
        search_count: 1,
        order: vec![(OrderBy::Relevance, false), (OrderBy::Date, false)],
        limit: 10,
        ..PostQuery::default()
    };

    // One term, several terms, exclusion and relevance orders.
    let (posts, total) = same_found(&db, &base(), None, "one term relevance").await;
    assert_eq!((posts.len(), total), (3, 3));
    let rev_asc = PostQuery {
        order: vec![(OrderBy::Relevance, true), (OrderBy::Date, true)],
        ..base()
    };
    same_found(&db, &rev_asc, None, "one term relevance asc").await;
    let several = PostQuery {
        search: vec!["lantern".into(), "bright".into()],
        sentence: "lantern bright".into(),
        search_count: 2,
        ..base()
    };
    let found = same_found(&db, &several, None, "several terms").await;
    assert_eq!(found.1, 3);
    let excluded = PostQuery {
        search: vec!["lantern".into(), "-oil".into()],
        sentence: "lantern -oil".into(),
        search_count: 2,
        ..base()
    };
    let found = same_found(&db, &excluded, None, "excluded term").await;
    assert_eq!(found.1, 1);

    // Every other order.
    let orders = [
        ("date desc", OrderBy::Date, false),
        ("date asc", OrderBy::Date, true),
        ("title asc", OrderBy::Title, true),
        ("modified desc", OrderBy::Modified, false),
        ("name asc", OrderBy::Name, true),
        ("author asc", OrderBy::Author, true),
        ("parent desc", OrderBy::Parent, false),
        ("id desc", OrderBy::Id, false),
        ("menu_order asc", OrderBy::MenuOrder, true),
        ("comment_count desc", OrderBy::CommentCount, false),
        ("seeded rand", OrderBy::Seeded(7), false),
    ];
    for (label, by, asc) in orders {
        let query = PostQuery {
            order: vec![(by, asc)],
            ..base()
        };
        same_found(&db, &query, None, label).await;
    }
    let by_type = PostQuery {
        order: vec![(OrderBy::Type, true), (OrderBy::Id, true)],
        ..base()
    };
    same_found(&db, &by_type, None, "type then id").await;
    let included = PostQuery {
        include: Some(vec![990_103, 990_101, 990_102]),
        order: vec![(OrderBy::Included, true)],
        ..base()
    };
    same_found(&db, &included, None, "included order").await;
    let by_parents = PostQuery {
        parents: vec![2, 990_101, 0],
        order: vec![(OrderBy::Parents, true)],
        ..base()
    };
    same_found(&db, &by_parents, None, "parents order").await;
    let by_names = PostQuery {
        names: vec![
            "lamp-shade".into(),
            "lantern-bright".into(),
            "bright-oil".into(),
        ],
        order: vec![(OrderBy::Names, true)],
        ..base()
    };
    same_found(&db, &by_names, None, "names order").await;
    let rank_meta = Some(MetaQuery {
        any: false,
        clauses: vec![Clause::One(MetaClause {
            key: "_rank".into(),
            test: MetaTest::Exists,
            cast: MetaCast::Char,
        })],
    });
    for (label, by) in [
        ("meta text", OrderBy::Meta(0)),
        ("meta number", OrderBy::MetaNumber(0)),
    ] {
        let query = PostQuery {
            meta: rank_meta.clone(),
            order: vec![(by, true)],
            ..base()
        };
        assert_eq!(same_found(&db, &query, None, label).await.1, 3);
    }
    // `RAND()` is non-deterministic, so compare the set of IDs and total.
    let random = PostQuery {
        order: vec![(OrderBy::Random, true)],
        ..base()
    };
    let (rand_posts, rand_total) = db.main_posts_found(&random, None).await.unwrap();
    let mut rand_ids: Vec<u64> = rand_posts.iter().map(|post| post.id).collect();
    rand_ids.sort_unstable();
    assert_eq!(rand_ids, [990_101, 990_102, 990_103]);
    assert_eq!(rand_total, 3);

    // Paging: second page, partial last page, page past the end, limit 0, no match.
    for (label, limit, offset) in [
        ("page 1", 2, 0),
        ("second page", 2, 2),
        ("middle page", 1, 1),
        ("past the end", 2, 10),
        ("limit zero", 0, 0),
    ] {
        let query = PostQuery {
            limit,
            offset,
            ..base()
        };
        assert_eq!(same_found(&db, &query, None, label).await.1, 3);
    }
    let none = PostQuery {
        search: vec!["nothingmatches".into()],
        sentence: "nothingmatches".into(),
        ..base()
    };
    let found = same_found(&db, &none, None, "no match").await;
    assert_eq!(found, (Vec::new(), 0));

    // Sticky posts: on page, missing from page, unmatched, excluded, and with no match.
    for (label, query) in [
        (
            "sticky on page",
            PostQuery {
                sticky: vec![990_102],
                ..base()
            },
        ),
        (
            "sticky off page",
            PostQuery {
                limit: 1,
                sticky: vec![990_102],
                ..base()
            },
        ),
        (
            "sticky unmatched",
            PostQuery {
                sticky: vec![990_106],
                ..base()
            },
        ),
        (
            "sticky excluded",
            PostQuery {
                sticky: vec![990_106],
                exclude: vec![990_106],
                ..base()
            },
        ),
        (
            "sticky with no match",
            PostQuery {
                sticky: vec![990_106],
                ..none.clone()
            },
        ),
    ] {
        same_found(&db, &query, None, label).await;
    }

    // Logged in user: all protected, scoped protected, and private posts.
    let all_protected = PostQuery {
        logged_in: true,
        ..base()
    };
    let found = same_found(&db, &all_protected, None, "logged in all").await;
    assert_eq!(found.1, 5);
    let scoped = PostQuery {
        logged_in: true,
        protected: Some(hyscribe_model::ProtectedPosts {
            author: 1,
            types: vec!["page".into()],
        }),
        ..base()
    };
    let found = same_found(&db, &scoped, None, "logged in scoped").await;
    assert_eq!(found.1, 4);
    let with_private = PostQuery {
        logged_in: true,
        statuses: vec![
            StatusFilter {
                status: "publish".into(),
                author: None,
                post_type: None,
            },
            StatusFilter {
                status: "private".into(),
                author: Some(1),
                post_type: None,
            },
        ],
        ..base()
    };
    let found = same_found(&db, &with_private, None, "logged in private").await;
    assert_eq!(found.1, 6);

    // Extension clauses: duplicate join matches stay repeated and counted twice.
    let inner = commented("wp_", true);
    let (joined, joined_total) = same_found(&db, &base(), Some(&inner), "inner join").await;
    let joined_ids: Vec<u64> = joined.iter().map(|post| post.id).collect();
    assert_eq!(joined_ids, [990_101, 990_102, 990_101]);
    assert_eq!(joined_total, 3);
    let paged_join = PostQuery {
        limit: 2,
        offset: 1,
        ..base()
    };
    let (joined_page, joined_page_total) =
        same_found(&db, &paged_join, Some(&inner), "inner join paged").await;
    let joined_page_ids: Vec<u64> = joined_page.iter().map(|post| post.id).collect();
    assert_eq!(joined_page_ids, [990_102, 990_101]);
    assert_eq!(joined_page_total, 3);
    let left = commented("wp_", false);
    let found = same_found(&db, &base(), Some(&left), "left join").await;
    assert_eq!(found.1, 1);
    let post_val = hyscribe_phpser::Value::String(b"post".to_vec());
    let posts_only = on_posts(&[("post_type", "=", post_val)]);
    let found = same_found(&db, &base(), Some(&posts_only), "on posts").await;
    assert_eq!(found.1, 2);

    // Without a search, both statements run side by side as before.
    let non_search = PostQuery {
        search: Vec::new(),
        sentence: String::new(),
        search_count: 0,
        order: vec![(OrderBy::Date, false)],
        ..base()
    };
    same_found(&db, &non_search, None, "non search").await;

    // A post deleted between the two statements is left out, repeats stay.
    let wanted = [990_103, 999_999, 990_101, 990_103];
    let fetched = db.posts_by_ids(&wanted).await.unwrap();
    let fetched_ids: Vec<u64> = fetched.iter().map(|post| post.id).collect();
    assert_eq!(fetched_ids, [990_103, 990_101, 990_103]);
    assert!(db.posts_by_ids(&[]).await.unwrap().is_empty());

    // Small scan limits: exact cap, one past, several past, and page past cap.
    for (label, query, max) in [
        ("exact cap", all_protected.clone(), 5),
        ("one past cap", all_protected.clone(), 4),
        ("well past cap", all_protected.clone(), 2),
        (
            "offset equals cap",
            PostQuery {
                limit: 2,
                offset: 2,
                ..all_protected.clone()
            },
            2,
        ),
        (
            "offset past cap",
            PostQuery {
                limit: 2,
                offset: 3,
                ..all_protected.clone()
            },
            2,
        ),
        (
            "page crosses cap within matches",
            PostQuery {
                limit: 2,
                offset: 2,
                ..base()
            },
            3,
        ),
        (
            "page crosses cap past matches",
            PostQuery {
                limit: 2,
                offset: 1,
                ..all_protected.clone()
            },
            2,
        ),
    ] {
        let old = (
            db.main_posts(&query, None).await.unwrap(),
            db.count_main_posts(&query, None).await.unwrap(),
        );
        let new = db.posts_within(&query, None, max).await.unwrap();
        assert_eq!(new, old, "{label}");
    }
}

/// Statement counts and object cache keeping and invalidation for searches.
#[tokio::test]
async fn main_posts_found_statement_counts_and_cache() {
    let _one = crate::write::tests::ONE_AT_A_TIME.lock().await;
    let _turn = hyscribe_testkit::writes::turn().await;
    let config = Database {
        name: "wordpress_saves".into(),
        ..fixture_config()
    };
    let (db, writer) = cache::checks::saves(cache::checks::on(1 << 20)).await;
    insert_search_fixture(&writer, &config).await;
    db.flush();

    let fresh = || Db {
        site: Arc::new(cache::Site::new(cache::checks::on(1 << 20))),
        ..db.clone()
    };
    let search = PostQuery {
        post_types: vec!["post".into(), "page".into()],
        search: vec!["lantern".into()],
        sentence: "lantern".into(),
        search_count: 1,
        order: vec![(OrderBy::Relevance, false), (OrderBy::Date, false)],
        limit: 2,
        offset: 0,
        ..PostQuery::default()
    };

    // Matching search: one ID scan and one by-ID read, no COUNT(*).
    let probe = fresh();
    let (page1, total) = probe.main_posts_found(&search, None).await.unwrap();
    assert_eq!((page1.len(), total), (2, 3));
    let stats = probe.cache_stats();
    assert_eq!((stats.misses, stats.hits, stats.entries), (2, 0, 2));
    // Page 2 reuses the cached ID scan and only reads its ID by key.
    let p2 = PostQuery {
        offset: 2,
        ..search.clone()
    };
    let (page2, total2) = probe.main_posts_found(&p2, None).await.unwrap();
    assert_eq!((page2.len(), total2), (1, 3));
    let stats = probe.cache_stats();
    assert_eq!((stats.misses, stats.hits, stats.entries), (3, 1, 3));
    // Repeating page 1 hits both cached statements.
    probe.main_posts_found(&search, None).await.unwrap();
    let stats = probe.cache_stats();
    assert_eq!((stats.misses, stats.hits), (3, 3));
    // `count_main_posts` was never run, so asking for it now misses.
    let counted = probe.count_main_posts(&search, None).await.unwrap();
    assert_eq!(counted, 3);
    assert_eq!(probe.cache_stats().misses, 4);

    // No match and page past the end run only the single ID scan.
    let none = PostQuery {
        search: vec!["nothingmatches".into()],
        sentence: "nothingmatches".into(),
        ..search.clone()
    };
    let probe = fresh();
    let found = probe.main_posts_found(&none, None).await.unwrap();
    assert_eq!(found, (Vec::new(), 0));
    assert_eq!(probe.cache_stats().misses, 1);

    let past = PostQuery {
        offset: 10,
        ..search.clone()
    };
    let probe = fresh();
    let found = probe.main_posts_found(&past, None).await.unwrap();
    assert_eq!(found, (Vec::new(), 3));
    assert_eq!(probe.cache_stats().misses, 1);

    // Exact cap stays on the single-scan path (2 statements); over cap falls
    // back (3 statements); offset at or past cap skips the scan (2 statements).
    let probe = fresh();
    let found = probe.posts_within(&search, None, 3).await.unwrap();
    assert_eq!(found.1, 3);
    assert_eq!(probe.cache_stats().misses, 2);

    let five = PostQuery {
        logged_in: true,
        ..search.clone()
    };
    let probe = fresh();
    let found = probe.posts_within(&five, None, 2).await.unwrap();
    assert_eq!(found.1, 5);
    assert_eq!(probe.cache_stats().misses, 3);

    for offset in [2, 3] {
        let probe = fresh();
        let paged = PostQuery {
            offset,
            ..five.clone()
        };
        let found = probe.posts_within(&paged, None, 2).await.unwrap();
        assert_eq!(found.1, 5);
        assert_eq!(probe.cache_stats().misses, 2, "offset {offset}");
    }

    // Without a search, both statements run even when nothing matches, and
    // `count_main_posts` hits the cached count afterwards.
    let empty = PostQuery {
        post_types: vec!["post".into()],
        authors: vec![999],
        limit: 2,
        ..PostQuery::default()
    };
    let probe = fresh();
    let found = probe.main_posts_found(&empty, None).await.unwrap();
    assert_eq!(found, (Vec::new(), 0));
    assert_eq!(probe.cache_stats().misses, 2);
    let counted = probe.count_main_posts(&empty, None).await.unwrap();
    assert_eq!(counted, 0);
    assert_eq!(probe.cache_stats().hits, 1);

    // A search with extension join clauses refuses caching the joined ID scan
    // while still caching the by-ID posts lookup under `posts`.
    let inner = commented("wp_", true);
    let joined = Some(&inner);
    let probe = fresh();
    let found = probe.main_posts_found(&search, joined).await.unwrap();
    assert_eq!(found.1, 3);
    let stats = probe.cache_stats();
    assert_eq!((stats.refused, stats.misses, stats.hits), (1, 1, 0));
    probe.main_posts_found(&search, joined).await.unwrap();
    let stats = probe.cache_stats();
    assert_eq!((stats.refused, stats.misses, stats.hits), (2, 1, 1));

    // A commit to `options` keeps both cached statements; one to `posts` drops them.
    let found = db.main_posts_found(&search, None).await.unwrap();
    assert_eq!(found.1, 3);
    let found = db.main_posts_found(&search, None).await.unwrap();
    assert_eq!(found.1, 3);
    let stats = db.cache_stats();
    assert_eq!((stats.misses, stats.hits), (2, 2));
    let mut write = writer.begin().await.unwrap();
    write.update_option("blogname", b"Changed").await.unwrap();
    write.commit().await.unwrap();
    let found = db.main_posts_found(&search, None).await.unwrap();
    assert_eq!(found.1, 3);
    let stats = db.cache_stats();
    assert_eq!((stats.misses, stats.hits), (2, 4));
    let mut write = writer.begin().await.unwrap();
    write.set_post_status(990_101, "trash").await.unwrap();
    write.commit().await.unwrap();
    let (after, total_after) = db.main_posts_found(&search, None).await.unwrap();
    assert_eq!((after.len(), total_after), (2, 2));
    assert!(after.iter().all(|post| post.id != 990_101));
    let stats = db.cache_stats();
    assert_eq!((stats.misses, stats.hits), (4, 4));
}

/// Clauses of the posts whose taxonomy row, or a published child's of
/// `child_type`, is one of `ids`.
fn under(ids: &[i64], child_type: &str) -> hyscribe_sqlcheck::clauses::Clauses {
    use hyscribe_sqlcheck::clauses::{Children, Compare, Operand, Scalar, Spec};
    let read = std::collections::BTreeSet::from(["term_relationships".to_owned()]);
    let none = std::collections::BTreeSet::new();
    let policy = hyscribe_sqlcheck::Policy {
        prefix: "wp_",
        own: &none,
        read: &read,
        write: &none,
        personal: false,
        scopes: &hyscribe_sqlcheck::Scopes::default(),
    };
    let ids = ids.iter().map(|id| Scalar::Int(*id)).collect();
    let conditions = vec![
        (
            "term_taxonomy_id".to_owned(),
            Compare::In,
            Operand::List(ids),
        ),
        (
            "object_id".to_owned(),
            Compare::Greater,
            Operand::One(Scalar::Int(0)),
        ),
    ];
    let table = ("term_relationships", "object_id");
    let children = Children::new(table, conditions, child_type).unwrap();
    let derived = children.join().derived("wp_").unwrap();
    let derived = hyscribe_sqlcheck::check(policy, &derived).unwrap();
    let mut spec = Spec::default();
    spec.children(children, derived).unwrap();
    spec.clauses().unwrap()
}

/// A post is found by its own row, and by a published child's of the type
/// alone, however many children match.
#[tokio::test]
async fn main_posts_are_found_by_their_published_children() {
    let _one = crate::write::tests::ONE_AT_A_TIME.lock().await;
    let (db, writer) = saves().await;
    let part = |id: u32, status: &str| {
        let date = "2026-05-01 00:00:00";
        format!(
            "({id}, 1, '{date}', '{date}', '', '', '', '{status}', 'closed', 'closed', '', \
             'u{id}', '', '', '{date}', '{date}', '', 2, '', 0, 'part', '', 0)"
        )
    };
    let rows = [
        part(990_021, "publish"),
        part(990_022, "publish"),
        part(990_023, "draft"),
    ];
    let statement = format!(
        "INSERT INTO wp_posts VALUES {}; INSERT INTO wp_term_relationships VALUES \
         (990021, 901, 0), (990022, 901, 0), (990023, 902, 0)",
        rows.join(", ")
    );
    sqlx::raw_sql(sqlx::AssertSqlSafe(statement))
        .execute(&writer.pool)
        .await
        .unwrap();
    let ids = async |clauses: hyscribe_sqlcheck::clauses::Clauses| {
        let query = PostQuery {
            post_types: vec!["post".into(), "page".into()],
            limit: 10,
            ..PostQuery::default()
        };
        let posts = db.main_posts(&query, Some(&clauses)).await.unwrap();
        let found = db.count_main_posts(&query, Some(&clauses)).await.unwrap();
        assert_eq!(found, posts.len() as u64);
        let mut ids: Vec<u64> = posts.iter().map(|post| post.id).collect();
        ids.sort_unstable();
        ids
    };
    assert_eq!(ids(under(&[1], "part")).await, [1]);
    assert_eq!(ids(under(&[901], "part")).await, [2]);
    assert_eq!(ids(under(&[1, 901], "part")).await, [1, 2]);
    assert_eq!(ids(under(&[902], "part")).await, Vec::<u64>::new());
    assert_eq!(ids(under(&[901], "other")).await, Vec::<u64>::new());
}

/// A table read by the rows its grant names keeps their keys bound, in a join
/// and in a condition on children.
#[tokio::test]
async fn main_posts_read_a_table_by_its_granted_rows() {
    use hyscribe_sqlcheck::clauses::{Children, Compare, Join, Operand, Scalar, Spec};
    let db = fixture().await;
    let (read, none) = (["postmeta".to_owned()].into(), Default::default());
    let scopes = hyscribe_sqlcheck::Scopes {
        meta_read: ["_wp_page_template".to_owned()].into(),
        ..Default::default()
    };
    let policy = hyscribe_sqlcheck::Policy {
        prefix: "wp_",
        own: &none,
        read: &read,
        write: &none,
        personal: false,
        scopes: &scopes,
    };
    let checked =
        |join: &Join| hyscribe_sqlcheck::check(policy, &join.derived("wp_").unwrap()).unwrap();
    let query = PostQuery {
        post_types: vec!["post".into(), "page".into()],
        limit: 10,
        ..PostQuery::default()
    };
    for (key, found) in [("_wp_page_template", &[2][..]), ("_edit_last", &[])] {
        let of = Operand::One(Scalar::Text(key.into()));
        let conditions = vec![("meta_key".to_owned(), Compare::Equal, of)];
        let children = Children::new(("postmeta", "post_id"), conditions, "part").unwrap();
        let read = ["meta_value".to_owned()];
        let join = Join::new(("postmeta", "m", "post_id"), &read, JoinKind::Inner).unwrap();
        let mut spec = Spec::default();
        let derived = checked(&join);
        assert!(!derived.params().is_empty());
        spec.join(0, join, derived).unwrap();
        let derived = checked(children.join());
        spec.children(children, derived).unwrap();
        let clauses = spec.clauses().unwrap();
        let posts = db.main_posts(&query, Some(&clauses)).await.unwrap();
        let ids: Vec<u64> = posts.iter().map(|post| post.id).collect();
        assert_eq!(ids, found, "{key}");
        let count = db.count_main_posts(&query, Some(&clauses)).await.unwrap();
        assert_eq!(count, found.len() as u64);
    }
}

/// A `tax_query` by `term_taxonomy_id` reads the relationships alone.
#[tokio::test]
async fn term_taxonomy_ids_filter_posts() {
    let db = fixture().await;
    let by = |ids: Vec<u64>, exclude| PostQuery {
        post_types: vec!["post".into(), "page".into()],
        term_taxonomy_ids: vec![(ids, exclude)],
        limit: 10,
        ..PostQuery::default()
    };
    let ids = async |query: PostQuery| {
        let posts = db.posts(&query).await.unwrap();
        posts.iter().map(|post| post.id).collect::<Vec<_>>()
    };
    assert_eq!(ids(by(vec![1], false)).await, [1]);
    assert_eq!(ids(by(vec![1], true)).await, [2]);
    assert_eq!(ids(by(Vec::new(), false)).await, Vec::<u64>::new());
    assert_eq!(ids(by(Vec::new(), true)).await.len(), 2);
}

/// Where a search's time goes, over 5,000 added posts of about 2 KB; the
/// rows are deleted after. `cargo test --release -p hyscribe-db --lib --
/// --ignored --nocapture search_costs`.
#[tokio::test]
#[ignore = "a measurement, not a check"]
async fn search_costs() {
    let db = fixture().await;
    let writer = crate::statement::tests::writer().await;
    sqlx::raw_sql(
        "INSERT INTO wp_posts (post_author, post_date, post_date_gmt, post_content, post_title, \
         post_excerpt, post_status, post_name, to_ping, pinged, post_content_filtered, post_type, \
         post_modified, post_modified_gmt) \
         SELECT 1, NOW() - INTERVAL seq MINUTE, NOW() - INTERVAL seq MINUTE, \
         CONCAT('<!-- wp:paragraph --><p>post ', seq, ' ', REPEAT('lorem ipsum dolor sit amet ', 70), \
         '</p><!-- /wp:paragraph -->'), CONCAT('Cost post ', seq), '', 'publish', \
         CONCAT('cost-post-', seq), '', '', '', 'post', NOW(), NOW() FROM \
         (WITH d (d) AS (SELECT 0 UNION ALL SELECT 1 UNION ALL SELECT 2 UNION ALL SELECT 3 \
         UNION ALL SELECT 4 UNION ALL SELECT 5 UNION ALL SELECT 6 UNION ALL SELECT 7 \
         UNION ALL SELECT 8 UNION ALL SELECT 9) \
         SELECT a.d + 10 * b.d + 100 * c.d + 1000 * e.d + 1 AS seq FROM d a, d b, d c, d e) n \
         WHERE seq <= 5000",
    )
    .execute(&writer.pool)
    .await
    .unwrap();
    let runs = 20u32;
    let home = PostQuery {
        post_types: vec!["post".into()],
        limit: 10,
        order: vec![(OrderBy::Date, false)],
        ..PostQuery::default()
    };
    let search = |text: &str| PostQuery {
        post_types: vec!["post".into(), "page".into()],
        search: text.split(' ').map(String::from).collect(),
        sentence: text.into(),
        search_count: text.split(' ').count(),
        order: vec![(OrderBy::Relevance, false), (OrderBy::Date, false)],
        limit: 10,
        ..PostQuery::default()
    };
    for (name, query) in [("home", home), ("search post 42", search("post 42"))] {
        let started = std::time::Instant::now();
        for _ in 0..runs {
            db.posts(&query).await.unwrap();
        }
        println!("{name} posts: {:?}", started.elapsed() / runs);
        let started = std::time::Instant::now();
        for _ in 0..runs {
            db.count_posts(&query).await.unwrap();
        }
        println!("{name} count: {:?}", started.elapsed() / runs);
        let started = std::time::Instant::now();
        for _ in 0..runs {
            let (a, b) = tokio::join!(db.posts(&query), db.count_posts(&query));
            a.unwrap();
            b.unwrap();
        }
        println!("{name} both at once: {:?}", started.elapsed() / runs);
        println!("{}", posts_sql(&query).text);
    }
    sqlx::raw_sql("DELETE FROM wp_posts WHERE post_name LIKE 'cost-post-%'")
        .execute(&writer.pool)
        .await
        .unwrap();
}

/// The metadata cache rows of a user, in ID order, as the writer reads them.
#[tokio::test]
async fn object_meta_reads_a_users_rows() {
    let db = Db::connect(&fixture_config()).await.unwrap();
    let meta = db.object_meta(crate::write::Meta::User, 1).await.unwrap();
    assert_eq!(meta[0], (b"nickname".to_vec(), Some(b"admin".to_vec())));
    assert_eq!(meta.len(), 16);
    assert!(
        db.object_meta(crate::write::Meta::User, 999_999)
            .await
            .unwrap()
            .is_empty()
    );
}

/// Metadata rows are not read from tables that are not there.
#[tokio::test]
async fn object_meta_ends_with_the_databases_error() {
    let mut config = fixture_config();
    config.prefix = Prefix::new("missing_").unwrap();
    let db = Db::connect(&config).await.unwrap();
    let err = db
        .object_meta(crate::write::Meta::User, 1)
        .await
        .unwrap_err();
    assert!(err.to_string().contains("missing_"), "{err}");
}

/// Meta rows whose key or value is NULL, which the tables allow: read as
/// `get_metadata()` reads them, a single value like one that is not set.
#[tokio::test]
async fn null_meta_is_read_as_php_reads_it() {
    let _one = crate::write::tests::ONE_AT_A_TIME.lock().await;
    let config = Database {
        name: "wordpress_saves".into(),
        ..fixture_config()
    };
    hyscribe_testkit::writes::load_default_install(&config)
        .await
        .unwrap();
    crate::cache::flush(&config);
    let db = Db::connect(&config).await.unwrap();
    let writer = crate::Writer::open(&config, hyscribe_config::Mode::Primary);
    let writer = writer.await.unwrap().unwrap();
    for sql in [
        "INSERT INTO wp_postmeta (post_id, meta_key, meta_value) VALUES (1, 'k', NULL), \
         (1, 'k', 'v'), (1, NULL, 'x'), (1, NULL, NULL), (1, '_thumbnail_id', NULL), \
         (1, '_thumbnail_id', '7')",
        "INSERT INTO wp_usermeta (user_id, meta_key, meta_value) VALUES (1, 'k', NULL)",
        "INSERT INTO wp_termmeta (term_id, meta_key, meta_value) VALUES (1, 'k', NULL), (1, NULL, 'x')",
        "INSERT INTO wp_commentmeta (comment_id, meta_key, meta_value) VALUES (1, 'k', NULL), (1, NULL, 'x')",
    ] {
        sqlx::query(sql).execute(&writer.pool).await.unwrap();
    }
    let (key, value) = (b"k".to_vec(), Some(b"v".to_vec()));
    assert_eq!(db.post_meta(1, "k").await.unwrap(), None);
    assert_eq!(db.user_meta(1, "k").await.unwrap(), None);
    assert_eq!(db.comment_meta(1, "k").await.unwrap(), None);
    let all = db.post_meta_all(1, "k").await.unwrap();
    assert_eq!(all, [None, value.clone()]);
    let mut posts = db.posts_meta(&[1]).await.unwrap();
    posts.truncate(2);
    assert_eq!(posts, [(1, key.clone(), None), (1, key.clone(), value)]);
    assert_eq!(db.export_thumbnail_ids(&[1]).await.unwrap(), [7]);
    assert_eq!(db.users_meta("k").await.unwrap(), [(1, Vec::new())]);
    let rows = [(key, None), (Vec::new(), Some(b"x".to_vec()))];
    assert_eq!(db.object_meta(crate::Meta::Term, 1).await.unwrap(), rows);
    assert_eq!(db.object_meta(crate::Meta::Comment, 1).await.unwrap(), rows);
    let mut write = writer.begin().await.unwrap();
    for meta in [
        crate::Meta::Post,
        crate::Meta::User,
        crate::Meta::Term,
        crate::Meta::Comment,
    ] {
        assert_eq!(write.meta_value(meta, 1, "k").await.unwrap(), None);
    }
}

/// A key the collation takes for another, by case or a character it ignores,
/// is a key of its own, as in `get_metadata()`.
#[tokio::test]
async fn a_meta_key_is_read_exactly() {
    let _one = crate::write::tests::ONE_AT_A_TIME.lock().await;
    let config = Database {
        name: "wordpress_saves".into(),
        ..fixture_config()
    };
    hyscribe_testkit::writes::load_default_install(&config)
        .await
        .unwrap();
    crate::cache::flush(&config);
    let db = Db::connect(&config).await.unwrap();
    let writer = crate::Writer::open(&config, hyscribe_config::Mode::Primary);
    let writer = writer.await.unwrap().unwrap();
    let kinds = [
        crate::Meta::Post,
        crate::Meta::User,
        crate::Meta::Term,
        crate::Meta::Comment,
    ];
    let mut write = writer.begin().await.unwrap();
    for meta in kinds {
        for (key, value) in [("\u{200b}_k", "hidden"), ("_K", "case")] {
            let added = write.add_meta(meta, 1, key, Some(value.as_bytes())).await;
            added.unwrap();
        }
        assert_eq!(write.meta_value(meta, 1, "_k").await.unwrap(), None);
    }
    write.commit().await.unwrap();
    assert_eq!(db.post_meta(1, "_k").await.unwrap(), None);
    assert_eq!(db.user_meta(1, "_k").await.unwrap(), None);
    assert_eq!(db.comment_meta(1, "_k").await.unwrap(), None);
    assert!(db.post_meta_all(1, "_k").await.unwrap().is_empty());
    let mut write = writer.begin().await.unwrap();
    let own = Some(b"own".to_vec());
    for meta in kinds {
        write.add_meta(meta, 1, "_k", own.as_deref()).await.unwrap();
        write.add_meta(meta, 1, "_k", Some(b"next")).await.unwrap();
        assert_eq!(write.meta_value(meta, 1, "_k").await.unwrap(), own);
    }
    write.commit().await.unwrap();
    assert_eq!(db.post_meta(1, "_k").await.unwrap(), own);
    assert_eq!(db.user_meta(1, "_k").await.unwrap(), own);
    assert_eq!(db.comment_meta(1, "_k").await.unwrap(), own);
    let all = db.post_meta_all(1, "_k").await.unwrap();
    assert_eq!(all, [own, Some(b"next".to_vec())]);
}

/// A meta query takes the rows of its own key alone: not those of a key the
/// collation takes for it by case, an ignored character or a space at its end.
#[tokio::test]
async fn a_meta_query_matches_its_key_exactly() {
    let _one = crate::write::tests::ONE_AT_A_TIME.lock().await;
    let config = Database {
        name: "wordpress_saves".into(),
        ..fixture_config()
    };
    hyscribe_testkit::writes::load_default_install(&config)
        .await
        .unwrap();
    crate::cache::flush(&config);
    let db = Db::connect(&config).await.unwrap();
    let writer = crate::Writer::open(&config, hyscribe_config::Mode::Primary);
    let writer = writer.await.unwrap().unwrap();
    let clause = |test| {
        let one = MetaClause {
            key: "_k\u{e9}".into(),
            test,
            cast: MetaCast::Char,
        };
        move |any| {
            Some(MetaQuery {
                any,
                clauses: vec![Clause::One(one.clone())],
            })
        }
    };
    let posts = async |test| {
        let query = PostQuery {
            post_types: vec!["post".into(), "page".into()],
            meta: clause(test)(false),
            order: vec![(OrderBy::Meta(0), true)],
            limit: 10,
            ..PostQuery::default()
        };
        let found = db.posts(&query).await.unwrap();
        found.iter().map(|post| post.id).collect::<Vec<_>>()
    };
    let users = async |any| {
        let query = UserQuery {
            caps_key: "wp_capabilities".into(),
            meta: clause(MetaTest::Exists)(any),
            ..UserQuery::default()
        };
        db.user_query(&query).await.unwrap().len()
    };
    let mut write = writer.begin().await.unwrap();
    for meta in [crate::Meta::Post, crate::Meta::User] {
        for key in ["\u{200b}_k\u{e9}", "_K\u{e9}", "_ke", "_k\u{e9} "] {
            write.add_meta(meta, 1, key, Some(b"1")).await.unwrap();
        }
    }
    write.commit().await.unwrap();
    let equal = || MetaTest::Is(MetaCompare::Equal, "1".into());
    assert_eq!(posts(MetaTest::Exists).await, []);
    assert_eq!(posts(equal()).await, []);
    assert_eq!(posts(MetaTest::Missing).await.len(), 2);
    assert_eq!((users(false).await, users(true).await), (0, 0));
    let mut write = writer.begin().await.unwrap();
    for (meta, id, value) in [
        (crate::Meta::Post, 1, "3"),
        (crate::Meta::Post, 2, "2"),
        (crate::Meta::User, 1, "1"),
    ] {
        let value = Some(value.as_bytes());
        write.add_meta(meta, id, "_k\u{e9}", value).await.unwrap();
    }
    write.commit().await.unwrap();
    // Sorted by the values of the key itself.
    assert_eq!(posts(MetaTest::Exists).await, [2, 1]);
    assert_eq!(posts(equal()).await, []);
    assert_eq!(posts(MetaTest::Missing).await, []);
    assert_eq!((users(false).await, users(true).await), (1, 1));
}

/// The autoload flag of an option that exists, and none for one that does not.
#[tokio::test]
async fn option_autoload_reads_the_flag() {
    let db = Db::connect(&fixture_config()).await.unwrap();
    let flag = db.option_autoload("blogname").await.unwrap().unwrap();
    assert!(["on", "yes"].contains(&flag.as_str()), "{flag}");
    assert_eq!(db.option_autoload("hyscribe_none").await.unwrap(), None);
}

/// `$wpdb->get_charset_collate()` of the configured `DB_CHARSET`.
#[tokio::test]
async fn charset_collate_follows_the_configuration() {
    let with = async |charset: &str| {
        let config = Database {
            charset: charset.into(),
            ..fixture_config()
        };
        Db::connect(&config).await.unwrap().charset_collate()
    };
    assert_eq!(
        with("utf8mb4").await,
        "DEFAULT CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_520_ci"
    );
    assert_eq!(with("latin1").await, "DEFAULT CHARACTER SET latin1");
}

/// The addresses the configuration sets, by option name, and none for
/// another option or a read connection without them.
#[tokio::test]
async fn db_knows_the_configured_addresses() {
    let urls = vec![("home", "http://h.test".to_string())];
    let db = Db::connect(&fixture_config()).await.unwrap();
    let configured = db.clone().with_urls(urls);
    assert_eq!(configured.configured("home"), Some("http://h.test"));
    assert_eq!(configured.configured("siteurl"), None);
    assert_eq!(db.configured("home"), None);
}

/// A fresh `wordpress_saves` with its reader and writer, apart from the
/// shared read fixture.
async fn saves() -> (Db, Writer) {
    let config = Database {
        name: "wordpress_saves".into(),
        ..fixture_config()
    };
    hyscribe_testkit::writes::load_default_install(&config)
        .await
        .unwrap();
    crate::cache::flush(&config);
    let db = Db::connect(&config).await.unwrap();
    let writer = Writer::open(&config, Mode::Primary).await.unwrap().unwrap();
    (db, writer)
}

/// The changesets the Customizer adopts or offers to restore, by status,
/// author and dismissal.
#[tokio::test]
async fn changesets_are_found_as_the_customizer_picks_them() {
    let _one = crate::write::tests::ONE_AT_A_TIME.lock().await;
    let (db, writer) = saves().await;
    assert!(db.unpublished_changeset().await.unwrap().is_none());
    assert!(db.auto_draft_changeset(1).await.unwrap().is_none());
    let row = |id: u32, author: u32, date: &str, status: &str, kind: &str| {
        format!(
            "({id}, {author}, '{date}', '{date}', '', '', '', '{status}', 'closed', 'closed', '', \
             'u{id}', '', '', '{date}', '{date}', '', 0, '', 0, '{kind}', '', 0)"
        )
    };
    let rows = [
        row(
            990_011,
            2,
            "2026-05-01 00:00:00",
            "draft",
            "customize_changeset",
        ),
        row(
            990_012,
            1,
            "2026-05-02 00:00:00",
            "future",
            "customize_changeset",
        ),
        row(
            990_013,
            1,
            "2026-05-03 00:00:00",
            "publish",
            "customize_changeset",
        ),
        row(990_014, 1, "2026-05-04 00:00:00", "draft", "post"),
        row(
            990_015,
            1,
            "2026-05-05 00:00:00",
            "auto-draft",
            "customize_changeset",
        ),
        row(
            990_016,
            1,
            "2026-05-06 00:00:00",
            "auto-draft",
            "customize_changeset",
        ),
        row(
            990_017,
            2,
            "2026-05-07 00:00:00",
            "auto-draft",
            "customize_changeset",
        ),
    ]
    .join(", ");
    sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
        "INSERT INTO wp_posts (ID, post_author, post_date, post_date_gmt, post_content, \
         post_title, post_excerpt, post_status, comment_status, ping_status, post_password, \
         post_name, to_ping, pinged, post_modified, post_modified_gmt, post_content_filtered, \
         post_parent, guid, menu_order, post_type, post_mime_type, comment_count) VALUES {rows}; \
         INSERT INTO wp_postmeta (post_id, meta_key, meta_value) \
         VALUES (990016, '_customize_restore_dismissed', '1');"
    )))
    .execute(&writer.pool)
    .await
    .unwrap();
    db.site.flushed();
    let unpublished = db.unpublished_changeset().await.unwrap().map(|p| p.id);
    let offered = db.auto_draft_changeset(1).await.unwrap().map(|p| p.id);
    let other = db.auto_draft_changeset(2).await.unwrap().map(|p| p.id);
    assert_eq!(unpublished, Some(990_012));
    assert_eq!(offered, Some(990_015));
    assert_eq!(other, Some(990_017));
}

/// The attachments marked a custom header of a theme are found for that
/// theme only.
#[tokio::test]
async fn custom_headers_belong_to_their_theme() {
    let _one = crate::write::tests::ONE_AT_A_TIME.lock().await;
    let (db, writer) = saves().await;
    assert!(db.custom_headers("headerless").await.unwrap().is_empty());
    let post = |id: u32, kind: &str, status: &str| {
        format!(
            "({id}, 1, '2026-05-06 07:08:09', '2026-05-06 07:08:09', '', '', '', '{status}', 'open', \
             'closed', '', 'h{id}', '', '', '2026-05-06 07:08:09', '2026-05-06 07:08:09', '', 0, '', \
             0, '{kind}', '', 0)"
        )
    };
    let posts = [
        post(990_001, "attachment", "inherit"),
        post(990_002, "attachment", "publish"),
        post(990_003, "attachment", "inherit"),
        post(990_004, "attachment", "trash"),
        post(990_005, "attachment", "private"),
        post(990_006, "post", "publish"),
    ]
    .join(", ");
    let sql = format!(
        "INSERT INTO wp_posts (ID, post_author, post_date, post_date_gmt, post_content, post_title, \
         post_excerpt, post_status, comment_status, ping_status, post_password, post_name, to_ping, \
         pinged, post_modified, post_modified_gmt, post_content_filtered, post_parent, guid, \
         menu_order, post_type, post_mime_type, comment_count) VALUES {posts}; \
         INSERT INTO wp_postmeta (post_id, meta_key, meta_value) VALUES \
         (990002, '_wp_attachment_is_custom_header', 'headerless'), \
         (990001, '_wp_attachment_is_custom_header', 'headerless'), \
         (990003, '_wp_attachment_is_custom_header', 'other'), \
         (990004, '_wp_attachment_is_custom_header', 'headerless'), \
         (990005, '_wp_attachment_is_custom_header', 'headerless'), \
         (990006, '_wp_attachment_is_custom_header', 'headerless')"
    );
    sqlx::raw_sql(sqlx::AssertSqlSafe(sql))
        .execute(&writer.pool)
        .await
        .unwrap();
    db.site.flushed();
    let found = db.custom_headers("headerless").await.unwrap();
    assert_eq!(found, [990_001, 990_002]);
}

/// What limits leave out is left out of every list and count of comments: by
/// a comment's own column, and by its post's, where leaving posts out keeps a
/// comment of none.
#[tokio::test]
async fn comments_are_listed_and_counted_within_limits() {
    let db = fixture().await;
    use hyscribe_sqlcheck::clauses::{CommentColumn, CommentLimits, Compare, Operand, Scalar};
    let one = |text: &str| Operand::One(Scalar::Text(text.into()));
    let many = |text: &str| Operand::List(vec![Scalar::Text(text.into())]);
    let (own, of_post) = (CommentColumn::Comment, CommentColumn::Post);
    let cases = [
        (own("comment_type"), Compare::Equal, one("comment"), true),
        (own("comment_type"), Compare::NotIn, many("comment"), false),
        (of_post("post_type"), Compare::Equal, one("post"), true),
        (of_post("post_type"), Compare::Equal, one("page"), false),
        (of_post("post_type"), Compare::NotEqual, one("post"), false),
        (of_post("post_type"), Compare::NotEqual, one("page"), true),
        (of_post("post_type"), Compare::NotIn, many("post"), false),
        (of_post("post_type"), Compare::NotIn, many("page"), true),
        (of_post("post_type"), Compare::NotLike, one("po%"), false),
        (of_post("post_type"), Compare::NotLike, one("pa%"), true),
        (
            of_post("post_type"),
            Compare::IsNotNull,
            Operand::Nothing,
            true,
        ),
    ];
    let mut all: Vec<(CommentLimits, bool, String)> = Vec::new();
    for (column, compare, operand, kept) in cases {
        let mut limits = CommentLimits::default();
        let what = format!("{column:?} {compare:?} {operand:?}");
        limits.condition(column, compare, operand).unwrap();
        all.push((limits, kept, what));
    }
    all.push((CommentLimits::nothing(), false, "nothing".into()));
    all.push((CommentLimits::default(), true, "all".into()));
    for (limits, kept, what) in all {
        let db = db.limited(limits);
        let query = CommentQuery::default();
        let posts = PostQuery {
            post_types: vec!["post".into()],
            statuses: vec![StatusFilter {
                status: "publish".into(),
                author: None,
                post_type: None,
            }],
            ..PostQuery::default()
        };
        let found = [
            db.comments(1).await.unwrap().len(),
            db.recent_comments(10).await.unwrap().len(),
            db.comment_query(&query).await.unwrap().len(),
            usize::try_from(db.count_comment_query(&query).await.unwrap()).unwrap(),
            db.feed_comments(None, 10).await.unwrap().len(),
            db.feed_comments(Some(1), 10).await.unwrap().len(),
            db.archive_feed_comments(&posts, 10).await.unwrap().len(),
        ];
        assert_eq!(found, [usize::from(kept); 7], "{what}");
    }
}

/// A comment of no post stays where posts are left out, and not where a post
/// is asked for.
#[tokio::test]
async fn limits_that_leave_posts_out_keep_a_comment_of_none() {
    use hyscribe_sqlcheck::clauses::{CommentColumn, CommentLimits, Compare, Operand, Scalar};
    let _one = crate::write::tests::ONE_AT_A_TIME.lock().await;
    let (db, writer) = saves().await;
    sqlx::raw_sql("UPDATE wp_comments SET comment_post_ID = 0")
        .execute(&writer.pool)
        .await
        .unwrap();
    let text = || Scalar::Text("page".into());
    for (compare, operand, kept) in [
        (Compare::NotEqual, Operand::One(text()), 1),
        (Compare::NotIn, Operand::List(vec![text()]), 1),
        (Compare::NotLike, Operand::One(text()), 1),
        (Compare::Equal, Operand::One(text()), 0),
        (Compare::IsNull, Operand::Nothing, 0),
    ] {
        let mut limits = CommentLimits::default();
        let column = CommentColumn::Post("post_type");
        limits.condition(column, compare, operand).unwrap();
        let counted = db.limited(limits);
        let counted = counted.count_comment_query(&CommentQuery::default()).await;
        assert_eq!(counted.unwrap(), kept, "{compare:?}");
    }
}
