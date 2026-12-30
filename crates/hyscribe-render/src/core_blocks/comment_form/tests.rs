// SPDX-License-Identifier: AGPL-3.0-or-later

use std::cell::Cell;
use std::sync::Arc;

use hyscribe_model::hooks::{Dispatch, scoped};
use hyscribe_phpser::Key;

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
    edit: Option<&'static [u8]>,
    classic: bool,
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

    fn edit_comment_link(&self, _: u64) -> Option<Vec<u8>> {
        self.edit.map(<[u8]>::to_vec)
    }

    fn block_theme(&self) -> bool {
        !self.classic
    }

    fn logged_in(&self, post_id: u64) -> Option<LoggedIn> {
        self.asked.set(Some(post_id));
        self.user.clone()
    }
}

/// The post comments form block's call on a block theme.
fn block() -> Look {
    Look {
        args: Vec::new(),
        block: Some((BUTTON, BLOCK_FIELD)),
    }
}

/// The form of post 1's page, on `site`.
fn form(site: &Logins) -> String {
    form_of(site, &block())
}

/// [`form`] called as `look` says.
fn form_of(site: &Logins, look: &Look) -> String {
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
        oembeds: Default::default(),
        alternation: Default::default(),
        passwords: Default::default(),
        cookie_checks: Default::default(),
    };
    let post = site.post(1).unwrap();
    String::from_utf8(open_comment_form(&context, Some(&post), look)).unwrap()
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
        ..LoggedIn::default()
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
            classic: false,
            edit: None,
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
        classic: false,
        edit: None,
    };
    let nonce = "<input type=\"hidden\" id=\"_wp_unfiltered_html_comment_disabled\" name=\"_wp_unfiltered_html_comment_disabled\" value=\"abcdef0123\" /><script>\n(function(){if(window===window.parent){document.getElementById('_wp_unfiltered_html_comment_disabled').name='_wp_unfiltered_html_comment';}})();\n//# sourceURL=wp_comment_form_unfiltered_html_nonce\n</script>\n";
    assert_eq!(form(&site), format!("{HEAD}{greeting}{SUBMIT}{nonce}{end}"));
    let visitor = Logins { user: None, ..site };
    let must = "<p class=\"must-log-in\">You must be <a href=\"http://default-install.test/wp-login.php?redirect_to=http%3A%2F%2F127.0.0.1%3A8081%2F%3Fp%3D1\">logged in</a> to post a comment.</p>\t</div><!-- #respond -->\n\t";
    assert_eq!(form(&visitor), format!("{HEAD}{must}"));
}

fn visitor_site() -> Logins {
    Logins {
        base: DefaultInstall {
            home: b"http://127.0.0.1:8081".to_vec(),
        },
        registration: b"0",
        user: None,
        asked: Cell::new(None),
        classic: false,
        edit: None,
    }
}

fn entry(name: &str, value: Value) -> (Key, Value) {
    (Key::String(name.into()), value)
}

fn text(value: &str) -> Value {
    Value::String(value.into())
}

/// Marks each action it prints, answers the array filters with arrays of its
/// own and marks the strings of the others, as an extension would.
struct Marks {
    defaults: Vec<(Key, Value)>,
}

impl Dispatch for Marks {
    fn attached(&self, _: &str) -> bool {
        true
    }

    fn filter(&self, hook: &str, value: Value, _: &[Value]) -> Value {
        match (hook, value) {
            ("comment_form_default_fields", Value::Array(mut fields)) => {
                fields.push(entry("ext", text("<p>Ext</p>")));
                Value::Array(fields)
            }
            ("comment_form_defaults", Value::Array(mut defaults)) => {
                defaults.extend(self.defaults.clone());
                Value::Array(defaults)
            }
            (_, Value::String(mut html)) => {
                html.extend(format!("<{hook}>").bytes());
                Value::String(html)
            }
            (_, value) => value,
        }
    }

    fn action(&self, _: &str, _: &[Value]) {}

    fn printing(
        &self,
        hook: &str,
        _: &[Value],
        core: &mut dyn FnMut(Option<i32>) -> Vec<u8>,
    ) -> Vec<u8> {
        let mut printed = format!("<{hook}>").into_bytes();
        printed.extend(core(None));
        printed
    }
}

fn marked(site: &Logins, defaults: Vec<(Key, Value)>) -> String {
    let dispatch: Arc<dyn Dispatch> = Arc::new(Marks { defaults });
    scoped(&dispatch, || form(site))
}

/// A visitor's form fires the hooks of `comment_form()` in PHP's order,
/// each filter on the value PHP gives it.
#[test]
fn the_hooks_fire_in_php_s_order() {
    let site = visitor_site();
    let (_, fired) = hyscribe_testkit::hooks::recorded(&[], || form(&site));
    let names: Vec<&str> = fired.iter().map(|(name, ..)| name.as_str()).collect();
    let fields: Vec<&str> = names
        .iter()
        .copied()
        .filter(|name| name.starts_with("comment_form_field_"))
        .collect();
    assert_eq!(fields[0], "comment_form_field_comment");
    assert!(fields.len() >= 4, "{fields:?}");
    let fixed: Vec<&str> = names
        .iter()
        .copied()
        .filter(|name| !name.starts_with("comment_form_field_"))
        .filter(|name| !name.starts_with("wp_theme_json_data_"))
        .collect();
    assert_eq!(
        fixed,
        [
            "comments_open",
            "comment_form_default_fields",
            "comment_form_defaults",
            "comment_form_before",
            "cancel_comment_reply_link",
            "comment_form_top",
            "comment_form_fields",
            "comment_form_before_fields",
            "comment_form_after_fields",
            "comment_form_submit_button",
            "comment_id_fields",
            "comment_form_submit_field",
            "comment_form",
            "comment_form_after",
        ]
    );
    let ids = fired.iter().find(|(name, ..)| name == "comment_id_fields");
    assert_eq!(ids.unwrap().2, [Value::Int(1), Value::Int(0)]);
    let top = fired.iter().find(|(name, ..)| name == "comment_form");
    assert_eq!(top.unwrap().2, [Value::Int(1)]);
}

/// The extension's actions print where PHP prints them, its fields join
/// the form, and its answers to the defaults set the form's arguments.
#[test]
fn extensions_change_the_form() {
    let site = visitor_site();
    let page = marked(&site, Vec::new());
    assert!(
        page.starts_with("<comment_form_before>\t<div id=\"respond\""),
        "{page}"
    );
    assert!(
        page.ends_with("</div><!-- #respond -->\n\t<comment_form_after>"),
        "{page}"
    );
    assert!(
        page.contains("<comment_form_top><p class=\"comment-notes\">"),
        "{page}"
    );
    assert!(page.contains("<comment_form_field_comment>"), "{page}");
    let before = "<comment_form_before_fields><p class=\"comment-form-author\">";
    assert!(page.contains(before), "{page}");
    assert!(
        page.contains("<p>Ext</p><comment_form_field_ext>\n<comment_form_after_fields>"),
        "{page}"
    );
    assert!(page.contains("<comment_form><"), "{page}");
    let args = vec![
        entry("class_container", text("wrap")),
        entry("title_reply", text("Say it")),
        entry("title_reply_before", text("<h4>")),
        entry("title_reply_after", text("</h4>")),
        entry("cancel_reply_before", text("(")),
        entry("cancel_reply_after", text(")")),
        entry("action", text("/post")),
        entry("novalidate", Value::Bool(true)),
        entry("id_form", text("f")),
        entry("class_form", text("cf")),
        entry("comment_notes_before", text("<p>No notes</p>")),
        entry("comment_notes_after", text("<p>After</p>")),
        entry("name_submit", text("n")),
        entry("id_submit", text("i")),
        entry("class_submit", text("c")),
        entry("label_submit", text("L")),
        entry("submit_button", text("<b %1$s %2$s %3$s %4$s>")),
        entry("submit_field", text("[%2$s|%1$s|%%]")),
    ];
    let page = marked(&site, args);
    assert!(
        page.contains("<div id=\"respond\" class=\"wrap\">"),
        "{page}"
    );
    assert!(page.contains("<h4>Say it(<a rel=\"nofollow\""), "{page}");
    assert!(
        page.contains("</a><cancel_comment_reply_link>)</h4>"),
        "{page}"
    );
    let open = "<form action=\"/post\" method=\"post\" id=\"f\" class=\"cf\" novalidate>";
    assert!(
        page.contains(&format!("{open}<comment_form_top><p>No notes</p>")),
        "{page}"
    );
    assert!(
        page.contains("</textarea></p><comment_form_field_comment><p>After</p>"),
        "{page}"
    );
    // `aria-describedby` names notes that are gone.
    assert!(!page.contains("aria-describedby"), "{page}");
    assert!(
        page.contains("<b n i c L><comment_form_submit_button>"),
        "{page}"
    );
    assert!(
        page.contains("[<input type='hidden' name='comment_post_ID'"),
        "{page}"
    );
    assert!(
        page.contains("|<b n i c L><comment_form_submit_button>|%]<comment_form_submit_field>"),
        "{page}"
    );
}

/// A form of a post that takes no comments prints what
/// `comment_form_comments_closed` prints, a missing post's too.
#[test]
fn a_closed_form_prints_its_action() {
    let site = visitor_site();
    let theme = twentytwentyfive();
    let request: Request = site.base.request("p=1");
    let context = Context {
        theme: &theme,
        site: &site,
        request: &request,
        post_id: Some(1),
        query: None,
        comment: None,
        comment_depth: 0,
        comment_held: false,
        terms: Default::default(),
        loading: Default::default(),
        oembeds: Default::default(),
        alternation: Default::default(),
        passwords: Default::default(),
        cookie_checks: Default::default(),
    };
    let dispatch: Arc<dyn Dispatch> = Arc::new(Marks {
        defaults: Vec::new(),
    });
    let printed = scoped(&dispatch, || open_comment_form(&context, None, &block()));
    assert_eq!(printed, b"<comment_form_comments_closed>");
    assert!(open_comment_form(&context, None, &block()).is_empty());
}

/// A format that names a value too often is left as it was given, and a form
/// that names the block's class too often keeps it.
#[test]
fn a_form_names_its_values_within_a_bound() {
    let value = "x".repeat(1 << 20);
    assert_eq!(sprintf(&"%1$s".repeat(8), &[&value]).len(), 8 << 20);
    let over = "%1$s".repeat(9);
    assert!(sprintf(&over, &[&value]) == over);
    let long = "x".repeat(9 << 20);
    assert_eq!(sprintf("%s", &[&long]).len(), 9 << 20);
    assert_eq!(sprintf("%1$s and %1$s", &[&long]), "%1$s and %1$s");
}

/// `sprintf()` of the arguments `comment_form()` formats.
#[test]
fn sprintf_formats_as_php_does() {
    assert_eq!(sprintf("%s-%s", &["a", "b"]), "a-b");
    assert_eq!(sprintf("%2$s-%1$s-%%", &["a", "b"]), "b-a-%");
    assert_eq!(sprintf("%s %d 100%", &["a"]), "a %d 100%");
    assert_eq!(sprintf("%3$s|%s", &["a"]), "|a");
}

/// The Edit link of a comment's block: for who may edit it, with the
/// block's alignment and target, filtered by `get_edit_comment_link`.
#[test]
fn the_edit_link_is_for_those_who_may_edit() {
    let mut site = visitor_site();
    let theme = twentytwentyfive();
    let request: Request = site.base.request("p=1");
    let render = |site: &Logins, comment: Option<Comment>, markup: &[u8]| {
        let context = Context {
            theme: &theme,
            site,
            request: &request,
            post_id: Some(1),
            query: None,
            comment,
            comment_depth: 0,
            comment_held: false,
            terms: Default::default(),
            loading: Default::default(),
            oembeds: Default::default(),
            alternation: Default::default(),
            passwords: Default::default(),
            cookie_checks: Default::default(),
        };
        let blocks = crate::blocks::parse_blocks(markup);
        let name = "core/comment-edit-link";
        let parsed = blocks[0].attrs.clone().unwrap_or_default();
        let block = super::super::Block {
            name,
            parsed: &parsed,
            attributes: super::super::merged(super::super::prepared(name, &parsed), &[]),
            content: b"",
        };
        String::from_utf8(super::super::comment_edit_link(&context, &block)).unwrap()
    };
    let comment = Comment {
        id: 7,
        ..Comment::default()
    };
    let plain = b"<!-- wp:comment-edit-link /-->";
    assert_eq!(render(&site, Some(comment.clone()), plain), "");
    site.edit = Some(b"http://x.test/hs-admin/comment?action=editcomment&amp;c=7");
    assert_eq!(render(&site, None, plain), "");
    let link = "<a href=\"http://x.test/hs-admin/comment?action=editcomment&#038;c=7\" target=\"_self\">Edit</a>";
    let linked = render(&site, Some(comment.clone()), plain);
    assert_eq!(
        linked,
        format!("<div class=\"wp-block-comment-edit-link\">{link}</div>")
    );
    let markup =
        b"<!-- wp:comment-edit-link {\"linkTarget\":\"_blank\",\"textAlign\":\"right\"} /-->";
    let aligned = render(&site, Some(comment), markup);
    assert!(aligned.contains("has-text-align-right"), "{aligned}");
    assert!(
        aligned.contains("\" target=\"_blank\">Edit</a>"),
        "{aligned}"
    );
}

/// `edit_comment_link()`: the link in its `before` and `after`, for who may
/// edit the comment, none otherwise.
#[test]
fn the_edit_comment_link_is_wrapped_for_those_who_may_edit() {
    let mut site = visitor_site();
    let theme = twentytwentyfive();
    let request: Request = site.base.request("p=1");
    let comment = Comment {
        id: 7,
        ..Comment::default()
    };
    let wrap = ("Edit", " <span class=\"edit-link\">", "</span>");
    let link = |site: &Logins| {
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
            oembeds: Default::default(),
            alternation: Default::default(),
            passwords: Default::default(),
            cookie_checks: Default::default(),
        };
        super::super::edit_comment_link(&context, &comment, wrap)
    };
    assert!(link(&site).is_empty());
    site.edit = Some(b"http://x.test/hs-admin/comment?action=editcomment&amp;c=7");
    assert_eq!(
        String::from_utf8(link(&site)).unwrap(),
        " <span class=\"edit-link\"><a class=\"comment-edit-link\" href=\"http://x.test/hs-admin/comment?action=editcomment&#038;c=7\">Edit</a></span>"
    );
}

/// Answers each filter of `answers` with its value, passing the rest on.
struct Answers(Vec<(&'static str, Value)>);

impl Dispatch for Answers {
    fn attached(&self, _: &str) -> bool {
        true
    }

    fn filter(&self, hook: &str, value: Value, _: &[Value]) -> Value {
        match self.0.iter().find(|(name, _)| *name == hook) {
            Some((_, answer)) => answer.clone(),
            None => value,
        }
    }

    fn action(&self, _: &str, _: &[Value]) {}
}

/// A filter that answers what is no array leaves the form without its
/// fields, as PHP's `foreach` over it does; a form with no email field and
/// no notes needs no `aria-describedby` removed, and an empty cancel link
/// text is WordPress's own.
#[test]
fn filters_that_answer_oddly_leave_the_form_standing() {
    let site = visitor_site();
    let run = |answers: Vec<(&'static str, Value)>| {
        let dispatch: Arc<dyn Dispatch> = Arc::new(Answers(answers));
        scoped(&dispatch, || form(&site))
    };
    let page = run(vec![
        ("comment_form_default_fields", Value::Null),
        ("comment_form_fields", Value::Null),
    ]);
    assert!(page.contains("<form "), "{page}");
    assert!(!page.contains("comment-form-author"), "{page}");
    let bare = vec![
        ("comment_form_default_fields", Value::Array(Vec::new())),
        (
            "comment_form_defaults",
            Value::Array(vec![
                entry("comment_notes_before", text("")),
                entry("cancel_reply_link", text("")),
            ]),
        ),
    ];
    let page = run(bare);
    assert!(page.contains("Click here to cancel reply."), "{page}");
    assert!(!page.contains("comment-form-email"), "{page}");
}

/// An answer to `comment_form_defaults` may bring an argument the defaults
/// lack, or no array at all; and a `fields` argument that names the comment
/// field does not add it twice.
#[test]
fn defaults_filters_and_fields_arguments_that_stray() {
    let site = visitor_site();
    let run = |answer: Value| {
        let dispatch: Arc<dyn Dispatch> =
            Arc::new(Answers(vec![("comment_form_defaults", answer)]));
        scoped(&dispatch, || form(&site))
    };
    let page = run(Value::Array(vec![entry("an_extra_argument", text("x"))]));
    assert!(page.contains("<form "), "{page}");
    let page = run(Value::Null);
    assert!(page.contains("<form "), "{page}");
    let fields = Value::Array(vec![entry("comment", text("<p>mine</p>"))]);
    let page = marked(&site, vec![entry("fields", fields)]);
    assert_eq!(page.matches("name=\"comment\"").count(), 1, "{page}");
}

/// A percent sign, digits and no `s` or `%` after them stays as written.
#[test]
fn sprintf_keeps_what_it_does_not_format() {
    assert_eq!(sprintf("%5s", &["a"]), "%5s");
    assert_eq!(sprintf("%5%%", &["a"]), "%5%");
}

/// A logged in user gets the fields an extension adds, not the visitor's.
#[test]
fn a_logged_in_user_gets_only_the_extension_s_fields() {
    let site = Logins {
        user: Some(LoggedIn {
            name: b"Ann".to_vec(),
            profile: b"http://127.0.0.1:8081/hs-admin/profile".to_vec(),
            login: b"http://127.0.0.1:8081/hs-login".to_vec(),
            logout_nonce: "0123456789".into(),
            unfiltered_html: None,
            ..LoggedIn::default()
        }),
        ..visitor_site()
    };
    let page = marked(&site, Vec::new());
    assert!(page.contains("<p>Ext</p>"), "{page}");
    assert!(!page.contains("comment-form-author"), "{page}");
}

/// The consent to cookies joins the fields a theme gives, unless they hold
/// one of their own.
#[test]
fn a_theme_s_own_consent_field_is_kept() {
    let site = visitor_site();
    let of = |name: &str| {
        let fields = Value::Array(vec![entry(name, text("<p>mine</p>"))]);
        let look = Look {
            args: vec![("fields".into(), fields)],
            block: None,
        };
        form_of(&site, &look)
    };
    let consent = "wp-comment-cookies-consent";
    let own = of("cookies");
    assert!(
        own.contains("<p>mine</p>") && !own.contains(consent),
        "{own}"
    );
    let other = of("extra");
    assert!(
        other.contains("<p>mine</p>") && other.contains(consent),
        "{other}"
    );
}

/// The button block's classes are a block theme's alone: under a classic
/// theme the post comments form block and the legacy comments block keep the
/// submit button `comment_form()` has by default.
#[test]
fn a_classic_theme_keeps_the_submit_button_of_comment_form() {
    let theme = twentytwentyfive();
    let own = "<p class=\"form-submit\"><input name=\"submit\" type=\"submit\" id=\"submit\" class=\"submit\" value=\"Post Comment\" />";
    for classic in [true, false] {
        let site = Logins {
            classic,
            ..visitor_site()
        };
        let request: Request = site.base.request("p=1");
        let context = Context {
            theme: &theme,
            site: &site,
            request: &request,
            post_id: Some(1),
            query: None,
            comment: None,
            comment_depth: 0,
            comment_held: false,
            terms: Default::default(),
            loading: Default::default(),
            oembeds: Default::default(),
            alternation: Default::default(),
            passwords: Default::default(),
            cookie_checks: Default::default(),
        };
        let name = "core/post-comments-form";
        let block = super::super::Block {
            name,
            parsed: &[],
            attributes: super::super::merged(super::super::prepared(name, &[]), &[]),
            content: b"",
        };
        let post = site.post(1).unwrap();
        let printed = [
            post_comments_form(&context, &block),
            legacy_comment_form(&context, &post),
        ];
        for page in printed {
            let page = String::from_utf8(page).unwrap();
            assert_eq!(page.contains(own), classic, "{page}");
            assert_eq!(page.contains("wp-block-button"), !classic, "{page}");
        }
    }
}
