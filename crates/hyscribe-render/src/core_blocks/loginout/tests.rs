// SPDX-License-Identifier: AGPL-3.0-or-later

use std::sync::{Arc, Mutex};

use hyscribe_model::hooks::{Dispatch, scoped};
use hyscribe_phpser::{Value, json_encode};
use hyscribe_testkit::unhex;

use crate::fixture::DefaultInstall;
use crate::site::{LoggedIn, Request, Site};
use crate::template::Renderer;
use crate::theme::twentytwentyfive;

/// Every case of `reference/loginout/golden.sh`. The oracle's `siteurl` is
/// its `WP_SITEURL`, the fixture's the stored option.
#[test]
fn matches_php() {
    let theme = twentytwentyfive();
    let site = DefaultInstall {
        home: b"http://127.0.0.1:8081".to_vec(),
    };
    let golden = include_str!("../../../tests/golden/loginout.tsv");
    let mut failures = Vec::new();
    for line in golden.lines() {
        let fields: Vec<Vec<u8>> = line.split('\t').map(unhex).collect();
        let request = Request {
            uri: fields[0].clone(),
            ..Request::default()
        };
        let php = String::from_utf8(fields[2].clone()).unwrap().replace(
            "http://127.0.0.1:8081/wp-login.php",
            "http://default-install.test/wp-login.php",
        );
        let ours = Renderer::new(&theme, &site, &request).render(&fields[1]);
        let ours = String::from_utf8(ours).unwrap();
        if ours != php {
            failures.push(format!(
                "{}\n  php:  {php}\n  ours: {ours}",
                String::from_utf8_lossy(&fields[1])
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "{} differ:\n{}",
        failures.len(),
        failures.join("\n")
    );
    assert_eq!(golden.lines().count(), 31);
}

/// A logged in user's link logs out, back to the page unless the block
/// says otherwise, whatever the visitor's would be.
#[test]
fn a_logged_in_user_gets_a_log_out_link() {
    let theme = twentytwentyfive();
    let request = Request {
        uri: b"/?p=1".to_vec(),
        ..Request::default()
    };
    let link = |attributes: &str| {
        let block = format!("<!-- wp:loginout {attributes} /-->");
        let html = Renderer::new(&theme, &Reader, &request).render(block.as_bytes());
        String::from_utf8(html).unwrap()
    };
    let back = "&#038;redirect_to=http%3A%2F%2Fs.test%2F%3Fp%3D1";
    for (attributes, back) in [
        ("{\"displayLoginAsForm\":true}", back),
        ("{\"redirectToCurrent\":false}", ""),
    ] {
        assert_eq!(
            link(attributes),
            format!(
                "<div class=\"logged-in wp-block-loginout\"><a href=\"http://s.test/wp-login.php?action=logout{back}&#038;_wpnonce=0123456789\">Log out</a></div>"
            )
        );
    }
}

/// A site read by a logged in user.
struct Reader;

impl Site for Reader {
    fn option(&self, _: &str) -> Option<Vec<u8>> {
        None
    }
    fn home_url(&self) -> Vec<u8> {
        b"http://s.test".to_vec()
    }
    fn post(&self, _: u64) -> Option<hyscribe_model::Post> {
        None
    }
    fn post_terms(&self, _: u64, _: &str) -> Vec<hyscribe_model::Term> {
        Vec::new()
    }
    fn post_meta(&self, _: u64, _: &str) -> Option<Vec<u8>> {
        None
    }
    fn query(&self, _: &hyscribe_model::PostQuery) -> Vec<hyscribe_model::Post> {
        Vec::new()
    }
    fn logged_in(&self, _: u64) -> Option<LoggedIn> {
        Some(LoggedIn {
            login: b"http://s.test/wp-login.php".to_vec(),
            logout_nonce: "0123456789".into(),
            ..LoggedIn::default()
        })
    }
}

/// The current URL takes the home URL's scheme and host, not the path of a
/// home in a folder, which the request URI already holds.
#[test]
fn current_url_uses_the_home_origin() {
    let theme = twentytwentyfive();
    let request = Request {
        uri: b"/blog/?p=1".to_vec(),
        ..Request::default()
    };
    for home in ["https://example.test/blog", "http://ab/blog", "example"] {
        let site = DefaultInstall {
            home: home.as_bytes().to_vec(),
        };
        let html = Renderer::new(&theme, &site, &request).render(b"<!-- wp:loginout /-->");
        let html = String::from_utf8(html).unwrap();
        let origin = home.trim_end_matches("/blog");
        let expected = format!(
            "redirect_to={}%2Fblog%2F%3Fp%3D1",
            origin.replace(':', "%3A").replace('/', "%2F")
        );
        assert!(html.contains(&expected), "{html}");
    }
}

/// Marks each part of the form and keeps the arguments it was handed.
struct Parts(Mutex<Vec<(String, Vec<Value>)>>);

impl Dispatch for Parts {
    fn attached(&self, hook: &str) -> bool {
        hook.starts_with("login_form_")
    }

    fn filter(&self, hook: &str, value: Value, args: &[Value]) -> Value {
        self.0.lock().unwrap().push((hook.into(), args.to_vec()));
        let mut text = value.to_php_string();
        text.extend(format!("<!--ext-{hook}-->").bytes());
        Value::String(text)
    }

    fn action(&self, _: &str, _: &[Value]) {}
}

/// The marks and the names of the inputs of `html`, in order.
fn parts(html: &str) -> Vec<String> {
    let mut found = Vec::new();
    for (at, _) in html.match_indices('<') {
        let rest = html.get(at..).unwrap();
        if rest.starts_with("<!--ext-") {
            found.push(rest.split_inclusive("-->").next().unwrap().to_string());
        } else if rest.starts_with("<form") {
            found.push("form".into());
        } else if rest.starts_with("</form>") {
            found.push("/form".into());
        } else if rest.starts_with("<input") {
            let tag = rest.split('>').next().unwrap();
            let name = tag.split_once(" name=\"").unwrap().1;
            found.push(format!("input:{}", name.split('"').next().unwrap()));
        }
    }
    found
}

/// The three filters of `wp_login_form()` print where PHP prints them,
/// with the arguments PHP hands them (`reference/form-checks/golden.sh`).
#[test]
fn the_login_form_s_parts_are_php_s() {
    let golden = include_str!("../../../tests/golden/login-form.tsv");
    let mut rows = golden.lines().map(|line| line.split_once('\t').unwrap());
    let (_, php_args) = rows.next().unwrap();
    let (_, php_form) = rows.next().unwrap();
    let php_form = String::from_utf8(unhex(php_form)).unwrap();
    let theme = twentytwentyfive();
    let site = DefaultInstall {
        home: b"http://127.0.0.1:8081".to_vec(),
    };
    let request = Request {
        uri: b"/x".to_vec(),
        ..Request::default()
    };
    let parts_seen = Arc::new(Parts(Mutex::new(Vec::new())));
    let dispatch: Arc<dyn Dispatch> = parts_seen.clone();
    let html = scoped(&dispatch, || {
        Renderer::new(&theme, &site, &request)
            .render(b"<!-- wp:loginout {\"displayLoginAsForm\":true} /-->")
    });
    let html = String::from_utf8(html).unwrap();
    assert_eq!(parts(&html), parts(&php_form), "{html}");
    let seen = parts_seen.0.lock().unwrap();
    let hooks: Vec<&str> = seen.iter().map(|(hook, _)| hook.as_str()).collect();
    assert_eq!(
        hooks,
        ["login_form_top", "login_form_middle", "login_form_bottom"]
    );
    for (hook, args) in seen.iter() {
        let json = String::from_utf8(json_encode(&args[0]).unwrap()).unwrap();
        assert_eq!(json, php_args, "{hook}");
    }
}
