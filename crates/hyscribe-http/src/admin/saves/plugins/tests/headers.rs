// SPDX-License-Identifier: AGPL-3.0-or-later

//! The cookies and headers the test extension sends (the SDK's `headers`)
//! against PHP's (`reference/headers/golden.sh`), and two visitors behind
//! the page cache and a shared cache, neither of which is sent the other's.

use std::sync::Arc;

use axum::http::{HeaderMap, Method, Request, StatusCode, header};
use hyscribe_config::{Database, Mode, PageCache};
use tower::ServiceExt;

use super::*;
use crate::Site;
use crate::admin::tests::{SAVES, page_of, session_nonce};

/// What an answer made for one visitor carries, as `nocache_headers()`.
pub(super) const NOCACHE: [&str; 2] = [
    "cache-control: no-cache, must-revalidate, max-age=0, no-store, private",
    "expires: Wed, 11 Jan 1984 05:00:00 GMT",
];

/// The install with the test extension active, with the page cache and
/// `CDN_CACHE_TTL` when `cached`, and user 1's cookies.
pub(super) async fn active(
    dir: &Path,
    cached: bool,
) -> (Arc<Site>, String, tempfile::TempDir, Database) {
    active_with(dir, cached, MANIFEST).await
}

/// [`active`] with the extension's manifest replaced by `manifest`.
pub(super) async fn active_with(
    dir: &Path,
    cached: bool,
    manifest: &str,
) -> (Arc<Site>, String, tempfile::TempDir, Database) {
    let config = Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&config)
        .await
        .unwrap();
    raw_sql(
        &config,
        include_str!("../../../../../../../reference/headers/content.sql"),
    )
    .await;
    hyscribe_db::cache::flush(&config);
    let writer = Writer::open(&config, Mode::Primary).await.unwrap();
    let name = hyscribe_testkit::saves::name();
    let (site, cookies, plugins) = served_with(name, writer, dir, manifest).await;
    let nonce = session_nonce(&site, &cookies, &format!("activate-plugin_{FILE}")).await;
    let uri = format!(
        "/hs-admin/plugins?action=activate&plugin=hyscribe-test%2Fhyscribe-test.php&plugin_status=all&paged=1&s=&_wpnonce={nonce}"
    );
    assert_eq!(live(&site, &uri, &cookies).await.status(), 302);
    let site = Arc::try_unwrap(site).ok().unwrap();
    let on = PageCache {
        on: cached,
        ttl: 600,
        max_size: 1 << 30,
        cdn_ttl: cached.then_some(300),
    };
    let site = site.with_page_cache_in(&dir.join("cache"), on).unwrap();
    (Arc::new(site), cookies, plugins, config)
}

/// `ext_hooks` set to `state`, or taken away for `-`.
pub(super) async fn hooks(config: &Database, state: &str) {
    let writer = Writer::open(config, Mode::Primary).await.unwrap().unwrap();
    let mut write = writer.begin().await.unwrap();
    if state == "-" {
        delete_option(&mut write, "ext_hooks").await.unwrap();
    } else {
        let state = Value::String(state.as_bytes().to_vec());
        update_option(&mut write, "ext_hooks", &state, None)
            .await
            .unwrap();
    }
    write.commit().await.unwrap();
}

/// `method` of `uri` with `sent` headers, as `serve` answers it: the
/// status, the headers and the body.
pub(super) async fn asked_with(
    site: &Arc<Site>,
    method: &str,
    uri: &str,
    sent: &[(&str, &str)],
) -> (StatusCode, HeaderMap, String) {
    let mut request = Request::builder()
        .method(Method::from_bytes(method.as_bytes()).unwrap())
        .uri(uri)
        .header(header::HOST, "127.0.0.1:8081");
    for (name, value) in sent {
        request = request.header(*name, *value);
    }
    let request = request.body(axum::body::Body::empty()).unwrap();
    let response = crate::live(Arc::clone(site)).oneshot(request).await;
    let response = response.unwrap();
    let (status, headers) = (response.status(), response.headers().clone());
    (status, headers, page_of(response).await)
}

/// The headers of `headers` the oracle keeps, as it writes them, without
/// the encoding Apache varies on and HyScribe adds elsewhere.
fn shown(headers: &HeaderMap) -> Vec<String> {
    const KEPT: [&str; 11] = [
        "referrer-policy",
        "set-cookie",
        "cache-control",
        "expires",
        "pragma",
        "vary",
        "allow",
        "location",
        "nonce",
        "cart-token",
        "x-robots-tag",
    ];
    let mut lines: Vec<String> = Vec::new();
    for (name, value) in headers {
        let name = name.as_str();
        let kept = KEPT.contains(&name)
            || name.starts_with("x-ext-")
            || name.starts_with("access-control-");
        if kept {
            lines.push(format!(
                "{name}: {}",
                String::from_utf8_lossy(value.as_bytes())
            ));
        }
    }
    settled(lines)
}

/// `lines` by name, a cookie's `Max-Age` masked as the oracle masks it and
/// `Vary` without the encoding.
fn settled(lines: Vec<String>) -> Vec<String> {
    let mut lines: Vec<String> = lines
        .into_iter()
        .filter_map(|line| match line.strip_prefix("vary: ") {
            Some(names) => {
                let names = names.split(',').map(str::trim);
                let names: Vec<&str> = names.filter(|name| *name != "Accept-Encoding").collect();
                (!names.is_empty()).then(|| format!("vary: {}", names.join(", ")))
            }
            None => Some(line),
        })
        .map(|line| match line.split_once("Max-Age=") {
            Some((before, after)) if !after.starts_with('0') => {
                let after = after.trim_start_matches(|c: char| c.is_ascii_digit());
                let after = after.trim_start_matches("%left%");
                format!("{before}Max-Age=%left%{after}")
            }
            _ => line,
        })
        .collect();
    lines.sort_by(|a, b| a.split(':').next().cmp(&b.split(':').next()));
    lines
}

/// Every request of `reference/headers/requests.list` answers with PHP's
/// status, cookies and headers. Where the extension set a cookie or read
/// one or a request header, HyScribe adds `nocache_headers()`, which PHP
/// leaves to the plugin.
#[tokio::test(flavor = "multi_thread")]
async fn the_cookies_and_headers_are_php_s() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let (site, _, _plugins, config) = active(dir.path(), false).await;
    let golden = include_str!("../../../../../tests/golden/extension-headers.tsv");
    let mut seen = 0;
    for line in golden.lines() {
        let [state, method, path, sent, status, php] =
            line.split('\t').collect::<Vec<_>>().try_into().unwrap();
        hooks(&config, state).await;
        let sent: Vec<(&str, &str)> = sent.split('|').filter_map(|h| h.split_once(": ")).collect();
        let uri = path.replace("/wp-admin/admin-ajax.php", "/hs-admin/admin-ajax");
        let (ours, headers, _) = asked_with(&site, method, &uri, &sent).await;
        assert_eq!(ours.as_str(), status, "{line}");
        let mut php: Vec<String> = php.split(" | ").map(String::from).collect();
        let route = path.ends_with("basics/headers") && method != "OPTIONS";
        // A 304 and an `error` end before `send_headers`.
        let ends = status == "304" || path.contains("error=403");
        let personal = route || ["cookies", "visit", "range"].contains(&state) && !ends;
        if personal && !php.iter().any(|line| line.starts_with("cache-control")) {
            php.extend(NOCACHE.map(String::from));
        }
        php.retain(|line| !line.is_empty());
        // The host's own goes with every answer the extension sends none for.
        if !php.iter().any(|line| line.starts_with("referrer-policy")) {
            php.push("referrer-policy: strict-origin-when-cross-origin".into());
        }
        let mut ours = shown(&headers);
        // PHP's built-in server, which recorded the conditional requests,
        // leaves out a header with an empty value; Apache sends it.
        if sent.iter().any(|(name, _)| name.starts_with("If-")) {
            ours.retain(|line| !line.ends_with(": "));
        }
        assert_eq!(ours, settled(php), "{line}");
        // Named by neither grant, from `wp_headers` and from a route.
        let framed = headers.get(header::X_FRAME_OPTIONS);
        assert!(framed.is_none_or(|value| value != "ALLOWALL"), "{line}");
        let cookies = headers.get_all(header::SET_COOKIE);
        let core = |value: &axum::http::HeaderValue| value.as_bytes().starts_with(b"wordpress");
        assert!(!cookies.iter().any(core), "{line}");
        seen += 1;
    }
    assert_eq!(seen, 83);
    // A policy that tells other sites more than the host's own is refused.
    hooks(&config, "lax").await;
    let (_, headers, _) = asked_with(&site, "GET", "/", &[]).await;
    assert_eq!(headers["x-ext-sent"], "refused");
    assert_eq!(
        headers[header::REFERRER_POLICY],
        "strict-origin-when-cross-origin"
    );
}

/// Whether `headers` let a shared cache keep the answer.
pub(super) fn public(headers: &HeaderMap) -> bool {
    let control = headers.get_all(header::CACHE_CONTROL).iter();
    let control: Vec<&str> = control.map(|value| value.to_str().unwrap()).collect();
    let control = control.join(", ");
    let told = control.contains("public") || control.contains("s-maxage");
    told || headers.contains_key("cdn-cache-control")
}

/// Two visitors with a cookie of the extension's each, and one without: no
/// answer made from a cookie, or setting one, is kept or told to a shared
/// cache, on any route, one after another and at once. What is the same
/// for everyone is kept, with the headers the extension sent.
#[tokio::test(flavor = "multi_thread")]
async fn no_visitor_is_sent_another_s_answer() {
    // Alone: the page cache purges again two seconds after a change, which a loaded run overtakes.
    let _saves = SAVES.alone().await;
    let dir = tempfile::tempdir().unwrap();
    let (site, admin, _plugins, config) = active(dir.path(), true).await;
    let cache = site.page_cache().unwrap();
    let ann = [("cookie", "ext_pref=ann")];
    let bob = [("cookie", "ext_pref=bob")];
    let visit = |headers: &HeaderMap| {
        let visit = headers.get("x-ext-visit");
        visit.map(|value| value.to_str().unwrap().to_string())
    };
    hooks(&config, "visit").await;
    for uri in [
        "/",
        "/?p=1",
        "/?page_id=2",
        "/?feed=rss2",
        "/?p=999999",
        "/?ext_map=list&ext_n=1",
        "/?ext_map=list&ext_n=2",
    ] {
        for method in ["HEAD", "GET"] {
            for (sent, name) in [(&ann, "ann"), (&bob, "bob")] {
                let (_, headers, _) = asked_with(&site, method, uri, sent).await;
                assert_eq!(visit(&headers).as_deref(), Some(name), "{method} {uri}");
                assert!(!headers.contains_key(header::SET_COOKIE), "{method} {uri}");
                assert!(!public(&headers), "{method} {uri}");
            }
            let (_, headers, _) = asked_with(&site, method, uri, &[]).await;
            assert_eq!(visit(&headers), None, "{method} {uri}");
            assert!(headers.contains_key(header::SET_COOKIE), "{method} {uri}");
            assert!(!public(&headers), "{method} {uri}");
        }
    }
    // Requests for one page at once, which wait on one another's.
    let at_once = |sent: &'static [(&str, &str)]| {
        let site = Arc::clone(&site);
        tokio::spawn(async move { asked_with(&site, "GET", "/?cat=1", sent).await.1 })
    };
    let (first, second, third) = tokio::join!(
        at_once(&[("cookie", "ext_pref=ann")]),
        at_once(&[("cookie", "ext_pref=bob")]),
        at_once(&[]),
    );
    assert_eq!(visit(&first.unwrap()).as_deref(), Some("ann"));
    assert_eq!(visit(&second.unwrap()).as_deref(), Some("bob"));
    assert_eq!(visit(&third.unwrap()), None);
    // A REST answer from two visitors' request headers, and an Ajax one.
    for token in ["t1", "t2"] {
        let uri = "/?rest_route=/ext/v1/basics/headers";
        let (_, headers, body) = asked_with(&site, "GET", uri, &[("cart-token", token)]).await;
        assert_eq!(headers.get("cart-token").unwrap(), token);
        assert!(body.contains(token) && !public(&headers), "{body}");
    }
    let ajax = "/hs-admin/admin-ajax?action=ext_cookie";
    let (_, headers, _) = asked_with(&site, "GET", ajax, &[]).await;
    assert!(headers.contains_key(header::SET_COOKIE) && !public(&headers));
    assert_eq!(cache.held().0, 0, "nothing of a visitor's was kept");
    for state in ["cookies", "nocache", "vary", "public-read"] {
        hooks(&config, state).await;
        for uri in ["/", "/?feed=rss2"] {
            let (_, headers, _) = asked_with(&site, "GET", uri, &[]).await;
            assert!(!public(&headers), "{state} {uri}");
            assert_eq!(cache.held().0, 0, "{state} {uri}");
        }
    }
    // An answer the extension calls public goes out so to a visitor, and is
    // left to the caches in front; a user's own, and a commenter's, never.
    hooks(&config, "public").await;
    let (_, headers, _) = asked_with(&site, "GET", "/", &[]).await;
    assert_eq!(
        headers.get(header::CACHE_CONTROL).unwrap(),
        "public, max-age=600"
    );
    for cookie in [admin.as_str(), "comment_author_x=Ann"] {
        let (_, headers, _) = asked_with(&site, "GET", "/", &[("cookie", cookie)]).await;
        assert!(!public(&headers), "{cookie}");
    }
    let (_, headers, _) = asked_with(&site, "GET", "/?p=7501", &[]).await;
    assert!(!public(&headers), "a post behind a password");
    assert_eq!(cache.held().0, 0);
    // The same for everyone: kept, and the hit carries the miss's headers.
    // `hooks` committed an option write, so clear its pending second purge
    // before filling the cache.
    hooks(&config, "headers").await;
    cache.settle();
    for (held, uri) in [(1, "/"), (2, "/?p=1"), (3, "/?feed=rss2")] {
        let (_, miss, page) = asked_with(&site, "GET", uri, &ann).await;
        assert_eq!(cache.held().0, held, "{uri}");
        let (_, hit, same) = asked_with(&site, "GET", uri, &bob).await;
        assert_eq!((&hit, &same), (&miss, &page), "{uri}");
        assert_eq!(hit.get("x-ext-sent").unwrap(), "yes");
        assert_eq!(hit.get("x-robots-tag").unwrap(), "noindex, nofollow");
        assert!(public(&hit), "{uri}");
    }
}

/// State an extension seeds for the Interactivity API from a visitor's cookie
/// is printed in that visitor's page only: the page is not kept or told to a
/// shared cache for the next, in any order, while state the same for
/// everyone is kept and served to all.
#[tokio::test(flavor = "multi_thread")]
async fn a_visitor_s_interactivity_state_is_never_kept() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let (site, _admin, _plugins, config) = active(dir.path(), true).await;
    let cache = site.page_cache().unwrap();
    hooks(&config, "interactivity-visitor").await;
    for uri in ["/", "/?p=1"] {
        for (cookie, who) in [
            ("ext_pref=ann", "ann"),
            ("ext_pref=bob", "bob"),
            ("", "guest"),
        ] {
            let sent: &[(&str, &str)] = if cookie.is_empty() {
                &[]
            } else {
                &[("cookie", cookie)]
            };
            for method in ["GET", "GET"] {
                let (_, headers, body) = asked_with(&site, method, uri, sent).await;
                let mine = format!("\"who\":\"{who}\"");
                assert!(body.contains(&mine), "{uri} {who}");
                for other in ["ann", "bob", "guest"].iter().filter(|name| **name != who) {
                    assert!(
                        !body.contains(&format!("\"who\":\"{other}\"")),
                        "{uri} {who}"
                    );
                }
                assert!(!public(&headers), "{uri} {who}");
            }
        }
    }
    assert_eq!(cache.held().0, 0, "nothing of a visitor's was kept");
    // State the same for everyone is kept, and the next visitor is served it.
    hooks(&config, "interactivity").await;
    crate::page_cache::tests::settle(&cache);
    let (_, _, page) = asked_with(&site, "GET", "/", &[("cookie", "ext_pref=ann")]).await;
    assert!(page.contains("hyscribe-test/cart"), "{page}");
    assert!(!page.contains("hyscribe-test/visitor"));
    assert_eq!(cache.held().0, 1);
    let (_, _, same) = asked_with(&site, "GET", "/", &[("cookie", "ext_pref=bob")]).await;
    assert_eq!(same, page);
}

/// A second extension beside the first, the same but for its grants, which
/// name neither `X-Ext-Page` nor `Nonce`: active in the order `first`
/// says, the one with the grants first or last.
async fn beside(plugins: &Path, config: &Database, first: bool) {
    let manifest = MANIFEST
        .replace("\"X-Ext-Page\", ", "")
        .replace("\"Nonce\", ", "");
    second(plugins, config, (&manifest, !first)).await;
}

/// The test extension a second time beside the first, as `manifest` has it
/// but for its names, active before the first or after it.
pub(super) async fn second(plugins: &Path, config: &Database, (manifest, before): (&str, bool)) {
    let folder = plugins.join("hyscribe-second");
    std::fs::create_dir_all(&folder).unwrap();
    let manifest = manifest
        .replace("id = \"hyscribe-test\"", "id = \"hyscribe-second\"")
        .replace(
            &format!("replaces = \"{FILE}\""),
            &format!("replaces = \"{SECOND}\""),
        );
    std::fs::write(folder.join("hyscribe.ext.toml"), manifest).unwrap();
    let component = plugins.join("hyscribe-test/extension.wasm");
    std::fs::copy(component, folder.join("extension.wasm")).unwrap();
    let found = hyscribe_ext::installed::find(plugins, SECOND).unwrap();
    hyscribe_ext::installed::approve(&found).unwrap();
    let order = if before {
        [SECOND, FILE]
    } else {
        [FILE, SECOND]
    };
    let writer = Writer::open(config, Mode::Primary).await.unwrap().unwrap();
    let mut write = writer.begin().await.unwrap();
    update_option(&mut write, "active_plugins", &list(&order), None)
        .await
        .unwrap();
    write.commit().await.unwrap();
}

const SECOND: &str = "hyscribe-second/hyscribe-second.php";

/// A header or a CORS name goes out under the grant of the extension that
/// set it last, never another's on the same filter, in either order and
/// when the one with the grant only passes the other's on.
#[tokio::test(flavor = "multi_thread")]
async fn each_header_goes_under_its_own_extension_s_grant() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let (site, _, plugins, config) = active(dir.path(), false).await;
    for (state, first, page, exposed) in [
        // Each sets it over the other's: the last one's grant counts.
        ("by-each", true, None, 1),
        ("by-each", false, Some(FILE), 1),
        // The first sets it, and the second passes it on.
        ("by-first", true, Some(FILE), 1),
        ("by-first", false, None, 0),
        // 1 KiB of names the one with the grant added, none of the other's.
        ("by-long", false, None, 204),
    ] {
        beside(plugins.path(), &config, first).await;
        hooks(&config, state).await;
        let what = format!("{state}, the grant first: {first}");
        let (_, headers, _) = asked_with(&site, "GET", "/", &[]).await;
        let sent = headers.get("x-ext-page").map(|v| v.to_str().unwrap());
        assert_eq!(sent, page, "{what}");
        let (_, headers, _) = asked_with(&site, "GET", "/?rest_route=/", &[]).await;
        for name in ["expose", "allow"] {
            let listed = headers.get(format!("access-control-{name}-headers"));
            let listed = listed.unwrap().to_str().unwrap().split(", ");
            let nonces = listed.filter(|name| *name == "Nonce").count();
            assert_eq!(nonces, exposed, "{name}, {what}");
        }
    }
}

/// The allowed CORS request headers take the names an extension may read,
/// the exposed response headers those it may send: a name granted to be
/// sent only is exposed and not allowed.
#[tokio::test(flavor = "multi_thread")]
async fn allowed_cors_names_follow_the_read_grant() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let (site, _, plugins, config) = active(dir.path(), false).await;
    let manifest = MANIFEST.replace("read = [\"Nonce\", \"Cart-Token\"]", "read = [\"Nonce\"]");
    assert_ne!(manifest, MANIFEST);
    let folder = plugins.path().join("hyscribe-test");
    std::fs::write(folder.join("hyscribe.ext.toml"), manifest).unwrap();
    let found = hyscribe_ext::installed::find(plugins.path(), FILE).unwrap();
    hyscribe_ext::installed::approve(&found).unwrap();
    hooks(&config, "headers").await;
    let (_, headers, _) = asked_with(&site, "GET", "/?rest_route=/", &[]).await;
    let names = |kind: &str| {
        let listed = headers.get(format!("access-control-{kind}-headers"));
        listed
            .unwrap()
            .to_str()
            .unwrap()
            .split(", ")
            .map(str::to_owned)
            .collect::<Vec<_>>()
    };
    let (allowed, exposed) = (names("allow"), names("expose"));
    assert!(allowed.contains(&"Nonce".to_owned()), "{allowed:?}");
    assert!(!allowed.contains(&"Cart-Token".to_owned()), "{allowed:?}");
    assert!(exposed.contains(&"Cart-Token".to_owned()), "{exposed:?}");
}

/// An activation and a cron event send no answer of their extension's:
/// its cookies, headers and `nocache_headers()` are denied there.
#[tokio::test(flavor = "multi_thread")]
async fn actions_and_events_send_nothing() {
    use hyscribe_write::cron::Extensions;
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies, plugins, config) = active(dir.path(), false).await;
    hooks(&config, "unsent").await;
    let denied = "Err(SdkError::Denied(\"no answer is sent from here\"))\n".repeat(3);
    let writer = Writer::open(&config, Mode::Primary).await.unwrap().unwrap();
    let ran = async || {
        let mut write = writer.begin().await.unwrap();
        let ran = write.option_value("ext_ran").await.unwrap();
        delete_option(&mut write, "ext_ran").await.unwrap();
        write.commit().await.unwrap();
        ran.map(|ran| String::from_utf8(ran).unwrap())
    };
    for action in ["deactivate", "activate"] {
        let nonce = session_nonce(&site, &cookies, &format!("{action}-plugin_{FILE}")).await;
        let uri = format!(
            "/hs-admin/plugins?action={action}&plugin=hyscribe-test%2Fhyscribe-test.php&plugin_status=all&paged=1&s=&_wpnonce={nonce}"
        );
        let (status, headers, _) = asked_with(&site, "GET", &uri, &[("cookie", &cookies)]).await;
        assert_eq!(status, 302, "{action}");
        assert!(!headers.contains_key("x-ext-sent"), "{action}");
        let set = headers.get_all(header::SET_COOKIE).iter();
        assert!(!set.into_iter().any(|v| v.as_bytes().starts_with(b"ext_")));
    }
    assert_eq!(ran().await.as_deref(), Some(denied.as_str()), "activation");
    let folder = plugins.path();
    let runtime = Arc::new(Runtime::new(folder, folder));
    let mut write = writer.begin().await.unwrap();
    let given = (hyscribe_config::Constants::default(), None, None);
    let cron = crate::extensions::cron_extensions(&mut write, runtime, given);
    let cron = cron.await.unwrap();
    cron.fire(&mut write, "ext_event", Vec::new())
        .await
        .unwrap();
    write.commit().await.unwrap();
    assert_eq!(
        ran().await.as_deref(),
        Some(denied.as_str()),
        "a cron event"
    );
}

/// The messages `pre_wp_mail` saw, as the relay would have: who and what.
#[derive(Default)]
struct Relay(std::sync::Mutex<Vec<(String, String)>>);

impl hyscribe_mail::Hooks for Relay {
    fn pre_wp_mail(&self, atts: &hyscribe_mail::Mail) -> Option<bool> {
        let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
        let sent = (text(&atts.to), text(&atts.subject));
        self.0.lock().unwrap().push(sent);
        Some(true)
    }
}

/// A cron event's extensions mail once their callbacks have run, as PHP's
/// callbacks mail inside the event: in the order they mailed, none when the
/// callback faults, at most 50 messages and 2 MiB of them, and none where the
/// cron has no transport.
#[tokio::test(flavor = "multi_thread")]
async fn a_cron_event_mails_when_its_callbacks_end() {
    use hyscribe_write::cron::Extensions;
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let (_site, _, plugins, config) = active(dir.path(), false).await;
    let writer = Writer::open(&config, Mode::Primary).await.unwrap().unwrap();
    let folder = plugins.path();
    let runtime = Arc::new(Runtime::new(folder, folder));
    let fire = async |state: &str, relay: Option<&Arc<Relay>>| {
        hooks(&config, state).await;
        let mailer = relay.map(|relay| {
            let mail = hyscribe_config::Mail {
                smtp: None,
                from: None,
            };
            let home = b"http://127.0.0.1:8081";
            let (mailer, _) = hyscribe_mail::Mailer::new(&mail, home, relay.clone());
            Arc::new(mailer)
        });
        let mut write = writer.begin().await.unwrap();
        let given = (hyscribe_config::Constants::default(), None, mailer);
        let cron = crate::extensions::cron_extensions(&mut write, runtime.clone(), given);
        let cron = cron.await.unwrap();
        cron.fire(&mut write, "ext_event", Vec::new())
            .await
            .unwrap();
        // The action's end: its mail goes out only if it committed.
        cron.settle(true).await;
        let ran = write.option_value("ext_ran").await.unwrap();
        delete_option(&mut write, "ext_ran").await.unwrap();
        write.commit().await.unwrap();
        ran.map(|ran| String::from_utf8(ran).unwrap())
    };
    let seen = |relay: &Arc<Relay>| {
        let mut seen = relay.0.lock().unwrap().clone();
        seen.sort();
        seen
    };
    let relay = Arc::new(Relay::default());
    let ran = fire("mail", Some(&relay)).await;
    // What PHP's cron answers its callback and sends (`reference/mail/cron-golden.sh`).
    let golden = include_str!("../../../../../tests/golden/extension-cron-mail.tsv");
    let rows: Vec<Vec<&str>> = golden
        .lines()
        .map(|row| row.split('\t').collect())
        .collect();
    let php = String::from_utf8(hyscribe_testkit::unhex(rows[0][1])).unwrap();
    assert_eq!(ran.as_deref(), Some(php.as_str()));
    let mut php_sent: Vec<(String, String)> = rows[1..]
        .iter()
        .map(|row| (row[1].to_string(), row[2].to_string()))
        .collect();
    php_sent.sort();
    assert_eq!(seen(&relay), php_sent);
    let sent = |n: usize| (format!("n{n}@example.test"), format!("Event {n}"));
    assert_eq!(php_sent, [sent(0), sent(1)]);
    // The callback faulted after it mailed: nothing is sent.
    let relay = Arc::new(Relay::default());
    assert_eq!(fire("mail-fault", Some(&relay)).await, None);
    assert!(seen(&relay).is_empty());
    // Sixty are asked for and fifty kept.
    let relay = Arc::new(Relay::default());
    let ran = fire("mail-many", Some(&relay)).await.unwrap();
    let answers: Vec<&str> = ran.lines().collect();
    assert_eq!(answers.iter().filter(|a| **a == "Ok(true)").count(), 50);
    assert!(
        answers[50..]
            .iter()
            .all(|a| a.starts_with("Err(SdkError::Failed("))
    );
    assert_eq!(seen(&relay).len(), 50);
    // A message of 3 MiB is more than the outbox holds.
    let relay = Arc::new(Relay::default());
    let ran = fire("mail-big", Some(&relay)).await.unwrap();
    assert!(ran.starts_with("Err(SdkError::Failed("), "{ran}");
    assert!(seen(&relay).is_empty());
    // A run rolled back after its callback mailed sends nothing, and the
    // next run, which the rollback leaves due, sends its mail once.
    let relay = Arc::new(Relay::default());
    hooks(&config, "mail").await;
    let mail = hyscribe_config::Mail {
        smtp: None,
        from: None,
    };
    let (mailer, _) = hyscribe_mail::Mailer::new(&mail, b"http://127.0.0.1:8081", relay.clone());
    let mut write = writer.begin().await.unwrap();
    let given = (
        hyscribe_config::Constants::default(),
        None,
        Some(Arc::new(mailer)),
    );
    let cron = crate::extensions::cron_extensions(&mut write, runtime.clone(), given)
        .await
        .unwrap();
    cron.fire(&mut write, "ext_event", Vec::new())
        .await
        .unwrap();
    cron.settle(false).await;
    assert!(seen(&relay).is_empty());
    cron.fire(&mut write, "ext_event", Vec::new())
        .await
        .unwrap();
    cron.settle(true).await;
    assert_eq!(seen(&relay), [sent(0), sent(1)]);
    // Nothing is left to send once settled.
    cron.settle(true).await;
    assert_eq!(seen(&relay).len(), 2);
    drop(write);
    // Without a transport the mail is not served, as in an activation.
    let ran = fire("mail", None).await.unwrap();
    let unserved = "Err(SdkError::Failed(\"not served by this host yet\"))";
    assert_eq!(ran, format!("{unserved}\n{unserved}"));
}

use crate::mail::tests::Transport;

/// The mail hooks of the extensions reach a cron event's mail too, which goes
/// out once the event's action has committed: `pre_wp_mail` answering ends
/// the call, an answer of false stops it, a callback that faults leaves the
/// message as it was and sent, and one that mails from its own `wp_mail`
/// filter does not loop. The hooks of a message sent after its action ended
/// have no write or read of their own, so the states of this test name what
/// the callbacks do in the message's subject.
#[tokio::test(flavor = "multi_thread")]
async fn a_cron_event_s_mail_fires_the_mail_hooks() {
    use hyscribe_write::cron::Extensions;
    use std::sync::atomic::Ordering;
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let (_site, _, plugins, config) = active(dir.path(), false).await;
    let writer = Writer::open(&config, Mode::Primary).await.unwrap().unwrap();
    let folder = plugins.path();
    let runtime = Arc::new(Runtime::new(folder, folder));
    let sent_in = async |state: &str| {
        hooks(&config, state).await;
        let transport = Arc::new(Transport::default());
        let mail = hyscribe_config::Mail::default();
        let (mailer, _) =
            hyscribe_mail::Mailer::new(&mail, b"http://127.0.0.1:8081", transport.clone());
        let mut write = writer.begin().await.unwrap();
        let given = (
            hyscribe_config::Constants::default(),
            None,
            Some(Arc::new(mailer)),
        );
        let cron = crate::extensions::cron_extensions(&mut write, runtime.clone(), given);
        let cron = cron.await.unwrap();
        cron.fire(&mut write, "ext_event", Vec::new())
            .await
            .unwrap();
        delete_option(&mut write, "ext_ran").await.unwrap();
        write.commit().await.unwrap();
        cron.settle(true).await;
        transport.sent.load(Ordering::SeqCst)
    };
    // Sent through the transport once when nothing stops it.
    assert_eq!(sent_in("mail-subject-plain").await, 1);
    assert_eq!(sent_in("mail-subject-edit").await, 1);
    // `pre_wp_mail` answered, so nothing was sent, true or false.
    assert_eq!(sent_in("mail-subject-pre").await, 0);
    assert_eq!(sent_in("mail-subject-pre-false").await, 0);
    // A callback that faults leaves the mail as it was: sent.
    assert_eq!(sent_in("mail-subject-fault").await, 1);
    // A message mailed from the `wp_mail` filter of an action that ended is
    // kept from queueing, so the hooks do not loop.
    assert_eq!(sent_in("mail-subject-loop").await, 1);
}

/// A feed the client has ends at `send_headers`, as in PHP: the
/// extensions' `template_redirect` callbacks never run, so a request that
/// one of them would answer is a 304 all the same.
#[tokio::test(flavor = "multi_thread")]
async fn a_feed_the_client_has_ends_before_template_redirect() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let (site, _, _plugins, _config) = active(dir.path(), false).await;
    let (status, headers, _) = asked_with(&site, "GET", "/?feed=rss2", &[]).await;
    assert_eq!(status, 200);
    let etag = headers[header::ETAG].to_str().unwrap().to_string();
    let sent = [("If-None-Match", etag.as_str())];
    for late in ["1", "99", "100", "101"] {
        let uri = format!("/?feed=rss2&ext_late={late}");
        let (status, headers, body) = asked_with(&site, "GET", &uri, &[]).await;
        assert_eq!(status, 200, "{late}");
        assert_eq!(headers[header::CONTENT_TYPE], "text/plain; charset=UTF-8");
        assert_eq!(body, if late == "1" { "late" } else { late }, "{late}");
        let (status, _, body) = asked_with(&site, "GET", &uri, &sent).await;
        assert_eq!(status, 304, "{late}");
        assert_eq!(body, "", "{late}");
    }
}

/// The permalink structure `/%postname%/`, as the oracle's pretty state.
async fn pretty(config: &Database) {
    let writer = Writer::open(config, Mode::Primary).await.unwrap().unwrap();
    let mut write = writer.begin().await.unwrap();
    let structure = Value::String(b"/%postname%/".to_vec());
    update_option(&mut write, "permalink_structure", &structure, None)
        .await
        .unwrap();
    write.commit().await.unwrap();
}

/// What the extension sends from `wp_loaded` and `wp` goes out as PHP sends
/// it, on pages of each kind and with a redirect made there, the cookie
/// going with the redirect (`reference/lifecycle/send-golden.sh`), and an
/// answer made so is never kept by the page cache nor given to another
/// visitor. From `shutdown` PHP sends it on a redirect, which has no body,
/// and, at priority 0, on a page small enough to sit in `output_buffering`;
/// the host answers from the response it built, so nothing is sent there.
#[tokio::test(flavor = "multi_thread")]
async fn cookies_and_headers_from_wp_loaded_and_wp_are_php_s() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let (site, _, _plugins, config) = active(dir.path(), true).await;
    let cache = site.page_cache().unwrap();
    let golden = include_str!("../../../../../tests/golden/extension-lifecycle-send.tsv");
    let (mut sent, mut php_sent_late) = (0, 0);
    for state in ["plain", "pretty"] {
        if state == "pretty" {
            pretty(&config).await;
        }
        let rows = golden.lines().map(|line| line.split('\t'));
        for mut row in rows.filter(|row| row.clone().next() == Some(state)) {
            let (path, status, php) = (
                row.nth(1).unwrap(),
                row.next().unwrap(),
                row.next().unwrap(),
            );
            let hook = path.split("ext_life=send-").nth(1).unwrap();
            let hook = hook.split(['-', '&']).next().unwrap();
            let held = cache.held().0;
            let (ours, headers, _) = asked_with(&site, "GET", path, &[]).await;
            let ours_shown = shown(&headers);
            if hook.starts_with("shutdown") {
                // Left as the response was built.
                let mine = ours_shown.iter();
                assert!(
                    !mine.clone().any(|line| line.contains("ext_pref=")),
                    "{path}"
                );
                assert!(
                    !mine.clone().any(|line| line.starts_with("x-ext-sent")),
                    "{path}"
                );
                php_sent_late += php.contains("ext_pref=shutdown") as usize;
                continue;
            }
            assert_eq!(ours.as_str(), status, "{path}");
            let mut php: Vec<String> = php.split(" | ").map(String::from).collect();
            // Where the extension left the answer to be cached, HyScribe
            // keeps a visitor's own out of every cache: PHP leaves it to
            // the plugin.
            let personal = php.iter().any(|line| line.starts_with("set-cookie"));
            if personal && !php.iter().any(|line| line.starts_with("cache-control")) {
                php.extend(NOCACHE.map(String::from));
            }
            php.retain(|line| !line.is_empty());
            let mut ours_shown = ours_shown;
            // The host's own, which this recording leaves out.
            ours_shown.retain(|line| !line.starts_with("referrer-policy"));
            // A canonical redirect's address is the site's, not the test's.
            if !path.contains("redirect") && status == "301" {
                php.retain(|line| !line.starts_with("location"));
                ours_shown.retain(|line| !line.starts_with("location"));
            }
            assert_eq!(ours_shown, settled(php), "{state} {path}");
            assert!(!public(&headers), "{path}");
            assert_eq!(cache.held().0, held, "{path} was kept");
            // The next visitor, with a cookie of their own, is answered
            // afresh, not from what the first was.
            let again = [("cookie", "ext_pref=other")];
            let (_, second, _) = asked_with(&site, "GET", path, &again).await;
            assert_eq!(shown(&second), shown(&headers), "{path}");
            assert_eq!(cache.held().0, held, "{path} was kept for another");
            sent += 1;
        }
    }
    // Two canonical redirects, where PHP sends from `shutdown` too.
    assert_eq!((sent, php_sent_late), (20, 2), "the golden's rows");
}

/// An extension's cookie from `wp_loaded` or `wp` never carries a name of
/// WordPress's, and a `Cache-Control` of its own that would open the answer
/// to every cache does not: the answer stays private and out of the page
/// cache.
#[tokio::test(flavor = "multi_thread")]
async fn wordpress_cookie_names_and_public_caching_stay_refused_on_wp_loaded_and_wp() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let (site, _, _plugins, _config) = active(dir.path(), true).await;
    let cache = site.page_cache().unwrap();
    for hook in ["loaded", "wp"] {
        for rest in ["core", "public", "cookie-core-public"] {
            let path = format!("/?ext_life=send-{hook}-{rest}");
            let (_, headers, _) = asked_with(&site, "GET", &path, &[]).await;
            let cookies = headers.get_all(header::SET_COOKIE).iter();
            let cookies: Vec<&str> = cookies.map(|value| value.to_str().unwrap()).collect();
            let own = cookies
                .iter()
                .filter(|cookie| cookie.starts_with("ext_pref="))
                .count();
            assert_eq!((own, cookies.len()), (1, 1), "{path}");
            assert!(!public(&headers), "{path}");
            assert_eq!(cache.held().0, 0, "{path}");
        }
    }
}

/// `wp-trackback.php` runs `wp()` too: a callback on `wp` that sends
/// elsewhere ends it before a ping is read.
#[tokio::test(flavor = "multi_thread")]
async fn a_redirect_on_wp_ends_a_trackback() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let (site, _, _plugins, _config) = active(dir.path(), true).await;
    let ask = async |path: &str| asked_with(&site, "GET", path, &[]).await;
    let (status, headers, _) = ask("/wp-trackback.php?p=1&ext_life=wp").await;
    assert_eq!(status.as_u16(), 302);
    let to = headers[header::LOCATION].to_str().unwrap();
    assert!(to.ends_with("/ext-life-moved"), "{to}");
    // Without it, the post is where a request with no ping is sent.
    let (_, headers, _) = ask("/wp-trackback.php?p=1").await;
    let to = headers[header::LOCATION].to_str().unwrap();
    assert!(!to.contains("ext-life-moved"), "{to}");
}

/// An unapproved comment preview passes `Expires` and `Cache-Control` to
/// `wp_headers`, keeps them private when an extension asks for public caching,
/// and never enters the page cache.
#[tokio::test(flavor = "multi_thread")]
async fn unapproved_comment_preview_keeps_private_headers_through_hooks() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let (site, _, _plugins, config) = active(dir.path(), true).await;
    let cache = site.page_cache().unwrap();
    let preview = "/?p=1&unapproved=2&moderation-hash=x";

    let private = "private, max-age=600, must-revalidate";
    hooks(&config, "headers").await;
    let (_, headers, _) = asked_with(&site, "GET", preview, &[]).await;
    assert_eq!(headers["x-ext-given"], "Cache-Control Content-Type Expires");
    assert_eq!(headers[header::CACHE_CONTROL], private);
    assert!(headers.contains_key(header::EXPIRES));
    assert!(!public(&headers));
    assert_eq!(cache.held().0, 0);

    // `?error=404` overrides the preview headers with `nocache_headers()`.
    let (_, headers, _) = asked_with(&site, "GET", &format!("{preview}&error=404"), &[]).await;
    assert_eq!(
        headers["x-ext-given"],
        "Cache-Control Content-Type Expires Last-Modified"
    );
    assert!(
        headers[header::CACHE_CONTROL]
            .to_str()
            .unwrap()
            .contains("no-store")
    );

    // An extension asking for public caching cannot widen the private preview.
    hooks(&config, "public").await;
    let (_, headers, _) = asked_with(&site, "GET", preview, &[]).await;
    assert_eq!(headers[header::CACHE_CONTROL], private);
    assert!(!public(&headers));
    assert_eq!(cache.held().0, 0);
}
