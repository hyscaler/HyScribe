// SPDX-License-Identifier: AGPL-3.0-or-later

use std::sync::Arc;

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
    // `trailingslashit()` takes every trailing slash and backslash off first.
    for path in ["/", "\\"] {
        let given = [text(path), text("my-plugin/main.php")];
        assert_eq!(
            asked(&site, "plugin_dir_url", &given),
            "https://a.test/wp/wp-content/plugins/my-plugin/",
            "{path}"
        );
    }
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

/// `wp_upload_dir()` names HyScribe's uploads folder, by the month asked or
/// the site's own, or none without year and month folders; a site with no
/// uploads folder or a folder of its own is not served.
#[tokio::test(flavor = "multi_thread")]
async fn the_upload_dir_is_the_uploads_folder() {
    use hyscribe_config::ImageLimits;
    let site = Arc::into_inner(crate::tests::oracle_site().await).unwrap();
    assert_eq!(answer(&site, "wp_upload_dir", &[]), Err(UNSERVED));
    let dir = std::path::PathBuf::from("/srv/hyscribe/uploads");
    let mut site = site.with_uploads(crate::Uploads::new(dir, 1, ImageLimits::default()));
    let dir = |asked: &[Value], site: &Site| {
        let answer = answer(site, "wp_upload_dir", asked).unwrap();
        let entries = answer.as_array().unwrap().to_vec();
        entries
            .into_iter()
            .map(|(key, value)| match value {
                Value::Bool(false) => format!("{}=false", key.to_php_string().escape_ascii()),
                value => format!(
                    "{}={}",
                    key.to_php_string().escape_ascii(),
                    value.to_php_string().escape_ascii()
                ),
            })
            .collect::<Vec<_>>()
            .join(" ")
    };
    assert_eq!(
        dir(&[text("2026/05"), Value::Bool(false)], &site),
        "path=/srv/hyscribe/uploads/2026/05 url=http://127.0.0.1:8081/wp-content/uploads/2026/05 \
         subdir=/2026/05 basedir=/srv/hyscribe/uploads \
         baseurl=http://127.0.0.1:8081/wp-content/uploads error=false"
    );
    assert!(dir(&[text("20")], &site).contains(" subdir=/20/ "));
    let now = format_unix("/Y/m", crate::now(), site.zone());
    assert!(dir(&[Value::Null], &site).contains(&format!(" subdir={now} ")));
    std::sync::Arc::make_mut(&mut site.options)
        .insert("uploads_use_yearmonth_folders".into(), Vec::new());
    assert!(dir(&[text("2026/05")], &site).starts_with("path=/srv/hyscribe/uploads url="));
    std::sync::Arc::make_mut(&mut site.options)
        .insert("upload_path".into(), b" wp-content/uploads ".to_vec());
    assert!(answer(&site, "wp_upload_dir", &[]).is_ok());
    std::sync::Arc::make_mut(&mut site.options).insert("upload_url_path".into(), b"x".to_vec());
    assert_eq!(answer(&site, "wp_upload_dir", &[]), Err(UNSERVED));
    std::sync::Arc::make_mut(&mut site.options).insert("upload_url_path".into(), Vec::new());
    std::sync::Arc::make_mut(&mut site.options).insert("upload_path".into(), b"files".to_vec());
    assert_eq!(answer(&site, "wp_upload_dir", &[]), Err(UNSERVED));
}

/// Records the arguments `login_url` filters are given.
struct Recording(std::sync::Mutex<Vec<Vec<Value>>>);

impl hyscribe_model::hooks::Dispatch for Recording {
    fn attached(&self, hook: &str) -> bool {
        hook == "login_url"
    }

    fn filter(&self, _: &str, value: Value, args: &[Value]) -> Value {
        self.0.lock().unwrap().push(args.to_vec());
        value
    }

    fn action(&self, _: &str, _: &[Value]) {}
}

/// `login_url` is told whether a reauthentication was asked for.
#[tokio::test(flavor = "multi_thread")]
async fn the_login_url_filter_is_told_of_reauthentication() {
    let site = crate::tests::site_at(None, None).await;
    let recording = Arc::new(Recording(Default::default()));
    let dispatch: Arc<dyn hyscribe_model::hooks::Dispatch> = recording.clone();
    hyscribe_model::hooks::scoped(&dispatch, || {
        for reauth in [Value::Bool(true), Value::Bool(false)] {
            answer(&site, "wp_login_url", &[text("/x"), reauth]).unwrap();
        }
    });
    let told = recording.0.lock().unwrap().clone();
    assert_eq!(
        told,
        vec![
            vec![text("/x"), Value::Bool(true)],
            vec![text("/x"), Value::Bool(false)]
        ]
    );
}
