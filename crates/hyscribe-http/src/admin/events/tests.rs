// SPDX-License-Identifier: AGPL-3.0-or-later

//! The Events and News widget's answers of `reference/events-news/golden.sh`,
//! sent to hs-admin over `wordpress_saves`.

use std::sync::Arc;

use axum::http::header;
use hyscribe_admin::menu::MenuUser as _;
use sqlx::Executor as _;

use crate::Site;
use crate::admin::media::tests::connect;
use crate::admin::tests::{SAVES, logged_in, page_of, send, session_nonce};

const GOLDEN: &str = include_str!("../../../../hyscribe-admin/tests/golden/events-news.tsv");

/// The golden's row `name`: its status, type, body and news cache after.
fn row(name: &str) -> (u16, &'static str, String, String) {
    let fields = hyscribe_testkit::golden_row(GOLDEN, name);
    let text = |hex: &str| match hex {
        "-" => String::new(),
        hex => String::from_utf8(hyscribe_testkit::unhex(hex)).unwrap(),
    };
    (
        fields[1].parse().unwrap(),
        fields[2],
        text(fields[3]),
        text(fields[4]),
    )
}

/// The site over `wordpress_saves`, fetching or not, with a writer or
/// not, and its cookies for the administrator.
async fn serving(dir: &std::path::Path, fetch: bool, write: bool) -> (Arc<Site>, String) {
    let (site, cookies) = logged_in("wordpress_saves", dir).await;
    let mut site = Arc::try_unwrap(site).ok().unwrap();
    if write {
        let db = hyscribe_config::Database {
            name: "wordpress_saves".into(),
            ..hyscribe_testkit::fixture_database()
        };
        let writer = hyscribe_db::Writer::open(&db, hyscribe_config::Mode::Primary).await;
        site = site.with_writer(writer.unwrap());
    }
    if fetch {
        let client = hyscribe_fetch::Client::new(
            hyscribe_fetch::RootCertStore::empty(),
            Arc::new(crate::rest::tests::url_details::Pages::default()),
            Arc::new(()),
        );
        site = site.with_fetch(Some(client));
    }
    (Arc::new(site), cookies)
}

/// `body` sent to `admin-ajax.php` by `method`: status, type and body.
async fn ajax(site: &Arc<Site>, cookies: &str, method: &str, body: &str) -> (u16, String, String) {
    let response = match method {
        "POST" => {
            let form = Some(("application/x-www-form-urlencoded", body));
            send(site, method, "/hs-admin/admin-ajax", cookies, form).await
        }
        _ => {
            send(
                site,
                method,
                &format!("/hs-admin/admin-ajax?{body}"),
                cookies,
                None,
            )
            .await
        }
    };
    let kind = response.headers().get(header::CONTENT_TYPE);
    let kind = kind.map_or("-".into(), |kind| kind.to_str().unwrap().to_string());
    (response.status().as_u16(), kind, page_of(response).await)
}

const NEWS: &str = "action=dashboard-widgets&widget=dashboard_primary&pagenow=dashboard";

/// The cache PHP kept: the news, and its timeout from now.
async fn cache(conn: &mut sqlx::MySqlConnection) -> Option<(String, i64)> {
    let name = hyscribe_admin::dashboard::news_cache(b"en_US");
    let read = format!(
        "SELECT a.option_value, CAST(b.option_value AS SIGNED) - UNIX_TIMESTAMP() \
         FROM wp_options a JOIN wp_options b ON b.option_name = '_transient_timeout_{name}' \
         WHERE a.option_name = '_transient_{name}'"
    );
    sqlx::query_as::<_, (Vec<u8>, i64)>(sqlx::AssertSqlSafe(read))
        .fetch_optional(conn)
        .await
        .unwrap()
        .map(|(news, timeout)| (String::from_utf8(news).unwrap(), timeout))
}

/// The events answer each feed's error while requests to other hosts are
/// blocked, checked by their nonce; the news are written to their cache
/// for 12 hours and answered from it, as PHP answered them.
#[tokio::test(flavor = "multi_thread")]
async fn events_and_news_are_php_s_while_blocked() {
    let _saves = SAVES.lock().await;
    let db = hyscribe_config::Database {
        name: "wordpress_saves".into(),
        ..hyscribe_testkit::fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&db)
        .await
        .unwrap();
    let mut conn = connect(&db).await;
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies) = serving(dir.path(), false, true).await;
    let nonce = session_nonce(&site, &cookies, "community_events").await;
    for (name, method, body) in [
        (
            "events",
            "POST",
            format!("action=get-community-events&timezone=Europe%2FParis&_wpnonce={nonce}"),
        ),
        (
            "events-search",
            "POST",
            format!("action=get-community-events&location=Paris&timezone=&_wpnonce={nonce}"),
        ),
        (
            "events-wrong",
            "POST",
            "action=get-community-events&_wpnonce=0123456789".into(),
        ),
        ("events-none", "POST", "action=get-community-events".into()),
        (
            "events-get",
            "GET",
            format!("action=get-community-events&_wpnonce={nonce}"),
        ),
        ("news-post", "POST", NEWS.into()),
        (
            "news-other",
            "GET",
            NEWS.replace("dashboard_primary", "dashboard_activity"),
        ),
    ] {
        let (status, kind, answer, _) = row(name);
        assert_eq!(
            ajax(&site, &cookies, method, &body).await,
            (status, kind.into(), answer),
            "{name}"
        );
    }
    assert_eq!(cache(&mut conn).await, None);
    let (status, kind, news, php) = row("news");
    assert_eq!(
        ajax(&site, &cookies, "GET", NEWS).await,
        (status, kind.into(), news.clone())
    );
    let (kept, timeout) = cache(&mut conn).await.unwrap();
    let name = hyscribe_admin::dashboard::news_cache(b"en_US");
    assert_eq!(php, format!("_transient_{name}={kept}\ntimeout=43200"));
    assert!((43_195..=43_200).contains(&timeout), "{timeout}");
    // From the cache, which the dashboard prints in place of its notice.
    let same = format!(
        "UPDATE wp_options SET option_value = 'kept' WHERE option_name = '_transient_{name}'"
    );
    conn.execute(sqlx::raw_sql(sqlx::AssertSqlSafe(same)))
        .await
        .unwrap();
    assert_eq!(ajax(&site, &cookies, "GET", NEWS).await.2, "kept");
    let page = page_of(send(&site, "GET", "/hs-admin/", &cookies, None).await).await;
    assert!(
        page.contains("<div class=\"wordpress-news hide-if-no-js\">\n\t\tkept"),
        "{page}"
    );
    // A cache past its timeout is read as none, and written again.
    let expire = format!(
        "UPDATE wp_options SET option_value = '1' WHERE option_name = '_transient_timeout_{name}'"
    );
    conn.execute(sqlx::raw_sql(sqlx::AssertSqlSafe(expire)))
        .await
        .unwrap();
    let page = page_of(send(&site, "GET", "/hs-admin/", &cookies, None).await).await;
    assert!(page.contains("widget-loading"), "{page}");
    assert_eq!(ajax(&site, &cookies, "GET", NEWS).await.2, news);
    assert_eq!(cache(&mut conn).await.unwrap().0, news);
    // A location the user saved may have events cached, not ported.
    let saved = "INSERT INTO wp_usermeta (user_id, meta_key, meta_value) \
                 VALUES (1, 'wp_community-events-location', 'a:1:{s:2:\"ip\";s:9:\"127.0.0.0\";}')";
    conn.execute(sqlx::raw_sql(saved)).await.unwrap();
    let events = format!("action=get-community-events&_wpnonce={nonce}");
    assert_eq!(ajax(&site, &cookies, "POST", &events).await.0, 501);
    let search = format!("{events}&location=Paris");
    assert_eq!(ajax(&site, &cookies, "POST", &search).await.0, 200);
    // `get_user_option()` reads the key without the prefix too, as
    // `update_user_meta()` writes it.
    let plain = "UPDATE wp_usermeta SET meta_key = 'community-events-location' \
                 WHERE meta_key = 'wp_community-events-location'";
    conn.execute(sqlx::raw_sql(plain)).await.unwrap();
    assert_eq!(ajax(&site, &cookies, "POST", &events).await.0, 501);
    // A German user's news are another cache, which PHP fills with the
    // errors in German: answered once cached, not written.
    // The install's own `locale` row, the first `get_user_meta()` reads.
    let german =
        "UPDATE wp_usermeta SET meta_value = 'de_DE' WHERE user_id = 1 AND meta_key = 'locale'";
    conn.execute(sqlx::raw_sql(german)).await.unwrap();
    let count = "SELECT COUNT(*) FROM wp_options WHERE option_name LIKE '%dash_v2_%'";
    let cached = async |conn: &mut sqlx::MySqlConnection| -> i64 {
        sqlx::query_scalar(count).fetch_one(conn).await.unwrap()
    };
    let before = cached(&mut conn).await;
    assert_eq!(ajax(&site, &cookies, "GET", NEWS).await.0, 501);
    assert_eq!(cached(&mut conn).await, before);
    let name = hyscribe_admin::dashboard::news_cache(b"de_DE");
    let kept = format!(
        "INSERT INTO wp_options (option_name, option_value, autoload) VALUES \
         ('_transient_timeout_{name}', '4102444800', 'off'), ('_transient_{name}', 'de', 'off')"
    );
    conn.execute(sqlx::raw_sql(sqlx::AssertSqlSafe(kept)))
        .await
        .unwrap();
    assert_eq!(ajax(&site, &cookies, "GET", NEWS).await.2, "de");
    drop(site);
    hyscribe_testkit::writes::load_default_install(&db)
        .await
        .unwrap();
    // Without a writer the news are not kept, so not answered.
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies) = serving(dir.path(), false, false).await;
    assert_eq!(ajax(&site, &cookies, "GET", NEWS).await.0, 403);
    // With requests out, neither is ported.
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies) = serving(dir.path(), true, true).await;
    let nonce = session_nonce(&site, &cookies, "community_events").await;
    let events = format!("action=get-community-events&_wpnonce={nonce}");
    assert_eq!(ajax(&site, &cookies, "POST", &events).await.0, 501);
    assert_eq!(ajax(&site, &cookies, "GET", NEWS).await.0, 501);
    assert_eq!(cache(&mut conn).await, None);
}

/// `get_transient()` keeps a transient until its timeout has passed: at
/// the timeout it is still read, a second later it is not, but for an
/// autoloaded one, whose timeout PHP does not check.
#[tokio::test(flavor = "multi_thread")]
async fn a_transient_lasts_until_its_timeout() {
    let _saves = SAVES.lock().await;
    let db = hyscribe_config::Database {
        name: "wordpress_saves".into(),
        ..hyscribe_testkit::fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&db)
        .await
        .unwrap();
    let mut conn = connect(&db).await;
    let rows = "INSERT INTO wp_options (option_name, option_value, autoload) VALUES \
                ('_transient_timeout_kept', '2000000000', 'off'), ('_transient_kept', 'k', 'off'), \
                ('_transient_timeout_auto', '2000000000', 'off'), ('_transient_auto', 'a', 'on')";
    conn.execute(sqlx::raw_sql(rows)).await.unwrap();
    let site = Arc::new(
        Site::load(hyscribe_db::Db::connect(&db).await.unwrap(), None, None)
            .await
            .unwrap(),
    );
    let handle = tokio::runtime::Handle::current();
    tokio::task::spawn_blocking(move || {
        let read = |now| {
            let reads = crate::login::LoginReads::new(&site, handle.clone(), now);
            let admin = super::Admin::reading(&reads, &site, hyscribe_model::User::default());
            (admin.transient("kept"), admin.transient("auto"))
        };
        let (kept, auto) = (Some(b"k".to_vec()), Some(b"a".to_vec()));
        assert_eq!(read(2_000_000_000), (kept, auto.clone()));
        assert_eq!(read(2_000_000_001), (None, auto));
    })
    .await
    .unwrap();
}
