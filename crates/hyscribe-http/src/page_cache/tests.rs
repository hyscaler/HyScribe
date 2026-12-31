// SPDX-License-Identifier: AGPL-3.0-or-later

//! The page cache's key, entries and serving, over a stand in route.

use super::*;
use axum::Router;
use axum::body::Body;
use std::sync::atomic::{AtomicUsize, Ordering};
use tower::ServiceExt;

/// The test router's page cache: with `HYSCRIBE_TEST_PAGE_CACHE=check`, one
/// in check mode for `site`, in a folder of its own.
pub(crate) fn from_env(site: &crate::Site) -> Option<Arc<PageCache>> {
    let check = std::env::var("HYSCRIBE_TEST_PAGE_CACHE");
    checking(site, check.as_deref() == Ok("check"))
}

/// Drops a pending delayed repurge after a test's own finished write, so
/// slow test renders do not purge entries filled since.
pub(crate) fn settle(cache: &PageCache) {
    cache.lock().repurge = None;
}

fn checking(site: &crate::Site, on: bool) -> Option<Arc<PageCache>> {
    if !on {
        return None;
    }
    let dir = tempfile::tempdir().unwrap().keep();
    let cache = PageCache::open(&dir, &site.home, 600, 1 << 30).unwrap();
    Some(Arc::new(cache.checking()))
}

fn uri(text: &str) -> Uri {
    text.parse().unwrap()
}

fn headers(pairs: &[(&str, &str)]) -> HeaderMap {
    let mut map = HeaderMap::new();
    for (name, value) in pairs {
        map.append(
            HeaderName::from_bytes(name.as_bytes()).unwrap(),
            HeaderValue::from_str(value).unwrap(),
        );
    }
    map
}

fn keyed(target: &str, pairs: &[(&str, &str)]) -> Option<Key> {
    key(
        "http://site.test",
        &Method::GET,
        &uri(target),
        &headers(pairs),
    )
}

/// A list sorted by a visitor's `orderby` or `order` is never kept, so two
/// orders are never mixed up and the sorts a visitor can ask for take no
/// room.
#[test]
fn sorted_lists_are_not_keyed() {
    for target in [
        "/?orderby=title",
        "/?order=asc",
        "/category/x/?orderby=title&order=asc",
        "/?orderby%5Btitle%5D=asc",
        "/?s=a&orderby=title",
    ] {
        assert!(keyed(target, &[]).is_none(), "{target}");
    }
    assert!(keyed("/?cat=1&paged=2", &[]).is_some());
}

/// Only visitors' plain requests for content have a key.
#[test]
fn only_visitors_plain_requests_are_keyed() {
    assert!(keyed("/", &[]).is_some());
    let head = key(
        "http://site.test",
        &Method::HEAD,
        &uri("/"),
        &HeaderMap::new(),
    );
    assert_eq!(head, keyed("/", &[]));
    for method in [Method::POST, Method::PUT, Method::DELETE, Method::OPTIONS] {
        assert_eq!(key("h", &method, &uri("/"), &HeaderMap::new()), None);
    }
    for cookie in [
        "hyscribe_logged_in_abc=x",
        "hyscribe_sec_abc=x",
        "hyscribe_abc=x",
        "hyscribe_test_cookie=WP",
        "wordpress_logged_in_abc=x",
        "wordpress_sec_abc=x",
        "wordpress_test_cookie=WP",
        "wp-postpass_abc=x",
        "wp-settings-1=x",
        "wp_lang=fr",
        "comment_author_abc=Ann",
        "_ga=1; comment_author_email_abc=a@b.test",
        " wordpress_abc=x",
    ] {
        assert_eq!(keyed("/", &[("cookie", cookie)]), None, "{cookie}");
    }
    assert_eq!(
        keyed("/", &[("accept", "application/json")]),
        None,
        "a theme may answer JSON requests otherwise"
    );
    let ie = "Mozilla/4.0 (compatible; MSIE 8.0; Windows NT 6.1)";
    assert_eq!(keyed("/", &[("user-agent", ie)]), None);
    assert_eq!(
        keyed("/", &[("cookie", "_ga=1; theme=dark")]),
        keyed("/", &[])
    );
    for name in [
        "if-modified-since",
        "if-none-match",
        "if-match",
        "if-unmodified-since",
        "if-range",
        "range",
        "authorization",
    ] {
        assert_eq!(keyed("/", &[(name, "x")]), None, "{name}");
    }
}

/// Query arguments outside the content selecting vars are never cached.
#[test]
fn only_content_query_vars_are_keyed() {
    for target in [
        "/?p=1",
        "/?page_id=2&cpage=1",
        "/?cat=1&paged=2",
        "/?feed=rss2",
        "/?sitemap=posts&sitemap-subtype=post&paged=1",
        "/?m=202601&year=2026&monthnum=1&day=1&w=1",
        "/?name=a&pagename=b&category_name=c&author=1&author_name=d",
        "/?attachment=a&attachment_id=1&post_type=post&taxonomy=t&term=x",
        "/?embed=true&page=2&tag=t&sitemap-subtype=post",
    ] {
        assert!(keyed(target, &[]).is_some(), "{target}");
    }
    for target in [
        "/?p=1&preview=true",
        "/?preview_id=1&preview_nonce=abc",
        "/?_wpnonce=abc",
        "/?replytocom=1",
        "/?unapproved=1&moderation-hash=x",
        "/?rest_route=/wp/v2/posts",
        "/?error=404",
        "/?p[]=1",
        "/?P=1",
        "/?p=1&",
        "/?utm_source=x",
    ] {
        assert_eq!(keyed(target, &[]), None, "{target}");
    }
}

/// A search alone is keyed, a short one: with any other argument, a second
/// `s`, a list, or more than 200 bytes it never is.
#[test]
fn only_a_lone_short_search_is_keyed() {
    let long = |n: usize| format!("/?s={}", "a".repeat(n));
    for target in ["/?s=hello", "/?s=post+42", "/?s=", &long(200)] {
        assert!(keyed(target, &[]).is_some(), "{target}");
    }
    for target in [
        "/?s=a&p=1",
        "/?p=1&s=a",
        "/?s=a&s=b",
        "/?s=a&",
        "/?s",
        "/?S=x",
        "/?s[]=x",
        &long(201),
    ] {
        assert_eq!(keyed(target, &[]), None, "{target}");
    }
    assert_eq!(
        keyed("/?s=a", &[("cookie", "wordpress_logged_in_x=y")]),
        None
    );
    assert_eq!(keyed("/?s=a", &[("if-none-match", "x")]), None);
}

/// The key is the home, path and raw query only: headers the client sets
/// cannot reach it, and each part tells entries apart.
#[test]
fn the_key_is_home_path_and_query() {
    let plain = keyed("/a/", &[]);
    for pairs in [
        &[("host", "evil.test")][..],
        &[("x-forwarded-host", "evil.test")],
        &[("x-forwarded-proto", "https")],
        &[("x-forwarded-for", "10.0.0.1")],
        &[("user-agent", "bot"), ("accept-encoding", "gzip")],
    ] {
        assert_eq!(keyed("/a/", pairs), plain);
    }
    assert_eq!(keyed("http://evil.test/a/", &[]), plain);
    let other_home = key(
        "http://other.test",
        &Method::GET,
        &uri("/a/"),
        &HeaderMap::new(),
    );
    assert_ne!(other_home, plain);
    assert_ne!(keyed("/a/?", &[]), plain);
    assert_ne!(keyed("/a", &[]), plain);
    assert_ne!(keyed("/?p=1&page=2", &[]), keyed("/?page=2&p=1", &[]));
}

/// The fuzz target's key: what HTTP allows, as `key` reads it.
#[test]
fn keys_of_bytes() {
    let cookie: (&[u8], &[u8]) = (b"cookie", b"wp-postpass_x=1");
    assert_eq!(key_of(b"GET", b"/?p=1", &[]), keyed("/?p=1", &[]));
    assert_eq!(key_of(b"GET", b"/", &[cookie]), None);
    assert_eq!(key_of(b"G T", b"/", &[]), None);
    assert_eq!(key_of(b"GET", b"/ x", &[]), None);
    assert_eq!(key_of(b"GET", b"/", &[(b"a b", b"")]), None);
    assert_eq!(key_of(b"GET", b"/", &[(b"a", b"\n")]), None);
}

/// A key's file is two folders deep in hex, whatever the request.
#[test]
fn file_names_are_hashes() {
    let path = keyed("/../../etc/passwd", &[]).unwrap().relative_path();
    let parts: Vec<String> = path.iter().map(|p| p.to_string_lossy().into()).collect();
    assert_eq!(parts.len(), 2);
    assert_eq!((parts[0].len(), parts[1].len()), (2, 62));
    assert!(parts.concat().bytes().all(|b| b.is_ascii_hexdigit()));
}

#[test]
fn gzip_is_taken_as_accept_encoding_says() {
    let takes = |value: &str| accepts_gzip(&headers(&[("accept-encoding", value)]));
    for value in [
        "gzip",
        "GZip",
        "br, gzip;q=0.5",
        "*",
        "deflate, *;q=1",
        "gzip; q=1.0",
    ] {
        assert!(takes(value), "{value}");
    }
    for value in [
        "br",
        "gzip;q=0",
        "gzip;q=0.000",
        "*;q=0",
        "gzip;q=0, *",
        "gzip;q=x",
        "",
    ] {
        assert!(!takes(value), "{value}");
    }
    assert!(!accepts_gzip(&HeaderMap::new()));
    let invalid = HeaderValue::from_bytes(b"\xffgzip").unwrap();
    let mut map = HeaderMap::new();
    map.insert(header::ACCEPT_ENCODING, invalid);
    assert!(!accepts_gzip(&map));
}

fn entry() -> Entry {
    let response = Response::builder()
        .status(StatusCode::OK)
        .header("content-type", "text/html; charset=UTF-8")
        .header("content-length", "1200")
        .header("link", "<http://site.test/>; rel=shortlink")
        .header(
            "link",
            "<http://site.test/wp-json/>; rel=\"https://api.w.org/\"",
        )
        .body(())
        .unwrap();
    Entry::new(7, &response.into_parts().0, b"<p>Hello</p>".repeat(100))
}

/// The length is not kept: the server sets the length of the copy it sends.
#[test]
fn entries_keep_no_length() {
    let entry = entry();
    let names: Vec<&str> = entry.headers.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(names, ["content-type", "link", "link"]);
}

/// An entry reads back as written; anything else is none.
#[test]
fn entries_read_back_whole_or_not_at_all() {
    let entry = entry();
    let bytes = entry.encode();
    assert_eq!(Entry::decode(&bytes), Some(entry));
    for end in 0..bytes.len() {
        assert_eq!(Entry::decode(&bytes[..end]), None, "{end}");
    }
    let mut longer = bytes.clone();
    longer.push(0);
    assert_eq!(Entry::decode(&longer), None);
    let mut status = bytes.clone();
    status[14..16].copy_from_slice(&1000u16.to_be_bytes());
    assert_eq!(Entry::decode(&status), None);
    let named = bytes.iter().position(|&b| b == b'c').unwrap();
    let mut name = bytes.clone();
    name[named] = b' ';
    assert_eq!(Entry::decode(&name), None);
    let valued = bytes.windows(4).position(|w| w == b"text").unwrap();
    let mut value = bytes;
    value[valued] = b'\n';
    assert_eq!(Entry::decode(&value), None);
}

/// The gzip copy inflates to the body, with its check and length.
#[test]
fn the_gzip_copy_is_the_body() {
    let entry = entry();
    let (head, rest) = entry.gzip.split_at(10);
    assert_eq!(head, [0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 0xff]);
    let (deflated, tail) = rest.split_at(rest.len() - 8);
    let inflated = miniz_oxide::inflate::decompress_to_vec(deflated).unwrap();
    assert_eq!(inflated, entry.body);
    assert_eq!(tail[..4], crc32fast::hash(&entry.body).to_le_bytes());
    assert_eq!(tail[4..], (entry.body.len() as u32).to_le_bytes());
    assert!(entry.gzip.len() < entry.body.len());
}

/// What the stand in route answers: its body, a status, extra headers and
/// whether it is marked cacheable.
#[derive(Clone)]
struct Answer {
    status: StatusCode,
    marked: bool,
    /// Marked as a search's as well.
    search: bool,
    headers: Vec<(&'static str, &'static str)>,
    body: Vec<u8>,
    delay: Duration,
}

impl Default for Answer {
    fn default() -> Answer {
        Answer {
            status: StatusCode::OK,
            marked: true,
            search: false,
            headers: vec![("content-type", "text/html; charset=UTF-8")],
            body: b"<html>page</html>".to_vec(),
            delay: Duration::ZERO,
        }
    }
}

/// A route answering `answer` and counting its renders, behind `cache`.
fn app(cache: &Arc<PageCache>, answer: Answer, renders: &Arc<AtomicUsize>) -> Router {
    route(answer, renders).layer(axum::middleware::from_fn_with_state(
        Arc::clone(cache),
        serve,
    ))
}

/// A route answering `answer` and counting its renders.
fn route(answer: Answer, renders: &Arc<AtomicUsize>) -> Router {
    let renders = Arc::clone(renders);
    let route = move || {
        let (answer, renders) = (answer.clone(), Arc::clone(&renders));
        async move {
            renders.fetch_add(1, Ordering::SeqCst);
            tokio::time::sleep(answer.delay).await;
            let mut response = Response::new(Body::from(answer.body));
            *response.status_mut() = answer.status;
            for (name, value) in answer.headers {
                response
                    .headers_mut()
                    .append(name, HeaderValue::from_static(value));
            }
            if answer.marked {
                response.extensions_mut().insert(Cacheable);
            }
            if answer.search {
                response.extensions_mut().insert(Search);
            }
            response
        }
    };
    Router::new().fallback(route)
}

fn cache_in(dir: &Path, ttl: u32, max: u64) -> Arc<PageCache> {
    Arc::new(PageCache::open(dir, "http://site.test", ttl, max).unwrap())
}

struct Got {
    status: StatusCode,
    headers: HeaderMap,
    body: Vec<u8>,
}

async fn get(app: &Router, method: &str, target: &str, pairs: &[(&str, &str)]) -> Got {
    let mut asked = axum::http::Request::builder().method(method).uri(target);
    for (name, value) in pairs {
        asked = asked.header(*name, *value);
    }
    let response = app.clone().oneshot(asked.body(Body::empty()).unwrap());
    let response = response.await.unwrap();
    let (parts, body) = response.into_parts();
    let body = axum::body::to_bytes(body, usize::MAX)
        .await
        .unwrap()
        .to_vec();
    Got {
        status: parts.status,
        headers: parts.headers,
        body,
    }
}

fn same(a: &Got, b: &Got) {
    assert_eq!(
        (a.status, &a.headers, &a.body),
        (b.status, &b.headers, &b.body)
    );
}

/// A hit is the miss's response, without rendering again; `HEAD` is
/// answered from the entry but never fills one.
#[tokio::test]
async fn a_hit_is_the_miss() {
    let dir = tempfile::tempdir().unwrap();
    let cache = cache_in(dir.path(), 600, 1 << 20);
    let renders = Arc::new(AtomicUsize::new(0));
    let app = app(&cache, Answer::default(), &renders);
    let head = get(&app, "HEAD", "/", &[]).await;
    assert_eq!(
        (head.status, renders.load(Ordering::SeqCst)),
        (StatusCode::OK, 1)
    );
    assert_eq!(cache.held().0, 0);
    let miss = get(&app, "GET", "/", &[]).await;
    let hit = get(&app, "GET", "/", &[]).await;
    same(&miss, &hit);
    assert_eq!(miss.body, b"<html>page</html>");
    let head = get(&app, "HEAD", "/", &[]).await;
    assert_eq!((head.status, &head.headers), (miss.status, &miss.headers));
    assert!(head.body.is_empty());
    assert_eq!(renders.load(Ordering::SeqCst), 2);
    assert_eq!(cache.held().0, 1);
    let zipped = get(&app, "GET", "/", &[("accept-encoding", "gzip")]).await;
    assert_eq!(zipped.headers["content-encoding"], "gzip");
    let length = |got: &Got| {
        got.headers[header::CONTENT_LENGTH]
            .to_str()
            .unwrap()
            .to_string()
    };
    assert_eq!(length(&miss), miss.body.len().to_string());
    assert_eq!(length(&zipped), zipped.body.len().to_string());
    assert_eq!(zipped.headers["vary"], "Accept-Encoding");
    let deflated = &zipped.body[10..zipped.body.len() - 8];
    assert_eq!(
        miniz_oxide::inflate::decompress_to_vec(deflated).unwrap(),
        miss.body
    );
    let public = Answer {
        headers: vec![("cache-control", "public, max-age=60")],
        ..Answer::default()
    };
    let shared = super::tests::app(&cache, public, &renders);
    let first = get(&shared, "GET", "/?p=9", &[]).await;
    assert_eq!(first.headers["cache-control"], "public, max-age=60");
    get(&shared, "GET", "/?p=9", &[]).await;
    assert_eq!(renders.load(Ordering::SeqCst), 4, "its own caching stands");
    let varied = Answer {
        headers: vec![("vary", "accept-encoding")],
        ..Answer::default()
    };
    let kept = super::tests::app(&cache, varied, &Arc::default());
    let first = get(&kept, "GET", "/?p=8", &[]).await;
    let second = get(&kept, "GET", "/?p=8", &[]).await;
    for got in [&first, &second] {
        let vary: Vec<&str> = got
            .headers
            .get_all(header::VARY)
            .iter()
            .map(|v| v.to_str().unwrap())
            .collect();
        assert_eq!(vary, ["Accept-Encoding"]);
    }
    assert_eq!(cache.held().0, 2, "varies as the cache's own answers");
    let other = get(&app, "GET", "/?p=1", &[("accept-encoding", "gzip")]).await;
    let again = get(&app, "GET", "/?p=1", &[("accept-encoding", "gzip")]).await;
    same(&other, &again);
    assert_eq!(renders.load(Ordering::SeqCst), 5);
}

/// What the route did not mark, or answered other than a plain 200 without
/// cookies or private caching, is passed on untouched and not stored.
#[tokio::test]
async fn unmarked_and_private_answers_are_not_stored() {
    let dir = tempfile::tempdir().unwrap();
    let cache = cache_in(dir.path(), 600, 1 << 20);
    let plain = Answer::default();
    let answers = [
        Answer {
            marked: false,
            ..plain.clone()
        },
        Answer {
            status: StatusCode::NOT_FOUND,
            ..plain.clone()
        },
        Answer {
            status: StatusCode::MOVED_PERMANENTLY,
            ..plain.clone()
        },
        Answer {
            headers: vec![("set-cookie", "a=b")],
            ..plain.clone()
        },
        Answer {
            headers: vec![("cache-control", "no-cache, must-revalidate, max-age=0")],
            ..plain.clone()
        },
        Answer {
            headers: vec![("cache-control", "Private")],
            ..plain.clone()
        },
        Answer {
            headers: vec![("cache-control", "no-store")],
            ..plain.clone()
        },
        Answer {
            headers: vec![("cache-control", "max-age=60")],
            ..plain.clone()
        },
        Answer {
            headers: vec![("expires", "Wed, 11 Jan 1984 05:00:00 GMT")],
            ..plain.clone()
        },
        Answer {
            headers: vec![("pragma", "public")],
            ..plain.clone()
        },
        Answer {
            headers: vec![("vary", "Cookie")],
            ..plain.clone()
        },
        Answer {
            headers: vec![("vary", "Accept-Encoding"), ("vary", "Cookie")],
            ..plain.clone()
        },
        Answer {
            body: vec![b'x'; MAX_ENTRY],
            ..plain.clone()
        },
    ];
    for (n, answer) in answers.into_iter().enumerate() {
        let renders = Arc::new(AtomicUsize::new(0));
        let app = app(&cache, answer.clone(), &renders);
        let target = format!("/?p={n}");
        let first = get(&app, "GET", &target, &[("accept-encoding", "gzip")]).await;
        let second = get(&app, "GET", &target, &[("accept-encoding", "gzip")]).await;
        same(&first, &second);
        assert_eq!((first.status, first.body), (answer.status, answer.body));
        assert!(!first.headers.contains_key("content-encoding"));
        assert_eq!(renders.load(Ordering::SeqCst), 2);
        assert_eq!(cache.held(), (0, 0));
    }
}

/// Requests the key refuses go straight to the route.
#[tokio::test]
async fn refused_requests_render() {
    let dir = tempfile::tempdir().unwrap();
    let cache = cache_in(dir.path(), 600, 1 << 20);
    let renders = Arc::new(AtomicUsize::new(0));
    let app = app(&cache, Answer::default(), &renders);
    for _ in 0..2 {
        get(&app, "GET", "/?s=x&y=1", &[]).await;
        get(&app, "GET", "/", &[("cookie", "wordpress_logged_in_x=y")]).await;
        get(&app, "POST", "/", &[]).await;
    }
    assert_eq!(renders.load(Ordering::SeqCst), 6);
    assert_eq!(cache.held().0, 0);
}

/// Concurrent misses of one key render once; the others are served its entry.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn one_fill_per_key() {
    let dir = tempfile::tempdir().unwrap();
    let cache = cache_in(dir.path(), 600, 1 << 20);
    let renders = Arc::new(AtomicUsize::new(0));
    let slow = Answer {
        delay: Duration::from_millis(300),
        ..Answer::default()
    };
    let app = app(&cache, slow, &renders);
    let asked = (0..16).map(|_| {
        let app = app.clone();
        tokio::spawn(async move { get(&app, "GET", "/", &[]).await })
    });
    let answers: Vec<Got> = futures_join(asked).await;
    assert_eq!(renders.load(Ordering::SeqCst), 1);
    for answer in &answers {
        same(answer, &answers[0]);
    }
    let unmarked = Answer {
        marked: false,
        delay: Duration::from_millis(200),
        ..Answer::default()
    };
    let renders = Arc::new(AtomicUsize::new(0));
    let app = super::tests::app(&cache, unmarked, &renders);
    let asked = (0..4).map(|_| {
        let app = app.clone();
        tokio::spawn(async move { get(&app, "GET", "/?p=2", &[]).await })
    });
    futures_join(asked).await;
    assert_eq!(renders.load(Ordering::SeqCst), 4);
}

async fn futures_join(tasks: impl Iterator<Item = tokio::task::JoinHandle<Got>>) -> Vec<Got> {
    let mut got = Vec::new();
    for task in tasks.collect::<Vec<_>>() {
        got.push(task.await.unwrap());
    }
    got
}

/// A purge empties the cache, and a fill begun before it stores nothing.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_purge_wins_over_a_fill_under_way() {
    let dir = tempfile::tempdir().unwrap();
    let cache = cache_in(dir.path(), 600, 1 << 20);
    let renders = Arc::new(AtomicUsize::new(0));
    let app = app(&cache, Answer::default(), &renders);
    get(&app, "GET", "/", &[]).await;
    assert_eq!(cache.held().0, 1);
    cache.purge();
    assert_eq!(cache.held(), (0, 0));
    get(&app, "GET", "/", &[]).await;
    assert_eq!(renders.load(Ordering::SeqCst), 2);
    let slow = Answer {
        delay: Duration::from_millis(300),
        ..Answer::default()
    };
    let app = super::tests::app(&cache, slow, &renders);
    let filling = tokio::spawn(async move { get(&app, "GET", "/?p=3", &[]).await });
    tokio::time::sleep(Duration::from_millis(100)).await;
    cache.purge();
    let answer = filling.await.unwrap();
    assert_eq!(answer.body, b"<html>page</html>");
    assert_eq!(cache.held(), (0, 0));
}

/// Entries past the time to live, gone from disk or damaged are misses.
#[tokio::test]
async fn stale_missing_and_damaged_entries_miss() {
    let dir = tempfile::tempdir().unwrap();
    let renders = Arc::new(AtomicUsize::new(0));
    let stale = cache_in(dir.path(), 60, 1 << 20);
    let app = app(&stale, Answer::default(), &renders);
    get(&app, "GET", "/", &[]).await;
    get(&app, "GET", "/", &[]).await;
    assert_eq!(renders.load(Ordering::SeqCst), 1);
    let key = keyed("/", &[]).unwrap();
    stale.lock().entries.get_mut(&key).unwrap().created -= 58;
    get(&app, "GET", "/", &[]).await;
    assert_eq!(
        renders.load(Ordering::SeqCst),
        1,
        "fresh for its last second"
    );
    stale.lock().entries.get_mut(&key).unwrap().created -= 2;
    get(&app, "GET", "/", &[]).await;
    assert_eq!(
        renders.load(Ordering::SeqCst),
        2,
        "stale at the time to live"
    );
    let cache = cache_in(dir.path(), 600, 1 << 20);
    let app = super::tests::app(&cache, Answer::default(), &renders);
    get(&app, "GET", "/", &[]).await;
    assert_eq!(renders.load(Ordering::SeqCst), 3);
    let file = dir
        .path()
        .join("pages")
        .join(keyed("/", &[]).unwrap().relative_path());
    std::fs::write(&file, b"HSPC1\n").unwrap();
    get(&app, "GET", "/", &[]).await;
    assert_eq!(cache.held().0, 1, "refilled after the damaged entry");
    std::fs::remove_file(&file).unwrap();
    get(&app, "GET", "/", &[]).await;
    assert_eq!(renders.load(Ordering::SeqCst), 5);
}

/// The entries stay within `PAGE_CACHE_MAX_SIZE`, the least recently used
/// leaving first.
#[tokio::test]
async fn eviction_keeps_the_size_limit() {
    let dir = tempfile::tempdir().unwrap();
    let size = MIN_WEIGHT;
    // Pages may take all but the searches' twentieth.
    let cache = cache_in(dir.path(), 600, size * 4);
    let renders = Arc::new(AtomicUsize::new(0));
    let app = app(&cache, Answer::default(), &renders);
    for p in 1..=3 {
        get(&app, "GET", &format!("/?p={p}"), &[]).await;
    }
    let counted = {
        let index = cache.lock();
        (index.clock, index.fills.1)
    };
    assert_eq!(counted.0, 3, "each fill is a use");
    assert!(counted.1 >= 1, "the second's fills are counted");
    get(&app, "GET", "/?p=1", &[]).await;
    get(&app, "GET", "/?p=4", &[]).await;
    assert!(cache.held().1 <= size * 3);
    let counted = renders.load(Ordering::SeqCst);
    get(&app, "GET", "/?p=1", &[]).await;
    assert_eq!(renders.load(Ordering::SeqCst), counted, "kept as last used");
    get(&app, "GET", "/?p=2", &[]).await;
    assert_eq!(renders.load(Ordering::SeqCst), counted + 1, "evicted");
    let health = cache.health();
    assert_eq!((health.ttl, health.max_size), (600, size * 4));
    assert_eq!((health.pages, health.bytes), (3, size * 3));
}

/// Past the second's fills, or when the folder cannot be written, the
/// answer is served as rendered, varying by encoding as a hit does, and
/// nothing is stored.
#[tokio::test]
async fn unstored_fills_serve_the_render() {
    let dir = tempfile::tempdir().unwrap();
    let cache = cache_in(dir.path(), 600, 1 << 20);
    let renders = Arc::new(AtomicUsize::new(0));
    let app = app(&cache, Answer::default(), &renders);
    for attempt in 0..10 {
        let second = now();
        cache.lock().fills = (second, FILLS_PER_SECOND);
        let first = get(&app, "GET", "/", &[]).await;
        assert_eq!(first.body, b"<html>page</html>");
        assert_eq!(first.headers["vary"], "Accept-Encoding");
        let filled_in = cache.lock().fills.0;
        if filled_in == second {
            assert_eq!(cache.held().0, 0);
            break;
        }
        assert!(attempt < 9, "the fill must finish in the second it starts");
        cache.purge();
    }
    cache.lock().fills = (0, FILLS_PER_SECOND);
    get(&app, "GET", "/", &[]).await;
    assert_eq!(cache.held().0, 1);
    std::fs::remove_dir_all(dir.path().join("pages")).unwrap();
    std::fs::write(dir.path().join("pages"), "").unwrap();
    let blocked = get(&app, "GET", "/", &[]).await;
    assert_eq!(blocked.body, b"<html>page</html>");
    assert_eq!(blocked.headers["vary"], "Accept-Encoding");
    assert_eq!(cache.held().0, 0, "the hit's file was gone too");
    // An unstored response that already carries `Vary: accept-encoding` still sends it once.
    let varied = Answer {
        headers: vec![("vary", "accept-encoding")],
        ..Answer::default()
    };
    let kept = super::tests::app(&cache, varied, &Arc::default());
    let once = get(&kept, "GET", "/?p=8", &[]).await;
    let vary: Vec<&str> = once
        .headers
        .get_all(header::VARY)
        .iter()
        .map(|v| v.to_str().unwrap())
        .collect();
    assert_eq!(vary, ["Accept-Encoding"]);
}

#[test]
fn serving_keeps_other_vary_names() {
    for values in [
        vec![("vary", "Cookie"), ("vary", "Accept")],
        vec![
            ("vary", "Cookie, , accept-encoding"),
            ("vary", "Accept, AcCePt-EnCoDiNg"),
        ],
    ] {
        let mut rendered = Response::new(Body::empty());
        *rendered.headers_mut() = headers(&values);
        let (parts, _) = rendered.into_parts();
        let body = b"page".to_vec();
        let entry = Entry::new(0, &parts, body.clone());
        let expected = HeaderValue::from_static("Cookie, Accept, Accept-Encoding");
        for response in [entry.response(false), unstored(parts, body)] {
            let vary: Vec<_> = response.headers().get_all(header::VARY).iter().collect();
            assert_eq!(vary, [&expected]);
        }
    }
}

/// The cache folder is emptied when the cache opens, and must be a folder.
#[test]
fn opening_empties_the_folder() {
    let dir = tempfile::tempdir().unwrap();
    let old = dir.path().join("pages/ab");
    std::fs::create_dir_all(&old).unwrap();
    std::fs::write(old.join("cd"), "old").unwrap();
    cache_in(dir.path(), 600, 1);
    assert!(!old.exists() && dir.path().join("pages").is_dir());
    let file = dir.path().join("file");
    std::fs::write(&file, "").unwrap();
    assert!(PageCache::open(&file, "h", 1, 1).is_err());
    std::fs::create_dir(dir.path().join("x")).unwrap();
    std::fs::write(dir.path().join("x/pages"), "").unwrap();
    assert!(PageCache::open(&dir.path().join("x"), "h", 1, 1).is_err());
    let cache = cache_in(dir.path(), 600, 1);
    std::fs::remove_dir_all(dir.path().join("pages")).unwrap();
    cache.purge();
    assert!(!dir.path().join("pages").exists());
}

/// A folder the process cannot write is an error when the cache opens.
#[cfg(unix)]
#[test]
fn opening_needs_a_writable_folder() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let locked = dir.path().join("y/pages/ab");
    std::fs::create_dir_all(&locked).unwrap();
    std::fs::write(locked.join("cd"), "").unwrap();
    let read_only = std::fs::Permissions::from_mode(0o500);
    std::fs::set_permissions(&locked, read_only).unwrap();
    assert!(PageCache::open(&dir.path().join("y"), "h", 1, 1).is_err());
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o700)).unwrap();
    let sealed = dir.path().join("sealed");
    std::fs::create_dir(&sealed).unwrap();
    std::fs::set_permissions(&sealed, std::fs::Permissions::from_mode(0o500)).unwrap();
    assert!(PageCache::open(&sealed.join("cache"), "h", 1, 1).is_err());
    std::fs::set_permissions(&sealed, std::fs::Permissions::from_mode(0o700)).unwrap();
}

/// `cache/`, `cache/pages/`, the folders in it and the entries are the
/// service's alone, whatever the umask, and an open sets a `cache/` others
/// could read back to `0700`.
#[cfg(unix)]
#[test]
fn entries_are_their_owner_s_alone() {
    use std::os::unix::fs::PermissionsExt;
    hyscribe_testkit::clear_umask();
    let dir = tempfile::tempdir().unwrap();
    let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
    let cache_dir = dir.path().join("cache");
    std::fs::create_dir(&cache_dir).unwrap();
    std::fs::set_permissions(&cache_dir, std::fs::Permissions::from_mode(0o777)).unwrap();
    let cache = cache_in(&cache_dir, 600, 1 << 20);
    let key = Key([7; 32]);
    assert!(cache.store(key, 0, &entry(), false));
    let root = cache_dir.join("pages");
    let file = root.join(key.relative_path());
    let folders = [&cache_dir, &root, &root.join("tmp"), &root.join("07")];
    assert_eq!(folders.map(|path| mode(path)), [0o700; 4]);
    assert_eq!(mode(&file), 0o600);
}

fn changes(options: &[&str], meta: &[(Table, &str)]) -> Changes {
    Changes {
        options: options.iter().map(|o| o.to_string()).collect(),
        meta_keys: meta.iter().map(|(t, k)| (*t, k.to_string())).collect(),
        ..Changes::default()
    }
}

/// Transients, the cron schedule, edit locks and a user's own settings
/// show on no page; anything else might, such as the Additional CSS.
#[test]
fn quiet_writes_are_the_unseen_ones() {
    assert!(quiet(&Changes::default()));
    let unseen = changes(
        &[
            "_transient_doing_cron",
            "cron",
            "_site_transient_update_core",
        ],
        &[
            (Table::Postmeta, "_edit_lock"),
            (Table::Usermeta, "wp_user-settings"),
            (Table::Usermeta, "wp_user-settings-time"),
            (Table::Usermeta, "wp_persisted_preferences"),
            (Table::Usermeta, "wp_dashboard_quick_press_last_post_id"),
            (Table::Usermeta, "session_tokens"),
        ],
    );
    assert!(quiet(&unseen));
    for seen in [
        changes(&["blogname"], &[]),
        changes(&["site_icon"], &[]),
        changes(&[], &[(Table::Postmeta, "_wp_attachment_metadata")]),
        changes(&[], &[(Table::Postmeta, "_wp_attached_file")]),
        // The Additional CSS: its theme mod, and its post saved or deleted.
        changes(&["theme_mods_twentytwentyfive"], &[]),
        Changes {
            unnamed: hyscribe_db::cache::Tables::default().with(Table::Posts),
            ..Changes::default()
        },
        changes(&["cron_backup"], &[]),
        changes(&["_transient"], &[]),
        changes(&["cron", "sidebars_widgets"], &[]),
        changes(&[], &[(Table::Postmeta, "_thumbnail_id")]),
        changes(&[], &[(Table::Postmeta, "user-settings")]),
        changes(&[], &[(Table::Usermeta, "description")]),
        changes(&[], &[(Table::Termmeta, "_edit_lock")]),
        Changes {
            unnamed: hyscribe_db::cache::Tables::default().with(Table::Options),
            ..Changes::default()
        },
        Changes::everything(),
    ] {
        assert!(!quiet(&seen), "{seen:?}");
    }
}

/// A change purges unless quiet, and purges again a moment later for a
/// commit still finishing.
#[tokio::test]
async fn changes_purge_unless_quiet() {
    let dir = tempfile::tempdir().unwrap();
    let cache = cache_in(dir.path(), 600, 1 << 20);
    let renders = Arc::new(AtomicUsize::new(0));
    let app = app(&cache, Answer::default(), &renders);
    get(&app, "GET", "/", &[]).await;
    cache.changed(&changes(&["_transient_doing_cron"], &[]));
    assert_eq!(cache.held().0, 1);
    cache.changed(&changes(&["blogname"], &[]));
    assert_eq!(cache.held().0, 0);
    let again = cache.lock().repurge.unwrap();
    assert!(again > Instant::now() + REPURGE_AFTER - Duration::from_millis(500));
    get(&app, "GET", "/", &[]).await;
    get(&app, "GET", "/", &[]).await;
    assert_eq!(renders.load(Ordering::SeqCst), 2, "filled after the purge");
    cache.lock().repurge = Some(Instant::now());
    get(&app, "GET", "/", &[]).await;
    assert_eq!(renders.load(Ordering::SeqCst), 3, "purged again");
    assert_eq!(cache.lock().repurge, None);
    cache.changed(&changes(&["site_icon"], &[]));
    assert_eq!(cache.held().0, 0);
    get(&app, "GET", "/", &[]).await;
    assert_eq!(renders.load(Ordering::SeqCst), 4, "the icon changed");
}

/// Whether the route marks the visitor's answer to `target` cacheable.
async fn marked(site: &Arc<crate::Site>, target: &str) -> (StatusCode, bool) {
    marked_with(site, target, "").await
}

/// [`marked`] with a `Cookie` header, none when `cookie` is empty.
async fn marked_with(site: &Arc<crate::Site>, target: &str, cookie: &str) -> (StatusCode, bool) {
    let (status, marks) = marks_with(site, target, cookie).await;
    (status, marks.0)
}

/// The site's page route as the tests call it, without the cache.
fn pages(site: &Arc<crate::Site>) -> Router {
    crate::layered(
        Router::new()
            .fallback(crate::page)
            .with_state(Arc::clone(site)),
        1 << 20,
        Duration::from_secs(30),
        crate::files::Statics::new(Arc::clone(site), crate::files::FOLDER_TTL),
    )
}

/// The status of the visitor's answer to `target` and whether the route
/// marks it cacheable and as a search's.
async fn marks_with(
    site: &Arc<crate::Site>,
    target: &str,
    cookie: &str,
) -> (StatusCode, (bool, bool)) {
    let mut asked = axum::http::Request::builder().uri(target);
    if !cookie.is_empty() {
        asked = asked.header(header::COOKIE, cookie);
    }
    let app = pages(site);
    let response = app.oneshot(asked.body(Body::empty()).unwrap()).await;
    let response = response.unwrap();
    let marks = (
        response.extensions().get::<Cacheable>().is_some(),
        response.extensions().get::<Search>().is_some(),
    );
    (response.status(), marks)
}

/// A search's first page is marked cacheable and as a search; its later
/// pages and a commenter's are not marked at all.
#[tokio::test]
async fn routes_mark_a_search_s_first_page_only() {
    let site = crate::tests::oracle_site().await;
    for target in ["/?s=post", "/?s=", "/?s=post&paged=1", "/?s=zzzzqqq"] {
        let (status, marks) = marks_with(&site, target, "").await;
        assert_eq!((status, marks), (StatusCode::OK, (true, true)), "{target}");
    }
    for target in ["/?s=post&paged=2", "/?s=post&paged=0", "/?s=post&paged=x"] {
        let (_, marks) = marks_with(&site, target, "").await;
        assert_eq!(marks, (false, false), "{target}");
    }
    let (_, marks) = marks_with(&site, "/?paged=2", "").await;
    assert_eq!(marks, (true, false), "other pages are marked as before");
    let commenter = "comment_author_x=a";
    let (_, marks) = marks_with(&site, "/?s=post", commenter).await;
    assert_eq!(marks, (false, false));
}

/// What a search costs with the cache and without it, and what a flood of
/// different ones leaves behind. Run with `cargo test --release -p
/// hyscribe-http --lib -- --ignored --nocapture search_cost`.
#[tokio::test]
#[ignore = "a measurement"]
async fn search_cost() {
    let site = crate::tests::oracle_site().await;
    let dir = tempfile::tempdir().unwrap();
    let cache = cache_in(dir.path(), 600, 256 << 20);
    let open = pages(&site);
    let shared = pages(&site).layer(axum::middleware::from_fn_with_state(
        Arc::clone(&cache),
        serve,
    ));
    let run = |app: Router, targets: Vec<String>| async move {
        let start = std::time::Instant::now();
        for target in &targets {
            let got = get(&app, "GET", target, &[]).await;
            assert_eq!(got.status, StatusCode::OK);
        }
        start.elapsed().as_micros() as f64 / targets.len() as f64
    };
    let same: Vec<String> = (0..300).map(|_| "/?s=post+42".to_string()).collect();
    let uncached = run(open.clone(), same.clone()).await;
    let cached = run(shared.clone(), same).await;
    let home: Vec<String> = (0..300).map(|_| "/".to_string()).collect();
    let page = run(shared.clone(), home).await;
    let flood: Vec<String> = (0..3000).map(|n| format!("/?s=word{n}")).collect();
    let flooded = run(shared.clone(), flood.clone()).await;
    run(shared, flood).await;
    let (held, bytes) = cache.held();
    let seen = cache.lock().seen.len();
    println!(
        "search with the cache off: {uncached:.0} us each; the same search with it on: {cached:.0} us each; the home page: {page:.0} us each"
    );
    println!(
        "3000 different searches twice over: {flooded:.0} us each, {held} entries ({bytes} bytes) kept, {seen} first asks remembered"
    );
}

/// Rendered pages, posts feeds and sitemaps are marked for a visitor;
/// robots.txt, comment feeds, the REST API, login, admin, files, redirects
/// and a commenter's view never are.
#[tokio::test]
async fn routes_mark_only_visitors_pages() {
    let site = crate::tests::oracle_site().await;
    for target in [
        "/",
        "/?p=1",
        "/?page_id=2",
        "/?cat=1",
        "/?feed=rss2",
        "/?feed=atom",
        "/?sitemap=index",
        "/?p=1&embed=true",
    ] {
        assert_eq!(
            marked(&site, target).await,
            (StatusCode::OK, true),
            "{target}"
        );
    }
    for target in [
        "/?feed=comments-rss2",
        "/?p=1&feed=rss2",
        "/?rest_route=/",
        "/hs-login",
        "/wp-login.php",
        "/hs-admin/",
        "/wp-admin/",
        "/wp-includes/css/dist/block-library/style.min.css",
        "/?p=1&page=9",
        "/favicon.ico",
    ] {
        assert!(!marked(&site, target).await.1, "{target}");
    }
    let names = crate::login::Names::new(&site);
    for name in [names.auth(false), names.auth(true), names.logged_in()] {
        let cookie = format!("{name}=x");
        assert_eq!(keyed("/", &[("cookie", &cookie)]), None, "{name}");
    }
    assert!(
        !marked(&site, "/robots.txt?p=1").await.1,
        "robots with a query"
    );
    let names = crate::login::Names::new(&site);
    let commenter = format!("%63omment_author_email_{}=a%40b.test", names.hash);
    assert!(
        !marked_with(&site, "/?p=1", &commenter).await.1,
        "a commenter's view"
    );
    let (status, mark) = marked(&site, "/?p=999999").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(mark, "a 404 is marked but its status keeps it out");
}

/// The home page, asked for until the cache holds it: a write of another test
/// to the same database empties the cache too.
async fn kept(app: &Router, cache: &PageCache) -> Got {
    loop {
        let answer = get(app, "GET", "/", &[]).await;
        if cache.held().0 == 1 {
            break answer;
        }
    }
}

/// What the site's writes tell the cache: a committed write empties it, a
/// transient's leaves it, and a flush empties it.
#[tokio::test]
async fn the_site_s_writes_reach_its_cache() {
    let dir = tempfile::tempdir().unwrap();
    let site = crate::tests::oracle_site().await;
    let site = Arc::try_unwrap(site).unwrap();
    // The writer stays apart from the site, whose page views would write the
    // navigation fallback post; the database's listeners are shared.
    let config = crate::tests::fixture_config();
    let writer = hyscribe_db::Writer::open(&config, hyscribe_config::Mode::Primary);
    let writer = writer.await.unwrap().unwrap();
    let off = hyscribe_config::PageCache {
        on: false,
        ttl: 600,
        max_size: 1 << 30,
        cdn_ttl: None,
    };
    let site = site.with_page_cache_in(dir.path(), off).unwrap();
    assert!(site.page_cache().is_none());
    let blocked = dir.path().join("blocked");
    std::fs::write(&blocked, "").unwrap();
    let on = hyscribe_config::PageCache { on: true, ..off };
    let other = Arc::try_unwrap(crate::tests::oracle_site().await).unwrap();
    assert!(other.with_page_cache_in(&blocked, on).is_err());
    let site = site.with_page_cache_in(dir.path(), on).unwrap();
    let cache = site.page_cache().unwrap();
    assert!(cache.db.is_some(), "it hears of other processes' writes");
    let site = Arc::new(site);
    let heard = Arc::new(Mutex::new(Vec::new()));
    let hearing = Arc::clone(&heard);
    site.db.on_change(Box::new(move |changes: &Changes| {
        hearing.lock().unwrap().push(changes.clone());
    }));
    let app = crate::live(Arc::clone(&site));
    let miss = kept(&app, &cache).await;
    let hit = get(&app, "GET", "/", &[("cookie", "_ga=GA1")]).await;
    same(&miss, &hit);
    let name = "_transient_hyscribe_page_cache_test";
    let mut write = writer.begin().await.unwrap();
    write.add_option(name, b"1", "off").await.unwrap();
    write.commit().await.unwrap();
    let mut write = writer.begin().await.unwrap();
    write.delete_option(name).await.unwrap();
    write.commit().await.unwrap();
    let ours: Vec<Changes> = heard.lock().unwrap().clone();
    let ours = ours.iter().filter(|c| c.options == [name]);
    assert_eq!(ours.clone().count(), 2);
    assert!(ours.into_iter().all(quiet));
    let tagline = site.option("blogdescription");
    let mut write = writer.begin().await.unwrap();
    write
        .update_option("blogdescription", tagline.as_bytes())
        .await
        .unwrap();
    write.commit().await.unwrap();
    assert_eq!(cache.held().0, 0);
    let again = kept(&app, &cache).await;
    same(&miss, &again);
    hyscribe_db::cache::flush(&crate::tests::fixture_config());
    assert_eq!(cache.held().0, 0);
    drop(app);
    drop(site);
    drop(cache);
    hyscribe_db::cache::flush(&crate::tests::fixture_config());
}

/// A key whose answer was not kept is rendered without waiting on other
/// requests for it, until the time to live passes or a purge.
#[test]
fn keys_not_kept_pass_until_a_purge() {
    let dir = tempfile::tempdir().unwrap();
    let cache = cache_in(dir.path(), 600, 1 << 20);
    let key = keyed("/", &[]).unwrap();
    let fill = |cache: &Arc<PageCache>| match cache.begin(key) {
        Begun::Fill(filling) => filling.generation,
        Begun::Wait(_) => panic!("waits"),
        Begun::Pass => panic!("passes"),
    };
    let generation = fill(&cache);
    cache.pass(key, generation);
    let until = cache.lock().passed[&key];
    assert!(
        (now() + 599..=now() + 600).contains(&until),
        "for the time to live"
    );
    assert!(matches!(cache.begin(key), Begun::Pass));
    cache.purge();
    assert!(matches!(cache.begin(key), Begun::Fill(_)));
    cache.pass(key, generation);
    assert!(cache.lock().passed.is_empty(), "a purge came since");
    let generation = fill(&cache);
    cache.lock().passed.insert(key, now());
    assert!(matches!(cache.begin(key), Begun::Fill(_)), "expired");
    for n in 0..MAX_PASSED {
        let other = keyed(&format!("/?p={}", n + 1), &[]).unwrap();
        cache.lock().passed.insert(other, u64::MAX);
    }
    cache.pass(key, generation);
    assert_eq!(cache.lock().passed.len(), 1);
}

/// The check mode the test router runs every golden in: each answer kept is
/// served as read back from its file, never an earlier one.
#[tokio::test]
async fn check_mode_serves_what_it_reads_back() {
    let site = crate::tests::oracle_site().await;
    let cache = checking(&site, true).unwrap();
    let app = crate::cached(
        Router::new()
            .fallback(crate::page)
            .with_state(Arc::clone(&site)),
        (Some(Arc::clone(&cache)), None),
    );
    let first = get(&app, "GET", "/?p=1", &[]).await;
    let second = get(&app, "GET", "/?p=1", &[]).await;
    same(&first, &second);
    assert_eq!(cache.held().0, 1);
    assert!(checking(&site, false).is_none());
}

/// A body that fails as it is read.
struct Broken;

impl hyper::body::Body for Broken {
    type Data = axum::body::Bytes;
    type Error = std::io::Error;

    fn poll_frame(
        self: std::pin::Pin<&mut Self>,
        _: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Option<Result<hyper::body::Frame<Self::Data>, Self::Error>>> {
        std::task::Poll::Ready(Some(Err(std::io::Error::other("cut"))))
    }
}

/// A cacheable answer whose body fails to read is a 500, and nothing is kept.
#[tokio::test]
async fn a_body_that_fails_is_a_server_error() {
    let dir = tempfile::tempdir().unwrap();
    let cache = cache_in(dir.path(), 600, 1 << 20);
    let route = || async {
        let mut response = Response::new(Body::new(Broken));
        response.extensions_mut().insert(Cacheable);
        response
    };
    let app = Router::new()
        .fallback(route)
        .layer(axum::middleware::from_fn_with_state(
            Arc::clone(&cache),
            serve,
        ));
    let got = get(&app, "GET", "/", &[]).await;
    assert_eq!(got.status, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(cache.held().0, 0);
}

/// Another process's commit, told through the object cache's stamp file,
/// purges the cache on the very next lookup (ADR 0027).
#[tokio::test]
async fn another_process_s_stamp_purges_at_once() {
    let dir = tempfile::tempdir().unwrap();
    // A site of its own, by its prefix, so its stamp is no other test's.
    let config = hyscribe_config::Database {
        prefix: hyscribe_config::Prefix::new("pagecache_").unwrap(),
        ..crate::tests::fixture_config()
    };
    let db = hyscribe_db::Db::connect(&config).await.unwrap();
    let stamp = dir.path().join("object-cache.stamp");
    std::fs::write(&stamp, "").unwrap();
    db.configure_cache(Some(hyscribe_testkit::cache::settings(Some(stamp.clone()))));
    let opened = PageCache::open(dir.path(), "http://site.test", 600, 1 << 20).unwrap();
    let cache = Arc::new(opened.hearing(db.clone()));
    let heard = Arc::downgrade(&cache);
    db.on_change(Box::new(move |changes| {
        if let Some(cache) = heard.upgrade() {
            cache.changed(changes);
        }
    }));
    let renders = Arc::new(AtomicUsize::new(0));
    let app = app(&cache, Answer::default(), &renders);
    get(&app, "GET", "/", &[]).await;
    get(&app, "GET", "/", &[]).await;
    assert_eq!(renders.load(Ordering::SeqCst), 1);
    let replaced = dir.path().join("stamp.new");
    std::fs::write(&replaced, "").unwrap();
    std::fs::rename(&replaced, &stamp).unwrap();
    get(&app, "GET", "/", &[]).await;
    assert_eq!(renders.load(Ordering::SeqCst), 2, "purged by the stamp");
    db.configure_cache(None);
}

/// Cookie names are read as rendering reads them, percent and plus decoded,
/// and any encoded name gets no key, so no encoding of a login, password or
/// commenter cookie reaches a cached page.
#[test]
fn encoded_cookie_names_are_refused() {
    for name in [
        "%63omment_author_email_abc",
        "comment%5Fauthor_abc",
        "%77ordpress_logged_in_abc",
        "%68yscribe_abc",
        "wp%2Dpostpass_abc",
        "wp%5Fsettings",
        "%2577ordpress_x",
        "+comment_author_x",
        "_ga%20",
    ] {
        let cookie = format!("a=1; {name}=x");
        assert_eq!(keyed("/", &[("cookie", &cookie)]), None, "{name}");
    }
    assert_eq!(keyed("/", &[("cookie", "a=%2B1; b=x+y")]), keyed("/", &[]));
}

/// Repeated query vars and numbers not written as WordPress writes them get
/// no key, so a request cannot make variants of a page without bound.
#[test]
fn query_variants_are_refused() {
    for target in [
        "/?cat=1&cat=1",
        "/?paged=02",
        "/?paged=2x",
        "/?p=",
        "/?p=1+",
        "/?m=123456789012345",
        "/?year=0",
    ] {
        assert_eq!(keyed(target, &[]), None, "{target}");
    }
    for target in [
        "/?paged=2",
        "/?m=202601",
        "/?cat=1&tag=a",
        "/?name=hello-world",
    ] {
        assert!(keyed(target, &[]).is_some(), "{target}");
    }
}

/// Small entries weigh at least a block, and the count of entries is capped.
#[tokio::test]
async fn entries_weigh_a_block_and_are_counted() {
    let dir = tempfile::tempdir().unwrap();
    let cache = cache_in(dir.path(), 600, 3 * 4096);
    let renders = Arc::new(AtomicUsize::new(0));
    let app = app(&cache, Answer::default(), &renders);
    for p in 1..=4 {
        get(&app, "GET", &format!("/?p={p}"), &[]).await;
    }
    let (pages, bytes) = cache.held();
    assert!(pages <= 3 && bytes <= 3 * 4096, "{pages} {bytes}");
    assert_eq!(bytes % 4096, 0);
    let many = cache_in(dir.path(), 600, 1 << 40);
    many.lock().entries.extend((0..MAX_ENTRIES).map(|n| {
        let key = keyed(&format!("/?p={}", n + 1000), &[]).unwrap();
        (
            key,
            Indexed {
                size: 4096,
                created: now(),
                used: 0,
                search: false,
            },
        )
    }));
    let app = super::tests::app(&many, Answer::default(), &renders);
    get(&app, "GET", "/?p=1", &[]).await;
    let pages = MAX_ENTRIES - MAX_ENTRIES / 20;
    assert_eq!(
        many.held().0,
        pages / 10 * 9,
        "down to nine tenths of theirs"
    );
    // With searches beside them, the pages are counted alone.
    let beside = cache_in(dir.path(), 600, 1 << 40);
    {
        let mut index = beside.lock();
        let entry = |search| Indexed {
            size: 4096,
            created: now(),
            used: 0,
            search,
        };
        let kept = (0..pages).map(|n| (n + 1000, false));
        let searches = (0..5).map(|n| (n + 100_000, true));
        for (n, search) in kept.chain(searches) {
            let key = keyed(&format!("/?p={n}"), &[]).unwrap();
            index.entries.insert(key, entry(search));
        }
        index.searches = (5 * 4096, 5);
        index.total = (pages as u64 + 5) * 4096;
    }
    let app = super::tests::app(&beside, Answer::default(), &renders);
    get(&app, "GET", "/?p=1", &[]).await;
    assert_eq!(beside.held().0, pages / 10 * 9 + 5);
}

/// A plain answer also says it varies by `Accept-Encoding`.
#[tokio::test]
async fn plain_answers_vary_by_encoding() {
    let dir = tempfile::tempdir().unwrap();
    let cache = cache_in(dir.path(), 600, 1 << 20);
    let renders = Arc::new(AtomicUsize::new(0));
    let app = app(&cache, Answer::default(), &renders);
    let plain = get(&app, "GET", "/", &[]).await;
    assert_eq!(plain.headers["vary"], "Accept-Encoding");
}

/// The cache folder is the service's alone.
#[cfg(unix)]
#[test]
fn the_cache_folder_is_private() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let cache = dir.path().join("cache");
    PageCache::open(&cache, "h", 1, 1).unwrap();
    for folder in [&cache, &cache.join("pages")] {
        let mode = std::fs::metadata(folder).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o700, "{folder:?}");
    }
}

/// A temporary file is made new: a link left in its place is replaced, never
/// written through.
#[cfg(unix)]
#[tokio::test]
async fn temporary_files_are_made_new() {
    let dir = tempfile::tempdir().unwrap();
    let cache = cache_in(dir.path(), 600, 1 << 20);
    let target = dir.path().join("elsewhere");
    std::fs::write(&target, "kept").unwrap();
    let tmp = dir.path().join("pages/tmp");
    std::fs::create_dir_all(&tmp).unwrap();
    let key = keyed("/", &[]).unwrap();
    std::os::unix::fs::symlink(&target, tmp.join(key.hex())).unwrap();
    let renders = Arc::new(AtomicUsize::new(0));
    let app = app(&cache, Answer::default(), &renders);
    get(&app, "GET", "/", &[]).await;
    assert_eq!(std::fs::read_to_string(&target).unwrap(), "kept");
    assert_eq!(cache.held().0, 1);
}

/// [`route`] as [`crate::cached`] layers it with `CDN_CACHE_TTL=300`,
/// behind `cache` when there is one.
fn shared_app(cache: Option<&Arc<PageCache>>, answer: Answer) -> Router {
    let renders = Arc::new(AtomicUsize::new(0));
    let ttl = Some(300);
    crate::cached(route(answer, &renders), (cache.map(Arc::clone), ttl))
}

/// Whether `got` tells a shared cache it may keep it, with the headers
/// `CDN_CACHE_TTL=300` sends.
fn told(got: &Got) -> bool {
    let control = got.headers.get(header::CACHE_CONTROL);
    let shared = control.is_some_and(|c| c == "public, max-age=0, s-maxage=300");
    let cdn = got.headers.get("cdn-cache-control");
    assert_eq!(shared, cdn.is_some_and(|c| c == "max-age=300"));
    shared
}

/// A request: its method, target and headers.
type Asked = (
    &'static str,
    &'static str,
    &'static [(&'static str, &'static str)],
);

/// The requests no shared cache may answer: every cookie of a login, a
/// post password, the settings and a comment author however it is written,
/// the conditional and identifying headers, methods other than `GET` and
/// `HEAD`, and every query var that is not one of the cached content vars.
const NOT_SHARED: [Asked; 32] = [
    (
        "GET",
        "/",
        &[("cookie", "wordpress_logged_in_abc=admin%7C1%7Cx")],
    ),
    ("GET", "/", &[("cookie", "wordpress_sec_abc=x")]),
    ("GET", "/", &[("cookie", "wordpress_abc=x")]),
    (
        "GET",
        "/",
        &[("cookie", "wordpress_test_cookie=WP%20Cookie%20check")],
    ),
    ("GET", "/", &[("cookie", "hyscribe_logged_in_abc=x")]),
    ("GET", "/", &[("cookie", "hyscribe_sec_abc=x")]),
    ("GET", "/", &[("cookie", "wp-postpass_abc=x")]),
    (
        "GET",
        "/",
        &[("cookie", "wp-settings-1=x; wp-settings-time-1=1")],
    ),
    ("GET", "/", &[("cookie", "wp_lang=en_US")]),
    ("GET", "/", &[("cookie", "comment_author_abc=Ann")]),
    (
        "GET",
        "/",
        &[("cookie", "comment_author_email_abc=a%40b.test")],
    ),
    (
        "GET",
        "/",
        &[("cookie", "_ga=GA1; wordpress_logged_in_abc=x; _gid=1")],
    ),
    (
        "GET",
        "/",
        &[
            ("cookie", "_ga=GA1"),
            ("cookie", "wordpress_logged_in_abc=x"),
        ],
    ),
    ("GET", "/", &[("cookie", "%77ordpress_logged_in_abc=x")]),
    ("GET", "/", &[("cookie", "+comment_author_abc=x")]),
    ("GET", "/", &[("authorization", "Basic YTpi")]),
    ("GET", "/", &[("if-none-match", "\"x\"")]),
    (
        "GET",
        "/",
        &[("if-modified-since", "Wed, 11 Jan 1984 05:00:00 GMT")],
    ),
    ("GET", "/", &[("range", "bytes=0-1")]),
    ("POST", "/", &[]),
    ("PUT", "/", &[]),
    ("GET", "/?p=1&preview=true", &[]),
    ("GET", "/?p=1&preview_id=1&preview_nonce=abc", &[]),
    ("GET", "/?p=1&_wpnonce=abc", &[]),
    ("GET", "/?p=1&replytocom=1", &[]),
    ("GET", "/?p=1&unapproved=2&moderation-hash=abc", &[]),
    ("GET", "/?rest_route=/wp/v2/posts", &[]),
    ("GET", "/?error=404", &[]),
    ("GET", "/?p=01", &[]),
    ("GET", "/?p=1&p=2", &[]),
    ("GET", "/?utm_source=x", &[]),
    ("GET", "/?p=1&ext_var=1", &[]),
];

/// The requests a shared cache may answer: plain `GET` and `HEAD` of the
/// content vars, analytics cookies included.
const SHARED: [Asked; 8] = [
    ("GET", "/", &[]),
    ("HEAD", "/", &[]),
    ("GET", "/?p=1", &[]),
    ("GET", "/?cat=1&paged=2", &[]),
    ("GET", "/?feed=rss2", &[]),
    ("GET", "/?sitemap=index", &[]),
    ("GET", "/", &[("cookie", "_ga=GA1.1; _gid=2")]),
    ("GET", "/", &[("accept-encoding", "gzip")]),
];

/// With `CDN_CACHE_TTL`, a shared cache is told it may keep exactly the
/// visitors' answers the page cache keeps, with the page cache off and on:
/// never an answer to a request with a cookie of WordPress's or HyScribe's,
/// to a search, a preview, a nonce or a comment state, never one that sets
/// a cookie, asks to stay private, is not a 200 or was not marked.
#[tokio::test]
async fn shared_caches_are_told_only_of_kept_answers() {
    let dir = tempfile::tempdir().unwrap();
    let cache = cache_in(dir.path(), 600, 1 << 20);
    for cache in [None, Some(&cache)] {
        let plain = shared_app(cache, Answer::default());
        for (method, target, pairs) in SHARED {
            for round in ["miss", "hit"] {
                let got = get(&plain, method, target, pairs).await;
                assert!(told(&got), "{method} {target} {pairs:?} {round}");
            }
        }
        for (method, target, pairs) in NOT_SHARED {
            let got = get(&plain, method, target, pairs).await;
            assert!(!told(&got), "{method} {target} {pairs:?}");
            assert_eq!(got.headers.get(header::CACHE_CONTROL), None);
        }
        let answers = [
            Answer {
                marked: false,
                ..Answer::default()
            },
            Answer {
                headers: vec![("set-cookie", "comment_author_abc=Ann; path=/")],
                ..Answer::default()
            },
            Answer {
                headers: vec![
                    (
                        "cache-control",
                        "no-cache, must-revalidate, max-age=0, no-store, private",
                    ),
                    ("expires", "Wed, 11 Jan 1984 05:00:00 GMT"),
                ],
                ..Answer::default()
            },
            Answer {
                headers: vec![("cache-control", "private")],
                ..Answer::default()
            },
            Answer {
                headers: vec![("cache-control", "no-store")],
                ..Answer::default()
            },
        ];
        // Targets of their own, which no answer above filled.
        for (n, answer) in answers.into_iter().enumerate() {
            let sent = answer.headers.clone();
            let app = shared_app(cache, answer);
            let got = get(&app, "GET", &format!("/?page_id={}", n + 1), &[]).await;
            assert!(!told(&got), "{sent:?}");
            let control = sent.iter().find(|(name, _)| *name == "cache-control");
            let control = control.map(|(_, value)| HeaderValue::from_static(value));
            assert_eq!(got.headers.get(header::CACHE_CONTROL), control.as_ref());
        }
        // A search is kept by the page cache, never told to a shared one.
        let search = Answer {
            search: true,
            ..Answer::default()
        };
        let app = shared_app(cache, search);
        for _ in 0..3 {
            let got = get(&app, "GET", "/?s=hello", &[]).await;
            assert!(!told(&got) && got.headers.get(header::CACHE_CONTROL).is_none());
        }
        for status in [301, 302, 304, 400, 401, 403, 404, 410, 500, 501, 503] {
            let status = StatusCode::from_u16(status).unwrap();
            let answer = Answer {
                status,
                ..Answer::default()
            };
            let target = format!("/?cat={}", status.as_u16());
            let got = get(&shared_app(cache, answer), "GET", &target, &[]).await;
            assert_eq!(got.status, status);
            assert!(!told(&got), "{status}");
        }
    }
}

/// A cached page's hit carries the headers of the miss that filled it; a
/// logged in request for the same page renders and is told nothing.
#[tokio::test]
async fn a_hit_tells_what_its_miss_told() {
    let dir = tempfile::tempdir().unwrap();
    let cache = cache_in(dir.path(), 600, 1 << 20);
    let app = shared_app(Some(&cache), Answer::default());
    let miss = get(&app, "GET", "/?p=1", &[]).await;
    let hit = get(&app, "GET", "/?p=1", &[]).await;
    same(&miss, &hit);
    assert!(told(&hit));
    assert_eq!(cache.held().0, 1);
    let cookie = [("cookie", "wordpress_logged_in_abc=x")];
    assert!(!told(&get(&app, "GET", "/?p=1", &cookie).await));
}

/// A page rendered while a commit whose caller left may still land is not
/// kept, and the commit purges again when it lands.
#[tokio::test]
async fn a_commit_landing_late_leaves_no_stale_page() {
    let dir = tempfile::tempdir().unwrap();
    let config = crate::tests::fixture_config();
    let db = hyscribe_db::Db::connect(&config).await.unwrap();
    let writer = hyscribe_db::Writer::open(&config, hyscribe_config::Mode::Primary);
    let writer = writer.await.unwrap().unwrap();
    let opened = PageCache::open(dir.path(), "http://site.test", 600, 1 << 20).unwrap();
    let cache = Arc::new(opened.hearing(db.clone()));
    let heard = Arc::downgrade(&cache);
    db.on_change(Box::new(move |changes| {
        if let Some(cache) = heard.upgrade() {
            cache.changed(changes);
        }
    }));
    let renders = Arc::new(AtomicUsize::new(0));
    let app = app(&cache, Answer::default(), &renders);
    get(&app, "GET", "/", &[]).await;
    let name = "hyscribe_page_cache_late";
    let mut write = writer.begin().await.unwrap();
    write.add_option(name, b"1", "off").await.unwrap();
    // Polled once, so its task starts but does not run before this one yields.
    let mut commit = Box::pin(write.commit());
    std::future::poll_fn(|cx| {
        assert!(commit.as_mut().poll(cx).is_pending());
        std::task::Poll::Ready(())
    })
    .await;
    drop(commit);
    assert_eq!(cache.held().0, 0, "purged when its caller left");
    let generation = cache.lock().generation;
    assert!(!cache.store(Key([7; 32]), generation, &entry(), false));
    assert!(
        !cache.root.join("tmp").exists(),
        "nothing written meanwhile"
    );
    let bypassed = get(&app, "GET", "/?p=9", &[]).await;
    assert!(
        bypassed.headers.get(header::VARY).is_none() && cache.lock().filling.is_empty(),
        "a miss goes straight to the route meanwhile"
    );
    let mut left = 10_000;
    while db.unsettled() && left > 0 {
        left -= 1;
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    assert!(
        !cache.store(Key([7; 32]), generation, &entry(), false),
        "purged when it landed"
    );
    get(&app, "GET", "/", &[]).await;
    get(&app, "GET", "/", &[]).await;
    assert_eq!(renders.load(Ordering::SeqCst), 3);
    let mut write = writer.begin().await.unwrap();
    write.delete_option(name).await.unwrap();
    write.commit().await.unwrap();
}

/// A body past the largest entry is not read whole: the response starts
/// while the route is still sending, and it is not kept.
#[tokio::test]
async fn a_body_past_the_limit_is_not_read_whole() {
    let dir = tempfile::tempdir().unwrap();
    let cache = cache_in(dir.path(), 600, 1 << 30);
    let route = || async {
        let head = (0..9).map(|_| Ok::<_, std::io::Error>(vec![b'x'; 1 << 20]));
        let body = futures_util::stream::iter(head).chain(futures_util::stream::pending());
        let mut response = Response::new(Body::from_stream(body));
        response.extensions_mut().insert(Cacheable);
        response
    };
    let app = Router::new()
        .fallback(route)
        .layer(axum::middleware::from_fn_with_state(
            Arc::clone(&cache),
            serve,
        ));
    let asked = axum::http::Request::builder().uri("/").body(Body::empty());
    let response = app.oneshot(asked.unwrap());
    let response = tokio::time::timeout(Duration::from_secs(5), response).await;
    let response = response.expect("answered before the body ends").unwrap();
    let mut stream = response.into_body().into_data_stream();
    let mut read = 0;
    while read < 9 << 20 {
        read += stream.next().await.unwrap().unwrap().len();
    }
    assert_eq!(read, 9 << 20);
    assert_eq!(cache.held(), (0, 0));
}

/// A body just past the largest entry is sent whole and not kept.
#[tokio::test]
async fn a_body_just_past_the_limit_is_sent_whole() {
    let dir = tempfile::tempdir().unwrap();
    let cache = cache_in(dir.path(), 600, 1 << 30);
    let renders = Arc::new(AtomicUsize::new(0));
    let mut body = vec![b'x'; MAX_ENTRY + 1];
    body[MAX_ENTRY] = b'y';
    let answer = Answer {
        body: body.clone(),
        ..Answer::default()
    };
    let app = app(&cache, answer, &renders);
    let got = get(&app, "GET", "/", &[("accept-encoding", "gzip")]).await;
    assert_eq!((got.status, got.body), (StatusCode::OK, body));
    assert!(!got.headers.contains_key(header::VARY));
    assert_eq!(cache.held(), (0, 0));
}

/// The mark [`shared`] leaves lets only its own `Cache-Control` by: an
/// answer that gained a cookie or a `Vary` since is not kept.
#[test]
fn a_told_answer_is_still_checked() {
    let told = |pairs: &[(&str, &str)]| {
        let mut response = Response::new(Body::empty());
        *response.headers_mut() = headers(pairs);
        response.extensions_mut().insert(Cacheable);
        response.extensions_mut().insert(Told);
        response
    };
    let control = ("cache-control", "public, max-age=0, s-maxage=300");
    assert!(keepable(&told(&[control])));
    assert!(!keepable(&told(&[control, ("set-cookie", "a=b")])));
    assert!(!keepable(&told(&[control, ("vary", "Cookie")])));
    let mut missing = told(&[control]);
    *missing.status_mut() = StatusCode::NOT_FOUND;
    assert!(!keepable(&missing));
}

/// A search asked for twice within a minute is kept in its own share: the
/// first ask only remembers it, the second stores it, the third is a hit.
#[tokio::test]
async fn a_search_is_kept_when_asked_twice() {
    let dir = tempfile::tempdir().unwrap();
    let cache = cache_in(dir.path(), 600, 1 << 20);
    let renders = Arc::new(AtomicUsize::new(0));
    let searched = Answer {
        search: true,
        ..Answer::default()
    };
    let app = app(&cache, searched, &renders);
    let key = keyed("/?s=post+42", &[]).unwrap();
    let first = get(&app, "GET", "/?s=post+42", &[]).await;
    assert_eq!(first.headers["vary"], "Accept-Encoding", "as a hit varies");
    assert_eq!((cache.held().0, cache.lock().seen.len()), (0, 1));
    let head = get(&app, "HEAD", "/?s=post+42", &[]).await;
    assert_eq!(head.status, StatusCode::OK);
    assert_eq!(cache.lock().seen.len(), 1, "a HEAD asks nothing");
    let second = get(&app, "GET", "/?s=post+42", &[]).await;
    assert_eq!(cache.held().0, 1);
    assert_eq!(cache.lock().searches, (MIN_WEIGHT, 1));
    assert!(cache.lock().entries[&key].search);
    assert!(
        cache.lock().seen.is_empty(),
        "asked twice, no longer waiting"
    );
    let third = get(&app, "GET", "/?s=post+42", &[]).await;
    same(&second, &third);
    assert_eq!((first.body, second.body), (third.body.clone(), third.body));
    assert_eq!(renders.load(Ordering::SeqCst), 3, "the HEAD rendered too");
    // Every rule that keeps a page private applies as to other pages.
    let cookie = [("cookie", "wordpress_logged_in_abc=x")];
    for _ in 0..3 {
        get(&app, "GET", "/?s=other", &cookie).await;
    }
    assert_eq!((cache.held().0, cache.lock().seen.len()), (1, 0));
    // A write purges searches as pages, and what waited for a second ask.
    get(&app, "GET", "/?s=waiting", &[]).await;
    assert_eq!(cache.lock().seen.len(), 1);
    cache.changed(&changes(&["blogname"], &[]));
    let index = cache.lock();
    assert_eq!(
        (index.entries.len(), index.searches, index.seen.len()),
        (0, (0, 0), 0)
    );
}

/// A search asked again after the minute is a first ask again.
#[tokio::test]
async fn a_search_asked_after_a_minute_waits_again() {
    let dir = tempfile::tempdir().unwrap();
    let cache = cache_in(dir.path(), 600, 1 << 20);
    let renders = Arc::new(AtomicUsize::new(0));
    let searched = Answer {
        search: true,
        ..Answer::default()
    };
    let app = app(&cache, searched, &renders);
    let key = keyed("/?s=old", &[]).unwrap();
    cache.lock().seen.insert(key, now() - SEARCH_WINDOW);
    get(&app, "GET", "/?s=old", &[]).await;
    assert_eq!(cache.held().0, 0, "a minute old is a first ask");
    assert!(cache.lock().seen[&key] >= now() - 1, "asked now");
    cache.lock().seen.insert(key, now() - SEARCH_WINDOW + 5);
    get(&app, "GET", "/?s=old", &[]).await;
    assert_eq!(cache.held().0, 1, "within the minute");
}

/// The table of searches asked once never grows past its limit: the old
/// asks go first, all of them when none is old, and a purge in between
/// remembers nothing.
#[test]
fn the_table_of_first_asks_is_bounded() {
    let dir = tempfile::tempdir().unwrap();
    let cache = cache_in(dir.path(), 600, 1 << 20);
    let key = |n: usize| keyed(&format!("/?s={n}"), &[]).unwrap();
    let generation = cache.lock().generation;
    let fill = |at: u64| {
        let mut index = cache.lock();
        index.seen = (0..MAX_SEEN).map(|n| (key(n + 10), at)).collect();
    };
    fill(now() - SEARCH_WINDOW);
    assert!(!cache.asked(key(1), generation));
    assert_eq!(cache.lock().seen.len(), 1, "the old asks are dropped");
    // A quarter of them a minute old, the rest within it: the old ones go.
    {
        let mut index = cache.lock();
        let (old, fresh) = (now() - SEARCH_WINDOW, now() - SEARCH_WINDOW + 20);
        index.seen = (0..MAX_SEEN)
            .map(|n| (key(n + 10), if n % 4 == 0 { old } else { fresh }))
            .collect();
    }
    assert!(!cache.asked(key(3), generation));
    assert_eq!(cache.lock().seen.len(), MAX_SEEN / 4 * 3 + 1);
    fill(now());
    assert!(!cache.asked(key(2), generation));
    assert_eq!(cache.lock().seen.len(), 1, "all dropped when none is old");
    assert!(cache.lock().seen.contains_key(&key(2)));
    assert!(cache.asked(key(2), generation), "the second ask");
    assert!(!cache.lock().seen.contains_key(&key(2)));
    cache.purge();
    assert!(!cache.asked(key(3), generation), "a purge came since");
    assert!(cache.lock().seen.is_empty());
    let generation = cache.lock().generation;
    assert!(!cache.asked(key(3), generation));
    cache.lock().seen.insert(key(4), now() - SEARCH_WINDOW + 5);
    assert!(cache.asked(key(4), generation));
    cache.lock().seen.insert(key(4), now() - SEARCH_WINDOW - 5);
    assert!(!cache.asked(key(4), generation), "too old");
}

/// Searches take a twentieth of the cache and no more, and a flood of them
/// never pushes a page out, nor a flood of pages a search.
#[tokio::test]
async fn searches_have_a_share_of_their_own() {
    let dir = tempfile::tempdir().unwrap();
    let cache = cache_in(dir.path(), 600, 40 * MIN_WEIGHT);
    let renders = Arc::new(AtomicUsize::new(0));
    let page = app(&cache, Answer::default(), &renders);
    let searched = Answer {
        search: true,
        ..Answer::default()
    };
    let search = super::tests::app(&cache, searched, &renders);
    for p in 1..=2 {
        get(&page, "GET", &format!("/?p={p}"), &[]).await;
    }
    for word in ["a", "b", "c"] {
        for _ in 0..2 {
            get(&search, "GET", &format!("/?s={word}"), &[]).await;
        }
    }
    {
        let index = cache.lock();
        // A twentieth of 40 blocks is two; the third went in over it and
        // took the older two down to nine tenths of that, one.
        assert_eq!(index.searches, (MIN_WEIGHT, 1));
        assert_eq!(index.entries.len(), 3);
        assert_eq!(index.total, 3 * MIN_WEIGHT);
    }
    let before = renders.load(Ordering::SeqCst);
    get(&page, "GET", "/?p=1", &[]).await;
    get(&page, "GET", "/?p=2", &[]).await;
    get(&search, "GET", "/?s=c", &[]).await;
    assert_eq!(renders.load(Ordering::SeqCst), before, "kept");
    for p in 3..=58 {
        get(&page, "GET", &format!("/?p={p}"), &[]).await;
    }
    let index = cache.lock();
    assert_eq!(index.searches, (MIN_WEIGHT, 1), "no page pushes it out");
    let pages = index.entries.len() - 1;
    assert_eq!(pages, 38, "all but a twentieth, the searches not counted");
    assert_eq!(index.total, (pages as u64 + 1) * MIN_WEIGHT);
    drop(index);
    let health = cache.health();
    assert_eq!(health.pages, pages + 1, "searches are counted too");
}

/// A search is never told to a CDN, whose copy nothing would purge, though
/// the pages beside it are.
#[tokio::test]
async fn a_cdn_is_not_told_of_searches() {
    let dir = tempfile::tempdir().unwrap();
    let cache = cache_in(dir.path(), 600, 1 << 20);
    let searched = Answer {
        search: true,
        ..Answer::default()
    };
    let app = shared_app(Some(&cache), searched);
    for round in ["first", "second", "hit"] {
        let got = get(&app, "GET", "/?s=a", &[]).await;
        assert!(!told(&got), "{round}");
        assert_eq!(got.headers.get(header::CACHE_CONTROL), None);
    }
    assert_eq!(cache.held().0, 1);
    let plain = shared_app(Some(&cache), Answer::default());
    assert!(told(&get(&plain, "GET", "/?p=1", &[]).await));
    let off = shared_app(
        None,
        Answer {
            search: true,
            ..Answer::default()
        },
    );
    assert!(!told(&get(&off, "GET", "/?s=a", &[]).await));
}

/// A stored search replaced counts once, by whatever it is replaced.
#[tokio::test]
async fn a_replaced_search_counts_once() {
    let dir = tempfile::tempdir().unwrap();
    let cache = cache_in(dir.path(), 600, 1 << 20);
    let key = keyed("/?s=a", &[]).unwrap();
    assert!(cache.store(key, 0, &entry(), true));
    assert!(cache.store(key, 0, &entry(), true));
    assert_eq!(cache.lock().searches, (MIN_WEIGHT, 1));
    assert!(cache.store(key, 0, &entry(), false));
    assert_eq!(cache.lock().searches, (0, 0));
    assert_eq!(cache.held(), (1, MIN_WEIGHT));
}

/// Searches are also held to a twentieth of the entries, down to nine
/// tenths of it.
#[tokio::test]
async fn searches_are_counted_too() {
    let dir = tempfile::tempdir().unwrap();
    let cache = cache_in(dir.path(), 600, 1 << 40);
    let share = MAX_ENTRIES / 20;
    {
        let mut index = cache.lock();
        index.entries.extend((0..share).map(|n| {
            let key = keyed(&format!("/?s=w{n}"), &[]).unwrap();
            let size = MIN_WEIGHT;
            (
                key,
                Indexed {
                    size,
                    created: now(),
                    used: 0,
                    search: true,
                },
            )
        }));
        index.searches = (share as u64 * MIN_WEIGHT, share);
        index.total = share as u64 * MIN_WEIGHT;
    }
    let key = keyed("/?s=one+more", &[]).unwrap();
    assert!(cache.store(key, 0, &entry(), true));
    assert_eq!(cache.lock().searches.1, share / 10 * 9);
    assert_eq!(cache.held().0, share / 10 * 9);
}

/// A body that fits only without its gzip copy is never a hit, so it is
/// served without the header a hit varies by.
#[tokio::test]
async fn a_page_too_large_with_its_gzip_copy_does_not_vary() {
    let dir = tempfile::tempdir().unwrap();
    let cache = cache_in(dir.path(), 600, 1 << 24);
    let body = vec![b'x'; MAX_ENTRY];
    let answer = Answer {
        body: body.clone(),
        ..Answer::default()
    };
    let app = app(&cache, answer, &Arc::new(AtomicUsize::new(0)));
    let served = get(&app, "GET", "/", &[]).await;
    assert!(served.body == body);
    assert!(!served.headers.contains_key("vary"));
    assert_eq!(cache.held().0, 0);
}
