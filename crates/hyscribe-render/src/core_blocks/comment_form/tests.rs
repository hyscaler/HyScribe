// SPDX-License-Identifier: AGPL-3.0-or-later

use std::cell::Cell;

use super::*;
use crate::fixture::DefaultInstall;
use crate::site::{Request, Site};
use crate::theme::twentytwentyfive;

/// The default install with `comment_registration` and a user as given,
/// recording the post the form asked about.
struct Logins {
    base: DefaultInstall,
    registration: &'static [u8],
    user: Option<LoggedIn>,
    asked: Cell<Option<u64>>,
}

impl Site for Logins {
    fn option(&self, name: &str) -> Option<Vec<u8>> {
        match name {
            "comment_registration" => Some(self.registration.to_vec()),
            _ => self.base.option(name),
        }
    }

    fn home_url(&self) -> Vec<u8> {
        self.base.home_url()
    }

    fn post(&self, id: u64) -> Option<Post> {
        self.base.post(id)
    }

    fn post_terms(&self, post_id: u64, taxonomy: &str) -> Vec<hyscribe_model::Term> {
        self.base.post_terms(post_id, taxonomy)
    }

    fn post_meta(&self, post_id: u64, key: &str) -> Option<Vec<u8>> {
        self.base.post_meta(post_id, key)
    }

    fn query(&self, query: &hyscribe_model::PostQuery) -> Vec<Post> {
        self.base.query(query)
    }

    fn logged_in(&self, post_id: u64) -> Option<LoggedIn> {
        self.asked.set(Some(post_id));
        self.user.clone()
    }
}

/// The form of post 1's page, on `site`.
fn form(site: &Logins) -> String {
    let theme = twentytwentyfive();
    let request: Request = site.base.request("p=1");
    let context = Context {
        theme: &theme,
        site,
        request: &request,
        post_id: Some(1),
        query: None,
        comment: None,
        comment_depth: 0,
        comment_held: false,
        terms: Default::default(),
        loading: Default::default(),
    };
    let post = site.post(1).unwrap();
    String::from_utf8(open_comment_form(&context, &post, &BLOCK)).unwrap()
}

const HEAD: &str = "\t<div id=\"respond\" class=\"comment-respond\">\n\t\t<h3 id=\"reply-title\" class=\"comment-reply-title\">Leave a Reply <small><a rel=\"nofollow\" id=\"cancel-comment-reply-link\" href=\"#respond\" style=\"display:none;\">Cancel reply</a></small></h3>";

const SUBMIT: &str = "<p class=\"comment-form-comment\"><label for=\"comment\">Comment <span class=\"required\">*</span></label> <textarea id=\"comment\" name=\"comment\" cols=\"45\" rows=\"8\" maxlength=\"65525\" required></textarea></p><p class=\"form-submit wp-block-button\"><input name=\"submit\" type=\"submit\" id=\"submit\" class=\"wp-block-button__link wp-element-button\" value=\"Post Comment\" /> <input type='hidden' name='comment_post_ID' value='1' id='comment_post_ID' />\n<input type='hidden' name='comment_parent' id='comment_parent' value='0' />\n</p>";

/// A logged in user is greeted without a visitor's fields, registration or
/// not, with the unfiltered HTML nonce if allowed; a visitor must log in.
#[test]
fn a_logged_in_user_is_greeted() {
    let user = LoggedIn {
        name: b"Ann".to_vec(),
        profile: b"http://127.0.0.1:8081/hs-admin/profile".to_vec(),
        login: b"http://127.0.0.1:8081/hs-login".to_vec(),
        logout_nonce: "0123456789".into(),
        unfiltered_html: None,
    };
    let greeting = "<form action=\"http://default-install.test/wp-comments-post.php\" method=\"post\" id=\"commentform\" class=\"comment-form\"><p class=\"logged-in-as\">Logged in as Ann. <a href=\"http://127.0.0.1:8081/hs-admin/profile\">Edit your profile</a>. <a href=\"http://127.0.0.1:8081/hs-login?action=logout&amp;redirect_to=http%3A%2F%2F127.0.0.1%3A8081%2F%3Fp%3D1&amp;_wpnonce=0123456789\">Log out?</a> <span class=\"required-field-message\">Required fields are marked <span class=\"required\">*</span></span></p>";
    let end = "</form>\t</div><!-- #respond -->\n\t";
    for registration in [&b"0"[..], b"1"] {
        let site = Logins {
            base: DefaultInstall {
                home: b"http://127.0.0.1:8081".to_vec(),
            },
            registration,
            user: Some(user.clone()),
            asked: Cell::new(None),
        };
        assert_eq!(form(&site), format!("{HEAD}{greeting}{SUBMIT}{end}"));
        assert_eq!(site.asked.get(), Some(1));
    }
    let site = Logins {
        base: DefaultInstall {
            home: b"http://127.0.0.1:8081".to_vec(),
        },
        registration: b"1",
        user: Some(LoggedIn {
            unfiltered_html: Some("abcdef0123".into()),
            ..user
        }),
        asked: Cell::new(None),
    };
    let nonce = "<input type=\"hidden\" id=\"_wp_unfiltered_html_comment_disabled\" name=\"_wp_unfiltered_html_comment_disabled\" value=\"abcdef0123\" /><script>\n(function(){if(window===window.parent){document.getElementById('_wp_unfiltered_html_comment_disabled').name='_wp_unfiltered_html_comment';}})();\n//# sourceURL=wp_comment_form_unfiltered_html_nonce\n</script>\n";
    assert_eq!(form(&site), format!("{HEAD}{greeting}{SUBMIT}{nonce}{end}"));
    let visitor = Logins { user: None, ..site };
    let must = "<p class=\"must-log-in\">You must be <a href=\"http://default-install.test/wp-login.php?redirect_to=http%3A%2F%2F127.0.0.1%3A8081%2F%3Fp%3D1\">logged in</a> to post a comment.</p>\t</div><!-- #respond -->\n\t";
    assert_eq!(form(&visitor), format!("{HEAD}{must}"));
}
