// SPDX-License-Identifier: AGPL-3.0-or-later

//! The tags' own logic; `hyscribe-http`'s tests check every tag against
//! PHP's answers on the default install's pages (`reference/theme-tags`).

use std::collections::HashMap;

use hyscribe_model::{Post, PostQuery, Term};
use hyscribe_phpser::{Key, parse_str};

use super::*;
use crate::site::PostTypeObject;
use crate::template::Renderer;

/// Options, the template of post 2 and an edit link for every post.
#[derive(Default)]
struct Fixture {
    options: HashMap<&'static str, &'static [u8]>,
    template: Option<&'static [u8]>,
    edit: Option<&'static [u8]>,
    /// What `get_page_by_path()` finds: path, post type and ID.
    paths: &'static [(&'static str, &'static str, u64)],
    /// The logged in viewer.
    user: Option<crate::site::LoggedIn>,
    /// What the blocks asked the extensions to enqueue: styles, scripts and
    /// modules, a call each.
    enqueued: std::sync::Mutex<Vec<[Vec<String>; 3]>>,
    /// Whether published posts have more than one author.
    multi: bool,
    /// The term queries asked of the site, in order.
    asked: std::sync::Mutex<Vec<hyscribe_model::TermQuery>>,
    /// The term of a tag whose description a tag asks for: its ID and text.
    tag: Option<(u64, &'static [u8])>,
}

impl Site for Fixture {
    fn enqueue_extension_assets(&self, styles: &[String], scripts: &[String], modules: &[String]) {
        let call = [styles.to_vec(), scripts.to_vec(), modules.to_vec()];
        self.enqueued.lock().unwrap().push(call);
    }

    fn multi_author(&self) -> bool {
        self.multi
    }

    fn term_query(&self, query: &hyscribe_model::TermQuery) -> Vec<Term> {
        self.asked.lock().unwrap().push(query.clone());
        Vec::new()
    }

    fn term(&self, id: u64, taxonomy: &str) -> Option<Term> {
        let (own, text) = self.tag.filter(|(own, _)| *own == id)?;
        (taxonomy == "post_tag").then(|| Term {
            id: own,
            description: text.to_vec(),
            ..Term::default()
        })
    }

    fn option(&self, name: &str) -> Option<Vec<u8>> {
        self.options.get(name).map(|value| value.to_vec())
    }

    fn home_url(&self) -> Vec<u8> {
        Vec::new()
    }

    fn post(&self, _: u64) -> Option<Post> {
        None
    }

    fn post_terms(&self, _: u64, _: &str) -> Vec<Term> {
        Vec::new()
    }

    fn post_meta(&self, post: u64, key: &str) -> Option<Vec<u8>> {
        let template = (post == 2 && key == "_wp_page_template").then_some(self.template);
        template.flatten().map(<[u8]>::to_vec)
    }

    fn page_id_by_path(&self, path: &str, post_type: &str) -> Option<u64> {
        let mut paths = self.paths.iter();
        let found = paths.find(|(own, kind, _)| *own == path && *kind == post_type);
        found.map(|(_, _, id)| *id)
    }

    fn query(&self, _: &PostQuery) -> Vec<Post> {
        Vec::new()
    }

    fn edit_post_link(&self, _: u64) -> Option<Vec<u8>> {
        self.edit.map(<[u8]>::to_vec)
    }

    fn logged_in(&self, _: u64) -> Option<crate::site::LoggedIn> {
        self.user.clone()
    }

    fn toolbar(&self, _: &Request, theme: &ClassicBar) -> String {
        format!("{theme:?}")
    }
}

fn post(id: u64, post_type: &str) -> Post {
    Post {
        id,
        post_type: post_type.into(),
        ..Post::default()
    }
}

fn text(s: &str) -> Value {
    Value::String(s.as_bytes().to_vec())
}

fn classic() -> Classic {
    Classic::new(("t", "t"))
}

/// The main loop goes through the posts once, then rewinds and ends.
#[test]
fn the_loop_goes_through_the_main_query() {
    let request = Request {
        posts: vec![post(1, "post"), post(2, "post")],
        ..Request::default()
    };
    let mut page = classic();
    let mut seen = Vec::new();
    while page.have_posts(&request) {
        page.the_post();
        seen.push((page.current, page.in_the_loop()));
    }
    assert_eq!(seen, [(Some(0), true), (Some(1), true)]);
    assert_eq!((page.current, page.in_the_loop()), (None, false));
    page.the_post();
    page.rewind_posts();
    assert_eq!(page.current, None);
    assert!(!page.have_posts(&Request::default()));
}

/// The date archive each query var makes, as `parse_query()` decides.
#[test]
fn date_archives_follow_the_query_vars() {
    let of = |vars: &str| {
        let request = Request {
            date: true,
            vars: parse_str(vars.as_bytes()),
            ..Request::default()
        };
        let dates = Dates::of(&request);
        [dates.year, dates.month, dates.day, dates.time]
    };
    let none = [false; 4];
    assert_eq!(of("m=2026"), [true, false, false, false]);
    assert_eq!(of("m=2026-1"), [true, false, false, false]);
    assert_eq!(of("m=202610"), [false, true, false, false]);
    assert_eq!(of("m=2026102"), [false, true, false, false]);
    assert_eq!(of("m=20261027"), [false, false, true, false]);
    assert_eq!(of("m=202610271"), [false, false, true, false]);
    assert_eq!(of("m=2026102710"), [false, false, false, true]);
    assert_eq!(of("hour=1"), [false, false, false, true]);
    assert_eq!(of("minute=1&day=2"), [false, false, false, true]);
    assert_eq!(of("second=1"), [false, false, false, true]);
    assert_eq!(
        of("day=2&monthnum=10&year=2026"),
        [false, false, true, false]
    );
    assert_eq!(of("monthnum=10&year=2026"), [false, true, false, false]);
    assert_eq!(of("year=2026"), [true, false, false, false]);
    assert_eq!(of("w=3"), none);
    let undated = Request {
        vars: parse_str(b"m=2026"),
        ..Request::default()
    };
    let dates = Dates::of(&undated);
    assert_eq!([dates.year, dates.month, dates.day, dates.time], none);
}

/// `is_singular()`, `is_page_template()` and `is_privacy_policy()` with
/// their arguments.
#[test]
fn conditionals_take_their_arguments() {
    let mut site = Fixture::default();
    site.options.insert("wp_page_for_privacy_policy", b"2");
    let page = Request {
        posts: vec![post(2, "page")],
        singular: true,
        queried_object_id: 2,
        ..Request::default()
    };
    let is = |site: &Fixture, request: &Request, name: &str, args: &[Value]| {
        conditional(site, request, name, args).unwrap()
    };
    let list = |names: &[&str]| {
        let items = names.iter().enumerate();
        Value::Array(
            items
                .map(|(at, name)| (Key::Int(at as i64), text(name)))
                .collect(),
        )
    };
    assert!(is(&site, &page, "is_singular", &[]));
    assert!(is(&site, &page, "is_singular", &[text("")]));
    assert!(is(&site, &page, "is_singular", &[list(&[])]));
    assert!(is(&site, &page, "is_singular", &[list(&["post", "page"])]));
    assert!(!is(&site, &page, "is_singular", &[list(&["post"])]));
    assert!(!is(&site, &page, "is_singular", &[text("post")]));
    // A singular query that found no post (a feed of a missing one) is
    // singular, for no post type.
    let missing = Request {
        singular: true,
        ..Request::default()
    };
    assert!(is(&site, &missing, "is_singular", &[]));
    assert!(is(&site, &missing, "is_singular", &[text("")]));
    assert!(is(&site, &missing, "is_singular", &[list(&[])]));
    assert!(!is(&site, &missing, "is_singular", &[list(&["post"])]));
    assert!(!is(&site, &Request::default(), "is_singular", &[]));
    let front = Request {
        front_page: true,
        ..Request::default()
    };
    assert!(is(&site, &front, "is_front_page", &[]));
    assert!(!is(&site, &page, "is_front_page", &[]));
    assert!(is(&site, &page, "is_privacy_policy", &[]));
    assert!(!is(&site, &Request::default(), "is_privacy_policy", &[]));
    assert!(!is(&Fixture::default(), &page, "is_privacy_policy", &[]));
    assert!(!is(&site, &page, "is_page_template", &[]));
    assert!(is(&site, &page, "is_page_template", &[text("default")]));
    assert!(is(
        &site,
        &page,
        "is_page_template",
        &[list(&["wide.php", "default"])]
    ));
    assert!(!is(&site, &page, "is_page_template", &[text("wide.php")]));
    site.template = Some(b"wide.php");
    assert!(is(&site, &page, "is_page_template", &[]));
    assert!(is(&site, &page, "is_page_template", &[text("")]));
    assert!(is(&site, &page, "is_page_template", &[text("wide.php")]));
    assert!(is(
        &site,
        &page,
        "is_page_template",
        &[list(&["x", "wide.php"])]
    ));
    assert!(!is(&site, &page, "is_page_template", &[list(&["default"])]));
    assert!(!is(&site, &page, "is_page_template", &[text("default")]));
    assert!(!is(&site, &Request::default(), "is_page_template", &[]));
    assert_eq!(conditional(&site, &page, "is_none", &[]), Err(Unserved));
}

/// What the conditional tag `name` answers over `site` and `request`.
fn conditional(
    site: &Fixture,
    request: &Request,
    name: &str,
    args: &[Value],
) -> Result<bool, Unserved> {
    let theme = crate::theme::load("twentytwentyfive", None);
    let scope = Scope {
        theme: &theme,
        site,
        request,
        supports: &|_| false,
        menus: &[],
        sidebars: &[],
        theme_json: true,
        has_template: &|_| true,
        custom_background: &|| Ok(false),
        header: &|| None,
        mods: &|_, default| Ok(default),
    };
    classic().is(&scope, name, args)
}

/// `language_attributes()` for each document type and `html_type`.
#[test]
fn language_attributes_follow_the_document_type() {
    let attributes = |html_type: Option<&'static [u8]>, doctype: Option<&str>| {
        let mut site = Fixture::default();
        if let Some(html_type) = html_type {
            site.options.insert("html_type", html_type);
        }
        let args: Vec<Value> = doctype.map(text).into_iter().collect();
        let (theme, request) = (
            crate::theme::load("twentytwentyfive", None),
            Request::default(),
        );
        let scope = Scope {
            theme: &theme,
            site: &site,
            request: &request,
            supports: &|_| false,
            menus: &[],
            sidebars: &[],
            theme_json: true,
            has_template: &|_| true,
            custom_background: &|| Ok(false),
            header: &|| None,
            mods: &|_, default| Ok(default),
        };
        let printed = classic().print(&scope, ("language_attributes", &args));
        String::from_utf8(printed.unwrap()).unwrap()
    };
    let xhtml: &[u8] = b"application/xhtml+xml";
    assert_eq!(attributes(Some(b"text/html"), None), "lang=\"en-US\"");
    assert_eq!(
        attributes(Some(b"text/html"), Some("xhtml")),
        "lang=\"en-US\" xml:lang=\"en-US\""
    );
    assert_eq!(attributes(Some(b"text/html"), Some("x")), "lang=\"en-US\"");
    assert_eq!(attributes(None, Some("x")), "");
    assert_eq!(attributes(Some(b"0"), Some("html")), "lang=\"en-US\"");
    assert_eq!(
        attributes(Some(xhtml), None),
        "lang=\"en-US\" xml:lang=\"en-US\""
    );
    assert_eq!(attributes(Some(xhtml), Some("x")), "xml:lang=\"en-US\"");
}

/// `body_class( $css_class )`, a menu falling back and the tags not served
/// answer so.
#[test]
fn unported_arguments_are_unserved() {
    let site = Fixture::default();
    let request = Request::default();
    let theme = crate::theme::load("twentytwentyfive", None);
    let scope = Scope {
        theme: &theme,
        site: &site,
        request: &request,
        supports: &|feature| feature == "responsive-embeds",
        menus: &[],
        sidebars: &[],
        theme_json: true,
        has_template: &|_| true,
        custom_background: &|| Ok(false),
        header: &|| None,
        mods: &|_, default| Ok(default),
    };
    let mut page = classic();
    let print = |page: &mut Classic, name: &str, args: &[Value]| page.print(&scope, (name, args));
    assert_eq!(print(&mut page, "body_class", &[text("x")]), Err(Unserved));
    assert_eq!(print(&mut page, "the_title", &[]), Err(Unserved));
    let classes = print(&mut page, "body_class", &[text("")]).unwrap();
    assert_eq!(classes, b"class=\"wp-embed-responsive wp-theme-t\"");
    assert_eq!(page.get(&scope, "the_title", &[]), Err(Unserved));
    // No menu falls back to `wp_page_menu()`, here of no pages.
    assert_eq!(
        page.get(&scope, "wp_nav_menu", &[]),
        Ok(text("<div class=\"menu\"></div>\n"))
    );
}

/// `body_class()` adds `custom-background` after the toolbar's classes
/// when the theme's background differs from its default; without the mods
/// to tell, it is not served. `get_custom_logo()` answers the logo's
/// markup, none without a logo.
#[test]
fn a_changed_background_is_a_body_class() {
    let site = Fixture::default();
    let request = Request::default();
    let theme = crate::theme::load("twentytwentyfive", None);
    let classes = |background: &dyn Fn() -> Result<bool, Unserved>| {
        let scope = Scope {
            theme: &theme,
            site: &site,
            request: &request,
            supports: &|_| true,
            menus: &[],
            sidebars: &[],
            theme_json: true,
            has_template: &|_| true,
            custom_background: background,
            header: &|| None,
            mods: &|_, default| Ok(default),
        };
        let mut page = classic();
        let printed = page.print(&scope, ("body_class", &[]));
        let logo = page.get(&scope, "get_custom_logo", &[]);
        let spare = page.get(&scope, "get_custom_logo", &[text("1")]);
        (printed, logo, spare)
    };
    let (printed, logo, spare) = classes(&|| Ok(true));
    let printed = String::from_utf8(printed.unwrap()).unwrap();
    assert!(printed.contains("custom-background wp-embed-responsive"));
    assert_eq!(logo, Ok(Value::String(Vec::new())));
    assert_eq!(spare, Err(Unserved));
    let (printed, ..) = classes(&|| Ok(false));
    let printed = String::from_utf8(printed.unwrap()).unwrap();
    assert!(!printed.contains("custom-background"));
    assert_eq!(classes(&|| Err(Unserved)).0, Err(Unserved));
}

/// The values an extension's `context` reads beside the theme's tags
/// (SDK 0.6): the queried object's fields, the request URI, the REST URL
/// and the locale; a conditional tag naming a post, term or taxonomy and a
/// 404's page number are not taken as a page's.
#[test]
fn the_page_context_answers_its_values() {
    let theme = crate::theme::load("twentytwentyfive", None);
    let get = |site: &Fixture, request: &Request, name: &str, args: &[Value]| {
        let scope = Scope {
            theme: &theme,
            site,
            request,
            supports: &|_| false,
            menus: &[],
            sidebars: &[],
            theme_json: true,
            has_template: &|_| true,
            custom_background: &|| Ok(false),
            header: &|| None,
            mods: &|_, default| Ok(default),
        };
        classic().get(&scope, name, args)
    };
    let site = Fixture::default();
    let fields = |fields: &[(&str, Value)]| {
        let fields = fields
            .iter()
            .map(|(key, value)| (Key::String(key.as_bytes().to_vec()), value.clone()));
        Ok(Value::Array(fields.collect()))
    };
    let queried = |request: &Request| get(&site, request, "get_queried_object", &[]);
    let single = Request {
        singular: true,
        posts: vec![post(4, "page")],
        ..Request::default()
    };
    let page = [("ID", Value::Int(4)), ("post_type", text("page"))];
    assert_eq!(queried(&single), fields(&page));
    let listed = Request {
        posts: vec![post(4, "page")],
        ..Request::default()
    };
    assert_eq!(queried(&listed), Ok(Value::Null));
    let term = Term {
        id: 3,
        ..Term::default()
    };
    let archive = |archive| Request {
        archive: Some(archive),
        posts: vec![post(4, "post")],
        ..Request::default()
    };
    let tagged = archive(Archive::Term(Taxonomy::Tag, Some(term)));
    let tag = [("term_id", Value::Int(3)), ("taxonomy", text("post_tag"))];
    assert_eq!(queried(&tagged), fields(&tag));
    assert_eq!(
        queried(&archive(Archive::Term(Taxonomy::Tag, None))),
        Ok(Value::Null)
    );
    let user = hyscribe_model::User {
        id: 5,
        ..hyscribe_model::User::default()
    };
    let author = archive(Archive::Author(5, Some(user)));
    assert_eq!(queried(&author), fields(&[("ID", Value::Int(5))]));
    assert_eq!(queried(&archive(Archive::Author(5, None))), Ok(Value::Null));
    let posts_page = Request {
        home: true,
        queried_object_id: 9,
        ..Request::default()
    };
    assert_eq!(queried(&posts_page), Err(Unserved));
    let home = Request {
        home: true,
        ..Request::default()
    };
    assert_eq!(queried(&home), Ok(Value::Null));
    assert_eq!(
        get(&site, &home, "get_queried_object", &[Value::Null]),
        Err(Unserved)
    );
    let asked = Request {
        uri: b"/?p=1".to_vec(),
        ..Request::default()
    };
    assert_eq!(get(&site, &asked, "REQUEST_URI", &[]), Ok(text("/?p=1")));
    let rest = |site: &Fixture, args: &[Value]| get(site, &home, "get_rest_url", args);
    let plain = |route: &str| Ok(text(&format!("/index.php?rest_route={route}")));
    assert_eq!(rest(&site, &[]), plain("/"));
    assert_eq!(rest(&site, &[Value::Null]), plain("/"));
    assert_eq!(
        rest(&site, &[Value::Null, text("//wp/v2")]),
        plain("/wp/v2")
    );
    assert_eq!(rest(&site, &[Value::Null, text("wp/")]), plain("/wp/"));
    assert_eq!(rest(&site, &[Value::Int(1)]), Err(Unserved));
    let mut pretty = Fixture::default();
    pretty
        .options
        .insert("permalink_structure", b"/%postname%/");
    assert_eq!(
        rest(&pretty, &[Value::Null, text("wp/v2")]),
        Ok(text("/wp-json/wp/v2"))
    );
    let locale = |site: &Fixture| get(site, &home, "get_locale", &[]);
    assert_eq!(locale(&site), Ok(text("en_US")));
    let mut english = Fixture::default();
    english.options.insert("WPLANG", b"");
    assert_eq!(locale(&english), Ok(text("en_US")));
    let mut french = Fixture::default();
    french.options.insert("WPLANG", b"fr_FR");
    assert_eq!(locale(&french), Err(Unserved));
    assert_eq!(
        get(&site, &home, "get_locale", &[Value::Null]),
        Err(Unserved)
    );
    let is =
        |request: &Request, name: &str, args: &[Value]| conditional(&site, request, name, args);
    for name in ["is_single", "is_page", "is_category", "is_tag"] {
        assert_eq!(
            is(&single, name, &[text("")]),
            Ok(name == "is_page"),
            "{name}"
        );
    }
    assert_eq!(is(&single, "is_page", &[text("a/b")]), Ok(false));
    assert_eq!(is(&single, "is_singular", &[text("page")]), Ok(true));
    // Away from a term archive, `is_tax()` of any taxonomy is false.
    assert_eq!(is(&single, "is_tax", &[text("about")]), Ok(false));
    let paged = |not_found| Request {
        paged: 2,
        not_found,
        ..Request::default()
    };
    assert_eq!(is(&paged(false), "is_paged", &[]), Ok(true));
    assert_eq!(is(&paged(true), "is_paged", &[]), Ok(false));
    assert_eq!(is(&paged(true), "is_404", &[]), Ok(true));
    assert_eq!(is(&paged(false), "is_404", &[]), Ok(false));
}

/// A post in no category lists `Uncategorized`, as `get_the_category_list()`
/// does.
#[test]
fn a_post_without_categories_is_uncategorized() {
    let site = Fixture::default();
    let request = Request {
        posts: vec![post(1, "post")],
        ..Request::default()
    };
    let theme = crate::theme::load("twentytwentyfive", None);
    let scope = Scope {
        theme: &theme,
        site: &site,
        request: &request,
        supports: &|_| false,
        menus: &[],
        sidebars: &[],
        theme_json: true,
        has_template: &|_| true,
        custom_background: &|| Ok(false),
        header: &|| None,
        mods: &|_, default| Ok(default),
    };
    let mut page = classic();
    page.the_post();
    let list = page.get(&scope, "get_the_category_list", &[text(", ")]);
    assert_eq!(list, Ok(text("Uncategorized")));
}

/// `tag` over one page of `posts` shown on its own, the theme's
/// `searchform.php` and `comments.php` found when `files`.
fn on_page<R>(
    site: &Fixture,
    posts: Vec<Post>,
    (supports, files): (&dyn Fn(&str) -> bool, bool),
    tag: impl FnOnce(&mut Classic, &Scope<'_>) -> R,
) -> R {
    let request = Request {
        posts,
        singular: true,
        ..Request::default()
    };
    let theme = crate::theme::load("twentytwentyfive", None);
    let scope = Scope {
        theme: &theme,
        site,
        request: &request,
        supports,
        menus: &[],
        sidebars: &[],
        theme_json: false,
        has_template: &|_| files,
        custom_background: &|| Ok(false),
        header: &|| None,
        mods: &|_, default| Ok(default),
    };
    let mut page = classic();
    page.the_post();
    tag(&mut page, &scope)
}

/// `get_search_form()` with the `$echo` of before 5.2 and odd filter
/// answers; with the theme's `searchform.php`, only `get` answers.
#[test]
fn the_search_form_takes_its_arguments_as_php() {
    let site = Fixture::default();
    let html5 = |feature: &str| feature == "html5/search-form";
    let form = |given: Vec<Value>, files| {
        on_page(&site, Vec::new(), (&html5, files), |page, scope| {
            (
                page.print(scope, ("get_search_form", &given)),
                page.get(scope, "get_search_form", &given),
            )
        })
    };
    let (printed, got) = form(vec![Value::Bool(false)], false);
    assert_eq!(printed, Ok(Vec::new()));
    let got = got.unwrap().to_php_string();
    assert!(got.starts_with(b"<form role=\"search\" method=\"get\" class=\"search-form\""));
    let key = |name: &str| Key::String(name.as_bytes().to_vec());
    let listed = Value::Array(vec![
        (Key::Int(4), text("x")),
        (key("class"), text("z")),
        (Key::Int(9), text("y")),
    ]);
    let (printed, got) = form(vec![listed], true);
    assert_eq!(printed, Err(Unserved));
    let args = |entries: &[(Key, Value)]| Value::Array(entries.to_vec());
    let expected = args(&[
        (key("echo"), Value::Bool(true)),
        (key("aria_label"), text("")),
        (Key::Int(0), text("x")),
        (key("class"), text("z")),
        (Key::Int(1), text("y")),
    ]);
    assert_eq!(got, Ok(expected));
    let filtered = |answers: &[(&str, Value)]| {
        hyscribe_testkit::hooks::recorded(answers, || form(vec![Value::Int(1)], false)).0
    };
    let (printed, _) = filtered(&[("search_form_args", text("x"))]);
    assert_eq!(printed, Err(Unserved));
    let (printed, _) = filtered(&[("get_search_form", Value::Null)]);
    assert!(printed.unwrap().ends_with(b"</form>"));
    let (printed, _) = filtered(&[("get_search_form", Value::Int(7))]);
    assert_eq!(printed, Ok(b"7".to_vec()));
    let xhtml = on_page(&site, Vec::new(), (&|_| false, false), |page, scope| {
        page.print(scope, ("get_search_form", &[]))
    });
    let start = b"<form role=\"search\" method=\"get\" id=\"searchform\" class=\"searchform\"";
    assert!(xhtml.unwrap().starts_with(start));
}

/// `edit_post_link()` for a user who may edit the post: its arguments
/// taken as PHP takes them, another post or post type not ported.
#[test]
fn edit_links_take_their_arguments() {
    let site = Fixture {
        edit: Some(b"http://x.test/hs-admin/post?post=1&amp;action=edit"),
        ..Fixture::default()
    };
    let edit = |post_type: &str, args: &[Value]| {
        on_page(
            &site,
            vec![post(1, post_type)],
            (&|_| false, true),
            |page, scope| {
                let printed = page.print(scope, ("edit_post_link", args));
                (printed, page.get(scope, "get_edit_post_link", &[]))
            },
        )
    };
    let (printed, link) = edit("page", &[]);
    let href = "http://x.test/hs-admin/post?post=1&#038;action=edit";
    let expected = format!("<a class=\"post-edit-link\" href=\"{href}\">Edit This</a>");
    assert_eq!(printed, Ok(expected.into_bytes()));
    assert_eq!(
        link,
        Ok(text("http://x.test/hs-admin/post?post=1&amp;action=edit"))
    );
    let args = [
        Value::Null,
        text("<b>"),
        text("</b>"),
        Value::Int(1),
        text("a\"b"),
    ];
    let expected = format!("<b><a class=\"a&quot;b\" href=\"{href}\">Edit This</a></b>");
    assert_eq!(edit("post", &args).0, Ok(expected.into_bytes()));
    let expected = format!("<a class=\"post-edit-link\" href=\"{href}\">Change</a>");
    assert_eq!(edit("post", &[text("Change")]).0, Ok(expected.into_bytes()));
    let other = [text("x"), text(""), text(""), Value::Int(2)];
    assert_eq!(edit("post", &other).0, Err(Unserved));
    assert_eq!(edit("wp_block", &[]), (Err(Unserved), Err(Unserved)));
    let visitor = Fixture::default();
    let answers = on_page(
        &visitor,
        vec![post(1, "post")],
        (&|_| false, true),
        |page, scope| {
            let printed = page.print(scope, ("edit_post_link", &[]));
            (printed, page.get(scope, "get_edit_post_link", &[]))
        },
    );
    assert_eq!(answers, (Ok(Vec::new()), Ok(Value::Null)));
    let no_post = on_page(&site, Vec::new(), (&|_| false, true), |page, scope| {
        let printed = page.print(scope, ("edit_post_link", &[]));
        (printed, page.get(scope, "get_edit_post_link", &[]))
    });
    assert_eq!(no_post, (Err(Unserved), Err(Unserved)));
    assert_eq!(crate::fixture::NoData.edit_post_link(1), None);
}

/// `comments_template()` answers no file away from a post shown on its
/// own, and core's compat template and a password are not ported.
#[test]
fn comments_template_needs_the_theme_s_file() {
    let site = Fixture::default();
    let comments = |posts: Vec<Post>, files: bool| {
        on_page(&site, posts, (&|_| false, files), |page, scope| {
            page.get(scope, "comments_template", &[])
        })
    };
    assert_eq!(comments(Vec::new(), true), Ok(Value::Null));
    assert_eq!(comments(vec![post(1, "post")], false), Err(Unserved));
    let locked = Post {
        password: "x".into(),
        ..post(1, "post")
    };
    assert_eq!(comments(vec![locked], true), Ok(text("comments.php")));
}

/// `wp_body_open()` prints nothing of its own for a site with no toolbar,
/// and from then on the page has opened its body.
#[test]
fn wp_body_open_opens_the_body() {
    let site = Fixture::default();
    let (before, printed, after) =
        on_page(&site, Vec::new(), (&|_| false, false), |page, scope| {
            let before = page.body_opened();
            let printed = page.print(scope, ("wp_body_open", &[]));
            (before, printed, page.body_opened())
        });
    assert_eq!((before, after), (false, true));
    assert!(printed.is_ok());
}

/// The toolbar is told whether the theme has menus and that the body opened.
#[test]
fn wp_body_open_hands_the_theme_to_the_toolbar() {
    for (feature, menus) in [("menus", true), ("widgets", true), ("html5", false)] {
        let printed = on_page(
            &Fixture::default(),
            Vec::new(),
            (&|name: &str| name == feature, false),
            |page, scope| page.print(scope, ("wp_body_open", &[])),
        );
        let bar = ClassicBar {
            body_opened: true,
            menus,
        };
        assert_eq!(printed, Ok(format!("{bar:?}").into_bytes()), "{feature}");
    }
}

/// `wp_print_inline_script_tag()`: the script types served, each kind of
/// attribute, and `<script` escaped only where it would open or close a tag.
#[test]
fn inline_script_tags_print_as_the_html_api_builds_them() {
    let tag = |data: &str, attributes: &[(&str, Value)]| {
        let entries = attributes
            .iter()
            .map(|(name, value)| (Key::String(name.as_bytes().to_vec()), value.clone()));
        let attributes = Value::Array(entries.collect());
        let printed = inline_script::inline_script_tag(data.as_bytes(), Some(&attributes));
        printed.map(|printed| String::from_utf8(printed).unwrap())
    };
    let script =
        |attributes: &str, text: &str| format!("<script{attributes}>\n{text}\n</script>\n");
    let code = "a<script b</script <scripts </x <SCRIPT/";
    let escaped = "a<\\u0073cript b</\\u0073cript <scripts </x <\\u0053CRIPT/";
    assert_eq!(tag(code, &[]), Ok(script("", escaped)));
    assert_eq!(tag("x <script", &[]), Ok(script("", "x <\\u0073cript")));
    for kind in ["module", " Text/JavaScript\n", "importmap", "text/json"] {
        let printed = tag("1", &[("type", text(kind))]);
        assert!(printed.is_ok(), "{kind}");
    }
    assert_eq!(
        tag("1", &[("type", Value::Bool(true))]),
        Ok(script(" type", "1"))
    );
    assert_eq!(
        tag("1", &[("type", text(""))]),
        Ok(script(" type=\"\"", "1"))
    );
    let language = tag("1", &[("language", text("javascript"))]);
    assert_eq!(language, Ok(script(" language=\"javascript\"", "1")));
    assert_eq!(
        tag("1", &[("language", text(""))]),
        Ok(script(" language=\"\"", "1"))
    );
    assert_eq!(tag("1", &[("language", text("vbscript"))]), Err(Unserved));
    assert_eq!(tag("1", &[("type", text("text/plain"))]), Err(Unserved));
    let kinds = [("data-n", Value::Int(3)), ("defer", Value::Null)];
    assert_eq!(tag("1", &kinds), Ok(script(" data-n=\"3\" defer", "1")));
    let again = [
        ("id", text("a")),
        ("ID", text("b")),
        ("async", Value::Bool(false)),
    ];
    assert_eq!(tag("1", &again), Ok(script(" id=\"a\"", "1")));
    assert_eq!(
        tag("1", &[("data-a", Value::Array(Vec::new()))]),
        Err(Unserved)
    );
    let (answered, _) =
        hyscribe_testkit::hooks::recorded(&[("wp_inline_script_attributes", text("x"))], || {
            inline_script::inline_script_tag(b"1", None)
        });
    assert_eq!(answered, Err(Unserved));
    let css = Value::Array(vec![(Key::String(b"type".to_vec()), text("text/css"))]);
    let site = Fixture::default();
    let printed = on_page(&site, Vec::new(), (&|_| false, false), |page, scope| {
        page.print(scope, ("wp_print_inline_script_tag", &[text("1"), css]))
    });
    assert_eq!(printed, Err(Unserved));
}

/// `comment_form()` takes the reply title and its wrapping as arguments and
/// no other, which are not ported.
#[test]
fn comment_form_takes_the_reply_title_arguments() {
    let site = Fixture::default();
    let open = Post {
        comment_status: "open".into(),
        ..post(1, "post")
    };
    let form = |args: Vec<(&str, &str)>| {
        let args = Value::Array(
            args.into_iter()
                .map(|(name, value)| (Key::String(name.into()), text(value)))
                .collect(),
        );
        on_page(
            &site,
            vec![open.clone()],
            (&|_| false, true),
            |page, scope| page.print(scope, ("comment_form", std::slice::from_ref(&args))),
        )
    };
    let html = String::from_utf8(form(vec![("title_reply", "Say it")]).unwrap()).unwrap();
    assert!(html.contains("Say it"), "{html}");
    let named = form(vec![
        ("title_reply_before", "<h5 id=\"b\">"),
        ("title_reply_after", "</h5>"),
    ]);
    let html = String::from_utf8(named.unwrap()).unwrap();
    assert!(html.contains("<h5 id=\"b\">"), "{html}");
    assert!(html.contains("</h5>"), "{html}");
    assert!(form(vec![("class_form", "x")]).is_ok());
}

/// A site that does not show the toolbar prints none.
#[test]
fn a_site_without_a_toolbar_prints_none() {
    let bar = ClassicBar::default();
    assert_eq!(
        crate::fixture::NoData.toolbar(&Request::default(), &bar),
        ""
    );
}

/// `comment_form()` takes its title and the markup around it from the
/// arguments, and refuses any other.
#[test]
fn the_comment_form_takes_its_titles() {
    let site = Fixture::default();
    let open = Post {
        comment_status: "open".into(),
        ..post(1, "post")
    };
    let key = |name: &str| Key::String(name.as_bytes().to_vec());
    let form = |given: Vec<(Key, Value)>| {
        let given = [Value::Array(given)];
        on_page(
            &site,
            vec![open.clone()],
            (&|_| false, false),
            |page, scope| page.print(scope, ("comment_form", &given)),
        )
    };
    let titled = form(vec![
        (key("title_reply"), text("Say hi")),
        (key("title_reply_before"), text("<h9>")),
        (key("title_reply_after"), text("</h9>")),
    ])
    .unwrap();
    let html = String::from_utf8(titled).unwrap();
    assert!(html.contains("<h9>Say hi</h9>"), "{html}");
    assert!(form(vec![(key("class_form"), text("x"))]).is_ok());
}

/// `$wp_registered_sidebars`' entry keeps the defaults in their order, each
/// replaced by what is given, then the other arguments, numbered anew.
#[test]
fn a_sidebar_keeps_its_arguments_as_php() {
    let text = |value: &str| Value::String(value.as_bytes().to_vec());
    let given = Value::Array(vec![
        (Key::String(b"name".to_vec()), text("Footer")),
        (Key::Int(7), text("loose")),
        (Key::String(b"extra".to_vec()), Value::Int(1)),
        (Key::String(b"show_in_rest".to_vec()), Value::Bool(true)),
        (Key::Int(3), text("later")),
    ]);
    let sidebar = Sidebar::registered(&given, 2).unwrap();
    assert_eq!(
        (&sidebar.id[..], &sidebar.name[..]),
        (&b"sidebar-2"[..], &b"Footer"[..])
    );
    let keys: Vec<Key> = sidebar.args.iter().map(|(key, _)| key.clone()).collect();
    let named = |name: &str| Key::String(name.as_bytes().to_vec());
    let mut expected: Vec<Key> = [
        "name",
        "id",
        "description",
        "class",
        "before_widget",
        "after_widget",
        "before_title",
        "after_title",
        "before_sidebar",
        "after_sidebar",
        "show_in_rest",
    ]
    .map(named)
    .to_vec();
    expected.extend([Key::Int(0), named("extra"), Key::Int(1)]);
    assert_eq!(keys, expected);
    assert_eq!(sidebar.args[10].1, Value::Bool(true));
    assert_eq!(Sidebar::registered(&text("x"), 1), None);
}

/// A list value, `array( 'a', 'b' )`.
fn list(names: &[&str]) -> Value {
    let items = names.iter().enumerate();
    Value::Array(
        items
            .map(|(at, name)| (Key::Int(at as i64), text(name)))
            .collect(),
    )
}

/// `is_tax()`, `is_post_type_archive()` and the queried object of an
/// extension's archives.
#[test]
fn an_extension_s_archives_answer_their_tags() {
    let site = Fixture::default();
    let archive = |archive| Request {
        archive: Some(archive),
        ..Request::default()
    };
    let term = Term {
        id: 3,
        ..Term::default()
    };
    let custom = archive(Archive::Custom(
        "ext_cat".into(),
        b"Cat".to_vec(),
        Some(term),
    ));
    let kind = archive(Archive::PostType(
        "ext_product".into(),
        PostTypeObject {
            label: b"Products".to_vec(),
            has_archive: b"shop".to_vec(),
            hierarchical: false,
            public: true,
        },
    ));
    let format = archive(Archive::Term(Taxonomy::Format, None));
    let is =
        |request: &Request, name: &str, args: &[Value]| conditional(&site, request, name, args);
    assert_eq!(is(&custom, "is_tax", &[]), Ok(true));
    assert_eq!(is(&custom, "is_tax", &[text("ext_cat")]), Ok(true));
    assert_eq!(is(&custom, "is_tax", &[text("other")]), Ok(false));
    // A term named matches by ID, name or slug, as `array_intersect()` does.
    let custom_term = Term {
        id: 3,
        name: b"Red".to_vec(),
        slug: b"red".to_vec(),
        ..Term::default()
    };
    let colour = archive(Archive::Custom(
        "ext_cat".into(),
        b"Cat".to_vec(),
        Some(custom_term),
    ));
    let tax = |taxonomy: &str, term: Value| is(&colour, "is_tax", &[text(taxonomy), term]);
    for wanted in [text("red"), text("Red"), text("3"), Value::Int(3)] {
        assert_eq!(tax("ext_cat", wanted), Ok(true));
    }
    assert_eq!(tax("ext_cat", list(&["blue", "red"])), Ok(true));
    assert_eq!(tax("ext_cat", text("blue")), Ok(false));
    assert_eq!(tax("ext_cat", text("0")), Ok(true));
    assert_eq!(tax("other", text("red")), Ok(false));
    assert_eq!(
        is(&custom, "is_tax", &[text("ext_cat"), text("red")]),
        Ok(false)
    );
    assert_eq!(is(&format, "is_tax", &[]), Ok(true));
    // As PHP answers on `?post_format=post-format-aside` (catalog golden).
    let aside = archive(Archive::Term(
        Taxonomy::Format,
        Some(Term {
            slug: b"post-format-aside".to_vec(),
            ..Term::default()
        }),
    ));
    assert_eq!(is(&aside, "is_tax", &[]), Ok(true));
    assert_eq!(is(&aside, "is_tax", &[text("post_format")]), Ok(true));
    assert_eq!(is(&aside, "is_tax", &[text("category")]), Ok(false));
    let both = |term: &str| is(&aside, "is_tax", &[text("post_format"), text(term)]);
    assert_eq!(both("post-format-aside"), Ok(true));
    assert_eq!(both("post-format-gallery"), Ok(false));
    assert_eq!(is(&format, "is_tax", &[text("post_format")]), Ok(true));
    assert_eq!(
        is(&format, "is_tax", &[text("post_format"), text("x")]),
        Ok(false)
    );
    assert_eq!(is(&kind, "is_tax", &[]), Ok(false));
    assert_eq!(is(&kind, "is_post_type_archive", &[]), Ok(true));
    assert_eq!(
        is(&kind, "is_post_type_archive", &[text("ext_product")]),
        Ok(true)
    );
    assert_eq!(
        is(&kind, "is_post_type_archive", &[text("other")]),
        Ok(false)
    );
    assert_eq!(is(&custom, "is_post_type_archive", &[]), Ok(false));
    let queried = |request: &Request| queried_object(request);
    let unnamed = archive(Archive::Custom("ext_cat".into(), b"Cat".to_vec(), None));
    assert_eq!(queried(&unnamed), Ok(Value::Null));
    assert_eq!(is(&unnamed, "is_tax", &[]), Ok(true));
    let object = queried(&kind).unwrap();
    let Value::Array(fields) = &object else {
        panic!("{object:?}")
    };
    let field = |key: &str| {
        fields
            .iter()
            .find(|(k, _)| *k == Key::String(key.as_bytes().to_vec()))
    };
    assert_eq!(field("name").map(|f| &f.1), Some(&text("ext_product")));
    assert_eq!(field("label").map(|f| &f.1), Some(&text("Products")));
    assert_eq!(field("has_archive").map(|f| &f.1), Some(&text("shop")));
    assert_eq!(
        field("hierarchical").map(|f| &f.1),
        Some(&Value::Bool(false))
    );
    assert_eq!(field("public").map(|f| &f.1), Some(&Value::Bool(true)));
    let fields = queried(&custom).unwrap();
    assert!(matches!(&fields, Value::Array(f) if f.len() == 2));
}

/// A callback of `post_class` that adds a class closing the attribute.
struct Breakout;

impl hyscribe_model::hooks::Dispatch for Breakout {
    fn attached(&self, hook: &str) -> bool {
        hook == "post_class"
    }

    fn filter(&self, _: &str, value: Value, _: &[Value]) -> Value {
        let mut classes: Vec<Vec<u8>> = value
            .as_array()
            .unwrap()
            .iter()
            .map(|(_, class)| class.to_php_string())
            .collect();
        classes.push(b"x\" onmouseover=\"y".to_vec());
        Value::Array(
            classes
                .into_iter()
                .map(Value::String)
                .enumerate()
                .map(|(i, class)| (Key::Int(i as i64), class))
                .collect(),
        )
    }

    fn action(&self, _: &str, _: &[Value]) {}
}

/// `post_class()` prints `esc_attr( implode( ' ', get_post_class() ) )`, so
/// a callback's class cannot leave the attribute.
#[test]
fn post_class_is_escaped_after_its_filter() {
    let dispatch: std::sync::Arc<dyn hyscribe_model::hooks::Dispatch> =
        std::sync::Arc::new(Breakout);
    let printed = hyscribe_model::hooks::scoped(&dispatch, || {
        on_page(
            &Fixture::default(),
            vec![post(1, "post")],
            (&|_| true, false),
            |page, scope| page.print(scope, ("post_class", &[])),
        )
    });
    let Ok(printed) = printed else {
        panic!("not served");
    };
    let printed = String::from_utf8(printed).unwrap();
    assert!(
        printed.ends_with("hentry x&quot; onmouseover=&quot;y\""),
        "{printed}"
    );
    assert_eq!(printed.matches('"').count(), 2, "{printed}");
}

/// The core blocks' styles the content enqueued are kept once and in order;
/// a theme's handle, and the other blocks', are not a classic page's.
#[test]
fn the_content_s_core_block_styles_are_kept_once() {
    let theme = crate::theme::load("twentytwentyfive", None);
    let site = Fixture::default();
    let request = Request::default();
    let mut renderer = Renderer::new(&theme, &site, &request);
    let enqueued = [
        "wp-block-quote",
        "wp-block-quote-theme",
        "mediaelement",
        "wp-block-paragraph",
        "wp-block-quote",
    ];
    for handle in enqueued {
        renderer.assets.enqueue_style(handle);
    }
    let mut classic = Classic::new(("t", "t"));
    assert!(classic.block_styles().is_empty());
    classic.kept(&renderer);
    classic.kept(&renderer);
    assert_eq!(
        classic.block_styles(),
        ["wp-block-quote", "wp-block-paragraph"]
    );
}

/// What an extension's blocks enqueued as the content rendered goes to the
/// extensions, once per kept renderer, and nothing is asked for when there
/// is none.
#[test]
fn the_extensions_blocks_assets_are_handed_to_the_extensions() {
    let theme = crate::theme::load("twentytwentyfive", None);
    let site = Fixture::default();
    let request = Request::default();
    let mut renderer = Renderer::new(&theme, &site, &request);
    let mut classic = Classic::new(("t", "t"));
    classic.kept(&renderer);
    assert!(site.enqueued.lock().unwrap().is_empty());
    renderer.assets.enqueue_style("wp-block-quote");
    renderer.assets.enqueue_style("ext-style");
    renderer.assets.enqueue_ext_script("ext-script");
    renderer.assets.enqueue_module("@wordpress/interactivity");
    renderer.assets.enqueue_module("ext-module");
    classic.kept(&renderer);
    // Any one kind of asset is enough to ask.
    for (style, script, module, asked) in [
        (true, false, false, 1),
        (false, true, false, 1),
        (false, false, true, 1),
    ] {
        let site = Fixture::default();
        let mut renderer = Renderer::new(&theme, &site, &request);
        if style {
            renderer.assets.enqueue_style("ext-style");
        }
        if script {
            renderer.assets.enqueue_ext_script("ext-script");
        }
        if module {
            renderer.assets.enqueue_module("ext-module");
        }
        Classic::new(("t", "t")).kept(&renderer);
        assert_eq!(site.enqueued.lock().unwrap().len(), asked);
    }
    let call = |items: &[&str]| items.iter().map(ToString::to_string).collect::<Vec<_>>();
    assert_eq!(
        *site.enqueued.lock().unwrap(),
        [[
            call(&["ext-style"]),
            call(&["ext-script"]),
            call(&["ext-module"])
        ]]
    );
}

/// `is_single()`, `is_page()`, `is_category()` and `is_tag()` naming a post
/// or a term, as `WP_Query` matches the queried object.
#[test]
fn the_conditional_tags_name_a_post_or_a_term() {
    let site = Fixture::default();
    let is =
        |request: &Request, name: &str, args: &[Value]| conditional(&site, request, name, args);
    let titled = |id, kind: &str| Post {
        title: b"Hello World".to_vec(),
        name: b"hello-world".to_vec(),
        ..post(id, kind)
    };
    let singular = |post| Request {
        singular: true,
        posts: vec![post],
        ..Request::default()
    };
    let (single, page) = (singular(titled(1, "post")), singular(titled(2, "page")));
    for wanted in [
        text("1"),
        Value::Int(1),
        text("Hello World"),
        text("hello-world"),
    ] {
        assert_eq!(
            is(&single, "is_single", std::slice::from_ref(&wanted)),
            Ok(true)
        );
        assert_eq!(is(&page, "is_single", &[wanted]), Ok(false));
    }
    assert_eq!(
        is(&single, "is_single", &[list(&["x", "hello-world"])]),
        Ok(true)
    );
    assert_eq!(is(&single, "is_single", &[text("2")]), Ok(false));
    assert_eq!(is(&single, "is_single", &[list(&[])]), Ok(true));
    assert_eq!(is(&single, "is_single", &[]), Ok(true));
    assert_eq!(is(&single, "is_single", &[text("0")]), Ok(true));
    assert_eq!(is(&single, "is_page", &[text("1")]), Ok(false));
    assert_eq!(is(&page, "is_page", &[text("2")]), Ok(true));
    assert_eq!(is(&page, "is_page", &[text("hello-world")]), Ok(true));
    assert_eq!(is(&page, "is_page", &[text("about")]), Ok(false));
    assert_eq!(
        is(&page, "is_page", &[list(&["about", "Hello World"])]),
        Ok(true)
    );
    // A path is read by `get_page_by_path()`, unless a value matched: among
    // the pages for `is_page()`, among the posts of the queried type for
    // `is_single()`; a leading slash is no path.
    let site = Fixture {
        paths: &[
            ("parent/child", "page", 2),
            ("a/b", "post", 1),
            ("c/d", "page", 1),
        ],
        ..Fixture::default()
    };
    let is =
        |request: &Request, name: &str, args: &[Value]| conditional(&site, request, name, args);
    assert_eq!(is(&page, "is_page", &[text("parent/child")]), Ok(true));
    assert_eq!(is(&page, "is_page", &[text("parent/other")]), Ok(false));
    assert_eq!(
        is(&page, "is_page", &[list(&["x", "parent/child"])]),
        Ok(true)
    );
    assert_eq!(is(&page, "is_page", &[text("a/b")]), Ok(false));
    assert_eq!(is(&single, "is_single", &[text("a/b")]), Ok(true));
    assert_eq!(is(&single, "is_single", &[text("c/d")]), Ok(false));
    assert_eq!(is(&single, "is_single", &[text("x/y")]), Ok(false));
    // A value with no slash after its first byte is no path, even where a
    // page sits at it.
    let site = Fixture {
        paths: &[("plain", "page", 2), ("plain", "post", 1)],
        ..Fixture::default()
    };
    let is =
        |request: &Request, name: &str, args: &[Value]| conditional(&site, request, name, args);
    assert_eq!(is(&page, "is_page", &[text("plain")]), Ok(false));
    assert_eq!(is(&single, "is_single", &[text("plain")]), Ok(false));
    assert_eq!(is(&page, "is_page", &[list(&["2", "a/b"])]), Ok(true));
    assert_eq!(is(&page, "is_page", &[text("/child")]), Ok(false));
    assert_eq!(is(&Request::default(), "is_page", &[text("2")]), Ok(false));
    assert_eq!(
        is(&Request::default(), "is_single", &[text("1")]),
        Ok(false)
    );
    let term = Term {
        id: 5,
        name: b"News Room".to_vec(),
        slug: b"news".to_vec(),
        ..Term::default()
    };
    let archive = |taxonomy, term| Request {
        archive: Some(Archive::Term(taxonomy, term)),
        ..Request::default()
    };
    let category = archive(Taxonomy::Category, Some(term.clone()));
    let tag = archive(Taxonomy::Tag, Some(term));
    assert_eq!(is(&category, "is_archive", &[]), Ok(true));
    assert_eq!(is(&Request::default(), "is_archive", &[]), Ok(false));
    for wanted in [text("5"), Value::Int(5), text("News Room"), text("news")] {
        assert_eq!(
            is(&category, "is_category", std::slice::from_ref(&wanted)),
            Ok(true)
        );
        assert_eq!(is(&tag, "is_tag", std::slice::from_ref(&wanted)), Ok(true));
        assert_eq!(
            is(&category, "is_tag", std::slice::from_ref(&wanted)),
            Ok(false)
        );
        assert_eq!(is(&tag, "is_category", &[wanted]), Ok(false));
    }
    assert_eq!(
        is(&category, "is_category", &[list(&["a", "news"])]),
        Ok(true)
    );
    assert_eq!(is(&category, "is_category", &[text("other")]), Ok(false));
    assert_eq!(is(&category, "is_category", &[]), Ok(true));
    let missing = archive(Taxonomy::Category, None);
    assert_eq!(is(&missing, "is_category", &[]), Ok(true));
    assert_eq!(is(&missing, "is_category", &[text("news")]), Ok(false));
    assert_eq!(
        is(&Request::default(), "is_category", &[text("news")]),
        Ok(false)
    );
}

/// The text helpers answer as PHP does (`reference/theme-tags/tags.php`
/// records them over the pages), and refuse what they do not port.
#[test]
fn text_helpers_answer_and_refuse() {
    let text = |s: &str| Value::String(s.as_bytes().to_vec());
    let call = |name: &str, args: &[Value]| text_tag(name, args);
    assert_eq!(call("nope", &[]), None);
    assert_eq!(
        call(
            "wp_trim_words",
            &[text("a b c"), Value::Int(2), Value::Null]
        ),
        Some(Ok(text("a b&hellip;")))
    );
    assert_eq!(
        call("wp_trim_words", &[text("a b c"), Value::Int(2), text("!")]),
        Some(Ok(text("a b!")))
    );
    assert_eq!(call("wp_trim_words", &[Value::Int(1)]), Some(Err(Unserved)));
    assert_eq!(
        call("wpautop", &[text("a\nb"), Value::Bool(false)]),
        Some(Ok(text("<p>a\nb</p>\n")))
    );
    assert_eq!(
        call("is_email", &[text("a@b.co")]),
        Some(Ok(text("a@b.co")))
    );
    assert_eq!(call("is_email", &[text("a")]), Some(Ok(Value::Bool(false))));
    assert_eq!(
        call("wp_kses_allowed_html", &[text("strip")]),
        Some(Ok(Value::Array(Vec::new())))
    );
    assert!(
        matches!(call("wp_kses_allowed_html", &[]), Some(Ok(Value::Array(tags))) if tags.len() == 14)
    );
    assert_eq!(
        call("wp_kses_allowed_html", &[text("a"), text("b")]),
        Some(Err(Unserved))
    );
    let number =
        |value: Value, decimals: i64| call("number_format_i18n", &[value, Value::Int(decimals)]);
    assert_eq!(
        number(Value::Int(1234567), 2),
        Some(Ok(text("1,234,567.00")))
    );
    assert_eq!(number(text("-12"), 0), Some(Ok(text("-12"))));
    assert_eq!(number(Value::Bool(true), 0), Some(Ok(text("1"))));
    assert_eq!(number(Value::Null, 0), Some(Ok(text("0"))));
    // A float rounds half away from zero on its shortest form, as
    // `number_format()` does; a numeric string is read as PHP reads it.
    let float = |f: f64| Value::Float(hyscribe_phpser::Float::from_f64(f));
    let cases = [
        (float(1234.5), 0, "1,235"),
        (float(2.5), 0, "3"),
        (float(0.5), 0, "1"),
        (float(1.005), 2, "1.01"),
        (float(-1234.567), 2, "-1,234.57"),
        (float(-0.001), 2, "0.00"),
        (float(999.999), 2, "1,000.00"),
        (float(99.5), 0, "100"),
        (float(7.0), 3, "7.000"),
        (float(0.125), 5, "0.12500"),
        (float(1.0e20), 0, "100,000,000,000,000,000,000"),
        (text("1.5"), 0, "2"),
        (text("1e3"), 1, "1,000.0"),
        (
            text("99999999999999999999"),
            0,
            "100,000,000,000,000,000,000",
        ),
    ];
    for (value, decimals, shown) in cases {
        assert_eq!(
            number(value.clone(), decimals),
            Some(Ok(text(shown))),
            "{value:?}"
        );
    }
    // The most decimals asked for is capped.
    let capped = number(float(1.5), 99);
    assert_eq!(capped, Some(Ok(text(&format!("1.5{}", "0".repeat(19))))));
    for refused in [
        text(""),
        text("-"),
        text("1-2"),
        text("abc"),
        text("inf"),
        float(f64::INFINITY),
        float(f64::NAN),
        Value::Array(Vec::new()),
    ] {
        assert_eq!(
            number(refused.clone(), 0),
            Some(Err(Unserved)),
            "{refused:?}"
        );
    }
}

/// The login and logout tags: a visitor's links, a logged in viewer's logout
/// link with their own nonce and the admin link, and the filters.
#[test]
fn login_and_logout_tags_follow_the_viewer() {
    let visitor = Fixture {
        options: HashMap::from([
            ("siteurl", &b"http://s.test"[..]),
            ("users_can_register", b"1"),
        ]),
        ..Fixture::default()
    };
    let member = Fixture {
        user: Some(crate::site::LoggedIn {
            login: b"http://s.test/hs-login".to_vec(),
            logout_nonce: "abc123".into(),
            admin: b"http://s.test/hs-admin/".to_vec(),
            read: true,
            ..crate::site::LoggedIn::default()
        }),
        ..Fixture::default()
    };
    let closed = Fixture {
        user: Some(crate::site::LoggedIn {
            read: false,
            ..member.user.clone().unwrap()
        }),
        ..Fixture::default()
    };
    let request = Request::default();
    let theme = crate::theme::load("twentytwentyfive", None);
    let run = |site: &Fixture, name: &str, args: &[Value]| {
        let scope = Scope {
            theme: &theme,
            site,
            request: &request,
            supports: &|_| false,
            menus: &[],
            sidebars: &[],
            theme_json: true,
            has_template: &|_| true,
            custom_background: &|| Ok(false),
            header: &|| None,
            mods: &|_, default| Ok(default),
        };
        classic().get(&scope, name, args)
    };
    let said = |value: Result<Value, Unserved>| match value {
        Ok(Value::String(text)) => String::from_utf8(text).unwrap(),
        other => format!("{other:?}"),
    };
    let quiet = Value::Bool(false);
    assert_eq!(
        said(run(&visitor, "wp_login_url", &[])),
        "http://s.test/wp-login.php"
    );
    assert_eq!(
        said(run(
            &visitor,
            "wp_login_url",
            &[text("/a b/?x=1&y"), Value::Int(1)]
        )),
        "http://s.test/wp-login.php?redirect_to=%2Fa+b%2F%3Fx%3D1%26y&reauth=1"
    );
    assert_eq!(
        said(run(&visitor, "wp_login_url", &[text("0")])),
        "http://s.test/wp-login.php"
    );
    assert_eq!(
        said(run(&visitor, "wp_registration_url", &[])),
        "http://s.test/wp-login.php?action=register"
    );
    assert_eq!(said(run(&visitor, "wp_logout_url", &[])), "Err(Unserved)");
    assert_eq!(
        said(run(
            &visitor,
            "wp_loginout",
            &[text("/back/"), quiet.clone()]
        )),
        "<a href=\"http://s.test/wp-login.php?redirect_to=%2Fback%2F\">Log in</a>"
    );
    assert_eq!(run(&visitor, "wp_loginout", &[]), Ok(Value::Null));
    assert_eq!(
        said(run(
            &visitor,
            "wp_register",
            &[text("<p>"), text("</p>"), quiet.clone()]
        )),
        "<p><a href=\"http://s.test/wp-login.php?action=register\">Register</a></p>"
    );
    assert_eq!(
        said(run(
            &Fixture::default(),
            "wp_register",
            &[text(""), text(""), quiet.clone()]
        )),
        ""
    );
    assert_eq!(
        said(run(&member, "wp_logout_url", &[text("/back/")])),
        "http://s.test/hs-login?action=logout&amp;redirect_to=%2Fback%2F&amp;_wpnonce=abc123"
    );
    assert_eq!(
        said(run(&member, "wp_logout_url", &[])),
        "http://s.test/hs-login?action=logout&amp;_wpnonce=abc123"
    );
    assert_eq!(
        said(run(&member, "wp_loginout", &[text(""), quiet.clone()])),
        "<a href=\"http://s.test/hs-login?action=logout&#038;_wpnonce=abc123\">Log out</a>"
    );
    assert_eq!(
        said(run(
            &member,
            "wp_register",
            &[Value::Null, Value::Null, quiet.clone()]
        )),
        "<a href=\"http://s.test/hs-admin/\">Site Admin</a>"
    );
    assert_eq!(
        said(run(
            &closed,
            "wp_register",
            &[text(""), text(""), quiet.clone()]
        )),
        ""
    );
    let (found, fired) = hyscribe_testkit::hooks::recorded(
        &[
            ("loginout", text("L")),
            ("register", text("R")),
            ("login_url", text("U")),
        ],
        || {
            [
                run(&visitor, "wp_loginout", &[text(""), quiet.clone()]),
                run(
                    &visitor,
                    "wp_register",
                    &[text(""), text(""), quiet.clone()],
                ),
                run(&visitor, "wp_login_url", &[]),
            ]
        },
    );
    assert_eq!(found, [Ok(text("L")), Ok(text("R")), Ok(text("U"))]);
    assert_eq!(fired[0].0, "login_url");
    let scope_is = |site: &Fixture| {
        let scope = Scope {
            theme: &theme,
            site,
            request: &request,
            supports: &|_| false,
            menus: &[],
            sidebars: &[],
            theme_json: true,
            has_template: &|_| true,
            custom_background: &|| Ok(false),
            header: &|| None,
            mods: &|_, default| Ok(default),
        };
        classic().is(&scope, "is_user_logged_in", &[])
    };
    assert_eq!(scope_is(&visitor), Ok(false));
    assert_eq!(scope_is(&member), Ok(true));
}

/// A custom header's tags over the support and mods given: what is not
/// served says so, and the video and its callback follow the support.
#[test]
fn header_tags_follow_the_support_and_mods() {
    let site = Fixture {
        options: HashMap::from([("siteurl", &b"https://s.test"[..])]),
        ..Fixture::default()
    };
    let request = Request::default();
    let theme = crate::theme::load("twentytwentyfive", None);
    let key = |name: &str| Key::String(name.as_bytes().to_vec());
    let support = |pairs: &[(&str, Value)]| -> Vec<(Key, Value)> {
        let mut args: Vec<(Key, Value)> = pairs
            .iter()
            .map(|(name, value)| (key(name), value.clone()))
            .collect();
        for (name, value) in [
            ("default-image", text("")),
            ("width", Value::Int(10)),
            ("height", Value::Int(20)),
            ("default-text-color", text("abc")),
            ("header-text", Value::Bool(true)),
            ("video", Value::Bool(false)),
            ("video-active-callback", text("is_front_page")),
        ] {
            if !args.iter().any(|(known, _)| *known == key(name)) {
                args.push((key(name), value));
            }
        }
        args
    };
    let run = |args: Option<Vec<(Key, Value)>>, mods: &[(&str, Value)], name: &str| {
        let mods: Vec<(String, Value)> = mods
            .iter()
            .map(|(n, v)| (n.to_string(), v.clone()))
            .collect();
        let header = move || args.clone();
        let read = |name: &str, default: Value| {
            Ok(mods
                .iter()
                .find(|(n, _)| n == name)
                .map_or(default, |(_, v)| v.clone()))
        };
        let scope = Scope {
            theme: &theme,
            site: &site,
            request: &request,
            supports: &|_| false,
            menus: &[],
            sidebars: &[],
            theme_json: true,
            has_template: &|_| true,
            custom_background: &|| Ok(false),
            header: &header,
            mods: &read,
        };
        let mut page = classic();
        let print = page.print(&scope, (name, &[]));
        let got = page.get(&scope, name, &[]);
        (print, got)
    };
    let said = |answer: Result<Value, Unserved>| match answer {
        Ok(Value::String(text)) => String::from_utf8(text).unwrap(),
        other => format!("{other:?}"),
    };
    let is_text = |answer: Result<Vec<u8>, Unserved>| match answer {
        Ok(text) => String::from_utf8(text).unwrap(),
        other => format!("{other:?}"),
    };
    // No support: nothing is set, and a header text is not shown.
    assert_eq!(
        said(run(None, &[], "get_header_image").1),
        "Ok(Bool(false))"
    );
    assert_eq!(
        run(None, &[], "display_header_text").1,
        Ok(Value::Bool(false))
    );
    assert_eq!(run(None, &[], "has_header_image").1, Ok(Value::Bool(false)));
    assert_eq!(
        run(None, &[], "is_header_video_active").1,
        Ok(Value::Bool(false))
    );
    let plain = Some(support(&[("default-image", text("http://x.test/h.jpg"))]));
    assert_eq!(
        said(run(plain.clone(), &[], "get_header_image").1),
        "https://x.test/h.jpg".replace("https", "http")
    );
    assert_eq!(
        is_text(run(plain.clone(), &[], "header_image").0),
        "http://x.test/h.jpg"
    );
    assert_eq!(
        is_text(run(plain.clone(), &[], "header_textcolor").0),
        "abc"
    );
    assert_eq!(
        is_text(
            run(
                plain.clone(),
                &[("header_textcolor", text("blank"))],
                "header_textcolor"
            )
            .0
        ),
        "blank"
    );
    assert_eq!(
        run(
            plain.clone(),
            &[("header_textcolor", text("blank"))],
            "display_header_text"
        )
        .1,
        Ok(Value::Bool(false))
    );
    let off = Some(support(&[("header-text", Value::Bool(false))]));
    assert_eq!(
        run(off, &[], "display_header_text").1,
        Ok(Value::Bool(false))
    );
    // Uploaded random headers, a default image of the theme's directories
    // and a media library image are not served.
    let upload = [("header_image", text("random-uploaded-image"))];
    assert_eq!(
        run(plain.clone(), &upload, "get_header_image").1,
        Err(Unserved)
    );
    assert_eq!(
        run(plain.clone(), &upload, "get_custom_header").1,
        Err(Unserved)
    );
    let themed = Some(support(&[("default-image", text("%s/h.jpg"))]));
    assert_eq!(run(themed, &[], "get_custom_header").1, Err(Unserved));
    let library = [(
        "header_image_data",
        Value::Array(vec![(key("attachment_id"), Value::Int(5))]),
    )];
    let with_image = [
        ("header_image", text("http://x.test/a.jpg")),
        library[0].clone(),
    ];
    assert_eq!(
        run(plain.clone(), &with_image, "get_header_image_tag").1,
        Err(Unserved)
    );
    assert_eq!(
        run(plain.clone(), &with_image, "the_header_image_tag").0,
        Err(Unserved)
    );
    // An image with no URL has no tag and no markup.
    assert_eq!(is_text(run(None, &[], "the_header_image_tag").0), "");
    assert_eq!(is_text(run(None, &[], "the_custom_header_markup").0), "");
    assert_eq!(is_text(run(None, &[], "header_image").0), "");
    assert_eq!(is_text(run(None, &[], "the_header_video_url").0), "");
    // The header video: shown on the front page only, by default.
    let video = Some(support(&[("video", Value::Bool(true))]));
    let url = [("external_header_video", text("https://x.test/v.mp4"))];
    assert_eq!(
        is_text(run(video.clone(), &url, "the_header_video_url").0),
        "http://x.test/v.mp4"
    );
    assert_eq!(
        run(video.clone(), &url, "has_header_video").1,
        Ok(Value::Bool(true))
    );
    assert_eq!(
        run(video.clone(), &[], "has_header_video").1,
        Ok(Value::Bool(false))
    );
    assert_eq!(
        run(video.clone(), &url, "has_custom_header").1,
        Ok(Value::Bool(false))
    );
    assert_eq!(
        run(plain.clone(), &url, "has_custom_header").1,
        Ok(Value::Bool(true))
    );
    let front = Some(support(&[
        ("video", Value::Bool(true)),
        ("video-active-callback", text("")),
    ]));
    assert_eq!(
        run(front.clone(), &url, "has_custom_header").1,
        Ok(Value::Bool(true))
    );
    assert_eq!(
        run(front.clone(), &url, "is_header_video_active").1,
        Ok(Value::Bool(true))
    );
    assert_eq!(
        run(front, &url, "the_custom_header_markup").0,
        Err(Unserved)
    );
    // A callback of the theme's own is PHP that is not run.
    let own = Some(support(&[
        ("video", Value::Bool(true)),
        ("video-active-callback", text("my_theme_video_on")),
    ]));
    assert_eq!(run(own, &url, "is_header_video_active").1, Err(Unserved));
    let named = Some(support(&[
        ("video", Value::Bool(true)),
        ("video-active-callback", text("is_home")),
    ]));
    assert_eq!(
        run(named, &url, "is_header_video_active").1,
        Ok(Value::Bool(false))
    );
    // The tags it has no such arguments for, and the filters.
    let mut page = classic();
    let scope = Scope {
        theme: &theme,
        site: &site,
        request: &request,
        supports: &|_| false,
        menus: &[],
        sidebars: &[],
        theme_json: true,
        has_template: &|_| true,
        custom_background: &|| Ok(false),
        header: &|| None,
        mods: &|_, default| Ok(default),
    };
    assert_eq!(
        page.get(&scope, "get_header_image", &[Value::Int(1)]),
        Err(Unserved)
    );
    let answers = [
        ("get_header_image", Value::Int(3)),
        ("is_header_video_active", Value::Bool(true)),
    ];
    let (got, fired) = hyscribe_testkit::hooks::recorded(&answers, || {
        (
            page.get(&scope, "get_header_image", &[]),
            page.is(&scope, "is_header_video_active", &[]),
        )
    });
    assert_eq!(got.0, Ok(Value::Bool(false)));
    assert_eq!(got.1, Ok(false));
    assert_eq!(fired[0].0, "get_header_image");
}

/// `is_multi_author()` reads PHP's transient while it stands, the site's
/// posts otherwise, and runs its filter.
#[test]
fn multi_author_follows_the_transient_then_the_posts() {
    let request = Request {
        now: 1000,
        ..Request::default()
    };
    let theme = crate::theme::load("twentytwentyfive", None);
    let is = |posts: bool, options: &[(&'static str, &'static [u8])]| {
        let site = Fixture {
            options: options.iter().copied().collect(),
            multi: posts,
            ..Fixture::default()
        };
        let scope = Scope {
            theme: &theme,
            site: &site,
            request: &request,
            supports: &|_| false,
            menus: &[],
            sidebars: &[],
            theme_json: true,
            has_template: &|_| true,
            custom_background: &|| Ok(false),
            header: &|| None,
            mods: &|_, default| Ok(default),
        };
        classic().is(&scope, "is_multi_author", &[])
    };
    assert_eq!(is(false, &[]), Ok(false));
    assert_eq!(is(true, &[]), Ok(true));
    // The stored answer wins, "0" being empty, until its timeout passes.
    assert_eq!(is(true, &[("_transient_is_multi_author", b"0")]), Ok(false));
    assert_eq!(is(false, &[("_transient_is_multi_author", b"1")]), Ok(true));
    let late = ("_transient_timeout_is_multi_author", &b"2000"[..]);
    assert_eq!(
        is(false, &[("_transient_is_multi_author", b"1"), late]),
        Ok(true)
    );
    // At its timeout the transient still stands.
    let now = ("_transient_timeout_is_multi_author", &b"1000"[..]);
    assert_eq!(
        is(false, &[("_transient_is_multi_author", b"1"), now]),
        Ok(true)
    );
    let past = ("_transient_timeout_is_multi_author", &b"999"[..]);
    assert_eq!(
        is(false, &[("_transient_is_multi_author", b"1"), past]),
        Ok(false)
    );
    let (answer, fired) =
        hyscribe_testkit::hooks::recorded(&[("is_multi_author", Value::Bool(true))], || {
            is(false, &[])
        });
    assert_eq!(answer, Ok(true));
    assert_eq!(fired[0].0, "is_multi_author");
}

/// `name( ...$args )` of the tags that answer a value, as the twentytwentyfive
/// theme asks it.
fn get(site: &Fixture, request: &Request, name: &str, args: &[Value]) -> Result<Value, Unserved> {
    let theme = crate::theme::load("twentytwentyfive", None);
    let scope = Scope {
        theme: &theme,
        site,
        request,
        supports: &|_| false,
        menus: &[],
        sidebars: &[],
        theme_json: true,
        has_template: &|_| true,
        custom_background: &|| Ok(false),
        header: &|| None,
        mods: &|_, default| Ok(default),
    };
    classic().get(&scope, name, args)
}

/// `get_pagenum_link( $page, $escape )`: `esc_url()` of the filter's answer,
/// or `sanitize_url()` of it for a false `$escape`; a page before the first
/// is the first's link, with the page as the filter was given it.
#[test]
fn pagenum_link_escapes_only_when_asked() {
    let site = Fixture::default();
    let request = Request {
        uri: b"/?s=a&b=it's".to_vec(),
        ..Request::default()
    };
    let link = |args: &[Value]| get(&site, &request, "get_pagenum_link", args);
    let escaped = link(&[Value::Int(2)]);
    assert_eq!(escaped, Ok(text("/?s=a&#038;b=it%27s&#038;paged=2")));
    assert_eq!(link(&[Value::Int(2), Value::Bool(true)]), escaped);
    assert_eq!(
        link(&[Value::Int(2), Value::Bool(false)]),
        Ok(text("/?s=a&b=it%27s&paged=2"))
    );
    assert_eq!(
        link(&[Value::Int(-3), Value::Int(0)]),
        link(&[Value::Int(1), Value::Int(0)])
    );
    assert_eq!(link(&[Value::Int(0)]), link(&[Value::Int(1)]));
    assert_eq!(link(&[]), Err(Unserved));
    // The commenter's cookies are not handed to a theme's tags.
    let commenter = get(&site, &request, "wp_get_current_commenter", &[]);
    assert_eq!(commenter, Err(Unserved));
    // The filter takes the link unescaped and the page as given.
    let (answered, fired) =
        hyscribe_testkit::hooks::recorded(&[("get_pagenum_link", text("/x?a=1&b=2"))], || {
            link(&[Value::Int(-3)])
        });
    assert_eq!(answered, Ok(text("/x?a=1&#038;b=2")));
    assert_eq!(fired[0].2, [Value::Int(-3)]);
}

/// `term_description( $id )`: a tag's description through the display
/// filters, empty for a term that is not there, an ID that is not positive
/// and text; none given is the queried term's.
#[test]
fn term_description_of_an_id() {
    let site = Fixture {
        tag: Some((7, b"A \"tag\" text")),
        ..Fixture::default()
    };
    let request = Request::default();
    let described = |args: &[Value]| get(&site, &request, "term_description", args);
    let shown = Ok(text("<p>A &#8220;tag&#8221; text</p>\n"));
    assert_eq!(described(&[Value::Int(7)]), shown);
    assert_eq!(described(&[text("7")]), shown);
    assert_eq!(described(&[Value::Int(7), Value::Null]), shown);
    for other in [Value::Int(8), Value::Int(-7), text("abc")] {
        assert_eq!(described(&[other]), Ok(text("")));
    }
    for queried in [Value::Int(0), Value::Bool(false), Value::Null, text("")] {
        assert_eq!(described(&[queried]), Ok(text("")));
    }
}

/// `get_categories()` hands its `search` and `exclude` to the term query,
/// and `exclude` goes unused with `include`.
#[test]
fn get_categories_passes_its_search_and_exclusions() {
    let site = Fixture::default();
    let request = Request::default();
    let args = |pairs: &[(&str, Value)]| {
        let pairs = pairs
            .iter()
            .map(|(key, value)| (Key::String(key.as_bytes().to_vec()), value.clone()));
        Value::Array(pairs.collect())
    };
    let ids = |ids: &[i64]| {
        let ids = ids.iter().enumerate();
        Value::Array(
            ids.map(|(at, id)| (Key::Int(at as i64), Value::Int(*id)))
                .collect(),
        )
    };
    let listed = get(
        &site,
        &request,
        "get_categories",
        &[args(&[("search", text("blu")), ("exclude", ids(&[1, 2]))])],
    );
    assert_eq!(listed, Ok(Value::Array(Vec::new())));
    let with_include = args(&[("include", ids(&[5])), ("exclude", ids(&[1]))]);
    get(&site, &request, "get_categories", &[with_include]).unwrap();
    let asked = site.asked.lock().unwrap();
    assert_eq!(asked[0].search.as_deref(), Some("blu"));
    assert_eq!(asked[0].exclude, [1, 2]);
    assert_eq!(asked[1].search, None);
    assert_eq!(
        (asked[1].include.clone(), asked[1].exclude.clone()),
        (vec![5], vec![])
    );
}

/// `single_term_title()` of a post format archive reads its term, and
/// `get_year_link()` and the others take a positive number only.
#[test]
fn format_titles_and_date_links_take_what_php_does() {
    let site = Fixture::default();
    let aside = Request {
        archive: Some(Archive::Term(
            Taxonomy::Format,
            Some(Term {
                name: b"Aside".to_vec(),
                ..Term::default()
            }),
        )),
        ..Request::default()
    };
    let title = |request: &Request| {
        let args = [text(""), Value::Bool(false)];
        get(&site, request, "single_term_title", &args)
    };
    assert_eq!(title(&aside), Ok(text("Aside")));
    assert_eq!(title(&Request::default()), Ok(Value::Null));
    let request = Request::default();
    let link = |name: &str, numbers: &[i64]| {
        let args: Vec<Value> = numbers.iter().copied().map(Value::Int).collect();
        get(&site, &request, name, &args)
    };
    assert_eq!(link("get_year_link", &[0]), Err(Unserved));
    assert_eq!(link("get_year_link", &[-5]), Err(Unserved));
    assert_eq!(link("get_month_link", &[2026, 0]), Err(Unserved));
    assert_eq!(link("get_day_link", &[2026, 3, 0]), Err(Unserved));
    assert!(link("get_year_link", &[1]).is_ok());
}

/// `set_url_scheme()` of the header's image: a scheme of word characters is
/// the request's, a protocol relative address `http`, and an address with no
/// scheme before `://` is left as it is.
#[test]
fn header_urls_take_the_request_scheme_as_php_does() {
    let theme = crate::theme::load("twentytwentyfive", None);
    let request = Request::default();
    let site = Fixture::default();
    let scope = Scope {
        theme: &theme,
        site: &site,
        request: &request,
        supports: &|_| false,
        menus: &[],
        sidebars: &[],
        theme_json: true,
        has_template: &|_| true,
        custom_background: &|| Ok(false),
        header: &|| None,
        mods: &|_, default| Ok(default),
    };
    let scheme = |url: &str| header::set_url_scheme(&scope, url.as_bytes());
    assert_eq!(scheme("ftp://x.test/a"), b"http://x.test/a");
    assert_eq!(scheme("//x.test/a"), b"http://x.test/a");
    assert_eq!(scheme("://x.test/a"), b"://x.test/a");
    assert_eq!(scheme("/a/b"), b"/a/b");
    assert_eq!(scheme(" x_1://y "), b"http://y");
}

/// `get_avatar()` takes a user ID as a number or as digits, no more than five
/// arguments, and `single_post_title()` and `single_term_title()` print only
/// for a display that is not empty.
#[test]
fn avatar_ids_and_title_displays_are_taken_as_php_does() {
    let site = Fixture::default();
    let request = Request::default();
    let avatar = |args: &[Value]| get(&site, &request, "get_avatar", args);
    assert!(avatar(&[Value::Int(5)]).is_ok());
    assert_eq!(avatar(&[text("5")]), avatar(&[Value::Int(5)]));
    assert_eq!(avatar(&[text("")]), Err(Unserved));
    assert_eq!(avatar(&[text("5x")]), Err(Unserved));
    let five = [
        Value::Int(5),
        Value::Int(96),
        text(""),
        text(""),
        Value::Null,
    ];
    assert!(avatar(&five).is_ok());
    let six = [five.to_vec(), vec![Value::Null]].concat();
    assert_eq!(avatar(&six), Err(Unserved));
    let theme = crate::theme::load("twentytwentyfive", None);
    let scope = Scope {
        theme: &theme,
        site: &site,
        request: &request,
        supports: &|_| false,
        menus: &[],
        sidebars: &[],
        theme_json: true,
        has_template: &|_| true,
        custom_background: &|| Ok(false),
        header: &|| None,
        mods: &|_, default| Ok(default),
    };
    let titled = Request {
        singular: true,
        posts: vec![Post {
            title: b"Hello".to_vec(),
            ..post(4, "post")
        }],
        archive: Some(Archive::Term(
            Taxonomy::Tag,
            Some(Term {
                name: b"Red".to_vec(),
                ..Term::default()
            }),
        )),
        ..Request::default()
    };
    let scope = Scope {
        request: &titled,
        ..scope
    };
    let tags = [
        ("single_post_title", "> Hello"),
        ("single_term_title", "> Red"),
    ];
    for (tag, shown) in tags {
        let print = |args: &[Value]| classic().print(&scope, (tag, args));
        let on = print(&[text("> "), Value::Bool(true)]);
        assert_eq!(on, Ok(shown.into()), "{tag}");
        // With a false display the tag answers a value, which a print gives.
        let off = print(&[text("> "), Value::Bool(false)]);
        assert_eq!(off, Ok(shown.into()), "{tag}");
        assert_eq!(print(&[text("> "), text("")]), Ok(shown.into()), "{tag}");
    }
}
