// SPDX-License-Identifier: AGPL-3.0-or-later

//! The write oracle's harness: each port runs as actions over the writer, on
//! the fixture database, in a transaction that is rolled back.

use hyscribe_config::Mode;
use hyscribe_db::{Connection, Db, Write, Writer};
use hyscribe_model::PostQuery;
use hyscribe_phpser::Value;
use hyscribe_testkit::fixture_database;
use hyscribe_testkit::writes::check_writes;

/// An ID no row has: rolled back inserts still move the auto increment
/// counters, so a small one is reached after enough tests (PHP's `HYSCRIBE_MISSING_ID`).
pub(crate) const MISSING: u64 = 1 << 40;

/// The scratch databases, `wordpress_saves` and the copies beside it, which
/// each test that takes one reloads or empties, side by side.
pub(crate) static SAVES: hyscribe_testkit::saves::Saves = hyscribe_testkit::saves::Saves::new();

/// One test at a time, so no test waits on another's locked rows.
pub(crate) static ONE_AT_A_TIME: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

pub(crate) async fn writer() -> Writer {
    Writer::open(&fixture_database(), Mode::Primary)
        .await
        .unwrap()
        .unwrap()
}

/// A connection of the test's own to the fixture database, to write around
/// an action in an outer transaction that is rolled back.
pub(crate) async fn connection() -> Connection {
    let db = fixture_database();
    let options = sqlx::mysql::MySqlConnectOptions::new()
        .host(&db.host)
        .port(db.port)
        .database(&db.name)
        .username(&db.user)
        .password(db.password.expose())
        .charset(&db.charset);
    <Connection as sqlx::Connection>::connect_with(&options)
        .await
        .unwrap()
}

/// The oracle's request: user 1 on PHP's address, now.
pub(crate) fn admin() -> crate::posts::Context {
    crate::posts::Context {
        user: 1,
        can_publish: true,
        home: b"http://127.0.0.1:8081".to_vec(),
        upload_host: b"127.0.0.1:8081".to_vec(),
        unfiltered_html: false,
        is_admin: false,
        constants: hyscribe_config::Constants::default(),
        now: crate::now(),
    }
}

/// A setup that writes nothing.
pub(crate) async fn nothing(_: &mut Write<'_>) {}

/// `text` as a PHP string.
pub(crate) fn text(text: &str) -> Value {
    Value::String(text.as_bytes().to_vec())
}

/// Runs `setup`, then `action`, each as one action, and compares the rows
/// `action` wrote with the golden `name`.
pub(crate) async fn check<T>(
    name: &str,
    setup: impl AsyncFnOnce(&mut Write<'_>) -> T,
    action: impl AsyncFnOnce(&mut Write<'_>, T),
) {
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = writer().await;
    let setup = async |conn: &mut Connection| {
        let mut write = writer.begin_on(conn).await.unwrap();
        let state = setup(&mut write).await;
        write.commit().await.unwrap();
        Ok::<_, String>(state)
    };
    let action = async |conn: &mut Connection, state| {
        let mut write = writer.begin_on(conn).await.unwrap();
        action(&mut write, state).await;
        write.commit().await.unwrap();
        Ok(())
    };
    let report = check_writes(&fixture_database(), name, setup, action).await;
    report.unwrap();
}

/// Runs `test` as one action in a transaction that is rolled back.
pub(crate) async fn rolled_back(test: impl AsyncFnOnce(&mut Write<'_>)) {
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = writer().await;
    let mut write = writer.begin().await.unwrap();
    test(&mut write).await;
}

/// Runs `action` after `setup` with each statement budget from none up,
/// each time in a transaction that is rolled back, until it succeeds:
/// every `?` on its way returns the database's error once.
pub(crate) async fn fails_at_each_step<T>(
    setup: impl AsyncFn(&mut Write<'_>) -> T,
    action: impl AsyncFn(&mut Write<'_>, T) -> Result<(), crate::Error>,
) {
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = writer().await;
    for budget in 0.. {
        let mut write = writer.begin().await.unwrap();
        let state = setup(&mut write).await;
        write.fail_after(budget);
        match action(&mut write, state).await {
            Ok(()) => break,
            // Only the budget may stop it, so a fault that fails every try ends the loop.
            Err(err) => assert!(
                matches!(&err, crate::Error::Db(db) if db.to_string().contains("budget is spent")),
                "{err:?}"
            ),
        }
    }
}

async fn check_read(mut read: crate::Read<'_, '_>) {
    let published = PostQuery {
        limit: 10,
        ..PostQuery::default()
    };
    let none = PostQuery {
        post_types: vec!["none".into()],
        limit: 10,
        ..PostQuery::default()
    };
    let category = hyscribe_model::TermQuery {
        taxonomy: "category".into(),
        ..hyscribe_model::TermQuery::default()
    };
    assert_eq!(read.term_ids(&category).await.unwrap(), [(1, 1)]);
    assert!(read.user_exists(1).await.unwrap());
    assert!(!read.user_exists(MISSING).await.unwrap());
    let posts = read.posts(&published).await.unwrap();
    let mut ids: Vec<u64> = posts.iter().map(|post| post.id).collect();
    ids.sort_unstable();
    assert_eq!(ids, [1, 2]);
    assert!(read.posts(&none).await.unwrap().is_empty());
    assert_eq!(read.count_posts(&published).await.unwrap(), 2);
    assert_eq!(read.count_posts(&none).await.unwrap(), 0);
    let mut allowance = within(std::time::Duration::from_secs(30));
    let posts = read.posts_by(&published, &mut allowance).await.unwrap();
    let mut ids: Vec<u64> = posts.iter().map(|post| post.id).collect();
    ids.sort_unstable();
    assert_eq!(ids, [1, 2]);
    let counted = read.count_posts_by(&published, &mut allowance).await;
    assert_eq!(counted.unwrap(), 2);
    // A post by its ID is read whatever its type and status: 3 is a draft page.
    let draft = read.post(3).await.unwrap().unwrap();
    assert_eq!((draft.id, draft.status.as_str()), (3, "draft"));
    assert_eq!(read.post(MISSING).await.unwrap(), None);
    let collate = "DEFAULT CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_520_ci";
    assert_eq!(read.database(), ("wp_".to_string(), collate.to_string()));
}

/// An allowance of `time` whose request waits for as long as it takes.
fn within(time: std::time::Duration) -> hyscribe_db::Allowance {
    hyscribe_db::Allowance { time, until: None }
}

/// Both `Read::Shadow` and `Read::Action` query posts, count them, check
/// whether a user exists, and report the site's database prefix and
/// character set clause.
#[tokio::test]
async fn read_session_queries_posts_users_and_database() {
    let db = Db::connect(&fixture_database()).await.unwrap();
    check_read(crate::Read::Shadow(&db)).await;
    rolled_back(async |write| {
        check_read(crate::Read::Action(write)).await;
    })
    .await;
}

/// A read session over tables that are not there answers the database's
/// error, for a user and for the user's metadata.
#[tokio::test]
async fn a_read_session_over_missing_tables_fails() {
    let mut config = fixture_database();
    config.prefix = hyscribe_config::Prefix::new("missing_").unwrap();
    let db = Db::connect(&config).await.unwrap();
    let mut read = crate::Read::Shadow(&db);
    let err = read.user_exists(1).await.unwrap_err();
    assert!(err.to_string().contains("missing_"), "{err}");
    let err = read
        .get_metadata(hyscribe_db::Meta::User, 1, "nickname")
        .await
        .unwrap_err();
    assert!(err.to_string().contains("missing_"), "{err}");
    let err = read
        .term_ids(&hyscribe_model::TermQuery::default())
        .await
        .unwrap_err();
    assert!(err.to_string().contains("missing_"), "{err}");
}

/// An extension's query reads the default install's post and page within its
/// time, in a request that writes too, and fails past it.
#[tokio::test]
async fn a_read_session_queries_posts_in_a_time() {
    async fn check(mut read: crate::Read<'_, '_>) {
        let query = PostQuery {
            post_types: vec!["post".into(), "page".into()],
            limit: 10,
            ..PostQuery::default()
        };
        let mut none = within(std::time::Duration::ZERO);
        let mut later = within(std::time::Duration::from_secs(60));
        let posts = read.posts_by(&query, &mut later).await.unwrap();
        let mut ids: Vec<u64> = posts.iter().map(|post| post.id).collect();
        ids.sort_unstable();
        assert_eq!(ids, [1, 2]);
        assert_eq!(read.count_posts_by(&query, &mut later).await.unwrap(), 2);
        assert!(read.posts_by(&query, &mut none).await.is_err());
        assert!(read.count_posts_by(&query, &mut none).await.is_err());
    }
    let db = Db::connect(&fixture_database()).await.unwrap();
    check(crate::Read::Shadow(&db)).await;
    rolled_back(async |write| check(crate::Read::Action(write)).await).await;
}
