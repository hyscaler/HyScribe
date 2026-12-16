// SPDX-License-Identifier: AGPL-3.0-or-later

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
