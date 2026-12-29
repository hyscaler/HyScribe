// SPDX-License-Identifier: AGPL-3.0-or-later

//! An extension's transaction across its host calls (ADR 0025), over the
//! scratch database.

use std::time::{Duration, Instant};

use hyscribe_write::options::get_option;

use super::*;
use crate::admin::tests::SAVES;

const SHOP: &str = "shop";

const POST: &str = "SELECT ID FROM wp_posts WHERE ID = 1";

/// The option's value as an extension granted it reads it, `locked` or not.
fn read(live: &Live, locked: bool) -> Result<Vec<Vec<Option<Vec<u8>>>>, Unanswered> {
    let lock = if locked { " FOR UPDATE" } else { "" };
    let query = format!("SELECT option_value FROM wp_options WHERE option_name = 'ext'{lock}");
    ran(live, &query)
}

/// The rows of `query`, an extension's that reads posts, writes the option
/// `ext` and owns the table `ext_empty`.
fn ran(live: &Live, query: &str) -> Result<Vec<Vec<Option<Vec<u8>>>>, Unanswered> {
    let own = owned();
    let [posts, options] = ["posts", "options"].map(|name| BTreeSet::from([name.to_string()]));
    let scopes = hyscribe_ext::sql::Scopes {
        options_read: BTreeSet::from(["ext".to_string()]),
        options_write: BTreeSet::from(["ext".to_string()]),
        ..Default::default()
    };
    let policy = hyscribe_ext::sql::Policy {
        prefix: "wp_",
        own: &own,
        read: &posts,
        write: &options,
        personal: false,
        scopes: &scopes,
    };
    let query = hyscribe_ext::sql::Prepared::raw(query).unwrap();
    let checked = hyscribe_ext::sql::check(policy, &query).unwrap();
    let bounds = Bounds {
        time: Duration::from_millis(500),
        rows: 10,
        bytes: 1000,
    };
    live.statement(SHOP, &checked, bounds).map(|rows| rows.rows)
}

fn owned() -> BTreeSet<String> {
    BTreeSet::from(["ext_empty".to_string()])
}

fn set(live: &Live, value: &str) -> Result<bool, String> {
    live.update_option("ext", text(value), None)
}

/// The option as another connection sees it.
async fn kept(writer: &Writer) -> Option<Value> {
    let mut write = writer.begin().await.unwrap();
    found(get_option(&mut write, "ext").await.unwrap())
}

async fn page_view() -> (Arc<Writer>, Arc<Live>) {
    scratch(Theme::new(false), None).await
}

#[tokio::test(flavor = "multi_thread")]
async fn a_page_view_s_calls_are_one_unit_in_a_transaction() {
    let _saves = SAVES.lock().await;
    let (writer, live) = page_view().await;
    let begun = asked(&live, |live| {
        let begun = live.begin(SHOP);
        set(live, "one").unwrap();
        // Both reads are made in the transaction.
        let one = vec![vec![Some(b"one".to_vec())]];
        assert_eq!(read(live, false).unwrap(), one);
        assert_eq!(read(live, true).unwrap(), one);
        begun
    });
    assert_eq!(begun.await, Ok(Begun::Transaction));
    assert_eq!(kept(&writer).await, None);
    asked(&live, |live| live.commit(Begun::Transaction).unwrap()).await;
    assert_eq!(kept(&writer).await, Some(text("one")));
    asked(&live, |live| {
        live.begin(SHOP).unwrap();
        set(live, "two").unwrap();
        live.rollback(Begun::Transaction);
        // Nothing is open: the next write is its own again.
        live.rollback(Begun::Transaction);
        assert_eq!(live.commit(Begun::Transaction), Err(EXPIRED.into()));
        assert_eq!(live.get_option("ext"), Ok(Some(text("one"))));
        set(live, "three").unwrap();
    })
    .await;
    assert_eq!(kept(&writer).await, Some(text("three")));
}

/// Another extension's transaction within it is a savepoint of it: undone
/// alone, and with the whole.
#[tokio::test(flavor = "multi_thread")]
async fn a_transaction_within_another_is_a_savepoint() {
    let _saves = SAVES.lock().await;
    let (writer, live) = page_view().await;
    asked(&live, |live| {
        live.begin(SHOP).unwrap();
        set(live, "one").unwrap();
        assert_eq!(live.begin("other"), Ok(Begun::Savepoint));
        set(live, "two").unwrap();
        live.rollback(Begun::Savepoint);
        assert_eq!(live.get_option("ext"), Ok(Some(text("one"))));
        live.begin("other").unwrap();
        set(live, "three").unwrap();
        live.commit(Begun::Savepoint).unwrap();
        live.commit(Begun::Transaction).unwrap();
    })
    .await;
    assert_eq!(kept(&writer).await, Some(text("three")));
    asked(&live, |live| {
        live.begin(SHOP).unwrap();
        live.begin("other").unwrap();
        set(live, "four").unwrap();
        live.commit(Begun::Savepoint).unwrap();
        live.rollback(Begun::Transaction);
    })
    .await;
    assert_eq!(kept(&writer).await, Some(text("three")));
}

/// Emptying a table of its own commits nothing of another extension's
/// transaction, as PHP's `TRUNCATE` on the one connection would.
#[tokio::test(flavor = "multi_thread")]
async fn an_emptied_table_does_not_commit_another_s_transaction() {
    let _saves = SAVES.lock().await;
    let (writer, live) = page_view().await;
    asked(&live, |live| set(live, "before").unwrap()).await;
    asked(&live, |live| {
        let table = "CREATE TABLE wp_ext_empty (\nid bigint(20) NOT NULL,\nPRIMARY KEY  (id)\n)";
        live.delta(table, &owned()).unwrap();
    })
    .await;
    for prepared in [true, false] {
        asked(&live, move |live| {
            ran(live, "INSERT INTO wp_ext_empty (id) VALUES (1)").unwrap();
            live.begin(SHOP).unwrap();
            set(live, "during").unwrap();
            match prepared {
                true => drop(ran(live, "TRUNCATE TABLE wp_ext_empty").unwrap()),
                false => live.truncate_table("ext_empty").unwrap(),
            }
            let left = ran(live, "SELECT id FROM wp_ext_empty").unwrap();
            assert_eq!(left, Vec::<Vec<_>>::new());
            live.rollback(Begun::Transaction);
        })
        .await;
        assert_eq!(kept(&writer).await, Some(text("before")));
    }
    asked(&live, |live| live.drop_table("ext_empty").unwrap()).await;
}

/// A change of an own table is made, and one that is no change of one is
/// refused as the reader says, whatever the table.
#[tokio::test(flavor = "multi_thread")]
async fn an_own_table_is_changed_or_refused() {
    let _saves = SAVES.lock().await;
    let (_writer, live) = page_view().await;
    asked(&live, |live| {
        let table = "CREATE TABLE wp_ext_empty (\nid bigint(20) NOT NULL,\nPRIMARY KEY  (id)\n)";
        live.delta(table, &owned()).unwrap();
        let add = "ALTER TABLE wp_ext_empty ADD KEY ext_id (id)";
        let time = Duration::from_secs(60);
        assert_eq!(live.alter_table(add, &owned(), time), Ok(()));
        let drop = "ALTER TABLE wp_ext_empty DROP KEY ext_id";
        assert_eq!(live.alter_table(drop, &owned(), time), Ok(()));
        let refused = live.alter_table("DROP TABLE wp_ext_empty", &owned(), time);
        assert!(matches!(refused, Err(Unmade::Invalid(_))), "{refused:?}");
        live.drop_table("ext_empty").unwrap();
    })
    .await;
}

/// A transaction left alone is undone at its time, its locks gone with it;
/// nothing runs after it until its extension ends it.
#[tokio::test(flavor = "multi_thread")]
async fn a_transaction_is_undone_at_its_time() {
    let _saves = SAVES.lock().await;
    let (writer, live) = page_view().await;
    asked(&live, |live| set(live, "zero").unwrap()).await;
    // The first's end leaves one opened after it open.
    asked(&live, |live| {
        live.begin(SHOP).unwrap();
        live.commit(Begun::Transaction).unwrap();
    })
    .await;
    tokio::time::sleep(TRANSACTION / 2).await;
    asked(&live, |live| {
        live.begin(SHOP).unwrap();
        set(live, "one").unwrap();
    })
    .await;
    tokio::time::sleep(TRANSACTION * 3 / 4).await;
    asked(&live, |live| set(live, "two").unwrap()).await;
    let mut write = writer.begin().await.unwrap();
    let waited = Instant::now();
    update_option(&mut write, "ext", &text("other"), None)
        .await
        .unwrap();
    assert!(waited.elapsed() < TRANSACTION, "its locks are gone");
    write.commit().await.unwrap();
    asked(&live, |live| {
        assert_eq!(set(live, "three"), Err(EXPIRED.into()));
        assert_eq!(live.get_transient("ext", false), Err(EXPIRED.into()));
        assert!(matches!(read(live, false), Err(Unanswered::Failed(why)) if why == EXPIRED));
        assert_eq!(live.begin("other"), Err(EXPIRED.into()));
        assert_eq!(live.commit(Begun::Transaction), Err(EXPIRED.into()));
        assert_eq!(live.get_option("ext"), Ok(Some(text("other"))));
    })
    .await;
}

/// A call that waits for another's lock past the transaction's time ends
/// with it.
#[tokio::test(flavor = "multi_thread")]
async fn a_call_waits_no_longer_than_its_transaction() {
    let _saves = SAVES.lock().await;
    let (writer, live) = page_view().await;
    asked(&live, |live| set(live, "zero").unwrap()).await;
    let mut write = writer.begin().await.unwrap();
    update_option(&mut write, "ext", &text("other"), None)
        .await
        .unwrap();
    let waited = Instant::now();
    asked(&live, |live| {
        live.begin(SHOP).unwrap();
        assert_eq!(set(live, "one"), Err(EXPIRED.into()));
        assert_eq!(set(live, "two"), Err(EXPIRED.into()));
        live.rollback(Begun::Transaction);
    })
    .await;
    assert!(waited.elapsed() < TRANSACTION * 3);
    write.commit().await.unwrap();
    assert_eq!(kept(&writer).await, Some(text("other")));
}

/// Stands in for an extension of an action that writes in a transaction.
struct Writing(Arc<Live>, Arc<Live>);

impl Dispatch for Writing {
    fn attached(&self, hook: &str) -> bool {
        hook == "ext_probe"
    }

    fn filter(&self, _: &str, value: Value, _: &[Value]) -> Value {
        value
    }

    fn action(&self, _: &str, _: &[Value]) {
        let live = &self.0;
        assert_eq!(live.begin(SHOP), Ok(Begun::Savepoint));
        set(live, "one").unwrap();
        live.commit(Begun::Savepoint).unwrap();
        live.begin(SHOP).unwrap();
        set(live, "two").unwrap();
        assert_eq!(self.1.get_option("ext"), Ok(Some(text("two"))));
        live.rollback(Begun::Savepoint);
    }
}

/// In an action the transaction is the action's savepoint, kept only when
/// the action is.
#[tokio::test(flavor = "multi_thread")]
async fn a_transaction_in_an_action_is_a_savepoint_of_it() {
    let _saves = SAVES.lock().await;
    let (writer, live) = scratch(Theme::new(false), Some(posting())).await;
    let reader = Arc::new(reading(Viewer::default(), None, None).await);
    for keep in [false, true] {
        let dispatch: Arc<dyn Dispatch> = Arc::new(Writing(live.clone(), reader.clone()));
        let mut write = writer.begin().await.unwrap();
        hyscribe_model::hooks::within(Some(dispatch), async {
            hyscribe_write::actions::do_action(&mut write, "ext_probe", Vec::new());
        })
        .await;
        let one = get_option(&mut write, "ext").await.unwrap();
        assert_eq!(one, text("one"));
        if keep {
            write.commit().await.unwrap();
        } else {
            drop(write);
        }
        assert_eq!(kept(&writer).await, keep.then(|| text("one")));
    }
}

/// None opens where nothing can be written, nor for an extension whose
/// account could not be made; its statements stay refused in another's.
#[tokio::test(flavor = "multi_thread")]
async fn a_transaction_needs_a_writer_and_an_account() {
    let _saves = SAVES.lock().await;
    let (writer, live) = page_view().await;
    let root = Database {
        user: "root".into(),
        password: Secret::new("reference-only"),
        ..saves()
    };
    let as_root = Writer::open(&root, Mode::Primary).await.unwrap().unwrap();
    let accounts = Arc::new(as_root.accounts(&root).await.unwrap());
    let reader = reader().await;
    let other = async |writer, accounts| {
        let Live(_, outbound, theme, fields, viewer, ..) = &*live;
        assert!(outbound.is_none());
        Arc::new(Live(
            Through::Own(writer, reader.clone(), accounts, Handle::current()),
            None,
            theme.clone(),
            fields.clone(),
            viewer.clone(),
            None,
            None,
            Arc::default(),
            None,
            live.9.clone(),
            None,
            None,
        ))
    };
    let read_only = other(None, None).await;
    let refused = asked(&read_only, |live| {
        (
            live.begin(SHOP),
            read(live, false).is_ok(),
            read(live, true),
        )
    });
    let (begun, reads, locks) = refused.await;
    assert_eq!((begun, reads), (Err(READ_ONLY.into()), true));
    assert!(matches!(locks, Err(Unanswered::Failed(why)) if why == READ_ONLY));
    let unmade = other(Some(writer), Some(accounts)).await;
    let begun = asked(&unmade, |live| live.begin(SHOP)).await;
    assert_eq!(begun, Err(NO_ACCOUNT.into()));
    asked(&live, |live| live.begin("other").unwrap()).await;
    let refused = asked(&unmade, |live| ran(live, POST)).await;
    assert!(matches!(refused, Err(Unanswered::Failed(why)) if why == NO_ACCOUNT));
    asked(&live, |live| live.rollback(Begun::Transaction)).await;
}

/// With accounts on, a statement of an extension outside the open
/// transaction is refused, as there it would run as the main account; in a
/// transaction of its own, a savepoint of that one, it runs in it.
#[tokio::test(flavor = "multi_thread")]
async fn another_s_transaction_takes_no_statement_from_outside_it() {
    let _saves = SAVES.lock().await;
    let (writer, live) = page_view().await;
    let root = Database {
        user: "root".into(),
        password: Secret::new("reference-only"),
        ..saves()
    };
    let as_root = Writer::open(&root, Mode::Primary).await.unwrap().unwrap();
    let accounts = Arc::new(as_root.accounts(&root).await.unwrap());
    let posts = ["posts".to_string()];
    for slug in [SHOP, "other"] {
        let granted = hyscribe_db::Granted {
            own: &[],
            read: &posts,
            write: &[],
            personal: false,
        };
        let password = Ok(format!("{slug}-drawn-password"));
        accounts.grant(slug, password, granted).await.unwrap();
    }
    let Live(_, _, theme, fields, viewer, ..) = &*live;
    let through = Through::Own(
        Some(writer),
        reader().await,
        Some(accounts.clone()),
        Handle::current(),
    );
    let live = Arc::new(Live(
        through,
        None,
        theme.clone(),
        fields.clone(),
        viewer.clone(),
        None,
        None,
        Arc::default(),
        None,
        live.9.clone(),
        None,
        None,
    ));
    let seen = asked(&live, |live| {
        let alone = ran(live, POST).is_ok();
        live.begin("other").unwrap();
        let outside = ran(live, POST);
        assert_eq!(live.begin(SHOP), Ok(Begun::Savepoint));
        let within = ran(live, POST).is_ok();
        live.commit(Begun::Savepoint).unwrap();
        let left = ran(live, POST);
        live.rollback(Begun::Transaction);
        (alone, outside, within, left, ran(live, POST).is_ok())
    });
    let (alone, outside, within, left, after) = seen.await;
    assert_eq!((alone, within, after), (true, true, true));
    for refused in [outside, left] {
        assert!(matches!(refused, Err(Unanswered::Failed(why)) if why == ELSEWHERE));
    }
    for slug in [SHOP, "other"] {
        accounts.remove(slug).await.unwrap();
    }
}

/// Reads look into a transaction only while one is open, or lost.
#[test]
fn no_open_transaction_holds_a_written_table() {
    use hyscribe_db::Holder as _;
    let lent = |opened: Opened| Lent {
        opened: Arc::new(std::sync::Mutex::new(opened)),
        beside: std::sync::Mutex::default(),
    };
    assert!(!lent(Opened::Closed).wrote(Tables::ALL));
    // A lost one is handed to no read, and stays lost.
    let lost = lent(Opened::Lost);
    assert!(lost.take().is_none());
    lost.give(None);
    assert!(lost.wrote(Tables::ALL));
}

/// WordPress's own functions tell an extension what it wrote in its open
/// transaction; undone, they tell what the site has.
#[tokio::test(flavor = "multi_thread")]
async fn the_reads_of_wordpress_s_functions_see_the_open_transaction() {
    let _saves = SAVES.lock().await;
    let site = crate::tests::classic::site_on(&saves(), "").await;
    let theme = Theme::new(false);
    theme.read_from(&site);
    let (_writer, live) = scratch(theme, Some(posting())).await;
    let told = |live: &Live| {
        let get = |name: &str, args: &[Value]| {
            let call = hyscribe_ext::ContextCall::Get(name.into(), args.to_vec());
            live.context(&call, &|kind| kind == "post")
        };
        let title = [text("post_title"), Value::Int(1)];
        (
            get("get_post_field", &title),
            get(
                "get_the_author_meta",
                &[text("display_name"), Value::Int(1)],
            ),
        )
    };
    let before = asked(&live, told).await;
    let seen = asked(&live, move |live| {
        live.begin(SHOP).unwrap();
        let untouched = told(live);
        let title = hyscribe_phpser::json_decode(br#"{"ID":1,"post_title":"Within"}"#).unwrap();
        let post = SavedPost {
            post_type: "post".into(),
            registered: None,
            publish: true,
            category: None,
            tags: None,
            terms: Vec::new(),
        };
        live.update_post(&title, &post).unwrap();
        let fields = [("display_name".to_string(), "Within".to_string())];
        assert_eq!(live.update_user(1, &fields), Ok(Ok(1)));
        let within = told(live);
        live.rollback(Begun::Transaction);
        (untouched, within, told(live))
    });
    let (untouched, within, after) = seen.await;
    assert_eq!(untouched, before);
    assert_eq!(within, (Ok(text("Within")), Ok(text("Within"))));
    assert_eq!(after, before);
}

/// Creates `wp_ext_empty` with rows `(1, 1)` and `(2, 1)` for lock tests.
async fn make_locked_table(live: &Arc<Live>) {
    asked(live, |live| {
        let table = "CREATE TABLE wp_ext_empty (\nid bigint(20) NOT NULL,\nn bigint(20) NOT NULL,\nPRIMARY KEY  (id)\n)";
        live.delta(table, &owned()).unwrap();
        ran(live, "INSERT INTO wp_ext_empty (id, n) VALUES (1, 1)").unwrap();
        ran(live, "INSERT INTO wp_ext_empty (id, n) VALUES (2, 1)").unwrap();
    })
    .await;
}

/// Reads row `id = 1` with `FOR UPDATE NOWAIT` on a fresh connection,
/// confirming no lock or uncommitted change remains on the server.
async fn assert_row_one_free() {
    use sqlx::Connection as _;
    let mut check = crate::admin::media::tests::connect(&saves()).await;
    let sql = "SELECT n FROM wp_ext_empty WHERE id = 1 FOR UPDATE NOWAIT";
    let query = sqlx::query_scalar::<_, i64>(sql);
    let value = query.fetch_one(&mut check).await;
    let _ = check.close().await;
    assert_eq!(
        value.unwrap(),
        1,
        "row 1 lock or dirty write left on server"
    );
}

/// A transaction whose call is over before its `COMMIT` has let its locks go
/// once `commit` returns: looked at from another thread while this runtime's
/// only one waits, so nothing left for later has run.
#[tokio::test]
async fn a_late_commit_returns_after_its_rollback() {
    let _saves = SAVES.lock().await;
    let (writer, _live) = page_view().await;
    for shared in [false, true] {
        let tx = if shared {
            let time = Duration::from_secs(5);
            let open = Open::begin(writer.clone(), time).await.unwrap();
            let lock = async |write: &mut Write<'_>| {
                write.update_option("blogname", b"late").await.unwrap();
            };
            Pending::Open(open.run(lock).await.unwrap())
        } else {
            let mut write = writer.begin().await.unwrap();
            write.update_option("blogname", b"late").await.unwrap();
            Pending::Write(write)
        };
        let late = commit(Some(Instant::now()), tx).await;
        assert_eq!(
            late.unwrap_err().to_string(),
            DbError::out_of_time().to_string()
        );
        // Each test thread has a scratch database of its own.
        let db = saves();
        let free = std::thread::spawn(move || {
            use sqlx::Connection as _;
            let mut runtime = tokio::runtime::Builder::new_current_thread();
            let runtime = runtime.enable_all().build().unwrap();
            runtime.block_on(async {
                let mut check = crate::admin::media::tests::connect(&db).await;
                let sql = "SELECT CAST(option_value AS CHAR) FROM wp_options \
                           WHERE option_name = 'blogname' FOR UPDATE NOWAIT";
                let name = sqlx::query_scalar::<_, String>(sql);
                let name = name.fetch_one(&mut check).await;
                let _ = check.close().await;
                name
            })
        });
        assert_ne!(free.join().unwrap().unwrap(), "late");
    }
}

/// A locked write stopped by a call's deadline ends on the server (both on the
/// main writer and on an extension's own database account) so its row lock is
/// free on a second connection immediately after the call, on MariaDB and MySQL.
#[tokio::test(flavor = "multi_thread")]
async fn a_locked_write_at_the_call_deadline_frees_its_lock() {
    use sqlx::Connection as _;
    let _saves = SAVES.lock().await;
    let (writer, live) = page_view().await;
    make_locked_table(&live).await;

    // A fast write commits and a failing write rolls back inside a deadline.
    asked(&live, |live| {
        let until = Instant::now() + Duration::from_secs(2);
        hyscribe_ext::within_deadline(until, || {
            assert_eq!(set(live, "fast"), Ok(true));
            assert!(live.update_option("alloptions", text("x"), None).is_err());
        });
    })
    .await;
    assert_eq!(kept(&writer).await, Some(text("fast")));

    // Grant the extension's own account before `holder` opens its transaction.
    let root = Database {
        user: "root".into(),
        password: Secret::new("reference-only"),
        ..saves()
    };
    let as_root = Writer::open(&root, Mode::Primary).await.unwrap().unwrap();
    let accounts = Arc::new(as_root.accounts(&root).await.unwrap());
    let own_tables = ["ext_empty".to_string()];
    let granted = hyscribe_db::Granted {
        own: &own_tables,
        read: &[],
        write: &[],
        personal: false,
    };
    accounts
        .grant(SHOP, Ok("shop-drawn-password".into()), granted)
        .await
        .unwrap();
    let Live(_, _, theme, fields, viewer, ..) = &*live;
    let own_live = Arc::new(Live(
        Through::Own(
            Some(writer),
            reader().await,
            Some(accounts.clone()),
            Handle::current(),
        ),
        None,
        theme.clone(),
        fields.clone(),
        viewer.clone(),
        None,
        None,
        Arc::default(),
        None,
        Arc::default(),
        None,
        None,
    ));

    // Hold locks on the `ext` option and row 2 of `wp_ext_empty`.
    let mut holder = crate::admin::media::tests::connect(&saves()).await;
    sqlx::raw_sql("BEGIN").execute(&mut holder).await.unwrap();
    let hold_opt = "UPDATE wp_options SET option_value = 'held' WHERE option_name = 'ext'";
    sqlx::raw_sql(hold_opt).execute(&mut holder).await.unwrap();
    let hold_row = "UPDATE wp_ext_empty SET n = 2 WHERE id = 2";
    sqlx::raw_sql(hold_row).execute(&mut holder).await.unwrap();

    // 1. Locked option write on the main writer cuts via Open::run_until.
    let started = Instant::now();
    let cut = asked(&live, |live| {
        let until = Instant::now() + Duration::from_millis(150);
        hyscribe_ext::within_deadline(until, || set(live, "blocked"))
    })
    .await;
    assert_eq!(cut, Err(DbError::out_of_time().to_string()));
    assert!(started.elapsed() < Duration::from_secs(2));

    // 2. Locked SQL UPDATE on the main writer frees row 1 on the server.
    let update = "UPDATE wp_ext_empty SET n = 9 WHERE id >= 1 ORDER BY id ASC";
    let started = Instant::now();
    let cut = asked(&live, move |live| {
        let until = Instant::now() + Duration::from_millis(150);
        hyscribe_ext::within_deadline(until, || ran(live, update))
    })
    .await;
    assert!(cut.is_err(), "{cut:?}");
    assert!(started.elapsed() < Duration::from_secs(2));
    assert_row_one_free().await;

    // 3. Extension's own database account (db.extension -> watched + KILL QUERY).
    let started = Instant::now();
    let cut = asked(&own_live, move |live| {
        let until = Instant::now() + Duration::from_millis(150);
        hyscribe_ext::within_deadline(until, || ran(live, update))
    })
    .await;
    assert_eq!(cut, Err(Unanswered::TimedOut));
    assert!(started.elapsed() < Duration::from_secs(2));
    assert_row_one_free().await;

    let done = sqlx::raw_sql("ROLLBACK").execute(&mut holder).await;
    done.unwrap();
    let _ = holder.close().await;
    accounts.remove(SHOP).await.unwrap();
    asked(&live, |live| live.drop_table("ext_empty").unwrap()).await;
}

/// An `ALTER TABLE` of an own table stopped by a call's deadline is killed on
/// the server and leaves no pending metadata lock blocking a second connection.
#[tokio::test(flavor = "multi_thread")]
async fn an_alter_table_at_the_call_deadline_frees_its_metadata_lock() {
    use sqlx::Connection as _;
    let _saves = SAVES.lock().await;
    let (_writer, live) = page_view().await;
    make_locked_table(&live).await;

    let mut holder = crate::admin::media::tests::connect(&saves()).await;
    sqlx::raw_sql("BEGIN").execute(&mut holder).await.unwrap();
    let read = sqlx::query("SELECT id FROM wp_ext_empty");
    read.fetch_all(&mut holder).await.unwrap();

    let add = "ALTER TABLE wp_ext_empty ADD KEY ext_n (n)";
    let limit = Duration::from_secs(60);
    let started = Instant::now();
    let cut = asked(&live, move |live| {
        let until = Instant::now() + Duration::from_millis(150);
        hyscribe_ext::within_deadline(until, || live.alter_table(add, &owned(), limit))
    })
    .await;
    // Stopped by its own limit, which kills it, and not by the call's end.
    assert!(
        matches!(&cut, Err(Unmade::Failed(why)) if why.contains("the table took too long")),
        "{cut:?}"
    );
    assert!(started.elapsed() < Duration::from_secs(2));

    // While `holder` still holds its shared metadata lock, a second connection
    // must not block behind a lingering waiting ALTER TABLE.
    let mut check = crate::admin::media::tests::connect(&saves()).await;
    let wait_one = "SET SESSION lock_wait_timeout = 1";
    sqlx::raw_sql(wait_one).execute(&mut check).await.unwrap();
    let count_sql = "SELECT COUNT(*) FROM wp_ext_empty";
    let query = sqlx::query_scalar::<_, i64>(count_sql);
    let count = query.fetch_one(&mut check).await;
    let _ = check.close().await;
    assert_eq!(count.unwrap(), 2, "killed ALTER TABLE left a metadata lock");

    let done = sqlx::raw_sql("ROLLBACK").execute(&mut holder).await;
    done.unwrap();
    let _ = holder.close().await;
    asked(&live, move |live| {
        // The index was not added when the ALTER TABLE was cut.
        assert_eq!(live.alter_table(add, &owned(), limit), Ok(()));
        live.drop_table("ext_empty").unwrap();
    })
    .await;
}

/// An open transaction cut in the last moments of a call (both during a
/// blocked write and when commit starts past the deadline) rolls back on the
/// server and leaves its row locks free for a second connection.
#[tokio::test(flavor = "multi_thread")]
async fn an_open_transaction_at_the_call_deadline_rolls_back_on_the_server() {
    use sqlx::Connection as _;
    let _saves = SAVES.lock().await;
    let (_writer, live) = page_view().await;
    make_locked_table(&live).await;
    asked(&live, |live| set(live, "before").unwrap()).await;

    let mut holder = crate::admin::media::tests::connect(&saves()).await;
    sqlx::raw_sql("BEGIN").execute(&mut holder).await.unwrap();
    let hold_opt = "UPDATE wp_options SET option_value = 'held' WHERE option_name = 'ext'";
    sqlx::raw_sql(hold_opt).execute(&mut holder).await.unwrap();

    // 1. Blocked write inside an open transaction cut by the call's deadline.
    let started = Instant::now();
    let cut = asked(&live, |live| {
        live.begin(SHOP).unwrap();
        ran(live, "UPDATE wp_ext_empty SET n = 7 WHERE id = 1").unwrap();
        let until = Instant::now() + Duration::from_millis(150);
        hyscribe_ext::within_deadline(until, || set(live, "blocked"))
    })
    .await;
    assert_eq!(cut, Err(EXPIRED.into()));
    assert!(started.elapsed() < Duration::from_secs(2));
    assert_row_one_free().await;
    asked(&live, |live| live.rollback(Begun::Transaction)).await;

    // 2. Commit attempted after the call's deadline rolls back on the server.
    let expired = asked(&live, |live| {
        live.begin(SHOP).unwrap();
        ran(live, "UPDATE wp_ext_empty SET n = 8 WHERE id = 1").unwrap();
        let now = Instant::now();
        hyscribe_ext::within_deadline(now, || live.commit(Begun::Transaction))
    })
    .await;
    assert!(expired.is_err(), "{expired:?}");
    assert_row_one_free().await;

    let done = sqlx::raw_sql("ROLLBACK").execute(&mut holder).await;
    done.unwrap();
    let _ = holder.close().await;
    asked(&live, |live| live.drop_table("ext_empty").unwrap()).await;
}
