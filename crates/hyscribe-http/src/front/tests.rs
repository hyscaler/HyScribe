// SPDX-License-Identifier: AGPL-3.0-or-later

use axum::http::header;
use hyscribe_ext::Answer;

use super::{response, sendable};
use crate::login::nocache;
use crate::tests::oracle_site;

fn named(response: &axum::response::Response, name: &str) -> Option<String> {
    let value = response.headers().get(name)?;
    Some(value.to_str().unwrap().to_string())
}

/// An extension's headers replace core's of their name and are sent as
/// `header()` sends them, but those it may not set and those HTTP cannot
/// carry.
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
    let sent = response(&site, answer, nocache()).unwrap();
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
    let plain = response(&site, Answer::Sent(200, Vec::new(), Vec::new()), Vec::new()).unwrap();
    let html = plain.headers().get(header::CONTENT_TYPE).unwrap();
    assert_eq!(html, "text/html; charset=UTF-8");
}

/// `wp_safe_redirect()` keeps a redirect on the site's host, sends an off
/// host one to the admin, and sends nothing for a location that comes out
/// empty; the 404 page is the caller's.
#[tokio::test]
async fn a_redirect_stays_on_the_site() {
    let site = oracle_site().await;
    let to = |location: &str, status| {
        let answer = Answer::Redirect(location.into(), status, "HyScribe Test".into());
        response(&site, answer, Vec::new()).unwrap()
    };
    let home = to("http://127.0.0.1:8081/ext-list.xml", 301);
    assert_eq!(home.status(), 301);
    let location = named(&home, "location").unwrap();
    assert_eq!(location, "http://127.0.0.1:8081/ext-list.xml");
    assert_eq!(named(&home, "x-redirect-by").unwrap(), "HyScribe Test");
    let away = to("http://example.test/away", 302);
    assert_eq!(away.status(), 302);
    let admin = named(&away, "location").unwrap();
    assert_eq!(admin, "http://127.0.0.1:8081/hs-admin/");
    let empty = to("", 301);
    assert_eq!(empty.status(), 200);
    assert_eq!(named(&empty, "location"), None);
    assert!(response(&site, Answer::NotFound, Vec::new()).is_none());
}
