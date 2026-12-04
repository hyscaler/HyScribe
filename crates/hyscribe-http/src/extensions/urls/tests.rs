// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;

fn text(s: &str) -> Value {
    Value::String(s.as_bytes().to_vec())
}

fn asked(site: &Site, name: &str, args: &[Value]) -> String {
    String::from_utf8(answer(site, name, args).unwrap().to_php_string()).unwrap()
}

/// What PHP's `set_url_scheme()` does with each scheme, and a URL it
/// cannot read a scheme from.
#[test]
fn schemes_are_set_as_set_url_scheme_sets_them() {
    let set = |url: &str, scheme: Option<&str>, ssl| {
        let scheme = scheme.map(text);
        String::from_utf8(set_url_scheme(url.as_bytes(), scheme.as_ref(), ssl)).unwrap()
    };
    assert_eq!(
        set("http://a.test/x", Some("https"), false),
        "https://a.test/x"
    );
    assert_eq!(
        set("https://a.test/x", Some("http"), true),
        "http://a.test/x"
    );
    assert_eq!(set("http://a.test/x", None, true), "https://a.test/x");
    assert_eq!(
        set("https://a.test/x", Some("admin"), false),
        "http://a.test/x"
    );
    assert_eq!(set("http://a.test//x/", Some("relative"), false), "/x/");
    assert_eq!(set("http://a.test", Some("relative"), false), "");
    assert_eq!(set("a.test/x", Some("https"), true), "a.test/x");
}

/// The URLs on a site served over HTTPS in a folder, and the names and
/// arguments this module does not serve.
#[tokio::test(flavor = "multi_thread")]
async fn urls_follow_the_site_s_address() {
    let site = crate::tests::site_at(Some("https://a.test"), Some("https://a.test/wp")).await;
    assert_eq!(
        asked(&site, "site_url", &[text("x"), text("http")]),
        "http://a.test/wp/x"
    );
    assert_eq!(
        asked(&site, "home_url", &[text("/b"), Value::Null]),
        "https://a.test/b"
    );
    assert_eq!(asked(&site, "home_url", &[Value::Int(5)]), "https://a.test");
    assert_eq!(
        asked(&site, "admin_url", &[]),
        "https://a.test/wp/hs-admin/"
    );
    assert_eq!(
        asked(&site, "content_url", &[text("x")]),
        "https://a.test/wp/wp-content/x"
    );
    let own = [text("/a/"), text("my-plugin/main.php")];
    let dir = [text(""), text("my-plugin/main.php")];
    assert_eq!(
        asked(&site, "plugins_url", &own),
        "https://a.test/wp/wp-content/plugins/my-plugin/a/"
    );
    assert_eq!(
        asked(&site, "plugin_dir_url", &dir),
        "https://a.test/wp/wp-content/plugins/my-plugin/"
    );
    assert_eq!(
        asked(&site, "get_rest_url", &[Value::Null, text("/x")]),
        "https://a.test/index.php?rest_route=/x"
    );
    assert_eq!(
        asked(&site, "includes_url", &[]),
        "https://a.test/wp/wp-includes/"
    );
    assert_eq!(
        asked(&site, "wp_login_url", &[text("0"), Value::Bool(false)]),
        "https://a.test/wp/hs-login"
    );
    assert_eq!(
        asked(&site, "wp_lostpassword_url", &[]),
        "https://a.test/wp/hs-login?action=lostpassword"
    );
    assert_eq!(answer(&site, "get_bloginfo", &[]), Err(UNSERVED));
}
