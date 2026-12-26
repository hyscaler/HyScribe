// SPDX-License-Identifier: AGPL-3.0-or-later

use std::sync::Arc;

use axum::http::{HeaderMap, HeaderValue, header};
use hyscribe_ext::Answer;

use super::{response, sendable};
use crate::login::nocache;
use crate::tests::oracle_site;

fn named(response: &axum::response::Response, name: &str) -> Option<String> {
    let value = response.headers().get(name)?;
    Some(value.to_str().unwrap().to_string())
}

/// An extension's headers replace core's of their name, but those it may
/// not set and those HTTP cannot carry.
#[tokio::test]
async fn an_answer_sends_the_headers_it_may() {
    let site = oracle_site().await;
    for (name, sent) in [
        ("Content-Type", true),
        ("pragma", true),
        ("X-Robots-Tag", true),
        ("Cache-Control", true),
        ("Location", false),
        ("Set-Cookie", false),
        ("X-Frame-Options", false),
        ("Content-Length", false),
    ] {
        assert_eq!(sendable(name), sent, "{name}");
    }
    let own = [
        ("Content-Type", "text/css; charset=UTF-8"),
        ("Cache-Control", "max-age=60"),
        ("Set-Cookie", "a=b"),
        ("Bad Name", "x"),
        ("X-Split", "a\nb"),
        ("X-Kept", "yes"),
    ];
    let own = own.map(|(n, v)| (n.to_string(), v.to_string())).to_vec();
    let answer = Answer::Sent(410, own, b"gone".to_vec());
    let sent = response(&site, answer, nocache(), &HeaderMap::new()).unwrap();
    assert_eq!(sent.status(), 410);
    let header = |name| named(&sent, name);
    assert_eq!(header("content-type").unwrap(), "text/css; charset=UTF-8");
    assert_eq!(header("cache-control").unwrap(), "max-age=60");
    assert_eq!(header("expires").unwrap(), "Wed, 11 Jan 1984 05:00:00 GMT");
    assert_eq!(header("x-kept").unwrap(), "yes");
    for gone in ["set-cookie", "x-split", "location"] {
        assert_eq!(header(gone), None, "{gone}");
    }
    let body = axum::body::to_bytes(sent.into_body(), 64).await.unwrap();
    assert_eq!(&body[..], b"gone");
    // Without headers of its own: PHP's type.
    let plain = response(
        &site,
        Answer::Sent(200, Vec::new(), Vec::new()),
        Vec::new(),
        &HeaderMap::new(),
    )
    .unwrap();
    let html = plain.headers().get(header::CONTENT_TYPE).unwrap();
    assert_eq!(html, "text/html; charset=UTF-8");
}

/// `wp_safe_redirect()` keeps a redirect on the site's host, else sends it
/// to the admin; an empty location sends nothing.
#[tokio::test]
async fn a_redirect_stays_on_the_site() {
    let site = oracle_site().await;
    let sent = |location: &str, status, approved| {
        let answer = Answer::Redirect(location.into(), status, "HyScribe Test".into(), approved);
        response(&site, answer, Vec::new(), &HeaderMap::new()).unwrap()
    };
    let to = |location: &str, status| sent(location, status, false);
    let home = to("http://127.0.0.1:8081/ext-list.xml", 301);
    assert_eq!(home.status(), 301);
    let location = named(&home, "location").unwrap();
    assert_eq!(location, "http://127.0.0.1:8081/ext-list.xml");
    assert_eq!(named(&home, "x-redirect-by").unwrap(), "HyScribe Test");
    let away = to("http://example.test/away", 302);
    assert_eq!(away.status(), 302);
    let admin = named(&away, "location").unwrap();
    assert_eq!(admin, "http://127.0.0.1:8081/hs-admin/");
    // A location the extension's `[http] redirect_hosts` approved goes as
    // `wp_redirect()` sends it, sanitized; the same unapproved goes to the admin.
    let partner = "https://us1.partner.test/a b?c=d#e";
    let approved = sent(partner, 302, true);
    assert_eq!(
        named(&approved, "location").unwrap(),
        "https://us1.partner.test/a%20b?c=d#e"
    );
    let refused = sent(partner, 302, false);
    assert_eq!(
        named(&refused, "location").unwrap(),
        "http://127.0.0.1:8081/hs-admin/"
    );
    let empty = to("", 301);
    assert_eq!(empty.status(), 200);
    assert_eq!(named(&empty, "location"), None);
    assert!(response(&site, Answer::NotFound, Vec::new(), &HeaderMap::new()).is_none());
}

/// A file answer is the download, as the request's `Range` reads it, and
/// never carries the answer's own headers or a cache's.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_answer_is_a_download() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("dl")).unwrap();
    std::fs::write(dir.path().join("dl/a.txt"), b"0123456789").unwrap();
    let site = Arc::into_inner(oracle_site().await).unwrap();
    let uploads = crate::Uploads::new(dir.path().into(), 1 << 20, Default::default());
    let site = site.with_uploads(uploads);
    let file = |name: &str| {
        let opened = site
            .uploads
            .as_ref()
            .unwrap()
            .open_served("dl/a.txt")
            .unwrap();
        Answer::File("dl/a.txt".into(), name.into(), None, false, opened)
    };
    let sent = vec![("x-own".parse().unwrap(), "no".to_string())];
    let whole = response(&site, file("a.txt"), sent, &HeaderMap::new()).unwrap();
    assert_eq!(whole.status(), 200);
    assert_eq!(named(&whole, "x-own"), None);
    assert_eq!(
        named(&whole, "content-type").unwrap(),
        "text/plain;charset=UTF-8"
    );
    assert!(named(&whole, "cache-control").unwrap().contains("no-store"));
    let mut asked = HeaderMap::new();
    asked.insert(header::RANGE, HeaderValue::from_static("bytes=2-4"));
    let part = response(&site, file("a.txt"), Vec::new(), &asked).unwrap();
    assert_eq!(part.status(), 206);
    let body = axum::body::to_bytes(part.into_body(), 64).await.unwrap();
    assert_eq!(&body[..], b"234");
    // A header that is not text is no range.
    let mut bad = HeaderMap::new();
    bad.insert(
        header::RANGE,
        HeaderValue::from_bytes(b"bytes=\xff").unwrap(),
    );
    let whole = response(&site, file("a.txt"), Vec::new(), &bad).unwrap();
    assert_eq!(whole.status(), 200);
    // PHP's server interface joins two fields, whose two ranges are refused.
    let mut twice = HeaderMap::new();
    twice.append(header::RANGE, HeaderValue::from_static("bytes=0-1"));
    twice.append(header::RANGE, HeaderValue::from_static("bytes=4-5"));
    let refused = response(&site, file("a.txt"), Vec::new(), &twice).unwrap();
    assert_eq!(refused.status(), 416);
}

/// `$is_IE` in the order `wp-includes/vars.php` looks for browsers, and
/// `wp_is_json_request()`; a page for either is never a shared copy.
#[test]
fn a_request_s_browser_and_json_are_told_as_php_tells_them() {
    let told = |name: header::HeaderName, value: &str| {
        let mut headers = HeaderMap::new();
        headers.insert(name, HeaderValue::from_str(value).unwrap());
        super::agent(&headers)
    };
    for (agent, ie) in [
        ("Mozilla/4.0 (compatible; MSIE 8.0; Windows NT 6.1)", true),
        (
            "Mozilla/5.0 (Windows NT 10.0; Trident/7.0; rv:11.0) like Gecko",
            true,
        ),
        ("Mozilla/4.0 (compatible; MSIE 5.23; Mac_PowerPC)", true),
        ("Mozilla/4.0 (compatible; MSIE 8.0; Linux)", false),
        ("Mozilla/5.0 (Trident/7.0; Mac)", false),
        (
            "Mozilla/5.0 (Windows NT 10.0) AppleWebKit Chrome/120 Safari/537",
            false,
        ),
        ("Mozilla/4.0 (MSIE 8.0; Windows; chromeframe/12)", true),
        ("Mozilla/4.0 (MSIE 8.0; Windows) Safari", false),
        ("Opera/9.8 (MSIE 8.0; Windows)", false),
        ("Mozilla/5.0 (Windows NT 10.0) MSIE Edg/120", false),
        ("Lynx/2.8 MSIE Win", false),
        ("Mozilla/5.0 MSIE Win OPR/1", false),
        ("", false),
    ] {
        let told = told(header::USER_AGENT, agent);
        assert_eq!((told.ie, told.json), (ie, false), "{agent}");
    }
    let json = told(header::ACCEPT, "application/json");
    assert_eq!((json.ie, json.json), (false, true));
    assert_eq!(
        super::agent(&HeaderMap::new()),
        hyscribe_render::site::Agent::default()
    );
}
