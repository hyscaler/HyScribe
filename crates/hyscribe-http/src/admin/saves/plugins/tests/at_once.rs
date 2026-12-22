// SPDX-License-Identifier: AGPL-3.0-or-later

//! Page views at once with the test extension active, on a runtime of one
//! worker, which a view waiting on it synchronously would hold.

use std::io::Write as _;
use std::sync::mpsc::RecvTimeoutError;
use std::time::Duration;

use super::{FILE, Writer, fixture_database, live, served};

/// Far past what the rounds take on a loaded machine, short of a hung run.
const LIMIT: Duration = Duration::from_secs(600);

/// Three page views at once, one loading the extensions while the others
/// wait for them, all served on one worker.
#[test]
fn page_views_at_once_wait_for_the_extensions_off_the_worker() {
    // Taken before the limit starts, as the other saves may hold it longer.
    let waiting = tokio::runtime::Runtime::new().unwrap();
    let _saves = waiting.block_on(crate::admin::tests::SAVES.alone());
    let (done, finished) = std::sync::mpsc::channel();
    let viewing = std::thread::spawn(move || {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(views_at_once());
        done.send(()).unwrap();
    });
    match finished.recv_timeout(LIMIT) {
        Ok(()) => viewing.join().unwrap(),
        Err(RecvTimeoutError::Disconnected) => {
            std::panic::resume_unwind(viewing.join().unwrap_err())
        }
        // The hung runtime holds the saves' lock the other tests wait for.
        Err(RecvTimeoutError::Timeout) => {
            let mut stderr = std::io::stderr();
            let _ = writeln!(stderr, "page views at once hung for {LIMIT:?}");
            std::process::exit(1);
        }
    }
}

async fn views_at_once() {
    let dir = tempfile::tempdir().unwrap();
    let config = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&config)
        .await
        .unwrap();
    hyscribe_db::cache::flush(&config);
    let writer = Writer::open(&config, hyscribe_config::Mode::Primary)
        .await
        .unwrap();
    let (site, cookies, _plugins) =
        served(hyscribe_testkit::saves::name(), writer, dir.path()).await;
    let action = format!("activate-plugin_{FILE}");
    let nonce = crate::admin::tests::session_nonce(&site, &cookies, &action).await;
    let uri = format!(
        "/hs-admin/plugins?action=activate&plugin=hyscribe-test%2Fhyscribe-test.php&plugin_status=all&paged=1&s=&_wpnonce={nonce}"
    );
    assert_eq!(live(&site, &uri, &cookies).await.status(), 302);
    for _ in 0..40 {
        let view = |cookie: &'static str| {
            let site = site.clone();
            tokio::spawn(async move { live(&site, "/?cat=1", cookie).await.status() })
        };
        let (a, b, c) = tokio::join!(view("ext_pref=ann"), view("ext_pref=bob"), view(""));
        let statuses = [a.unwrap(), b.unwrap(), c.unwrap()];
        assert!(
            statuses.iter().all(|status| status.is_success()),
            "{statuses:?}"
        );
    }
}
