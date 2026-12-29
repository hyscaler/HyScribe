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
