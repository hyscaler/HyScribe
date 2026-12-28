// SPDX-License-Identifier: AGPL-3.0-or-later

//! A shop's admin as an extension gives it: where an attachment's parent is
//! edited, its own page under a post type's menu with its bulk actions, its
//! styles and scripts in order, and an `admin_init` that sends the user
//! out, against `reference/shop-admin/golden.sh`.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use tower::ServiceExt;

use super::discussion::{extended, stored_with};
use super::private_views::logged_in;
use crate::Site;
use crate::admin::tests::{SAVES, nonce_of};
use crate::uploads::Uploads;

const FORM: &str = "application/x-www-form-urlencoded";

/// A site in `state` over the golden's content, its uploads under `dir`.
async fn shop(state: &str, dir: &Path) -> Arc<Site> {
    let content = [
        include_str!("../../../../reference/rest/users.sql"),
        include_str!("../../../../reference/catalog/content.sql"),
        include_str!("../../../../reference/shop-admin/content.sql"),
    ]
    .concat();
    let db = stored_with(&content, state, "-").await;
    let uploads = Uploads::new(
        dir.join("uploads"),
        1 << 20,
        hyscribe_config::ImageLimits::default(),
    );
    Arc::new(extended(&db, dir).await.with_uploads(uploads))
}

/// The status, redirect and body of `asked` over `site`.
async fn answered(site: &Arc<Site>, asked: Request<Body>) -> (StatusCode, String, String) {
    let reply = crate::live(Arc::clone(site)).oneshot(asked).await.unwrap();
    let status = reply.status();
    let location = reply.headers().get(header::LOCATION);
    let location = location.map_or(String::new(), |to| to.to_str().unwrap().to_string());
    let body = axum::body::to_bytes(reply.into_body(), usize::MAX).await;
    let body = String::from_utf8_lossy(&body.unwrap()).into_owned();
    (status, location, body)
}

async fn screen(site: &Arc<Site>, path: &str, cookie: &str) -> (StatusCode, String, String) {
    let asked = Request::get(format!("/hs-admin/{path}")).header(header::COOKIE, cookie);
    answered(site, asked.body(Body::empty()).unwrap()).await
}

/// The value of `name` in `tag`, quoted either way.
fn attribute<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let rest = tag.split_once(&format!(" {name}="))?.1;
    let quote = rest.chars().next()?;
    rest.get(1..)?.split(quote).next()
}

/// The fields of an attachment's JSON that tell of its parent.
fn parent(body: &str) -> String {
    let mut kept = String::new();
    for part in body.split("\"uploadedTo").skip(1) {
        let (name, value) = part.split_once("\":").unwrap();
        let length = match value.strip_prefix('"') {
            Some(text) => text.find('"').unwrap() + 2,
            None => value.find([',', '}']).unwrap(),
        };
        let value = value.get(..length).unwrap();
        kept.push_str(&format!("\"uploadedTo{name}\":{value}\n"));
    }
    kept
}

/// What `reference/shop-admin/kept.pl` keeps of the answer `body` to `path`.
fn kept(path: &str, body: &str) -> String {
    if path.contains("action=get-attachment") {
        return parent(body);
    }
    if path.starts_with("admin-ajax") {
        return body.into();
    }
    if let Some((_, message)) = body.split_once("<div class=\"wp-die-message\">") {
        return message.split("</div>").next().unwrap().into();
    }
    let named = [
        "id=\"ext-",
        "id='ext-",
        "class=\"ext-",
        "id=\"tmpl-media-modal\"",
        "id=\"media-editor-js\"",
    ];
    let mut kept = String::new();
    for tag in body.split('<') {
        let tag = tag.split('>').next().unwrap();
        if tag == "/head" {
            kept.push_str("/head\n");
        }
        let printed = ["link ", "script ", "p "]
            .iter()
            .any(|of| tag.starts_with(of));
        if !printed || !named.iter().any(|name| tag.contains(name)) {
            continue;
        }
        let mut parts = Vec::new();
        for name in ["id", "class", "media", "title"] {
            parts.extend(attribute(tag, name).map(|value| format!("{name}={value}")));
        }
        let version = tag.split_once("ver=p").map(|(_, version)| version);
        let digits = version.map(|version| version.split(|c: char| !c.is_ascii_digit()));
        if let Some(post) = digits.and_then(|mut digits| digits.next()) {
            let new = path.starts_with("post-new") && post != "0";
            parts.push(format!("ver=p{}", if new { "NEW" } else { post }));
        }
        kept.push_str(&format!("{}\n", parts.join(" ")));
    }
    kept
}

/// PHP's addresses as hs-admin prints them.
fn ours_of(php: &str) -> String {
    php.replace("wp-admin", "hs-admin")
        .replace("wp-login", "hs-login")
        .replace(".php", "")
}

/// The lists whose first post is PHP's global `$post` on the screen, which
/// `get_the_ID()` answers there; hs-admin sets it on the editing screens only.
const FIRST_POST: [&str; 2] = ["edit.php", "edit.php?post_type=ext_product"];

#[tokio::test(flavor = "multi_thread")]
async fn a_shop_s_admin_is_php_s() {
    let _saves = SAVES.lock().await;
    let golden = include_str!("../../tests/golden/shop-admin.tsv");
    let mut states: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for line in golden.lines() {
        let (state, rest) = line.split_once('\t').unwrap();
        states.entry(state).or_default().push(rest);
    }
    let mut failures = Vec::new();
    for (state, lines) in &states {
        let dir = tempfile::tempdir().unwrap();
        let site = shop(state, dir.path()).await;
        let mut cookies = BTreeMap::from([("visitor", String::new())]);
        for who in ["admin", "editor", "author", "subscriber"] {
            cookies.insert(who, logged_in(&site, who).await);
        }
        for line in lines {
            let [who, method, path, status, location, golden] =
                line.split('\t').collect::<Vec<_>>()[..]
            else {
                panic!("{line}");
            };
            let cookie = &cookies[who];
            let mut asked = ours_of(path);
            if path.contains("%nonce%") {
                let nonce = nonce_of(&site, cookie, 1, "bulk-reviews").await;
                asked = asked.replace("%nonce%", &nonce);
            }
            let (uri, form) = match asked.split_once('?') {
                Some((uri, form)) if method == "POST" && uri == "admin-ajax" => (uri, form),
                _ => (asked.as_str(), ""),
            };
            let request = Request::builder()
                .method(method)
                .uri(format!("/hs-admin/{uri}"))
                .header(header::HOST, "127.0.0.1:8081")
                .header(header::COOKIE, cookie)
                .header(header::CONTENT_TYPE, FORM)
                .body(Body::from(form.to_string()));
            let (code, to, body) = answered(&site, request.unwrap()).await;
            let php = String::from_utf8(hyscribe_testkit::unhex(golden)).unwrap();
            let (mut php, ours) = (
                ours_of(&php),
                ours_of(&kept(&path.replace(".php", ""), &body)),
            );
            if FIRST_POST.contains(&path) && *state == "store-screen" {
                php = php.replace("ver=p1\n", "ver=p0\n");
                php = php.replace("ver=p953\n", "ver=p0\n");
            }
            if code.as_str() != status || to != ours_of(location) || ours != php {
                failures.push(format!(
                    "{state} {who} {method} {path}\n  php:  {status} {location} {php:?}\n  ours: {code} {to} {ours:?}"
                ));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert_eq!(golden.lines().count(), 144);
}

/// No `admin_init` or `load-plugins.php` keeps who manages the plugins and themes from the screens
/// that turn an extension off, where PHP's would; anyone else is sent out.
#[tokio::test(flavor = "multi_thread")]
async fn the_screens_that_turn_an_extension_off_stay_open() {
    let _saves = SAVES.lock().await;
    let kept = [
        "plugins",
        "plugin-permissions?plugin=hyscribe-test%2Fhyscribe-test.php",
        "themes",
    ];
    for state in ["store-all", "store-die", "store-screen-die"] {
        let dir = tempfile::tempdir().unwrap();
        let site = shop(state, dir.path()).await;
        let admin = logged_in(&site, "admin").await;
        for path in kept {
            let (status, to, body) = screen(&site, path, &admin).await;
            assert_eq!(status, StatusCode::OK, "{state} {path} {to} {body}");
        }
        let (status, ..) = screen(&site, "users", &admin).await;
        assert_ne!(status, StatusCode::OK, "{state}");
        // The menu turns the user away before `admin_init`, as PHP's does.
        let subscriber = logged_in(&site, "subscriber").await;
        let (status, _, body) = screen(&site, "plugins", &subscriber).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert!(body.contains("not allowed to access this page"), "{body}");
        // Its own switch off is answered, not the redirect.
        let nonce = "deactivate-plugin_hyscribe-test/hyscribe-test.php";
        let nonce = nonce_of(&site, &admin, 1, nonce).await;
        let off = format!(
            "plugins?action=deactivate&plugin=hyscribe-test%2Fhyscribe-test.php&_wpnonce={nonce}"
        );
        let (status, to, body) = screen(&site, &off, &admin).await;
        assert_eq!(status, StatusCode::FOUND, "{body}");
        assert!(to.contains("deactivate=true"), "{to}");
    }
}

/// An upload from the form of an extension's own post type is answered with
/// where its post is edited, and the size of an upload is the site's limit.
#[tokio::test(flavor = "multi_thread")]
async fn an_upload_to_a_product_is_answered() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let site = shop("store", dir.path()).await;
    let cookie = logged_in(&site, "admin").await;
    let nonce = nonce_of(&site, &cookie, 1, "media-form").await;
    let png = include_bytes!("../../../hyscribe-image/tests/corpus/rgba.png");
    let mut body = Vec::new();
    for (name, value) in [
        ("action", "upload-attachment"),
        ("post_id", "951"),
        ("_wpnonce", nonce.as_str()),
    ] {
        let part =
            format!("--B\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n");
        body.extend(part.into_bytes());
    }
    body.extend(
        b"--B\r\nContent-Disposition: form-data; name=\"async-upload\"; filename=\"cup.png\"\r\n\
          Content-Type: image/png\r\n\r\n",
    );
    body.extend(png);
    body.extend(b"\r\n--B--\r\n");
    let asked = Request::post("/hs-admin/async-upload")
        .header(header::COOKIE, &cookie)
        .header(header::CONTENT_TYPE, "multipart/form-data; boundary=B")
        .body(Body::from(body));
    let (status, _, body) = answered(&site, asked.unwrap()).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let link = r#""uploadedToLink":"http:\/\/127.0.0.1:8081\/hs-admin\/post?post=951&action=edit""#;
    assert!(
        body.starts_with("{\"success\":true") && body.contains(link),
        "{body}"
    );
    // The address a plugin's script makes with `.php` leads to the same form.
    let (status, to, _) = screen(&site, "post-new.php?post_type=ext_product", &cookie).await;
    assert_eq!(status, StatusCode::MOVED_PERMANENTLY);
    let form = "http://127.0.0.1:8081/hs-admin/post-new?post_type=ext_product";
    assert_eq!(to, form);
    let reviews = "edit?post_type=ext_product&page=hyscribe-test-reviews";
    let (_, _, page) = screen(&site, reviews, &cookie).await;
    assert!(page.contains("<i id=\"max\">1048576</i>"), "{page}");
}
