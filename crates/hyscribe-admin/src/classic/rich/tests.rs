// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;

/// The scripts are the extensions' own, as this site serves them.
#[test]
fn external_plugins_are_the_extensions_own() {
    let home = "https://wp.test/blog";
    let named = |url: &str| {
        let given = Value::Array(vec![entry("ext", string(url))]);
        let kept = external_plugins(home, &given, &["hr".into()]);
        kept.first().map(|(_, url)| text(&url.to_php_string()))
    };
    let at = "://wp.test/blog/wp-content/plugins/ext/js/a.js";
    for url in [
        format!("https{at}"),
        format!("http{at}"),
        format!("https{at}?ver=1"),
    ] {
        let kept = url.replacen("http:", "https:", 1);
        assert_eq!(named(&url), Some(kept));
    }
    assert!(named("https://wp.test/blog/wp-content/themes/ext/a.js").is_some());
    for url in [
        "https://evil.test/blog/wp-content/plugins/ext/a.js",
        "https://wp.test/blog.evil.test/wp-content/plugins/ext/a.js",
        "https://wp.test/blogs/wp-content/plugins/ext/a.js",
        "https://wp.test/blog/wp-content/uploads/a.js",
        "https://wp.test/blog/wp-content/plugins/a.js",
        "https://wp.test/blog/wp-content/plugins/ext/../../uploads/a.js",
        "https://wp.test/blog/wp-content/plugins/ext/%2e%2e/a.js",
        "https://wp.test/blog/wp-content/plugins/ext/a.css",
        "https://wp.test/blog/wp-content/plugins/ext/a.php?.js",
        "https://wp.test/blog/wp-content/plugins/ext/a\".js",
        "ftp://wp.test/blog/wp-content/plugins/ext/a.js",
        "//wp.test/blog/wp-content/plugins/ext/a.js",
        "/wp-content/plugins/ext/a.js",
        "",
    ] {
        assert_eq!(named(url), None, "{url}");
    }
    let given = Value::Array(vec![entry("hr", string(format!("https{at}")))]);
    assert!(external_plugins(home, &given, &["hr".into()]).is_empty());
    // A site whose own address has no scheme serves none.
    assert!(external_plugins("wp.test/blog", &given, &[]).is_empty());
}

/// The stylesheets are this site's, or those core named.
#[test]
fn stylesheets_stay_on_the_site() {
    let core = "http://wp.test/a.css,https://fonts.test/b.css";
    let named = "http://wp.test/a.css, https://fonts.test/b.css,https://evil.test/c.css,,\
                 http://wp.test/wp-content/plugins/ext/d%2C.css?v=1";
    assert_eq!(
        stylesheets("http://wp.test", core, named),
        "http://wp.test/a.css,https://fonts.test/b.css,http://wp.test/wp-content/plugins/ext/d%2C.css?v=1"
    );
    assert_eq!(stylesheets("http://wp.test", core, ""), "");
}
