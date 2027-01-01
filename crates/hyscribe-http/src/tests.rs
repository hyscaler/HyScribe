// SPDX-License-Identifier: AGPL-3.0-or-later

//! Requests against the default install fixture in MariaDB:
//! `reference/default-install/db.sh up` first (CI does).

use super::*;
use axum::body::Body;
use axum::http::Request;
use hyscribe_config::Database;
use hyscribe_model::{PostQuery, Term};
use hyscribe_phpser::{Key, Value};
use tower::ServiceExt;

/// The `TRUSTED_PROXIES` list `text` makes, for a site behind a proxy.
pub(crate) fn trusted(text: &str) -> Option<Vec<hyscribe_config::proxies::Cidr>> {
    hyscribe_config::proxies::parse_list(text)
}

pub(crate) fn fixture_config() -> Database {
    hyscribe_testkit::fixture_database()
}

async fn fixture_site(home: Option<&str>) -> Arc<Site> {
    site_at(home, None).await
}

pub(crate) async fn site_at(home: Option<&str>, siteurl: Option<&str>) -> Arc<Site> {
    let db = Db::connect(&fixture_config())
        .await
        .expect(hyscribe_testkit::NO_FIXTURE_DATABASE);
    Arc::new(
        Site::load(db, home.map(String::from), siteurl.map(String::from))
            .await
            .unwrap(),
    )
}

/// The fixture seen from the PHP oracle's address, as its goldens are.
pub(crate) async fn oracle_site() -> Arc<Site> {
    site_at(Some("http://127.0.0.1:8081"), Some("http://127.0.0.1:8081")).await
}

struct Reply {
    status: StatusCode,
    headers: axum::http::HeaderMap,
    body: String,
}

async fn request(site: &Arc<Site>, method: &str, uri: &str) -> Reply {
    answer(router(site.clone()), method, uri).await
}

async fn answer(app: Router, method: &str, uri: &str) -> Reply {
    answer_with(app, method, uri, "").await
}

/// [`answer`] with a `Cookie` header, none when `cookie` is empty.
async fn answer_with(app: Router, method: &str, uri: &str, cookie: &str) -> Reply {
    let mut asked = Request::builder().method(method).uri(uri);
    if !cookie.is_empty() {
        asked = asked.header(header::COOKIE, cookie);
    }
    let response = app
        .oneshot(asked.body(Body::empty()).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let headers = response.headers().clone();
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    Reply {
        status,
        headers,
        body: String::from_utf8(bytes.to_vec()).unwrap(),
    }
}

fn title(body: &str) -> &str {
    let start = body.find("<title>").unwrap() + 7;
    body.get(start..start + body.get(start..).unwrap().find("</title>").unwrap())
        .unwrap()
}

#[tokio::test]
async fn home_page_lists_the_posts() {
    let site = fixture_site(None).await;
    let reply = request(&site, "GET", "/").await;
    assert_eq!(reply.status, StatusCode::OK);
    assert_eq!(title(&reply.body), "HyScribe Default Install");
    assert!(reply.body.contains(
        "<a href=\"http://default-install.test/?p=1\" target=\"_self\" >Hello world!</a>"
    ));
    assert!(reply.body.contains(
        "<p class=\"wp-block-paragraph\">Welcome to WordPress. This is your first post."
    ));
    // Pages are not among the posts; the header's fallback menu lists them.
    assert_eq!(reply.body.matches("Sample Page").count(), 1);
    assert!(reply.body.contains(
        "<a class=\"wp-block-pages-list__item__link wp-block-navigation-item__content\" href=\"http://default-install.test/?page_id=2\">Sample Page</a>"
    ));
    assert_eq!(reply.headers["content-type"], "text/html; charset=UTF-8");
    for (name, value) in SECURITY_HEADERS {
        assert_eq!(reply.headers[name], value);
    }
}

#[tokio::test]
async fn single_posts_and_pages() {
    let site = fixture_site(Some("http://127.0.0.1:8080/")).await;
    let reply = request(&site, "GET", "/?p=1").await;
    assert_eq!(reply.status, StatusCode::OK);
    assert_eq!(
        title(&reply.body),
        "Hello world! &#8211; HyScribe Default Install"
    );
    assert!(
        reply
            .body
            .contains("<h1 class=\"wp-block-post-title\">Hello world!</h1>")
    );
    // The fixture's one comment, threaded at the top level.
    assert!(
        reply
            .body
            .contains("<li id=\"comment-1\" class=\"comment even thread-even depth-1\">")
    );
    // The author's display name, read from the users table.
    assert!(reply.body.contains(
        "<a href=\"http://127.0.0.1:8080/?author=1\" target=\"_self\" class=\"wp-block-post-author-name__link\">admin</a>"
    ));
    assert!(
        reply
            .body
            .contains("<a href=\"http://127.0.0.1:8080\" target=\"_self\" rel=\"home\">HyScribe Default Install</a>")
    );
    assert!(
        reply.body.contains(
            "<body class=\"wp-singular post-template-default single single-post postid-1"
        )
    );

    let reply = request(&site, "GET", "/?page_id=2").await;
    assert_eq!(reply.status, StatusCode::OK);
    assert_eq!(
        title(&reply.body),
        "Sample Page &#8211; HyScribe Default Install"
    );
    assert!(reply.body.contains(
        "<blockquote class=\"wp-block-quote is-layout-flow wp-block-quote-is-layout-flow\">"
    ));
    assert!(
        reply
            .body
            .contains("<body class=\"wp-singular page-template-default page page-id-2 ")
    );

    // Like (int) in PHP, leading digits count.
    assert_eq!(
        request(&site, "GET", "/?p=1abc").await.status,
        StatusCode::OK
    );
    assert_eq!(request(&site, "HEAD", "/?p=1").await.status, StatusCode::OK);
}

/// `WP::send_headers()`: no cache keeps a page answered 404.
#[tokio::test]
async fn a_404_is_sent_with_nocache_headers() {
    let site = fixture_site(None).await;
    for (uri, status, kept) in [
        ("/?p=99999", 404, false),
        ("/", 200, true),
        ("/?feed=rss2", 200, true),
    ] {
        let reply = request(&site, "GET", uri).await;
        assert_eq!(reply.status.as_u16(), status, "{uri}");
        let cache = reply.headers.get(header::CACHE_CONTROL);
        let no_store = cache.is_some_and(|c| c.to_str().unwrap().contains("no-store"));
        assert_eq!(!no_store, kept, "{uri}");
    }
}

#[tokio::test]
async fn missing_drafts_and_unknown_paths_are_not_found() {
    let site = fixture_site(None).await;
    // Drafts, missing IDs, and author archives (off for privacy).
    for uri in [
        "/?page_id=3",
        "/?p=3",
        "/?p=999",
        "/?author=1",
        "/?p=1&author=1",
    ] {
        let reply = request(&site, "GET", uri).await;
        assert_eq!(reply.status, StatusCode::NOT_FOUND, "{uri}");
        assert_eq!(
            title(&reply.body),
            "Page not found &#8211; HyScribe Default Install"
        );
    }
    for method in ["POST", "PUT"] {
        assert_eq!(
            request(&site, method, "/").await.status,
            StatusCode::METHOD_NOT_ALLOWED
        );
    }
}

/// `WP_HOME` and `WP_SITEURL` replace their options, untrailingslashed, so
/// the comment form posts to the configured site address.
#[tokio::test]
async fn configured_addresses_replace_their_options() {
    let db = Db::connect(&fixture_config()).await.unwrap();
    let site = Site::load(
        db,
        Some("http://home.test//".into()),
        Some("http://site.test/wp\\/".into()),
    )
    .await
    .unwrap();
    assert_eq!(site.raw_option("home"), b"http://home.test");
    assert_eq!(site.raw_option("siteurl"), b"http://site.test/wp");
    assert_eq!(site.option("home"), "http://home.test");
    assert_eq!(site.home, "http://home.test");
    let reply = request(&Arc::new(site), "GET", "/?p=1&replytocom=1").await;
    assert!(
        reply
            .body
            .contains("<form action=\"http://site.test/wp/wp-comments-post.php\""),
        "{}",
        reply.body
    );
    assert!(
        reply
            .body
            .contains("Leave a Reply to <a href=\"#comment-1\">")
    );
    // The cancel link is the request URI without the reply.
    assert!(
        reply
            .body
            .contains("id=\"cancel-comment-reply-link\" href=\"/?p=1#respond\">")
    );
}

#[tokio::test]
async fn the_tagline_joins_the_home_title() {
    let db = Db::connect(&fixture_config()).await.unwrap();
    let mut site = Site::load(db, None, None).await.unwrap();
    Arc::make_mut(&mut site.options)
        .insert("blogdescription".into(), b"Just <another> site".to_vec());
    let reply = request(&Arc::new(site), "GET", "/").await;
    assert_eq!(
        title(&reply.body),
        "HyScribe Default Install &#8211; Just &lt;another&gt; site"
    );
}

/// A TCP forwarder to the fixture database that can be put to sleep, as a
/// managed database that scales to zero or restarts: asleep, it closes the
/// connections it carried and every new one as it comes.
struct Forwarder {
    port: u16,
    awake: Arc<std::sync::atomic::AtomicBool>,
    open: Arc<std::sync::Mutex<Vec<tokio::task::JoinHandle<()>>>>,
}

impl Forwarder {
    async fn to(database: &Database) -> Forwarder {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let awake = Arc::new(std::sync::atomic::AtomicBool::new(true));
        let open = Arc::new(std::sync::Mutex::new(Vec::new()));
        let target = (database.host.clone(), database.port);
        let (listening, carrying) = (Arc::clone(&awake), Arc::clone(&open));
        tokio::spawn(async move {
            loop {
                let (mut client, _) = listener.accept().await.unwrap();
                if !listening.load(std::sync::atomic::Ordering::SeqCst) {
                    continue;
                }
                let target = target.clone();
                carrying.lock().unwrap().push(tokio::spawn(async move {
                    let mut server = tokio::net::TcpStream::connect(target).await.unwrap();
                    let _ = tokio::io::copy_bidirectional(&mut client, &mut server).await;
                }));
            }
        });
        Forwarder { port, awake, open }
    }

    fn sleep(&self) {
        self.awake.store(false, std::sync::atomic::Ordering::SeqCst);
        self.open
            .lock()
            .unwrap()
            .drain(..)
            .for_each(|task| task.abort());
    }

    fn wake(&self) {
        self.awake.store(true, std::sync::atomic::Ordering::SeqCst);
    }
}

/// A database that goes away under a running site answers its pages with
/// the database error page, within the pool's wait, and never stops the
/// site: the first request once it is back reconnects and is served.
#[tokio::test(flavor = "multi_thread")]
async fn a_sleeping_database_answers_an_error_page_then_recovers() {
    let fixture = fixture_config();
    let forwarder = Forwarder::to(&fixture).await;
    let config = Database {
        port: forwarder.port,
        ..fixture
    };
    let db = Db::connect(&config).await.unwrap();
    let home = Some("http://127.0.0.1:8081".to_string());
    let site = Arc::new(Site::load(db.clone(), home.clone(), home).await.unwrap());
    let app = live(Arc::clone(&site));
    let awake = answer(app.clone(), "GET", "/?p=1").await;
    assert_eq!(awake.status, StatusCode::OK);
    forwarder.sleep();
    // Nothing kept in memory answers for the database.
    db.flush();
    let started = std::time::Instant::now();
    let asleep = answer(app.clone(), "GET", "/?p=1").await;
    assert_eq!(asleep.status, StatusCode::INTERNAL_SERVER_ERROR);
    assert!(
        asleep
            .body
            .contains("<p>Error establishing a database connection</p>"),
        "{}",
        asleep.body
    );
    assert!(started.elapsed() < Duration::from_secs(15));
    forwarder.wake();
    let back = answer(app, "GET", "/?p=1").await;
    assert_eq!((back.status, back.body), (awake.status, awake.body));
}

#[tokio::test]
async fn database_errors_show_no_details() {
    let mut config = fixture_config();
    config.prefix = hyscribe_config::Prefix::new("missing_").unwrap();
    let db = Db::connect(&config).await.unwrap();
    assert!(Site::load(db.clone(), None, None).await.is_err());
    let site = Arc::new(Site {
        db,
        // Sitemaps on, so their queries run.
        options: Arc::new(HashMap::from([
            ("blog_public".into(), b"1".to_vec()),
            ("site_icon".into(), b"951".to_vec()),
            ("show_on_front".into(), b"posts".to_vec()),
        ])),
        home: String::new(),
        theme: Arc::new(hyscribe_render::theme::twentytwentyfive()),
        classic_styled: Arc::default(),
        styled: Arc::new(tokio::sync::Mutex::new((
            "twentytwentyfive".to_owned(),
            None,
            Arc::new(hyscribe_render::theme::twentytwentyfive()),
        ))),
        rewriter: Arc::default(),
        compiled: Arc::default(),
        salts: Vec::new(),
        salt_warning: Arc::default(),
        settings_return: Arc::default(),
        sessions: None,
        writer: None,
        accounts: None,
        defined: Vec::new(),
        urls: Vec::new(),
        public_users: true,
        author_archives: false,
        random_pools: crate::random::Pools::default(),
        proxies: None,
        time_limit: crate::DEFAULT_TIME_LIMIT,
        constants: hyscribe_config::Constants::default(),
        limiter: Arc::new(login::limits::Limiter::new(Default::default())),
        uploads: None,
        extensions: None,
        registry: None,
        browser_install: None,
        running: None,
        install: unconfigured(),
        fetch: None,
        feed_hosts: Arc::default(),
        embed_hosts: Arc::default(),
        oembeds: Arc::default(),
        mailer: Arc::new(crate::mail_off()),
        hooks: Arc::new(()),
        page_cache: None,
        cdn_ttl: None,
        overlay: Arc::default(),
        fetches: Arc::default(),
        waits: Arc::default(),
        switches: Arc::default(),
        user_switching: false,
        write_budget: Arc::new((usize::MAX.into(), 0.into())),
    });
    // The 404 page fails while rendering, reading an option it has not loaded.
    for uri in [
        "/",
        "/?p=1",
        "/?cat=1",
        "/?author=1",
        "/?feed=rss2",
        "/?feed=rss2&cat=1",
        "/?feed=comments-rss2",
        "/?p=-1&page_id=2",
        "/?error=404&p=1&feed=rss2",
        "/?name=x",
        "/?pagename=x",
        "/?attachment=x",
        "/?subpost=x",
        "/?name=x&post_type=attachment",
        "/?attachment_id=1",
        // Past a route that reads nothing, sitemaps and the site icon fail.
        "/?author=1&sitemap=index",
        "/?author=1&favicon=1",
    ] {
        let reply = request(&site, "GET", uri).await;
        assert_eq!(reply.status, StatusCode::INTERNAL_SERVER_ERROR);
        // Served, the options fail to load first, with the same page.
        let served = answer(live(site.clone()), "GET", uri).await;
        assert_eq!(
            (served.status, served.body),
            (reply.status, reply.body.clone())
        );
        assert!(
            reply
                .body
                .contains("Error establishing a database connection")
        );
        assert!(!reply.body.contains("missing_"));
    }
    // Sitemaps come after the page's own queries, so their failures show
    // only on their own.
    for query in [
        "sitemap=index",
        "sitemap=posts&sitemap-subtype=page",
        "sitemap=posts&sitemap-subtype=post",
        "sitemap=taxonomies&sitemap-subtype=category",
    ] {
        let query = query
            .split('&')
            .filter_map(|pair| pair.split_once('='))
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        let page = Outcome::Page(Box::new(not_found(&site, false)));
        assert!(sitemaps::serve(&site, &query, page).await.is_err());
    }
    // So does the search for a post's old address.
    assert!(old_slug(&site, &HashMap::new(), None, "x").await.is_err());
    let year = (Some(2026), None, None);
    assert!(site.db.old_date_post("x", "post", year).await.is_err());
    // A trackback's post is read after the page's own queries.
    let reply = trackback::respond(&site, 1, StatusCode::OK, &Value::Array(Vec::new())).await;
    assert_eq!(reply.status(), StatusCode::INTERNAL_SERVER_ERROR);
    let uri = Uri::from_static("/wp-trackback.php");
    let asked = Asked {
        uri: (&uri, &uri),
        query: &HashMap::new(),
        viewer: None,
        seen: None,
    };
    let headers = HeaderMap::new();
    assert!(trackback::outcome(&site, &asked, &headers).await.is_err());
    // With author archives on, the author archive's own queries fail first.
    let site = Arc::new(Arc::into_inner(site).unwrap().with_author_archives(true));
    for uri in ["/?author=1", "/?author_name=admin"] {
        let reply = request(&site, "GET", uri).await;
        assert_eq!(reply.status, StatusCode::INTERNAL_SERVER_ERROR, "{uri}");
        assert!(!reply.body.contains("missing_"));
    }
    // Random content: the lookups that fail answer 500 as the rest do, and
    // the pools read no post from a database that fails.
    let mut broken = Arc::into_inner(site).unwrap();
    {
        let options = Arc::make_mut(&mut broken.options);
        options.insert("permalink_structure".into(), b"/%postname%/".to_vec());
        options.insert("show_on_front".into(), b"page".to_vec());
        options.insert("page_for_posts".into(), b"2".to_vec());
        // The favicon reads the site icon's attachment.
        options.insert("site_icon".into(), b"1".to_vec());
    }
    broken.build_rewriter();
    let broken = Arc::new(broken);
    for uri in [
        "/?favicon=1",
        "/random/",
        "/?random=1",
        "/?random=1&pagename=posts",
        "/?random=1&page_id=2",
    ] {
        let reply = request(&broken, "GET", uri).await;
        assert_eq!(reply.status, StatusCode::INTERNAL_SERVER_ERROR, "{uri}");
        assert!(!reply.body.contains("missing_"));
    }
    // The terms of an archive are read from it.
    let query = HashMap::from([
        ("random".to_string(), "1".to_string()),
        ("category_name".to_string(), "uncategorized".to_string()),
    ]);
    let uri = Uri::from_static("/?random=1&category_name=uncategorized");
    assert!(
        crate::random::request(&broken, &uri, &query, true)
            .await
            .is_err()
    );
    // The rule a path matches is read from it too, but a read that fails
    // there is left to the reads of the request itself.
    for (uri, vars) in [
        (
            "/random/?post_type=attachment",
            "random=1&post_type=attachment",
        ),
        ("/random/?s=a", "random=1&s=a"),
    ] {
        let query = vars
            .split('&')
            .filter_map(|pair| pair.split_once('='))
            .map(|(name, value)| (name.to_string(), value.to_string()))
            .collect();
        let uri = Uri::from_static(uri);
        let answer = crate::random::request(&broken, &uri, &query, true).await;
        assert!(answer.is_ok(), "{uri}");
    }
    let pools = crate::random::Pools::default();
    let (post, now) = (["post".to_string()], std::time::Instant::now());
    for max in [10_000_000_000, 3] {
        let query = PostQuery::default();
        assert!(
            crate::random::choose(&broken.db, &pools, (query, &post), max, now)
                .await
                .is_none()
        );
    }
    // The pool a failing read left is not kept for ten minutes.
    let key = pools.keys().remove(0);
    let (_, fresh) = pools.pool(&key, now).unwrap();
    assert!(!fresh);
    // A pool of post IDs that cannot be read has no post either.
    pools.set(
        key.clone(),
        vec![1],
        (now, std::time::Duration::from_secs(600)),
    );
    let query = PostQuery::default();
    assert!(
        crate::random::choose(&broken.db, &pools, (query, &post), 10_000_000_000, now)
            .await
            .is_none()
    );
}

#[tokio::test]
async fn serves_until_shutdown() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let site = fixture_site(None).await;
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
    let server = tokio::spawn(serve(listener, site, async {
        let _ = stopped.await;
    }));
    let mut stream = tokio::net::TcpStream::connect(address).await.unwrap();
    stream
        .write_all(b"GET /?p=1 HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
        .await
        .unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).await.unwrap();
    assert!(response.starts_with("HTTP/1.1 200 OK"), "{response}");
    assert!(response.contains("Hello world!"));
    stop.send(()).unwrap();
    server.await.unwrap();
    // Once stopped, its port takes no more clients.
    assert!(tokio::net::TcpStream::connect(address).await.is_err());
}

/// Setup mode's wizard is served by [`serve_app`] until its shutdown, with
/// the connection limits a site has.
#[tokio::test]
async fn serves_an_app_until_shutdown() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let app = Router::new().route("/", axum::routing::get(|| async { "wizard" }));
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
    let server = tokio::spawn(serve_app(listener, app, async {
        let _ = stopped.await;
    }));
    let mut stream = tokio::net::TcpStream::connect(address).await.unwrap();
    stream
        .write_all(b"GET / HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
        .await
        .unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).await.unwrap();
    assert!(response.starts_with("HTTP/1.1 200 OK"), "{response}");
    assert!(response.ends_with("\r\n\r\nwizard"), "{response}");
    stop.send(()).unwrap();
    server.await.unwrap();
    assert!(tokio::net::TcpStream::connect(address).await.is_err());
}

/// A client that leaves a request's headers unfinished, or a kept-alive
/// connection idle, is cut off after [`HEADER_READ_TIMEOUT`], so slow
/// clients cannot hold connections open.
#[tokio::test]
async fn unfinished_headers_time_out() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let site = fixture_site(None).await;
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(serve(listener, site, std::future::pending()));
    // Before the server can start its timer.
    let started = tokio::time::Instant::now();
    let mut stream = tokio::net::TcpStream::connect(address).await.unwrap();
    stream
        .write_all(b"GET / HTTP/1.1\r\nHost: loc")
        .await
        .unwrap();
    // The server reads the start of the headers, and its timer runs, before
    // the paused clock may jump ahead to the next timer.
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    tokio::time::pause();
    let mut rest = Vec::new();
    let read = tokio::time::timeout(2 * HEADER_READ_TIMEOUT, stream.read_to_end(&mut rest)).await;
    assert!(read.is_ok(), "still open");
    assert!(started.elapsed() >= HEADER_READ_TIMEOUT);
}

/// A client that leaves a request's body unfinished gets a 408 after
/// [`BODY_READ_TIMEOUT`] and its connection closes, as Apache's
/// `RequestReadTimeout` answers; its size is left to the route.
#[tokio::test]
async fn unfinished_bodies_time_out() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let echo = |body: axum::body::Bytes| async move { body };
    let app = Router::new().route("/", axum::routing::post(echo));
    tokio::spawn(serve_connections(
        listener,
        app,
        Limits::total(2),
        std::future::pending(),
    ));
    let started = tokio::time::Instant::now();
    let mut stream = tokio::net::TcpStream::connect(address).await.unwrap();
    let head = "POST / HTTP/1.1\r\nHost: localhost\r\nContent-Length: 100\r\n\r\n";
    stream.write_all(head.as_bytes()).await.unwrap();
    stream.write_all(b"0123456789").await.unwrap();
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    tokio::time::pause();
    let mut answer = Vec::new();
    let read = tokio::time::timeout(2 * BODY_READ_TIMEOUT, stream.read_to_end(&mut answer));
    assert!(read.await.is_ok(), "still open");
    assert!(started.elapsed() >= BODY_READ_TIMEOUT);
    assert!(answer.starts_with(b"HTTP/1.1 408 Request Timeout"));
    tokio::time::resume();
    // A whole body is served, and one too large is refused.
    let mut stream = tokio::net::TcpStream::connect(address).await.unwrap();
    let head =
        "POST / HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\nContent-Length: 2\r\n\r\nok";
    stream.write_all(head.as_bytes()).await.unwrap();
    let mut answer = Vec::new();
    stream.read_to_end(&mut answer).await.unwrap();
    assert!(answer.starts_with(b"HTTP/1.1 200 OK") && answer.ends_with(b"\r\n\r\nok"));
    // The route bounds the body: axum's 2 MB, or none.
    let app = Router::new()
        .route("/", axum::routing::post(echo))
        .layer(axum::middleware::from_fn(body_deadline));
    let large = || axum::http::Request::post("/").body(Body::from(vec![b'x'; 5 << 20]));
    let response = app.clone().oneshot(large().unwrap()).await.unwrap();
    assert_eq!(response.status(), StatusCode::PAYLOAD_TOO_LARGE);
    let unbounded = app.layer(axum::extract::DefaultBodyLimit::disable());
    let response = unbounded.oneshot(large().unwrap()).await.unwrap();
    let echoed = axum::body::to_bytes(response.into_body(), usize::MAX);
    assert_eq!(echoed.await.unwrap().len(), 5 << 20);
}

/// Past the connection limit a client waits until a connection closes.
#[tokio::test]
async fn connections_past_the_limit_wait() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let site = fixture_site(None).await;
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
    let limits = Limits::total(1);
    let server = tokio::spawn(serve_connections(listener, router(site), limits, async {
        let _ = stopped.await;
    }));
    let first = tokio::net::TcpStream::connect(address).await.unwrap();
    let mut second = tokio::net::TcpStream::connect(address).await.unwrap();
    second
        .write_all(b"GET /?p=1 HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
        .await
        .unwrap();
    let mut byte = [0];
    let waiting = tokio::time::timeout(
        std::time::Duration::from_millis(200),
        second.read(&mut byte),
    );
    assert!(waiting.await.is_err(), "answered past the limit");
    drop(first);
    let mut response = Vec::new();
    second.read_to_end(&mut response).await.unwrap();
    assert!(response.starts_with(b"HTTP/1.1 200 OK"));
    stop.send(()).unwrap();
    server.await.unwrap();
}

/// Past its address's share a connection is closed at once, before its
/// request is read, while the address's other connection stays served;
/// that one closing gives the address its turn back.
#[tokio::test]
async fn an_address_past_its_share_is_closed() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let app = Router::new().route("/", axum::routing::get(|| async { "ok" }));
    let many = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let shared = Arc::clone(&many);
    let limits = Limits {
        connections: 8,
        per_address: 1,
        shared: Box::new(move |_| shared.load(std::sync::atomic::Ordering::SeqCst)),
    };
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
    let server = tokio::spawn(serve_connections(listener, app, limits, async {
        let _ = stopped.await;
    }));
    let request = b"GET / HTTP/1.1\r\nHost: localhost\r\n\r\n";
    let mut first = tokio::net::TcpStream::connect(address).await.unwrap();
    first.write_all(request).await.unwrap();
    let mut answer = [0; 15];
    first.read_exact(&mut answer).await.unwrap();
    assert_eq!(&answer, b"HTTP/1.1 200 OK");
    // `first` stays open, kept alive, so the next one is past the share.
    let mut second = tokio::net::TcpStream::connect(address).await.unwrap();
    let _ = second.write_all(request).await;
    let mut refused = Vec::new();
    if let Ok(read) = second.read_to_end(&mut refused).await {
        assert_eq!(read, 0, "{refused:?}");
    }
    // An address many clients share is not counted.
    many.store(true, std::sync::atomic::Ordering::SeqCst);
    let closing = b"GET / HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n";
    let mut third = tokio::net::TcpStream::connect(address).await.unwrap();
    third.write_all(closing).await.unwrap();
    let mut response = Vec::new();
    third.read_to_end(&mut response).await.unwrap();
    assert!(response.starts_with(b"HTTP/1.1 200 OK"));
    many.store(false, std::sync::atomic::Ordering::SeqCst);
    drop(first);
    // Served again once the server has seen `first` close.
    let mut served = false;
    for _ in 0..500 {
        let mut again = tokio::net::TcpStream::connect(address).await.unwrap();
        let _ = again.write_all(closing).await;
        let mut response = Vec::new();
        let _ = again.read_to_end(&mut response).await;
        if response.starts_with(b"HTTP/1.1 200 OK") {
            served = true;
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    assert!(served);
    stop.send(()).unwrap();
    server.await.unwrap();
}

/// Once shutdown starts the server stops listening, so new clients are
/// refused at once while the connections open finish.
#[tokio::test]
async fn shutdown_refuses_new_connections() {
    use tokio::io::AsyncWriteExt;
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
    // A request that is never answered keeps the server finishing it.
    let app = Router::new().route("/", axum::routing::get(std::future::pending::<()>));
    tokio::spawn(serve_connections(listener, app, Limits::total(2), async {
        let _ = stopped.await;
    }));
    let mut open = tokio::net::TcpStream::connect(address).await.unwrap();
    open.write_all(b"GET / HTTP/1.1\r\nHost: localhost\r\n\r\n")
        .await
        .unwrap();
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    stop.send(()).unwrap();
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    // Kept listening, the kernel would take the connection into the
    // backlog for no one to accept.
    assert!(tokio::net::TcpStream::connect(address).await.is_err());
    drop(open);
}

/// Every case of `reference/request-line/golden.sh`: a request line longer
/// than Apache's limit gets Apache's 414, without the server signature, and
/// one at the limit is served. The limit also keeps every query var's lists
/// far below the bound values a database query takes.
#[tokio::test]
async fn long_request_lines_match_apache() {
    let site = fixture_site(None).await;
    let golden = include_str!("../tests/golden/request-line.tsv");
    for line in golden.lines() {
        let fields: Vec<&str> = line.split('\t').collect();
        let [method, version, length, status, content_type, body] = fields[..] else {
            panic!("{line}");
        };
        let length: usize = length.parse().unwrap();
        let filler = length - method.len() - 1 - 4 - 1 - "HTTP/1.1".len();
        let uri = format!("/?q={}", "a".repeat(filler));
        let version = match version {
            "1.0" => axum::http::Version::HTTP_10,
            _ => axum::http::Version::HTTP_11,
        };
        let response = router(site.clone())
            .oneshot(
                Request::builder()
                    .method(method)
                    .version(version)
                    .uri(uri)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        if status != "414" {
            assert_ne!(
                response.status(),
                StatusCode::URI_TOO_LONG,
                "{method} {length}"
            );
            continue;
        }
        assert_eq!(
            response.status(),
            StatusCode::URI_TOO_LONG,
            "{method} {length}"
        );
        let headers = response.headers().clone();
        assert_eq!(headers["content-type"], content_type);
        assert_eq!(headers["x-content-type-options"], "nosniff");
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        // HEAD's body is left out on the wire, by hyper as by Apache.
        if method != "HEAD" {
            assert_eq!(bytes, hyscribe_testkit::unhex(body));
        }
    }
    assert_eq!(golden.lines().count(), 18);
}

#[test]
fn absint_casts_like_php() {
    assert_eq!(absint("42"), 42);
    assert_eq!(absint(" 7up"), 7);
    // absint() in PHP WordPress: the absolute value of the (int) cast.
    assert_eq!(absint("-3"), 3);
    assert_eq!(absint("1e3"), 1000);
    assert_eq!(absint(""), 0);
    assert_eq!(absint("99999999999999999999999"), i64::MAX.unsigned_abs());
}

async fn location(site: &Arc<Site>, uri: &str) -> String {
    let reply = request(site, "GET", uri).await;
    assert_eq!(reply.status, StatusCode::MOVED_PERMANENTLY, "{uri}");
    assert!(reply.body.is_empty());
    reply.headers["location"].to_str().unwrap().to_string()
}

#[tokio::test]
async fn canonical_redirects_match_wordpress() {
    let site = fixture_site(Some("http://127.0.0.1:8081")).await;
    let home = "http://127.0.0.1:8081";
    // Locations recorded from PHP WordPress on the same database.
    for (uri, expected) in [
        ("/?p=2", "/?page_id=2"),
        ("/?p=2&x=1", "/?page_id=2&x=1"),
        // robots.txt and sitemaps wait for the redirects.
        ("/?robots=1&p=2", "/?page_id=2&robots=1"),
        ("/?p=1&feed=rss2&robots=1", "/?feed=rss2&p=1&robots=1"),
        ("/?p=2&sitemap=index", "/?page_id=2&sitemap=index"),
        (
            "/?p=1&feed=rss2&sitemap=index",
            "/?feed=rss2&p=1&sitemap=index",
        ),
        ("/?robots=1&p=1.", "/?robots=1&p=1"),
        // An attachment ID or name that is a post's or a page's.
        ("/?attachment_id=1", "/?p=1"),
        ("/?attachment_id=2", "/?page_id=2"),
        ("/?attachment_id=-1", "/?p=1"),
        ("/?attachment_id=1x", "/?p=1"),
        ("/?attachment_id=1&x=y", "/?p=1&x=y"),
        ("/?attachment_id=1&cpage=2", "/?p=1&cpage=2"),
        ("/?attachment_id=1&s=x", "/?p=1&s=x"),
        ("/?attachment_id=1&cat=1", "/?p=1&cat=1"),
        ("/?attachment_id=1&paged=2", "/?p=1&paged=2"),
        ("/?attachment_id=1&page=2", "/?p=1&page=2"),
        ("/?subpost_id=1", "/?p=1&subpost_id=1"),
        ("/?subpost_id=2", "/?page_id=2&subpost_id=2"),
        ("/?subpost_id=1&attachment_id=2", "/?p=1&subpost_id=1"),
        ("/?attachment=hello-world", "/?p=1&attachment=hello-world"),
        (
            "/?attachment=sample-page",
            "/?page_id=2&attachment=sample-page",
        ),
        ("/?attachment=sam", "/?page_id=2&attachment=sam"),
        ("/?subpost=hello-world", "/?p=1&subpost=hello-world"),
        (
            "/?attachment=a/hello-world",
            "/?p=1&attachment=a%2Fhello-world",
        ),
        ("/?x=1&p=2&&y", "/?page_id=2&x=1&y"),
        // Control bytes in a name are dropped or kept encoded.
        ("/?p=2&%0A=1", "/?page_id=2&=1"),
        ("/?p=2&a%0D%0Ab=%0D%0A", "/?page_id=2&ab="),
        ("/?p=2&c%00d=%00", "/?page_id=2&c=%00"),
        ("/?p=2&e%01%7F=%01%7F", "/?page_id=2&e%01%7F=%01%7F"),
        (
            "/index.php?p=1&v%5B%0A%5D=%09%0B%0C",
            "/?p=1&v%5B%5D=%09%0B%0C",
        ),
        ("/?page_id=1", "/?p=1"),
        ("/no/such/path", "/no/such/path/"),
        ("/robots.txt", "/robots.txt/"),
        ("/robots.txt?a=b", "/robots.txt/?a=b"),
        ("/index.php", "/"),
        ("/index.php?p=1", "/?p=1"),
        ("/blog/index.php", "/blog/"),
        // A post's feed goes to its comments feed link.
        ("/?p=1&feed=rss2", "/?feed=rss2&p=1"),
        ("/?page_id=2&feed=rss2", "/?feed=rss2&page_id=2"),
        ("/?p=1&feed=atom", "/?feed=atom&p=1"),
        ("/?x=1&p=1&feed=rss2", "/?feed=rss2&p=1&x=1"),
        ("/?p=1&feed=rss", "/?feed=rss2&p=1"),
        ("/?feed=rss&p=1", "/?feed=rss2&p=1"),
        (
            "/?page_id=2&feed=rss2&cpage=2",
            "/?feed=rss2&page_id=2&cpage=2",
        ),
        ("/?p=1&feed=rdf", "/?feed=rdf&p=1"),
        ("/?p=2&feed=rss2", "/?page_id=2&feed=rss2"),
        ("/?page_id=1&feed=rss2", "/?p=1&feed=rss2"),
        ("/?p=1&feed=rss2&x=a+b", "/?feed=rss2&p=1&x=a%20b"),
        ("/?p=1&feed=comments-rss2", "/?feed=comments-rss2&p=1"),
        ("/?p=01&feed=rss2", "/?feed=rss2&p=01"),
        ("/?p=1&feed=rss2&x[]=1", "/?feed=rss2&p=1&x%5B0%5D=1"),
        (
            "/?p=1&withoutcomments=1&feed=rss2",
            "/?feed=rss2&p=1&withoutcomments=1",
        ),
        ("/?p=1&feed=feed", "/?feed=feed&p=1"),
        ("/?p=1&&feed=rss2", "/?feed=rss2&p=1"),
        ("/?p=1&feed=rss2&x=%7E", "/?feed=rss2&p=1&x=~"),
        ("/?p=1&page_id=0&feed=rss2", "/?feed=rss2&p=1"),
        ("/?p=1&feed=rss2&preview=1", "/?feed=rss2&p=1"),
        // The last clean up of the query, and `page_id` over `p`.
        ("/?p=1.", "/?p=1"),
        ("/?p=1%20", "/?p=1"),
        ("/?cat=1%2E", "/?cat=1"),
        ("/?page_id=2)", "/?page_id=2"),
        ("/?p=1%E2%80%9D", "/?p=1"),
        ("/?x=1&p=1.", "/?x=1&p=1"),
        ("/?cat=&p=1", "/?p=1"),
        ("/?x=1&tag=", "/?x=1"),
        ("/?p=", "/"),
        ("/?page_id=&x=1", "/?x=1"),
        ("/?p=&p=1", "/?p=1"),
        ("/?p=1&page_id=2", "/?page_id=2"),
        ("/?p=2&page_id=2", "/?page_id=2"),
        ("/?p=999&page_id=2", "/?page_id=2"),
        ("/?p=2&cat=", "/?page_id=2"),
        ("/?feed=rss2&p=1.", "/?feed=rss2&p=1"),
        ("/?p=1.&feed=rss2", "/?feed=rss2&p=1"),
        ("/?cat=&feed=rss2", "/?feed=rss2"),
        ("/?p=1&s=x&cat=", "/?p=1&s=x"),
        ("/?page_id=2&s=x&tag=", "/?page_id=2&s=x"),
        // Invalid dates go to their year or month, a negative `p` to the
        // `page_id` with it.
        ("/?year=2026&monthnum=13", "/?m=2026"),
        ("/?year=2026&monthnum=13&x=1", "/?m=2026&x=1"),
        ("/?year=2026&monthnum=2&day=30", "/?m=202602"),
        ("/?x=1&year=2026&monthnum=2&day=30", "/?m=202602&x=1"),
        ("/?p=-1&page_id=2", "/?page_id=2"),
        ("/?year=2026&monthnum=13&day=5", "/?m=202613"),
        ("/?year=2026&monthnum=4&day=31", "/?m=202604"),
        ("/?year=40000&monthnum=1&day=1", "/?m=4000001"),
        ("/?year=4294967297&monthnum=1&day=1", "/?m=429496729701"),
        ("/?year=2026&monthnum=2&day=29", "/?m=202602"),
        ("/?year=1900&monthnum=2&day=29", "/?m=190002"),
        // A `name` or `pagename` that finds nothing goes where
        // `redirect_guess_404_permalink()` guesses.
        ("/?name=sample-page", "/?page_id=2"),
        ("/?pagename=hello-world", "/?p=1"),
        ("/?name=hel", "/?p=1"),
        ("/?pagename=sam", "/?page_id=2"),
        ("/?pagename=a/sample-page", "/?page_id=2"),
        ("/?name=sam&post_type=nope", "/?page_id=2"),
        ("/?name=hel&post_type=page", "/?p=1"),
        ("/?name=hello&year=2026&x[]=1", "/?p=1&year=2026&x%5B0%5D=1"),
        ("/?name=hello-world&page=2", "/?p=1"),
        ("/?name=hel&year=0", "/?p=1&year=0"),
        ("/?name=hel&page=1", "/?p=1"),
        ("/?name=hel&page_id=0", "/?p=1"),
        ("/?pagename=sam&page_id=0", "/?page_id=0"),
        (
            "/?year=2026&monthnum=2&day=31&name=&x=1",
            "/?m=202602&name&x=1",
        ),
        ("/?feed=&name=hello", "/?p=1"),
        ("/?page=&name=hello", "/?p=1"),
        // The other arguments parsed and encoded again, the link's own in
        // place, an array `p` among them.
        ("/?p=2&x[]=1", "/?page_id=2&x%5B0%5D=1"),
        ("/?page_id=1&p[]=3", "/?p%5B0%5D=3"),
        ("/?p[x]=1&page_id=2", "/?page_id=2"),
        ("/?p=2&preview=1", "/?page_id=2"),
        ("/?year=2026&monthnum=2&day=30&m=2026", "/?m=2026"),
        ("/?x[]=1&year=2026&monthnum=13", "/?m=2026&x%5B0%5D=1"),
        ("/?p=-1&year=2026&monthnum=2&day=30", "/?m=202602&p=-1"),
    ] {
        assert_eq!(
            location(&site, uri).await,
            format!("{home}{expected}"),
            "{uri}"
        );
    }
    // At its link, or with no such post, a feed is served; a clean up that
    // would clean up again, an ID of 0 and a search are not redirected.
    for (uri, status) in [
        ("/?feed=rss2&p=1", StatusCode::OK),
        ("/?feed=rss2&p=1&x=1", StatusCode::OK),
        ("/?p=999&feed=rss2", StatusCode::OK),
        ("/?p=&cat=", StatusCode::OK),
        ("/?p=&cat=&x=1", StatusCode::OK),
        ("/?p=0", StatusCode::OK),
        ("/?p=abc", StatusCode::OK),
        ("/?page_id=2&p=0", StatusCode::OK),
        ("/?p=1&page_id=1", StatusCode::OK),
        ("/?p=1.&x=1", StatusCode::OK),
        ("/?s=&cat=", StatusCode::OK),
        ("/?s=a&cat=1,", StatusCode::OK),
        ("/?p=1&page_id=999", StatusCode::NOT_FOUND),
        ("/?feed=rss&cat=1.&page_id=", StatusCode::OK),
        ("/wp-content/x?cat=", StatusCode::NOT_FOUND),
        ("/hs-admin/?p=", StatusCode::FOUND),
        ("/?year=2026&monthnum=4&day=30", StatusCode::NOT_FOUND),
        ("/?p=-1&page_id=999", StatusCode::OK),
        ("/?p[]=1", StatusCode::OK),
        ("/?name=sam&feed=rss2", StatusCode::OK),
        ("/?pagename=privacy-policy", StatusCode::NOT_FOUND),
        (
            "/?pagename=sample-page&post_type=post",
            StatusCode::NOT_FOUND,
        ),
        ("/?name=hello-world&feed=rss2", StatusCode::OK),
    ] {
        assert_eq!(request(&site, "GET", uri).await.status, status, "{uri}");
    }
    // A trailing slash makes any path the home page.
    let reply = request(&site, "GET", "/no/such/path/").await;
    assert_eq!(reply.status, StatusCode::OK);
    assert_eq!(title(&reply.body), "HyScribe Default Install");
    let reply = request(&site, "GET", "/xindex.php/").await;
    assert_eq!(reply.status, StatusCode::OK);
}

/// `/?p=<id>` and `/?page_id=<id>` of an attachment redirect as WordPress
/// 7.2's `redirect_canonical()` does: to `get_attachment_link()` under plain
/// and pretty permalinks (independent of `wp_attachment_pages_enabled`, which
/// decides on the attachment URL itself and on `/?p=<id>&post_type=attachment`
/// for unattached files), keeping extra query arguments, and answering 404
/// without leaking slugs, titles or files for attachments the requester may
/// not see.
#[tokio::test(flavor = "multi_thread")]
async fn attachment_id_redirects_match_wordpress() {
    let _saves = admin::tests::SAVES.lock().await;
    let db = private_views::database().await;
    for sql in [
        include_str!("../../../reference/attachment-edit/content.sql"),
        include_str!("../../../reference/attachment-page/extra.sql"),
        "INSERT INTO wp_posts (ID, post_author, post_date, post_date_gmt, post_content, \
         post_title, post_excerpt, post_status, comment_status, ping_status, post_password, \
         post_name, to_ping, pinged, post_modified, post_modified_gmt, post_content_filtered, \
         post_parent, guid, menu_order, post_type, post_mime_type, comment_count) VALUES \
         (9901, 1, '2026-06-03 10:00:00', '2026-06-03 10:00:00', '', 'Auto file', '', \
          'auto-draft', 'open', 'closed', '', 'auto-file', '', '', '2026-06-03 10:00:00', \
          '2026-06-03 10:00:00', '', 0, \
          'http://127.0.0.1:8081/wp-content/uploads/2026/06/auto.png', 0, 'attachment', \
          'image/png', 0), \
         (9902, 1, '2026-06-03 10:00:00', '2026-06-03 10:00:00', '', 'Trashed private', '', \
          'trash', 'open', 'open', '', 'trashed-private__trashed', '', '', \
          '2026-06-03 10:00:00', '2026-06-03 10:00:00', '', 0, \
          'http://127.0.0.1:8081/?p=9902', 0, 'post', '', 0), \
         (9903, 1, '2026-06-03 10:00:00', '2026-06-03 10:00:00', '', 'On trashed private', '', \
          'inherit', 'open', 'closed', '', 'on-trashed-private', '', '', \
          '2026-06-03 10:00:00', '2026-06-03 10:00:00', '', 9902, \
          'http://127.0.0.1:8081/wp-content/uploads/2026/06/trashed-private.png', 0, \
          'attachment', 'image/png', 0), \
         (9904, 704, '2026-06-03 10:00:00', '2026-06-03 10:00:00', '', 'Sub on private', '', \
          'inherit', 'open', 'closed', '', 'sub-on-private', '', '', '2026-06-03 10:00:00', \
          '2026-06-03 10:00:00', '', 904, \
          'http://127.0.0.1:8081/wp-content/uploads/2026/06/sub-on-private.png', 0, \
          'attachment', 'image/png', 0), \
         (9905, 1, '2026-06-03 10:00:00', '2026-06-03 10:00:00', '', 'On future', '', \
          'inherit', 'open', 'closed', '', 'on-future', '', '', '2026-06-03 10:00:00', \
          '2026-06-03 10:00:00', '', 903, \
          'http://127.0.0.1:8081/wp-content/uploads/2026/06/on-future.png', 0, \
          'attachment', 'image/png', 0); \
         INSERT INTO wp_postmeta (meta_id, post_id, meta_key, meta_value) VALUES \
         (9901, 9902, '_wp_trash_meta_status', 'private'), \
         (9902, 9903, '_wp_attached_file', '2026/06/trashed-private.png'), \
         (9903, 9904, '_wp_attached_file', '2026/06/sub-on-private.png'), \
         (9904, 9905, '_wp_attached_file', '2026/06/on-future.png');",
    ] {
        private_views::execute(&db, sql).await;
    }
    let dir = tempfile::tempdir().unwrap();
    let home = "http://127.0.0.1:8081";
    let plain_off = private_views::site(&db, dir.path(), "wp_attachment_pages_enabled=0").await;
    let plain_on = private_views::site(&db, dir.path(), "wp_attachment_pages_enabled=1").await;
    let pretty_off = private_views::site(
        &db,
        dir.path(),
        "permalink_structure=%2F%25postname%25%2F&wp_attachment_pages_enabled=0",
    )
    .await;
    let pretty_on = private_views::site(
        &db,
        dir.path(),
        "permalink_structure=%2F%25postname%25%2F&wp_attachment_pages_enabled=1",
    )
    .await;
    let cat_pretty = private_views::site(
        &db,
        dir.path(),
        "permalink_structure=%2F%25category%25%2F%25postname%25%2F&wp_attachment_pages_enabled=0",
    )
    .await;
    let admin = private_views::logged_in(&plain_off, "admin").await;
    let editor = private_views::logged_in(&plain_off, "editor").await;
    let subscriber = private_views::logged_in(&plain_off, "subscriber").await;

    let get = |site: &Arc<Site>, uri: &str, cookie: &str| {
        let (site, uri, cookie) = (Arc::clone(site), uri.to_string(), cookie.to_string());
        async move { answer_with(router(site), "GET", &uri, &cookie).await }
    };
    let assert_redirect = |reply: &Reply, expected: &str, label: &str| {
        assert_eq!(reply.status, StatusCode::MOVED_PERMANENTLY, "{label}");
        assert!(reply.body.is_empty(), "{label}");
        assert_eq!(
            reply.headers["location"].to_str().unwrap(),
            format!("{home}{expected}"),
            "{label}"
        );
    };
    let assert_not_found = |reply: &Reply, label: &str| {
        assert_eq!(reply.status, StatusCode::NOT_FOUND, "{label}");
        assert!(!reply.headers.contains_key("location"), "{label}");
        for secret in [
            "secret-plans",
            "admin-private",
            "private-folder",
            "private-shot",
            "kept-file",
            "draft-attachment",
            "binned",
            "gone.png",
            "shot.png",
            "kept.png",
            "auto-file",
            "trashed-private",
            "on-future",
            "admin-future",
        ] {
            assert!(!reply.body.contains(secret), "{label} leaked {secret}");
        }
    };

    // Plain permalinks: `/?p=` and `/?page_id=` redirect to `/?attachment_id=`
    // whether attachment pages are off or on.
    for (label, site) in [("plain_off", &plain_off), ("plain_on", &plain_on)] {
        for (uri, expected) in [
            ("/?p=801", "/?attachment_id=801"),
            ("/?page_id=801", "/?attachment_id=801"),
            ("/?p=807", "/?attachment_id=807"),
            ("/?page_id=807", "/?attachment_id=807"),
            ("/?p=9016", "/?attachment_id=9016"),
            ("/?page_id=9016", "/?attachment_id=9016"),
            ("/?p=9002", "/?attachment_id=9002"),
            ("/?p=9003", "/?attachment_id=9003"),
            ("/?p=9004", "/?attachment_id=9004"),
            ("/?p=9005", "/?attachment_id=9005"),
            ("/?p=815", "/?attachment_id=815"),
            ("/?page_id=815", "/?attachment_id=815"),
            // Other arguments beside `?p=` and `?page_id=`.
            ("/?p=801&x=y", "/?attachment_id=801&x=y"),
            ("/?x=1&p=801&y[]=2", "/?attachment_id=801&x=1&y%5B0%5D=2"),
            ("/?page_id=801&x=y", "/?attachment_id=801&x=y"),
            ("/?p=801&preview=true", "/?attachment_id=801"),
            ("/?p=801&page=2", "/?attachment_id=801&page=2"),
            (
                "/?p=801&paged=2&cpage=2&s=hello&cat=1",
                "/?attachment_id=801&paged=2&cpage=2&s=hello&cat=1",
            ),
            ("/?p=801&robots=1", "/?attachment_id=801&robots=1"),
            ("/?p=801&sitemap=index", "/?attachment_id=801&sitemap=index"),
            ("/?p=801&feed=rss2", "/?attachment_id=801&feed=rss2"),
            ("/?p=801&feed=rss", "/?attachment_id=801&feed=rss2"),
            ("/?p=801&error=404", "/?attachment_id=801&error=404"),
            ("/?p=-1&page_id=801", "/?attachment_id=801"),
            ("/?p=1&page_id=801", "/?attachment_id=801"),
            ("/?p=801&page_id=2", "/?page_id=2"),
            ("/?p=801.", "/?attachment_id=801"),
            ("/?p=801&cat=", "/?attachment_id=801"),
            ("/?p=801&page_id=0", "/?attachment_id=801"),
            ("/?p=801&attachment_id=0", "/?attachment_id=0"),
            ("/?p=1&post_type=attachment", "/?p=1"),
            ("/?page_id=2&post_type=attachment", "/?page_id=2"),
            // An auto-draft leaves `redirect_canonical()`'s query cleanup on
            // when the cleaned argument ends the query string.
            ("/?p=9901.", "/?p=9901"),
            (
                "/?post_type=attachment&p=9901.",
                "/?post_type=attachment&p=9901",
            ),
            ("/?p=-1&page_id=9901&cat=", "/?p=-1&page_id=9901"),
            (
                "/?p=801&post_type=attachment&feed=rss2",
                "/?feed=rss2&p=801",
            ),
        ] {
            let reply = get(site, uri, "").await;
            assert_redirect(&reply, expected, &format!("{label} {uri}"));
        }
        // Hidden attachments answer 404 to a visitor and never leak or clean up.
        for uri in [
            "/?p=805",
            "/?page_id=805",
            "/?p=9015",
            "/?p=945",
            "/?p=947",
            "/?p=808",
            "/?p=803",
            "/?page_id=803",
            "/?p=943",
            "/?page_id=943",
            "/?p=949",
            "/?page_id=949",
            "/?p=813",
            "/?page_id=813",
            "/?p=9903",
            "/?p=811",
            "/?page_id=811",
            "/?p=950",
            "/?page_id=950",
            "/?p=810",
            "/?page_id=810",
            "/?p=9901",
            "/?page_id=9901",
            "/?p=9905",
            "/?page_id=9905",
            "/?p=810.",
            "/?p=805.",
            "/?p=803.",
            "/?p=811.",
            "/?p=9901.&post_type=attachment",
            "/?post_type=attachment&p=810.",
        ] {
            let reply = get(site, uri, "").await;
            assert_not_found(&reply, &format!("{label} visitor {uri}"));
        }
        // Negative `p` with a hidden `page_id` answers the 404 page with no redirect.
        for uri in [
            "/?p=-1&page_id=805",
            "/?p=-1&page_id=803",
            "/?p=-1&page_id=810&cat=",
        ] {
            let reply = get(site, uri, "").await;
            assert_eq!(reply.status, StatusCode::OK, "{label} {uri}");
            assert!(!reply.headers.contains_key("location"), "{label} {uri}");
        }
        // Logged in users who may read private attachments get the redirect;
        // drafts, trash and auto-drafts still answer 404 even for administrators.
        for (who, cookie) in [("admin", &admin), ("editor", &editor)] {
            for (uri, expected) in [
                ("/?p=803", "/?attachment_id=803"),
                ("/?p=943", "/?attachment_id=943"),
                ("/?page_id=943", "/?attachment_id=943"),
                ("/?p=949", "/?attachment_id=949"),
                ("/?page_id=949", "/?attachment_id=949"),
                ("/?p=811", "/?attachment_id=811"),
                ("/?page_id=811", "/?attachment_id=811"),
                ("/?p=950", "/?attachment_id=950"),
                ("/?page_id=950", "/?attachment_id=950"),
                ("/?p=9903", "/?attachment_id=9903"),
                ("/?p=-1&page_id=943", "/?attachment_id=943"),
            ] {
                let reply = get(site, uri, cookie).await;
                assert_redirect(&reply, expected, &format!("{label} {who} {uri}"));
            }
            for uri in [
                "/?p=805",
                "/?p=945",
                "/?p=810",
                "/?p=813",
                "/?p=9901",
                "/?p=9905",
                "/?p=901&post_type=attachment",
            ] {
                let reply = get(site, uri, cookie).await;
                assert_not_found(&reply, &format!("{label} {who} {uri}"));
            }
        }
        // A subscriber may not read others' private attachments, only their own.
        for uri in ["/?p=943", "/?p=949", "/?p=950", "/?p=811"] {
            let reply = get(site, uri, &subscriber).await;
            assert_not_found(&reply, &format!("{label} subscriber {uri}"));
        }
        let own = get(site, "/?p=9904", &subscriber).await;
        assert_redirect(&own, "/?attachment_id=9904", &format!("{label} sub own"));
    }

    // Following `/?p=801` -> `/?attachment_id=801` obeys `wp_attachment_pages_enabled`.
    let followed_off = get(&plain_off, "/?attachment_id=801", "").await;
    assert_redirect(
        &followed_off,
        "/wp-content/uploads/2026/03/sunset.jpg?attachment_id=801",
        "plain_off follow",
    );
    let followed_on = get(&plain_on, "/?attachment_id=801", "").await;
    assert_eq!(followed_on.status, StatusCode::OK);
    assert!(followed_on.body.contains("single-attachment"));

    // `/?p=<id>&post_type=attachment` and `/?page_id=<id>&post_type=attachment`
    // query attachments directly: attached ones stay 200 under plain permalinks,
    // unattached ones obey `wp_attachment_pages_enabled`.
    for site in [&plain_off, &plain_on] {
        for uri in [
            "/?p=801&post_type=attachment",
            "/?page_id=801&post_type=attachment",
            "/?p=9005&post_type=attachment",
        ] {
            let reply = get(site, uri, "").await;
            assert_eq!(reply.status, StatusCode::OK, "{uri}");
            assert!(!reply.headers.contains_key("location"), "{uri}");
        }
    }
    for (uri, expected) in [
        (
            "/?p=807&post_type=attachment",
            "/wp-content/uploads/2024/02/logo.svg?p=807&post_type=attachment",
        ),
        (
            "/?page_id=807&post_type=attachment",
            "/wp-content/uploads/2024/02/logo.svg?page_id=807&post_type=attachment",
        ),
    ] {
        assert_redirect(
            &get(&plain_off, uri, "").await,
            expected,
            &format!("plain_off {uri}"),
        );
        let on = get(&plain_on, uri, "").await;
        assert_eq!(on.status, StatusCode::OK, "plain_on {uri}");
        assert!(!on.headers.contains_key("location"), "plain_on {uri}");
    }
    assert_redirect(
        &get(&plain_on, "/?p=807&post_type=attachment&feed=rss2", "").await,
        "/?feed=rss2&attachment_id=807",
        "plain_on unattached post_type=attachment feed",
    );

    // Only attachments inherit their parent's status in `get_post_status()`.
    let revision = Post {
        id: 909,
        post_type: "revision".into(),
        status: "inherit".into(),
        parent: 908,
        ..Post::default()
    };
    assert_eq!(effective_status(&plain_off, &revision).await, "inherit");

    // Pretty permalinks (`/%postname%/`): `/?p=` and `/?page_id=` redirect to
    // `get_attachment_link()` under both values of `wp_attachment_pages_enabled`.
    for (label, site) in [("pretty_off", &pretty_off), ("pretty_on", &pretty_on)] {
        for (uri, expected) in [
            ("/?p=801", "/hello-world/sunset-dusk-sea/"),
            ("/?page_id=801", "/hello-world/sunset-dusk-sea/"),
            ("/?p=801&x=y", "/hello-world/sunset-dusk-sea/?x=y"),
            ("/?page_id=801&x=y", "/hello-world/sunset-dusk-sea/?x=y"),
            ("/?p=801&preview=true", "/hello-world/sunset-dusk-sea/"),
            (
                "/?p=801&page=2&paged=2&cpage=2",
                "/hello-world/sunset-dusk-sea/?page=2&paged=2&cpage=2",
            ),
            ("/?p=807", "/logo/"),
            ("/?page_id=807", "/logo/"),
            ("/?p=9016", "/sample-page/photo-on-page/"),
            ("/?page_id=9016", "/sample-page/photo-on-page/"),
            ("/?p=9005", "/nowhere/"),
            // Invalid, non-viewable or trashed parents fall back to plain links.
            ("/?p=9002", "/?attachment_id=9002"),
            ("/?p=9003", "/?attachment_id=9003"),
            ("/?p=9004", "/?attachment_id=9004"),
            ("/?p=815", "/?attachment_id=815"),
            ("/?p=-1&page_id=801", "/hello-world/sunset-dusk-sea/"),
            ("/?p=1&post_type=attachment", "/hello-world/"),
            ("/?page_id=2&post_type=attachment", "/sample-page/"),
            (
                "/?p=801&post_type=attachment",
                "/hello-world/sunset-dusk-sea/",
            ),
            (
                "/?page_id=801&post_type=attachment",
                "/hello-world/sunset-dusk-sea/?post_type=attachment",
            ),
        ] {
            let reply = get(site, uri, "").await;
            assert_redirect(&reply, expected, &format!("{label} {uri}"));
        }
        for uri in [
            "/?p=803", "/?p=805", "/?p=808", "/?p=810", "/?p=811", "/?p=813", "/?p=9015",
            "/?p=943", "/?p=949", "/?p=950", "/?p=9903",
        ] {
            let reply = get(site, uri, "").await;
            assert_not_found(&reply, &format!("{label} visitor {uri}"));
        }
        // Logged in readers get the pretty link when they may read the parent too;
        // a trashed parent or an unreadable private parent stays plain.
        for (uri, expected) in [
            ("/?p=803", "/secret-plans/notes/"),
            ("/?p=943", "/admin-private/private-attachment/"),
            ("/?page_id=943", "/admin-private/private-attachment/"),
            ("/?p=949", "/private-folder/on-a-private/"),
            ("/?page_id=949", "/private-folder/on-a-private/"),
            ("/?p=811", "/private-shot/"),
            ("/?page_id=811", "/private-shot/"),
            ("/?p=950", "/kept-file/"),
            ("/?p=9903", "/?attachment_id=9903"),
            ("/?p=-1&page_id=943", "/admin-private/private-attachment/"),
            (
                "/?p=943&post_type=attachment",
                "/admin-private/private-attachment/",
            ),
        ] {
            let reply = get(site, uri, &admin).await;
            assert_redirect(&reply, expected, &format!("{label} admin {uri}"));
        }
        // Subscriber 704 authored 9904 on admin's private post 904: must not leak
        // `admin-private` in the redirect location.
        let sub_own = get(site, "/?p=9904", &subscriber).await;
        assert_redirect(
            &sub_own,
            "/?attachment_id=9904",
            &format!("{label} subscriber own on private parent"),
        );
        for uri in ["/?p=943", "/?p=950"] {
            let reply = get(site, uri, &subscriber).await;
            assert_not_found(&reply, &format!("{label} subscriber {uri}"));
        }
        for uri in ["/?p=805", "/?p=810", "/?p=813"] {
            let reply = get(site, uri, &admin).await;
            assert_not_found(&reply, &format!("{label} admin {uri}"));
        }
    }

    // Following `/hello-world/sunset-dusk-sea/` obeys `wp_attachment_pages_enabled`.
    let pretty_follow_off = get(&pretty_off, "/hello-world/sunset-dusk-sea/", "").await;
    assert_redirect(
        &pretty_follow_off,
        "/wp-content/uploads/2026/03/sunset.jpg",
        "pretty_off follow",
    );
    let pretty_follow_on = get(&pretty_on, "/hello-world/sunset-dusk-sea/", "").await;
    assert_eq!(pretty_follow_on.status, StatusCode::OK);
    assert!(pretty_follow_on.body.contains("single-attachment"));

    // Pretty `/?p=<unattached>&post_type=attachment` obeys `wp_attachment_pages_enabled`,
    // and `/?attachment_id=943` as admin under pretty permalinks links through the parent.
    assert_redirect(
        &get(&pretty_off, "/?p=807&post_type=attachment", "").await,
        "/wp-content/uploads/2024/02/logo.svg",
        "pretty_off unattached post_type=attachment",
    );
    assert_redirect(
        &get(&pretty_on, "/?p=807&post_type=attachment", "").await,
        "/logo/",
        "pretty_on unattached post_type=attachment",
    );
    assert_redirect(
        &get(&pretty_off, "/?p=9005&post_type=attachment", "").await,
        "/",
        "pretty_off no-file post_type=attachment",
    );
    assert_redirect(
        &get(&pretty_on, "/?p=9005&post_type=attachment", "").await,
        "/nowhere/",
        "pretty_on no-file post_type=attachment",
    );
    assert_redirect(
        &get(&pretty_off, "/?page_id=807&post_type=attachment", "").await,
        "/wp-content/uploads/2024/02/logo.svg?page_id=807&post_type=attachment",
        "pretty_off unattached page_id post_type=attachment",
    );
    let page_id_on = get(&pretty_on, "/?page_id=807&post_type=attachment", "").await;
    assert_eq!(page_id_on.status, StatusCode::OK);
    assert!(!page_id_on.headers.contains_key("location"));
    assert_redirect(
        &get(&pretty_on, "/?attachment_id=943", &admin).await,
        "/admin-private/private-attachment/",
        "pretty_on admin attachment_id=943",
    );

    // `%category%` structures insert the explicit `attachment/` marker.
    for (uri, expected) in [
        (
            "/?p=801",
            "/uncategorized/hello-world/attachment/sunset-dusk-sea/",
        ),
        ("/?p=807", "/logo/"),
        ("/?p=9016", "/sample-page/attachment/photo-on-page/"),
    ] {
        let reply = get(&cat_pretty, uri, "").await;
        assert_redirect(&reply, expected, &format!("cat_pretty {uri}"));
    }

    // A miss under an extension's post type (`post_types.rs` -> `redirect_to`)
    // redirects to a viewable or readable attachment and hides the rest.
    let mut ext_site = Arc::into_inner(private_views::site(&db, dir.path(), "").await).unwrap();
    let item = hyscribe_render::types::PostType::registered(
        "ext_item",
        &hyscribe_phpser::json_decode(br#"{"public":true}"#).unwrap(),
    );
    ext_site.rewriter = Arc::new(rewrite::Rewriter::of_types(vec![item], Vec::new()));
    let ext_site = Arc::new(ext_site);
    assert_redirect(
        &get(&ext_site, "/?post_type=ext_item&p=801", "").await,
        "/?attachment_id=801",
        "ext_item p=801",
    );
    assert_not_found(
        &get(&ext_site, "/?post_type=ext_item&p=943", "").await,
        "ext_item visitor p=943",
    );
    assert_redirect(
        &get(&ext_site, "/?post_type=ext_item&p=943", &admin).await,
        "/?attachment_id=943",
        "ext_item admin p=943",
    );
}

#[tokio::test]
async fn archives_and_searches_match_wordpress_titles() {
    let site = fixture_site(None).await;
    let name = "HyScribe Default Install";
    // Titles recorded from PHP WordPress on the same database.
    for (uri, expected) in [
        ("/?s=hello", "Search Results for &#8220;hello&#8221;"),
        ("/?s=", "Search Results for &#8220;&#8221;"),
        (
            "/?s=sample+page",
            "Search Results for &#8220;sample page&#8221;",
        ),
        (
            "/?s=nothingmatches",
            "Search Results for &#8220;nothingmatches&#8221;",
        ),
        ("/?s=%3Cb%3E", "Search Results for &#8220;&lt;b&gt;&#8221;"),
        ("/?cat=1", "Uncategorized"),
        ("/?s=hello&cat=1", "Search Results for &#8220;hello&#8221;"),
        ("/?cat=1&m=2026", "Uncategorized"),
    ] {
        let reply = request(&site, "GET", uri).await;
        assert_eq!(reply.status, StatusCode::OK, "{uri}");
        assert_eq!(
            title(&reply.body),
            format!("{expected} &#8211; {name}"),
            "{uri}"
        );
    }
    let hello = site.db.post(1).await.unwrap().unwrap();
    let year = hello.date.get(0..4).unwrap();
    let month = hello.date.get(5..7).unwrap();
    let day = hello.date.get(8..10).unwrap();
    for (m, format) in [
        (year.to_string(), "Y"),
        (format!("{year}{month}"), "F Y"),
        (format!("{year}-{month}-{day}"), "F j, Y"),
    ] {
        let reply = request(&site, "GET", &format!("/?m={m}")).await;
        assert_eq!(reply.status, StatusCode::OK, "{m}");
        assert_eq!(
            title(&reply.body),
            format!(
                "{} &#8211; {name}",
                hyscribe_render::date::format(
                    format,
                    &hello.date,
                    hyscribe_render::date::Zone::Utc
                )
            )
        );
    }
    // The search results list pages too; the home page does not.
    let reply = request(&site, "GET", "/?s=").await;
    assert!(reply.body.contains("Sample Page") && reply.body.contains("Hello world!"));
    for uri in ["/?cat=999", "/?m=1999", "/?m=12"] {
        assert_eq!(
            request(&site, "GET", uri).await.status,
            StatusCode::NOT_FOUND,
            "{uri}"
        );
    }
    // Digits only: `abc` is no date at all.
    assert_eq!(title(&request(&site, "GET", "/?m=abc").await.body), name);
    assert_eq!(
        request(&site, "GET", "/?cat=0").await.status,
        StatusCode::OK
    );
}

#[test]
fn date_parts_follow_wp_query() {
    let parts = |m| query::date_parts(m);
    assert_eq!(parts("2026"), [Some(2026), None, None, None, None, None]);
    assert_eq!(parts("0"), [None; 6]);
    assert_eq!(parts("00")[0], Some(0));
    assert_eq!(parts("2026-10")[..3], [Some(2026), Some(10), None]);
    assert_eq!(
        parts("20261027")[..4],
        [Some(2026), Some(10), Some(27), None]
    );
    assert_eq!(
        parts("202610271200"),
        [Some(2026), Some(10), Some(27), Some(12), Some(0), None]
    );
    assert_eq!(parts("20261027080815")[5], Some(15));
    assert_eq!(parts("12")[..2], [Some(12), None]);
    assert_eq!(parts("abc"), [None; 6]);
    assert_eq!(parts("20261")[..2], [Some(2026), None]);
}

#[tokio::test]
async fn admin_and_login_urls_are_clean() {
    let site = fixture_site(Some("http://127.0.0.1:8080")).await;
    let (temporary, permanent, moved) = (
        StatusCode::TEMPORARY_REDIRECT,
        StatusCode::PERMANENT_REDIRECT,
        StatusCode::MOVED_PERMANENTLY,
    );
    for (method, uri, status, expected) in [
        ("GET", "/wp-login.php", temporary, "/hs-login"),
        (
            "GET",
            "/wp-login.php?action=lostpassword",
            temporary,
            "/hs-login?action=lostpassword",
        ),
        ("POST", "/wp-login.php", temporary, "/hs-login"),
        ("GET", "/wp-admin", temporary, "/hs-admin/"),
        ("GET", "/wp-admin/", temporary, "/hs-admin/"),
        ("GET", "/wp-admin/index.php", temporary, "/hs-admin/"),
        (
            "GET",
            "/wp-admin/edit.php?post_type=page",
            temporary,
            "/hs-admin/edit?post_type=page",
        ),
        (
            "GET",
            "/wp-admin/admin.php?page=x&y=1",
            temporary,
            "/hs-admin/admin?page=x&y=1",
        ),
        (
            "POST",
            "/wp-admin/admin-ajax.php",
            temporary,
            "/hs-admin/admin-ajax",
        ),
        (
            "GET",
            "/wp-admin/css/forms.css",
            temporary,
            "/hs-admin/css/forms.css",
        ),
        ("GET", "/hs-login.php", permanent, "/hs-login"),
        ("GET", "/hs-admin", moved, "/hs-admin/"),
        ("GET", "/hs-admin?x=1&y=2", moved, "/hs-admin/?x=1&y=2"),
        ("POST", "/hs-admin", moved, "/hs-admin/"),
        (
            "GET",
            "/hs-admin/edit.php?post_type=page",
            moved,
            "/hs-admin/edit?post_type=page",
        ),
        (
            "HEAD",
            "/hs-admin/admin-ajax.php?action=x",
            moved,
            "/hs-admin/admin-ajax?action=x",
        ),
        (
            "GET",
            "/hs-admin/load-styles.php",
            moved,
            "/hs-admin/load-styles",
        ),
        ("GET", "/hs-admin/index.php", moved, "/hs-admin/"),
    ] {
        let reply = request(&site, method, uri).await;
        assert_eq!(reply.status, status, "{method} {uri}");
        assert_eq!(
            reply.headers["location"],
            format!("http://127.0.0.1:8080{expected}"),
            "{uri}"
        );
    }
    // The login screen answers; the admin's screens send visitors to it.
    assert_eq!(
        request(&site, "GET", "/hs-login").await.status,
        StatusCode::OK
    );
    for uri in ["/hs-admin/", "/hs-admin/edit"] {
        let reply = request(&site, "GET", uri).await;
        assert_eq!(reply.status, StatusCode::FOUND, "{uri}");
        let location = reply.headers["location"].to_str().unwrap();
        assert!(location.contains("/hs-login?redirect_to="), "{location}");
    }
    // Look-alikes are ordinary paths.
    for uri in ["/wp-adminx", "/wp-login.phpx", "/x/wp-admin/", "/hs-loginx"] {
        let status = request(&site, "GET", uri).await.status;
        assert!(status != temporary && status != permanent, "{uri}");
    }
    // Other methods are served in place, as the clean form would be, with
    // the query kept: a redirect would drop the body.
    for (php, clean) in [
        (
            "/hs-admin/edit.php?post_type=page",
            "/hs-admin/edit?post_type=page",
        ),
        ("/hs-admin/index.php", "/hs-admin/index"),
        (
            "/hs-admin/load-styles.php?load%5Bchunk_0%5D=forms",
            "/hs-admin/load-styles?load%5Bchunk_0%5D=forms",
        ),
        (
            "/hs-admin/admin-ajax.php?action=x",
            "/hs-admin/admin-ajax?action=x",
        ),
    ] {
        for method in ["POST", "PUT"] {
            let (old, new) = (
                request(&site, method, php).await,
                request(&site, method, clean).await,
            );
            assert_eq!(old.status, new.status, "{method} {clean}");
            assert_ne!(old.status, moved, "{method} {clean}");
            let location = |reply: &Reply| reply.headers.get("location").cloned();
            assert_eq!(location(&old), location(&new), "{method} {clean}");
            assert_eq!(old.body, new.body, "{method} {clean}");
        }
    }
}

#[test]
fn hs_admin_php_urls_are_served_in_place() {
    for (uri, served) in [
        (
            "/hs-admin/edit.php?post_type=page&a=%22",
            "/hs-admin/edit?post_type=page&a=%22",
        ),
        ("/hs-admin/admin-post.php", "/hs-admin/admin-post"),
        ("/hs-admin/edit", "/hs-admin/edit"),
        ("/hs-admin/css/x.css", "/hs-admin/css/x.css"),
        ("/wp-admin/edit.php", "/wp-admin/edit.php"),
    ] {
        assert_eq!(in_place(uri.parse().unwrap()), served, "{uri}");
    }
}

#[tokio::test]
async fn static_paths_keep_their_urls() {
    let site = fixture_site(None).await;
    for uri in [
        "/wp-content/uploads/2026/10/photo.jpg",
        "/wp-content/themes/twentytwentyfive/",
        "/wp-includes/js/nope.min.js",
        "/wp-content/plugins/x/",
    ] {
        // Never redirected; 404 where no file is served.
        let reply = request(&site, "GET", uri).await;
        assert_eq!(reply.status, StatusCode::NOT_FOUND, "{uri}");
        assert!(!reply.headers.contains_key("location"), "{uri}");
    }
}

#[tokio::test]
async fn the_front_page_links_to_home() {
    let base = fixture_site(Some("http://example.test")).await;
    let mut options = base.options.clone();
    Arc::make_mut(&mut options).insert("show_on_front".into(), b"page".to_vec());
    Arc::make_mut(&mut options).insert("page_on_front".into(), b"2".to_vec());
    let site = Arc::new(Site {
        db: base.db.clone(),
        options,
        home: base.home.clone(),
        theme: Arc::new(hyscribe_render::theme::twentytwentyfive()),
        classic_styled: Arc::default(),
        styled: Arc::new(tokio::sync::Mutex::new((
            "twentytwentyfive".to_owned(),
            None,
            Arc::new(hyscribe_render::theme::twentytwentyfive()),
        ))),
        rewriter: Arc::default(),
        compiled: Arc::default(),
        salts: Vec::new(),
        salt_warning: Arc::default(),
        settings_return: Arc::default(),
        sessions: None,
        writer: None,
        accounts: None,
        defined: Vec::new(),
        urls: Vec::new(),
        public_users: true,
        author_archives: false,
        random_pools: crate::random::Pools::default(),
        proxies: None,
        time_limit: crate::DEFAULT_TIME_LIMIT,
        constants: hyscribe_config::Constants::default(),
        limiter: Arc::new(login::limits::Limiter::new(Default::default())),
        uploads: None,
        extensions: None,
        registry: None,
        browser_install: None,
        running: None,
        install: unconfigured(),
        fetch: None,
        feed_hosts: Arc::default(),
        embed_hosts: Arc::default(),
        oembeds: Arc::default(),
        mailer: Arc::new(crate::mail_off()),
        hooks: Arc::new(()),
        page_cache: None,
        cdn_ttl: None,
        overlay: Arc::default(),
        fetches: Arc::default(),
        waits: Arc::default(),
        switches: Arc::default(),
        user_switching: false,
        write_budget: Arc::new((usize::MAX.into(), 0.into())),
    });
    // Search results list the front page with a link to it.
    let reply = request(&site, "GET", "/?s=sample").await;
    assert!(
        reply
            .body
            .contains(r#"<a href="http://example.test/" target="_self" >Sample Page</a>"#),
        "{}",
        reply.body
    );
}

#[tokio::test]
async fn a_render_that_panics_is_a_server_error() {
    let site = fixture_site(None).await;
    let panicked = tokio::spawn(async { panic!("render bug") })
        .await
        .unwrap_err();
    let page = Page {
        status: StatusCode::OK,
        title: document_title(&site, "x".into(), Paging::default(), false),
        candidates: Vec::new(),
        request: hyscribe_render::site::Request::default(),
        hidden: false,
    };
    let rendered = rendered(&site, page, Err(panicked));
    assert_eq!(rendered.status, StatusCode::INTERNAL_SERVER_ERROR);
    assert!(!rendered.document.contains("render bug"));
}

#[tokio::test]
async fn templates_follow_the_hierarchy() {
    let site = fixture_site(None).await;
    // The single template shows the post date; the page template does not.
    assert!(
        request(&site, "GET", "/?p=1")
            .await
            .body
            .contains("wp-block-post-date")
    );
    assert!(
        !request(&site, "GET", "/?page_id=2")
            .await
            .body
            .contains("wp-block-post-date")
    );
    let search = request(&site, "GET", "/?s=hello").await;
    assert!(
        search
            .body
            .contains("<body class=\"search search-results wp-embed-responsive")
    );
    assert!(
        search
            .body
            .contains("Search results for: &#8220;hello&#8221;")
    );
    let category = request(&site, "GET", "/?cat=1").await;
    assert!(
        category
            .body
            .contains("Category: <span>Uncategorized</span>")
    );
    // Post classes come from the post's terms.
    assert!(category.body.contains("hentry category-uncategorized"));
    // A category with a date is both archives, as PHP's body_class() says.
    let dated = request(&site, "GET", "/?cat=1&m=2026").await;
    assert!(
        dated
            .body
            .contains("<body class=\"archive date category category-uncategorized ")
    );
    assert!(!category.body.contains("<body class=\"archive date"));
    let missing = request(&site, "GET", "/?p=999").await;
    assert!(missing.body.contains("<body class=\"error404 "));
}

/// The list page of `query`.
async fn listed(site: &Site, query: &HashMap<String, String>) -> Page {
    let main = main_query(site, query, false).await.unwrap();
    list(site, query, false, main, None).await.unwrap().0
}

#[tokio::test]
async fn routes_give_the_request_state() {
    let site = fixture_site(None).await;
    let recent = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64
        - 60;
    let home = listed(&site, &HashMap::new()).await;
    assert!(home.request.front_page && home.request.home && home.request.now > recent);
    assert_eq!(home.request.post, Some(1));
    let search = HashMap::from([("s".to_string(), "a".to_string())]);
    let search = listed(&site, &search).await;
    assert_eq!(
        (search.request.found_posts, search.request.max_pages),
        (2, 1)
    );
    let post = site.db.post(1).await.unwrap().unwrap();
    let single = single_page(&site, post, Paging::default());
    assert_eq!(
        (single.request.queried_object_id, single.request.post),
        (1, Some(1))
    );
    assert!(single.request.singular && single.request.now > recent);
    assert_eq!(single.request.found_posts, 1);
    let missing = not_found(&site, false);
    assert!(missing.request.not_found && missing.request.now > recent);
}

/// `get_attachment_template()`'s names lead an attachment's hierarchy.
#[tokio::test]
async fn an_attachments_template_names_follow_its_mime_type() {
    let site = fixture_site(None).await;
    let post = site.db.post(1).await.unwrap().unwrap();
    let names = |post: Post| single_page(&site, post, Paging::default()).candidates;
    let tail = ["single-attachment-hello-world", "single-attachment"];
    let mut attachment = post.clone();
    attachment.post_type = "attachment".into();
    attachment.name = b"hello-world".to_vec();
    attachment.mime_type = "image/png".into();
    let want = ["image-png", "png", "image", "attachment"];
    assert_eq!(names(attachment.clone())[..4], want);
    assert_eq!(names(attachment.clone())[4..6], tail);
    attachment.mime_type = "image".into();
    let got = names(attachment.clone());
    assert_eq!(got[..2], ["image", "attachment"]);
    assert_eq!(got[2..4], tail);
    // Found by the path of a page, a page's names follow its own.
    let page = single_page(&site, attachment, Paging::default());
    assert_eq!(
        attachment_page::as_page_templates(&page),
        [
            "image",
            "attachment",
            "page-hello-world",
            "page-1",
            "page",
            "singular",
            "index"
        ]
    );
    assert!(!names(post).contains(&"attachment".to_string()));
}

/// `get_post_meta( $id, $key )` answers every value, as the feed's
/// enclosures read it.
#[tokio::test(flavor = "multi_thread")]
async fn reads_give_every_post_meta_value() {
    use hyscribe_render::site::Site as _;
    let site = fixture_site(None).await;
    let handle = tokio::runtime::Handle::current();
    tokio::task::spawn_blocking(move || {
        let reads = Reads::new(&site, handle);
        for primed in [false, true] {
            if primed {
                let posts = [1, 2].map(|id| reads.post(id).unwrap());
                reads.prime(&posts);
            }
            assert_eq!(
                reads.post_meta_all(2, "_wp_page_template"),
                [Some(b"default".to_vec())]
            );
            assert!(reads.post_meta_all(1, "_thumbnail_id").is_empty());
        }
    })
    .await
    .unwrap();
}

/// A site whose tables do not exist, so each of its reads fails, with
/// `rewriter` as its rewriter.
pub(crate) async fn missing_tables(rewriter: crate::rewrite::Rewriter) -> Arc<Site> {
    let mut config = fixture_config();
    config.prefix = hyscribe_config::Prefix::new("missing_").unwrap();
    site_over(rewriter, config).await
}

/// A bare site over `config`, with `rewriter` as its rewriter.
pub(crate) async fn site_over(rewriter: crate::rewrite::Rewriter, config: Database) -> Arc<Site> {
    Arc::new(Site {
        db: Db::connect(&config).await.unwrap(),
        options: Arc::default(),
        home: String::new(),
        theme: Arc::new(hyscribe_render::theme::twentytwentyfive()),
        classic_styled: Arc::default(),
        styled: Arc::new(tokio::sync::Mutex::new((
            "twentytwentyfive".to_owned(),
            None,
            Arc::new(hyscribe_render::theme::twentytwentyfive()),
        ))),
        rewriter: Arc::new(rewriter),
        compiled: Arc::default(),
        salts: Vec::new(),
        salt_warning: Arc::default(),
        settings_return: Arc::default(),
        sessions: None,
        writer: None,
        accounts: None,
        defined: Vec::new(),
        urls: Vec::new(),
        public_users: true,
        author_archives: false,
        random_pools: crate::random::Pools::default(),
        proxies: None,
        time_limit: crate::DEFAULT_TIME_LIMIT,
        constants: hyscribe_config::Constants::default(),
        limiter: Arc::new(login::limits::Limiter::new(Default::default())),
        uploads: None,
        extensions: None,
        registry: None,
        browser_install: None,
        running: None,
        install: unconfigured(),
        fetch: None,
        feed_hosts: Arc::default(),
        embed_hosts: Arc::default(),
        oembeds: Arc::default(),
        mailer: Arc::new(crate::mail_off()),
        hooks: Arc::new(()),
        page_cache: None,
        cdn_ttl: None,
        overlay: Arc::default(),
        fetches: Arc::default(),
        waits: Arc::default(),
        switches: Arc::default(),
        user_switching: false,
        write_budget: Arc::new((usize::MAX.into(), 0.into())),
    })
}

/// A read that fails answers its type's default and keeps the error; the
/// site's global styles fail to load.
#[tokio::test(flavor = "multi_thread")]
async fn failed_reads_answer_defaults() {
    use hyscribe_render::site::Site as _;
    let site = missing_tables(Default::default()).await;
    // The site's global styles, read on each reload.
    assert!(site.styled_theme("twentytwentyfive").await.is_err());
    let handle = tokio::runtime::Handle::current();
    tokio::task::spawn_blocking(move || {
        let reads = Reads::new(&site, handle);
        assert!(!reads.has_published_posts());
        assert!(reads.finish().is_err());
    })
    .await
    .unwrap();
}

/// `wp_hash()` signs with `AUTH_KEY` and `AUTH_SALT`; the default install
/// stores no salts to fall back on.
#[tokio::test(flavor = "multi_thread")]
async fn wp_hash_signs_with_the_configured_salts() {
    use hyscribe_config::Secret;
    use hyscribe_render::site::Site as _;
    let db = Db::connect(&fixture_config()).await.unwrap();
    let salted = Site::load(db.clone(), None, None)
        .await
        .unwrap()
        .with_salts(vec![
            ("AUTH_KEY", Secret::new("key")),
            ("AUTH_SALT", Secret::new("salt")),
        ]);
    let bare = Site::load(db, None, None).await.unwrap();
    let handle = tokio::runtime::Handle::current();
    tokio::task::spawn_blocking(move || {
        let reads = Reads::new(&salted, handle.clone());
        let expected = hyscribe_phpser::hash_hmac_md5(b"data", b"keysalt");
        assert_eq!(reads.wp_hash(b"data"), Some(expected));
        assert_eq!(Reads::new(&bare, handle).wp_hash(b"data"), None);
    })
    .await
    .unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn reads_come_from_the_database_once() {
    use hyscribe_render::site::Site as _;
    let site = fixture_site(None).await;
    let handle = tokio::runtime::Handle::current();
    let reading = Arc::clone(&site);
    tokio::task::spawn_blocking(move || {
        let reads = Reads::new(&reading, handle);
        assert_eq!(
            reads.post_meta(2, "_wp_page_template"),
            Some(b"default".to_vec())
        );
        assert_eq!(
            reads.post_meta(2, "_wp_page_template"),
            Some(b"default".to_vec())
        );
        assert_eq!(reads.post_terms(1, "category")[0].slug, b"uncategorized");
        assert_eq!(reads.recent_comments(5)[0].id, 1);
        let uncategorized = &reads.taxonomy_terms("category")[0];
        assert_eq!(uncategorized.slug, b"uncategorized");
        assert_eq!(reads.term_posts("category"), [(1, 1)]);
        assert!(reads.term_posts("post_tag").is_empty());
        assert!(reads.has_published_posts());
        assert_eq!(reads.calendar_month("post", 2026, 10, 31).days, [27]);
        assert!(
            reads
                .calendar_month("attachment", 2026, 10, 31)
                .days
                .is_empty()
        );
        assert!(reads.has_published_type("post"));
        assert!(!reads.has_published_type("attachment"));
        let category = &reads.cloud_terms("category", 45)[0];
        assert_eq!(
            (&category.slug[..], category.count),
            (&b"uncategorized"[..], 1)
        );
        for _ in 0..2 {
            let months = reads.date_counts("post", hyscribe_model::Period::Month);
            assert_eq!(
                (months[0].year, months[0].month, months[0].posts),
                (2026, 10, 1)
            );
        }
        let query = PostQuery {
            post_types: vec!["page".into()],
            limit: 5,
            ..PostQuery::default()
        };
        assert_eq!(
            reads.query(&query).iter().map(|p| p.id).collect::<Vec<_>>(),
            [2]
        );
        let both = PostQuery {
            post_types: vec!["post".into(), "page".into()],
            limit: 1,
            ..PostQuery::default()
        };
        assert_eq!(reads.count_posts(&both), 2);
        let later = hyscribe_model::Post {
            id: 999,
            date: "2099-01-01 00:00:00".into(),
            post_type: "post".into(),
            ..hyscribe_model::Post::default()
        };
        assert_eq!(
            reads
                .adjacent_post(&later, true, None, &[], &[])
                .map(|p| p.id),
            Some(1)
        );
        reads.finish().unwrap();
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn list_filters_narrow_the_query() {
    let site = fixture_site(None).await;
    let nothing = request(&site, "GET", "/?s=nothingmatches").await;
    assert!(
        nothing
            .body
            .contains("<body class=\"search search-no-results ")
    );
    // The one post is from October 27, 2026.
    assert_eq!(
        request(&site, "GET", "/?m=202601").await.status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        request(&site, "GET", "/?m=20261001").await.status,
        StatusCode::NOT_FOUND
    );
}

/// A feed of the PHP oracle with HyScribe as the generator.
fn with_hyscribe(feed: &str) -> String {
    let (repository, version) = (env!("CARGO_PKG_REPOSITORY"), env!("CARGO_PKG_VERSION"));
    feed.replace(
        "https://wordpress.org/?v=7.2",
        &format!("{repository}?v={version}"),
    )
    .replace(
        "<generator uri=\"https://wordpress.org/\" version=\"7.2\">WordPress</generator>",
        &format!("<generator uri=\"{repository}\" version=\"{version}\">HyScribe</generator>"),
    )
    .replace(
        "<!-- generator=\"WordPress/7.2\" -->",
        &format!("<!-- generator=\"HyScribe/{version}\" -->"),
    )
}

/// The feeds with each site icon of `reference/site-icon/content.sql` set
/// against PHP's, from `reference/feed/icon-golden.sh`: only the posts
/// feed of the site prints the icon's `<image>`.
#[tokio::test]
async fn feeds_with_a_site_icon_match_php() {
    let _saves = admin::tests::SAVES.lock().await;
    let db = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_config()
    };
    hyscribe_testkit::writes::load_default_install(&db)
        .await
        .unwrap();
    let content = format!(
        "{}/../../reference/site-icon/content.sql",
        env!("CARGO_MANIFEST_DIR")
    );
    hyscribe_testkit::writes::run_sql(&db, std::fs::read_to_string(content).unwrap())
        .await
        .unwrap();
    let golden = include_str!("../../hyscribe-render/tests/golden/feed-icon.tsv");
    let mut icon = "";
    let mut site = None;
    for line in golden.lines() {
        let fields: Vec<&str> = line.split('\t').collect();
        if fields[0] != icon {
            icon = fields[0];
            let value = if icon == "-" { "0" } else { icon };
            let set = format!(
                "INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('site_icon', '{value}', 'yes') \
                 ON DUPLICATE KEY UPDATE option_value = '{value}';"
            );
            hyscribe_testkit::writes::run_sql(&db, set).await.unwrap();
            let oracle = Some("http://127.0.0.1:8081".to_string());
            let loaded = Site::load(Db::connect(&db).await.unwrap(), oracle.clone(), oracle);
            let mut loaded = loaded.await.unwrap();
            if icon == "951" {
                Arc::make_mut(&mut loaded.options)
                    .insert("permalink_structure".into(), b"/%postname%/".to_vec());
                loaded.build_rewriter();
                let pretty = Arc::new(loaded);
                let reply = request(&pretty, "GET", "/favicon.ico").await;
                assert_eq!(reply.status, StatusCode::FOUND);
                assert_eq!(
                    reply.headers[header::LOCATION],
                    "http://127.0.0.1:8081/wp-content/uploads/2026/11/icon-32x32.png"
                );
                loaded = Arc::into_inner(pretty).unwrap();
                Arc::make_mut(&mut loaded.options).insert("permalink_structure".into(), Vec::new());
                loaded.build_rewriter();
            }
            let loaded = Arc::new(loaded);
            let favicon = request(&loaded, "GET", "/?favicon=1").await;
            assert_eq!(favicon.status, StatusCode::FOUND);
            let image = match icon {
                "951" => "wp-content/uploads/2026/11/icon-32x32.png",
                "952" => "wp-content/uploads/2026/11/tiny.png",
                "953" => "wp-content/uploads/2026/11/doc-pdf-116x150.jpg",
                _ => "wp-includes/images/w-logo-gray-white-bg.png",
            };
            assert_eq!(
                favicon.headers[header::LOCATION],
                format!("http://127.0.0.1:8081/{image}")
            );
            site = Some(loaded);
        }
        let php = String::from_utf8(hyscribe_testkit::unhex(fields[2])).unwrap();
        let ours = request(site.as_ref().unwrap(), "GET", fields[1]).await;
        assert_eq!(ours.body, with_hyscribe(&php), "{icon} {}", fields[1]);
    }
    assert_eq!(golden.lines().count(), 55);
}

/// The posts feeds and their caching headers against PHP's, from
/// `reference/feed/golden.sh`, with HyScribe as the generator.
#[tokio::test]
async fn feeds_match_php() {
    let site = oracle_site().await;
    let golden = include_str!("../../hyscribe-render/tests/golden/feeds-http.tsv");
    for line in golden.lines() {
        let fields: Vec<String> = line
            .split('\t')
            .map(|f| String::from_utf8(hyscribe_testkit::unhex(f)).unwrap())
            .collect();
        let (path, sent, kept, body) = (&fields[0], &fields[1], &fields[2], &fields[3]);
        let mut request = axum::http::Request::get(path.as_str());
        for header in sent.lines() {
            let (name, value) = header.split_once(": ").unwrap();
            request = request.header(name, value);
        }
        let response = router(site.clone())
            .oneshot(request.body(axum::body::Body::empty()).unwrap())
            .await
            .unwrap();
        let header = |name| {
            response
                .headers()
                .get(name)
                .map_or("", |v| v.to_str().unwrap())
                .to_string()
        };
        let ours = [
            response.status().as_u16().to_string(),
            header(header::CONTENT_TYPE),
            header(header::LAST_MODIFIED),
            header(header::ETAG),
            header(header::LOCATION),
        ]
        .join("\n");
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        let php = with_hyscribe(body);
        assert_eq!(&ours, kept, "{path} {sent:?}");
        assert_eq!(
            String::from_utf8(bytes.to_vec()).unwrap(),
            php,
            "{path} {sent:?}"
        );
    }
    assert_eq!(golden.lines().count(), 76);
}

/// Every page of `reference/head/golden.sh`, status and HTML, against
/// PHP's, with HyScribe as the generator and without the tags held
/// back.
#[tokio::test]
async fn pages_match_php() {
    let golden = include_str!("../../hyscribe-render/tests/golden/pages.tsv");
    assert_pages(&oracle_site().await, golden).await;
    assert_eq!(golden.lines().count(), 196);
}

/// Every case of `reference/loader/golden.sh`: the favicon, trackback and
/// preview query vars, with an HTML body reduced to its robots meta tag
/// through its title and the IDs of the posts it lists.
#[tokio::test]
async fn loader_vars_match_php() {
    let site = oracle_site().await;
    let golden = include_str!("../tests/golden/loader.tsv");
    let mut failures = Vec::new();
    for line in golden.lines() {
        let fields: Vec<&str> = line.split('\t').collect();
        let path = String::from_utf8(hyscribe_testkit::unhex(fields[0])).unwrap();
        let php_body = as_hyscribe(String::from_utf8(hyscribe_testkit::unhex(fields[4])).unwrap());
        let reply = request(&site, "GET", &path).await;
        let header = |name| reply.headers.get(name).map_or("", |v| v.to_str().unwrap());
        let html = header("content-type").starts_with("text/html");
        let body = if html {
            let from = reply.body.find("<meta name='robots'");
            let to = reply.body.find("</title>").map(|at| at + "</title>".len());
            let ids: Vec<&str> = reply
                .body
                .split("wp-block-post post-")
                .skip(1)
                .map(|rest| rest.split(|c: char| !c.is_ascii_digit()).next().unwrap())
                .collect();
            from.zip(to).map_or(String::new(), |(from, to)| {
                format!(
                    "{}\nposts: {}",
                    reply.body.get(from..to).unwrap(),
                    ids.join(",")
                )
            })
        } else {
            reply.body.clone()
        };
        // A redirect's or empty page's content type is not compared.
        let typed = !php_body.is_empty();
        let ours = (
            reply.status.as_u16().to_string(),
            header("location"),
            typed.then(|| header("content-type")),
            body,
        );
        let php = (
            fields[1].to_string(),
            fields[2],
            typed.then_some(fields[3]),
            php_body,
        );
        if ours != php {
            failures.push(format!("{path}\n  php:  {php:?}\n  ours: {ours:?}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert_eq!(golden.lines().count(), 270);
    // Recorded from PHP: a HEAD request ends before the favicon or the
    // trackback. PHP links the draft page 3, which HyScribe keeps hidden.
    for (method, path) in [
        ("HEAD", "/?favicon=1"),
        ("HEAD", "/?tb=1&p=1"),
        ("GET", "/3?tb=1"),
    ] {
        let reply = request(&site, method, path).await;
        assert_eq!(reply.status, StatusCode::OK, "{path}");
        assert!(
            reply.headers.get("location").is_none() && reply.body.is_empty(),
            "{path}"
        );
    }
}

/// Every case of `reference/trackback/golden.sh`: `wp-trackback.php` and
/// trackback POSTs, with trackbacks closed.
#[tokio::test]
async fn trackbacks_match_php() {
    let site = oracle_site().await;
    let golden = include_str!("../tests/golden/trackback.tsv");
    let mut failures = Vec::new();
    for line in golden.lines() {
        let fields: Vec<&str> = line.split('\t').collect();
        let path = String::from_utf8(hyscribe_testkit::unhex(fields[1])).unwrap();
        let form = hyscribe_testkit::unhex(fields[3]);
        let mut builder = Request::builder().method(fields[0]).uri(&path);
        if !fields[2].is_empty() {
            builder = builder.header("content-type", fields[2]);
        }
        let response = router(site.clone())
            .oneshot(builder.body(Body::from(form.clone())).unwrap())
            .await
            .unwrap();
        let header = |name| {
            response
                .headers()
                .get(name)
                .map_or(String::new(), |v| v.to_str().unwrap().to_string())
        };
        let redirect = response.status().is_redirection();
        let ours = (
            response.status().as_u16().to_string(),
            header("location"),
            (!redirect).then(|| header("content-type")),
            header("x-redirect-by"),
        );
        let body = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        let php = (
            fields[4].to_string(),
            fields[5].to_string(),
            (!redirect).then(|| fields[6].to_string()),
            fields[8].to_string(),
        );
        let php_body = hyscribe_testkit::unhex(fields[7]);
        // HEAD bodies are dropped by the server.
        let bodies = fields[0] == "HEAD" || *body == *php_body;
        if ours != php || !bodies {
            failures.push(format!(
                "{} {path} {:?}\n  php:  {php:?}\n  ours: {ours:?} {:?}",
                fields[0],
                String::from_utf8_lossy(&form),
                String::from_utf8_lossy(&body)
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert_eq!(golden.lines().count(), 107);
    // PHP links the draft page 3, which HyScribe keeps hidden.
    let reply = request(&site, "GET", "/wp-trackback.php/3").await;
    assert_eq!(reply.status, StatusCode::OK);
    assert!(reply.headers.get("location").is_none() && reply.body.is_empty());
}

/// Every case of `reference/links/golden.sh`: the REST API and shortlink
/// `Link` headers.
#[tokio::test]
async fn link_headers_match_php() {
    let site = oracle_site().await;
    let golden = include_str!("../tests/golden/links.tsv");
    let mut failures = Vec::new();
    for line in golden.lines() {
        let fields: Vec<&str> = line.split('\t').collect();
        let path = String::from_utf8(hyscribe_testkit::unhex(fields[1])).unwrap();
        let reply = request(&site, fields[0], &path).await;
        let links: Vec<&str> = reply
            .headers
            .get_all("link")
            .iter()
            .map(|v| v.to_str().unwrap())
            .collect();
        let ours = (reply.status.as_u16().to_string(), links.join(" | "));
        if ours != (fields[2].to_string(), fields[3].to_string()) {
            failures.push(format!(
                "{} {path}\n  php:  {:?}\n  ours: {ours:?}",
                fields[0],
                &fields[2..]
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert_eq!(golden.lines().count(), 69);
    // Author archives are off, so no user's route is linked.
    let reply = request(&site, "GET", "/?author=1").await;
    assert_eq!(reply.headers.get_all("link").iter().count(), 1);
}

/// A static file as served: status, content type (empty for none), the
/// SHA-256 of the body, `Last-Modified` and `ETag`.
async fn served(site: &Arc<Site>, path: &str) -> [String; 5] {
    use sha2::Digest;
    let response = router(site.clone())
        .oneshot(Request::get(path).body(Body::empty()).unwrap())
        .await
        .unwrap();
    let status = response.status().as_u16().to_string();
    let header = |name| {
        response
            .headers()
            .get(name)
            .map_or("", |v| v.to_str().unwrap())
            .to_string()
    };
    let content_type = header(header::CONTENT_TYPE);
    let (modified, etag) = (header(header::LAST_MODIFIED), header(header::ETAG));
    let body = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    let sha = sha2::Sha256::digest(&body)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    [status, content_type, sha, modified, etag]
}

/// The fixture child's files (10.3), which are not in the release: status,
/// type and body are PHP's, and only its parent's files are not at its URL.
#[tokio::test]
async fn a_child_theme_s_files_match_php() {
    let site = fixture_site(None).await;
    let golden = include_str!("../tests/golden/theme-files-hyscribe-fixture-child.tsv");
    for line in golden.lines() {
        let fields: Vec<&str> = line.split('\t').collect();
        let ours = served(&site, fields[0]).await;
        assert_eq!(
            ours[..3],
            [fields[1], fields[2], fields[3]],
            "{}",
            fields[0]
        );
    }
    assert_eq!(golden.lines().count(), 10);
    let parents = "/wp-content/themes/hyscribe-fixture-child/style.min.css";
    assert_eq!(
        request(&site, "GET", parents).await.status,
        StatusCode::NOT_FOUND
    );
}

/// Every file of `reference/themes/files-golden.sh`: each embedded theme's
/// files as the web server sends them, whichever theme is active.
#[tokio::test]
async fn theme_files_match_php() {
    let site = fixture_site(None).await;
    let goldens = [
        (include_str!("../tests/golden/theme-files.tsv"), 138),
        (include_str!("../tests/golden/theme-files-ipsum.tsv"), 81),
        (
            include_str!("../tests/golden/theme-files-twentytwentyfour.tsv"),
            50,
        ),
        (
            include_str!("../tests/golden/theme-files-twentytwentythree.tsv"),
            44,
        ),
        (
            include_str!("../tests/golden/theme-files-twentytwentytwo.tsv"),
            69,
        ),
    ];
    for (golden, count) in goldens {
        for line in golden.lines() {
            let fields: Vec<&str> = line.split('\t').collect();
            // The ETag is the SHA-256 of what PHP serves: the files are the
            // release's own.
            let etag = format!("\"{}\"", fields[3]);
            let expected = [fields[1], fields[2], fields[3], fields[4], &etag];
            assert_eq!(served(&site, fields[0]).await, expected, "{}", fields[0]);
        }
        assert_eq!(golden.lines().count(), count);
    }
    // No PHP, no data files of the port's own, and only GET and HEAD.
    for (method, path) in [
        ("GET", "/wp-content/themes/twentytwentyfive/functions.php"),
        (
            "GET",
            "/wp-content/themes/twentytwentyfive/patterns/footer.php",
        ),
        ("GET", "/wp-content/themes/twentytwentyfive/patterns.json"),
        ("GET", "/wp-content/themes/twentytwentyfive/nope.css"),
        ("GET", "/wp-content/themes/twentytwentyfour/functions.php"),
        ("GET", "/wp-content/themes/twentytwentyfour/registered.json"),
        ("GET", "/wp-content/themes/nope/style.css"),
        ("GET", "/wp-content/themes/twentytwentyfour"),
    ] {
        assert_eq!(
            request(&site, method, path).await.status,
            StatusCode::NOT_FOUND,
            "{path}"
        );
    }
    let path = "/wp-content/themes/twentytwentyfive/style.css";
    assert_eq!(request(&site, "HEAD", path).await.status, StatusCode::OK);
    assert_eq!(
        request(&site, "POST", path).await.status,
        StatusCode::METHOD_NOT_ALLOWED
    );
}

/// Every case of `reference/themes/conditional-golden.sh`: conditional
/// requests for a theme file, answered as Apache answers them.
#[tokio::test]
async fn conditional_requests_match_apache() {
    let site = fixture_site(None).await;
    let path = "/wp-content/themes/twentytwentyfive/style.css";
    let [.., modified, etag] = served(&site, path).await;
    let golden = include_str!("../tests/golden/conditional.tsv");
    for line in golden.lines() {
        let fields: Vec<&str> = line.split('\t').collect();
        let fill = |v: &str| v.replace("ETAG", &etag).replace("MODIFIED", &modified);
        let mut builder = Request::builder().method(fields[0]).uri(path);
        for pair in [(fields[1], fields[2]), (fields[3], fields[4])] {
            if !pair.0.is_empty() {
                builder = builder.header(pair.0, fill(pair.1));
            }
        }
        let response = router(site.clone())
            .oneshot(builder.body(Body::empty()).unwrap())
            .await
            .unwrap();
        let status = response.status();
        assert_eq!(status.as_str(), fields[5], "{line}");
        let headers = response.headers();
        assert_eq!(headers[header::ETAG], etag.as_str());
        assert_eq!(headers[header::LAST_MODIFIED], modified.as_str());
        let typed = headers.contains_key(header::CONTENT_TYPE);
        assert_eq!(typed, status != StatusCode::NOT_MODIFIED, "{line}");
        let body = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        assert_eq!(body.is_empty(), status != StatusCode::OK, "{line}");
    }
    assert_eq!(golden.lines().count(), 37);
}

/// Whether a registered style or script names the file, which is served
/// even with a `.min` twin.
fn registered(path: &str) -> bool {
    let dependencies = include_str!("../../../wordpress/wp-includes/dependencies.json");
    dependencies.contains(&format!("\"src\": \"{path}\""))
}

/// Every file of `reference/wordpress/files-golden.sh`: `wp-includes` as
/// the web server sends it, skipping PHP and the unminified files with a
/// `.min` twin, which are not bundled.
#[tokio::test]
async fn wp_includes_files_match_php() {
    let site = fixture_site(None).await;
    let golden = include_str!("../tests/golden/wp-includes-files.tsv");
    let paths: Vec<&str> = golden
        .lines()
        .filter_map(|l| l.split('\t').next())
        .collect();
    let mut unminified = 0;
    for line in golden.lines() {
        let fields: Vec<&str> = line.split('\t').collect();
        let path = fields[0];
        let served = served(&site, path).await;
        let twin = [".js", ".css"].iter().find_map(|ext| {
            let stem = path.strip_suffix(ext)?;
            (!stem.ends_with(".min")).then(|| format!("{stem}.min{ext}"))
        });
        if twin.is_some_and(|twin| paths.contains(&twin.as_str())) && !registered(fields[0]) {
            unminified += 1;
            assert_eq!(served[0], "404", "{path}");
            continue;
        }
        let etag = format!("\"{}\"", fields[3]);
        let expected = [fields[1], fields[2], fields[3], fields[4], &etag];
        assert_eq!(served, expected, "{path}");
    }
    assert_eq!((golden.lines().count(), unminified), (1753, 658));
    for path in [
        "/wp-includes/version.php",
        "/wp-includes/nope.js",
        "/wp-includes/",
    ] {
        assert_eq!(
            request(&site, "GET", path).await.status,
            StatusCode::NOT_FOUND,
            "{path}"
        );
    }
}

/// Every file of `reference/wordpress/files-golden.sh wp-admin`: the admin's
/// CSS, scripts and images, served under `/hs-admin/` (ADR 0008) as the web
/// server sends them under `/wp-admin/`, skipping the unminified twins.
#[tokio::test]
async fn wp_admin_files_match_php() {
    let site = fixture_site(None).await;
    let golden = include_str!("../tests/golden/wp-admin-files.tsv");
    let paths: Vec<&str> = golden
        .lines()
        .filter_map(|l| l.split('\t').next())
        .collect();
    let mut unminified = 0;
    for line in golden.lines() {
        let fields: Vec<&str> = line.split('\t').collect();
        let path = fields[0].replacen("/wp-admin/", "/hs-admin/", 1);
        let served = served(&site, &path).await;
        let twin = [".js", ".css"].iter().find_map(|ext| {
            let stem = fields[0].strip_suffix(ext)?;
            (!stem.ends_with(".min")).then(|| format!("{stem}.min{ext}"))
        });
        if twin.is_some_and(|twin| paths.contains(&twin.as_str())) && !registered(fields[0]) {
            unminified += 1;
            assert_eq!(served[0], "404", "{path}");
            continue;
        }
        let etag = format!("\"{}\"", fields[3]);
        let expected = [fields[1], fields[2], fields[3], fields[4], &etag];
        assert_eq!(served, expected, "{path}");
    }
    assert!(unminified > 0);
    assert_eq!(golden.lines().count(), 357);
}

/// Every request of `reference/loaders/golden.sh`: `load-styles.php` and
/// `load-scripts.php` at `/hs-admin/load-styles` and `/hs-admin/load-scripts`
/// answer 410 with a line of text and no caching headers, as PHP 7.2 does.
#[tokio::test]
async fn loaders_match_php() {
    use sha2::Digest;
    let site = fixture_site(None).await;
    let golden = include_str!("../tests/golden/loaders.tsv");
    for line in golden.lines() {
        let f: Vec<&str> = line.split('\t').collect();
        let mut request = Request::get(format!("/hs-admin/{}?{}", f[0], f[1]));
        if !f[2].is_empty() {
            request = request.header(header::IF_NONE_MATCH, f[2]);
        }
        let response = router(site.clone())
            .oneshot(request.body(Body::empty()).unwrap())
            .await
            .unwrap();
        let header = |name| {
            response
                .headers()
                .get(name)
                .map_or("", |v| v.to_str().unwrap())
                .to_string()
        };
        let headers = [
            response.status().as_u16().to_string(),
            header(header::CONTENT_TYPE),
            header(header::ETAG),
            header(header::CACHE_CONTROL),
        ];
        assert!(response.headers().get(header::EXPIRES).is_none(), "{line}");
        let body = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        let sha: String = sha2::Sha256::digest(&body)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        assert_eq!(headers, [f[3], f[4], f[5], f[6]], "{line}");
        assert_eq!(sha, f[7], "{line}");
    }
    assert_eq!(golden.lines().count(), 18);
    // The WordPress URL redirects, as every admin URL does.
    let moved = request(&site, "GET", "/wp-admin/load-styles.php?load=login").await;
    assert_eq!(
        moved.headers[header::LOCATION],
        "http://default-install.test/hs-admin/load-styles?load=login"
    );
}

/// With a page on the front, its link and shortlink are the home page.
#[tokio::test]
async fn the_front_page_links_to_the_home_page() {
    let mut site = Arc::into_inner(oracle_site().await).unwrap();
    Arc::make_mut(&mut site.options).insert("show_on_front".into(), b"page".to_vec());
    Arc::make_mut(&mut site.options).insert("page_on_front".into(), b"2".to_vec());
    let reply = request(&Arc::new(site), "GET", "/?tb=1&page_id=2").await;
    assert_eq!(reply.headers["location"], "http://127.0.0.1:8081/");
    let links: Vec<_> = reply.headers.get_all("link").iter().collect();
    assert_eq!(links[2], "<http://127.0.0.1:8081/>; rel=shortlink");
}

/// Every case of `reference/embed/golden.sh`: embed pages, with the
/// sharing dialog's random secret and ID suffix made the golden's.
#[tokio::test]
#[allow(clippy::string_slice)]
async fn embed_pages_match_php() {
    let site = oracle_site().await;
    let golden = include_str!("../tests/golden/embed.tsv");
    let mut failures = Vec::new();
    for line in golden.lines() {
        let fields: Vec<&str> = line.split('\t').collect();
        let path = String::from_utf8(hyscribe_testkit::unhex(fields[0])).unwrap();
        let reply = request(&site, "GET", &path).await;
        let header = |name| reply.headers.get(name).map_or("", |v| v.to_str().unwrap());
        let mut body = String::new();
        if !fields[3].is_empty() {
            body = without_share_draws(reply.body.clone());
        }
        let ours = (
            reply.status.as_u16().to_string(),
            header("location"),
            header("x-wp-embed"),
            body,
        );
        let php_body = as_hyscribe(String::from_utf8(hyscribe_testkit::unhex(fields[4])).unwrap());
        let php = (fields[1].to_string(), fields[2], fields[3], php_body);
        if ours != php {
            failures.push(format!(
                "{path}\n  php:  {:?}\n  ours: {:?}",
                (&php.0, php.1, php.2),
                (&ours.0, ours.1, ours.2)
            ));
            if ours.3 != php.3 {
                let common = ours
                    .3
                    .bytes()
                    .zip(php.3.bytes())
                    .take_while(|(a, b)| a == b)
                    .count();
                let from = common.saturating_sub(80);
                failures.push(format!(
                    "  at {common}: php {:?}\n  ours {:?}",
                    php.3.get(from..common + 200),
                    ours.3.get(from..common + 200)
                ));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert_eq!(golden.lines().count(), 27);
}

/// An embed page's sharing dialog with its random draws as the embed
/// golden records them: the secret as `0123456789`, the ID suffixes as
/// `RAND`.
#[allow(clippy::string_slice)]
fn without_share_draws(mut body: String) -> String {
    if let Some(at) = body.find("data-secret=&quot;") {
        let secret = body[at + 18..at + 28].to_string();
        assert!(
            secret.bytes().all(|b| b.is_ascii_alphanumeric()),
            "{secret}"
        );
        body = body.replace(&secret, "0123456789");
    }
    for kind in [
        "tab-wordpress",
        "tab-html",
        "description-wordpress",
        "description-html",
    ] {
        let prefix = format!("wp-embed-share-{kind}-");
        let mut out = String::new();
        let mut rest = body.as_str();
        while let Some(at) = rest.find(&prefix) {
            let after = &rest[at + prefix.len()..];
            let id = after.split('-').next().unwrap();
            let digits = after[id.len() + 1..]
                .bytes()
                .take_while(u8::is_ascii_digit)
                .count();
            out.push_str(&rest[..at + prefix.len()]);
            out.push_str(&format!("{id}-RAND"));
            rest = &after[id.len() + 1 + digits..];
        }
        out.push_str(rest);
        body = out;
    }
    body
}

/// Recorded from PHP: an embed of a 404 of the query's own is an embed
/// page, whose card is not ported; and the dialog's random draws.
#[tokio::test]
async fn embeds_of_query_404s_and_share_draws() {
    let site = oracle_site().await;
    for (path, status) in [
        ("/?error=404&embed=true", StatusCode::NOT_FOUND),
        ("/?p=-1&embed=true", StatusCode::OK),
    ] {
        let reply = request(&site, "GET", path).await;
        assert_eq!(reply.status, status, "{path}");
        assert_eq!(reply.headers["x-wp-embed"], "true", "{path}");
        assert!(!reply.headers.contains_key("content-security-policy"));
        assert_eq!(reply.headers["x-content-type-options"], "nosniff");
    }
    let mut upper = false;
    for _ in 0..20 {
        let Share { secret, suffix } = share();
        upper |= secret.bytes().any(|b| b.is_ascii_uppercase());
        assert_eq!(secret.len(), 10);
        assert!(
            secret.bytes().all(|b| b.is_ascii_alphanumeric()),
            "{secret}"
        );
        assert!(
            secret.bytes().any(|b| b != secret.as_bytes()[0]),
            "{secret}"
        );
        assert!(suffix.parse::<u32>().is_ok(), "{suffix}");
    }
    assert!(upper);
}

/// Term archives from the same script, over the fixture with
/// `reference/default-install/terms.sql`, which `db.sh` loads as the
/// `wordpress_terms` database.
#[tokio::test]
async fn term_archives_match_php() {
    let config = Database {
        name: "wordpress_terms".into(),
        ..fixture_config()
    };
    let db = Db::connect(&config)
        .await
        .expect(hyscribe_testkit::NO_FIXTURE_DATABASE);
    let oracle = Some("http://127.0.0.1:8081".to_string());
    let site = Site::load(db, oracle.clone(), oracle).await.unwrap();
    let golden = include_str!("../../hyscribe-render/tests/golden/terms.tsv");
    assert_pages(&Arc::new(site), golden).await;
    assert_eq!(golden.lines().count(), 36);
}

#[tokio::test]
async fn a_cleaned_redirect_to_the_request_keeps_the_404() {
    let site = oracle_site().await;
    let uri = "/?p=1".parse().unwrap();
    let location = format!("{}/?p=1&cat=", site.home);
    let redirect = Outcome::Redirect(location);
    let outcome = cleaned(&site, &uri, &HashMap::new(), redirect, false);
    assert!(matches!(outcome, Outcome::Page(page) if page.status == StatusCode::NOT_FOUND));
}

/// `redirect_canonical()` under pretty permalinks, past what the PHP
/// goldens ask: dates by their parts, and terms by their query vars.
#[tokio::test]
async fn pretty_canonical_redirects() {
    let site = pretty_site("/%postname%/", None).await;
    let location = |reply: &Reply| {
        reply
            .headers
            .get("location")
            .map(|v| v.to_str().unwrap().to_string())
    };
    let reply = request(&site, "GET", "/?m=2026&cat=1").await;
    assert_eq!(
        location(&reply).as_deref(),
        Some("http://default-install.test/2026/?cat=1")
    );
    let reply = request(&site, "GET", "/?year=2026&monthnum=10&day=27").await;
    assert_eq!(
        location(&reply).as_deref(),
        Some("http://default-install.test/2026/10/27/")
    );
    // A month without its year, and a date with no posts, stay as asked.
    for path in ["/?monthnum=10", "/?m=2030"] {
        assert_eq!(location(&request(&site, "GET", path).await), None, "{path}");
    }
    // Recorded from PHP under the same structure.
    for (path, to) in [
        ("/hello-world/?x[]=1", None),
        ("/?preview=0", None),
        ("/hello-world/?preview=0", None),
        ("/?m=20261", None),
        ("/hello-world/comment-page-2", Some("/hello-world/")),
        ("/?m=2026-10", Some("/2026/10/")),
        (
            "/?category_name=uncategorized",
            Some("/category/uncategorized/"),
        ),
        ("/nope.", Some("/nope")),
        ("/index.php", Some("/")),
        ("/hello-world.", Some("/hello-world/")),
        ("/?p=1&tag=x+", Some("/hello-world/?tag=x")),
        ("/hello-world//", Some("/hello-world/")),
        ("/?day=27", None),
        ("/?year=2026&day=27", None),
        ("/?monthnum=10&day=27", None),
        ("/2026/?day=27", None),
        ("/hello-world/?category_name=nope", None),
        ("/2026/10/?day=27", Some("/2026/10/27/")),
        ("/2026/?monthnum=10", Some("/2026/10/")),
        ("/?monthnum=10&year=2026", Some("/2026/10/")),
        (
            "/?year=2026&monthnum=10&day=27&x=1",
            Some("/2026/10/27/?x=1"),
        ),
    ] {
        let to = to.map(|to| format!("http://default-install.test{to}"));
        assert_eq!(location(&request(&site, "GET", path).await), to, "{path}");
    }
    let config = Database {
        name: "wordpress_terms".into(),
        ..fixture_config()
    };
    let mut terms = Site::load(Db::connect(&config).await.unwrap(), None, None)
        .await
        .unwrap();
    Arc::make_mut(&mut terms.options)
        .insert("permalink_structure".into(), b"/%postname%/".to_vec());
    terms.build_rewriter();
    let terms = Arc::new(terms);
    for (path, to) in [
        ("/?tag=foo", "http://default-install.test/tag/foo/"),
        (
            "/?post_format=aside",
            "http://default-install.test/type/aside/",
        ),
    ] {
        let reply = request(&terms, "GET", path).await;
        assert_eq!(location(&reply).as_deref(), Some(to), "{path}");
    }
    // A post or page under the category it is in, asked for by its own
    // vars, stays.
    let category = pretty_site("/%category%/%postname%/", None).await;
    for path in [
        "/sample-page/?category_name=nope",
        "/uncategorized/hello-world/?category_name=uncategorized",
        // An empty one names none, and the query is left as it is.
        "/uncategorized/hello-world/?category_name=&x[]=1",
    ] {
        assert_eq!(
            location(&request(&category, "GET", path).await),
            None,
            "{path}"
        );
    }
}

/// `?cpage=N` redirects to `comment-page-N` under pretty and PATHINFO
/// permalinks, on static front pages as well as posts and pages, and stays
/// unchanged with plain permalinks.
#[tokio::test]
async fn cpage_canonical_redirects_follow_wordpress() {
    let location = |reply: &Reply| {
        reply
            .headers
            .get("location")
            .map(|v| v.to_str().unwrap().to_string())
    };
    let site_with = async |structure: &str, extra: &[(&str, &str)]| {
        let mut site = Arc::into_inner(fixture_site(None).await).unwrap();
        let options = Arc::make_mut(&mut site.options);
        options.insert("permalink_structure".into(), structure.as_bytes().to_vec());
        for (name, value) in extra {
            options.insert((*name).into(), value.as_bytes().to_vec());
        }
        site.build_rewriter();
        Arc::new(site)
    };

    // Static front page with paged comments (oldest first).
    let front_oldest = site_with(
        "/%postname%/",
        &[
            ("show_on_front", "page"),
            ("page_on_front", "2"),
            ("page_comments", "1"),
            ("default_comments_page", "oldest"),
        ],
    )
    .await;
    for (path, to) in [
        ("/?cpage=2", Some("/comment-page-2/")),
        ("/comment-page-2/", None),
        ("/comment-page-1/", Some("/")),
        ("/?paged=2&cpage=2", Some("/comment-page-2/?paged=2")),
        ("/?paged=2", Some("/page/2/?paged=2")),
    ] {
        let to = to.map(|to| format!("http://default-install.test{to}"));
        let reply = request(&front_oldest, "GET", path).await;
        assert_eq!(location(&reply), to, "{path}");
    }

    // Static front page with newest comments first keeps `comment-page-1`.
    let front_newest = site_with(
        "/%postname%/",
        &[
            ("show_on_front", "page"),
            ("page_on_front", "2"),
            ("page_comments", "1"),
            ("default_comments_page", "newest"),
        ],
    )
    .await;
    assert_eq!(
        location(&request(&front_newest, "GET", "/?cpage=1").await).as_deref(),
        Some("http://default-install.test/comment-page-1/")
    );
    assert_eq!(
        location(&request(&front_newest, "GET", "/comment-page-1/").await),
        None
    );

    // Posts and pages under pretty permalinks, including `paged` + `cpage`.
    let oldest = &[("page_comments", "1"), ("default_comments_page", "oldest")];
    let pretty = site_with("/%postname%/", oldest).await;
    for (path, to) in [
        ("/sample-page/?paged=1", "/sample-page/"),
        ("/hello-world/?cpage=2", "/hello-world/comment-page-2/"),
        ("/sample-page/?cpage=2", "/sample-page/comment-page-2/"),
        (
            "/sample-page/?paged=2&cpage=2",
            "/sample-page/page/2/comment-page-2/",
        ),
        (
            "/hello-world/?paged=2&cpage=2",
            "/hello-world/comment-page-2/",
        ),
    ] {
        let expected = format!("http://default-install.test{to}");
        assert_eq!(
            location(&request(&pretty, "GET", path).await).as_deref(),
            Some(expected.as_str()),
            "{path}"
        );
    }

    // PATHINFO permalinks insert `/index.php/` before `comment-page-N` when absent.
    let pathinfo = site_with("/index.php/%postname%/", oldest).await;
    for (path, to) in [
        ("/?cpage=2", "/index.php/comment-page-2/"),
        (
            "/index.php/hello-world/?cpage=2",
            "/index.php/hello-world/comment-page-2/",
        ),
        (
            "/index.php/sample-page/?cpage=2",
            "/index.php/sample-page/comment-page-2/",
        ),
    ] {
        let expected = format!("http://default-install.test{to}");
        assert_eq!(
            location(&request(&pathinfo, "GET", path).await).as_deref(),
            Some(expected.as_str()),
            "{path}"
        );
    }

    // Plain permalinks never redirect `?cpage=N`.
    let plain = site_with("", oldest).await;
    for path in ["/?p=1&cpage=2", "/?page_id=2&cpage=2", "/?cpage=2"] {
        let reply = request(&plain, "GET", path).await;
        assert_eq!(
            (reply.status, location(&reply)),
            (StatusCode::OK, None),
            "{path}"
        );
    }
}

/// Control bytes in a query's names and values never reach a redirect's
/// `Location`, nor any other header, and never leave a redirect without
/// its target: `wp_redirect()` sends it through `wp_sanitize_redirect()`.
#[tokio::test]
async fn redirects_carry_no_control_bytes() {
    let mut redirects = 0;
    let plain = fixture_site(Some("http://127.0.0.1:8081")).await;
    let pretty = pretty_site("/%postname%/", None).await;
    let tails = [
        "%0A=1",
        "a%0D%0Ab=%0D%0A",
        "c%00d=%00",
        "e%01%7F=%01%7F",
        "v%5B%0A%5D=%09%0B%0C",
    ];
    for (site, uri) in [
        (&plain, "/?p=2"),
        (&plain, "/?attachment_id=1"),
        (&plain, "/index.php?p=1"),
        (&plain, "/?p=1&feed=rss2"),
        (&plain, "/?page_id=2&feed=rss2"),
        (&plain, "/no/such/path?x=1"),
        (&plain, "/wp-login.php?action=lostpassword"),
        (&plain, "/wp-admin/edit.php?post_type=page"),
        (&plain, "/hs-admin/edit.php?post_type=page"),
        (&plain, "/hs-admin/edit?post_type=page"),
        (&pretty, "/?p=1"),
        (&pretty, "/?page_id=2"),
        (&pretty, "/?m=2026&cat=1"),
        (&pretty, "/?cat=1&x=1"),
    ] {
        assert!(request(site, "GET", uri).await.status.is_redirection());
        for tail in tails {
            let uri = format!("{uri}&{tail}");
            let reply = request(site, "GET", &uri).await;
            // A page instead is an answer too; a redirect names its target.
            assert!(!reply.status.is_server_error(), "{uri}");
            let location = reply.headers.get("location");
            let named = location.is_some_and(|to| !to.is_empty());
            assert_eq!(reply.status.is_redirection(), named, "{uri}");
            assert_eq!(named, reply.body.is_empty(), "{uri}");
            redirects += usize::from(named);
            for (name, value) in &reply.headers {
                let clean = value.as_bytes().iter().all(|&b| b >= 0x20 && b != 0x7f);
                assert!(clean, "{uri}: {name}");
            }
        }
    }
    // All but two, which are answered as pages.
    assert_eq!(redirects, 14 * 5 - 2);
}

/// The page on the front is titled as the home page, tagline and all.
#[tokio::test]
async fn the_page_on_the_front_takes_the_home_title() {
    let mut site = Arc::into_inner(fixture_site(None).await).unwrap();
    for (name, value) in [
        ("show_on_front", "page"),
        ("page_on_front", "2"),
        ("blogdescription", "Tag"),
    ] {
        Arc::make_mut(&mut site.options).insert(name.into(), value.as_bytes().to_vec());
    }
    let site = Arc::new(site);
    let reply = request(&site, "GET", "/").await;
    assert_eq!(title(&reply.body), "HyScribe Default Install &#8211; Tag");
    let reply = request(&site, "GET", "/?paged=2").await;
    assert_eq!(
        title(&reply.body),
        "HyScribe Default Install &#8211; Page 2 &#8211; Tag"
    );
    // No page to show: the posts are the home page.
    let mut site = Arc::into_inner(site).unwrap();
    Arc::make_mut(&mut site.options).insert("page_on_front".into(), b"0".to_vec());
    let reply = request(&Arc::new(site), "GET", "/").await;
    assert!(reply.body.contains("Hello world!"));
}

/// The posts whose canonical redirect is cancelled, as PHP answered in the
/// loader golden of da35edd for the draft page and for the `wp_navigation`
/// post its first page view writes, which the fixture lacks. A feed hides
/// any post a visitor is not shown.
#[test]
fn hidden_posts_are_the_ones_visitors_are_not_shown() {
    let post = |post_type: &str, status: &str| Post {
        post_type: post_type.into(),
        status: status.into(),
        ..Post::default()
    };
    assert!(hides(&post("post", "draft"), "draft", false));
    assert!(!hides(&post("post", "publish"), "publish", false));
    assert!(hides(&post("page", "draft"), "draft", false));
    assert!(!hides(&post("page", "publish"), "publish", false));
    assert!(!hides(&post("post", "auto-draft"), "auto-draft", false));
    assert!(!hides(&post("wp_navigation", "publish"), "publish", false));
    assert!(hides(&post("wp_navigation", "publish"), "publish", true));
    assert!(!hides(&post("attachment", "inherit"), "publish", false));
    assert!(hides(&post("attachment", "inherit"), "draft", false));
    assert!(hides(&post("attachment", "inherit"), "private", false));
    assert!(hides(&post("attachment", "inherit"), "auto-draft", false));
    assert!(hides(&post("attachment", "trash"), "trash", false));
    assert!(!hides(
        &post("attachment", "auto-draft"),
        "auto-draft",
        false
    ));
    assert!(hides(&post("attachment", "auto-draft"), "auto-draft", true));
}

/// A page for posts that does not exist still lists the posts, under the
/// site's name alone and with no redirect (checked against PHP).
#[tokio::test]
async fn a_missing_page_for_posts_lists_the_posts() {
    for structure in ["", "/%postname%/"] {
        let mut site = Arc::into_inner(fixture_site(None).await).unwrap();
        for (name, value) in [
            ("show_on_front", "page"),
            ("page_for_posts", "999"),
            ("permalink_structure", structure),
        ] {
            Arc::make_mut(&mut site.options).insert(name.into(), value.as_bytes().to_vec());
        }
        site.build_rewriter();
        let reply = request(&Arc::new(site), "GET", "/?page_id=999").await;
        assert_eq!(reply.status, StatusCode::OK, "{structure}");
        assert_eq!(title(&reply.body), "HyScribe Default Install");
        assert!(reply.body.contains("Hello world!"));
    }
}

/// A name's date vars must match the post it names, not another post
/// (the `later` post of `terms.sql` is from the 28th, `hello-world` from
/// the 27th); checked against PHP on the default install.
#[tokio::test]
async fn a_name_and_date_must_match_the_same_post() {
    let config = Database {
        name: "wordpress_terms".into(),
        ..fixture_config()
    };
    let db = Db::connect(&config).await.unwrap();
    let site = Arc::new(Site::load(db, None, None).await.unwrap());
    let reply = request(&site, "GET", "/?name=hello-world&day=28").await;
    assert_eq!(reply.status, StatusCode::NOT_FOUND);
    let reply = request(&site, "GET", "/?name=later&day=28").await;
    assert_eq!(reply.status, StatusCode::OK);
}

/// A post with no category takes the default one's slug in its link.
#[tokio::test]
async fn links_name_the_default_category() {
    let config = Database {
        name: "wordpress_terms".into(),
        ..fixture_config()
    };
    let db = Db::connect(&config).await.unwrap();
    let mut site = Site::load(db, None, None).await.unwrap();
    Arc::make_mut(&mut site.options).insert(
        "permalink_structure".into(),
        b"/%category%/%postname%/".to_vec(),
    );
    site.build_rewriter();
    let reply = request(&Arc::new(site), "GET", "/wp-sitemap-posts-post-1.xml").await;
    assert!(
        reply
            .body
            .contains("<loc>http://default-install.test/uncategorized/later/</loc>"),
        "{}",
        reply.body
    );
}

/// Week archives under other first days of the week, from the same script.
#[tokio::test]
async fn week_archives_follow_the_start_of_the_week() {
    let golden = include_str!("../../hyscribe-render/tests/golden/weeks.tsv");
    for day in ["0", "3"] {
        let mut site = Arc::into_inner(oracle_site().await).unwrap();
        Arc::make_mut(&mut site.options).insert("start_of_week".into(), day.as_bytes().to_vec());
        let lines: Vec<&str> = golden
            .lines()
            .filter_map(|line| line.strip_prefix(&format!("{day}\t")))
            .collect();
        assert_eq!(lines.len(), 3);
        assert_pages(&Arc::new(site), &lines.join("\n")).await;
    }
}

/// Pages past the first, with one post a page, from the same script.
#[tokio::test]
async fn paged_pages_match_php() {
    let mut site = Arc::into_inner(oracle_site().await).unwrap();
    Arc::make_mut(&mut site.options).insert("posts_per_page".into(), b"1".to_vec());
    let golden = include_str!("../../hyscribe-render/tests/golden/paged.tsv");
    assert_pages(&Arc::new(site), golden).await;
    assert_eq!(golden.lines().count(), 6);
}

/// WordPress's name in a page, feed or sitemap, and HyScribe's in its
/// place: as the generator and in the footer credit.
fn generator_names() -> [(&'static str, String); 7] {
    let version = env!("CARGO_PKG_VERSION");
    [
        (
            "<admin:generatorAgent rdf:resource=\"https://wordpress.org/?v=7.2\" />",
            format!(
                "<admin:generatorAgent rdf:resource=\"https://github.com/hyscaler/HyScribe?v={version}\" />"
            ),
        ),
        (
            "<meta name=\"generator\" content=\"WordPress 7.2\" />",
            format!("<meta name=\"generator\" content=\"HyScribe {version}\" />"),
        ),
        (
            "<generator>https://wordpress.org/?v=7.2</generator>",
            format!("<generator>https://github.com/hyscaler/HyScribe?v={version}</generator>"),
        ),
        (
            "<!-- generator=\"WordPress/7.2\" -->",
            format!("<!-- generator=\"HyScribe/{version}\" -->"),
        ),
        (
            "<generator uri=\"https://wordpress.org/\" version=\"7.2\">WordPress</generator>",
            format!(
                "<generator uri=\"{}\" version=\"{version}\">HyScribe</generator>",
                env!("CARGO_PKG_REPOSITORY")
            ),
        ),
        ("generated by WordPress", "generated by HyScribe".into()),
        (
            "Designed with <a href=\"https://wordpress.org\" rel=\"nofollow\">WordPress</a>",
            "Designed with <a href=\"https://github.com/hyscaler/HyScribe\" rel=\"nofollow\">HyScribe</a>".into(),
        ),
    ]
}

/// A sitemap index without its users sitemap, as the goldens keep PHP's.
fn without_users_sitemap(index: String) -> String {
    [
        "<sitemap><loc>http://127.0.0.1:8081/?sitemap=users&amp;paged=1</loc></sitemap>",
        "<sitemap><loc>http://127.0.0.1:8081/wp-sitemap-users-1.xml</loc></sitemap>",
    ]
    .iter()
    .fold(index, |index, users| index.replace(users, ""))
}

/// PHP's page, feed or sitemap as HyScribe sends it: HyScribe as the
/// generator and in the footer credit, and without the RSD tag.
#[allow(clippy::string_slice)]
pub(crate) fn as_hyscribe(mut php: String) -> String {
    while let Some(start) = php.find("<link rel=\"EditURI\"") {
        let end = start + php[start..].find("/>\n").unwrap() + 3;
        php.replace_range(start..end, "");
    }
    // No users sitemap: author archives are off (docs/SECURITY_MODEL.md).
    php = without_users_sitemap(php);
    for (wordpress, hyscribe) in generator_names() {
        php = php.replace(wordpress, &hyscribe);
    }
    // The playlist's `wp-util` settings name the Ajax screen.
    php.replace(
        "\"url\":\"/wp-admin/admin-ajax.php\"",
        "\"url\":\"/hs-admin/admin-ajax.php\"",
    )
}

/// Our page as a golden's hash takes PHP's: with WordPress's names, and
/// without the RSD tag, which the golden script takes out.
pub(crate) fn as_wordpress(mut ours: String) -> String {
    for (wordpress, hyscribe) in generator_names() {
        ours = ours.replace(&hyscribe, wordpress);
    }
    ours
}

/// The post IDs a page lists, by its post template's classes, or a feed's,
/// by its items' GUIDs, as `reference/main-query/golden.sh` reads them.
pub(crate) fn listed_ids(url: &str, page: &str) -> String {
    let ids: Vec<&str> = match url.contains("feed=") {
        true => page
            .split("<guid isPermaLink=\"false\">")
            .skip(1)
            .filter_map(|rest| rest.split('<').next()?.rsplit_once("?p="))
            .map(|(_, id)| id)
            .collect(),
        false => page
            .split("wp-block-post post-")
            .skip(1)
            .filter_map(|rest| rest.split(' ').next())
            .collect(),
    };
    ids.join(",")
}

/// Where two pages first differ, with the text around it.
pub(crate) fn first_difference(php: &str, ours: &str) -> String {
    let at = ours
        .bytes()
        .zip(php.bytes())
        .position(|(a, b)| a != b)
        .unwrap_or(ours.len().min(php.len()));
    let around = |page: &str| {
        let bytes = page.as_bytes();
        let from = at.saturating_sub(200).min(bytes.len());
        let end = (at + 300).min(bytes.len());
        String::from_utf8_lossy(bytes.get(from..end).unwrap_or_default()).into_owned()
    };
    format!(
        "at byte {at}\n  php:  {:?}\n  ours: {:?}",
        around(php),
        around(ours)
    )
}

/// Each line of `golden`, a path, PHP's status and its page, against ours.
async fn assert_pages(site: &Arc<Site>, golden: &str) {
    let mut failures = Vec::new();
    for line in golden.lines() {
        let mut fields = line.split('\t');
        let path = String::from_utf8(hyscribe_testkit::unhex(fields.next().unwrap())).unwrap();
        let status: u16 = fields.next().unwrap().parse().unwrap();
        let php = as_hyscribe(
            String::from_utf8(hyscribe_testkit::unhex(fields.next().unwrap())).unwrap(),
        );
        let reply = request(site, "GET", &path).await;
        if reply.status.as_u16() != status || reply.body != php {
            failures.push(format!(
                "{path} {status}/{} {}",
                reply.status,
                first_difference(&php, &reply.body)
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "{} differ:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

/// A post in pages, by the page asked for, from `reference/head/golden.sh`,
/// which inserts the post in PHP for these requests.
#[tokio::test]
async fn pages_of_a_post_match_php() {
    let site = oracle_site().await;
    let golden = include_str!("../../hyscribe-render/tests/golden/singular-pages.tsv");
    let mut lines = golden.lines();
    let (id, content) = lines.next().unwrap().split_once('\t').unwrap();
    let post = Post {
        id: id.parse().unwrap(),
        title: b"Paged".to_vec(),
        name: b"paged".to_vec(),
        content: hyscribe_testkit::unhex(content),
        status: "publish".into(),
        post_type: "post".into(),
        ..Post::default()
    };
    let mut count = 0;
    for line in lines {
        let fields: Vec<&str> = line.split('\t').collect();
        let raw = String::from_utf8(hyscribe_testkit::unhex(fields[0])).unwrap();
        let query: HashMap<String, String> = raw
            .split('&')
            .filter_map(|pair| pair.split_once('='))
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        let title = String::from_utf8(hyscribe_testkit::unhex(fields[3])).unwrap();
        let link = site.permalink(&post).await;
        let ours = match paged_single(&site, &query, &query, Some(&raw), &link, "p", post.clone()) {
            Outcome::Page(page) => {
                // The page shown, which the title names past the first;
                // `paged` names one in the title only.
                let second = title.contains("Page 2") && !raw.contains("&paged=");
                assert_eq!(page.request.page == 2, second, "{raw}");
                (
                    page.status.as_u16(),
                    String::new(),
                    lossy(&page.title.get()),
                )
            }
            Outcome::Redirect(location) => (301, location, String::new()),
            _ => unreachable!(),
        };
        assert_eq!(
            ours,
            (fields[1].parse().unwrap(), fields[2].to_string(), title),
            "{raw}"
        );
        count += 1;
    }
    assert_eq!(count, 11);
}

/// WordPress sorts a search by relevance only outside feeds.
#[tokio::test]
async fn search_feeds_are_not_sorted_by_relevance() {
    let site = fixture_site(None).await;
    let query = HashMap::from([("s".to_string(), "hello".to_string())]);
    assert_eq!(
        post_query(&site, &query, false, vec![], false).order,
        [(OrderBy::Relevance, false), (OrderBy::Date, false)]
    );
    assert!(
        post_query(&site, &query, true, vec![], false)
            .order
            .is_empty()
    );
    assert!(
        post_query(&site, &HashMap::new(), false, vec![], false)
            .order
            .is_empty()
    );
}

/// The owner's `posts_per_page` and `posts_per_rss` settings are honoured up
/// to 1000, with `-1` read as 1000 rather than 1.
#[tokio::test]
async fn owner_posts_per_page_and_rss_take_up_to_1000_and_minus_one() {
    let db = Db::connect(&fixture_config()).await.unwrap();
    let mut site = Site::load(db, None, None).await.unwrap();
    for (feed, key) in [(false, "posts_per_page"), (true, "posts_per_rss")] {
        for (value, expected) in [
            ("-1", 1000),
            ("250", 250),
            ("1000", 1000),
            ("5000", 1000),
            ("-5", 5),
            ("-2000", 1000),
            ("0", 1),
            ("", 1),
        ] {
            Arc::make_mut(&mut site.options).insert(key.into(), value.as_bytes().to_vec());
            let query = post_query(&site, &HashMap::new(), feed, vec![], false);
            assert_eq!(query.limit, expected, "{key}={value}");
        }
    }
}

/// A visitor's `orderby` and `order` sort the main query as `WP_Query` reads
/// them: only its known names reach the SQL, a list of them in the order
/// sent, each once, and an array in its own directions.
#[tokio::test]
async fn query_vars_sort_the_main_query() {
    let site = fixture_site(None).await;
    let order = |pairs: &[(&str, &str)]| {
        let query = pairs
            .iter()
            .map(|(name, value)| (name.to_string(), value.to_string()))
            .collect();
        post_query(&site, &query, false, vec![], false).order
    };
    let asked = |orderby: &str, by: &str| order(&[("orderby", orderby), ("order", by)]);
    assert_eq!(asked("title", ""), [(OrderBy::Title, false)]);
    assert_eq!(asked("title", "ASC"), [(OrderBy::Title, true)]);
    assert_eq!(asked("title", "sideways"), [(OrderBy::Title, false)]);
    assert_eq!(asked("bogus", "asc"), [(OrderBy::Date, true)]);
    assert_eq!(asked("rand", "asc"), [(OrderBy::Random, true)]);
    assert_eq!(asked("RAND(5)", "desc"), [(OrderBy::Seeded(5), false)]);
    assert_eq!(
        asked("title date title name ID", "asc"),
        [
            (OrderBy::Title, true),
            (OrderBy::Date, true),
            (OrderBy::Name, true),
            (OrderBy::Id, true)
        ]
    );
    // A sort does not drop for the search's relevance, and an empty `orderby`
    // does not take the place of the default.
    let search = [("s", "a"), ("orderby", "title")];
    assert_eq!(order(&search), [(OrderBy::Title, false)]);
    assert_eq!(
        order(&[("s", "a"), ("orderby", "")]),
        [(OrderBy::Relevance, false), (OrderBy::Date, false)]
    );
    // Without a sort, the direction asked is the date's, after relevance.
    assert_eq!(order(&[("order", "asc")]), [(OrderBy::Date, true)]);
    assert!(order(&[("order", "desc")]).is_empty());
    assert_eq!(
        order(&[("s", "a"), ("order", "asc")]),
        [(OrderBy::Relevance, false), (OrderBy::Date, true)]
    );
    // At most as many keys as the cap, whatever the query holds.
    let many = (0..400)
        .map(|n| format!("rand({n})"))
        .collect::<Vec<_>>()
        .join(" ");
    assert_eq!(asked(&many, "").len(), 16);
    // An array, as `arrays_in_query()` leaves it from `$_GET`.
    let mut query = HashMap::from([("orderby".to_string(), "x".to_string())]);
    let get = hyscribe_phpser::parse_str(
        b"orderby[title]=asc&orderby[date]=DESC&orderby[bogus]=asc&orderby[ID]",
    );
    arrays_in_query(&mut query, &get);
    assert_eq!(
        post_query(&site, &query, false, vec![], false).order,
        [
            (OrderBy::Title, true),
            (OrderBy::Date, false),
            (OrderBy::Id, false)
        ]
    );
    // A request cannot set the array itself.
    let mut query = HashMap::from([(ORDERBY_LIST.to_string(), "date=asc".to_string())]);
    arrays_in_query(&mut query, &hyscribe_phpser::parse_str(b"orderby=title"));
    assert!(!query.contains_key(ORDERBY_LIST));
}

/// An author archive takes its page, feed and sort, and any name that is no
/// query var; another archive's vars leave it unported.
#[test]
fn an_author_archive_takes_no_other_archive_s_vars() {
    for name in [
        "author",
        "paged",
        "feed",
        "orderby",
        "order",
        "orderby[title]",
        ORDERBY_LIST,
        "utm_source",
    ] {
        assert!(author_alone(name), "{name}");
    }
    for name in ["cat", "tag", "s", "m", "post_type"] {
        assert!(!author_alone(name), "{name}");
    }
}

/// A repeated search answers both its page and its count from the object
/// cache, including when the first page is short enough to give the count.
#[tokio::test]
async fn a_repeated_search_reads_both_statements_from_the_cache() {
    // The hits are counted for the database's site, which every test of the
    // fixture shares: a scratch database held for the test is its own.
    let _saves = crate::admin::tests::SAVES.lock().await;
    let config = Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_config()
    };
    hyscribe_testkit::writes::load_default_install(&config)
        .await
        .unwrap();
    let db = Db::connect(&config).await.unwrap();
    let site = Arc::new(Site::load(db, None, None).await.unwrap());
    let _cache = hyscribe_testkit::cache::on(&site.db).await;
    let query = HashMap::from([("s".to_string(), "hello".to_string())]);
    let posts = post_query(&site, &query, false, vec![], false);
    let read = || {
        list(
            &site,
            &query,
            false,
            (posts.clone(), Resolved::default()),
            None,
        )
    };
    let (first, _) = read().await.unwrap();
    assert_eq!(first.request.posts.len(), 1);
    assert_eq!(first.request.found_posts, 1);
    let hits = site.db.cache_stats().hits;
    let (second, _) = read().await.unwrap();
    assert_eq!(site.db.cache_stats().hits, hits + 2);
    assert_eq!(second.request.posts, first.request.posts);
    assert_eq!(second.request.found_posts, first.request.found_posts);
}

/// parse_search() runs only for a search with something in it, so an
/// empty `sentence` search asks for no term.
#[tokio::test]
async fn an_empty_sentence_search_has_no_terms() {
    let site = fixture_site(None).await;
    let query = |s: &str| {
        HashMap::from([
            ("s".to_string(), s.to_string()),
            ("sentence".to_string(), "1".to_string()),
        ])
    };
    assert!(
        post_query(&site, &query(""), false, vec![], false)
            .search
            .is_empty()
    );
    assert_eq!(
        post_query(&site, &query("a\r\nb"), false, vec![], false).search,
        ["ab"]
    );
    // A sentence is one word to the relevance order; a search counts its
    // words, and one over 1600 bytes is none.
    let words = post_query(&site, &query("red fox"), false, vec![], false);
    assert_eq!(
        (words.search_count, words.sentence.as_str()),
        (1, "red fox")
    );
    let plain = |s: &str| HashMap::from([("s".to_string(), s.to_string())]);
    assert_eq!(
        post_query(&site, &plain("red fox"), false, vec![], false).search_count,
        2
    );
    let long = post_query(&site, &plain(&"x".repeat(1600)), false, vec![], false);
    assert_eq!(long.sentence.len(), 1600);
    let longer = post_query(&site, &plain(&"x".repeat(1601)), false, vec![], false);
    assert_eq!(longer.sentence, "");
}

/// Sitemaps are XML, off for a site search engines may not index, and have
/// no users sitemap, which would list author archives; robots.txt is text,
/// naming the sitemap only for a public site.
#[tokio::test]
async fn sitemaps_and_robots_follow_blog_public() {
    let site = oracle_site().await;
    let index = request(&site, "GET", "/?sitemap=index").await;
    assert_eq!(
        index.headers[header::CONTENT_TYPE],
        "application/xml; charset=UTF-8"
    );
    assert!(!index.body.contains("users"));
    let users = request(&site, "GET", "/?sitemap=users&paged=1").await;
    assert_eq!(users.status, StatusCode::NOT_FOUND);
    assert_eq!(
        title(&users.body),
        "Page not found &#8211; HyScribe Default Install"
    );
    let robots = request(&site, "GET", "/?robots=1").await;
    assert_eq!(
        robots.headers[header::CONTENT_TYPE],
        "text/plain; charset=utf-8"
    );
    assert_eq!(
        robots.body,
        "User-agent: *\nDisallow: /wp-admin/\nAllow: /wp-admin/admin-ajax.php\n\nSitemap: http://127.0.0.1:8081/?sitemap=index\n"
    );
    let mut hidden = Arc::into_inner(site).unwrap();
    Arc::make_mut(&mut hidden.options).insert("blog_public".into(), b"0".to_vec());
    // do_robots() names the admin under the site URL's path.
    hidden.urls.retain(|(name, _)| *name != "siteurl");
    Arc::make_mut(&mut hidden.options)
        .insert("siteurl".into(), b"http://127.0.0.1:8081/wp".to_vec());
    let hidden = Arc::new(hidden);
    assert_eq!(
        request(&hidden, "GET", "/?sitemap=index").await.status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        request(&hidden, "GET", "/?robots=1").await.body,
        "User-agent: *\nDisallow: /wp/wp-admin/\nAllow: /wp/wp-admin/admin-ajax.php\n"
    );
}

/// Core appends the sitemap after plugins at priority zero. If the result
/// exceeds 64 KiB, the site serves the unfiltered file.
#[tokio::test(flavor = "multi_thread")]
async fn sitemaps_append_the_index_to_filtered_robots_txt() {
    let site = oracle_site().await;
    let plain = sitemaps::robots(&site);
    let tail = "\nSitemap: ";
    let line = String::from_utf8(plain.clone())
        .unwrap()
        .split_once(tail)
        .map(|(_, rest)| format!("{tail}{rest}"))
        .unwrap();
    let (answered, fired) = hyscribe_testkit::hooks::recorded(
        &[("robots_txt", Value::String(b"Custom\n".to_vec()))],
        || sitemaps::robots(&site),
    );
    let hook = |name: &str| fired.iter().find(|f| f.0 == name).unwrap();
    assert_eq!(hook("do_robotstxt").2, []);
    assert_eq!(hook("robots_txt").2, [Value::Bool(true)]);
    assert_eq!(
        String::from_utf8(answered).unwrap(),
        format!("Custom\n{line}")
    );
    // The limit counts the sitemap line core adds: 64 KiB is kept, one
    // byte more is not.
    let room = 64 * 1024 - line.len();
    let (edge, _) = hyscribe_testkit::hooks::recorded(
        &[("robots_txt", Value::String(vec![b'x'; room]))],
        || sitemaps::robots(&site),
    );
    assert_eq!(edge.len(), 64 * 1024);
    assert!(edge.starts_with(b"xxxx"));
    assert!(edge.ends_with(line.as_bytes()));
    let (oversized, _) = hyscribe_testkit::hooks::recorded(
        &[("robots_txt", Value::String(vec![b'x'; room + 1]))],
        || sitemaps::robots(&site),
    );
    assert_eq!(oversized, plain);
}

/// With `AUTHOR_ARCHIVES` on the index lists the users sitemap last and its
/// file lists the authors of published posts, linked as
/// `get_author_posts_url()` links them and with no `lastmod`; a page past
/// the only one is a 404. Off, the users sitemap stays out, as it names
/// logins. The oracle site's permalinks are plain, so its links carry the
/// author's ID.
#[tokio::test]
async fn the_users_sitemap_follows_author_archives() {
    let users = "<sitemap><loc>http://127.0.0.1:8081/?sitemap=users&amp;paged=1</loc></sitemap>";
    let site = Arc::new(
        Arc::into_inner(oracle_site().await)
            .unwrap()
            .with_author_archives(true),
    );
    let index = request(&site, "GET", "/?sitemap=index").await;
    assert!(
        index
            .body
            .trim_end()
            .trim_end_matches("</sitemapindex>")
            .trim_end()
            .ends_with(users),
        "{}",
        index.body
    );
    let file = request(&site, "GET", "/?sitemap=users&paged=1").await;
    assert_eq!(file.status, StatusCode::OK);
    assert_eq!(
        file.headers[header::CONTENT_TYPE],
        "application/xml; charset=UTF-8"
    );
    assert!(
        file.body
            .contains("<loc>http://127.0.0.1:8081/?author=1</loc>"),
        "{}",
        file.body
    );
    // `WP_Sitemaps_Users` gives no lastmod.
    assert!(!file.body.contains("<lastmod>"), "{}", file.body);
    assert_eq!(
        request(&site, "GET", "/?sitemap=users&paged=2")
            .await
            .status,
        StatusCode::NOT_FOUND
    );
    let off = Arc::new(Arc::into_inner(site).unwrap().with_author_archives(false));
    assert!(
        !request(&off, "GET", "/?sitemap=index")
            .await
            .body
            .contains("users")
    );
    assert_eq!(
        request(&off, "GET", "/?sitemap=users&paged=1").await.status,
        StatusCode::NOT_FOUND
    );
}

/// The same under pretty permalinks, where the file is
/// `wp-sitemap-users-1.xml` and the links are the author archives.
#[tokio::test]
async fn the_users_sitemap_links_author_archives_under_pretty_permalinks() {
    let site = Arc::new(
        Arc::into_inner(pretty_site("/%postname%/", None).await)
            .unwrap()
            .with_author_archives(true),
    );
    let index = request(&site, "GET", "/wp-sitemap.xml").await;
    assert!(
        index
            .body
            .trim_end()
            .trim_end_matches("</sitemapindex>")
            .trim_end()
            .ends_with(
                "<sitemap><loc>http://default-install.test/wp-sitemap-users-1.xml</loc></sitemap>"
            ),
        "{}",
        index.body
    );
    let file = request(&site, "GET", "/wp-sitemap-users-1.xml").await;
    assert_eq!(file.status, StatusCode::OK);
    assert!(
        file.body
            .contains("<loc>http://default-install.test/author/admin/</loc>"),
        "{}",
        file.body
    );
}

/// The users file over the Theme Test Data: the authors of published posts
/// in `WP_User_Query`'s default order, by login.
#[tokio::test]
async fn the_users_sitemap_orders_by_login() {
    let mut config = fixture_config();
    config.name = "wordpress_ttd".into();
    let db = Db::connect(&config)
        .await
        .expect(hyscribe_testkit::NO_FIXTURE_DATABASE);
    let home = Some("http://127.0.0.1:8081".to_string());
    let mut site = Site::load(db, home.clone(), home).await.unwrap();
    Arc::make_mut(&mut site.options).insert("permalink_structure".into(), b"/%postname%/".to_vec());
    site.build_rewriter();
    let site = Arc::new(site.with_author_archives(true));
    let body = request(&site, "GET", "/wp-sitemap-users-1.xml").await.body;
    let locs: Vec<&str> = body
        .split("<loc>")
        .skip(1)
        .map(|rest| rest.split_once("</loc>").map_or(rest, |head| head.0))
        .collect();
    assert_eq!(
        locs,
        [
            "http://127.0.0.1:8081/author/admin/",
            "http://127.0.0.1:8081/author/themedemos/",
            "http://127.0.0.1:8081/author/themereviewteam/",
        ],
        "{body}"
    );
}

/// `/sitemap.xml` as PHP answers it: its rewrite rule asks for the index,
/// which `redirect_canonical()` sends to the index's own file with the rest
/// of the query. Under plain permalinks there are no rules, so the path is
/// the front page's and only gains its slash. The users provider has no
/// subtypes.
#[tokio::test]
async fn sitemap_addresses_answer_as_in_php() {
    let allow = |site| {
        let site: Site = Arc::into_inner(site).unwrap();
        Arc::new(site.with_author_archives(true))
    };
    let plain = allow(oracle_site().await);
    let pretty = allow(pretty_site("/%postname%/", None).await);
    for (site, path, status, location) in [
        (&plain, "/sitemap.xml", 301, "/sitemap.xml/"),
        (&plain, "/sitemap.xml?x=1", 301, "/sitemap.xml/?x=1"),
        (&plain, "/foo/sitemap.xml", 301, "/foo/sitemap.xml/"),
        (&plain, "/wp-sitemap.xml", 301, "/wp-sitemap.xml/"),
        (
            &plain,
            "/sitemap.xml?sitemap=posts&sitemap-subtype=post&paged=1",
            200,
            "",
        ),
        (&plain, "/?sitemap=users&sitemap-subtype=x&paged=1", 404, ""),
        (&pretty, "/sitemap.xml", 301, "/wp-sitemap.xml"),
        (&pretty, "/sitemap.xml/", 301, "/wp-sitemap.xml"),
        (&pretty, "/sitemap.xml?x=1", 301, "/wp-sitemap.xml?x=1"),
        (
            &pretty,
            "/sitemap.xml?sitemap=posts&sitemap-subtype=post&paged=1",
            301,
            "/wp-sitemap-posts-post-1.xml",
        ),
        (&pretty, "/foo/sitemap.xml", 404, ""),
        (&pretty, "/wp-sitemap.xml", 200, ""),
        (&pretty, "/?sitemap=users", 301, "/wp-sitemap-users-1.xml"),
        (&pretty, "/wp-sitemap-users-2.xml", 404, ""),
        (&pretty, "/wp-sitemap-users-x-1.xml", 404, ""),
        (&pretty, "/wp-sitemap-taxonomies-category-1.xml", 200, ""),
        (&pretty, "/wp-sitemap-taxonomies-post_tag-1.xml", 404, ""),
    ] {
        let reply = request(site, "GET", path).await;
        assert_eq!(reply.status.as_u16(), status, "{path}");
        let sent = reply.headers.get(header::LOCATION);
        let sent = sent.map_or("", |url| url.to_str().unwrap());
        let home = if location.is_empty() { "" } else { &site.home };
        assert_eq!(sent, format!("{home}{location}"), "{path}");
    }
    let terms = request(&pretty, "GET", "/wp-sitemap-taxonomies-category-1.xml").await;
    let loc = format!("<loc>{}/category/uncategorized/</loc>", pretty.home);
    assert!(terms.body.contains(&loc), "{}", terms.body);
}

/// The users provider's `has_published_posts` types: the core's public
/// types but the attachment and the page, and an extension's type registered
/// public.
#[test]
fn the_users_sitemap_counts_public_post_types() {
    let args = |text: &str| hyscribe_phpser::json_decode(text.as_bytes()).unwrap();
    assert_eq!(sitemaps::public_types(vec![]), ["post".to_string()]);
    let registered = vec![
        ("book".to_string(), args(r#"{"public":true}"#)),
        ("note".to_string(), args(r#"{"public":false}"#)),
        ("secret".to_string(), args(r#"{"publicly_queryable":true}"#)),
        ("empty".to_string(), args(r#"{"public":""}"#)),
    ];
    assert_eq!(
        sitemaps::public_types(registered),
        ["post".to_string(), "book".to_string()]
    );
}

/// Sticky posts lead the home list's first page only.
#[tokio::test]
async fn the_home_list_puts_sticky_posts_first() {
    let mut site = fixture_site(None).await;
    let options = &mut Arc::get_mut(&mut site).unwrap().options;
    Arc::make_mut(options).insert("sticky_posts".into(), b"a:1:{i:0;i:1;}".to_vec());
    let sticky = async |pairs: &[(&str, &str)], feed| {
        let query = pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        main_query(&site, &query, feed).await.unwrap().0.sticky
    };
    assert_eq!(sticky(&[], false).await, [1]);
    assert_eq!(sticky(&[("paged", "1")], false).await, [1]);
    for pairs in [
        &[("paged", "2")][..],
        &[("s", "x")],
        &[("cat", "1")],
        &[("tag", "x")],
        &[("m", "2026")],
    ] {
        assert!(sticky(pairs, false).await.is_empty(), "{pairs:?}");
    }
    assert!(sticky(&[], true).await.is_empty());
}

/// Every case of `reference/tax-query/golden.sh`: the archive, its term
/// and the posts the filters match, over the terms and posts it inserts.
/// Singular requests leave the tax vars alone, and searches' posts are
/// left to the search tests.
#[test]
fn tax_queries_match_php() {
    let golden = include_str!("../tests/golden/tax-query.tsv");
    let mut lines = golden.lines();
    let data = lines.next().unwrap().split_once('\t').unwrap().1;
    let data = hyscribe_phpser::json_decode(&hyscribe_testkit::unhex(data)).unwrap();
    let hierarchy = data.get_str("hierarchy").unwrap().to_php_string();
    let terms: Vec<(String, Term)> = data
        .get_str("terms")
        .and_then(Value::as_array)
        .unwrap()
        .iter()
        .map(|(_, row)| {
            let field = |i: i64| row.get(&Key::Int(i)).unwrap().to_php_string();
            let taxonomy = String::from_utf8(field(0)).unwrap();
            let term = Term {
                id: row.get(&Key::Int(1)).unwrap().to_int().unsigned_abs(),
                slug: field(2),
                ..Term::default()
            };
            (taxonomy, term)
        })
        .collect();
    let posts: Vec<(u64, Vec<u64>)> = data
        .get_str("posts")
        .and_then(Value::as_array)
        .unwrap()
        .iter()
        .map(|(id, ids)| {
            let id = match id {
                Key::Int(id) => id.unsigned_abs(),
                Key::String(id) => String::from_utf8_lossy(id).parse().unwrap(),
            };
            let ids = ids
                .as_array()
                .unwrap()
                .iter()
                .map(|(_, t)| t.to_int().unsigned_abs());
            (id, ids.collect())
        })
        .collect();
    let mut count = 0;
    for line in lines {
        let (case, state) = line.split_once('\t').unwrap();
        let case = String::from_utf8(hyscribe_testkit::unhex(case)).unwrap();
        let state = hyscribe_phpser::json_decode(&hyscribe_testkit::unhex(state)).unwrap();
        let uri: axum::http::Uri = format!("/?{case}").parse().unwrap();
        let query = axum::extract::Query::<HashMap<String, String>>::try_from_uri(&uri)
            .unwrap()
            .0;
        if query.contains_key("p") {
            continue;
        }
        let tax = query::tax_query(&query);
        let (slugs, ids) = tax.lookups();
        // What find_terms() selects.
        let found: Vec<(String, Term)> = terms
            .iter()
            .filter(|(taxonomy, term)| {
                slugs.contains(&(taxonomy.clone(), term.slug.clone()))
                    || taxonomy == "category" && ids.contains(&term.id)
            })
            .cloned()
            .collect();
        let resolved = tax.resolve(&found, &hierarchy);
        let flag = |name| state.get_str(name) == Some(&Value::Bool(true));
        let kind = if flag("category") {
            Some(Taxonomy::Category)
        } else if flag("tag") {
            Some(Taxonomy::Tag)
        } else if flag("tax") {
            Some(Taxonomy::Format)
        } else {
            None
        };
        let queried = state
            .get_str("queried")
            .and_then(Value::as_array)
            .map(|q| q[1].1.to_int().unsigned_abs());
        let ours = resolved.archive.as_ref().map(|archive| match archive {
            Archive::Term(kind, term) => (*kind, term.as_ref().map(|t| t.id)),
            _ => unreachable!(),
        });
        assert_eq!(ours, kind.map(|kind| (kind, queried)), "{case}");
        // The templates tried up to the first Twenty Twenty-Five has.
        let php: Vec<String> = state
            .get_str("templates")
            .and_then(Value::as_array)
            .unwrap()
            .iter()
            .map(|(_, t)| String::from_utf8(t.to_php_string()).unwrap())
            .collect();
        if !php.is_empty() {
            let mut templates = list_templates(
                &resolved.kinds,
                resolved.archive.as_ref(),
                query.contains_key("s"),
                query.contains_key("m"),
                query.contains_key("post_format"),
            );
            let end = templates
                .iter()
                .position(|t| t == "search" || t == "archive");
            templates.truncate(end.unwrap() + 1);
            assert_eq!(templates, php, "{case}");
        }
        if !query.contains_key("s") {
            let taxonomy_of = |id: &u64| {
                terms
                    .iter()
                    .find(|(_, t)| t.id == *id)
                    .map(|(tax, _)| tax.clone())
            };
            let mut matched: Vec<u64> = posts
                .iter()
                .filter(|(_, post_terms)| {
                    resolved.filters.iter().all(|filter| {
                        let has = post_terms.iter().any(|id| {
                            filter.terms.contains(id)
                                && taxonomy_of(id).as_deref() == Some(&filter.taxonomy)
                        });
                        has != filter.exclude
                    })
                })
                .map(|(id, _)| *id)
                .collect();
            let mut php: Vec<u64> = state
                .get_str("posts")
                .and_then(Value::as_array)
                .unwrap()
                .iter()
                .map(|(_, id)| id.to_int().unsigned_abs())
                .collect();
            matched.sort_unstable();
            php.sort_unstable();
            assert_eq!(matched, php, "{case}");
        }
        count += 1;
    }
    assert_eq!(count, 105);
}

/// Every case of `reference/category-query/golden.sh`: the categories in and
/// out, children included, and whether the list stays the home list.
#[test]
fn category_lists_match_php() {
    let golden = include_str!("../tests/golden/category-query.tsv");
    for line in golden.lines() {
        let mut fields = line.split('\t').map(hyscribe_testkit::unhex);
        let (cat, state) = (fields.next().unwrap(), fields.next().unwrap());
        let cat = String::from_utf8(cat).unwrap();
        let state = hyscribe_phpser::json_decode(&state).unwrap();
        let hierarchy = state.get_str("hierarchy").unwrap().to_php_string();
        let query = HashMap::from([("cat".to_string(), cat.clone())]);
        let filters = query::tax_query(&query).resolve(&[], &hierarchy).filters;
        let ids = |exclude: bool| {
            let mut ids: Vec<u64> = filters
                .iter()
                .filter(|f| f.exclude == exclude)
                .flat_map(|f| f.terms.clone())
                .collect();
            ids.sort_unstable();
            ids.dedup();
            ids
        };
        let php = |name| {
            state
                .get_str(name)
                .and_then(hyscribe_phpser::Value::as_array)
                .unwrap()
                .iter()
                .map(|(_, id)| id.to_int().unsigned_abs())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            (ids(false), ids(true)),
            (php("in"), php("not_in")),
            "{cat:?}"
        );
        let flag = |name| state.get_str(name) == Some(&hyscribe_phpser::Value::Bool(true));
        assert_eq!(filters.iter().all(|f| f.exclude), flag("home"), "{cat:?}");
        assert_eq!(
            filters.iter().any(|f| !f.exclude),
            flag("category"),
            "{cat:?}"
        );
    }
    assert_eq!(golden.lines().count(), 28);
}

/// `WP_Tax_Query::clean_query()` keeps each asked category once
/// (`array_unique()`) before adding its children, so a list repeating one
/// ID takes linear time, not a scan of the list for every entry.
#[test]
fn repeated_categories_count_once() {
    let cat = "5,".repeat(100_000);
    let query = HashMap::from([("cat".to_string(), cat)]);
    let hierarchy = b"a:1:{i:5;a:1:{i:0;i:6;}}";
    let filters = query::tax_query(&query).resolve(&[], hierarchy).filters;
    assert_eq!(filters.len(), 1);
    assert_eq!(filters[0].terms, [5, 6]);
}

/// `category_name=a+a`, which asks for posts in each, asks the database for a
/// category once, however long the address.
#[test]
fn a_category_asked_for_again_filters_once() {
    let term = |id, slug: &[u8]| Term {
        id,
        slug: slug.to_vec(),
        ..Term::default()
    };
    let found = [
        ("category".to_string(), term(1, b"a")),
        ("category".to_string(), term(2, b"b")),
    ];
    let name = format!("b+{}", "a+".repeat(20_000));
    let query = HashMap::from([("category_name".to_string(), format!("{name}b"))]);
    let filters = query::tax_query(&query).resolve(&found, b"").filters;
    let terms: Vec<&[u64]> = filters.iter().map(|filter| &filter.terms[..]).collect();
    assert_eq!(terms, [&[2][..], &[1]]);
}

/// Many tags take linear time to keep each once.
#[test]
fn long_tag_lists_count_each_once() {
    let tags: Vec<String> = (0..100_000).map(|n| format!("t{n}")).collect();
    let tag = [tags.join(","), ",t0".to_string()].concat();
    let query = HashMap::from([("tag".to_string(), tag)]);
    let (slugs, _) = query::tax_query(&query).lookups();
    assert_eq!(
        slugs
            .iter()
            .filter(|(taxonomy, _)| taxonomy == "post_tag")
            .count(),
        100_000 + 1
    );
}

/// Every case of `reference/canonical/clean-golden.php`.
#[test]
fn query_clean_up_matches_php() {
    let golden = include_str!("../tests/golden/clean-query.tsv");
    for line in golden.lines() {
        let mut fields = line.split('\t').map(hyscribe_testkit::unhex);
        let query = String::from_utf8(fields.next().unwrap()).unwrap();
        let php = String::from_utf8(fields.next().unwrap()).unwrap();
        assert_eq!(query::clean_query(&query), php, "{query:?}");
    }
    assert_eq!(golden.lines().count(), 48);
}

/// Every case of `reference/page-path/golden.php`: the page
/// `get_page_by_path()` picks from the rows it selects.
#[test]
fn page_paths_match_php() {
    let golden = include_str!("../tests/golden/page-path.tsv");
    for line in golden.lines() {
        let mut fields = line.split('\t').map(hyscribe_testkit::unhex);
        let path = String::from_utf8(fields.next().unwrap()).unwrap();
        let state = hyscribe_phpser::json_decode(&fields.next().unwrap()).unwrap();
        let text = |row: &hyscribe_phpser::Value, name| row.get_str(name).unwrap().to_php_string();
        let rows: Vec<Post> = state
            .get_str("rows")
            .and_then(hyscribe_phpser::Value::as_array)
            .unwrap()
            .iter()
            .map(|(_, row)| {
                let number = |name| row.get_str(name).unwrap().to_int().unsigned_abs();
                Post {
                    id: number("ID"),
                    name: text(row, "post_name"),
                    parent: number("post_parent"),
                    post_type: String::from_utf8(text(row, "post_type")).unwrap(),
                    ..Post::default()
                }
            })
            .collect();
        let php = state.get_str("id").unwrap().to_int().unsigned_abs();
        let ours = page_by_path(&page_path(&path), &rows).map_or(0, |page| page.id);
        assert_eq!(ours, php, "{path:?}");
    }
    assert_eq!(golden.lines().count(), 26);
    assert_eq!(hyscribe_phpser::wp_basename(b"a/b\\c//"), b"c");
}

#[test]
fn visitors_see_published_posts_of_the_types_served() {
    let post = |status: &str, post_type: &str| Post {
        status: status.into(),
        post_type: post_type.into(),
        ..Post::default()
    };
    assert!(viewable(&post("publish", "page"), &["page"]));
    assert!(!viewable(&post("draft", "page"), &["page"]));
    assert!(!viewable(&post("publish", "attachment"), &["post", "page"]));
}

/// The fixture with a pretty permalink structure.
async fn pretty_site(structure: &str, home: Option<&str>) -> Arc<Site> {
    let mut site = Arc::into_inner(fixture_site(home).await).unwrap();
    Arc::make_mut(&mut site.options)
        .insert("permalink_structure".into(), structure.as_bytes().to_vec());
    site.build_rewriter();
    Arc::new(site)
}

#[tokio::test]
async fn canonical_hosts_use_only_the_home_origin() {
    use admin::tests::send_host;

    let home = "https://example.com:8443/blog";
    let site = fixture_site(Some(home)).await;
    let path = "/blog/?p=1&ref=a%20b";
    let alias = "WWW.Example.COM:8080";
    for method in ["GET", "HEAD"] {
        let moved = send_host(&site, method, path, "", None, alias).await;
        assert_eq!(moved.status(), StatusCode::MOVED_PERMANENTLY);
        assert_eq!(
            moved.headers()[header::LOCATION],
            "https://example.com:8443/blog/?p=1&ref=a%20b"
        );
    }
    for host in [
        "example.com:8443",
        "EXAMPLE.com",
        "proxy:8080",
        "example.com.evil",
        "bad@www.example.com",
        "bad host",
        "www.example.com:bad",
    ] {
        let reply = send_host(&site, "GET", path, "", None, host).await;
        assert_eq!(reply.status(), StatusCode::OK, "{host}");
    }
    let uri = "/blog/?p=1".parse().unwrap();
    let key = |host: &str| {
        let mut headers = HeaderMap::new();
        headers.insert(header::HOST, host.parse().unwrap());
        page_cache::key(home, &Method::GET, &uri, &headers)
    };
    assert!(key(alias).is_none());
    assert!(key("example.com:8443").is_some());
    let mut headers = HeaderMap::new();
    headers.insert(header::HOST, alias.parse().unwrap());
    assert!(!canonical::alternate_host("", &headers));

    let feed = send_host(&site, "GET", "/blog/?feed=rss2", "", None, alias).await;
    assert_eq!(feed.status(), StatusCode::MOVED_PERMANENTLY);
    assert_eq!(
        feed.headers()[header::LOCATION],
        "https://example.com:8443/blog/?feed=rss2"
    );
    let site = pretty_site("/%postname%/", Some("https://example.com:8443")).await;
    let feed = send_host(&site, "GET", "/feed/", "", None, alias).await;
    assert_eq!(feed.status(), StatusCode::OK);

    let site = pretty_site("/%postname%/", Some("https://www.example.com")).await;
    for path in ["/hello-world/", "/hello-world", "/hello-world/%c2%A0%C2%a0"] {
        let moved = send_host(&site, "GET", path, "", None, "example.COM:80").await;
        assert_eq!(moved.status(), StatusCode::MOVED_PERMANENTLY);
        assert_eq!(
            moved.headers()[header::LOCATION],
            "https://www.example.com/hello-world/"
        );
    }
    for path in [
        "/hello-world/",
        "/?s=hello",
        "/?preview=1",
        "/?s=hello&feed=rss2",
        "/hs-login",
        "/hs-admin/",
        "/wp-json/",
    ] {
        let host = if path == "/hello-world/" {
            "www.example.com"
        } else {
            "example.com"
        };
        let reply = send_host(&site, "GET", path, "", None, host).await;
        assert_ne!(reply.status(), StatusCode::MOVED_PERMANENTLY, "{path}");
    }
    let feed = send_host(&site, "GET", "/feed/", "", None, "example.com").await;
    assert_eq!(feed.status(), StatusCode::MOVED_PERMANENTLY);
    assert_eq!(
        feed.headers()[header::LOCATION],
        "https://www.example.com/feed/"
    );
    let post = send_host(&site, "POST", "/", "", None, "example.com").await;
    assert_eq!(post.status(), StatusCode::METHOD_NOT_ALLOWED);
}

#[tokio::test]
async fn canonical_paths_drop_only_final_encoded_nonbreaking_spaces() {
    let site = oracle_site().await;
    let path = "/index.php%C2%A0%c2%a0?p=1&ref=%C2%A0";
    let moved = request(&site, "GET", path).await;
    assert_eq!(moved.status, StatusCode::MOVED_PERMANENTLY);
    assert_eq!(
        moved.headers[header::LOCATION],
        "http://127.0.0.1:8081/?p=1&ref=%C2%A0"
    );
    let site = pretty_site("/%postname%/", Some("https://example.com")).await;
    let moved = request(&site, "GET", "/hello-world/%c2%a0?ref=one").await;
    assert_eq!(moved.status, StatusCode::MOVED_PERMANENTLY);
    assert_eq!(
        moved.headers[header::LOCATION],
        "https://example.com/hello-world/?ref=one"
    );
    assert_eq!(canonical::trim_nbsp("/x%C2%A0/"), "/x%C2%A0/");
    assert_eq!(canonical::trim_nbsp("/x%C2%A1"), "/x%C2%A1");
}

#[tokio::test]
async fn pretty_permalinks_route_requests() {
    let site = pretty_site("/%postname%/", None).await;
    for (path, status, title_text) in [
        (
            "/hello-world/",
            StatusCode::OK,
            "Hello world! &#8211; HyScribe Default Install",
        ),
        (
            "/sample-page/",
            StatusCode::OK,
            "Sample Page &#8211; HyScribe Default Install",
        ),
        (
            "/category/uncategorized/",
            StatusCode::OK,
            "Uncategorized &#8211; HyScribe Default Install",
        ),
        (
            "/nope/deeper/",
            StatusCode::NOT_FOUND,
            "Page not found &#8211; HyScribe Default Install",
        ),
        // Author archives stay off.
        (
            "/author/admin/",
            StatusCode::NOT_FOUND,
            "Page not found &#8211; HyScribe Default Install",
        ),
    ] {
        let reply = request(&site, "GET", path).await;
        assert_eq!(reply.status, status, "{path}");
        assert_eq!(title(&reply.body), title_text, "{path}");
        assert!(!reply.headers.contains_key("location"), "{path}");
    }
    // The request's own query wins over the path's.
    let reply = request(&site, "GET", "/hello-world/?name=nope").await;
    assert_eq!(reply.status, StatusCode::NOT_FOUND);
    // The request's `error` goes, as `WP::parse_request()` drops it.
    let reply = request(&site, "GET", "/hello-world/?error=403").await;
    assert_eq!(reply.status, StatusCode::OK);
    let reply = request(&site, "GET", "/nope/deeper/?error=500").await;
    assert_eq!(reply.status, StatusCode::NOT_FOUND);
    // A parsed path is not sent to plain permalinks' canonical URL.
    let reply = request(&site, "GET", "/tag/foo./").await;
    assert!(!reply.headers.contains_key("location"));
    // Empty path vars stay out of the query a redirect keeps, which goes to
    // the page's link.
    let ids = pretty_site("/archives/%post_id%", None).await;
    let reply = request(&ids, "GET", "/archives/2?x=1").await;
    assert_eq!(
        reply.headers["location"],
        "http://default-install.test/sample-page?x=1"
    );
    // An author in the structure names a post's author, not an archive.
    let site = pretty_site("/%author%/%postname%/", None).await;
    let reply = request(&site, "GET", "/admin/hello-world/").await;
    assert_eq!(reply.status, StatusCode::OK);
    assert_eq!(
        request(&site, "GET", "/author/admin/").await.status,
        StatusCode::NOT_FOUND
    );
    let feed = request(&site, "GET", "/feed/").await;
    assert!(
        feed.headers["content-type"]
            .to_str()
            .unwrap()
            .starts_with("application/rss+xml")
    );
    let robots = request(&site, "GET", "/robots.txt").await;
    assert_eq!(robots.headers["content-type"], "text/plain; charset=utf-8");
    let sitemap = request(&site, "GET", "/wp-sitemap.xml").await;
    assert!(sitemap.body.contains("<sitemapindex"), "{}", sitemap.body);
    let terms = request(&site, "GET", "/wp-sitemap-taxonomies-category-1.xml").await;
    assert!(
        terms
            .body
            .contains("<loc>http://default-install.test/category/uncategorized/</loc>"),
        "{}",
        terms.body
    );
    // PHP files and reserved paths keep their own handling.
    let file = request(&site, "GET", "/wp-trackback.php?p=1").await;
    assert_eq!(file.status, StatusCode::FOUND);
    assert_eq!(
        request(&site, "GET", "/hs-admin/").await.status,
        StatusCode::FOUND
    );
}

#[tokio::test]
async fn pretty_permalinks_edge_cases() {
    let site = pretty_site("/%postname%/", None).await;
    // The home page has no path to parse.
    let reply = request(&site, "GET", "/").await;
    assert_eq!(title(&reply.body), "HyScribe Default Install");
    for (status, matchable) in [
        ("publish", true),
        ("draft", true),
        ("inherit", true),
        ("trash", false),
        ("auto-draft", false),
        ("request-pending", false),
        ("request-other", true),
    ] {
        assert_eq!(matchable_status(status), matchable, "{status}");
    }
    // A database failure while matching shows the error page.
    let mut config = fixture_config();
    config.prefix = hyscribe_config::Prefix::new("missing_").unwrap();
    let db = Db::connect(&config).await.unwrap();
    let mut broken = Arc::into_inner(pretty_site("/%postname%/", None).await).unwrap();
    broken.db = db;
    let reply = request(&Arc::new(broken), "GET", "/sample-page/").await;
    assert_eq!(reply.status, StatusCode::INTERNAL_SERVER_ERROR);
}

#[tokio::test]
async fn pretty_permalinks_under_a_folder() {
    let site = pretty_site("/%postname%/", Some("http://example.test/blog")).await;
    let reply = request(&site, "GET", "/blog/hello-world/").await;
    assert_eq!(
        title(&reply.body),
        "Hello world! &#8211; HyScribe Default Install"
    );
    let site = pretty_site("/index.php/%postname%/", Some("http://example.test/blog")).await;
    let reply = request(&site, "GET", "/blog/index.php/hello-world/").await;
    assert_eq!(
        title(&reply.body),
        "Hello world! &#8211; HyScribe Default Install"
    );
    // PHP files under the folder are not rewritten, which would make them
    // a post name and a 404.
    let reply = request(&site, "GET", "/blog/wp-cron.php").await;
    assert_eq!(reply.status, StatusCode::MOVED_PERMANENTLY);
}

/// `xmlrpc.php` answers a GET or a HEAD as `IXR_Server::serve()` does, before
/// any canonical redirect: `405`, `Allow: POST`, a plain text body (PHP sends
/// no body to a HEAD), whether or not the permalinks are pretty and under a
/// folder or not. A POST and the `rsd` description are not this answer (a POST keeps its
/// own, empty one).
#[tokio::test]
async fn xmlrpc_refuses_a_get_as_php_does() {
    let blog = Some("http://example.test/blog");
    let mut site = Arc::into_inner(site_at(blog, blog).await).unwrap();
    Arc::make_mut(&mut site.options).insert("permalink_structure".into(), b"/%postname%/".to_vec());
    site.build_rewriter();
    let site = Arc::new(site);
    for (method, uri) in [("GET", "/blog/xmlrpc.php"), ("HEAD", "/blog/xmlrpc.php")] {
        let reply = request(&site, method, uri).await;
        assert_eq!(reply.status, StatusCode::METHOD_NOT_ALLOWED, "{method}");
        assert_eq!(reply.headers[header::ALLOW], "POST");
        assert_eq!(
            reply.headers[header::CONTENT_TYPE],
            "text/plain;charset=UTF-8"
        );
        let body = if method == "GET" {
            "XML-RPC server accepts POST requests only."
        } else {
            ""
        };
        assert_eq!(reply.body, body, "{method}");
    }
    let site = pretty_site("/%postname%/", None).await;
    let reply = request(&site, "GET", "/xmlrpc.php").await;
    assert_eq!(reply.status, StatusCode::METHOD_NOT_ALLOWED);
    assert_eq!(reply.body, "XML-RPC server accepts POST requests only.");
    let reply = request(&site, "GET", "/xmlrpc.php?rsd").await;
    assert_ne!(reply.status, StatusCode::METHOD_NOT_ALLOWED);
    // A POST keeps its own answer, with no body.
    let reply = request(&site, "POST", "/xmlrpc.php").await;
    assert_eq!(reply.status, StatusCode::METHOD_NOT_ALLOWED);
    assert_eq!(reply.body, "");
}

/// A paged list asked for in ways other than its link is answered and
/// redirected as PHP does (`reference/rewrite/paged-golden.sh`), which
/// redirects only on a site whose address names no port.
#[tokio::test]
async fn paged_lists_redirect_as_php_s() {
    let golden = include_str!("../tests/golden/paged.tsv");
    use std::collections::hash_map::Entry;
    let mut failures = Vec::new();
    let mut sites: HashMap<(&str, &str), Arc<Site>> = HashMap::new();
    for line in golden.lines() {
        let row: Vec<&str> = line.split('\t').collect();
        let [home, structure, path, status, location] = row[..] else {
            panic!("{line}");
        };
        if let Entry::Vacant(vacant) = sites.entry((home, structure)) {
            let config = hyscribe_config::Database {
                name: "wordpress_ttd".into(),
                ..fixture_config()
            };
            let db = Db::connect(&config).await.unwrap();
            let at = Some(home.to_string());
            let site = Site::load(db, at.clone(), at).await.unwrap();
            let mut site = site.with_author_archives(true);
            let mut fields: Vec<&str> = structure.split('|').collect();
            fields.resize(8, "");
            let options = Arc::make_mut(&mut site.options);
            let mut set = |name: &str, value: &str| {
                options.insert(name.into(), value.as_bytes().to_vec());
            };
            set("permalink_structure", fields[0]);
            if !fields[3].is_empty() {
                set("show_on_front", "page");
                set("page_on_front", fields[3]);
                set("page_for_posts", fields[4]);
            }
            if !fields[7].is_empty() {
                set("page_comments", "1");
                set("default_comments_page", fields[7]);
            }
            site.build_rewriter();
            vacant.insert(Arc::new(site));
        }
        let site = &sites[&(home, structure)];
        let reply = request(site, "GET", path).await;
        let to = reply.headers.get("location");
        let to = to.map_or("", |to| to.to_str().unwrap());
        if (reply.status.as_str(), to) != (status, location) {
            failures.push(format!("{line}\n  ours {} {to}", reply.status));
        }
    }
    assert_eq!(golden.lines().count(), 868);
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// Every request of `reference/rewrite/pages-golden.sh`: pages and
/// redirects under pretty permalinks. A row's fifth column is the SHA-256
/// of the page PHP sent (empty where it sent no body), or, on a row whose
/// path has `embed=true`, the whole page as hex, which holds random draws
/// the test masks. PHP's pages are kept in `kept_pages("pretty-pages")`
/// for reading a hashed difference.
#[tokio::test]
async fn pretty_pages_match_php() {
    let golden = include_str!("../tests/golden/pretty-pages.tsv");
    let mut failures = Vec::new();
    let mut redirects = Vec::new();
    let mut attachments = 0;
    let mut kept: Option<String> = None;
    let mut sites: HashMap<&str, Arc<Site>> = HashMap::new();
    for line in golden.lines() {
        let fields: Vec<&str> = line.split('\t').collect();
        if !sites.contains_key(fields[0]) {
            // Author archives are on, as PHP serves them: the random base
            // has an author's own.
            let mut site = Arc::into_inner(oracle_site().await)
                .unwrap()
                .with_author_archives(true);
            let setup: Vec<&str> = fields[0].split('|').collect();
            for (name, value) in [
                ("permalink_structure", setup[0]),
                ("category_base", setup[1]),
                ("tag_base", setup[2]),
            ] {
                Arc::make_mut(&mut site.options).insert(name.into(), value.as_bytes().to_vec());
            }
            let posts = setup.get(4).copied().unwrap_or_default();
            if !setup[3].is_empty() || !posts.is_empty() {
                for (name, value) in [
                    ("page_on_front", setup[3]),
                    ("page_for_posts", posts),
                    ("show_on_front", "page"),
                ] {
                    Arc::make_mut(&mut site.options).insert(name.into(), value.as_bytes().to_vec());
                }
            }
            site.build_rewriter();
            sites.insert(fields[0], Arc::new(site));
        }
        let site = &sites[fields[0]];
        let path = String::from_utf8(hyscribe_testkit::unhex(fields[1])).unwrap();
        let reply = request(site, "GET", &path).await;
        // An embed row keeps the whole page for its random draws, and is
        // compared in full with them masked; every other page by its hash.
        let embed = path.contains("embed=true");
        let php = if embed {
            without_share_draws(as_hyscribe(
                String::from_utf8(hyscribe_testkit::unhex(fields[4])).unwrap(),
            ))
        } else {
            String::new()
        };
        let body = if embed {
            without_share_draws(reply.body.clone())
        } else {
            reply.body.clone()
        };
        let location = reply
            .headers
            .get("location")
            .map_or("", |v| v.to_str().unwrap());
        // Under a category base the old category path's feed is an
        // attachment's, and attachments are not routed.
        if fields[0].contains("|topics|") && path == "/category/uncategorized/feed/" {
            attachments += 1;
            continue;
        }
        let redirected = fields[2].starts_with('3') || reply.status.is_redirection();
        // The admin and the login under HyScribe's names.
        let expected = fields[3]
            .replace("/wp-admin/profile.php", "/hs-admin/profile")
            .replace("/wp-admin/", "/hs-admin/")
            .replace("/wp-login.php", "/hs-login");
        if redirected && (reply.status.as_str() != fields[2] || location != expected) {
            redirects.push(format!("{} {path} {}/{location}", fields[0], fields[3]));
            continue;
        }
        // Ours with WordPress's names, as the golden script hashed PHP's page,
        // which holds a users sitemap too while author archives are on.
        let named = as_wordpress(reply.body.clone());
        let ours = without_users_sitemap(named.clone());
        assert_eq!(named != ours, named.contains("<sitemapindex"), "{path}");
        let same = if embed {
            body == php
        } else if fields[4].is_empty() {
            ours.is_empty()
        } else {
            admin::tests::sha256(&ours) == fields[4]
        };
        if reply.status.as_str() != fields[2] || location != expected || !same {
            // PHP's page for the difference: the embed row's own, else the
            // page the golden script kept, if that file is there.
            let php = if embed {
                php
            } else {
                let kept = kept.get_or_insert_with(|| {
                    std::fs::read_to_string(kept_pages("pretty-pages")).unwrap_or_default()
                });
                let key = format!("{}\t{}\t", fields[0], fields[1]);
                kept.lines()
                    .find_map(|line| line.strip_prefix(&key))
                    .and_then(|rest| rest.rsplit('\t').next())
                    .map_or_else(String::new, |hex| {
                        as_hyscribe(String::from_utf8(hyscribe_testkit::unhex(hex)).unwrap())
                    })
            };
            let ours = &body;
            let at = ours
                .bytes()
                .zip(php.bytes())
                .position(|(a, b)| a != b)
                .unwrap_or(ours.len().min(php.len()));
            let from = at.saturating_sub(100);
            failures.push(format!(
                "{} {path} {}/{} {:?}/{:?}\n  php:  {:?}\n  ours: {:?}",
                fields[0],
                fields[2],
                reply.status.as_str(),
                fields[3],
                location,
                php.get(from..(at + 200).min(php.len())).unwrap_or_default(),
                ours.get(from..(at + 200).min(ours.len()))
                    .unwrap_or_default()
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "{} differ:\n{}",
        failures.len(),
        failures.join("\n")
    );
    assert_eq!(redirects.len(), 0, "{}", redirects.join("\n"));
    assert_eq!(attachments, 1);
    assert_eq!(golden.lines().count(), 923);
}

/// A dispatcher turning `wp_enable_random_content_redirect` off.
struct RandomOff;

impl hyscribe_model::hooks::Dispatch for RandomOff {
    fn attached(&self, hook: &str) -> bool {
        hook == "wp_enable_random_content_redirect"
    }
    fn filter(&self, _hook: &str, _value: Value, _args: &[Value]) -> Value {
        Value::Bool(false)
    }
    fn action(&self, _hook: &str, _args: &[Value]) {}
}

/// Every request of `reference/random/golden.sh`: the random content
/// redirects, their 404s and the searches sent on without `random`, under
/// the bases and settings of its setups.
#[tokio::test]
async fn random_content_matches_php() {
    use hyscribe_model::hooks::{Dispatch, scoped, within};
    let golden = include_str!("../tests/golden/random.tsv");
    let off: Arc<dyn Dispatch> = Arc::new(RandomOff);
    let mut failures = Vec::new();
    let mut sites: HashMap<&str, Arc<Site>> = HashMap::new();
    let mut redirects = 0;
    for line in golden.lines() {
        let fields: Vec<&str> = line.split('\t').collect();
        let turned_off = fields[0].ends_with("|off");
        if !sites.contains_key(fields[0]) {
            let mut site = Arc::into_inner(oracle_site().await)
                .unwrap()
                .with_author_archives(true);
            let setup: Vec<&str> = fields[0].split('|').collect();
            let mut options = vec![
                ("permalink_structure", setup[0]),
                ("category_base", setup[1]),
                ("tag_base", setup[2]),
            ];
            if !setup[3].is_empty() || !setup[4].is_empty() {
                options.extend([
                    ("page_on_front", setup[3]),
                    ("page_for_posts", setup[4]),
                    ("show_on_front", "page"),
                ]);
            }
            options.push(("wp_random_base", setup.get(5).copied().unwrap_or_default()));
            for (name, value) in options {
                Arc::make_mut(&mut site.options).insert(name.into(), value.as_bytes().to_vec());
            }
            if turned_off {
                scoped(&off, || site.build_rewriter());
            } else {
                site.build_rewriter();
            }
            sites.insert(fields[0], Arc::new(site));
        }
        let site = &sites[fields[0]];
        let path = String::from_utf8(hyscribe_testkit::unhex(fields[1])).unwrap();
        let reply = if turned_off {
            within(Some(off.clone()), request(site, "GET", &path)).await
        } else {
            request(site, "GET", &path).await
        };
        let header = |name: &str| reply.headers.get(name).map_or("", |v| v.to_str().unwrap());
        let sent = (
            reply.status.as_str(),
            header("location"),
            header("x-robots-tag"),
        );
        if sent != (fields[2], fields[3], fields[4]) {
            failures.push(format!(
                "{} {path} php {:?} ours {sent:?}",
                fields[0],
                (fields[2], fields[3], fields[4])
            ));
        }
        redirects += usize::from(reply.status.is_redirection());
    }
    assert!(
        failures.is_empty(),
        "{} differ:\n{}",
        failures.len(),
        failures.join("\n")
    );
    assert!(redirects > 200);
    assert_eq!(golden.lines().count(), 1134);
}

/// The 404 page of a path no rule matches keeps the `s` of its query in the
/// search form (`get_search_query()` reads the var on any page), escaped.
#[tokio::test(flavor = "multi_thread")]
async fn a_404_page_keeps_the_search_it_was_asked_with() {
    let mut site = Arc::into_inner(oracle_site().await).unwrap();
    Arc::make_mut(&mut site.options).insert(
        "permalink_structure".into(),
        b"/index.php/%postname%/".to_vec(),
    );
    site.build_rewriter();
    let site = Arc::new(site);
    let page = request(&site, "GET", "/random/?s=hello").await;
    assert_eq!(page.status, StatusCode::NOT_FOUND);
    assert!(page.body.contains(r#"value="hello""#));
    let page = request(&site, "GET", "/random/?s=%22%3Cb%3E").await;
    assert!(page.body.contains("value=\"&quot;&lt;b&gt;\""));
    let page = request(&site, "GET", "/random/").await;
    assert!(page.body.contains(r#"value="""#));
}

/// A random content request never leaves the site: whatever the search or
/// the path holds, the redirect goes to a URL of the site's own.
#[tokio::test]
async fn random_redirects_stay_on_the_site() {
    let mut site = Arc::into_inner(oracle_site().await).unwrap();
    Arc::make_mut(&mut site.options).insert("permalink_structure".into(), b"/%postname%/".to_vec());
    site.build_rewriter();
    let site = Arc::new(site);
    let home = site.home.clone();
    let hostile = [
        "/?random=1&s=http://evil.test/",
        "/?random=1&s=//evil.test/",
        "/?random=1&s=a%0d%0aLocation:%20http://evil.test/",
        "/random/?s=%5c%5cevil.test",
        "/random/?s=x&redirect_to=http://evil.test/",
        "/?random=1&s=x&p[]=http://evil.test/",
        "//evil.test/random/",
        "/random//evil.test/",
        "/random/category/http://evil.test/",
    ];
    for path in hostile {
        let reply = request(&site, "GET", path).await;
        let location = reply
            .headers
            .get("location")
            .map_or("", |v| v.to_str().unwrap());
        assert!(
            location.is_empty() || location.starts_with(&format!("{home}/")),
            "{path}: {location}"
        );
        assert!(!location.contains('\n'), "{path}: {location}");
    }
    // A post's own permalink is where a random request goes, and a visitor
    // is told nothing of how it was chosen.
    let reply = request(&site, "GET", "/random/").await;
    assert_eq!(reply.status, StatusCode::FOUND);
    assert_eq!(reply.headers["location"], format!("{home}/hello-world/"));
    assert_eq!(reply.headers["x-robots-tag"], "noindex, follow");
    assert_eq!(reply.headers["x-redirect-by"], "WordPress");
    assert!(
        reply.headers["cache-control"]
            .to_str()
            .unwrap()
            .contains("no-store")
    );
    // Only reads redirect: a POST is no random content request.
    let posted = request(&site, "POST", "/random/").await;
    assert_ne!(posted.status, StatusCode::FOUND);
}

/// The post types a random content request goes to follow PHP's: the
/// arguments an extension registers a type with decide whether it is
/// randomable (rows of PHP's own answer), and the type asked for is the one
/// of the request when `WP::parse_request()` leaves it, else `post`.
#[test]
fn random_post_types_follow_the_registration() {
    use hyscribe_phpser::{json_decode, parse_str};
    let golden = include_str!("../tests/golden/random-types.tsv");
    assert_eq!(golden.lines().count(), 18);
    for row in golden.lines().filter(|row| !row.starts_with("core:")) {
        let [args, queryable, randomable] = row.split('\t').collect::<Vec<_>>()[..] else {
            panic!("a row of three: {row}");
        };
        let value = json_decode(args.as_bytes()).unwrap();
        let (is_queryable, is_randomable) = crate::random::kind_of(&value);
        assert_eq!(
            (is_queryable, is_randomable),
            (queryable == "1", randomable == "1"),
            "{row}"
        );
    }
    let registered =
        |name: &str, args: &str| (name.to_string(), json_decode(args.as_bytes()).unwrap());
    let types = [
        registered("rnd_note", r#"{"public":true,"has_archive":true}"#),
        registered(
            "rnd_off",
            r#"{"public":true,"has_archive":true,"randomable":false}"#,
        ),
        registered("rnd_plain", r#"{"public":true}"#),
        registered("rnd_pg", r#"{"public":true,"randomable":true}"#),
        registered("rnd_hidden", r#"{"randomable":true}"#),
    ];
    let asked = |query: &str| {
        let get = parse_str(query.as_bytes());
        let map = get
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|(key, value)| {
                Some((
                    String::from_utf8(key.to_php_string()).ok()?,
                    String::from_utf8(value.as_bytes()?.to_vec()).ok()?,
                ))
            })
            .collect();
        crate::random::post_types(types.to_vec(), &map, &get)
    };
    // Each randomable type with a rewrite has a rule: `has_archive`'s slug, a
    // rewrite slug or its name, as PHP's rules of `/random/<slug>/` do.
    let more = [
        registered("rnd_slug", r#"{"public":true,"has_archive":"things"}"#),
        registered(
            "rnd_re",
            r#"{"public":true,"has_archive":true,"rewrite":{"slug":"notes"}}"#,
        ),
        registered(
            "rnd_no",
            r#"{"public":true,"has_archive":true,"rewrite":false}"#,
        ),
        registered(
            "rnd_x",
            r#"{"public":true,"has_archive":1,"rewrite":{"slug":5}}"#,
        ),
    ];
    let both: Vec<_> = types.iter().cloned().chain(more).collect();
    let ruled: Vec<(String, String)> = [
        ("rnd_note", "rnd_note"),
        ("rnd_pg", "rnd_pg"),
        ("rnd_hidden", "rnd_hidden"),
        ("rnd_slug", "things"),
        ("rnd_re", "notes"),
        ("rnd_x", "rnd_x"),
    ]
    .map(|(name, slug)| (name.to_string(), slug.to_string()))
    .to_vec();
    assert_eq!(crate::random::rule_types(both), ruled);
    // Rows of the oracle: `/?random=1&post_type=...`.
    assert_eq!(asked("random=1"), ["post"]);
    assert_eq!(asked("random=1&post_type=post"), ["post"]);
    assert_eq!(asked("random=1&post_type=rnd_note"), ["rnd_note"]);
    assert_eq!(asked("random=1&post_type=rnd_pg"), ["rnd_pg"]);
    assert!(asked("random=1&post_type=rnd_off").is_empty());
    assert!(asked("random=1&post_type=rnd_plain").is_empty());
    assert!(asked("random=1&post_type=attachment").is_empty());
    // A type that cannot be queried, or is not one, is dropped.
    for name in ["page", "any", "nonexistent", "rnd_hidden"] {
        assert_eq!(asked(&format!("random=1&post_type={name}")), ["post"]);
    }
    assert_eq!(
        asked("random=1&post_type[]=rnd_note&post_type[]=rnd_off"),
        ["rnd_note"]
    );
    assert_eq!(
        asked("random=1&post_type[]=rnd_note&post_type[]=post"),
        ["post", "rnd_note"]
    );
    assert_eq!(asked("random=1&post_type[]=page"), ["post"]);
    assert!(asked("random=1&post_type[]=rnd_off&post_type[]=attachment").is_empty());
}

/// Author archives are on in the oracle's answers above (`/random/author/admin/`
/// goes to a post of the author's); with `AUTHOR_ARCHIVES` off they are as
/// 404 as the author archive itself, whatever the request's other vars.
#[tokio::test]
async fn random_author_archives_follow_the_setting() {
    for archives in [true, false] {
        let mut site = Arc::into_inner(oracle_site().await)
            .unwrap()
            .with_author_archives(archives);
        let options = [
            ("permalink_structure", "/%postname%/"),
            ("wp_random_base", ""),
        ];
        for (name, value) in options {
            Arc::make_mut(&mut site.options).insert(name.into(), value.as_bytes().to_vec());
        }
        site.build_rewriter();
        let site = Arc::new(site);
        for path in [
            "/random/author/admin/",
            "/?random=1&author=1",
            "/?random=1&author_name=admin",
        ] {
            let reply = request(&site, "GET", path).await;
            if archives {
                assert_eq!(reply.status, StatusCode::FOUND, "{path}");
            } else {
                assert_eq!(reply.status, StatusCode::NOT_FOUND, "{path}");
                assert!(!reply.headers.contains_key("location"), "{path}");
            }
        }
    }
}

/// A pool of post IDs is kept for ten minutes, as the object cache group of
/// `wp_random_content_posts_pre_query()` keeps it, and one request at a time
/// looks up another.
#[tokio::test]
async fn random_pools_are_kept_and_looked_up_one_request_at_a_time() {
    use std::time::{Duration, Instant};
    let site = oracle_site().await;
    let pools = crate::random::Pools::default();
    let now = Instant::now();
    let later = |minutes: u64| now + Duration::from_secs(minutes * 60);
    let fresh = Duration::from_secs(600);
    let sparse = 10_000_000_000;
    let types = ["post".to_string()];
    let ask = |at: Instant| {
        let (db, pools, types) = (&site.db, &pools, &types);
        async move {
            crate::random::choose(db, pools, (PostQuery::default(), types), sparse, at)
                .await
                .map(|post| post.id)
        }
    };
    // The ID drawn is not a post: every post is read for a pool.
    assert_eq!(ask(now).await, Some(1));
    let keys = pools.keys();
    assert_eq!(keys.len(), 1);
    let key = &keys[0];
    assert_eq!(pools.pool(key, now), Some((vec![1], true)));
    // A fresh pool with no post in it is the archive having none.
    pools.set(key.clone(), Vec::new(), (now, fresh));
    assert_eq!(ask(later(9)).await, None);
    // One that has no eligible post is looked up anew.
    pools.set(key.clone(), vec![9_999_999], (now, fresh));
    assert_eq!(ask(now).await, Some(1));
    assert_eq!(pools.pool(key, now), Some((vec![1], true)));
    // Once it is ten minutes old it is looked up anew too, and this
    // request holds the lock meanwhile and leaves none.
    pools.set(key.clone(), Vec::new(), (now, fresh));
    assert_eq!(ask(later(11)).await, Some(1));
    assert!(pools.lock(key, later(11)));
    pools.unlock_for_tests(key);
    // With another request looking one up, the old pool is used.
    pools.set(key.clone(), vec![9_999_999, 1], (now, fresh));
    assert!(pools.lock(key, later(11)));
    assert_eq!(ask(later(11)).await, Some(1));
    // Its own, empty, is the archive having no post, and one with no
    // eligible post is looked up regardless.
    pools.set(key.clone(), Vec::new(), (now, fresh));
    assert_eq!(ask(later(11)).await, None);
    pools.set(key.clone(), vec![9_999_999], (now, fresh));
    assert_eq!(ask(later(11)).await, Some(1));
    // Over an hour on, no pool is left, and too many are not kept.
    assert_eq!(pools.pool(key, later(72)), None);
    for at in 0..1100 {
        pools.set(format!("k{at}"), vec![at], (now, fresh));
    }
    assert!(pools.keys().len() < 1100);
    // A pool is fresh until the second it expires, then looked up anew.
    let aged = crate::random::Pools::default();
    let query = PostQuery::default;
    crate::random::choose(&site.db, &aged, (query(), &types), sparse, now).await;
    let aged_key = aged.keys().remove(0);
    aged.set(aged_key, Vec::new(), (now, fresh));
    let found = crate::random::choose(&site.db, &aged, (query(), &types), 3, later(10)).await;
    assert_eq!(found.map(|post| post.id), Some(1));
    let early = crate::random::choose(&site.db, &aged, (query(), &types), 3, later(9)).await;
    assert!(early.is_none());
    // A pool is kept for an hour to the second, and at 1000 pools all go.
    let kept = crate::random::Pools::default();
    let hour = std::time::Duration::from_secs(3600);
    kept.set("old".into(), vec![1], (now, fresh));
    assert!(
        kept.pool("old", now + hour - std::time::Duration::from_secs(1))
            .is_some()
    );
    assert!(kept.pool("old", now + hour).is_none());
    kept.set(
        "new".into(),
        vec![2],
        (now + hour - std::time::Duration::from_secs(1), fresh),
    );
    assert_eq!(kept.keys().len(), 2);
    kept.set("newer".into(), vec![3], (now + hour, fresh));
    let mut left = kept.keys();
    left.sort();
    assert_eq!(left, ["new", "newer"]);
    // A lock is held a minute from when it was taken, whoever asks again.
    let locks = crate::random::Pools::default();
    let second = std::time::Duration::from_secs(1);
    assert!(locks.lock("a", now));
    assert!(!locks.lock("a", now + 59 * second));
    assert!(locks.lock("a", now + 60 * second));
    // Past the most locks held, a lookup takes none, and the locks held and
    // the pools kept stay.
    let held = crate::random::Pools::default();
    held.set("real".into(), vec![1], (now, fresh));
    assert!(held.lock_within("a", now, 2) && held.lock_within("b", now, 2));
    assert!(!held.lock_within("c", now, 2));
    assert!(!held.lock_within("a", now, 2));
    assert!(!held.lock_within("c", now + 30 * second, 2));
    assert_eq!(held.keys(), ["real"]);
    assert_eq!(held.pool("real", now), Some((vec![1], true)));
    held.unlock_for_tests("a");
    assert!(held.lock_within("c", now + 30 * second, 2));
    assert!(!held.lock_within("c", now + 31 * second, 2));
    assert!(held.lock_within("d", now + 60 * second, 2));
    let many = crate::random::Pools::default();
    for at in 0..1100 {
        many.set(format!("k{at}"), vec![at], (now, fresh));
    }
    assert_eq!(many.keys().len(), 100);
    // An archive of no posts at all is remembered as such.
    let none = || PostQuery {
        include: Some(vec![9_999_999]),
        ..PostQuery::default()
    };
    let pools = crate::random::Pools::default();
    let types = ["post".to_string()];
    for _ in 0..2 {
        let found = crate::random::choose(&site.db, &pools, (none(), &types), sparse, now).await;
        assert!(found.is_none());
    }
    assert_eq!(pools.keys().len(), 1);
}

/// Where the lookup finds nothing among the IDs it draws, it reads the
/// posts in random order, and with no post there is none.
#[tokio::test]
async fn random_choices_fall_back_to_reading_all_posts() {
    let site = oracle_site().await;
    let query = || PostQuery::default();
    let post = ["post".to_string()];
    let pools = crate::random::Pools::default();
    let now = std::time::Instant::now();
    let sparse =
        crate::random::choose(&site.db, &pools, (query(), &post), 10_000_000_000, now).await;
    assert_eq!(sparse.map(|post| post.id), Some(1));
    let dense = crate::random::choose(&site.db, &pools, (query(), &post), 3, now).await;
    assert_eq!(dense.map(|post| post.id), Some(1));
    // An archive that allows no ID has no post to go to.
    let none = PostQuery {
        include: Some(vec![9_999_999]),
        ..query()
    };
    assert!(
        crate::random::choose(&site.db, &pools, (none, &post), 3, now)
            .await
            .is_none()
    );
    // Few more IDs than the sample holds: a draw met again is made anew.
    let mut close = crate::random::sample_ids(51);
    close.sort_unstable();
    close.dedup();
    assert_eq!(close.len(), 50);
    let ids = crate::random::sample_ids(1000);
    assert_eq!(ids.len(), 50);
    let mut sorted = ids.clone();
    sorted.sort_unstable();
    sorted.dedup();
    assert_eq!(sorted.len(), 50);
    assert!(ids.iter().all(|id| (1..=1000).contains(id)));
    assert_eq!(crate::random::sample_ids(3), [1, 2, 3]);
    assert_eq!(crate::random::sample_ids(0), [1]);
    assert!(crate::random::pick(Vec::new()).is_none());
    let hello = site.db.post(1).await.unwrap().unwrap();
    assert_eq!(
        crate::random::pick(vec![hello]).map(|post| post.id),
        Some(1)
    );
    // A sample is 50 posts at most, among the IDs an archive limits to.
    let one = PostQuery {
        limit: 1,
        include: Some(vec![2, 3]),
        ..PostQuery::default()
    };
    let sample = crate::random::sampled(&one, vec![1, 2]);
    assert_eq!((sample.limit, sample.include), (50, Some(vec![2])));
    let all = crate::random::sampled(&PostQuery::default(), vec![1, 2]);
    assert_eq!(all.include, Some(vec![1, 2]));
    // A pool of no eligible post is kept empty unless it holds the most.
    let pool = |len: u64| (1..=len).collect::<Vec<_>>();
    assert!(crate::random::kept(pool(999), false).is_empty());
    assert_eq!(crate::random::kept(pool(1000), false).len(), 1000);
    assert_eq!(crate::random::kept(pool(1001), false).len(), 1001);
    assert_eq!(crate::random::kept(pool(5), true).len(), 5);
}

/// Without author archives a random author request is a 404, and a
/// request for random content of another kind is the page it would be.
#[tokio::test]
async fn random_requests_of_other_kinds_are_what_they_are() {
    let mut site = Arc::into_inner(oracle_site().await).unwrap();
    Arc::make_mut(&mut site.options).insert("permalink_structure".into(), b"/%postname%/".to_vec());
    site.build_rewriter();
    let site = Arc::new(site);
    let author = request(&site, "GET", "/random/author/admin/").await;
    assert_eq!(author.status, StatusCode::NOT_FOUND);
    let page = request(&site, "GET", "/sample-page/?random=1").await;
    assert_eq!(page.status, StatusCode::OK);
    let head = request(&site, "HEAD", "/random/").await;
    assert_eq!(head.status, StatusCode::FOUND);
    // Only reads are sent from a search: a POST goes on as it was.
    let posted = request(&site, "POST", "/?s=a&random=1").await;
    assert_ne!(posted.status, StatusCode::MOVED_PERMANENTLY);
    // A search that asks for random content by other means than the URL has
    // nothing to remove from it, so it is no redirect.
    let query = HashMap::from([("random".into(), "1".into()), ("s".into(), "a".into())]);
    let uri = Uri::from_static("/?s=a");
    let found = crate::random::request(&site, &uri, &query, true).await;
    assert!(found.unwrap().is_none());
}

tokio::task_local! {
    /// The time `now()` gives a request answered inside its scope.
    pub(crate) static PINNED_NOW: i64;
}

/// Noon UTC of the day `reference/pages/golden.sh` recorded the hashes of
/// a list, from its `.clock` file's text.
pub(crate) fn recorded_at(clock: &str) -> i64 {
    clock.trim().parse().unwrap()
}

/// The clock of `pages-ttd.tsv`.
fn ttd_recorded_at() -> i64 {
    recorded_at(include_str!("../tests/golden/pages-ttd.clock"))
}

/// A pinned time is what a request reads inside its scope, the clock's
/// outside it, whatever day the clock shows.
#[tokio::test]
async fn a_pinned_time_is_read_only_inside_its_scope() {
    let seconds = || {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs() as i64
    };
    let before = seconds();
    assert_eq!(PINNED_NOW.scope(7, async { now() }).await, 7);
    let outside = now();
    assert!((before..=seconds()).contains(&outside));
}

/// The pages `reference/pages/golden.sh` keeps for reading the differences
/// of a hashed list.
fn kept_pages(list: &str) -> String {
    format!(
        "{}/../../target/pages/{list}.tsv",
        env!("CARGO_MANIFEST_DIR")
    )
}

/// The site of `database` over PHP's oracle address with the options of
/// `named` (a query string of `name=value` pairs, those starting with `_` the
/// golden script's own), as `reference/pages/options.php` serves them.
async fn site_with_options(database: &str, named: &str) -> Site {
    let config = Database {
        name: database.into(),
        ..fixture_config()
    };
    let db = Db::connect(&config).await.unwrap();
    let oracle = Some("http://127.0.0.1:8081".to_string());
    let site = Site::load(db, oracle.clone(), oracle).await.unwrap();
    let mut site = site.with_author_archives(true);
    // Names from `_` are the golden script's, not options.
    let options = named.split('&').filter_map(|o| o.split_once('='));
    for (name, value) in options.filter(|(name, _)| !name.starts_with('_')) {
        let value = hyscribe_phpser::urldecode(value.as_bytes());
        if name == "home" {
            site.home = String::from_utf8(value.clone()).unwrap();
        }
        Arc::make_mut(&mut site.options).insert(name.into(), value);
    }
    // The theme a `stylesheet` option names, as every request's reload picks it.
    if let Some(stylesheet) = site.options.get("stylesheet") {
        let slug = hyscribe_render::theme::resolve(&String::from_utf8_lossy(stylesheet));
        site.theme = site.styled_theme(slug).await.unwrap();
    }
    // `options.php` declines the fallback post unless `_fallback` is set.
    if !named
        .split('&')
        .any(|option| option.starts_with("_fallback="))
    {
        site.hooks = Arc::new(NoFallback);
    }
    site.build_rewriter();
    site
}

/// Each request of a `reference/pages/golden.sh` list over `database`,
/// served with the options it names, against PHP's status, location and
/// page, or with `hashed` (a list's name and the time it was recorded at)
/// the page's hash, the page itself in `kept_pages`.
/// The requests of `known`, `options<TAB>path<TAB>why` lines, still differ.
/// Author archives are on, as PHP serves them (`AUTHOR_ARCHIVES`).
async fn assert_listed_pages(
    database: &str,
    golden: &str,
    hashed: Option<(&str, i64)>,
    known: &str,
) {
    let known: Vec<(&str, &str)> = known
        .lines()
        .map(|line| {
            let mut fields = line.split('\t');
            (fields.next().unwrap(), fields.next().unwrap())
        })
        .collect();
    let mut sites: HashMap<String, Arc<Site>> = HashMap::new();
    let (mut failures, mut kept) = (Vec::new(), None);
    for line in golden.lines() {
        let fields: Vec<&str> = line.split('\t').collect();
        // An option named `_cookie` is the cookies the request sends.
        let mut cookie = String::new();
        let mut named = Vec::new();
        for pair in fields[0].split('&').filter(|pair| !pair.is_empty()) {
            match pair.strip_prefix("_cookie=") {
                Some(value) => {
                    cookie =
                        String::from_utf8(hyscribe_phpser::urldecode(value.as_bytes())).unwrap();
                }
                None => named.push(pair),
            }
        }
        let named = named.join("&");
        if !sites.contains_key(&named) {
            let site = site_with_options(database, &named).await;
            // Feeds and nothing else are fetched, from the test site.
            let pages = Arc::new(crate::rest::tests::url_details::Pages::default());
            let client = hyscribe_fetch::Client::new(
                hyscribe_fetch::RootCertStore::empty(),
                pages,
                Arc::new(()),
            );
            let site = site
                .with_fetch(Some(client))
                .with_feed_hosts(&["pages.test".to_string()]);
            sites.insert(named.clone(), Arc::new(site));
        }
        let path = String::from_utf8(hyscribe_testkit::unhex(fields[1])).unwrap();
        // Each request is a page of its own, with its own count of fetches.
        let site = Site {
            fetches: Arc::default(),
            ..(*sites[&named]).clone()
        };
        let app = router(Arc::new(site));
        // Hashes were recorded on one day: the calendar's today, among others.
        let request = answer_with(app, "GET", &path, &cookie);
        let reply = match hashed {
            Some((_, clock)) => PINNED_NOW.scope(clock, request).await,
            None => request.await,
        };
        let location = reply
            .headers
            .get("location")
            .map_or("", |v| v.to_str().unwrap());
        let php = |hex: &str| as_hyscribe(String::from_utf8(hyscribe_testkit::unhex(hex)).unwrap());
        let same = if hashed.is_some() {
            // A page with the gallery of `orderby="rand"` is compared by its
            // items in any order, nothing else loosened.
            let (hash, page) = match fields[4].strip_prefix("unshuffled:") {
                Some(hash) => {
                    let page = as_wordpress(reply.body.clone());
                    let sorted = hyscribe_testkit::unshuffle::unshuffle(page.as_bytes());
                    (hash, String::from_utf8(sorted).unwrap())
                }
                None => (fields[4], as_wordpress(reply.body.clone())),
            };
            admin::tests::sha256(&page) == hash
        } else {
            php(fields[4]) == reply.body
        };
        // The sixth column, where a list has it, is `X-Redirect-By`.
        let redirect_by = reply
            .headers
            .get("x-redirect-by")
            .map_or("", |v| v.to_str().unwrap());
        let same = same
            && reply.status.as_str() == fields[2]
            && location == fields[3]
            && fields.get(5).is_none_or(|by| *by == redirect_by);
        let listed = known
            .iter()
            .any(|(options, listed)| *options == fields[0] && *listed == path);
        if listed {
            if same {
                failures.push(format!("{} {path} matches: no longer known", fields[0]));
            }
        } else if !same {
            let page = if let Some((list, _)) = hashed {
                let kept: &String = kept.get_or_insert_with(|| {
                    std::fs::read_to_string(kept_pages(list)).unwrap_or_default()
                });
                let key = format!("{}\t{}\t", fields[0], fields[1]);
                let line = kept.lines().find_map(|l| l.strip_prefix(&key));
                line.and_then(|l| l.rsplit('\t').next())
                    .map_or_else(String::new, php)
            } else {
                php(fields[4])
            };
            // A page kept by hash has no PHP page to compare with, so the
            // first failures give the page itself, for a failure that a
            // rerun does not repeat.
            let shown = if hashed.is_some() && failures.len() < 3 {
                let hash = admin::tests::sha256(&as_wordpress(reply.body.clone()));
                format!("sha256 {hash}, recorded {}\n{}", fields[4], reply.body)
            } else {
                first_difference(&page, &reply.body)
            };
            failures.push(format!(
                "{} {path} {}/{} {:?}/{location:?} {shown}",
                fields[0],
                fields[2],
                reply.status.as_str(),
                fields[3],
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "{} differ:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

/// The default install's requests of `reference/pages/default.list`: query
/// variants, previews as a visitor, comment pages, and redirects of slashes
/// and case under plain and pretty permalinks, and a bad preview nonce, which
/// PHP refuses on every request (`_show_post_preview()`). Nothing differs.
#[tokio::test]
async fn listed_pages_match_php() {
    let golden = include_str!("../tests/golden/pages-default.tsv");
    let known = include_str!("../tests/golden/pages-default-known.tsv");
    assert_listed_pages("wordpress", golden, None, known).await;
    assert_eq!(golden.lines().count(), 141);
}

/// The Theme Test Data fixture's requests of `reference/pages/ttd.list`,
/// which `reference/pages/ttd-list.sh` builds from its database: every
/// post, page, attachment and archive, searches, feeds, comment pages and
/// both kinds of front page, by hash, as the fixture's content is not ours
/// to commit, loaded into `wordpress_saves` with the terms of one name told
/// apart (`reference/pages/ttd-ties.sql`), as MariaDB orders them
/// differently from run to run. The known differences name what is not
/// ported: oEmbed, image loading priorities, the player of an attachment
/// page for audio, the navigation fallback from a classic menu. The RSS
/// blocks read the test site both sides fetch from, and the gallery
/// `orderby="rand"`, which no two runs repeat, is compared by its items in
/// any order.
#[tokio::test(flavor = "multi_thread")]
async fn theme_test_data_pages_match_php() {
    let golden = include_str!("../tests/golden/pages-ttd.tsv");
    let known = include_str!("../tests/golden/pages-ttd-known.tsv");
    assert_ttd_pages("ttd", golden, ttd_recorded_at(), known).await;
}

/// The requests of a Theme Test Data list `list` recorded at `clock`, by
/// hash: 747 requests are listed.
async fn assert_ttd_pages(list: &str, golden: &str, clock: i64, known: &str) {
    let _saves = admin::tests::SAVES.lock().await;
    let db = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_config()
    };
    let dump = std::fs::read_to_string(hyscribe_testkit::writes::THEME_TEST_DATA).unwrap();
    hyscribe_testkit::writes::load_theme_test_data(&db, &dump)
        .await
        .unwrap();
    hyscribe_testkit::writes::point_feeds_at_test_site(&db)
        .await
        .unwrap();
    let hashed = Some((list, clock));
    assert_listed_pages(hyscribe_testkit::saves::name(), golden, hashed, known).await;
    assert_eq!(golden.lines().count(), 747);
}

/// The lists of a bundled theme, which `reference/pages/theme-list.sh`
/// builds from the default theme's: the default install's pages and the
/// Theme Test Data's, both by hash, with the theme's own known differences
/// (`pages-default-<short>-known.tsv`), none left.
macro_rules! theme_pages {
    ($default:ident, $ttd:ident, $short:literal, $count:literal) => {
        #[tokio::test]
        async fn $default() {
            let list = concat!("default-", $short);
            let golden = include_str!(concat!("../tests/golden/pages-default-", $short, ".tsv"));
            let known = include_str!(concat!(
                "../tests/golden/pages-default-",
                $short,
                "-known.tsv"
            ));
            let clock = recorded_at(include_str!(concat!(
                "../tests/golden/pages-default-",
                $short,
                ".clock"
            )));
            let hashed = Some((list, clock));
            assert_listed_pages("wordpress", golden, hashed, known).await;
            assert_eq!(golden.lines().count(), $count);
        }

        #[tokio::test(flavor = "multi_thread")]
        async fn $ttd() {
            let golden = include_str!(concat!("../tests/golden/pages-ttd-", $short, ".tsv"));
            let known = include_str!(concat!("../tests/golden/pages-ttd-", $short, "-known.tsv"));
            let clock = recorded_at(include_str!(concat!(
                "../tests/golden/pages-ttd-",
                $short,
                ".clock"
            )));
            assert_ttd_pages(concat!("ttd-", $short), golden, clock, known).await;
        }
    };
}

// Ipsum, WordPress 7.2's default theme.
theme_pages!(
    ipsum_default_pages_match_php,
    ipsum_theme_test_data_pages_match_php,
    "ipsum",
    141
);
theme_pages!(
    twenty_twenty_four_default_pages_match_php,
    twenty_twenty_four_theme_test_data_pages_match_php,
    "tt4",
    141
);
theme_pages!(
    twenty_twenty_three_default_pages_match_php,
    twenty_twenty_three_theme_test_data_pages_match_php,
    "tt3",
    141
);
theme_pages!(
    twenty_twenty_two_default_pages_match_php,
    twenty_twenty_two_theme_test_data_pages_match_php,
    "tt2",
    141
);
// The fixture child of Twenty Twenty-Five (10.3), built into the tests only.
theme_pages!(
    child_default_pages_match_php,
    child_theme_test_data_pages_match_php,
    "child",
    141
);

/// A visitor's page view over the Theme Test Data, which has classic menus
/// and no `wp_navigation` post, in primary mode: the navigation block's
/// fallback shows the newest classic menu and writes the post PHP writes
/// for it, once (the write itself is the oracle's `navigation-fallback-*`).
#[tokio::test(flavor = "multi_thread")]
async fn a_page_view_writes_the_classic_menu_fallback() {
    use sqlx::Connection;
    let _saves = admin::tests::SAVES.lock().await;
    let db = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_config()
    };
    let dump = std::fs::read_to_string(hyscribe_testkit::writes::THEME_TEST_DATA).unwrap();
    hyscribe_testkit::writes::load_theme_test_data(&db, &dump)
        .await
        .unwrap();
    let oracle = Some("http://127.0.0.1:8081".to_string());
    let site = Site::load(Db::connect(&db).await.unwrap(), oracle.clone(), oracle)
        .await
        .unwrap();
    let writer = hyscribe_db::Writer::open(&db, hyscribe_config::Mode::Primary).await;
    let site = Arc::new(site.with_writer(writer.unwrap()));
    let options = sqlx::mysql::MySqlConnectOptions::new()
        .host(&db.host)
        .port(db.port)
        .database(&db.name)
        .username(&db.user)
        .password(db.password.expose());
    let mut conn = sqlx::MySqlConnection::connect_with(&options).await.unwrap();
    let posts = "SELECT CONCAT_WS('|', post_author, post_status, post_title, post_name, \
        post_content) FROM wp_posts WHERE post_type = 'wp_navigation'";
    for visit in 0..2 {
        let reply = request(&site, "GET", "/").await;
        assert_eq!(reply.status, StatusCode::OK);
        assert!(
            reply
                .body
                .contains("<span class=\"wp-block-navigation-item__label\">twitter.com</span>")
        );
        let written: Vec<String> = sqlx::query_scalar(posts)
            .fetch_all(&mut conn)
            .await
            .unwrap();
        // The first view wrote the one post; the second found it.
        assert_eq!(written.len(), 1, "view {visit}");
        let content = "<!-- wp:navigation-link {\"className\":\" menu-item menu-item-type-custom menu-item-object-custom\"";
        let label = "\"label\":\"twitter.com\"";
        assert!(written[0].starts_with(&format!("0|publish|Social menu|social-menu|{content}")));
        assert!(written[0].contains(label), "{}", written[0]);
    }
}

/// The theme a request is served with is the one the `stylesheet` option
/// names as the database has it now, an unknown one falling back to the
/// default theme, whose bundled files are all served.
#[tokio::test(flavor = "multi_thread")]
async fn the_stylesheet_option_picks_the_theme() {
    use sqlx::Connection;
    let _saves = admin::tests::SAVES.lock().await;
    let db = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_config()
    };
    hyscribe_testkit::writes::load_default_install(&db)
        .await
        .unwrap();
    let options = sqlx::mysql::MySqlConnectOptions::new()
        .host(&db.host)
        .port(db.port)
        .database(&db.name)
        .username(&db.user)
        .password(db.password.expose());
    let mut conn = sqlx::MySqlConnection::connect_with(&options).await.unwrap();
    let mut site = Site::load(Db::connect(&db).await.unwrap(), None, None)
        .await
        .unwrap();
    assert_eq!(site.theme.slug(), "twentytwentyfive");
    let update = "UPDATE wp_options SET option_value = ? WHERE option_name = 'stylesheet'";
    for (stylesheet, served) in [
        ("twentytwentyfour", "twentytwentyfour"),
        ("twentytwentythree", "twentytwentythree"),
        ("twentytwentytwo", "twentytwentytwo"),
        ("missing", "ipsum"),
        ("twentytwentyfour", "twentytwentyfour"),
    ] {
        sqlx::query(update)
            .bind(stylesheet)
            .execute(&mut conn)
            .await
            .unwrap();
        saves_changed();
        site = site.reloaded().await.unwrap();
        assert_eq!(site.theme.slug(), served);
    }
    let site = Arc::new(site);
    let page = request(&site, "GET", "/").await;
    assert!(page.body.contains("wp-theme-twentytwentyfour"));
}

/// A visitor's page view over the default install, which has no classic
/// menu and no `wp_navigation` post, in primary mode: the navigation block's
/// fallback writes the page list post PHP writes (`create_default_fallback()`,
/// the oracle's `navigation-fallback-default`), once.
#[tokio::test(flavor = "multi_thread")]
async fn a_page_view_writes_the_default_fallback() {
    use sqlx::Connection;
    let _saves = admin::tests::SAVES.lock().await;
    let db = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_config()
    };
    hyscribe_testkit::writes::load_default_install(&db)
        .await
        .unwrap();
    let delete = "DELETE FROM wp_posts WHERE post_type = 'wp_navigation'";
    let options = sqlx::mysql::MySqlConnectOptions::new()
        .host(&db.host)
        .port(db.port)
        .database(&db.name)
        .username(&db.user)
        .password(db.password.expose());
    let mut conn = sqlx::MySqlConnection::connect_with(&options).await.unwrap();
    sqlx::query(delete).execute(&mut conn).await.unwrap();
    saves_changed();
    let oracle = Some("http://127.0.0.1:8081".to_string());
    let site = Site::load(Db::connect(&db).await.unwrap(), oracle.clone(), oracle)
        .await
        .unwrap();
    let writer = hyscribe_db::Writer::open(&db, hyscribe_config::Mode::Primary).await;
    let site = Arc::new(site.with_writer(writer.unwrap()));
    let posts = "SELECT CONCAT_WS('|', post_author, post_status, post_title, post_name, \
        post_content) FROM wp_posts WHERE post_type = 'wp_navigation'";
    // A view out of time read no menus, which is not that there are none.
    let late = Arc::clone(&site);
    tokio::task::spawn_blocking(move || {
        use hyscribe_render::site::Site as _;
        let mut reads = reads::Reads::new(&late, tokio::runtime::Handle::current());
        reads.wait_until(std::time::Instant::now());
        reads.insert_navigation_fallback(b"Main", b"navigation", b"");
    })
    .await
    .unwrap();
    let written: Vec<String> = sqlx::query_scalar(posts)
        .fetch_all(&mut conn)
        .await
        .unwrap();
    assert!(written.is_empty(), "{written:?}");
    for visit in 0..2 {
        let reply = request(&site, "GET", "/").await;
        assert_eq!(reply.status, StatusCode::OK);
        assert!(reply.body.contains("wp-block-page-list"));
        let written: Vec<String> = sqlx::query_scalar(posts)
            .fetch_all(&mut conn)
            .await
            .unwrap();
        // The first view wrote the one post; the second found it.
        let expected = "0|publish|Main|navigation|<!-- wp:page-list /-->";
        assert_eq!(written, [expected], "view {visit}");
    }
}

/// `wp_navigation_should_create_fallback` returning false, as the page
/// goldens' `options.php` has it unless a request sets `_fallback`.
#[derive(Debug)]
pub(crate) struct NoFallback;

impl hyscribe_render::site::Hooks for NoFallback {
    fn wp_navigation_should_create_fallback(&self, _create: bool) -> bool {
        false
    }
}

/// The pages of `reference/pages/site-edits.list` over the site editor's
/// saves as PHP wrote them (`reference/site-edits/content.sql`): edited
/// templates and template parts, a custom template, global styles and a
/// navigation menu, in `wordpress_saves`.
#[tokio::test(flavor = "multi_thread")]
async fn edited_site_pages_match_php() {
    use sqlx::Connection;
    let _saves = admin::tests::SAVES.lock().await;
    let db = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_config()
    };
    hyscribe_testkit::writes::load_default_install(&db)
        .await
        .unwrap();
    let options = sqlx::mysql::MySqlConnectOptions::new()
        .host(&db.host)
        .port(db.port)
        .database(&db.name)
        .username(&db.user)
        .password(db.password.expose());
    let mut conn = sqlx::MySqlConnection::connect_with(&options).await.unwrap();
    let edits = include_str!("../../../reference/site-edits/content.sql");
    sqlx::raw_sql(sqlx::AssertSqlSafe(edits))
        .execute(&mut conn)
        .await
        .unwrap();
    saves_changed();
    let golden = include_str!("../tests/golden/pages-site-edits.tsv");
    assert_listed_pages(hyscribe_testkit::saves::name(), golden, None, "").await;
    assert_eq!(golden.lines().count(), 12);
    // Options without posts: the global styles post cannot be read.
    let broken = "CREATE TABLE broken_options AS SELECT * FROM wp_options";
    sqlx::raw_sql(broken).execute(&mut conn).await.unwrap();
    saves_changed();
    let config = Database {
        prefix: hyscribe_config::Prefix::new("broken_").unwrap(),
        ..db
    };
    let site = Site::load(Db::connect(&config).await.unwrap(), None, None).await;
    let drop = "DROP TABLE broken_options";
    sqlx::raw_sql(drop).execute(&mut conn).await.unwrap();
    saves_changed();
    assert!(site.is_err());
}

/// A site not at the oracle's address: the 404 page's bundled theme image
/// is under the site's own URL, not the exported one.
#[tokio::test(flavor = "multi_thread")]
async fn bundled_pattern_urls_follow_the_site() {
    let own = "http://127.0.0.1:8180";
    let site = site_at(Some(own), Some(own)).await;
    let reply = request(&site, "GET", "/?p=999999").await;
    assert_eq!(reply.status, StatusCode::NOT_FOUND);
    let image = format!("{own}/wp-content/themes/twentytwentyfive/assets/images/404-image.webp");
    assert!(reply.body.contains(&image), "{}", reply.body);
    assert!(!reply.body.contains("127.0.0.1:8081"));
}

/// The pages of `reference/pages/folder.list` for a home URL in a folder,
/// with plain and pretty permalinks: the canonical redirects keep the
/// folder once, in `wordpress_saves`.
#[tokio::test(flavor = "multi_thread")]
async fn folder_pages_match_php() {
    let _saves = admin::tests::SAVES.lock().await;
    let db = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_config()
    };
    hyscribe_testkit::writes::load_default_install(&db)
        .await
        .unwrap();
    let golden = include_str!("../tests/golden/pages-folder.tsv");
    assert_listed_pages(hyscribe_testkit::saves::name(), golden, None, "").await;
    assert_eq!(golden.lines().count(), 38);
    // The canonical address itself is served, as PHP does (its body names
    // the oracle's root content URL, so it is not in the golden).
    let home = "http://127.0.0.1:8180/blog";
    let site = site_at(Some(home), Some(home)).await;
    assert_eq!(request(&site, "GET", "/blog/").await.status, StatusCode::OK);
    let reply = request(&site, "GET", "/blog").await;
    assert_eq!(reply.headers["location"], format!("{home}/"));
    // A page on the front takes the slash too, none without a page chosen.
    for (page, status) in [("2", StatusCode::MOVED_PERMANENTLY), ("0", StatusCode::OK)] {
        let db = Db::connect(&fixture_config()).await.unwrap();
        let mut site = Site::load(db, Some(home.into()), Some(home.into()))
            .await
            .unwrap();
        Arc::make_mut(&mut site.options).insert("show_on_front".into(), b"page".to_vec());
        Arc::make_mut(&mut site.options).insert("page_on_front".into(), page.into());
        assert_eq!(
            request(&Arc::new(site), "GET", "/blog").await.status,
            status
        );
    }
}

/// A home URL in a folder: login, admin, loaders and bundled files answer
/// under the folder, and nothing outside it or beside it reaches them.
#[tokio::test(flavor = "multi_thread")]
async fn folder_site_serves_its_own_files() {
    let home = "http://127.0.0.1:8180/blog";
    let site = site_at(Some(home), Some(home)).await;
    let get = |uri: &'static str| request(&site, "GET", uri);
    let login = get("/blog/hs-login").await;
    assert_eq!(login.status, StatusCode::OK);
    assert!(login.body.contains(&format!("{home}/hs-login")));
    let script = "/blog/wp-includes/js/jquery/jquery.min.js";
    let reply = get(script).await;
    assert_eq!(reply.status, StatusCode::OK);
    assert!(
        reply.headers["content-type"]
            .to_str()
            .unwrap()
            .contains("javascript")
    );
    // 7.2 concatenates nothing: the loader is Gone, under the folder too.
    let styles = get("/blog/hs-admin/load-styles?c=0&load[]=dashicons").await;
    assert_eq!(styles.status, StatusCode::GONE);
    let admin = get("/blog/hs-admin/").await;
    assert_eq!(admin.status, StatusCode::FOUND);
    assert!(
        admin.headers["location"]
            .to_str()
            .unwrap()
            .starts_with(&format!("{home}/hs-login"))
    );
    let redirect = get("/blog/wp-login.php?x=1").await;
    assert_eq!(redirect.status, StatusCode::TEMPORARY_REDIRECT);
    assert_eq!(redirect.headers["location"], format!("{home}/hs-login?x=1"));
    let rest = get("/blog/wp-json/").await;
    assert_eq!(rest.status, StatusCode::OK);
    // Outside the folder, beside it, doubled, climbing out and encoded:
    // none of them is a login form, a script or an admin screen.
    for uri in [
        "/hs-login",
        "/blogs/hs-login",
        "/blog/blog/hs-login",
        "/blog/../hs-login",
        "/blog%2Fhs-login",
        "/blog/hs-login/../x",
        "/wp-includes/js/jquery/jquery.min.js",
        "/blogs/wp-includes/js/jquery/jquery.min.js",
        "/blog/blog/wp-includes/js/jquery/jquery.min.js",
        "/blog/wp-includes/../wp-config.php",
        "/blog/wp-includes/%2e%2e/%2e%2e/wp-config.php",
        "/blog%2Fwp-includes/js/jquery/jquery.min.js",
        "/hs-admin/load-styles?c=0&load[]=dashicons",
        "/blogs/hs-admin/load-styles?c=0&load[]=dashicons",
        "/hs-admin/",
        "/blogs/hs-admin/",
        "/blog/blog/hs-admin/",
        "/hs-login.php",
        "/wp-login.php",
        "/wp-admin/",
    ] {
        let reply = get(uri).await;
        // Plain permalinks answer any path with the home page, so a 200 is
        // fine as long as it is not a file, a form or an admin redirect.
        let kind = reply
            .headers
            .get("content-type")
            .map_or("", |v| v.to_str().unwrap());
        let sent = reply
            .headers
            .get("location")
            .map_or("", |v| v.to_str().unwrap());
        assert!(
            !kind.contains("javascript")
                && !kind.contains("css")
                && !reply.body.contains("id=\"loginform\"")
                && !sent.contains("hs-login?redirect_to"),
            "{uri}"
        );
    }
}

/// The REST index of a site in a folder, as PHP answers it for the
/// `home` option: `reference/pages/folder-rest.list`. Its other requests
/// (login, bundled files) have no PHP counterpart: the oracle serves its
/// files from its root only.
#[tokio::test(flavor = "multi_thread")]
async fn folder_rest_matches_php() {
    let golden = include_str!("../tests/golden/pages-folder-rest.tsv");
    assert_listed_pages("wordpress", golden, None, "").await;
    assert_eq!(golden.lines().count(), 6);
}

/// The pages of `reference/pages/comments.list` over the comments of
/// `reference/pages/comments.sql`: paged comments, comment pages and their
/// redirects, and the held comments, comment form and links the commenter
/// cookies change, in `wordpress_saves`.
#[tokio::test(flavor = "multi_thread")]
async fn commenter_pages_match_php() {
    use sqlx::Connection;
    let _saves = admin::tests::SAVES.lock().await;
    let db = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_config()
    };
    hyscribe_testkit::writes::load_default_install(&db)
        .await
        .unwrap();
    let options = sqlx::mysql::MySqlConnectOptions::new()
        .host(&db.host)
        .port(db.port)
        .database(&db.name)
        .username(&db.user)
        .password(db.password.expose());
    let mut conn = sqlx::MySqlConnection::connect_with(&options).await.unwrap();
    let comments = include_str!("../../../reference/pages/comments.sql");
    sqlx::raw_sql(sqlx::AssertSqlSafe(comments))
        .execute(&mut conn)
        .await
        .unwrap();
    saves_changed();
    let golden = include_str!("../tests/golden/pages-comments.tsv");
    assert_listed_pages(hyscribe_testkit::saves::name(), golden, None, "").await;
    assert_eq!(golden.lines().count(), 95);
}

/// The pages of `reference/pages/titles.list` over the posts and pages of
/// `reference/pages/titles.sql`: the browser title of untitled posts and
/// pages and of titles with quotes, dashes and entities, and of the posts
/// page, in `wordpress_saves`.
#[tokio::test(flavor = "multi_thread")]
async fn title_pages_match_php() {
    use sqlx::Connection;
    let _saves = admin::tests::SAVES.lock().await;
    let db = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_config()
    };
    hyscribe_testkit::writes::load_default_install(&db)
        .await
        .unwrap();
    let options = sqlx::mysql::MySqlConnectOptions::new()
        .host(&db.host)
        .port(db.port)
        .database(&db.name)
        .username(&db.user)
        .password(db.password.expose());
    let mut conn = sqlx::MySqlConnection::connect_with(&options).await.unwrap();
    let titles = include_str!("../../../reference/pages/titles.sql");
    sqlx::raw_sql(sqlx::AssertSqlSafe(titles))
        .execute(&mut conn)
        .await
        .unwrap();
    saves_changed();
    let golden = include_str!("../tests/golden/pages-titles.tsv");
    assert_listed_pages(hyscribe_testkit::saves::name(), golden, None, "").await;
    assert_eq!(golden.lines().count(), 27);
}

/// Every option the host reads from the loaded set under a literal name
/// is one `hyscribe_db::READ_WHEN_OFF` loads when its row is stored with
/// autoload off (or has a prefix of `READ_WHEN_OFF_PREFIXES`), so a name
/// added to the code is added to the list. Transients are read by name.
#[test]
fn the_options_the_host_reads_are_loaded_when_stored_with_autoload_off() {
    use hyscribe_db::{READ_WHEN_OFF, READ_WHEN_OFF_PREFIXES};
    fn sources(dir: &std::path::Path, found: &mut Vec<String>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            let name = path.file_name().unwrap().to_str().unwrap().to_string();
            if path.is_dir() {
                if name != "tests" {
                    sources(&path, found);
                }
            } else if name.ends_with(".rs") && name != "tests.rs" {
                let text = std::fs::read_to_string(&path).unwrap();
                found.push(text.split("#[cfg(test)]").next().unwrap().to_string());
            }
        }
    }
    let mut files = Vec::new();
    sources(
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
        &mut files,
    );
    let mut names = std::collections::BTreeSet::new();
    for text in &files {
        for call in ["option(\"", "raw_option(\"", "options.get(\""] {
            for rest in text.split(call).skip(1) {
                names.insert(rest.split('"').next().unwrap().to_string());
            }
        }
    }
    assert!(names.contains("show_on_front") && names.contains("blog_public"));
    let missing: Vec<&String> = names
        .iter()
        .filter(|name| {
            // A user's options are not in the options table.
            let read_by_name = ["_transient_", "_site_transient_", "user-settings"]
                .iter()
                .any(|prefix| name.starts_with(prefix));
            let loaded = READ_WHEN_OFF.contains(&name.as_str())
                || READ_WHEN_OFF_PREFIXES
                    .iter()
                    .any(|prefix| name.starts_with(prefix));
            !read_by_name && !loaded
        })
        .collect();
    assert!(missing.is_empty(), "not in READ_WHEN_OFF: {missing:?}");
}

/// The pages of `reference/pages/autoload-off.list` over the options of
/// `reference/pages/autoload-off.sql`, each stored with autoload off, no or
/// auto-off: a static front page and posts page, pretty permalinks, a
/// private site, sticky posts and the other options `get_option()` reads by
/// name, in `wordpress_saves`.
#[tokio::test(flavor = "multi_thread")]
async fn pages_of_options_stored_with_autoload_off_match_php() {
    let _saves = admin::tests::SAVES.lock().await;
    let db = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_config()
    };
    hyscribe_testkit::writes::load_default_install(&db)
        .await
        .unwrap();
    let state = include_str!("../../../reference/pages/autoload-off.sql");
    hyscribe_testkit::writes::run_sql(&db, state.to_string())
        .await
        .unwrap();
    saves_changed();
    let golden = include_str!("../tests/golden/pages-autoload-off.tsv");
    assert_listed_pages(hyscribe_testkit::saves::name(), golden, None, "").await;
    assert_eq!(golden.lines().count(), 17);
}

/// The pages of `reference/pages/custom-css.list` over the `custom_css`
/// posts of `reference/pages/custom-css.sql`: a block theme's Additional
/// CSS goes into its global styles, after the theme's and before their own
/// custom CSS, and no `wp-custom-css` tag is printed; a post named for the
/// theme, a theme mod naming a post, `-1` for none, a stale ID, text that
/// would close the style tag, comment openers and quotes, `0` and
/// whitespace, and the feed and search pages, in
/// `wordpress_saves`.
#[tokio::test(flavor = "multi_thread")]
async fn additional_css_pages_match_php() {
    use sqlx::Connection;
    let _saves = admin::tests::SAVES.lock().await;
    let db = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_config()
    };
    hyscribe_testkit::writes::load_default_install(&db)
        .await
        .unwrap();
    let options = sqlx::mysql::MySqlConnectOptions::new()
        .host(&db.host)
        .port(db.port)
        .database(&db.name)
        .username(&db.user)
        .password(db.password.expose());
    let mut conn = sqlx::MySqlConnection::connect_with(&options).await.unwrap();
    let css = include_str!("../../../reference/pages/custom-css.sql");
    sqlx::raw_sql(sqlx::AssertSqlSafe(css))
        .execute(&mut conn)
        .await
        .unwrap();
    saves_changed();
    let golden = include_str!("../tests/golden/pages-custom-css.tsv");
    assert_listed_pages(hyscribe_testkit::saves::name(), golden, None, "").await;
    assert_eq!(golden.lines().count(), 18);
    // The embed page prints no Additional CSS (its random IDs keep it out of
    // the golden), nor does a login screen.
    let named =
        "theme_mods_twentytwentyfive=a%3A1%3A%7Bs%3A18%3A%22custom_css_post_id%22%3Bi%3A7401%3B%7D";
    let site = Arc::new(site_with_options(hyscribe_testkit::saves::name(), named).await);
    for path in ["/?p=1&embed=true", "/wp-login.php"] {
        let reply = answer_with(router(site.clone()), "GET", path, "").await;
        assert!(!reply.body.contains(".a > .b"), "{path}");
        assert!(!reply.body.contains("wp-custom-css"), "{path}");
    }
}

/// The pages of `reference/pages/rendered.list` over the posts of
/// `reference/rest/rendered.sql`: the players, playlists and their scripts,
/// `[embed]` and the URLs of media, and their feeds, in `wordpress_saves`.
#[tokio::test(flavor = "multi_thread")]
async fn rendered_pages_match_php() {
    let _saves = admin::tests::SAVES.lock().await;
    let db = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_config()
    };
    hyscribe_testkit::writes::load_default_install(&db)
        .await
        .unwrap();
    let state = include_str!("../../../reference/rest/rendered.sql");
    let state = state.split("\n-- cleanup\n").next().unwrap();
    hyscribe_testkit::writes::run_sql(&db, state.to_string())
        .await
        .unwrap();
    saves_changed();
    let golden = include_str!("../tests/golden/pages-rendered.tsv");
    assert_listed_pages(hyscribe_testkit::saves::name(), golden, None, "").await;
    assert_eq!(golden.lines().count(), 9);
}

/// The author archives of `reference/pages/authors.list`, plain and pretty,
/// over the users and posts of `reference/pages/authors.sql`: an author with
/// posts, one with none and one with only a draft and a private post,
/// their redirects, pages and feeds.
#[tokio::test(flavor = "multi_thread")]
async fn author_pages_match_php() {
    use sqlx::Connection;
    let _saves = admin::tests::SAVES.lock().await;
    let db = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_config()
    };
    hyscribe_testkit::writes::load_default_install(&db)
        .await
        .unwrap();
    let options = sqlx::mysql::MySqlConnectOptions::new()
        .host(&db.host)
        .port(db.port)
        .database(&db.name)
        .username(&db.user)
        .password(db.password.expose());
    let mut conn = sqlx::MySqlConnection::connect_with(&options).await.unwrap();
    let authors = include_str!("../../../reference/pages/authors.sql");
    sqlx::raw_sql(sqlx::AssertSqlSafe(authors))
        .execute(&mut conn)
        .await
        .unwrap();
    saves_changed();
    let golden = include_str!("../tests/golden/pages-authors.tsv");
    let known = include_str!("../tests/golden/pages-authors-known.tsv");
    assert_listed_pages(hyscribe_testkit::saves::name(), golden, None, known).await;
    assert_eq!(golden.lines().count(), 73);
}

/// The lines of an export file, with each run of terms of one name, as a
/// category, tag or term block or as a post's `<category>` line, put in
/// one fixed order. The server orders terms of equal names as it happens
/// to: the same statement answers them in another order on another
/// execution (tried on MariaDB 11.8 by running one statement repeatedly),
/// and the goldens themselves order the same post's terms of one name in
/// opposite ways in `all` and in `post`. Nothing else is left to chance.
fn export_lines(bytes: &[u8]) -> Vec<Vec<u8>> {
    let name_of = |line: &str| -> Option<String> {
        let start = line.find("<![CDATA[")? + 9;
        let tagged = line.contains("_name>") || line.starts_with("<category ");
        let text = line.get(start..)?.split("]]>").next()?;
        tagged.then(|| text.to_lowercase())
    };
    let lines: Vec<&[u8]> = bytes.split(|byte| *byte == b'\n').collect();
    // Units: a block of a term, a `<category>` line or any other line; the
    // tabs a run's first line starts with stay at its place.
    let mut units: Vec<(Option<String>, Vec<Vec<u8>>)> = Vec::new();
    let mut index = 0;
    while index < lines.len() {
        let line = String::from_utf8_lossy(lines[index]).into_owned();
        let open = line.trim_start_matches('\t');
        let close = ["<wp:term>", "<wp:category>", "<wp:tag>"]
            .contains(&open)
            .then(|| open.replace('<', "</"));
        match close {
            Some(close) => {
                let mut block = vec![lines[index].to_vec()];
                let mut name = None;
                while index + 1 < lines.len() {
                    index += 1;
                    let next = String::from_utf8_lossy(lines[index]).into_owned();
                    name = name.or_else(|| name_of(next.trim_start_matches('\t')));
                    block.push(lines[index].to_vec());
                    if next.trim_start_matches('\t') == close {
                        break;
                    }
                }
                units.push((name, block));
            }
            None => {
                let name = open
                    .starts_with("<category ")
                    .then(|| name_of(open))
                    .flatten();
                units.push((name, vec![lines[index].to_vec()]));
            }
        }
        index += 1;
    }
    let strip = |line: &[u8]| -> Vec<u8> {
        let tabs = line.iter().take_while(|b| **b == b'\t').count();
        line.get(tabs..).unwrap_or_default().to_vec()
    };
    let tabs =
        |line: &[u8]| -> Vec<u8> { line.iter().take_while(|b| **b == b'\t').copied().collect() };
    let mut out: Vec<Vec<u8>> = Vec::new();
    let mut run: Vec<(Vec<u8>, Vec<Vec<u8>>)> = Vec::new();
    let mut run_name: Option<String> = None;
    let flush = |run: &mut Vec<(Vec<u8>, Vec<Vec<u8>>)>, out: &mut Vec<Vec<u8>>| {
        let prefixes: Vec<Vec<u8>> = run.iter().map(|(prefix, _)| prefix.clone()).collect();
        run.sort_by(|a, b| a.1.cmp(&b.1));
        for ((_, mut block), prefix) in run.drain(..).zip(prefixes) {
            block[0].splice(0..0, prefix);
            out.extend(block);
        }
    };
    for (name, mut block) in units {
        if name.is_none() || name != run_name {
            flush(&mut run, &mut out);
            run_name.clone_from(&name);
        }
        if name.is_none() {
            out.extend(block);
        } else {
            let prefix = tabs(&block[0]);
            block[0] = strip(&block[0]);
            run.push((prefix, block));
        }
    }
    flush(&mut run, &mut out);
    out
}

/// `export()`'s bytes against the files PHP's `export_wp()` wrote, the
/// channel's `<pubDate>` and the generator line masked on both sides.
#[tokio::test(flavor = "multi_thread")]
async fn export_matches_php() {
    let cases: &[(&str, &str, &str)] = &[
        ("default-all", "wordpress", "all"),
        ("default-post", "wordpress", "post"),
        ("default-page", "wordpress", "page"),
        ("ttd-all", "wordpress_ttd", "all"),
        ("ttd-post", "wordpress_ttd", "post"),
        ("ttd-page", "wordpress_ttd", "page"),
    ];
    let mut failures: Vec<String> = Vec::new();
    for (name, database, content) in cases {
        let mut config = fixture_config();
        config.name = (*database).into();
        let db = Db::connect(&config)
            .await
            .expect(hyscribe_testkit::NO_FIXTURE_DATABASE);
        let home = Some("http://127.0.0.1:8081".to_string());
        let site = Arc::new(Site::load(db, home.clone(), home).await.unwrap());
        let handle = tokio::runtime::Handle::current();
        let content = (*content).to_string();
        let ours = tokio::task::spawn_blocking(move || {
            let args = crate::admin::export::Args::of(&content);
            let start = (b"en_US".as_slice(), None);
            let download =
                crate::admin::export::start(&site, &handle, &args, start, Default::default());
            let mut download = download.unwrap();
            let mut file = download.head;
            for _ in 0..1000 {
                if download.posts.ended() {
                    break;
                }
                file.extend(download.posts.batch(&site, &handle).unwrap());
            }
            assert!(download.posts.ended());
            file
        })
        .await
        .unwrap();
        let golden: &[u8] = match *name {
            "default-all" => include_bytes!("../tests/golden/export/default-all.xml"),
            "default-post" => include_bytes!("../tests/golden/export/default-post.xml"),
            "default-page" => include_bytes!("../tests/golden/export/default-page.xml"),
            "ttd-all" => include_bytes!("../tests/golden/export/ttd-all.xml"),
            "ttd-post" => include_bytes!("../tests/golden/export/ttd-post.xml"),
            "ttd-page" => include_bytes!("../tests/golden/export/ttd-page.xml"),
            _ => unreachable!(),
        };
        let mask = |bytes: &[u8]| -> Vec<Vec<u8>> {
            let lines = export_lines(bytes);
            lines
                .into_iter()
                .map(|line| {
                    let text = String::from_utf8_lossy(&line).into_owned();
                    if text.starts_with("\t<pubDate>")
                        || text.contains("<!-- generator=")
                        || text.ends_with("</generator>")
                    {
                        b"<masked>".to_vec()
                    } else {
                        line
                    }
                })
                .collect()
        };
        let (ours, theirs) = (mask(&ours), mask(golden));
        let cut =
            |line: &[u8]| -> String { String::from_utf8_lossy(line).chars().take(300).collect() };
        let first = ours.iter().zip(theirs.iter()).position(|(o, t)| o != t);
        if let Some(line) = first {
            failures.push(format!(
                "{name} line {}:\n ours: {}\n  php: {}",
                line + 1,
                cut(&ours[line]),
                cut(&theirs[line])
            ));
        } else if ours.len() != theirs.len() {
            failures.push(format!(
                "{name}: {} lines against PHP's {}",
                ours.len(),
                theirs.len()
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// Every case of `reference/term-template/golden.sh` over the Theme Test
/// Data fixture's database: `WP_Term_Query`'s terms and whole terms query
/// blocks, by hash, as the fixture's content is not ours to commit.
#[tokio::test(flavor = "multi_thread")]
async fn term_template_matches_php() {
    use hyscribe_render::site::{Archive, Site as _, Taxonomy};
    use hyscribe_render::term_template::{TermArgs, get_terms};
    use sha2::{Digest, Sha256};
    let mut config = fixture_config();
    config.name = "wordpress_ttd".into();
    let db = Db::connect(&config)
        .await
        .expect(hyscribe_testkit::NO_FIXTURE_DATABASE);
    let home = Some("http://127.0.0.1:8081".to_string());
    let site = Arc::new(Site::load(db, home.clone(), home).await.unwrap());
    let handle = tokio::runtime::Handle::current();
    tokio::task::spawn_blocking(move || {
        let reads = Reads::new(&site, handle);
        let hash = |bytes: &[u8]| -> String {
            Sha256::digest(bytes)
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect()
        };
        let golden = include_str!("../tests/golden/term-template.tsv");
        let mut failures = Vec::new();
        for line in golden.lines() {
            let fields: Vec<&str> = line.split('\t').collect();
            let (name, ours) = if fields[0] == "query" {
                let json = hyscribe_testkit::unhex(fields[1]);
                let args = hyscribe_phpser::json_decode(&json).unwrap();
                let get = |key| args.get_str(key).cloned().unwrap_or(Value::Null);
                let args = TermArgs {
                    taxonomy: String::from_utf8(get("taxonomy").to_php_string()).unwrap(),
                    number: get("number").to_int().unsigned_abs(),
                    offset: get("offset").to_int().unsigned_abs(),
                    order: get("order"),
                    orderby: get("orderby").to_php_string(),
                    hide_empty: !get("hide_empty").is_empty(),
                    parent: args.get_str("parent").map(Value::to_int),
                    child_of: get("child_of").to_int(),
                    include: get("include")
                        .as_array()
                        .unwrap_or_default()
                        .iter()
                        .map(|(_, id)| id.to_int().unsigned_abs())
                        .collect(),
                    ..TermArgs::default()
                };
                let ids: Vec<String> = get_terms(&reads, &args)
                    .iter()
                    .map(|term| term.id.to_string())
                    .collect();
                (json, ids.join(",").into_bytes())
            } else {
                let query = String::from_utf8(hyscribe_testkit::unhex(fields[1])).unwrap();
                let mut request = hyscribe_render::site::Request::default();
                if let Some((key, id)) = query.split_once('=') {
                    let (taxonomy, name) = match key {
                        "cat" => (Taxonomy::Category, "category"),
                        _ => (Taxonomy::Tag, "post_tag"),
                    };
                    let term = reads.term(id.parse().unwrap(), name);
                    request.archive = Some(Archive::Term(taxonomy, term));
                }
                let markup = hyscribe_testkit::unhex(fields[2]);
                let html = hyscribe_render::template::render_content(
                    &site.theme,
                    &reads,
                    &request,
                    &markup,
                );
                ([query.as_bytes(), b" ", &markup].concat(), html)
            };
            if hash(&ours) != fields[fields.len() - 1] {
                // Only names and hashes: `RAW=1` on the golden script shows PHP's.
                failures.push(String::from_utf8_lossy(&name).into_owned());
            }
        }
        assert!(
            failures.is_empty(),
            "{} differ:\n{}",
            failures.len(),
            failures.join("\n")
        );
        assert_eq!(golden.lines().count(), 355);
        // Beyond PHP, which reads a null queried object there: an inheriting
        // template on a term archive without its term lists nothing.
        let request = hyscribe_render::site::Request {
            archive: Some(Archive::Term(Taxonomy::Category, None)),
            ..Default::default()
        };
        let inherit = b"<!-- wp:terms-query {\"termQuery\":{\"inherit\":true}} --><div><!-- wp:term-template --><!-- wp:term-name /--><!-- /wp:term-template --></div><!-- /wp:terms-query -->";
        let html = hyscribe_render::template::render_content(&site.theme, &reads, &request, inherit);
        assert_eq!(
            String::from_utf8(html).unwrap(),
            "<div class=\"is-layout-flow wp-block-terms-query-is-layout-flow\"></div>"
        );
        // Outside a template and a term archive, there is no description.
        let request = hyscribe_render::site::Request::default();
        let html = hyscribe_render::template::render_content(
            &site.theme,
            &reads,
            &request,
            b"<!-- wp:term-description /-->",
        );
        assert!(html.is_empty());
    })
    .await
    .unwrap();
}

/// A change to the options, by PHP or anything else, shows on the next
/// request (ADR 0012): the title, and a new permalink structure's rules.
#[tokio::test(flavor = "multi_thread")]
async fn each_request_reads_the_options_as_they_are_now() {
    let _saves = admin::tests::SAVES.lock().await;
    let db = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_config()
    };
    hyscribe_testkit::writes::load_default_install(&db)
        .await
        .unwrap();
    let site = Site::load(Db::connect(&db).await.unwrap(), None, None);
    let app = live(Arc::new(site.await.unwrap()));
    let home = answer(app.clone(), "GET", "/").await;
    assert!(title(&home.body).starts_with("HyScribe Default Install"));
    // Plain permalinks have no rules: the path is the home page.
    let pretty = answer(app.clone(), "GET", "/hello-world/").await;
    assert_eq!(title(&pretty.body), title(&home.body));
    let writer = hyscribe_db::Writer::open(&db, hyscribe_config::Mode::Primary);
    let writer = writer.await.unwrap().unwrap();
    let mut write = writer.begin().await.unwrap();
    write.update_option("blogname", b"Renamed").await.unwrap();
    write
        .update_option("home", b"http://moved.test")
        .await
        .unwrap();
    let structure = b"/%postname%/";
    write
        .update_option("permalink_structure", structure)
        .await
        .unwrap();
    write.commit().await.unwrap();
    let home = answer(app.clone(), "GET", "/").await;
    assert!(title(&home.body).starts_with("Renamed"), "{}", home.body);
    let pretty = answer(app, "GET", "/hello-world/").await;
    assert_eq!(title(&pretty.body), "Hello world! &#8211; Renamed");
    assert!(
        pretty
            .body
            .contains("href=\"http://moved.test/hello-world/\"")
    );
}

/// The rules are compiled again only for other permalink options.
#[test]
fn the_rules_compile_once_per_options() {
    let compiled = rewrite::Compiled::default();
    let settings = |structure| rewrite::Settings {
        structure,
        ..rewrite::Settings::default()
    };
    let postname = compiled.rewriter(&settings("/%postname%/"));
    let again = compiled.rewriter(&settings("/%postname%/"));
    assert!(Arc::ptr_eq(&postname, &again));
    let dated = compiled.rewriter(&settings("/%year%/%postname%/"));
    assert!(!Arc::ptr_eq(&postname, &dated));
    // The last two are kept: a request with extensions asks for core's
    // rules, then with theirs.
    let kept = compiled.rewriter(&settings("/%postname%/"));
    assert!(Arc::ptr_eq(&postname, &kept));
    compiled.rewriter(&settings("/%day%/%postname%/"));
    let still = compiled.rewriter(&settings("/%year%/%postname%/"));
    assert!(Arc::ptr_eq(&dated, &still));
    let dropped = compiled.rewriter(&settings("/%postname%/"));
    assert!(!Arc::ptr_eq(&postname, &dropped));
}

/// The links of `reference/attachment-page/golden.sh`'s
/// `attachment-links.tsv`: the address `get_attachment_link()` gives each
/// attachment under each permalink structure, which must be the address PHP
/// gives, and what a visitor is answered there: the status and location, and
/// whether it is an attachment's page or the 404 page.
async fn assert_attachment_links(database: &str) {
    use hyscribe_render::attachment::attachment_link;
    use hyscribe_render::site::Site as _;
    let golden = include_str!("../tests/golden/attachment-links.tsv");
    let mut sites: HashMap<String, Arc<Site>> = HashMap::new();
    let mut failures = Vec::new();
    for line in golden.lines() {
        let fields: Vec<&str> = line.split('\t').collect();
        let [options, id, link, status, location, attachment, missing] = fields[..] else {
            panic!("a row of seven columns: {line}");
        };
        if !sites.contains_key(options) {
            let site = site_with_options(database, options).await;
            sites.insert(options.into(), Arc::new(site));
        }
        let site = &sites[options];
        let id: u64 = id.parse().unwrap();
        let ours = site
            .read_through(None, String::new(), move |reads| {
                let post = reads.post(id).unwrap();
                let can_read = |_| false;
                let link = attachment_link(reads, &post, false, &can_read);
                String::from_utf8_lossy(&link).into_owned()
            })
            .await
            .unwrap();
        let home = site.home.clone();
        let ours = ours.strip_prefix(&home).unwrap_or(&ours);
        let ours = format!("/{}", ours.trim_start_matches('/'));
        let reply = request(site, "GET", link).await;
        let answered = (
            reply.status.as_str().to_string(),
            reply.headers.get("location").map_or(String::new(), |v| {
                let location = v.to_str().unwrap();
                location
                    .strip_prefix("http://127.0.0.1:8081")
                    .unwrap_or(location)
                    .to_string()
            }),
            reply.body.contains("single-attachment") as u8,
            reply.body.contains("error404") as u8,
        );
        let expected = (
            status.to_string(),
            location.to_string(),
            attachment.parse::<u8>().unwrap().min(1),
            missing.parse::<u8>().unwrap().min(1),
        );
        if ours != link || answered != expected {
            failures.push(format!(
                "{options} {id}: link {ours:?}/{link:?}, answer {answered:?}/{expected:?}"
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "{} differ:\n{}",
        failures.len(),
        failures.join("\n")
    );
    assert_eq!(golden.lines().count(), 120);
}

/// The pages of `reference/attachment-page/golden.sh`: attachments by ID
/// and by name, with attachment pages off and on, over the default install
/// with the attachments of `reference/attachment-edit/content.sql` and
/// `reference/attachment-page/extra.sql`, in `wordpress_saves`.
#[tokio::test(flavor = "multi_thread")]
async fn attachment_pages_match_php() {
    use sqlx::Connection;
    let _saves = admin::tests::SAVES.lock().await;
    let db = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_config()
    };
    hyscribe_testkit::writes::load_default_install(&db)
        .await
        .unwrap();
    let options = sqlx::mysql::MySqlConnectOptions::new()
        .host(&db.host)
        .port(db.port)
        .database(&db.name)
        .username(&db.user)
        .password(db.password.expose());
    let mut conn = sqlx::MySqlConnection::connect_with(&options).await.unwrap();
    for rows in [
        include_str!("../../../reference/attachment-edit/content.sql"),
        include_str!("../../../reference/attachment-page/extra.sql"),
    ] {
        sqlx::raw_sql(sqlx::AssertSqlSafe(rows))
            .execute(&mut conn)
            .await
            .unwrap();
        saves_changed();
    }
    let golden = include_str!("../tests/golden/attachment-pages.tsv");
    // The audio player of this file needs MediaElement.js.
    let known = "wp_attachment_pages_enabled=1\t/?attachment_id=825\tmediaelement\n";
    assert_listed_pages(hyscribe_testkit::saves::name(), golden, None, known).await;
    assert_eq!(golden.lines().count(), 261);
    assert_attachment_links(hyscribe_testkit::saves::name()).await;
    // `wp-trackback.php` sets `tb`, with which the attachment is not
    // redirected to its link: the trackback is its own.
    let options = "permalink_structure=%2F%25postname%25%2F&wp_attachment_pages_enabled=1";
    let site = Arc::new(site_with_options(hyscribe_testkit::saves::name(), options).await);
    let trackback = request(&site, "GET", "/wp-trackback.php?attachment_id=801").await;
    assert_eq!(
        (trackback.status, trackback.body.as_str()),
        (StatusCode::OK, "")
    );
    // Without the table of its meta the file of an attachment is unread.
    let tables = [
        "options",
        "posts",
        "terms",
        "term_taxonomy",
        "term_relationships",
        "users",
        "usermeta",
        "comments",
        "commentmeta",
        "termmeta",
    ];
    for table in tables {
        let copy = format!("CREATE TABLE broken_{table} AS SELECT * FROM wp_{table}");
        sqlx::raw_sql(sqlx::AssertSqlSafe(copy))
            .execute(&mut conn)
            .await
            .unwrap();
        saves_changed();
    }
    let config = Database {
        prefix: hyscribe_config::Prefix::new("broken_").unwrap(),
        ..db
    };
    let site = Site::load(Db::connect(&config).await.unwrap(), None, None).await;
    let reply = match site {
        Ok(site) => Some(request(&Arc::new(site), "GET", "/?attachment_id=801").await),
        Err(_) => None,
    };
    for table in tables {
        let drop = format!("DROP TABLE broken_{table}");
        sqlx::raw_sql(sqlx::AssertSqlSafe(drop))
            .execute(&mut conn)
            .await
            .unwrap();
        saves_changed();
    }
    assert_eq!(
        reply.expect("the site loads").status,
        StatusCode::INTERNAL_SERVER_ERROR
    );
}

/// The pages of `reference/duotone/page-golden.sh`: covers and an image with
/// every kind of duotone filter, the footer's filters and the global
/// styles' custom properties of presets, over the default install with the
/// posts of `reference/duotone/page.sql`, in `wordpress_saves`.
#[tokio::test(flavor = "multi_thread")]
async fn duotone_pages_match_php() {
    use sqlx::Connection;
    let _saves = admin::tests::SAVES.lock().await;
    let db = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_config()
    };
    hyscribe_testkit::writes::load_default_install(&db)
        .await
        .unwrap();
    let options = sqlx::mysql::MySqlConnectOptions::new()
        .host(&db.host)
        .port(db.port)
        .database(&db.name)
        .username(&db.user)
        .password(db.password.expose());
    let mut conn = sqlx::MySqlConnection::connect_with(&options).await.unwrap();
    let rows = include_str!("../../../reference/duotone/page.sql");
    sqlx::raw_sql(sqlx::AssertSqlSafe(rows))
        .execute(&mut conn)
        .await
        .unwrap();
    saves_changed();
    let golden = include_str!("../tests/golden/duotone-pages.tsv");
    assert_listed_pages(hyscribe_testkit::saves::name(), golden, None, "").await;
    assert_eq!(golden.lines().count(), 2);
}

/// The pages of `reference/router-region/page-golden.sh`: posts with Query
/// Loop blocks that use enhanced pagination, whose first
/// `data-wp-router-region` adds the router's state, loading bar styles and
/// footer markup, once per page, over the default install with the posts of
/// `reference/router-region/page.sql`, in `wordpress_saves`.
#[tokio::test(flavor = "multi_thread")]
async fn router_region_pages_match_php() {
    use sqlx::Connection;
    let _saves = admin::tests::SAVES.lock().await;
    let db = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_config()
    };
    hyscribe_testkit::writes::load_default_install(&db)
        .await
        .unwrap();
    let options = sqlx::mysql::MySqlConnectOptions::new()
        .host(&db.host)
        .port(db.port)
        .database(&db.name)
        .username(&db.user)
        .password(db.password.expose());
    let mut conn = sqlx::MySqlConnection::connect_with(&options).await.unwrap();
    let rows = include_str!("../../../reference/router-region/page.sql");
    sqlx::raw_sql(sqlx::AssertSqlSafe(rows))
        .execute(&mut conn)
        .await
        .unwrap();
    saves_changed();
    let golden = include_str!("../tests/golden/router-region-pages.tsv");
    assert_listed_pages(hyscribe_testkit::saves::name(), golden, None, "").await;
    assert_eq!(golden.lines().count(), 4);
}

/// A request still running past `REQUEST_TIME_LIMIT` answers 503.
#[tokio::test(flavor = "multi_thread")]
async fn a_request_past_the_time_limit_answers_503() {
    let site = Arc::try_unwrap(fixture_site(None).await).ok().unwrap();
    let site = Arc::new(site.with_time_limit(Duration::ZERO));
    let request = Request::get("/").body(Body::empty()).unwrap();
    let response = router(site).oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(response.headers()[header::CONNECTION], "close");
    assert!(response.headers().contains_key("x-content-type-options"));
    let default = fixture_site(None).await;
    let request = Request::get("/").body(Body::empty()).unwrap();
    let response = router(default).oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
}

/// A write held past the limit is cut off and rolls back: nothing of it is
/// left, and the row it had written is free for the next write at once.
#[tokio::test(flavor = "multi_thread")]
async fn a_write_cut_off_by_the_time_limit_rolls_back() {
    let _saves = admin::tests::SAVES.lock().await;
    let db = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_config()
    };
    hyscribe_testkit::writes::load_default_install(&db)
        .await
        .unwrap();
    let writer = hyscribe_db::Writer::open(&db, hyscribe_config::Mode::Primary)
        .await
        .unwrap()
        .unwrap();
    let writer = Arc::new(writer);
    let held = Arc::clone(&writer);
    let slow = move || {
        let writer = Arc::clone(&held);
        async move {
            let mut write = writer.begin().await.unwrap();
            let added = write.add_option("cut_off_option", b"half", "no");
            added.await.unwrap();
            tokio::time::sleep(Duration::from_secs(30)).await;
            write.commit().await.unwrap();
            "done"
        }
    };
    let app = Router::new().route("/", axum::routing::get(slow)).layer(
        axum::middleware::from_fn_with_state(Duration::from_millis(500), time_limited),
    );
    let request = Request::get("/").body(Body::empty()).unwrap();
    let response = app.oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    let mut write = writer.begin().await.unwrap();
    let ten = Duration::from_secs(10);
    let found = tokio::time::timeout(ten, write.option_value("cut_off_option"));
    assert_eq!(found.await.unwrap().unwrap(), None);
    let again = write.add_option("cut_off_option", b"whole", "no");
    tokio::time::timeout(ten, again).await.unwrap().unwrap();
    write.commit().await.unwrap();
}

#[test]
fn requests_at_once_follow_the_cpus() {
    for (cpus, most) in [(1, 8), (4, 8), (5, 10), (32, 64), (usize::MAX, 64)] {
        assert_eq!(requests_at_once(cpus), most, "{cpus}");
    }
}

/// An export's reads go without the request's time limit, as its file is
/// read and sent after the request ends; the site's own reads keep it, also
/// when it is loaded again for the next request.
#[tokio::test]
async fn exports_read_without_the_time_limit() {
    let limit = Duration::from_secs(3);
    let db = Db::connect_timed(&fixture_config(), limit, 2)
        .await
        .unwrap();
    let site = Site::load(db, None, None).await.unwrap();
    assert_eq!(site.db.time_limit(), Some(limit));
    let long = site.with_long_reads();
    assert_eq!(long.db.time_limit(), None);
    assert_eq!(long.home, site.home);
    assert!(Arc::ptr_eq(&long.rewriter, &site.rewriter));
    assert!(Arc::ptr_eq(&long.options, &site.options));
    let next = site.reloaded().await.unwrap();
    assert_eq!(next.db.time_limit(), Some(limit));
}

/// A read connection for each request answered at once, up to a bound that
/// leaves room for a second process and PHP on a default server.
#[test]
fn read_connections_follow_the_requests() {
    let cases = [(1, 8), (4, 8), (5, 10), (15, 30), (16, 32), (17, 32)];
    for (cpus, connections) in cases.into_iter().chain([(usize::MAX, 32)]) {
        assert_eq!(read_connections(cpus), connections, "{cpus}");
    }
}

/// No more requests than the limit are answered at once, each of those
/// waiting is answered in the end, and one dropped gives its turn back.
#[tokio::test]
async fn requests_wait_for_their_turn() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let (now, most) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
    let (counted, highest) = (Arc::clone(&now), Arc::clone(&most));
    let brief = move || {
        let (now, most) = (Arc::clone(&counted), Arc::clone(&highest));
        async move {
            most.fetch_max(now.fetch_add(1, Ordering::SeqCst) + 1, Ordering::SeqCst);
            tokio::time::sleep(Duration::from_millis(50)).await;
            now.fetch_sub(1, Ordering::SeqCst);
        }
    };
    let routes = Router::new()
        .route("/", axum::routing::get(brief))
        .route("/never", axum::routing::get(std::future::pending::<()>));
    let app = in_turns(routes, 2);
    let get = |path: &str| {
        let request = Request::get(path).body(Body::empty()).unwrap();
        app.clone().oneshot(request)
    };
    for _ in 0..2 {
        let cut_off = tokio::time::timeout(Duration::from_millis(20), get("/never"));
        assert!(cut_off.await.is_err());
    }
    let asked: Vec<_> = (0..7).map(|_| tokio::spawn(get("/"))).collect();
    for answer in asked {
        assert_eq!(answer.await.unwrap().unwrap().status(), StatusCode::OK);
    }
    assert_eq!(most.load(Ordering::SeqCst), 2);
}

mod admin_callbacks;
pub(crate) mod classic;
pub(crate) mod comment_form;
mod discussion;
mod feed_headers;
pub(crate) mod old_slug;
mod pagination_links;
mod password_required;
pub(crate) mod postpass;
mod private_comments;
pub(crate) mod private_views;
mod query_kinds;
mod rest_blocks;
mod rest_content;
mod search_order;
mod shop_admin;
pub(crate) mod toolbar;
pub(crate) mod user_actions;
pub(crate) mod users_sitemap;

/// `AUTHOR_ARCHIVES` off, the default: every author-shaped request answers
/// the plain 404 page, with no redirect, under plain and pretty permalinks
/// (where the paths name an author, plain permalinks ignoring paths).
#[tokio::test]
async fn author_archives_off_answer_404() {
    let forms = [
        "/?author=1",
        "/?author=1,2",
        "/?author=-1",
        "/?author_name=admin",
        "/?p=1&author=1",
        "/author/admin/",
        "/author/admin/page/2/",
        "/author/admin/feed/",
    ];
    let plain = fixture_site(None).await;
    let pretty = pretty_site("/%postname%/", None).await;
    for (site, forms) in [(&plain, &forms[..5]), (&pretty, &forms[..])] {
        let first = request(site, "GET", forms[0]).await;
        assert_eq!(
            title(&first.body),
            "Page not found &#8211; HyScribe Default Install"
        );
        for form in forms {
            let reply = request(site, "GET", form).await;
            assert_eq!(reply.status, StatusCode::NOT_FOUND, "{form}");
            assert!(!reply.headers.contains_key("location"), "{form}");
            assert_eq!(reply.headers, first.headers, "{form}");
            assert_eq!(reply.body, first.body, "{form}");
        }
    }
}

/// Empties the object cache of `wordpress_saves`, under each prefix the
/// tests write to by SQL, as an operator flushes after such a write.
pub(crate) fn saves_changed() {
    for prefix in ["wp_", "broken_"] {
        hyscribe_db::cache::flush(&Database {
            name: hyscribe_testkit::saves::name().into(),
            prefix: hyscribe_config::Prefix::new(prefix).unwrap(),
            ..hyscribe_testkit::fixture_database()
        });
    }
}

/// The REST index names the custom logo of the active theme's mods.
#[tokio::test(flavor = "multi_thread")]
async fn the_rest_index_reads_the_logo_from_the_theme_mods() {
    let mut site = oracle_site().await;
    let mods = b"a:1:{s:11:\"custom_logo\";i:7;}".to_vec();
    let options = Arc::make_mut(&mut Arc::get_mut(&mut site).unwrap().options);
    options.insert("theme_mods_twentytwentyfive".into(), mods);
    let reply = request(&site, "GET", "/?rest_route=/&_fields=site_logo").await;
    assert_eq!(reply.status, StatusCode::OK);
    assert!(
        reply.body.starts_with(r#"{"site_logo":7,"#),
        "{}",
        reply.body
    );
}

/// The queries a page waits on beside its main query, which a list's meta
/// and terms read at once keep from growing with the list.
#[tokio::test(flavor = "multi_thread")]
async fn pages_keep_to_their_query_budgets() {
    use std::sync::atomic::Ordering::Relaxed;
    // The theme mods keep `custom_css_post_id` -1 once a page looked up the
    // Additional CSS and found none, as PHP keeps it: the pages cost no
    // query for it after the first.
    let unlooked = oracle_site().await;
    let mut site = oracle_site().await;
    let mods = b"a:1:{s:18:\"custom_css_post_id\";i:-1;}".to_vec();
    let options = Arc::make_mut(&mut Arc::get_mut(&mut site).unwrap().options);
    options.insert("theme_mods_twentytwentyfive".into(), mods);
    for (uri, budget) in [
        ("/", 15),
        ("/?p=1", 20),
        ("/?cat=1", 15),
        ("/?s=hello", 16),
        ("/?feed=rss2", 5),
    ] {
        site.waits.store(0, Relaxed);
        let reply = request(&site, "GET", uri).await;
        assert_eq!(reply.status, StatusCode::OK, "{uri}");
        let waited = site.waits.load(Relaxed);
        assert!(waited <= budget, "{uri}: {waited} queries, budget {budget}");
    }
    // Until then it costs the one query PHP makes, for the newest post named
    // for the theme.
    unlooked.waits.store(0, Relaxed);
    assert_eq!(request(&unlooked, "GET", "/").await.status, StatusCode::OK);
    assert_eq!(unlooked.waits.load(Relaxed), 16);
}

/// Through every layer: a `501` without a body or a type of its own becomes
/// a page saying what it means, never cached, with the security headers
/// every answer has, for a GET or a HEAD; one a script asked for (the REST
/// API, Ajax, uploads, XML-RPC, cron), with a body or a type, or another
/// status is left as it is.
#[tokio::test]
async fn bare_501s_are_explained() {
    async fn answered(request: axum::extract::Request) -> Response {
        let empty = (StatusCode::NOT_IMPLEMENTED, Vec::<u8>::new());
        let json = [(header::CONTENT_TYPE, "application/json")];
        let typed = [(header::CONTENT_TYPE, "text/plain")];
        match request.uri().path() {
            "/json" => (StatusCode::NOT_IMPLEMENTED, json, "{}").into_response(),
            "/typed" => (StatusCode::NOT_IMPLEMENTED, typed).into_response(),
            "/texted" => (StatusCode::NOT_IMPLEMENTED, "no").into_response(),
            "/none" => StatusCode::NO_CONTENT.into_response(),
            // hs-admin's 501: empty bytes, typed `application/octet-stream`.
            "/hs-admin/about" => empty.into_response(),
            _ => StatusCode::NOT_IMPLEMENTED.into_response(),
        }
    }
    let site = fixture_site(None).await;
    let statics = files::Statics::new(Arc::clone(&site), files::FOLDER_TTL);
    let app = layered(
        Router::new().fallback(answered),
        1 << 20,
        Duration::from_secs(5),
        statics,
    );
    for (method, uri) in [
        ("GET", "/hs-admin/font-library"),
        ("GET", "/hs-admin/about"),
        ("HEAD", "/hs-admin/options-connectors"),
    ] {
        let reply = answer(app.clone(), method, uri).await;
        assert_eq!(reply.status, StatusCode::NOT_IMPLEMENTED, "{uri}");
        let headers = &reply.headers;
        assert_eq!(headers[header::CONTENT_TYPE], "text/html; charset=UTF-8");
        let cache = headers[header::CACHE_CONTROL].to_str().unwrap();
        assert_eq!(
            cache,
            "no-cache, must-revalidate, max-age=0, no-store, private"
        );
        assert_eq!(headers[header::EXPIRES], "Wed, 11 Jan 1984 05:00:00 GMT");
        assert!(headers.contains_key("x-content-type-options"));
        if method == "GET" {
            let page = &reply.body;
            assert!(page.contains("<title>Not handled by HyScribe</title>"));
            assert!(page.contains("<meta name='robots' content='noindex, nofollow' />"));
            assert!(page.contains("so it changed nothing."));
            assert!(page.contains("&laquo; Back</a>"));
        }
    }
    for (uri, status, kind, body) in [
        ("/wp-json/wp/v2/media/9", 501, None, ""),
        ("/blog/wp-json", 501, None, ""),
        ("/?rest_route=/wp/v2/media/9", 501, None, ""),
        ("/?rest%5Froute=/", 501, None, ""),
        ("/hs-admin/admin-ajax", 501, None, ""),
        ("/wp-admin/admin-ajax.php", 501, None, ""),
        ("/hs-admin/async-upload", 501, None, ""),
        ("/xmlrpc.php", 501, None, ""),
        ("/wp-cron.php", 501, None, ""),
        ("/json", 501, Some("application/json"), "{}"),
        ("/typed", 501, Some("text/plain"), ""),
        ("/texted", 501, Some("text/plain; charset=utf-8"), "no"),
        ("/none", 204, None, ""),
    ] {
        let reply = answer(app.clone(), "GET", uri).await;
        assert_eq!(reply.status.as_u16(), status, "{uri}");
        let got = reply.headers.get(header::CONTENT_TYPE);
        assert_eq!(got.map(|kind| kind.to_str().unwrap()), kind, "{uri}");
        assert_eq!(reply.body, body, "{uri}");
    }
}

/// `wp_redirect_admin_locations()` at `path` of a 404 under pretty
/// permalinks, with `wp_change_password_url` answering `answer` if given:
/// the status and `Location` of the answer, `None` when the page stays.
async fn admin_location(path: &str, answer: Option<&[u8]>) -> Option<(u16, String)> {
    let mut site = Arc::into_inner(oracle_site().await).unwrap();
    Arc::make_mut(&mut site.options).insert("permalink_structure".into(), b"/%postname%/".to_vec());
    site.build_rewriter();
    let answers: Vec<(&str, Value)> = answer
        .map(|url| ("wp_change_password_url", Value::String(url.to_vec())))
        .into_iter()
        .collect();
    let uri: Uri = path.parse().unwrap();
    let (outcome, _) = hyscribe_testkit::hooks::recorded(&answers, || {
        let page = not_found(&site, false);
        canonical::admin_locations(&site, &uri, Outcome::Page(Box::new(page)))
    });
    match outcome {
        Outcome::Answered(response) => Some((
            response.status().as_u16(),
            response.headers()["location"].to_str().unwrap().to_string(),
        )),
        _ => None,
    }
}

/// The 7.2 address password managers use to find the change password page,
/// at the root of the origin, goes to the profile or where the filter says;
/// a location off the site falls back to the dashboard.
#[tokio::test]
async fn change_password_address_redirects() {
    let profile = "http://127.0.0.1:8081/hs-admin/profile";
    let well_known = "/.well-known/change-password";
    assert_eq!(
        admin_location(well_known, None).await,
        Some((302, profile.into()))
    );
    assert_eq!(
        admin_location("/.well-known/change-password/", None).await,
        Some((302, profile.into()))
    );
    assert_eq!(admin_location("/.well-known/other", None).await, None);
    assert_eq!(admin_location("/nowhere", None).await, None);
    assert_eq!(
        admin_location(well_known, Some(b"/account/password")).await,
        Some((302, "/account/password".into()))
    );
    assert_eq!(
        admin_location(well_known, Some(b"http://example.test/x")).await,
        Some((302, "http://127.0.0.1:8081/hs-admin/".into()))
    );
    assert_eq!(admin_location(well_known, Some(b"")).await, None);
    assert_eq!(
        admin_location("/admin", None).await,
        Some((302, "http://127.0.0.1:8081/hs-admin/".into()))
    );
    assert_eq!(
        admin_location("/login/", None).await,
        Some((302, "http://127.0.0.1:8081/hs-login".into()))
    );
}

/// Embeds a block fetched are kept on the site, which every request's
/// reads share.
#[tokio::test(flavor = "multi_thread")]
async fn embeds_are_kept_on_the_site() {
    use hyscribe_render::site::Site as _;
    let db = Db::connect(&fixture_config()).await.unwrap();
    let site = Site::load(db, None, None).await.unwrap();
    let handle = tokio::runtime::Handle::current();
    tokio::task::spawn_blocking(move || {
        let first = Reads::new(&site, handle.clone());
        let second = Reads::new(&site, handle);
        let (one, two) = (
            first.oembed_cache().unwrap(),
            second.oembed_cache().unwrap(),
        );
        assert!(std::ptr::eq(one, two));
    })
    .await
    .unwrap();
}

/// A shorthand of the admin goes nowhere while the permalinks are plain.
#[tokio::test]
async fn admin_shorthands_need_pretty_permalinks() {
    let mut site = Arc::into_inner(oracle_site().await).unwrap();
    Arc::make_mut(&mut site.options).insert("permalink_structure".into(), Vec::new());
    site.build_rewriter();
    let uri: Uri = "/admin".parse().unwrap();
    let page = not_found(&site, false);
    let outcome = canonical::admin_locations(&site, &uri, Outcome::Page(Box::new(page)));
    assert!(matches!(outcome, Outcome::Page(_)));
}

/// The client's address has one source, `comment_post::client_ip` (ADR
/// 0031): outside tests no code names a forwarding header but its own
/// `X-Forwarded-For` read, and no other code takes the connection's peer
/// out of the request.
#[test]
fn only_client_ip_reads_a_forwarded_address() {
    let headers = [
        "\"x-forwarded-for\"",
        "\"forwarded\"",
        "\"x-real-ip\"",
        "\"cf-connecting-ip\"",
        "\"true-client-ip\"",
        "\"x-client-ip\"",
        "\"fastly-client-ip\"",
        "header::forwarded",
        "x_forwarded_for",
    ];
    let crates = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut folders = vec![crates];
    let mut found = Vec::new();
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(&folder).unwrap() {
            let path = entry.unwrap().path();
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            if path.is_dir() {
                if !["tests", "target", "guest"].contains(&name.as_str()) {
                    folders.push(path);
                }
                continue;
            }
            if !name.ends_with(".rs") || name == "tests.rs" {
                continue;
            }
            let text = std::fs::read_to_string(&path).unwrap().to_ascii_lowercase();
            let path = path.to_string_lossy().replace('\\', "/");
            for header in headers.iter().filter(|h| text.contains(*h)) {
                found.push(format!("{header} in {path}"));
            }
            if text.contains("peer(") && !path.ends_with("hyscribe-http/src/lib.rs") {
                found.push(format!("Peer in {path}"));
            }
        }
    }
    let expected = "\"x-forwarded-for\" in ";
    found
        .retain(|f| !(f.starts_with(expected) && f.ends_with("hyscribe-http/src/comment_post.rs")));
    assert_eq!(found, Vec::<String>::new());
}

/// `missing_salts_warning()` names the missing keys and salts in one line,
/// never a value of one, and says nothing when nothing is missing.
#[test]
fn the_missing_salts_warning_names_only_the_keys() {
    assert_eq!(missing_salts_warning(&[]), None);
    assert_eq!(
        missing_salts_warning(&["AUTH_KEY"]),
        Some(
            "warning: these keys and salts are missing or unusable, in .env and in the site's options: AUTH_KEY. Nobody can log in until they are set in .env.".to_string()
        )
    );
    let two = missing_salts_warning(&["AUTH_KEY", "NONCE_SALT"]).unwrap();
    assert!(two.contains(": AUTH_KEY, NONCE_SALT. Nobody"), "{two}");
}

/// A site with no keys or salts names all eight; a loaded option answers
/// for its own name, `SECRET_KEY` for the keys and `SECRET_SALT` for the
/// `auth` salt as `wp_salt()` takes them, and the eight configured ones
/// leave nothing; a refused login asks for the reason, which is printed
/// once and not again while the keys are missing.
#[tokio::test]
async fn a_site_names_the_salts_it_cannot_sign_with() {
    use hyscribe_config::Secret;
    let all = [
        "AUTH_KEY",
        "SECURE_AUTH_KEY",
        "LOGGED_IN_KEY",
        "NONCE_KEY",
        "AUTH_SALT",
        "SECURE_AUTH_SALT",
        "LOGGED_IN_SALT",
        "NONCE_SALT",
    ];
    // The install's own salts, however it stored them, are out of the
    // loaded options, so the names come from the test's arguments alone.
    let unsalted = |site: Site| {
        let mut bare = site;
        for name in all {
            Arc::make_mut(&mut bare.options).remove(&name.to_ascii_lowercase());
        }
        bare
    };
    let mut site = unsalted(Arc::into_inner(fixture_site(None).await).unwrap());
    assert_eq!(site.missing_salts(), all);
    // A stored option answers for its own name alone.
    Arc::make_mut(&mut site.options).insert("auth_key".into(), b"stored".to_vec());
    let missing = site.missing_salts();
    assert!(!missing.contains(&"AUTH_KEY"), "{missing:?}");
    assert_eq!(missing.len(), 7);
    Arc::make_mut(&mut site.options).remove("auth_key");
    // `SECRET_KEY` stands for every key and `SECRET_SALT` for the auth
    // salt; the other salts have no stand in.
    let site = site.with_salts(vec![
        ("SECRET_KEY", Secret::new("the one key")),
        ("SECRET_SALT", Secret::new("the auth salt")),
    ]);
    assert_eq!(
        site.missing_salts(),
        ["SECURE_AUTH_SALT", "LOGGED_IN_SALT", "NONCE_SALT"]
    );
    // The eight configured leave nothing missing, so a login has no reason
    // to print one.
    let salted: Vec<(&'static str, Secret)> = all
        .iter()
        .map(|name| (*name, Secret::new(format!("{name} value"))))
        .collect();
    let site = Arc::new(site.with_salts(salted));
    assert!(site.missing_salts().is_empty());
    assert_eq!(site.missing_salts_once(|_| None), None);
    // The bare site prints the reason the first time and never again.
    let bare = Arc::new(unsalted(Arc::into_inner(fixture_site(None).await).unwrap()));
    assert_eq!(
        bare.missing_salts_once(|_| None),
        missing_salts_warning(&all)
    );
    assert_eq!(bare.missing_salts_once(|_| None), None);
}

/// `WP::send_headers()` tests `empty( $this->query_vars['error'] )`, so an
/// `error` of `0` is none: the feed is answered as without it, with its
/// type, `Last-Modified` and `ETag`, and a 304 for the `ETag` it sent.
#[tokio::test]
async fn an_error_of_zero_is_no_error_for_a_feed() {
    let site = fixture_site(None).await;
    let plain = request(&site, "GET", "/?feed=rss2").await;
    assert_eq!(plain.status, StatusCode::OK);
    for uri in ["/?feed=rss2&error=0", "/?feed=rss2&error="] {
        let reply = request(&site, "GET", uri).await;
        assert_eq!(reply.status, StatusCode::OK, "{uri}");
        for name in [header::CONTENT_TYPE, header::LAST_MODIFIED, header::ETAG] {
            assert_eq!(reply.headers[&name], plain.headers[&name], "{uri} {name}");
        }
        let etag = plain.headers[header::ETAG].clone();
        let asked = Request::get(uri).header(header::IF_NONE_MATCH, etag);
        let again = router(site.clone())
            .oneshot(asked.body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(again.status(), StatusCode::NOT_MODIFIED, "{uri}");
    }
    // A real `error` still comes before the conditional GET.
    let etag = plain.headers[header::ETAG].clone();
    let asked = Request::get("/?feed=rss2&error=1").header(header::IF_NONE_MATCH, etag);
    let again = router(site.clone())
        .oneshot(asked.body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(again.status(), StatusCode::OK);
}

#[test]
fn a_day_the_month_does_not_have_is_an_invalid_date() {
    let invalid = |query: &str| {
        let query = query
            .split('&')
            .map(|pair| pair.split_once('=').unwrap())
            .map(|(k, v)| (k.to_owned(), v.to_owned()))
            .collect();
        query::date_query(&query).invalid
    };
    assert!(invalid("year=2026&monthnum=2&day=30"));
    assert!(invalid("year=2026&monthnum=4&day=31"));
    assert!(invalid("year=1900&monthnum=2&day=29"));
    assert!(invalid("year=4294967297&monthnum=1&day=1"));
    assert!(!invalid("year=2024&monthnum=2&day=29"));
    assert!(!invalid("year=2026&monthnum=12&day=31"));
    assert!(!invalid("year=2026&day=31"));
}

/// What an extension's page template is offered for: the post type of a
/// single post or of a post type's archive, the taxonomy of a term archive
/// of an extension's, and nothing for any other page.
#[test]
fn the_template_loader_s_request_names_its_type_or_taxonomy() {
    use hyscribe_render::site::{Archive, PostTypeObject, Request as Page};
    let of = |page: &Page| {
        let queried = queried(page);
        (queried.post_type, queried.taxonomy)
    };
    let post = hyscribe_model::Post {
        post_type: "ext_product".into(),
        ..Default::default()
    };
    let single = Page {
        singular: true,
        posts: vec![post.clone()],
        ..Default::default()
    };
    assert_eq!(of(&single), (Some("ext_product".into()), None));
    // A list of posts is no single post.
    let list = Page {
        posts: vec![post],
        ..Default::default()
    };
    assert_eq!(of(&list), (None, None));
    let empty = Page {
        singular: true,
        ..Default::default()
    };
    assert_eq!(of(&empty), (None, None));
    let archive = Page {
        archive: Some(Archive::PostType(
            "ext_product".into(),
            PostTypeObject {
                label: Vec::new(),
                has_archive: Vec::new(),
                hierarchical: false,
                public: true,
            },
        )),
        ..Default::default()
    };
    assert_eq!(of(&archive), (Some("ext_product".into()), None));
    let custom = Page {
        archive: Some(Archive::Custom("ext_product_cat".into(), Vec::new(), None)),
        ..Default::default()
    };
    assert_eq!(of(&custom), (None, Some("ext_product_cat".into())));
    let year = Page {
        archive: Some(Archive::Year),
        ..Default::default()
    };
    assert_eq!(of(&year), (None, None));
}

/// A template is offered for a page only when the request is of a
/// published page: not a draft or private one, not a post, not a list.
#[test]
fn the_template_loader_s_page_is_a_published_one() {
    use hyscribe_render::site::Request as Page;
    let of = |post_type: &str, status: &str, singular: bool| {
        let post = hyscribe_model::Post {
            id: 7502,
            post_type: post_type.into(),
            status: status.into(),
            ..Default::default()
        };
        let page = Page {
            singular,
            posts: vec![post],
            ..Default::default()
        };
        queried(&page).page
    };
    assert_eq!(of("page", "publish", true), Some(7502));
    for (post_type, status, singular) in [
        ("page", "draft", true),
        ("page", "private", true),
        ("page", "future", true),
        ("post", "publish", true),
        ("ext_product", "publish", true),
        ("page", "publish", false),
    ] {
        assert_eq!(
            of(post_type, status, singular),
            None,
            "{post_type} {status}"
        );
    }
    assert_eq!(queried(&Page::default()).page, None);
}

/// What a search page costs next to the home page, over 5,000 added posts
/// of about 2 KB, which are deleted after. `cargo test -p hyscribe-http
/// --lib -- --ignored --nocapture search_page_costs`.
#[tokio::test]
#[ignore = "a measurement, not a check"]
async fn search_page_costs() {
    let insert = "INSERT INTO wp_posts (post_author, post_date, post_date_gmt, post_content, post_title, \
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
         WHERE seq <= 5000";
    hyscribe_testkit::writes::run_sql(&fixture_config(), insert.into())
        .await
        .unwrap();
    let site = fixture_site(None).await;
    for cache in [false, true] {
        hyscribe_db::cache::configure(hyscribe_db::cache::Settings::new(
            hyscribe_config::ObjectCache {
                on: Some(cache),
                size_mib: 64,
                ttl_seconds: 60,
            },
            hyscribe_config::Mode::Primary,
            None,
        ));
        for uri in ["/", "/?s=post+42", "/?s=lorem", "/?s=zzzz"] {
            let _ = request(&site, "GET", uri).await;
            let runs = 20u32;
            let started = std::time::Instant::now();
            for _ in 0..runs {
                let reply = request(&site, "GET", uri).await;
                assert_eq!(reply.status, StatusCode::OK, "{uri}");
            }
            println!(
                "object cache {cache} {uri}: {:?} a page",
                started.elapsed() / runs
            );
            println!("{uri}: cache {:?}", site.db.cache_stats());
        }
    }
    hyscribe_testkit::writes::run_sql(
        &fixture_config(),
        "DELETE FROM wp_posts WHERE post_name LIKE 'cost-post-%'".into(),
    )
    .await
    .unwrap();
}

/// A 404's ID goes to the post's link with `feed=rss` as `feed=rss2`, as
/// every redirect of a request does.
#[test]
fn a_404_s_redirect_to_a_post_writes_rss_as_rss2() {
    let post = Post {
        id: 1,
        post_type: "post".into(),
        ..Post::default()
    };
    for query in ["error=404&p=1&feed=rss", "feed=rss&p=1&error=404"] {
        let link = post_location("http://example.test/?p=1", &post, Some(query));
        assert!(
            link.ends_with("feed=rss2") || link.contains("feed=rss2&"),
            "{link}"
        );
        assert!(
            !link.contains("feed=rss&") && !link.ends_with("feed=rss"),
            "{link}"
        );
    }
}

/// A post with a pretty link loses the argument that asked for it by ID,
/// and keeps the others; with a plain link the argument stays, a page's as
/// `page_id`.
#[test]
fn a_pretty_link_drops_the_argument_that_asked_by_id() {
    for (post_type, var) in [
        ("post", "p"),
        ("page", "page_id"),
        ("attachment", "attachment_id"),
    ] {
        let post = Post {
            id: 1,
            post_type: post_type.into(),
            ..Post::default()
        };
        let asked = format!("{var}=1&x=2");
        let pretty = post_location("http://example.test/hello/", &post, Some(&asked));
        assert_eq!(pretty, "http://example.test/hello/?x=2", "{post_type}");
        let plain = format!("http://example.test/?{var}=1");
        let kept = post_location(&plain, &post, Some(&asked));
        assert_eq!(kept, format!("{plain}&x=2"), "{post_type}");
    }
    let attachment = Post {
        id: 1,
        post_type: "attachment".into(),
        ..Post::default()
    };
    for asked in ["p=1&x=2", "page_id=1&x=2"] {
        assert_eq!(
            post_location(
                "http://example.test/?attachment_id=1",
                &attachment,
                Some(asked)
            ),
            "http://example.test/?attachment_id=1&x=2",
            "{asked}"
        );
    }
}

/// An extension with a callback on one hook, which answers `own.php`.
struct OnlyOn(&'static str);

impl hyscribe_model::hooks::Dispatch for OnlyOn {
    fn attached(&self, hook: &str) -> bool {
        hook == self.0
    }

    fn filter(&self, hook: &str, _: Value, _: &[Value]) -> Value {
        assert_eq!(hook, self.0);
        Value::Array(vec![(Key::Int(0), Value::String(b"own.php".into()))])
    }

    fn action(&self, hook: &str, _: &[Value]) {
        panic!("{hook}");
    }
}

/// The types no extension filters keep their names beside one that is.
#[test]
fn a_template_type_without_a_filter_keeps_its_names() {
    let dispatch: Arc<dyn hyscribe_model::hooks::Dispatch> =
        Arc::new(OnlyOn("search_template_hierarchy"));
    let given = ["category-x", "category", "search", "index"].map(String::from);
    let kept = hyscribe_model::hooks::scoped(&dispatch, || {
        let request = hyscribe_render::site::Request::default();
        super::template_hierarchy(&request, given.to_vec(), true, &|names| {
            names.iter().any(|name| name == "index")
        })
    });
    assert_eq!(kept, ["category-x", "category", "own", "index"]);
}

/// `{$type}_template_hierarchy` is handed each type's names as files, in the
/// template loader's order until one is found; an answer takes their place.
#[test]
fn each_type_s_template_hierarchy_is_filtered_until_one_is_found() {
    use hyscribe_model::Post;
    use hyscribe_render::site::Request;
    let names = |list: &[&str]| list.iter().map(|n| n.to_string()).collect::<Vec<_>>();
    let files = |list: &[&str]| {
        let files = list.iter().enumerate();
        let files = files.map(|(at, f)| (Key::Int(at as i64), Value::String(f.as_bytes().into())));
        Value::Array(files.collect())
    };
    let post = |post_type: &str| Request {
        singular: true,
        attachment: post_type == "attachment",
        posts: vec![Post {
            post_type: post_type.into(),
            ..Post::default()
        }],
        ..Request::default()
    };
    let list = Request::default();
    let run = |request: &Request, given: &[&str], answers: &[(&str, Value)], has: &str| {
        let has = |names: &[String]| names.iter().any(|name| name == has);
        let (kept, fired) = hyscribe_testkit::hooks::recorded(answers, || {
            super::template_hierarchy(request, names(given), true, &has)
        });
        let fired: Vec<(String, Value)> = fired.into_iter().map(|(h, v, _)| (h, v)).collect();
        (kept, fired)
    };
    let search = "search_template_hierarchy";
    let shop = files(&["product-search-results", "search.php", "x.html", ""]);
    let (kept, fired) = run(
        &list,
        &["search", "index"],
        &[(search, shop)],
        "product-search-results",
    );
    let ours = names(&["product-search-results", "search", "x", "index"]);
    assert_eq!(kept, ours);
    assert_eq!(fired, [(search.to_string(), files(&["search.php"]))]);
    // None is found but the last: every type is asked, home's with index.
    let asked = |request: &Request, given: &[&str]| -> Vec<(String, Value)> {
        run(request, given, &[], "index").1
    };
    let hook = |kind: &str, list: &[&str]| (format!("{kind}_template_hierarchy"), files(list));
    assert_eq!(
        asked(&list, &["front-page", "home", "index"]),
        [
            hook("frontpage", &["front-page.php"]),
            hook("home", &["home.php", "index.php"]),
        ]
    );
    for (first, kind) in [
        ("404", "404"),
        ("category-a", "category"),
        ("tag-a", "tag"),
        ("taxonomy-a-b", "taxonomy"),
        ("author-a", "author"),
        ("date", "date"),
        ("archive-book", "archive"),
    ] {
        let first_file = format!("{first}.php");
        assert_eq!(
            asked(&list, &[first, "index"]),
            [hook(kind, &[&first_file]), hook("index", &["index.php"])]
        );
    }
    assert_eq!(
        asked(
            &post("page"),
            &[
                "front-page",
                "privacy-policy",
                "archive-x",
                "page",
                "singular",
                "index"
            ]
        ),
        [
            hook("frontpage", &["front-page.php"]),
            hook("privacypolicy", &["privacy-policy.php"]),
            hook("page", &["archive-x.php", "page.php"]),
            hook("singular", &["singular.php"]),
            hook("index", &["index.php"]),
        ]
    );
    assert_eq!(
        asked(
            &post("attachment"),
            &[
                "image",
                "attachment",
                "single-attachment",
                "single",
                "index"
            ]
        ),
        [
            hook("attachment", &["image.php", "attachment.php"]),
            hook("single", &["single-attachment.php", "single.php"]),
            hook("index", &["index.php"]),
        ]
    );
    // The front page's is found, and `frontpage_template` may yet refuse it.
    let (_, fired) = run(&list, &["front-page", "home", "index"], &[], "front-page");
    assert_eq!(fired.len(), 3);
    // One name, or none, as `locate_template()` takes them.
    let one = Value::String(b"page-x.php".to_vec());
    let (kept, _) = run(
        &post("page"),
        &["page"],
        &[("page_template_hierarchy", one)],
        "",
    );
    assert_eq!(kept, names(&["page-x"]));
    let many = files(&["a.php"; 70]);
    let many = [("page_template_hierarchy", many)];
    let (kept, _) = run(&post("page"), &["page", "index"], &many, "");
    assert_eq!(kept.len(), 65);
    // A classic theme's are file names; nothing attached changes nothing.
    let (kept, _) =
        hyscribe_testkit::hooks::recorded(&[(search, files(&["results", "search.php"]))], || {
            super::template_hierarchy(&list, names(&["search", "index"]), false, &|_| true)
        });
    assert_eq!(kept, names(&["search", "index"]));
    let as_is = super::template_hierarchy(&list, names(&["search", "index"]), true, &|_| false);
    assert_eq!(as_is, names(&["search", "index"]));
}

/// `frontpage_template` is handed the front page file the theme has, the
/// type and the hierarchy; an empty answer drops `front-page` from the
/// candidates, any other keeps it, and without it nothing is asked.
#[test]
fn the_frontpage_template_filter_can_turn_the_template_off() {
    let names = |list: &[&str]| list.iter().map(|n| n.to_string()).collect::<Vec<_>>();
    let all = names(&["front-page", "home", "index"]);
    let answer = |value: hyscribe_phpser::Value, has: bool| {
        hyscribe_testkit::hooks::recorded(&[("frontpage_template", value)], || {
            super::frontpage_template(all.clone(), &|| has)
        })
    };
    let text = |t: &str| hyscribe_phpser::Value::String(t.as_bytes().to_vec());
    let (kept, fired) = answer(text("front-page.php"), true);
    assert_eq!(kept, all);
    assert_eq!(fired[0].1, text("front-page.php"));
    assert_eq!(fired[0].2[0], text("frontpage"));
    let (off, _) = answer(text(""), true);
    assert_eq!(off, names(&["home", "index"]));
    let (none, fired) = answer(text("x"), false);
    assert_eq!(none, all);
    assert_eq!(fired[0].1, text(""));
    let (_, fired) = hyscribe_testkit::hooks::recorded(&[("frontpage_template", text(""))], || {
        super::frontpage_template(names(&["home", "index"]), &|| true)
    });
    assert!(fired.is_empty());
    assert_eq!(super::frontpage_template(all.clone(), &|| true), all);
}

/// A visitor's `orderby=none` leaves the main query its default order, and an
/// `order` beside it changes nothing.
#[tokio::test]
async fn an_order_of_none_is_the_default_one() {
    let site = fixture_site(None).await;
    for pairs in [
        &[("orderby", "none")][..],
        &[("orderby", "none"), ("order", "asc")],
    ] {
        let query = pairs
            .iter()
            .map(|(name, value)| (name.to_string(), value.to_string()))
            .collect();
        let order = post_query(&site, &query, false, vec![], false).order;
        assert_eq!(order, PostQuery::default().order, "{pairs:?}");
    }
}

/// A block theme without a `front-page` template hands `frontpage_template`
/// no file, and the page is its next template's.
#[tokio::test(flavor = "multi_thread")]
async fn the_frontpage_template_filter_sees_what_the_block_theme_has() {
    use hyscribe_phpser::Value;
    let site = fixture_site(None).await;
    let recorder = hyscribe_testkit::hooks::Recorder::new(&[], &[]);
    let dispatch: Arc<dyn hyscribe_model::hooks::Dispatch> = recorder.clone();
    let page = hyscribe_model::hooks::within(Some(dispatch), request(&site, "GET", "/"));
    assert_eq!(page.await.status, StatusCode::OK);
    let fired = recorder.fired();
    let given: Vec<&Value> = fired
        .iter()
        .filter(|(hook, _, _)| hook == "frontpage_template")
        .map(|(_, value, _)| value)
        .collect();
    assert_eq!(given, [&Value::String(Vec::new())]);
}

/// A page, a feed and a REST answer all stop with their request, and what
/// they made then is no answer: the page cache keeps none of it, as it does
/// a whole answer.
#[tokio::test(flavor = "multi_thread")]
async fn rendering_past_the_time_limit_fails_the_answer() {
    const FAILED: StatusCode = StatusCode::INTERNAL_SERVER_ERROR;
    let (none, enough) = (Duration::ZERO, Duration::from_secs(30));
    let home = fixture_site(None).await.home.clone();
    for (first, answered, second, then) in [
        (none, FAILED, enough, StatusCode::OK),
        (enough, StatusCode::OK, none, StatusCode::OK),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let cache = page_cache::PageCache::open(dir.path(), &home, 600, 1 << 24).unwrap();
        let cache = Arc::new(cache);
        for (limit, status) in [(first, answered), (second, then)] {
            let site = Arc::try_unwrap(fixture_site(None).await).ok().unwrap();
            let site = Arc::new(site.with_time_limit(limit));
            // The routes alone, without the 503 of `time_limited`.
            let app = Router::new().fallback(page).with_state(site);
            let app = cached(app, (Some(Arc::clone(&cache)), None));
            for path in ["/", "/?feed=rss2", "/?rest_route=/wp/v2/posts"] {
                let request = Request::get(path).body(Body::empty()).unwrap();
                let response = app.clone().oneshot(request).await.unwrap();
                // The REST API's answers are never kept.
                let rest = path.contains("rest_route") && limit == none;
                let expected = if rest { FAILED } else { status };
                assert_eq!(response.status(), expected, "{path} {limit:?}");
            }
        }
    }
}

/// The favicon's own read of the site icon fails after the page's reads
/// answered: a site over tables that hold the icon's post and no post meta.
#[tokio::test(flavor = "multi_thread")]
async fn a_failed_read_of_the_site_icon_fails_the_request() {
    use crate::tests::private_views::execute;
    let tables = [
        "posts",
        "terms",
        "term_taxonomy",
        "term_relationships",
        "users",
        "usermeta",
        "comments",
        "commentmeta",
        "options",
    ];
    let mut config = fixture_config();
    for table in tables {
        let sql = format!("CREATE TABLE IF NOT EXISTS fav_{table} LIKE wp_{table}");
        execute(&config, &sql).await;
    }
    execute(&config, "DELETE FROM fav_posts").await;
    let copy = "INSERT INTO fav_posts SELECT * FROM wp_posts WHERE ID = 1";
    execute(&config, copy).await;
    let icon = "UPDATE fav_posts SET post_type = 'attachment', post_status = 'inherit'";
    execute(&config, icon).await;
    config.prefix = hyscribe_config::Prefix::new("fav_").unwrap();
    let rewriter = crate::rewrite::Rewriter::of_types(Vec::new(), Vec::new());
    let site = crate::tests::site_over(rewriter, config.clone()).await;
    let mut site = Arc::into_inner(site).unwrap();
    Arc::make_mut(&mut site.options).insert("site_icon".into(), b"1".to_vec());
    let reply = request(&Arc::new(site), "GET", "/?favicon=1").await;
    for table in tables {
        execute(&config, &format!("DROP TABLE fav_{table}")).await;
    }
    assert_eq!(reply.status, StatusCode::INTERNAL_SERVER_ERROR);
    assert!(
        reply
            .body
            .contains("Error establishing a database connection")
    );
}

/// pluggable.php:1518. A false location leaves the response without a
/// redirect. A replacement is sanitized as a header, not HTML.
#[tokio::test]
async fn the_favicon_uses_the_filtered_location() {
    let site = oracle_site().await;
    for (answer, expected) in [
        (Value::Bool(false), None),
        (
            Value::String(b"/i con?a=1&b=2%0a".to_vec()),
            Some("/i%20con?a=1&b=2"),
        ),
    ] {
        let recorder =
            hyscribe_testkit::hooks::Recorder::new(&[("get_site_icon_url", answer)], &[]);
        let reply =
            hyscribe_model::hooks::within(Some(recorder), request(&site, "GET", "/?favicon=1"))
                .await;
        assert_eq!(
            reply.status,
            if expected.is_some() {
                StatusCode::FOUND
            } else {
                StatusCode::OK
            }
        );
        assert_eq!(
            reply
                .headers
                .get(header::LOCATION)
                .map(|v| v.to_str().unwrap()),
            expected
        );
        assert_eq!(
            reply
                .headers
                .get("x-redirect-by")
                .map(|v| v.to_str().unwrap()),
            expected.map(|_| "WordPress")
        );
        assert_eq!(reply.body, "");
    }
}
