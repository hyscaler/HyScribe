// SPDX-License-Identifier: AGPL-3.0-or-later

//! A request's reads in a transaction held open, over the fixture database.

use std::time::Duration;

use super::*;
use crate::Writer;
use crate::statement::tests::writer;
use crate::tests::fixture_config;
use crate::write::tests::ONE_AT_A_TIME;

struct Held(std::sync::Mutex<Option<Open>>);

impl Holder for Held {
    fn wrote(&self, tables: Tables) -> bool {
        self.0
            .lock()
            .unwrap()
            .as_ref()
            .is_none_or(|open| open.wrote(tables))
    }

    fn take(&self) -> Option<Open> {
        self.0.lock().unwrap().take()
    }

    fn give(&self, open: Option<Open>) {
        *self.0.lock().unwrap() = open;
    }
}

/// A transaction that changed the site's name, kept for `time`.
async fn held(writer: Arc<Writer>, time: Duration) -> Arc<Held> {
    let open = Open::begin(writer, time).await.unwrap();
    let open = open.run(async |write| {
        write.update_option("blogname", b"Mine").await.unwrap();
    });
    Arc::new(Held(std::sync::Mutex::new(open.await)))
}

/// Within a transaction a table it wrote is read in it, by the cached
/// connection and by a request's own, and what is read is kept by neither.
#[tokio::test]
async fn a_table_the_transaction_wrote_is_read_in_it() {
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = Arc::new(writer().await);
    let db = Db::connect(&fixture_config()).await.unwrap();
    let request = db.for_request();
    let name = async |db: &Db| db.option("blogname").await.unwrap().unwrap();
    let before = name(&db).await;
    assert_ne!(before, b"Mine");
    assert_eq!(name(&request).await, before);
    let held = held(writer, Duration::from_secs(30)).await;
    assert_eq!(name(&db).await, before);
    {
        let _within = Within::new(held.clone());
        for db in [&db, &request] {
            assert_eq!(name(db).await, b"Mine");
            let (one, two) = tokio::join!(name(db), name(db));
            assert_eq!((one, two), (b"Mine".to_vec(), b"Mine".to_vec()));
            assert_eq!(db.post(1).await.unwrap().unwrap().id, 1);
        }
        // One within it ends alone.
        drop(Within::new(held.clone()));
        assert_eq!(name(&request).await, b"Mine");
    }
    for db in [&db, &request] {
        assert_eq!(name(db).await, before);
    }
    held.take().unwrap().rollback().await;
    assert_eq!(name(&request).await, before);
}

/// What a transaction wrote stays out of the object cache, which other
/// requests read, and the cache does not answer within it.
#[tokio::test]
async fn the_object_cache_neither_answers_nor_keeps_a_read_within() {
    let _one = ONE_AT_A_TIME.lock().await;
    let db = crate::cache::tests::caching().await;
    let name = async || db.option("blogname").await.unwrap().unwrap();
    let before = name().await;
    assert_eq!(name().await, before);
    let stats = db.cache_stats();
    assert!(stats.hits > 0 && stats.entries > 0);
    let held = held(Arc::new(writer().await), Duration::from_secs(30)).await;
    {
        let _within = Within::new(held.clone());
        assert_eq!(name().await, b"Mine");
    }
    let within = db.cache_stats();
    assert_eq!((within.hits, within.entries), (stats.hits, stats.entries));
    assert_eq!(name().await, before);
    held.take().unwrap().rollback().await;
}

/// A read past the transaction's time fails, and so does each after it: the
/// site as it was is not answered for what the transaction wrote.
#[tokio::test]
async fn a_lost_transaction_answers_no_read() {
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = Arc::new(writer().await);
    let db = Db::connect(&fixture_config()).await.unwrap();
    let held = held(writer, Duration::from_millis(300)).await;
    tokio::time::sleep(Duration::from_millis(400)).await;
    let _within = Within::new(held);
    for _ in 0..2 {
        let lost = db.option("blogname").await.unwrap_err();
        let why = "the transaction ran out of time and was rolled back";
        assert_eq!(lost.to_string(), why);
    }
}

/// While a write's action is answered on another thread, a table the write
/// changed is read in it, joined reads too, and kept by no cache; the others
/// are read as ever, also once the write is gone.
#[tokio::test(flavor = "multi_thread")]
async fn an_action_s_reads_are_made_in_its_write() {
    let _one = ONE_AT_A_TIME.lock().await;
    let writer = writer().await;
    let db = Arc::new(crate::cache::tests::caching().await);
    let name = async |db: &Db| db.option("blogname").await;
    let before = name(&db).await.unwrap().unwrap();
    let mut write = writer.begin().await.unwrap();
    let (jobs, mut asked) = mpsc::channel::<Job>(1);
    let wrote = write.wrote();
    let reader = {
        let (db, jobs, wrote) = (db.clone(), jobs.clone(), wrote.clone());
        let handle = tokio::runtime::Handle::current();
        tokio::task::spawn_blocking(move || {
            let _within = Within::action(jobs.clone(), wrote);
            assert!(!reads_inside(Table::Options));
            let untouched = handle.block_on(name(&db)).unwrap();
            let change: Job = Box::new(|write| {
                Box::pin(async move {
                    write.update_option("blogname", b"Mine").await.unwrap();
                })
            });
            jobs.blocking_send(change).ok().unwrap();
            // The change is made before the job after it.
            let (done, waited) = oneshot::channel();
            let after: Job = Box::new(|_| Box::pin(async { done.send(()).unwrap() }));
            jobs.blocking_send(after).ok().unwrap();
            waited.blocking_recv().unwrap();
            assert!(reads_inside(Table::Options) && !reads_inside(Table::Posts));
            let stats = db.cache_stats();
            let pair = handle.block_on(async { tokio::join!(name(&db), name(&db)) });
            let kept = db.cache_stats();
            assert_eq!((kept.hits, kept.entries), (stats.hits, stats.entries));
            let post = handle.block_on(db.post(1)).unwrap().unwrap();
            (untouched, pair.0.unwrap(), pair.1.unwrap(), post.id)
        })
    };
    drop(jobs);
    while let Some(job) = asked.recv().await {
        job(&mut write).await;
    }
    let mine = Some(b"Mine".to_vec());
    let expected = (Some(before.clone()), mine.clone(), mine, 1);
    assert_eq!(reader.await.unwrap(), expected);
    write.rollback().await;
    assert_eq!(name(&db).await.unwrap(), Some(before));
    let (gone, _) = mpsc::channel::<Job>(1);
    let _within = Within::action(gone, wrote);
    let lost = name(&db).await.unwrap_err();
    assert_eq!(
        lost.to_string(),
        "the write whose action is answered has ended"
    );
}

/// What a request and its page keep is not answered for a table the open
/// transaction wrote, nor does either keep what it read there.
#[tokio::test]
async fn a_request_keeps_nothing_of_a_transaction() {
    use crate::kept::tests::{changes, keyed, request, state};
    use crate::statement::tests::{BOUNDS, core_write};
    let _one = ONE_AT_A_TIME.lock().await;
    let (db, writer) = request().await;
    keyed(&writer).await;
    let before = state(&db).await;
    let open = Open::begin(Arc::new(writer), Duration::from_secs(30)).await;
    let open = open.unwrap().run(async |write| {
        for (_, sql) in changes("mine") {
            write
                .extension("shop", &core_write(&sql), BOUNDS)
                .await
                .unwrap();
        }
    });
    let held = Arc::new(Held(std::sync::Mutex::new(open.await)));
    assert_eq!(state(&db).await, before);
    {
        let _within = Within::new(held.clone());
        for _ in 0..2 {
            let within = state(&db).await;
            for (at, _) in changes("") {
                assert!(within[at].starts_with("mine"), "{at}: {within:?}");
            }
        }
    }
    assert_eq!(state(&db).await, before);
    held.take().unwrap().rollback().await;
    assert_eq!(state(&db).await, before);
}
