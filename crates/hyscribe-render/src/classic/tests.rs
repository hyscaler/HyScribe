// SPDX-License-Identifier: AGPL-3.0-or-later

//! The tags' own logic; `hyscribe-http`'s tests check every tag against
//! PHP's answers on the default install's pages (`reference/theme-tags`).

use std::collections::HashMap;

use hyscribe_model::{DateCount, Period, Post, PostQuery, Term, TermOfObject};
use hyscribe_phpser::{Key, lookup, parse_str};

use super::*;
use crate::site::PostTypeObject;
use crate::template::Renderer;

mod arguments;
mod bounds;
mod comment_lists;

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
    /// `home_url()`, empty for none.
    home: &'static [u8],
    /// The posts `get_post()` finds.
    posts: Vec<Post>,
    /// The users `get_userdata()` finds.
    users: Vec<hyscribe_model::User>,
    /// The terms of each taxonomy, which `get_term()` and a query by slug or
    /// name find.
    terms: Vec<(&'static str, Term)>,
    /// The approved comments `comments_template()` finds, of any post.
    comments: Vec<hyscribe_model::Comment>,
    /// The taxonomies of extensions.
    taxonomies: Vec<crate::types::Taxonomy>,
    /// Whether the page answers a Customizer preview.
    preview: bool,
    /// Whether the preview refreshes parts of the page.
    refreshes: bool,
}

impl crate::site::Previewing for Fixture {
    fn menu(&self, _: &str, _: &Value) {}
    fn sidebar(&self, _: &[u8]) {}
    fn widget(&self, _: &[u8]) {}
    fn begins(&self, _: &[u8]) -> (i64, bool) {
        (2, true)
    }
    fn only(&self, _: &[u8]) -> Option<Vec<u8>> {
        None
    }
}

impl Site for Fixture {
    fn previewing(&self) -> Option<&dyn crate::site::Previewing> {
        self.refreshes.then_some(self)
    }

    fn taxonomies(&self) -> &[crate::types::Taxonomy] {
        &self.taxonomies
    }

    fn customize_preview(&self) -> bool {
        self.preview
    }

    fn enqueue_extension_assets(&self, styles: &[String], scripts: &[String], modules: &[String]) {
        let call = [styles.to_vec(), scripts.to_vec(), modules.to_vec()];
        self.enqueued.lock().unwrap().push(call);
    }

    fn multi_author(&self) -> bool {
        self.multi
    }

    fn term_query(&self, query: &hyscribe_model::TermQuery) -> Vec<Term> {
        self.asked.lock().unwrap().push(query.clone());
        let among = |given: &[Vec<u8>], own: &Vec<u8>| given.is_empty() || given.contains(own);
        let by = |term: &Term| among(&query.slugs, &term.slug) && among(&query.names, &term.name);
        let own = self.terms.iter();
        own.filter(|(taxonomy, term)| *taxonomy == query.taxonomy && by(term))
            .map(|(_, term)| term.clone())
            .collect()
    }

    fn term(&self, id: u64, taxonomy: &str) -> Option<Term> {
        let own = self.terms.iter();
        if let Some((_, term)) = own
            .clone()
            .find(|(own, term)| *own == taxonomy && term.id == id)
        {
            return Some(term.clone());
        }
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
        self.home.to_vec()
    }

    fn post(&self, id: u64) -> Option<Post> {
        self.posts.iter().find(|post| post.id == id).cloned()
    }

    fn comments(&self, post: u64) -> Vec<hyscribe_model::Comment> {
        let own = self.comments.iter();
        own.filter(|comment| comment.post_id == post)
            .cloned()
            .collect()
    }

    fn user(&self, id: u64) -> Option<hyscribe_model::User> {
        self.users.iter().find(|user| user.id == id).cloned()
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

mod archive_tags;
mod comment_tags;
mod header_tags;
mod plugin_tags;
mod unserved;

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

/// A rendering's own global post is set up, in the loop as it says.
#[test]
fn a_post_is_set_up_in_the_loop_or_out_of_it() {
    let mut page = classic();
    assert!(!page.set_up);
    page.set_up_post(true);
    assert!(page.set_up && page.in_the_loop());
    page.set_up_post(false);
    assert!(page.set_up && !page.in_the_loop());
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
    for (name, json) in [("wp_is_json_request", true), ("$is_IE", false)] {
        let agent = crate::site::Agent { json, ie: !json };
        let asking = Request {
            agent,
            ..Request::default()
        };
        assert!(is(&site, &asking, name, &[]), "{name}");
        assert!(!is(&site, &front, name, &[]), "{name}");
        let given = conditional(&site, &asking, name, &[text("a")]);
        assert_eq!(given, Err(Unserved), "{name}");
    }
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

/// `is_author()` names the archive's user by its ID or nicename.
#[test]
fn an_author_archive_is_asked_by_name() {
    let site = Fixture::default();
    let user = hyscribe_model::User {
        id: 7,
        nicename: b"ann".to_vec(),
        ..Default::default()
    };
    let of = |user| Request {
        archive: Some(Archive::Author(7, user)),
        ..Request::default()
    };
    let is = |request: &Request, args: &[Value]| conditional(&site, request, "is_author", args);
    assert!(site.nickname(7).is_empty());
    let ann = of(Some(user));
    for named in [
        &[][..],
        &[Value::Int(7)],
        &[text("ann")],
        &[array_of(vec![text("x"), text("7")])],
    ] {
        assert_eq!(is(&ann, named), Ok(true), "{named:?}");
    }
    assert_eq!(is(&ann, &[text("bob")]), Ok(false));
    assert_eq!(is(&of(None), &[]), Ok(true));
    assert_eq!(is(&of(None), &[Value::Int(7)]), Ok(false));
    assert_eq!(is(&Request::default(), &[]), Ok(false));
}

/// The classes of `body_class()` as `preg_split( '#\s+#' )` leaves them.
#[test]
fn body_classes_are_split_at_blanks() {
    let of = |given: &Value| -> Vec<String> {
        let classes = given_classes(Some(given)).into_iter();
        classes
            .map(|class| String::from_utf8(class).unwrap())
            .collect()
    };
    assert_eq!(of(&text("a  b\tc\u{b}d")), ["a", "b", "c", "d"]);
    assert_eq!(of(&text("  a ")), ["", "a", ""]);
    assert_eq!(of(&array_of(vec![text("a b"), text("c")])), ["a b", "c"]);
    assert_eq!(of(&text("0")), [""; 0]);
    assert!(given_classes(None).is_empty());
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
        global: None,
        has_template: &|_| true,
        custom_background: &|| Ok(false),
        header: &|| None,
        default_headers: &[],
        mods: &|_, default| Ok(default),
    };
    classic().is(&scope, name, args)
}

/// What the client is, by the header WordPress reads and by PHP's global.
#[test]
fn the_client_is_told_by_its_request() {
    let site = Fixture::default();
    for (json, ie) in [(false, true), (true, false)] {
        let mut request = Request::default();
        (request.agent.json, request.agent.ie) = (json, ie);
        let is = |name| conditional(&site, &request, name, &[]);
        assert_eq!(is("wp_is_json_request"), Ok(json));
        assert_eq!(is("$is_IE"), Ok(ie));
    }
}

/// A preview marks the ends of a sidebar with no widgets, where the theme
/// has them refreshed.
#[test]
fn a_preview_marks_the_ends_of_an_empty_sidebar() {
    let site = Fixture {
        refreshes: true,
        ..Fixture::default()
    };
    let printed = |supported| {
        on_page(&site, Vec::new(), (&|_| supported, false), |page, scope| {
            page.dynamic_sidebar(scope, &text("side"))
        })
    };
    let ends = "\n<!--dynamic_sidebar_before:side:2-->\n\n<!--dynamic_sidebar_after:side:2-->\n";
    assert_eq!(printed(true), Ok(ends.into()));
    assert_eq!(printed(false), Ok(Vec::new()));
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
            global: None,
            has_template: &|_| true,
            custom_background: &|| Ok(false),
            header: &|| None,
            default_headers: &[],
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
        global: None,
        has_template: &|_| true,
        custom_background: &|| Ok(false),
        header: &|| None,
        default_headers: &[],
        mods: &|_, default| Ok(default),
    };
    let mut page = classic();
    let print = |page: &mut Classic, name: &str, args: &[Value]| page.print(&scope, (name, args));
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
            global: None,
            has_template: &|_| true,
            custom_background: background,
            header: &|| None,
            default_headers: &[],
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
            global: None,
            has_template: &|_| true,
            custom_background: &|| Ok(false),
            header: &|| None,
            default_headers: &[],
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
    let robots = Request {
        robots: true,
        ..Request::default()
    };
    let favicon = Request {
        favicon: true,
        ..Request::default()
    };
    let trackback = Request {
        trackback: true,
        ..Request::default()
    };
    for (at, tag) in ["is_robots", "is_favicon", "is_trackback"]
        .iter()
        .enumerate()
    {
        let held = [&robots, &favicon, &trackback].map(|request| is(request, tag, &[]));
        assert_eq!(held, [0, 1, 2].map(|of| Ok(of == at)), "{tag}");
    }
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
        global: None,
        has_template: &|_| true,
        custom_background: &|| Ok(false),
        header: &|| None,
        default_headers: &[],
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
        global: None,
        has_template: &|_| files,
        custom_background: &|| Ok(false),
        header: &|| None,
        default_headers: &[],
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
    let previewed = Fixture {
        preview: true,
        ..site
    };
    for (viewer, link) in [(&Fixture::default(), Value::Null), (&previewed, text(""))] {
        let answers = on_page(
            viewer,
            vec![post(1, "post")],
            (&|_| false, true),
            |page, scope| {
                let printed = page.print(scope, ("edit_post_link", &[]));
                (printed, page.get(scope, "get_edit_post_link", &[]))
            },
        );
        assert_eq!(answers, (Ok(Vec::new()), Ok(link)));
    }
    let site = previewed;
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

/// `post_class()` checks the password cookie within the request's cap, which
/// the page's renderers share: past [`hyscribe_auth::postpass::MAX_CHECKS`]
/// passwords, even the one the cookie holds asks for itself.
#[test]
fn post_class_checks_passwords_within_the_request_s_cap() {
    let max = hyscribe_auth::postpass::MAX_CHECKS;
    let locked = |id: usize, password: &str| Post {
        password: password.into(),
        ..post(id as u64 + 1, "post")
    };
    let mut posts: Vec<Post> = (0..max).map(|id| locked(id, &format!("pw{id}"))).collect();
    posts.push(locked(max, "open"));
    let classes = |posts: Vec<Post>| {
        let request = Request {
            posts,
            postpass: Some(hyscribe_auth::postpass::hash_post_password_with(
                b"open", [7; 6],
            )),
            ..Request::default()
        };
        let theme = crate::theme::load("twentytwentyfive", None);
        let site = Fixture::default();
        let scope = Scope {
            theme: &theme,
            site: &site,
            request: &request,
            supports: &|_| true,
            menus: &[],
            sidebars: &[],
            global: None,
            has_template: &|_| false,
            custom_background: &|| Ok(false),
            header: &|| None,
            default_headers: &[],
            mods: &|_, default| Ok(default),
        };
        let mut page = classic();
        let mut asked = Vec::new();
        while page.have_posts(&request) {
            page.the_post();
            let printed = page.print(&scope, ("post_class", &[])).unwrap();
            asked.push(
                String::from_utf8(printed)
                    .unwrap()
                    .contains("post-password-required"),
            );
            let renderer = page.renderer(&scope, &request.posts[0]);
            assert!(std::sync::Arc::ptr_eq(
                &renderer.context.cookie_checks,
                &page.cookie_checks
            ));
        }
        asked
    };
    assert_eq!(classes(posts.clone()), vec![true; max + 1]);
    // The cookie's own password opens its post while under the cap.
    posts.rotate_right(1);
    let mut opened = vec![true; max + 1];
    opened[0] = false;
    assert_eq!(classes(posts), opened);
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

/// A classic theme's content takes that theme's layout, without the block
/// theme's gap; its rules and filters are kept for the footer, and the next
/// post's classes count on from them, in the loop or rendered on its own.
#[test]
fn the_content_s_block_supports_are_kept_for_the_footer() {
    let global = crate::theme::classic_global_styles((None, None), None, &|_| Value::Bool(false));
    let theme = crate::theme::load("twentytwentyfive", None);
    let content = concat!(
        "<!-- wp:columns --><div class=\"wp-block-columns\"><!-- wp:column -->",
        "<div class=\"wp-block-column\"></div><!-- /wp:column --></div><!-- /wp:columns -->",
        "<!-- wp:group {\"style\":{\"elements\":{\"link\":{\"color\":{\"text\":\"#ff0000\"}}}}} -->",
        "<div class=\"wp-block-group\">x</div><!-- /wp:group -->",
        "<!-- wp:image {\"style\":{\"color\":{\"duotone\":\"unset\"}}} -->",
        "<figure class=\"wp-block-image\"><img src=\"a.png\" alt=\"\"/></figure><!-- /wp:image -->",
    );
    let written = Post {
        content: content.into(),
        ..post(1, "post")
    };
    let site = Fixture::default();
    let request = Request {
        posts: vec![written.clone()],
        ..Request::default()
    };
    let scope = Scope {
        theme: &theme,
        site: &site,
        request: &request,
        supports: &|_| false,
        menus: &[],
        sidebars: &[],
        global: Some(&global),
        has_template: &|_| false,
        custom_background: &|| Ok(false),
        header: &|| None,
        default_headers: &[],
        mods: &|_, default| Ok(default),
    };
    let mut page = classic();
    let none = page.block_supports();
    assert_eq!((none.rules, none.duotone), (String::new(), Vec::new()));
    page.the_post();
    let first = page.print(&scope, ("the_content", &[])).unwrap();
    let mut rendering = Rendering::new(&theme, &site, &request);
    page.resume(&mut rendering, &global);
    let second = rendering.the_content(&written);
    page.keep(&rendering);
    for (at, html) in [(1, first), (2, second)] {
        let html = String::from_utf8(html).unwrap();
        for class in [
            "wp-container-core-columns-is-layout-8f761849".to_string(),
            format!("wp-elements-{at}"),
            "wp-block-group__inner-container".into(),
            format!("wp-duotone-unset-{at}"),
        ] {
            assert!(html.contains(&class), "{class} in {html}");
        }
    }
    let kept = page.block_supports();
    assert_eq!(
        kept.rules,
        ".wp-container-core-columns-is-layout-8f761849{flex-wrap:nowrap;}\
         .wp-elements-1 a:where(:not(.wp-element-button)){color:#ff0000;}\
         .wp-elements-2 a:where(:not(.wp-element-button)){color:#ff0000;}"
    );
    let filters = [1, 2].map(|at| {
        format!(
            ".wp-duotone-unset-{at}.wp-block-image img, .wp-duotone-unset-{at}.wp-block-image \
             .components-placeholder{{filter:unset;}}"
        )
    });
    assert_eq!(kept.duotone, [filters.concat()]);
    assert!(kept.svgs.is_empty());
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
    // The second argument, `$deprecated`, changes nothing.
    assert_eq!(
        call("is_email", &[text("a@b.co"), Value::Bool(true)]),
        Some(Ok(text("a@b.co")))
    );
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
        Value::String(vec![b'1', 0xff]),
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
    let text_bytes = |text: &str| text.as_bytes().to_vec();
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
            global: None,
            has_template: &|_| true,
            custom_background: &|| Ok(false),
            header: &|| None,
            default_headers: &[],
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
    // Printed, the tags show their link unless `echo` is false.
    let shown = |name: &str, args: &[Value]| {
        let scope = Scope {
            theme: &theme,
            site: &visitor,
            request: &request,
            supports: &|_| false,
            menus: &[],
            sidebars: &[],
            has_template: &|_| true,
            custom_background: &|| Ok(false),
            header: &|| None,
            default_headers: &[],
            mods: &|_, default| Ok(default),
            global: None,
        };
        classic().print(&scope, (name, args))
    };
    assert_eq!(
        shown("wp_loginout", &[]),
        Ok(text_bytes(
            "<a href=\"http://s.test/wp-login.php\">Log in</a>"
        ))
    );
    assert_eq!(
        shown("wp_loginout", &[text(""), quiet.clone()]),
        Ok(Vec::new())
    );
    assert_eq!(
        shown("wp_register", &[]),
        Ok(text_bytes(
            "<li><a href=\"http://s.test/wp-login.php?action=register\">Register</a></li>"
        ))
    );
    assert_eq!(
        shown("wp_register", &[text(""), text(""), quiet.clone()]),
        Ok(Vec::new())
    );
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
            global: None,
            has_template: &|_| true,
            custom_background: &|| Ok(false),
            header: &|| None,
            default_headers: &[],
            mods: &|_, default| Ok(default),
        };
        classic().is(&scope, "is_user_logged_in", &[])
    };
    assert_eq!(scope_is(&visitor), Ok(false));
    assert_eq!(scope_is(&member), Ok(true));
}

/// A site with a header photo and video in its library, previewed or not.
struct Library {
    preview: bool,
    meta: &'static [u8],
}

impl Site for Library {
    fn option(&self, name: &str) -> Option<Vec<u8>> {
        (name == "siteurl").then(|| b"http://s.test".to_vec())
    }
    fn home_url(&self) -> Vec<u8> {
        b"http://s.test".to_vec()
    }
    fn post(&self, id: u64) -> Option<Post> {
        (id == 5).then(|| Post {
            id,
            post_type: "attachment".into(),
            status: "publish".into(),
            ..Post::default()
        })
    }
    fn post_terms(&self, _: u64, _: &str) -> Vec<Term> {
        Vec::new()
    }
    fn post_meta(&self, id: u64, key: &str) -> Option<Vec<u8>> {
        match (id, key) {
            (5, "_wp_attachment_image_alt") => Some(b"A \"b\"".to_vec()),
            (5, "_wp_attachment_metadata") => Some(self.meta.to_vec()),
            _ => None,
        }
    }
    fn query(&self, _: &hyscribe_model::PostQuery) -> Vec<Post> {
        Vec::new()
    }
    fn customize_preview(&self) -> bool {
        self.preview
    }
}

const PHOTO: &[u8] = br#"a:4:{s:5:"width";i:900;s:6:"height";i:600;s:4:"file";s:5:"a.jpg";s:5:"sizes";a:1:{s:6:"medium";a:4:{s:4:"file";s:13:"a-300x200.jpg";s:5:"width";i:300;s:6:"height";i:200;s:9:"mime-type";s:10:"image/jpeg";}}}"#;

/// The header of a site with a media library, on the front page or not: the
/// photo's own text and sizes, the video's settings and, in the Customizer's
/// preview, the containers with nothing in them.
#[test]
fn header_tags_read_the_library_and_the_preview() {
    let theme = crate::theme::load("twentytwentyfive", None);
    let run = |site: &Library, mods: &[(&str, Value)], name: &str| {
        let request = Request::default();
        let key = |name: &str| Key::String(name.as_bytes().to_vec());
        let support = vec![
            (key("video"), Value::Bool(true)),
            (key("video-active-callback"), text("")),
            (key("width"), Value::Int(900)),
            (key("height"), Value::Int(600)),
        ];
        let read = |name: &str, default: Value| {
            let held = mods.iter().find(|(known, _)| *known == name);
            Ok(held.map_or(default, |(_, value)| value.clone()))
        };
        let scope = Scope {
            theme: &theme,
            site,
            request: &request,
            supports: &|_| true,
            menus: &[],
            sidebars: &[],
            has_template: &|_| true,
            custom_background: &|| Ok(false),
            header: &|| Some(support.clone()),
            default_headers: &[],
            mods: &read,
            global: None,
        };
        let mut page = classic();
        if name == "is_customize_preview" {
            return page.is(&scope, name, &[]).map(Value::Bool);
        }
        page.get(&scope, name, &[])
    };
    let library = |preview, meta| Library { preview, meta };
    let (stored, previewed) = (library(false, PHOTO), library(true, PHOTO));
    let photo = |id: i64| {
        let data = [
            (Key::String(b"attachment_id".to_vec()), Value::Int(id)),
            (Key::String(b"width".to_vec()), Value::Int(900)),
        ];
        [
            (
                "header_image",
                text("http://s.test/wp-content/uploads/a.jpg"),
            ),
            ("header_image_data", Value::Array(data.to_vec())),
        ]
    };
    let image = |srcset: &str, alt: &str| {
        format!(
            "<img src=\"http://s.test/wp-content/uploads/a.jpg\" width=\"900\" height=\"600\" alt=\"{alt}\"{srcset} decoding=\"async\" fetchpriority=\"high\" />"
        )
    };
    let sizes = " srcset=\"http://s.test/wp-content/uploads/a.jpg 900w, http://s.test/wp-content/uploads/a-300x200.jpg 300w\" sizes=\"(max-width: 900px) 100vw, 900px\"";
    let tag = "get_header_image_tag";
    let quoted = "A &quot;b&quot;";
    assert_eq!(
        run(&stored, &photo(5), tag),
        Ok(text(&image(sizes, quoted)))
    );
    // The `sizes` is what `wp_calculate_image_sizes` answers, and none leaves
    // the image without a `srcset`.
    let sized = |answer: Value| {
        let answers = [("wp_calculate_image_sizes", answer)];
        let (html, fired) =
            hyscribe_testkit::hooks::recorded(&answers, || run(&stored, &photo(5), tag));
        let args = fired
            .into_iter()
            .find(|f| f.0 == "wp_calculate_image_sizes");
        (html, args.map(|args| args.2[3].clone()))
    };
    let (html, id) = sized(text("50vw"));
    let wanted = sizes.replace("(max-width: 900px) 100vw, 900px", "50vw");
    assert_eq!(
        (html, id),
        (Ok(text(&image(&wanted, quoted))), Some(Value::Int(5)))
    );
    assert_eq!(sized(Value::Bool(false)).0, Ok(text(&image("", quoted))));
    // No sizes, no metadata that reads, and no attachment.
    for meta in [&b"a:1:{s:4:\"file\";s:5:\"a.jpg\";}"[..], b"a:broken"] {
        let site = library(false, meta);
        assert_eq!(run(&site, &photo(5), tag), Ok(text(&image("", quoted))));
    }
    assert_eq!(run(&stored, &photo(0), tag), Ok(text(&image("", ""))));
    assert_eq!(run(&stored, &photo(6), tag), Ok(text(&image("", ""))));

    let empty = "<div id=\"wp-custom-header\" class=\"wp-custom-header\"></div>";
    let markup = "get_custom_header_markup";
    assert_eq!(run(&stored, &[], markup), Ok(text("")));
    assert_eq!(run(&previewed, &[], markup), Ok(text(empty)));
    let video = |url: &str| [("external_header_video", text(url))];
    let movie = video("http://s.test/v.mp4");
    assert_eq!(run(&stored, &movie, markup), Ok(text(empty)));
    let settings = |site: &Library, mods: &[(&str, Value)]| {
        let settings = run(site, mods, "get_header_video_settings").unwrap();
        let json = hyscribe_phpser::json_encode_localized(&settings).unwrap();
        String::from_utf8(json).unwrap()
    };
    assert_eq!(
        settings(&stored, &movie),
        r#"{"mimeType":"video/mp4","posterUrl":false,"videoUrl":"http://s.test/v.mp4","width":900,"height":600,"minWidth":900,"minHeight":500,"l10n":{"pause":"Pause","play":"Play","pauseSpeak":"Video is paused.","playSpeak":"Video is playing."}}"#
    );
    let youtube = settings(&stored, &video("https://youtu.be/x"));
    assert!(youtube.starts_with(r#"{"mimeType":"video/x-youtube","#));
    let none = settings(&stored, &[]);
    assert!(none.starts_with(r#"{"mimeType":"","posterUrl":false,"videoUrl":false,"#));

    let logo = "get_custom_logo";
    assert_eq!(run(&stored, &[], logo), Ok(text("")));
    assert_eq!(
        run(&previewed, &[], logo),
        Ok(text(
            "<a href=\"http://s.test/\" class=\"custom-logo-link\" style=\"display:none;\"><img class=\"custom-logo\" alt=\"\" /></a>"
        ))
    );
    for (site, answer) in [(&stored, false), (&previewed, true)] {
        let asked = run(site, &[], "is_customize_preview");
        assert_eq!(asked, Ok(Value::Bool(answer)));
    }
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
            global: None,
            has_template: &|_| true,
            custom_background: &|| Ok(false),
            header: &header,
            default_headers: &[],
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
    // Without an uploaded image a random one is empty, and a default image
    // that is no pattern of the theme's directories is not served.
    let upload = [("header_image", text("random-uploaded-image"))];
    assert_eq!(said(run(plain.clone(), &upload, "get_header_image").1), "");
    let themed = Some(support(&[("default-image", text("%3$s/h.jpg"))]));
    assert_eq!(run(themed, &[], "get_custom_header").1, Err(Unserved));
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
    let empty = "<div id=\"wp-custom-header\" class=\"wp-custom-header\"></div>";
    assert_eq!(
        is_text(run(front, &url, "the_custom_header_markup").0),
        empty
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
        global: None,
        has_template: &|_| true,
        custom_background: &|| Ok(false),
        header: &|| None,
        default_headers: &[],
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

/// `$object->$name`.
fn property<'a>(object: &'a Value, name: &str) -> Option<&'a Value> {
    match object {
        Value::Object { properties, .. } => lookup(properties, name),
        _ => None,
    }
}

/// A site with uploaded header images, 1 to 3 and 9 of the theme `child`,
/// where 9 belongs to a private post.
struct Uploads {
    images: Vec<u64>,
}

impl Site for Uploads {
    fn option(&self, name: &str) -> Option<Vec<u8>> {
        (name == "siteurl").then(|| b"http://s.test".to_vec())
    }

    fn home_url(&self) -> Vec<u8> {
        Vec::new()
    }

    fn post(&self, id: u64) -> Option<Post> {
        let image = Post {
            status: "inherit".into(),
            parent: if id == 9 { 90 } else { 0 },
            ..post(id, "attachment")
        };
        match id {
            90 => Some(Post {
                status: "private".into(),
                ..post(90, "post")
            }),
            1..=9 => Some(image),
            _ => None,
        }
    }

    fn post_terms(&self, _: u64, _: &str) -> Vec<Term> {
        Vec::new()
    }

    fn post_meta(&self, id: u64, key: &str) -> Option<Vec<u8>> {
        match key {
            "_wp_attached_file" => Some(format!("h{id}.jpg").into_bytes()),
            "_wp_attachment_image_alt" if id != 2 => Some(b" A \"b\" ".to_vec()),
            "_wp_attachment_metadata" if id != 2 => {
                let size =
                    "a:3:{s:4:\"file\";s:7:\"h-9.jpg\";s:5:\"width\";i:9;s:6:\"height\";i:3;}";
                let (file, sizes) = ("s:4:\"file\";s:6:\"h1.jpg\";", "s:5:\"sizes\";");
                let sides = "s:5:\"width\";i:90;s:6:\"height\";i:30;";
                Some(format!("a:4:{{{sides}{file}{sizes}a:1:{{s:1:\"m\";{size}}}}}").into_bytes())
            }
            _ => None,
        }
    }

    fn query(&self, query: &PostQuery) -> Vec<Post> {
        use hyscribe_model::{MetaCompare, MetaTest};
        let clause = query.meta.as_ref().unwrap().first_order()[0];
        assert_eq!(clause.key, "_wp_attachment_is_custom_header");
        let of_theme = MetaTest::Is(MetaCompare::Equal, "child".into());
        assert_eq!((&clause.test, query.limit), (&of_theme, u32::MAX));
        assert_eq!(query.post_types, ["attachment"]);
        assert_eq!(query.statuses[0].status, "inherit");
        self.images.iter().filter_map(|id| self.post(*id)).collect()
    }
}

/// Names and their values.
type Pairs<'a> = &'a [(&'a str, Value)];

/// What `run` makes of a page of the theme `child` over `images`, the mods
/// and the default headers registered.
fn with_headers<R>(
    images: &[u64],
    (support, mods): (Pairs<'_>, Pairs<'_>),
    registered: &Value,
    run: impl FnOnce(&mut Classic, &Scope<'_>) -> R,
) -> R {
    let theme = crate::theme::load("twentytwentyfive", None);
    let site = Uploads {
        images: images.to_vec(),
    };
    let request = Request::default();
    let support = map_of(support);
    let mods = map_of(mods);
    let scope = Scope {
        theme: &theme,
        site: &site,
        request: &request,
        supports: &|_| false,
        menus: &[],
        sidebars: &[],
        global: None,
        has_template: &|_| true,
        custom_background: &|| Ok(false),
        header: &|| support.as_array().map(<[_]>::to_vec),
        default_headers: registered.as_array().unwrap(),
        mods: &|name, default| Ok(mods.get_str(name).cloned().unwrap_or(default)),
    };
    run(&mut Classic::new(("parent", "child")), &scope)
}

/// A random uploaded header is one of the theme's a visitor sees, each at
/// times, and the first picked stays for the page.
#[test]
fn a_random_uploaded_header_is_one_a_visitor_sees() {
    let mods = [("header_image", text("random-uploaded-image"))];
    let picked = |images: &[u64]| {
        with_headers(images, (&[], &mods), &map_of(&[]), |page, scope| {
            let first = page.get(scope, "get_header_image", &[]).unwrap();
            for _ in 0..8 {
                assert_eq!(page.get(scope, "get_header_image", &[]).unwrap(), first);
            }
            let header = page.get(scope, "get_custom_header", &[]).unwrap();
            let id = property(&header, "attachment_id").map(Value::to_int);
            (String::from_utf8(first.to_php_string()).unwrap(), id)
        })
    };
    let mut seen = std::collections::BTreeSet::new();
    for _ in 0..200 {
        seen.insert(picked(&[1, 9, 2, 3]));
    }
    let own = |id: i64| {
        (
            format!("http://s.test/wp-content/uploads/h{id}.jpg"),
            Some(id),
        )
    };
    assert_eq!(
        seen.into_iter().collect::<Vec<_>>(),
        [own(1), own(2), own(3)]
    );
    assert_eq!(picked(&[9]), (String::new(), None));
    assert_eq!(picked(&[]), (String::new(), None));
    // What is stored of an image, and what is not.
    let header = |id: u64| {
        with_headers(&[id], (&[], &mods), &map_of(&[]), |page, scope| {
            page.get(scope, "get_custom_header", &[]).unwrap()
        })
    };
    let field = |header: &Value, name: &str| property(header, name).cloned();
    assert_eq!(field(&header(1), "width"), Some(Value::Int(90)));
    assert_eq!(field(&header(1), "alt_text"), Some(text(" A \"b\" ")));
    assert_eq!(field(&header(2), "alt_text"), Some(text("")));
    assert_eq!(field(&header(2), "attachment_parent"), Some(text("")));
}

/// A random header of the default ones is one of those registered.
#[test]
fn a_random_default_header_is_one_registered() {
    let registered = map_of(&[
        ("a", map_of(&[("url", text("%s/a.jpg"))])),
        (
            "b",
            map_of(&[
                ("url", text("%2$s/b.jpg")),
                ("thumbnail_url", text("%2$s/t.jpg")),
            ]),
        ),
    ]);
    let mods = [("header_image", text("random-default-image"))];
    let mut seen = std::collections::BTreeSet::new();
    for _ in 0..200 {
        let url = with_headers(&[], (&[], &mods), &registered, |page, scope| {
            page.get(scope, "get_header_image", &[]).unwrap()
        });
        seen.insert(String::from_utf8(url.to_php_string()).unwrap());
    }
    let themes = "http://s.test/wp-content/themes";
    let both = [
        format!("{themes}/child/b.jpg"),
        format!("{themes}/parent/a.jpg"),
    ];
    assert_eq!(seen.into_iter().collect::<Vec<_>>(), both);
    // One whose address is no pattern of the directories is not served.
    let wrong = map_of(&[("a", map_of(&[("url", text("%d/a.jpg"))]))]);
    let answer = with_headers(&[], (&[], &mods), &wrong, |page, scope| {
        page.get(scope, "get_header_image", &[])
    });
    assert_eq!(answer, Err(Unserved));
}

/// The text and sizes of a header image of the media library, those of an
/// image a visitor does not see left out.
#[test]
fn a_header_image_has_its_attachment_s_text_and_sizes_if_seen() {
    let tag = |id: Value| {
        let data = map_of(&[
            ("attachment_id", id),
            ("width", Value::Int(90)),
            ("height", Value::Int(30)),
        ]);
        let mods = [
            (
                "header_image",
                text("http://s.test/wp-content/uploads/h1.jpg"),
            ),
            ("header_image_data", data),
        ];
        with_headers(&[], (&[], &mods), &map_of(&[]), |page, scope| {
            page.get(scope, "get_header_image_tag", &[]).unwrap()
        })
    };
    let shown = |more: &str| {
        text(&format!(
            "<img src=\"http://s.test/wp-content/uploads/h1.jpg\" width=\"90\" height=\"30\" {more} decoding=\"async\" />"
        ))
    };
    let uploads = "http://s.test/wp-content/uploads";
    let full = shown(&format!(
        "alt=\" A &quot;b&quot; \" srcset=\"{uploads}/h1.jpg 90w, {uploads}/h-9.jpg 9w\" sizes=\"(max-width: 90px) 100vw, 90px\""
    ));
    assert_eq!(tag(Value::Int(1)), full);
    let answer = map_of(&[("loading", Value::Bool(false)), ("decoding", text("async"))]);
    let (html, fired) = hyscribe_testkit::hooks::recorded(
        &[("wp_get_loading_optimization_attributes", answer)],
        || tag(Value::Int(1)),
    );
    assert_eq!(html, full);
    let calls = fired
        .iter()
        .filter(|call| call.0 == "wp_min_priority_img_pixels");
    assert_eq!(calls.count(), 2);
    let pre = fired
        .iter()
        .find(|call| call.0 == "pre_wp_get_loading_optimization_attributes")
        .unwrap();
    assert_eq!(pre.2[2], text("get_header_image_tag"));
    assert_eq!(pre.2[1].get_str("height"), Some(&Value::Int(30)));
    assert_eq!(tag(Value::Int(9)), shown("alt=\"\""));
    assert_eq!(tag(Value::Int(-1)), shown("alt=\"\""));
}

/// A header video's settings are kept once for each markup printed, the
/// type by the address.
#[test]
fn a_header_video_s_settings_are_kept_for_its_script() {
    let support = [
        ("video", Value::Bool(true)),
        ("video-active-callback", text("")),
    ];
    let settings = |url: &str| {
        let mods = [("external_header_video", text(url))];
        with_headers(&[], (&support, &mods), &map_of(&[]), |page, scope| {
            let settings = page.get(scope, "get_header_video_settings", &[]).unwrap();
            assert_eq!(page.take_header_videos(), []);
            page.print(scope, ("the_custom_header_markup", &[]))
                .unwrap();
            assert_eq!(page.take_header_videos(), std::slice::from_ref(&settings));
            assert_eq!(page.take_header_videos(), []);
            settings.get_str("mimeType").unwrap().clone()
        })
    };
    let youtube = text("video/x-youtube");
    assert_eq!(settings("http://www.youtube.com/watch?v=a"), youtube);
    assert_eq!(settings("http://youtu.be/a"), youtube);
    assert_eq!(settings("http://youtube.com/embed/a"), text(""));
    assert_eq!(settings("http://x.test/youtu.be/"), text(""));
    assert_eq!(settings("http://x.test/a.mp4"), text("video/mp4"));
    assert!(header::on_youtube(b"https://youtu.be/a"));
    assert!(!header::on_youtube(b"ftp://youtu.be/a"));
}

/// `paginate_links( $given )` as a list, over a base of its own.
fn page_links(given: &[(&str, Value)]) -> Result<Vec<String>, Unserved> {
    let mut all = vec![("base", text("/%_%")), ("format", text("p/%#%"))];
    all.extend(given.iter().cloned());
    let named = |(name, value): (&str, Value)| (Key::String(name.into()), value);
    let given = Value::Array(all.into_iter().map(named).collect());
    let args = navigation::parsed(
        Some(&given),
        &navigation::paginate_defaults("Previous", "Next"),
    )?;
    let site = Fixture::default();
    let links = on_page(
        &site,
        vec![post(1, "post")],
        (&|_| false, true),
        |_, scope| {
            let paging = navigation::main_paging(scope, &args)?;
            navigation::paginate_links(&args, &paging)
        },
    )?;
    let lossy = |link: Vec<u8>| String::from_utf8_lossy(&link).into_owned();
    Ok(links.into_iter().map(lossy).collect())
}

/// Only the numbers that print are visited, whatever the total and the sizes.
#[test]
fn a_huge_total_costs_no_more_than_its_links() {
    let int = Value::Int;
    let max = i64::MAX;
    let links = page_links(&[("total", int(max)), ("current", int(max - 5))]).unwrap();
    let numbers = links
        .iter()
        .filter(|link| link.contains("\"page-numbers\""));
    assert_eq!(numbers.count(), 6);
    assert_eq!(links.len(), 11);
    assert!(links[1].contains("href=\"/\">1</a>"), "{links:?}");
    assert!(links[2].contains("dots") && links[7].contains(",804</a>"));
    assert!(links[9].contains(",807</a>"), "{links:?}");
    let last = page_links(&[("total", int(max)), ("current", int(max))]).unwrap();
    assert!(last.last().unwrap().contains("current"), "{last:?}");
    let none = page_links(&[("total", int(max)), ("current", int(i64::MIN))]).unwrap();
    assert_eq!(none.len(), 4);
    for size in ["end_size", "mid_size"] {
        let few = page_links(&[("total", int(4)), ("current", int(2)), (size, int(max))]);
        assert_eq!(few.unwrap().len(), 6, "{size}");
    }
}

/// Links past the bound are refused before any is made: too many of them,
/// with many added arguments, or too long.
#[test]
fn too_many_page_links_are_refused() {
    let int = Value::Int;
    let all = ("show_all", Value::Bool(true));
    let show = |total: i64, more: &[(&str, Value)]| {
        let mut given = vec![("total", int(total)), all.clone()];
        given.extend(more.iter().cloned());
        page_links(&given).map(|links| links.len())
    };
    assert_eq!(show(2000, &[]), Ok(2001));
    assert_eq!(show(i64::MAX, &[]), Err(Unserved));
    let huge = |size| page_links(&[("total", int(i64::MAX)), (size, int(i64::MAX))]);
    assert_eq!(huge("end_size"), Err(Unserved));
    assert_eq!(huge("mid_size"), Err(Unserved));
    let list = |count: i64| {
        let entries = (0..count).map(|n| (Key::Int(n), Value::Null));
        Value::Array(entries.collect())
    };
    assert_eq!(show(1000, &[("add_args", list(99))]), Ok(1001));
    assert_eq!(show(1000, &[("add_args", list(100))]), Err(Unserved));
    let nested = Value::Array(vec![(Key::Int(0), list(100))]);
    assert_eq!(show(1000, &[("add_args", nested)]), Err(Unserved));
    let long = text(&"x".repeat(100_000));
    for name in [
        "base",
        "add_fragment",
        "before_page_number",
        "after_page_number",
    ] {
        assert_eq!(show(20, &[(name, long.clone())]), Ok(21), "{name}");
        assert_eq!(show(100, &[(name, long.clone())]), Err(Unserved), "{name}");
    }
    // What is around a number adds up.
    let some = text(&"x".repeat(4000));
    let around = [
        ("before_page_number", some.clone()),
        ("after_page_number", some),
    ];
    assert_eq!(show(2, &around), Ok(3));
    let filled = |bytes: usize| {
        let before = text(&"x".repeat(bytes));
        show(16, &[("base", text("x")), ("before_page_number", before)])
    };
    assert_eq!(filled((8 << 20) / 16 - 100), Ok(17));
    assert_eq!(filled((8 << 20) / 16), Err(Unserved));
    let places = text(&"%_%".repeat(1024));
    let format = |length: usize| ("format", text(&"y".repeat(length)));
    assert_eq!(show(2, &[("base", places.clone()), format(64)]), Ok(3));
    assert_eq!(show(2, &[("base", places), format(65)]), Err(Unserved));
}

/// Posts that tags name by ID, which a viewer sees by their status, type and
/// what they may read.
struct Shelf {
    types: Vec<crate::types::PostType>,
    /// Pretty permalinks, `/%postname%/`.
    pretty: bool,
    /// The taxonomies an extension registered.
    taxonomies: Vec<crate::types::Taxonomy>,
    /// The site's `gmt_offset`, none for UTC.
    offset: Option<&'static [u8]>,
    /// Whether the archives hold January and February 2026.
    dated: bool,
}

impl Shelf {
    /// The site's extension types: `book` is public, `secret` is not.
    fn new() -> Shelf {
        let kind = |name: &str, public| crate::types::PostType {
            name: name.into(),
            public,
            queryable: public,
            hierarchical: false,
            exclude_from_search: false,
            query_var: None,
            archive: None,
            archive_pages: false,
            archive_feeds: false,
            rewrite: None,
            randomable: false,
            formats: false,
            label: Vec::new(),
            supports: Vec::new(),
            taxonomies: Vec::new(),
            description: Vec::new(),
        };
        Shelf {
            types: vec![kind("secret", false), kind("book", true)],
            pretty: false,
            offset: None,
            dated: false,
            taxonomies: vec![crate::types::Taxonomy {
                name: "genre".into(),
                object_types: vec!["post".into()],
                public: true,
                queryable: true,
                hierarchical: false,
                query_var: None,
                rewrite: None,
                rewrite_hierarchical: false,
                label: Vec::new(),
                singular: Vec::new(),
            }],
        }
    }

    /// The posts' content: page 9 has a more tag and two pages, book 11 a
    /// teaser to strip, and the posts after 17 galleries.
    fn content(id: u64) -> &'static [u8] {
        match id {
            9 => b"<p>A</p><!--more Go <b>on</b>--><p>B</p><!--nextpage--><p>C</p>",
            11 => b"<p>X</p><!--noteaser--><p>Y</p><!--more--><p>Z</p>",
            22 => b"<p>P</p><!--nextpage--><p>X</p><!--noteaser--><p>Y</p><!--more--><p>Z</p><!--nextpage--><p>W</p>",
            8 => b"[gallery ids=\"16\"]",
            18 => b"[gallery columns=\"2\"] [gallery id=\"5\"]",
            19 => {
                b"<!-- wp:gallery --><figure class=\"wp-block-gallery\"><!-- wp:image {\"id\":16} --><figure class=\"wp-block-image\"><img src=\"a.png\"/></figure><!-- /wp:image --></figure><!-- /wp:gallery -->"
            }
            20 => {
                b"<!-- wp:group --><div class=\"wp-block-group\"><!-- wp:gallery --><ul class=\"wp-block-gallery\"><li><img src=\"b.png\"/></li></ul><!-- /wp:gallery --></div><!-- /wp:group --><!-- wp:paragraph --><p>x</p><!-- /wp:paragraph -->"
            }
            21 => b"[gallery",
            27 => b"[caption width=\"9\"]x[/caption][gallery columns=\"2\"]",
            // 6 is a private post's image and 1 no attachment.
            25 => b"<!-- wp:gallery {\"ids\":[\"17\",6,1,-3,16,17]} --><ul></ul><!-- /wp:gallery -->",
            26 => b"<!-- wp:gallery --><img data-SRC='a' src=b src=\"\"'c\" src=\"d\" src='a' src=\"\"/><!-- /wp:gallery -->",
            _ => b"",
        }
    }

    const POSTS: [(u64, &'static str, &'static str, &'static str, u64); 27] = [
        (1, "post", "publish", "Hello", 0),
        (2, "post", "draft", "Two", 0),
        (3, "post", "private", "Three", 0),
        (4, "post", "private", "Four", 0),
        (5, "revision", "publish", "Five", 0),
        (6, "attachment", "inherit", "Six", 3),
        (7, "attachment", "inherit", "Seven", 1),
        (8, "post", "publish", "Pw", 0),
        (9, "page", "publish", "Nine", 0),
        (10, "post", "draft", "Mine", 0),
        (11, "book", "publish", "Book", 0),
        (12, "secret", "publish", "Secret", 0),
        (13, "ghost", "publish", "Ghost", 0),
        (14, "post", "publish", "Zero", 0),
        (15, "post", "publish", "Blank", 0),
        (16, "attachment", "inherit", "Img16", 1),
        (17, "attachment", "inherit", "Img17", 1),
        (18, "post", "publish", "Shortcodes", 0),
        (19, "post", "publish", "New", 0),
        (20, "post", "publish", "Old", 0),
        (21, "post", "publish", "Open", 0),
        (22, "post", "publish", "Pages", 0),
        (23, "attachment", "inherit", "Img23", 9),
        (24, "attachment", "inherit", "Lost", 9),
        (25, "post", "publish", "Ids", 0),
        (26, "post", "publish", "Sources", 0),
        (27, "post", "publish", "Caption", 0),
    ];
}

impl Site for Shelf {
    fn option(&self, name: &str) -> Option<Vec<u8>> {
        match name {
            "sticky_posts" => Some(b"a:1:{i:0;i:7;}".to_vec()),
            "date_format" => Some(b"Y/m".to_vec()),
            "time_format" => Some(b"H-i".to_vec()),
            "permalink_structure" if self.pretty => Some(b"/%postname%/".to_vec()),
            "siteurl" => Some(b"http://site.test".to_vec()),
            "gmt_offset" => self.offset.map(<[u8]>::to_vec),
            _ => None,
        }
    }

    fn post_types(&self) -> &[crate::types::PostType] {
        &self.types
    }

    fn home_url(&self) -> Vec<u8> {
        Vec::new()
    }

    fn post(&self, id: u64) -> Option<Post> {
        let found = Self::POSTS.iter().find(|(own, ..)| *own == id)?;
        let (id, post_type, status, title, parent) = *found;
        Some(Post {
            id,
            post_type: post_type.into(),
            status: status.into(),
            title: title.into(),
            parent,
            date: match id {
                14 => "0000-00-00 00:00:00",
                15 => "",
                _ => "2026-11-01 10:00:00",
            }
            .into(),
            modified: "2026-11-02 09:30:00".into(),
            ping_status: "open".into(),
            excerpt: if id == 1 {
                b"Ex".to_vec()
            } else {
                b"Cap".to_vec()
            },
            content: Self::content(id).to_vec(),
            mime_type: if [7, 16, 17].contains(&id) {
                "image/png".into()
            } else {
                String::new()
            },
            password: if id == 8 { b"pw".to_vec() } else { Vec::new() },
            ..Post::default()
        })
    }

    fn post_terms(&self, id: u64, taxonomy: &str) -> Vec<Term> {
        match (id, taxonomy) {
            (1, "post_format") => vec![Term {
                slug: b"post-format-aside".to_vec(),
                ..Term::default()
            }],
            (1, "category") => vec![term(5, "Cat")],
            (1, "genre") => vec![term(6, "Novel")],
            (25, "post_tag") => vec![term(6, "Red"), term(7, "Blue")],
            _ => Vec::new(),
        }
    }

    fn date_counts(&self, _: &str, _: Period) -> Vec<DateCount> {
        let count = |month| DateCount {
            year: 2026,
            month,
            day: 1,
            week: 1,
            posts: 1,
        };
        let months: &[u64] = if self.dated { &[2, 1] } else { &[] };
        months.iter().map(|&month| count(month)).collect()
    }

    fn post_meta(&self, post: u64, key: &str) -> Option<Vec<u8>> {
        match (post, key) {
            (1, "_thumbnail_id") => Some(b"7".to_vec()),
            (8, "_thumbnail_id") => Some(b"6".to_vec()),
            (9, "_wp_page_template") => Some(b"wide.php".to_vec()),
            (16 | 17, "_wp_attached_file") => Some(format!("2026/11/i{post}.png").into_bytes()),
            (23, "_wp_attachment_metadata") => Some(b"a:0:{}".to_vec()),
            (24, "_wp_attachment_metadata") => Some(b"a:1:{s:5:\"width\";i:5;}".to_vec()),
            _ => None,
        }
    }

    /// The images of post 1, with a private one among them.
    fn query(&self, query: &PostQuery) -> Vec<Post> {
        // The images attached to post 1, as the image links ask for them.
        let images = PostQuery {
            post_types: vec!["attachment".into()],
            statuses: vec![hyscribe_model::StatusFilter {
                status: "inherit".into(),
                author: None,
                post_type: None,
            }],
            mime_types: vec!["image/%".into()],
            parents: vec![1],
            order: vec![
                (hyscribe_model::OrderBy::MenuOrder, true),
                (hyscribe_model::OrderBy::Id, true),
            ],
            limit: u32::MAX,
            ..PostQuery::default()
        };
        let of_page = PostQuery {
            parents: vec![9],
            ..images.clone()
        };
        if *query == images {
            [16, 6, 17].iter().filter_map(|id| self.post(*id)).collect()
        } else if *query == of_page {
            [23, 24].iter().filter_map(|id| self.post(*id)).collect()
        } else {
            Vec::new()
        }
    }

    fn can_read_post(&self, id: u64) -> bool {
        id == 4
    }

    /// A term named after each object asked for, in the order asked, which a
    /// descending one reverses; of several taxonomies the last one's, with
    /// term 50 of the first for every object besides.
    fn object_terms(&self, query: &hyscribe_model::TermQuery) -> Vec<TermOfObject> {
        let row = |taxonomy: &str, object: u64, id: u64| TermOfObject {
            taxonomy: taxonomy.into(),
            taxonomy_id: id + 100,
            object,
            term: Term {
                parent: id + 200,
                ..term(id, &format!("t{id}"))
            },
        };
        let last = query.taxonomies.last();
        let own = last.unwrap_or(&query.taxonomy);
        let mut rows: Vec<TermOfObject> = Vec::new();
        for object in &query.objects {
            rows.push(row(own, *object, *object));
            rows.extend(last.map(|_| row(&query.taxonomy, *object, 50)));
        }
        if query.order.is_some_and(|(_, descending)| descending) {
            rows.reverse();
        }
        rows
    }

    fn taxonomies(&self) -> &[crate::types::Taxonomy] {
        &self.taxonomies
    }

    fn adjacent_post(
        &self,
        _: &Post,
        previous: bool,
        _: Option<(&str, &[u64])>,
        excluded: &[u64],
        _: &[hyscribe_model::StatusFilter],
    ) -> Option<Post> {
        // The first term excluded names the post found, so a test picks it.
        match excluded.first() {
            Some(id) => self.post(*id),
            None => previous.then(|| self.post(1)).flatten(),
        }
    }
}

/// The global post is the draft 10; `tag` runs on its page.
fn on_shelf<R>(tag: impl FnOnce(&mut Classic, &Scope<'_>) -> R) -> R {
    on_shelf_page(&[10], &|_| false, tag)
}

/// [`on_shelf`] over the posts `ids` of the main query, where the theme
/// supports what `supports` says.
fn on_shelf_page<R>(
    ids: &[u64],
    supports: &dyn Fn(&str) -> bool,
    tag: impl FnOnce(&mut Classic, &Scope<'_>) -> R,
) -> R {
    on_site(Shelf::new(), &|_| {}, ids, supports, tag)
}

/// [`on_shelf_page`] over `site`, with the request `edit` changes.
fn on_site<R>(
    site: Shelf,
    edit: &dyn Fn(&mut Request),
    ids: &[u64],
    supports: &dyn Fn(&str) -> bool,
    tag: impl FnOnce(&mut Classic, &Scope<'_>) -> R,
) -> R {
    let mut request = Request {
        posts: ids.iter().filter_map(|id| site.post(*id)).collect(),
        singular: true,
        ..Request::default()
    };
    edit(&mut request);
    let theme = crate::theme::load("twentytwentyfive", None);
    let scope = Scope {
        theme: &theme,
        site: &site,
        request: &request,
        supports,
        menus: &[],
        sidebars: &[],
        global: None,
        has_template: &|_| false,
        custom_background: &|| Ok(false),
        header: &|| None,
        default_headers: &[],
        mods: &|_, default| Ok(default),
    };
    let mut page = classic();
    page.the_post();
    tag(&mut page, &scope)
}

/// A term of `taxonomy` `category`.
fn term(id: u64, name: &str) -> Term {
    Term {
        id,
        name: name.as_bytes().to_vec(),
        slug: name.to_lowercase().replace(' ', "-").into_bytes(),
        count: 2,
        ..Term::default()
    }
}

/// A tag given a post's ID answers for it as a visitor sees it: any post of
/// a hidden status or type, and a thumbnail attachment of one, answers as no
/// post, and one the viewer may read answers.
#[test]
fn a_post_named_by_id_is_served_as_a_visitor_sees_it() {
    let get = |name: &str, args: &[Value]| {
        on_shelf(|page, scope| page.get(scope, name, args)).map(|v| v.to_php_string())
    };
    let id = |n: i64| [Value::Int(n)];
    let title = |n| get("get_the_title", &id(n)).unwrap();
    assert_eq!(title(1), b"Hello");
    assert_eq!(title(4), b"Private: Four");
    assert_eq!(title(8), b"Protected: Pw");
    assert_eq!(title(7), b"Seven");
    for hidden in [2, 3, 5, 6, 99, -1] {
        assert_eq!(title(hidden), b"", "{hidden}");
    }
    // The page's own post is served whatever its status; none given is it.
    assert_eq!(get("get_the_title", &[]).unwrap(), b"Mine");
    assert_eq!(title(10), b"Mine");
    assert_eq!(get("get_the_title", &[text("1")]).unwrap(), b"Hello");
    assert_eq!(get("get_the_title", &[Value::Array(vec![])]), Err(Unserved));
    let mime = |n| get("get_post_mime_type", &id(n)).unwrap();
    assert_eq!(
        (mime(7), mime(6), mime(2)),
        (b"image/png".to_vec(), vec![], vec![])
    );
    assert_eq!(get("get_post_format", &id(1)).unwrap(), b"aside");
    assert_eq!(get("get_post_format", &id(9)).unwrap(), b"");
    assert_eq!(get("get_page_template_slug", &id(9)).unwrap(), b"wide.php");
    assert_eq!(get("get_page_template_slug", &id(1)).unwrap(), b"");
    assert_eq!(get("get_page_template_slug", &id(2)).unwrap(), b"");
    // A thumbnail shows if the post and its attachment are seen.
    let caption = |n| get("get_the_post_thumbnail_caption", &id(n)).unwrap();
    assert_eq!(
        (caption(1), caption(8), caption(2)),
        (b"Cap".to_vec(), vec![], vec![])
    );
    assert_eq!(get("get_post_thumbnail_id", &id(1)).unwrap(), b"7");
    assert_eq!(get("get_post_thumbnail_id", &id(8)).unwrap(), b"0");
    assert_eq!(get("get_post_thumbnail_id", &id(2)).unwrap(), b"0");
    let url = |n| get("get_the_post_thumbnail_url", &id(n)).unwrap();
    assert_eq!((url(8), url(2), url(1)), (vec![], vec![], vec![]));
    let html = |n| get("get_the_post_thumbnail", &id(n)).unwrap();
    assert_eq!((html(8), html(2)), (vec![], vec![]));
    // A type is seen if it is public: core's, or an extension's that is.
    assert_eq!(title(11), b"Book");
    for hidden in [12, 13] {
        assert_eq!(title(hidden), b"", "{hidden}");
    }
    assert_eq!(get("get_the_title", &[Value::Int(0)]).unwrap(), b"Mine");
    assert_eq!(get("get_the_title", &[Value::Null]).unwrap(), b"Mine");
    assert_eq!(get("get_permalink", &id(1)).unwrap(), b"/?p=1");
    assert_eq!(get("get_the_permalink", &id(1)).unwrap(), b"/?p=1");
    assert_eq!(get("get_permalink", &id(2)).unwrap(), b"");
    // The conditional tags.
    let is =
        |name: &str, args: &[Value]| on_shelf(|page, scope| page.is(scope, name, args)).unwrap();
    assert!(is("has_post_thumbnail", &id(1)));
    assert!(!is("has_post_thumbnail", &id(8)));
    assert!(!is("has_post_thumbnail", &id(2)));
    assert!(!is("has_post_thumbnail", &[]));
    assert!(is("pings_open", &id(1)) && !is("pings_open", &id(2)));
    assert!(is("has_excerpt", &id(1)) && !is("has_excerpt", &id(2)));
    assert!(is("has_excerpt", &[]));
    assert!(is("is_sticky", &id(7)) && !is("is_sticky", &id(2)));
    assert!(!is("is_sticky", &[]));
    let unserved =
        on_shelf(|page, scope| page.is(scope, "has_post_thumbnail", &[Value::Array(vec![])]));
    assert_eq!(unserved, Err(Unserved));
}

/// The date tags read the post named, as it was published or modified, by
/// the format given or the site's own, and answer false for no post.
#[test]
fn the_date_tags_read_the_post_named() {
    let get = |name: &str, args: &[Value]| {
        on_shelf(|page, scope| page.get(scope, name, args)).map(|v| v.to_php_string())
    };
    let print =
        |name: &str, args: &[Value]| on_shelf(|page, scope| page.print(scope, (name, args)));
    let at = |format: &str, id: i64| [text(format), Value::Int(id)];
    assert_eq!(get("get_the_time", &at("H:i", 1)).unwrap(), b"10:00");
    assert_eq!(
        get("get_the_modified_time", &at("H:i", 1)).unwrap(),
        b"09:30"
    );
    assert_eq!(get("get_the_date", &at("Y", 1)).unwrap(), b"2026");
    assert_eq!(
        get("get_the_modified_date", &at("Y-m-d", 1)).unwrap(),
        b"2026-11-02"
    );
    assert_eq!(get("get_the_time", &at("H:i", 2)).unwrap(), b"");
    // The site's formats are the default, and a date not set is false.
    assert_eq!(get("get_the_time", &[]).unwrap(), b"10-00");
    assert_eq!(get("get_the_date", &[text("")]).unwrap(), b"2026/11");
    assert_eq!(get("get_the_modified_date", &[]).unwrap(), b"2026/11");
    assert_eq!(get("get_the_modified_time", &[]).unwrap(), b"09-30");
    for unset in [14, 15] {
        let answer = get("get_the_date", &[text("Y"), Value::Int(unset)]).unwrap();
        assert_eq!(answer, b"", "{unset}");
    }
    // Without a post there is no date; one named has its own.
    let bare = |args: &[Value]| {
        on_shelf_page(&[], &|_| false, |page, scope| {
            page.get(scope, "get_the_date", args)
        })
    };
    assert_eq!(bare(&[]).unwrap(), Value::Bool(false));
    assert_eq!(bare(&at("H:i", 1)).unwrap().to_php_string(), b"10:00");
    assert_eq!(
        bare(&[text("Y"), Value::Int(2)]).unwrap(),
        Value::Bool(false)
    );
    // A Unix time is the stamp in the site's zone, UTC here.
    assert_eq!(get("get_the_time", &[text("U")]).unwrap(), b"1793527200");
    // The zone's offset is added to the real time, as `mysql2date()` does,
    // so the stamp reads the same in any zone.
    let east = Shelf {
        offset: Some(b"2"),
        ..Shelf::new()
    };
    let zoned = on_site(east, &|_| {}, &[10], &|_| false, |page, scope| {
        page.get(scope, "get_the_time", &[text("U")])
    });
    assert_eq!(zoned.unwrap().to_php_string(), b"1793527200");
    assert_eq!(
        get("get_the_modified_time", &[text("G")]).unwrap(),
        b"1793611800"
    );
    assert_eq!(print("the_time", &[text("H:i")]).unwrap(), b"10:00");
    assert_eq!(
        print("the_modified_time", &[text("H:i")]).unwrap(),
        b"09:30"
    );
    let shown = [text("j M"), text("<b>"), text("</b>")];
    assert_eq!(print("the_modified_date", &shown).unwrap(), b"<b>2 Nov</b>");
}

#[test]
fn title_and_modified_date_print_or_return_by_display() {
    let check = |name: &str, prefix: &[Value], expected: &str| {
        on_shelf(|page, scope| {
            assert_eq!(
                page.print(scope, (name, prefix)),
                Ok(expected.as_bytes().to_vec())
            );
            assert_eq!(page.get(scope, name, prefix), Err(Unserved));
            for display in [Value::Bool(true), text("yes")] {
                let mut args = prefix.to_vec();
                args.push(display);
                assert_eq!(
                    page.print(scope, (name, &args)),
                    Ok(expected.as_bytes().to_vec())
                );
                assert_eq!(page.get(scope, name, &args), Err(Unserved));
            }
            for display in [Value::Bool(false), text("0")] {
                let mut args = prefix.to_vec();
                args.push(display);
                assert_eq!(page.print(scope, (name, &args)), Ok(Vec::new()));
                assert_eq!(page.get(scope, name, &args), Ok(text(expected)));
                args.push(Value::Null);
                assert_eq!(page.print(scope, (name, &args)), Err(Unserved));
                assert_eq!(page.get(scope, name, &args), Err(Unserved));
            }
        });
    };
    check("the_title", &[text("<b>"), text("</b>")], "<b>Mine</b>");
    check(
        "the_modified_date",
        &[text("j M"), text("<b>"), text("</b>")],
        "<b>2 Nov</b>",
    );

    let clear = |request: &mut Request| request.posts[0].title.clear();
    on_posts(&[1], &clear, |page, scope| {
        let mut args = vec![text("<b>"), text("</b>"), Value::Bool(true)];
        assert_eq!(page.print(scope, ("the_title", &args)), Ok(Vec::new()));
        args[2] = Value::Bool(false);
        assert_eq!(page.get(scope, "the_title", &args), Ok(Value::Null));
    });
}

#[test]
fn modified_date_runs_the_same_filter_in_each_display_mode() {
    let ((), calls) = filtered(vec![("the_modified_date", text("Changed"))], || {
        on_shelf(|page, scope| {
            let mut args = [text("j M"), text("<b>"), text("</b>"), Value::Bool(true)];
            let name = "the_modified_date";
            assert_eq!(page.print(scope, (name, &args)), Ok(b"Changed".to_vec()));
            args[3] = Value::Bool(false);
            assert_eq!(page.print(scope, (name, &args)), Ok(Vec::new()));
            assert_eq!(page.get(scope, name, &args), Ok(text("Changed")));
        });
    });
    assert_eq!(
        calls,
        vec![
            (
                "the_modified_date".into(),
                vec![text("j M"), text("<b>"), text("</b>")],
            );
            3
        ]
    );
}

/// The filters of the date tags run in PHP's order, by their names.
#[test]
fn the_date_tags_run_their_filters() {
    struct Spy(std::sync::Mutex<Vec<String>>);
    impl hyscribe_model::hooks::Dispatch for Spy {
        fn attached(&self, _: &str) -> bool {
            true
        }

        fn filter(&self, hook: &str, value: Value, _: &[Value]) -> Value {
            self.0.lock().unwrap().push(hook.into());
            value
        }

        fn action(&self, _: &str, _: &[Value]) {}
    }
    for (tag, hooks) in [
        ("get_the_date", ["get_post_time", "get_the_date"]),
        ("get_the_time", ["get_post_time", "get_the_time"]),
        (
            "get_the_modified_date",
            ["get_post_modified_time", "get_the_modified_date"],
        ),
        (
            "get_the_modified_time",
            ["get_post_modified_time", "get_the_modified_time"],
        ),
    ] {
        let spy = std::sync::Arc::new(Spy(Default::default()));
        let dispatch: std::sync::Arc<dyn hyscribe_model::hooks::Dispatch> = spy.clone();
        hyscribe_model::hooks::scoped(&dispatch, || {
            on_shelf(|page, scope| page.get(scope, tag, &[text("Y")])).unwrap()
        });
        // Not the theme data's filters, which the theme's load runs.
        let mut fired = spy.0.lock().unwrap().clone();
        fired.retain(|hook| !hook.starts_with("wp_theme_json_data_"));
        assert_eq!(fired, hooks, "{tag}");
    }
}

/// The post classes of a post named, of none, and the links to the posts
/// beside the page's own.
#[test]
fn post_classes_and_adjacent_links_follow_php() {
    let get = |name: &str, args: &[Value]| on_shelf(|page, scope| page.get(scope, name, args));
    let class = |args: &[Value]| {
        let Ok(Value::Array(classes)) = get("get_post_class", args) else {
            panic!("no list");
        };
        let classes = classes.iter().map(|(_, class)| class.to_php_string());
        String::from_utf8(classes.collect::<Vec<_>>().join(&b' ')).unwrap()
    };
    assert_eq!(
        class(&[text("x  y\"")]),
        "x y&quot; post-10 post type-post status-draft format-standard hentry"
    );
    let gone = [
        Value::Array(vec![(Key::Int(0), text("a b"))]),
        Value::Int(99),
    ];
    assert_eq!(class(&gone), "a b");
    assert_eq!(class(&[text(""), Value::Int(2)]), "");
    // Only a theme that supports thumbnails marks a post with one, or a
    // class given.
    let marked = |supports: bool, given: &str| {
        let args = [text(given), Value::Int(1)];
        let page = |page: &mut Classic, scope: &Scope<'_>| page.get(scope, "get_post_class", &args);
        let classes = on_shelf_page(&[10], &|_| supports, page).unwrap();
        let classes = classes.as_array().unwrap().to_vec();
        classes
            .iter()
            .any(|(_, c)| c.to_php_string() == b"has-post-thumbnail")
    };
    assert!(!marked(false, ""));
    assert!(marked(true, ""));
    assert!(marked(false, "has-post-thumbnail"));
    assert!(class(&[text(""), Value::Int(1)]).starts_with("post-1 post "));
    let print =
        |name: &str, args: &[Value]| on_shelf(|page, scope| page.print(scope, (name, args)));
    let previous = String::from_utf8(print("previous_post_link", &[]).unwrap()).unwrap();
    assert_eq!(previous, "&laquo; <a href=\"/?p=1\" rel=\"prev\">Hello</a>");
    assert_eq!(print("next_post_link", &[]).unwrap(), b"");
    let linked = [text("[%link]"), text("%title!")];
    let previous = print("previous_post_link", &linked).unwrap();
    assert_eq!(previous, b"[<a href=\"/?p=1\" rel=\"prev\">Hello!</a>]");
    let same = [text("%link"), text("%title"), Value::Bool(true)];
    assert_eq!(print("previous_post_link", &same).unwrap(), b"");
    let excluded = [text("%link"), text("%title"), Value::Bool(false), text("1")];
    assert_eq!(
        print("next_post_link", &excluded).unwrap(),
        b"<a href=\"/?p=1\" rel=\"next\">Hello</a>"
    );
    let got = get("get_previous_post_link", &[]).unwrap();
    assert_eq!(
        got.to_php_string(),
        b"&laquo; <a href=\"/?p=1\" rel=\"prev\">Hello</a>"
    );
    assert_eq!(get("get_next_post_link", &[]).unwrap().to_php_string(), b"");
    // A taxonomy that does not exist has no link, but for the previous
    // link of an attachment, which goes to its parent.
    let nowhere = [
        text("%link"),
        text("%title"),
        Value::Bool(false),
        text(""),
        text("nothing"),
    ];
    assert_eq!(print("previous_post_link", &nowhere).unwrap(), b"");
    assert_eq!(print("next_post_link", &nowhere).unwrap(), b"");
    let attached = |name: &str| {
        on_posts(&[7], &|request| request.attachment = true, |page, scope| {
            page.print(scope, (name, &nowhere))
        })
        .unwrap()
    };
    assert_eq!(attached("next_post_link"), b"");
    assert_eq!(
        attached("previous_post_link"),
        b"<a href=\"/?p=1\" rel=\"prev\">Hello</a>"
    );
}

/// `get_adjacent_post()` and its kin hand a theme the post as the hooks see
/// it, never with its password, and with no content or excerpt where the post
/// asks this visitor for one; none for a post this visitor does not see.
#[test]
fn the_adjacent_post_is_handed_as_a_visitor_sees_it() {
    let get = |name: &str, args: &[Value]| on_shelf(|page, scope| page.get(scope, name, args));
    let field = |post: &Value, name: &str| {
        let Value::Object { properties, .. } = post else {
            panic!("not a post: {post:?}");
        };
        let found = properties.iter().find(|(key, _)| key_is(key, name));
        found.map(|(_, value)| value.clone()).unwrap()
    };
    let before = get("get_previous_post", &[]).unwrap();
    assert_eq!(field(&before, "post_title"), text("Hello"));
    assert_eq!(field(&before, "post_excerpt"), text("Ex"));
    assert_eq!(field(&before, "password_required"), Value::Bool(false));
    assert_eq!(get("get_next_post", &[]).unwrap(), text(""));
    // Post 8 asks for a password, which it never shows.
    let id = |n: i64| Value::Int(n);
    let asks = get("get_adjacent_post", &[Value::Bool(false), id(8)]).unwrap();
    assert_eq!(field(&asks, "ID"), id(8));
    assert_eq!(field(&asks, "post_password"), text(""));
    assert_eq!(field(&asks, "post_excerpt"), text(""));
    assert_eq!(field(&asks, "post_content"), text(""));
    assert_eq!(field(&asks, "password_required"), Value::Bool(true));
    // A draft, a private post of another and a type of no page are none.
    for hidden in [2, 3, 12, 99] {
        let found = get("get_next_post", &[Value::Bool(false), id(hidden)]);
        assert_eq!(found.unwrap(), text(""), "{hidden}");
    }
    let readable = get("get_next_post", &[Value::Bool(false), id(4)]).unwrap();
    assert_eq!(field(&readable, "post_title"), text("Four"));
    // No global post, and a taxonomy that is not there, answer null.
    let none = on_shelf_page(&[], &|_| false, |page, scope| {
        page.get(scope, "get_adjacent_post", &[])
    });
    assert_eq!(none.unwrap(), Value::Null);
    let nope = [
        Value::Bool(false),
        text(""),
        Value::Bool(true),
        text("nope"),
    ];
    assert_eq!(get("get_adjacent_post", &nope).unwrap(), Value::Null);
    let nope = [Value::Bool(true), text(""), text("nope")];
    assert_eq!(get("get_next_post", &nope).unwrap(), Value::Null);
    let list = Value::Array(vec![(Key::Int(0), id(1))]);
    assert_eq!(
        get(
            "get_adjacent_post",
            &[Value::Null, Value::Null, Value::Null, list]
        ),
        Err(Unserved)
    );
    // Within the same terms, a post in none of the taxonomy's is none.
    let same = [
        Value::Bool(true),
        text(""),
        Value::Bool(true),
        text("post_tag"),
    ];
    assert_eq!(get("get_adjacent_post", &same).unwrap(), text(""));
}

/// The terms to exclude: a list or a string of IDs, which a filter may
/// change, up to a bounded number.
#[test]
fn the_excluded_terms_are_a_bounded_list_of_ids() {
    let found = |excluded: Value| {
        let args = [Value::Bool(false), excluded, Value::Bool(false)];
        let post = on_shelf(|page, scope| page.get(scope, "get_adjacent_post", &args));
        post.map(|post| match post {
            Value::Object { properties, .. } => properties
                .into_iter()
                .find(|(key, _)| key_is(key, "ID"))
                .map(|(_, id)| id.to_int()),
            _ => None,
        })
    };
    let ids = |ids: &[i64]| {
        let ids = ids.iter().enumerate();
        Value::Array(
            ids.map(|(at, id)| (Key::Int(at as i64), Value::Int(*id)))
                .collect(),
        )
    };
    // The first ID above 0 is the post the fake finds.
    assert_eq!(found(text("8,9")), Ok(Some(8)));
    // Split at " and ", so the first is 0, 8 which `intval()` reads as 0.
    assert_eq!(found(text("0, 8 and 9")), Ok(Some(9)));
    assert_eq!(found(text("0 and 8")), Ok(Some(8)));
    assert_eq!(found(ids(&[-4, 0, 8])), Ok(Some(8)));
    assert_eq!(found(Value::Int(8)), Ok(Some(8)));
    // None excludes, so the fake finds none for a next post.
    for none in [text(""), text("0"), ids(&[]), ids(&[0, -1]), Value::Null] {
        assert_eq!(found(none), Ok(None));
    }
    let many: Vec<i64> = (1..=100).collect();
    assert_eq!(found(ids(&many)), Ok(Some(1)));
    let many: Vec<i64> = (1..=101).collect();
    assert_eq!(found(ids(&many)), Err(Unserved));
    let text_of_many = vec!["1"; 101].join(",");
    assert_eq!(found(text(&text_of_many)), Err(Unserved));
    let nested = Value::Array(vec![(Key::Int(0), ids(&[8]))]);
    assert_eq!(found(nested), Err(Unserved));
}

/// `get_{$adjacent}_post_excluded_terms` changes the terms, and what it
/// answers that is no list is not taken.
#[test]
fn a_filter_changes_the_excluded_terms() {
    struct Answer(Value);
    impl hyscribe_model::hooks::Dispatch for Answer {
        fn attached(&self, hook: &str) -> bool {
            hook == "get_next_post_excluded_terms"
        }

        fn filter(&self, hook: &str, value: Value, _: &[Value]) -> Value {
            assert!(
                hook == "get_next_post_excluded_terms"
                    || hook == "get_previous_post_excluded_terms"
            );
            assert_eq!(value, text(""));
            self.0.clone()
        }

        fn action(&self, _: &str, _: &[Value]) {}
    }
    let found = |answer: Value| {
        let dispatch: std::sync::Arc<dyn hyscribe_model::hooks::Dispatch> =
            std::sync::Arc::new(Answer(answer));
        hyscribe_model::hooks::scoped(&dispatch, || {
            on_shelf(|page, scope| page.get(scope, "get_next_post", &[]))
        })
    };
    let list = Value::Array(vec![(Key::Int(0), Value::Int(8))]);
    let post = found(list).unwrap();
    assert!(matches!(post, Value::Object { .. }));
    assert_eq!(found(text("")).unwrap(), text(""));
    assert_eq!(found(text("8")), Err(Unserved));
}

/// An array's key as a field name.
fn key_is(key: &Key, name: &str) -> bool {
    matches!(key, Key::String(own) if own == name.as_bytes())
}

/// Filters that answer what the test says, by hook name; the arguments they
/// are given go to `seen`.
struct Answers {
    answers: Vec<(&'static str, Value)>,
    seen: std::sync::Mutex<Vec<(String, Vec<Value>)>>,
}

impl hyscribe_model::hooks::Dispatch for Answers {
    fn attached(&self, hook: &str) -> bool {
        self.answers.iter().any(|(own, _)| *own == hook)
    }

    fn filter(&self, hook: &str, _: Value, args: &[Value]) -> Value {
        self.seen
            .lock()
            .unwrap()
            .push((hook.to_string(), args.to_vec()));
        let found = self.answers.iter().find(|(own, _)| *own == hook);
        found.map(|(_, answer)| answer.clone()).unwrap()
    }

    fn action(&self, _: &str, _: &[Value]) {}
}

/// `run` with the filters `answers` attached, and the arguments they saw.
fn filtered<R>(
    answers: Vec<(&'static str, Value)>,
    run: impl FnOnce() -> R,
) -> (R, Vec<(String, Vec<Value>)>) {
    let dispatch = std::sync::Arc::new(Answers {
        answers,
        seen: std::sync::Mutex::new(Vec::new()),
    });
    let handle: std::sync::Arc<dyn hyscribe_model::hooks::Dispatch> = dispatch.clone();
    let out = hyscribe_model::hooks::scoped(&handle, run);
    let seen = dispatch.seen.lock().unwrap().clone();
    (out, seen)
}

/// A list as PHP's array.
fn array_of(items: Vec<Value>) -> Value {
    let items = items.into_iter().enumerate();
    Value::Array(items.map(|(at, v)| (Key::Int(at as i64), v)).collect())
}

fn map_of(items: &[(&str, Value)]) -> Value {
    let items = items.iter();
    Value::Array(
        items
            .map(|(k, v)| (Key::String(k.as_bytes().to_vec()), v.clone()))
            .collect(),
    )
}

/// `get_the_category()` and the reads of terms give a post's terms as an
/// extension's reads do, of the posts a visitor sees only.
#[test]
fn the_terms_of_a_post_are_read_as_a_visitor_sees_it() {
    let get = |name: &str, args: &[Value]| on_shelf(|page, scope| page.get(scope, name, args));
    let id = Value::Int;
    let cat = crate::term_template::wp_term("category", &term(5, "Cat"));
    let Value::Array(mut fields) = cat else {
        panic!()
    };
    let key = |name: &str| Key::String(name.as_bytes().to_vec());
    let old = [
        ("cat_ID", Value::Int(5)),
        ("category_count", Value::Int(2)),
        ("category_description", text("")),
        ("cat_name", text("Cat")),
        ("category_nicename", text("cat")),
        ("category_parent", Value::Int(0)),
    ];
    fields.extend(old.into_iter().map(|(name, value)| (key(name), value)));
    let cat = Value::Array(fields);
    assert_eq!(get("get_the_category", &[id(1)]), Ok(array_of(vec![cat])));
    let none = Ok(array_of(vec![]));
    assert_eq!(get("get_the_category", &[]), none);
    assert_eq!(get("get_the_category", &[id(2)]), none);
    assert_eq!(get("get_the_category", &[id(99)]), none);
    // The terms of the posts named, those a visitor sees.
    let by = |ids: Vec<Value>, taxonomy: Value, args: Option<Value>| {
        let mut all = vec![array_of(ids), taxonomy];
        all.extend(args);
        get("wp_get_object_terms", &all)
    };
    let fields = |name: &str| Some(map_of(&[("fields", text(name))]));
    let names = by(
        vec![id(1), id(2), id(10), id(-3)],
        text("category"),
        fields("names"),
    );
    assert_eq!(names, Ok(array_of(vec![text("t1"), text("t10")])));
    let ids = by(vec![text("1"), id(7)], text("post_tag"), fields("ids"));
    assert_eq!(ids, Ok(array_of(vec![id(1), id(7)])));
    let slugs = by(vec![id(1)], array_of(vec![text("genre")]), fields("slugs"));
    assert_eq!(slugs, Ok(array_of(vec![text("t1")])));
    let keyed = |value: Value, key: i64| Ok(Value::Array(vec![(Key::Int(key), value)]));
    let by_name = by(vec![id(1)], text("post_format"), fields("id=>name"));
    assert_eq!(by_name, keyed(text(""), 1));
    let by_name = by(vec![id(1)], text("category"), fields("id=>name"));
    assert_eq!(by_name, keyed(text("t1"), 1));
    // The names of post formats are their labels, where PHP filters them.
    let format_names = by(vec![id(1)], text("post_format"), fields("names"));
    // A name of no format leaves an empty one, which is the standard one's.
    assert_eq!(format_names, Ok(array_of(vec![text("Standard")])));
    let formats = || array_of(vec![text("category"), text("post_format")]);
    for asked in ["all", "all_with_object_id"] {
        let Ok(Value::Array(terms)) = by(vec![id(1)], formats(), fields(asked)) else {
            panic!("{asked}")
        };
        let names: Vec<_> = terms.iter().map(|(_, term)| term.get_str("name")).collect();
        assert_eq!(names, [Some(&text("")), Some(&text("t50"))], "{asked}");
    }
    let by_slug = by(vec![id(1)], text("category"), fields("id=>slug"));
    assert_eq!(by_slug, keyed(text("t1"), 1));
    let count = by(vec![id(1), id(9)], text("category"), fields("count"));
    assert_eq!(count, Ok(text("2")));
    let all = by(vec![id(1)], text("category"), None);
    let own = |id: u64, taxonomy: &str| {
        let own = Term {
            parent: id + 200,
            ..term(id, &format!("t{id}"))
        };
        crate::term_template::wp_term(taxonomy, &own)
    };
    assert_eq!(all, Ok(array_of(vec![own(1, "category")])));
    let parent = by(vec![id(1)], text("category"), fields("id=>parent"));
    assert_eq!(parent, keyed(id(201), 1));
    let in_taxonomy = by(vec![id(1)], text("category"), fields("tt_ids"));
    assert_eq!(in_taxonomy, Ok(array_of(vec![id(101)])));
    for unknown in ["nope", ""] {
        assert_eq!(by(vec![id(1)], text("category"), fields(unknown)), none);
    }
    // Of several taxonomies each term has its own, and one that two objects
    // have is given once, but with its object or counted.
    let both = || array_of(vec![text("category"), text("post_tag")]);
    let several = by(vec![id(1), id(9)], both(), None);
    let listed = vec![own(1, "post_tag"), own(50, "category"), own(9, "post_tag")];
    assert_eq!(several, Ok(array_of(listed)));
    let counted = by(vec![id(1), id(9)], both(), fields("count"));
    assert_eq!(counted, Ok(text("4")));
    let with_object = by(vec![id(1), id(9)], both(), fields("all_with_object_id"));
    let of = |object: i64, term: Value| {
        let Value::Array(mut fields) = term else {
            panic!()
        };
        fields.push((key("object_id"), id(object)));
        Value::Array(fields)
    };
    let rows = vec![
        of(1, own(1, "post_tag")),
        of(1, own(50, "category")),
        of(9, own(9, "post_tag")),
        of(9, own(50, "category")),
    ];
    assert_eq!(with_object, Ok(array_of(rows)));
    let taxonomies = |count: usize| array_of(vec![text("category"); count]);
    assert!(by(vec![id(1)], taxonomies(100), None).is_ok());
    assert_eq!(by(vec![id(1)], taxonomies(101), None), Err(Unserved));
    assert_eq!(by(vec![id(1)], text("category"), fields("all")), all);
    // The order asked, ascending by default, and a taxonomy left out.
    let down = Some(map_of(&[
        ("fields", text("names")),
        ("order", text("DESC")),
    ]));
    let reversed = by(vec![id(1), id(10)], text("category"), down);
    assert_eq!(reversed, Ok(array_of(vec![text("t10"), text("t1")])));
    assert_eq!(by(vec![id(1)], array_of(vec![]), None), none);
    // An object of no ID is none, and a term keys its list by its own ID.
    let zero = by(vec![id(0), id(1)], text("category"), fields("names"));
    assert_eq!(zero, Ok(array_of(vec![text("t1")])));
    let keyed_ten = by(vec![id(10)], text("category"), fields("id=>name"));
    assert_eq!(keyed_ten, keyed(text("t10"), 10));
    // An argument without effect, and a query string, which is not served.
    let meta = Some(map_of(&[("update_term_meta_cache", Value::Bool(false))]));
    assert_eq!(by(vec![id(1)], text("category"), meta), all);
    let query = Some(text("fields=ids"));
    assert_eq!(by(vec![id(1)], text("category"), query), Err(Unserved));
    // Without a post that is seen, or without any, there are no terms.
    assert_eq!(by(vec![id(2)], text("category"), None), none);
    assert_eq!(
        by(vec![id(0)], text("category"), fields("count")),
        Ok(text("0"))
    );
    assert_eq!(by(vec![], text("category"), None), none);
    assert_eq!(by(vec![id(1)], text(""), None), none);
    assert_eq!(by(vec![id(1)], text("0"), fields("count")), Ok(text("0")));
    assert_eq!(
        by(vec![id(1)], array_of(vec![text("")]), None),
        Err(Unserved)
    );
    assert_eq!(by(vec![id(1)], Value::Null, None), none);
    // An object ID that is a number or a string, not a list.
    let single = get("wp_get_object_terms", &[id(1), text("category"), text("")]);
    assert!(matches!(single, Ok(Value::Array(ref terms)) if terms.len() == 1));
    let nothing = get(
        "wp_get_object_terms",
        &[id(1), text("category"), Value::Null],
    );
    assert_eq!(single, nothing);
    // The sort: by name, the way PHP's query does, or as asked.
    let ordered = |orderby: &str, order: Value| {
        let args = map_of(&[
            ("orderby", text(orderby)),
            ("order", order),
            ("fields", text("ids")),
        ]);
        by(vec![id(1)], text("category"), Some(args))
    };
    let one = Ok(array_of(vec![id(1)]));
    assert_eq!(ordered("slug", text("asc")), one);
    assert_eq!(ordered("count", text("")), one);
    assert_eq!(ordered("name", id(1)), one);
    assert_eq!(ordered("none", text("DESC")), one);
    // What is not ported is not answered.
    for (taxonomy, args) in [
        (text("nav_menu"), None),
        (text("nope"), None),
        (array_of(vec![text("category"), text("nope")]), None),
        (array_of(vec![id(1)]), None),
        (id(1), None),
        (text("category"), Some(id(3))),
        (text("category"), Some(map_of(&[("hide_empty", id(0))]))),
        (
            text("category"),
            Some(map_of(&[("orderby", text("term_order"))])),
        ),
        (
            text("category"),
            Some(map_of(&[("orderby", text("TERM_ORDER"))])),
        ),
        (text("category"), Some(array_of(vec![text("ids")]))),
    ] {
        assert_eq!(by(vec![id(1)], taxonomy, args), Err(Unserved));
    }
    let many = (1..=101).map(id).collect();
    assert_eq!(by(many, text("category"), None), Err(Unserved));
    let enough = (1..=100).map(id).collect::<Vec<_>>();
    assert!(by(enough, text("category"), None).is_ok());
    // A filter on the answer or its arguments is not bypassed.
    for hook in [
        "wp_get_object_terms_args",
        "get_object_terms",
        "wp_get_object_terms",
    ] {
        let (answer, _) = filtered(vec![(hook, Value::Null)], || {
            by(vec![id(1)], text("category"), None)
        });
        assert_eq!(answer, Err(Unserved), "{hook}");
    }
}

/// `wp_get_post_terms()` and `wp_get_post_categories()` default what PHP's
/// do: all the fields of the tags, the IDs of the categories.
#[test]
fn the_post_terms_have_their_defaults() {
    let get = |name: &str, args: &[Value]| on_shelf(|page, scope| page.get(scope, name, args));
    let id = Value::Int;
    let tags = get("wp_get_post_terms", &[id(1)]).unwrap();
    let Value::Array(terms) = tags else { panic!() };
    assert_eq!(terms.len(), 1);
    assert_eq!(get("wp_get_post_terms", &[]), Ok(array_of(vec![])));
    let names = map_of(&[("fields", text("names"))]);
    let categories = get("wp_get_post_terms", &[id(1), text("category"), names]);
    assert_eq!(categories, Ok(array_of(vec![text("t1")])));
    assert_eq!(
        get("wp_get_post_categories", &[id(1)]),
        Ok(array_of(vec![id(1)]))
    );
    assert_eq!(get("wp_get_post_categories", &[]), Ok(array_of(vec![])));
    let args = map_of(&[("fields", text("names"))]);
    let named = get("wp_get_post_categories", &[id(1), args]);
    assert_eq!(named, Ok(array_of(vec![text("t1")])));
}

/// The shelf with `edit` changing its request, the posts `ids` in the
/// main query, and `tag` run on the first.
fn on_posts<R>(
    ids: &[u64],
    edit: &dyn Fn(&mut Request),
    tag: impl FnOnce(&mut Classic, &Scope<'_>) -> R,
) -> R {
    on_site(Shelf::new(), edit, ids, &|_| false, tag)
}

/// `get_the_content()`: the teaser and a more link, or the whole post where
/// it is the page asked for; the page asked for; the label of the more tag;
/// the password form; the post named by its ID.
#[test]
fn the_content_follows_the_more_tag_and_the_page() {
    let content = |ids: &[u64], edit: &dyn Fn(&mut Request), args: &[Value]| {
        on_posts(ids, edit, |page, scope| {
            page.get(scope, "get_the_content", args)
        })
        .map(|v| v.to_php_string())
    };
    let none = &|_: &mut Request| {};
    let whole = &|request: &mut Request| request.queried_object_id = 9;
    // Short of the post's own page: the teaser, then a link with the label.
    let teaser = content(&[9], none, &[]).unwrap();
    let start = b"<p>A</p> <a href=\"/?page_id=9#more-9\" class=\"more-link\">Go on</a>";
    assert_eq!(teaser, start);
    // An empty text takes no link and no label of the tag.
    assert_eq!(content(&[9], none, &[text("")]).unwrap(), b"<p>A</p>");
    assert_eq!(content(&[9], none, &[text("0")]).unwrap(), b"<p>A</p>");
    // A text given, which the tag's label replaces.
    let given = content(&[9], none, &[text("Read")]).unwrap();
    assert_eq!(given, teaser);
    // The post's own page: all of the page, with the anchor.
    let all = b"<p>A</p><span id=\"more-9\"></span><p>B</p>";
    assert_eq!(content(&[9], whole, &[]).unwrap(), all);
    let strip = [Value::Null, Value::Bool(true)];
    let rest = b"<span id=\"more-9\"></span><p>B</p>";
    assert_eq!(content(&[9], whole, &strip).unwrap(), rest);
    // The second page: no more tag on it, and a page beyond the last is it.
    let second = &|request: &mut Request| request.page = 2;
    assert_eq!(content(&[9], second, &[]).unwrap(), b"<p>C</p>");
    let beyond = &|request: &mut Request| request.page = 9;
    assert_eq!(content(&[9], beyond, &[]).unwrap(), b"<p>C</p>");
    // A teaser marked as none is stripped where the post is shown whole.
    let book = &|request: &mut Request| request.queried_object_id = 11;
    let tail = b"<span id=\"more-11\"></span><p>Z</p>";
    assert_eq!(content(&[11], book, &[]).unwrap(), tail);
    // On a later page of several the teaser stays, as no first page is shown.
    let later = &|request: &mut Request| {
        request.queried_object_id = 22;
        request.page = 2;
    };
    let kept = b"<p>X</p><!--noteaser--><p>Y</p><span id=\"more-22\"></span><p>Z</p>";
    assert_eq!(content(&[22], later, &[]).unwrap(), kept);
    // The default text, with the title.
    let plain = content(&[11], none, &[]).unwrap();
    let link =
        b"class=\"more-link\"><span aria-label=\"Continue reading Book\">(more&hellip;)</span></a>";
    assert!(plain.windows(link.len()).any(|w| w == link), "{plain:?}");
    // A post that asks for a password gives the form, another by its ID.
    let form = content(&[8], none, &[]).unwrap();
    assert!(form.starts_with(b"<form action="), "{form:?}");
    let other = content(
        &[10],
        none,
        &[Value::Null, Value::Bool(false), Value::Int(8)],
    )
    .unwrap();
    assert_eq!(other, form);
    let gone = [Value::Null, Value::Bool(false), Value::Int(2)];
    assert_eq!(content(&[10], none, &gone).unwrap(), b"");
    let by_id = [text(""), Value::Bool(false), Value::Int(9)];
    assert_eq!(content(&[10], none, &by_id).unwrap(), b"<p>A</p>");
    // No page text of a list.
    assert_eq!(content(&[9], none, &[array_of(vec![])]), Err(Unserved));
    assert_eq!(content(&[9], none, &[Value::Null]).unwrap(), teaser);
    // A filter on the link changes it, and is handed the text.
    let (changed, seen) = filtered(vec![("the_content_more_link", text("LINK"))], || {
        content(&[9], none, &[])
    });
    assert_eq!(changed.unwrap(), b"<p>A</p>LINK");
    assert_eq!(seen[0].1[0], text("Go on"));
}

/// `get_post_field()`: the author's ID, and the excerpt of a post that does
/// not ask for a password; no other field or context.
#[test]
fn a_post_field_is_the_author_or_an_open_excerpt() {
    let field = |args: &[Value]| {
        on_shelf(|page, scope| page.get(scope, "get_post_field", args)).map(|v| v.to_php_string())
    };
    let id = Value::Int;
    assert_eq!(field(&[text("post_author")]).unwrap(), b"0");
    assert_eq!(field(&[text("post_author"), id(1)]).unwrap(), b"0");
    assert_eq!(field(&[text("post_excerpt"), id(1)]).unwrap(), b"Ex");
    assert_eq!(field(&[text("post_excerpt"), id(8)]).unwrap(), b"");
    assert_eq!(field(&[text("post_excerpt"), id(2)]).unwrap(), b"");
    let raw = [text("post_excerpt"), id(1), text("raw")];
    assert_eq!(field(&raw).unwrap(), b"Ex");
    let display = [text("post_excerpt"), id(1), text("display")];
    assert_eq!(field(&display).unwrap(), b"Ex");
    let edit = [text("post_excerpt"), id(1), text("edit")];
    assert_eq!(field(&edit), Err(Unserved));
    assert_eq!(field(&[text("post_content"), id(1)]), Err(Unserved));
    assert_eq!(field(&[]), Err(Unserved));
}

/// `wp_link_pages()`: the numbers or the neighbours, with every argument,
/// as a query string or an array, echoed or not; the filters.
#[test]
fn the_pages_of_a_post_link_as_the_arguments_say() {
    let pages = |edit: &dyn Fn(&mut Request), args: &[Value]| {
        on_posts(&[9], edit, |page, scope| {
            page.get(scope, "wp_link_pages", args)
        })
        .map(|v| v.to_php_string())
    };
    let none = &|_: &mut Request| {};
    let quiet = map_of(&[("echo", Value::Int(0))]);
    let numbers = pages(none, std::slice::from_ref(&quiet)).unwrap();
    let expect = "<p class=\"post-nav-links\">Pages: <a href=\"/?page_id=9\" class=\"post-page-numbers\">1</a> <a href=\"/?page_id=9&#038;page=2\" class=\"post-page-numbers\">2</a></p>";
    assert_eq!(String::from_utf8(numbers).unwrap(), expect);
    let styled = map_of(&[
        ("before", text("<nav>")),
        ("after", text("</nav>")),
        ("link_before", text("<i>")),
        ("link_after", text("</i>")),
        ("separator", text(" | ")),
        ("pagelink", text("Page %")),
        ("aria_current", text("step")),
    ]);
    let second = &|request: &mut Request| request.page = 2;
    let current = pages(second, &[styled]).unwrap();
    let current = String::from_utf8(current).unwrap();
    assert!(
        current.starts_with("<nav> <a href=\"/?page_id=9\""),
        "{current}"
    );
    assert!(current.contains("</a> | <span class=\"post-page-numbers current\" aria-current=\"step\"><i>Page 2</i></span></nav>"), "{current}");
    // The neighbours, on the second page and on the first of a whole post.
    let next = map_of(&[
        ("next_or_number", text("next")),
        ("nextpagelink", text("On")),
        ("previouspagelink", text("Back")),
        ("separator", text("/")),
    ]);
    let back = pages(second, std::slice::from_ref(&next)).unwrap();
    let back = String::from_utf8(back).unwrap();
    assert!(
        back.ends_with("class=\"post-page-numbers\">Back</a></p>"),
        "{back}"
    );
    let whole = &|request: &mut Request| request.queried_object_id = 9;
    let onward = String::from_utf8(pages(whole, std::slice::from_ref(&next)).unwrap()).unwrap();
    assert!(
        onward.ends_with("page=2\" class=\"post-page-numbers\">On</a></p>"),
        "{onward}"
    );
    assert!(!onward.contains("Back"), "{onward}");
    assert!(!onward.contains("/<a"), "{onward}");
    // Between the neighbours of a page in the middle, the separator.
    let middle = &|request: &mut Request| {
        request.queried_object_id = 22;
        request.page = 2;
    };
    let both = on_posts(&[22], middle, |page, scope| {
        page.get(scope, "wp_link_pages", std::slice::from_ref(&next))
    })
    .unwrap()
    .to_php_string();
    let both = String::from_utf8(both).unwrap();
    assert!(both.contains(">Back</a>/<a href="), "{both}");
    assert!(both.ends_with(">On</a></p>"), "{both}");
    // Short of the post's own page the neighbours are not shown.
    assert_eq!(pages(none, &[next]).unwrap(), b"");
    // A query string, and the arguments none gives; echoing prints.
    let query = pages(none, &[text("before=<b>&after=</b>&echo=0&nextpagelink=x")]).unwrap();
    assert!(query.starts_with(b"<b> <a href="), "{query:?}");
    assert!(
        pages(none, &[])
            .unwrap()
            .starts_with(b"<p class=\"post-nav-links\">")
    );
    let print = |args: &[Value]| {
        on_shelf_page(&[9], &|_| false, |page, scope| {
            page.print(scope, ("wp_link_pages", args))
        })
    };
    assert!(print(&[]).unwrap().starts_with(b"<p class="));
    assert_eq!(print(&[quiet]).unwrap(), b"");
    assert_eq!(pages(none, &[Value::Int(1)]), Err(Unserved));
    // An argument the defaults lack is kept, and changes nothing here.
    let extra = map_of(&[("custom", text("x")), ("echo", Value::Int(0))]);
    assert_eq!(
        String::from_utf8(pages(none, &[extra]).unwrap()).unwrap(),
        expect
    );
    // A post of one page has no links; a filter's array is the arguments.
    let single = on_shelf(|page, scope| page.get(scope, "wp_link_pages", &[]));
    assert_eq!(single.unwrap(), text(""));
    let args = map_of(&[
        ("before", text("[")),
        ("after", text("]")),
        ("echo", Value::Int(0)),
        ("next_or_number", text("number")),
        ("separator", text(",")),
        ("pagelink", text("%")),
        ("aria_current", text("page")),
        ("link_before", text("")),
        ("link_after", text("")),
    ]);
    let (changed, _) = filtered(vec![("wp_link_pages_args", args)], || pages(none, &[]));
    let changed = changed.unwrap();
    assert!(
        changed.starts_with(b"["),
        "{}",
        String::from_utf8_lossy(&changed)
    );
    let (refused, _) = filtered(vec![("wp_link_pages_args", Value::Int(1))], || {
        pages(none, &[])
    });
    assert_eq!(refused, Err(Unserved));
    // Each link and the whole pass through filters.
    let (links, seen) = filtered(
        vec![
            ("wp_link_pages_link", text("L")),
            ("wp_link_pages", text("ALL")),
        ],
        || pages(none, &[]),
    );
    assert_eq!(links.unwrap(), b"ALL");
    assert_eq!(seen[0].1, vec![Value::Int(1)]);
}

/// The trackback address of the global post, plain or pretty, and the
/// attachment tests of a post named.
#[test]
fn the_trackback_address_and_the_attachment_type() {
    let get = |name: &str, args: &[Value]| on_shelf(|page, scope| page.get(scope, name, args));
    assert_eq!(
        get("get_trackback_url", &[]).unwrap(),
        text("http://site.test/wp-trackback.php?p=10")
    );
    let pretty = Shelf {
        pretty: true,
        ..Shelf::new()
    };
    let url = on_site(pretty, &|_| {}, &[1], &|_| false, |page, scope| {
        page.get(scope, "get_trackback_url", &[])
    });
    assert_eq!(url.unwrap(), text("/trackback/"));
    let (filtered_url, seen) = filtered(vec![("trackback_url", text("T"))], || {
        get("get_trackback_url", &[])
    });
    assert_eq!(filtered_url.unwrap(), text("T"));
    assert_eq!(seen.len(), 1);
    let image = |args: &[Value]| get("wp_attachment_is_image", args).unwrap();
    assert_eq!(image(&[Value::Int(16)]), Value::Bool(true));
    assert_eq!(image(&[Value::Int(9)]), Value::Bool(false));
    assert_eq!(image(&[Value::Int(2)]), Value::Bool(false));
    assert_eq!(image(&[]), Value::Bool(false));
    let is = |args: &[Value]| {
        on_shelf(|page, scope| page.is(scope, "wp_attachment_is_image", args)).unwrap()
    };
    assert!(is(&[Value::Int(17)]));
    assert!(!is(&[Value::Int(1)]) && !is(&[]));
}

/// The links to the images beside an attachment, among those of its
/// parent a visitor sees.
#[test]
fn the_image_links_are_those_of_the_parents_visible_images() {
    let link = |at: u64, name: &str, args: &[Value]| {
        on_posts(&[at], &|_| {}, |page, scope| page.get(scope, name, args))
            .map(|v| v.to_php_string())
    };
    let next = link(16, "get_next_image_link", &[]).unwrap();
    assert!(next.starts_with(b"<a href='"), "{next:?}");
    assert!(next.ends_with(b"</a>"), "{next:?}");
    assert!(next.windows(5).any(|w| w == b"Img17"), "{next:?}");
    assert_eq!(link(16, "get_previous_image_link", &[]).unwrap(), b"");
    let previous = link(17, "get_previous_image_link", &[]).unwrap();
    assert!(previous.windows(5).any(|w| w == b"Img16"), "{previous:?}");
    assert_eq!(link(17, "get_next_image_link", &[]).unwrap(), b"");
    // A post not among them takes the last image's place.
    let outside = link(7, "get_previous_image_link", &[]).unwrap();
    assert!(outside.windows(5).any(|w| w == b"Img16"), "{outside:?}");
    // Without a size, or with `none`, the title is the text.
    let plain = link(16, "get_next_image_link", &[text("none")]).unwrap();
    assert!(plain.ends_with(b">Img17</a>"), "{plain:?}");
    let empty = link(16, "get_next_image_link", &[text("")]).unwrap();
    assert!(empty.ends_with(b">Img17</a>"), "{empty:?}");
    // A text is linked as given, a blank one gives way to the title.
    let go = link(
        16,
        "get_next_image_link",
        &[text("medium"), text("<i>Go</i>")],
    )
    .unwrap();
    assert!(go.ends_with(b"'><i>Go</i></a>"), "{go:?}");
    let blank = link(16, "get_next_image_link", &[text("medium"), text(" ")]).unwrap();
    assert!(blank.ends_with(b"'>Img17</a>"), "{blank:?}");
    // An array size is not ported.
    assert_eq!(
        link(16, "get_next_image_link", &[array_of(vec![])]),
        Err(Unserved)
    );
    // The filters of the link's attributes, each escaped, and of the link.
    let attributes = map_of(&[
        ("href", text("http://x.test/a b?x=1&y=2")),
        ("data-<x>", text("\"q\"")),
    ]);
    let answers = vec![
        ("wp_get_attachment_link_attributes", attributes),
        ("wp_get_attachment_link", text("W")),
    ];
    let args = [text("none"), text("Go")];
    let (answer, seen) = filtered(answers.clone(), || link(16, "get_next_image_link", &args));
    assert_eq!(answer.unwrap(), b"W");
    assert_eq!(seen[0].1, vec![Value::Int(17)]);
    let given = vec![
        Value::Int(17),
        text("none"),
        Value::Bool(true),
        Value::Bool(false),
        text("Go"),
        map_of(&[("alt", text("Img17"))]),
    ];
    assert_eq!(seen[1].1, given);
    let (answer, _) = filtered(answers[..1].to_vec(), || {
        link(16, "get_next_image_link", &args)
    });
    let escaped =
        "<a href='http://x.test/a%20b?x=1&#038;y=2' data-&lt;x&gt;='&quot;q&quot;'>Go</a>";
    assert_eq!(answer.unwrap(), escaped.as_bytes());
    let bare = vec![("wp_get_attachment_link_attributes", Value::Null)];
    let (answer, _) = filtered(bare, || link(16, "get_next_image_link", &args));
    assert_eq!(answer.unwrap(), b"<a>Go</a>");
    // An image without an address is missing, whatever its text.
    let lost = link(23, "get_next_image_link", &args).unwrap();
    assert_eq!(lost, b"Missing Attachment");
    // The filter of the link is handed the image's ID, the size and text.
    let (filtered_link, seen) = filtered(vec![("next_image_link", text("N"))], || {
        link(16, "get_next_image_link", &[])
    });
    assert_eq!(filtered_link.unwrap(), b"N");
    let args = vec![Value::Int(17), text("thumbnail"), Value::Bool(false)];
    assert_eq!(seen, vec![("next_image_link".to_string(), args)]);
    let (printed, _) = filtered(vec![], || {
        on_posts(&[16], &|_| {}, |page, scope| {
            page.print(scope, ("next_image_link", &[]))
        })
    });
    assert!(printed.unwrap().ends_with(b"</a>"));
    // No global post: none to be beside.
    let none = on_posts(&[], &|_| {}, |page, scope| {
        page.get(scope, "get_next_image_link", &[])
    });
    assert_eq!(none, Err(Unserved));
}

/// `get_post_gallery()`: the first gallery of the content, a shortcode's
/// before a block's, the new block format as its figures, the old as its
/// markup; none, or a post asking for a password, is false.
#[test]
fn the_first_gallery_of_a_post() {
    let gallery = |ids: &[u64], args: &[Value]| {
        on_posts(ids, &|_| {}, |page, scope| {
            page.get(scope, "get_post_gallery", args)
        })
    };
    let figure = "<figure><figure class=\"wp-block-image\"><img src=\"a.png\"/></figure></figure>";
    assert_eq!(gallery(&[19], &[]).unwrap(), text(figure));
    let old = "<ul class=\"wp-block-gallery\"><li><img src=\"b.png\"/></li></ul>";
    assert_eq!(gallery(&[20], &[]).unwrap(), text(old));
    // A shortcode, with the post as its ID unless it names one.
    let rendered = gallery(&[18], &[]).unwrap();
    assert!(matches!(rendered, Value::String(_)), "{rendered:?}");
    // The post named by its ID; a draft, none and one that asks are not.
    assert_eq!(gallery(&[10], &[Value::Int(19)]).unwrap(), text(figure));
    for hidden in [2, 99, 8, 21, 1] {
        let args = [Value::Int(hidden)];
        assert_eq!(
            gallery(&[10], &args).unwrap(),
            Value::Bool(false),
            "{hidden}"
        );
    }
    assert_eq!(gallery(&[10], &[]).unwrap(), Value::Bool(false));
    // As an array: the images of the blocks a visitor sees, by their IDs.
    let array = |id: i64| gallery(&[10], &[Value::Int(id), Value::Bool(false)]).unwrap();
    let image = |id: u64| {
        text(&format!(
            "http://site.test/wp-content/uploads/2026/11/i{id}.png"
        ))
    };
    let inner = map_of(&[("ids", text("16")), ("src", array_of(vec![image(16)]))]);
    assert_eq!(array(19), inner);
    let listed = array_of(vec![image(17), image(16)]);
    let listed = map_of(&[("ids", text("17,6,1,-3,16,17")), ("src", listed)]);
    assert_eq!(array(25), listed);
    // Without IDs, the addresses the markup shows.
    assert_eq!(array(20), map_of(&[("src", array_of(vec![text("b.png")]))]));
    let sources = array_of(vec![text("a"), text("\"'c"), text("d")]);
    assert_eq!(array(26), map_of(&[("src", sources)]));
    // A shortcode's own attributes, without the ID it is given.
    let shortcode = map_of(&[("columns", text("2")), ("src", array_of(vec![]))]);
    assert_eq!(array(18), shortcode);
    // Another shortcode of the content is none of them.
    assert_eq!(array(27), shortcode);
    for hidden in [2, 99, 8, 1] {
        assert_eq!(array(hidden), Value::Bool(false), "{hidden}");
    }
    let markup = [Value::Int(19), Value::Bool(true)];
    assert_eq!(gallery(&[10], &markup).unwrap(), text(figure));
    // The filter is handed the post's ID and the galleries found.
    let (filtered_gallery, seen) = filtered(vec![("get_post_gallery", text("G"))], || {
        gallery(&[20], &[])
    });
    assert_eq!(filtered_gallery.unwrap(), text("G"));
    assert_eq!(seen[0].1, vec![Value::Int(20), array_of(vec![text(old)])]);
    // The list of them is filtered first, with the post, where it has any.
    let listed = || vec![("get_post_galleries", array_of(vec![text("L")]))];
    let (first, seen) = filtered(listed(), || gallery(&[20], &[]));
    assert_eq!(first.unwrap(), text("L"));
    assert_eq!(property(&seen[0].1[0], "ID"), Some(&Value::Int(20)));
    let (first, seen) = filtered(listed(), || gallery(&[1], &[]));
    assert_eq!((first.unwrap(), seen.len()), (Value::Bool(false), 0));
}

/// The thumbnail's address goes through the filters of the image and of the
/// URL, the post handed as its ID.
#[test]
fn the_thumbnail_url_is_filtered_with_the_post_as_its_id() {
    let url = |args: &[Value]| {
        on_shelf(|page, scope| page.get(scope, "get_the_post_thumbnail_url", args))
    };
    let image = array_of(vec![
        text("U"),
        Value::Int(3),
        Value::Int(2),
        Value::Bool(true),
    ]);
    let (answer, seen) = filtered(
        vec![
            ("wp_get_attachment_image_src", image),
            ("post_thumbnail_url", text("V")),
        ],
        || url(&[Value::Int(1), text("large")]),
    );
    assert_eq!(answer.unwrap(), text("V"));
    assert_eq!(seen[0].0, "wp_get_attachment_image_src");
    assert_eq!(
        seen[0].1,
        vec![Value::Int(7), text("large"), Value::Bool(false)]
    );
    assert_eq!(seen[1].1, vec![Value::Int(1), text("large")]);
    // The image the first filter gives is the URL, the second left alone.
    let (answer, _) = filtered(
        vec![(
            "wp_get_attachment_image_src",
            array_of(vec![text("W"), Value::Int(1)]),
        )],
        || url(&[Value::Int(1)]),
    );
    assert_eq!(answer.unwrap(), text("W"));
    // A filter that answers no image leaves no URL; no thumbnail, no filter.
    let (answer, seen) = filtered(
        vec![("wp_get_attachment_image_src", Value::Bool(false))],
        || url(&[Value::Int(1)]),
    );
    assert_eq!(answer.unwrap(), Value::Bool(false));
    assert_eq!(seen.len(), 1);
    let (answer, seen) = filtered(vec![("post_thumbnail_url", text("V"))], || {
        url(&[Value::Int(8)])
    });
    assert_eq!((answer.unwrap(), seen.len()), (Value::Bool(false), 0));
    assert_eq!(url(&[Value::Int(1), array_of(vec![])]), Err(Unserved));
}

#[test]
fn a_theme_with_an_attachment_template_has_no_prepended_image() {
    let content = |has: &dyn Fn(&str) -> bool, queried: u64| {
        on_posts(
            &[16],
            &|request| {
                request.attachment = true;
                request.queried_object_id = queried;
            },
            |page, scope| {
                let scope = Scope {
                    has_template: has,
                    ..*scope
                };
                let printed = page.print(&scope, ("the_content", &[]));
                String::from_utf8_lossy(&printed.unwrap()).into_owned()
            },
        )
    };
    let prepended = |text: &str| text.contains("<p class=\"attachment\">");
    assert!(prepended(&content(&|_| false, 16)));
    // Any file of the hierarchy: the type and subtype, the subtype, the type
    // or `attachment.php`, but not a template of another kind.
    for file in ["image-png.php", "png.php", "image.php", "attachment.php"] {
        assert!(!prepended(&content(&|name| name == file, 16)), "{file}");
    }
    assert!(prepended(&content(&|name| name == "video.php", 16)));
    // An attachment not found still has the attachment template.
    assert!(!prepended(&content(&|name| name == "attachment.php", 99)));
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
            global: None,
            has_template: &|_| true,
            custom_background: &|| Ok(false),
            header: &|| None,
            default_headers: &[],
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
fn get(site: &dyn Site, request: &Request, name: &str, args: &[Value]) -> Result<Value, Unserved> {
    asked(site, request, &|scope| classic().get(scope, name, args))
}

/// What `ask` answers over `site` and `request`, under a theme with nothing.
fn asked<R>(site: &dyn Site, request: &Request, ask: &dyn Fn(&Scope<'_>) -> R) -> R {
    let theme = crate::theme::load("twentytwentyfive", None);
    let scope = Scope {
        theme: &theme,
        site,
        request,
        supports: &|_| false,
        menus: &[],
        sidebars: &[],
        global: None,
        has_template: &|_| true,
        custom_background: &|| Ok(false),
        header: &|| None,
        default_headers: &[],
        mods: &|_, default| Ok(default),
    };
    ask(&scope)
}

/// `is_customize_preview()` is the site's answer, and no page is written
/// from right to left.
#[test]
fn a_preview_is_told_from_the_site() {
    for preview in [false, true] {
        let site = Fixture {
            preview,
            ..Fixture::default()
        };
        let is = |name: &str| {
            asked(&site, &Request::default(), &|scope| {
                classic().is(scope, name, &[])
            })
        };
        assert_eq!(is("is_customize_preview"), Ok(preview));
        assert_eq!(is("is_rtl"), Ok(false));
    }
}

/// `wp_get_archives()` answers a type a visitor may view with its list, and
/// any other with nothing at all.
#[test]
fn archives_are_listed_for_the_types_a_visitor_may_view() {
    let site = Shelf::new();
    let archives = |post_type: &str| {
        let args = [("post_type", text(post_type)), ("echo", Value::Int(0))];
        let args = args.map(|(key, value)| (Key::String(key.into()), value));
        let args = [Value::Array(args.to_vec())];
        get(&site, &Request::default(), "wp_get_archives", &args)
    };
    for listed in ["post", "page", "attachment", "book"] {
        assert_eq!(archives(listed), Ok(text("")), "{listed}");
    }
    for hidden in ["secret", "nope"] {
        assert_eq!(archives(hidden), Ok(Value::Null), "{hidden}");
    }
}

/// `get_avatar()` finds a user's address by ID and takes a hash before
/// Gravatar's own hosts as it is; `$args` is an array, whose size, default
/// and alternative text give way to the parameters.
#[test]
fn avatars_are_found_by_user_address_and_hash() {
    let site = Fixture {
        options: HashMap::from([("show_avatars", b"1".as_slice())]),
        users: vec![hyscribe_model::User {
            id: 5,
            email: b"a@b.test".to_vec(),
            ..hyscribe_model::User::default()
        }],
        ..Fixture::default()
    };
    let avatar = |args: &[Value]| get(&site, &Request::default(), "get_avatar", args);
    let image = |args: &[Value]| String::from_utf8(avatar(args).unwrap().to_php_string()).unwrap();
    assert_eq!(image(&[Value::Int(5)]), image(&[text("a@b.test")]));
    assert_ne!(image(&[Value::Int(5)]), image(&[Value::Int(6)]));
    for host in ["sha256", "md5"] {
        let hashed = image(&[text(&format!("0f1e@{host}.gravatar.com"))]);
        assert!(hashed.contains("/avatar/0f1e?"), "{hashed}");
    }
    assert!(!image(&[text("0f1e@b.test")]).contains("/avatar/0f1e?"));
    let with = |given: Value| {
        let args = [Value::Int(5), Value::Int(64), text(""), text(""), given];
        avatar(&args)
    };
    assert_eq!(with(text("class=x")), Err(Unserved));
    let given = |key: &str, value: Value| Value::Array(vec![(Key::String(key.into()), value)]);
    let plain = with(Value::Null).unwrap();
    assert_eq!(with(given("size", Value::Int(10))), Ok(plain.clone()));
    let round = with(given("class", text("round"))).unwrap();
    let round = String::from_utf8(round.to_php_string()).unwrap();
    assert!(round.contains("photo round'"), "{round}");
}

/// The tags that take `echo` or `display` give their markup only where it is
/// false, and print it only where it is true.
#[test]
fn a_tag_gives_its_markup_or_prints_it() {
    let echo = |on: bool| vec![map_of(&[("echo", Value::Bool(on))])];
    let cases: [(&str, [Vec<Value>; 2]); 5] = [
        ("wp_list_pages", [echo(true), echo(false)]),
        ("wp_get_archives", [echo(true), echo(false)]),
        ("wp_page_menu", [echo(true), echo(false)]),
        ("wp_loginout", [vec![], vec![text(""), Value::Bool(false)]]),
        (
            "wp_register",
            [
                vec![],
                vec![text("<li>"), text("</li>"), Value::Bool(false)],
            ],
        ),
    ];
    for (name, [shown, given]) in &cases {
        let get = |args: &[Value]| {
            on_posts(&[9], &|_| {}, |page, scope| page.get(scope, name, args)).unwrap()
        };
        let print = |args: &[Value]| {
            on_posts(&[9], &|_| {}, |page, scope| page.print(scope, (name, args))).unwrap()
        };
        assert_eq!(get(shown), Value::Null, "{name}");
        let markup = get(given);
        assert_eq!(markup, Value::String(print(shown)), "{name}");
        assert_eq!(print(given), b"", "{name}");
    }
    // An address without a page to go to has no links in either.
    let one = [map_of(&[("total", Value::Int(1))])];
    let links = on_posts(&[9], &|_| {}, |page, scope| {
        page.get(scope, "paginate_links", &one)
    });
    assert_eq!(links, Ok(Value::Null));
}

/// The policy's link is none without a policy page.
#[test]
fn no_policy_page_has_no_link() {
    let link = on_posts(&[9], &|_| {}, |page, scope| {
        page.get(scope, "get_the_privacy_policy_link", &[])
    });
    assert_eq!(link, Ok(text("")));
}

/// An argument of the request's query takes the place of one the theme
/// gave of the same name.
#[test]
fn the_query_goes_over_the_arguments_given() {
    let key = |name: &str| Key::String(name.as_bytes().to_vec());
    let given = [(key("a"), text("1")), (key("b"), text("2"))];
    let merged = navigation::merged_args(Some(b"b=3&c=4&page=5"), (b"/?%_%", b"page=%#%"), &given);
    let expected = [
        (key("a"), text("1")),
        (key("b"), text("3")),
        (key("c"), text("4")),
    ];
    assert_eq!(merged, expected);
}

/// `get_attachment_template()` looks for the files of the attachment's type,
/// and of its subtype where it has one.
#[test]
fn the_template_of_an_attachment_follows_its_type() {
    let asked = |id: u64| {
        let names = std::cell::RefCell::new(Vec::new());
        let attachment = &|request: &mut Request| {
            request.attachment = true;
            request.queried_object_id = id;
        };
        on_posts(&[id], attachment, |page, scope| {
            let scope = Scope {
                has_template: &|name| {
                    names.borrow_mut().push(name.to_string());
                    false
                },
                ..*scope
            };
            page.print(&scope, ("the_content", &[])).unwrap();
        });
        names.into_inner()
    };
    assert_eq!(
        asked(16)[..4],
        ["image-png.php", "png.php", "image.php", "attachment.php"]
    );
    assert_eq!(asked(23)[..2], [".php", "attachment.php"]);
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
    // `apply_filters( 'get_pagenum_link', $result )` hands the filter no more.
    assert!(fired[0].2.is_empty());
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
    // A term of an extension's taxonomy is described as a tag's is.
    let own = Fixture {
        taxonomies: vec![crate::types::Taxonomy {
            name: "genre".into(),
            object_types: vec!["post".into()],
            public: true,
            queryable: true,
            hierarchical: false,
            query_var: None,
            rewrite: None,
            rewrite_hierarchical: false,
            label: Vec::new(),
            singular: Vec::new(),
        }],
        terms: vec![(
            "genre",
            Term {
                description: b"Of a kind".to_vec(),
                ..term(12, "Noir")
            },
        )],
        ..Fixture::default()
    };
    assert_eq!(
        get(&own, &request, "term_description", &[Value::Int(12)]),
        Ok(text("<p>Of a kind</p>\n"))
    );
    assert_eq!(
        get(&own, &request, "term_description", &[Value::Int(13)]),
        Ok(text(""))
    );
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
    let whole = args(&[("parent", text(""))]);
    get(&site, &request, "get_categories", &[whole]).unwrap();
    let asked = site.asked.lock().unwrap();
    assert_eq!(asked[0].search.as_deref(), Some("blu"));
    assert_eq!(asked[0].exclude, [1, 2]);
    // A `parent` that is empty is any.
    assert_eq!(asked[2].parent, None);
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
    assert_eq!(link("get_day_link", &[2026, 0, 5]), Err(Unserved));
    assert!(link("get_year_link", &[1]).is_ok());
}

/// `set_url_scheme()` of the header's image: a scheme of word characters is
/// the request's, a protocol relative address `http`, and an address with no
/// scheme before `://` is left as it is.
#[test]
fn header_urls_take_the_request_scheme_as_php_does() {
    let site = Fixture::default();
    let scheme = |url: &str| crate::formatting::set_url_scheme(&site, url.as_bytes());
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
    let site = Fixture {
        options: HashMap::from([("show_avatars", b"1".as_slice())]),
        ..Fixture::default()
    };
    let request = Request::default();
    let avatar = |args: &[Value]| get(&site, &request, "get_avatar", args);
    assert!(avatar(&[Value::Int(5)]).is_ok());
    assert_eq!(avatar(&[text("5")]), avatar(&[Value::Int(5)]));
    assert_ne!(avatar(&[text("5x")]), avatar(&[text("")]));
    assert!(avatar(&[text("")]).is_ok());
    assert_eq!(avatar(&[Value::Array(Vec::new())]), Err(Unserved));
    let given = |more: &[Value]| avatar(&[&[Value::Int(5)], more].concat());
    assert_eq!(given(&[Value::Null]), given(&[Value::Int(0)]));
    let default = |default| given(&[Value::Int(64), default]);
    assert_eq!(default(Value::Bool(true)), default(text("mm")));
    assert_ne!(default(Value::Bool(true)), default(text("1")));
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
        global: None,
        has_template: &|_| true,
        custom_background: &|| Ok(false),
        header: &|| None,
        default_headers: &[],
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
        // With a false display the title is only answered, as a value.
        for quiet in [Value::Bool(false), text(""), Value::Int(0)] {
            assert_eq!(print(&[text("> "), quiet]), Ok(Vec::new()), "{tag}");
        }
    }
}

/// `get_the_author_meta()` and `the_author_meta()` read the page's authors
/// and run both `get_the_author_{$field}` and `the_author_{$field}`; other
/// users and private fields are not served.
#[test]
fn author_meta_follows_its_arguments_and_filters() {
    let user = |id, name: &[u8], bio: &[u8]| hyscribe_model::User {
        id,
        display_name: name.to_vec(),
        nicename: b"nicename".to_vec(),
        login: b"login".to_vec(),
        email: b"u@example.test".to_vec(),
        url: b"https://example.test".to_vec(),
        first_name: b"First".to_vec(),
        last_name: b"Last".to_vec(),
        description: bio.to_vec(),
    };
    let site = Fixture {
        users: vec![
            user(1, b"First Author", b"Bio one"),
            user(2, b"Second Author", b"Bio two"),
            user(9, b"Hidden Author", b"Secret"),
        ],
        ..Fixture::default()
    };
    let request = Request {
        posts: vec![
            Post {
                author: 1,
                ..post(10, "post")
            },
            Post {
                author: 2,
                ..post(11, "post")
            },
        ],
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
        global: None,
        has_template: &|_| true,
        custom_background: &|| Ok(false),
        header: &|| None,
        default_headers: &[],
        mods: &|_, default| Ok(default),
    };
    // The tags read `$authordata`, which the loop's first post sets up;
    // outside a loop PHP answers the empty string.
    let page = || {
        let mut page = classic();
        page.the_post();
        page
    };
    let got = |args: &[Value]| page().get(&scope, "get_the_author_meta", args);
    let printed = |args: &[Value]| page().print(&scope, ("the_author_meta", args));
    assert_eq!(got(&[text("description")]), Ok(text("Bio one")));
    assert_eq!(
        got(&[text("description"), Value::Bool(false)]),
        Ok(text("Bio one"))
    );
    assert_eq!(
        got(&[text("description"), Value::Int(0)]),
        Ok(text("Bio one"))
    );
    assert_eq!(
        got(&[text("description"), Value::Int(1)]),
        Ok(text("Bio one"))
    );
    assert_eq!(
        got(&[text("description"), Value::Int(2)]),
        Ok(text("Bio two"))
    );
    assert_eq!(
        got(&[text("url"), Value::Int(2)]),
        Ok(text("https://example.test"))
    );
    assert_eq!(
        got(&[text("nicename"), Value::Int(1)]),
        Ok(text("nicename"))
    );
    assert_eq!(got(&[text("login"), Value::Int(1)]), Ok(text("login")));
    assert_eq!(got(&[text("ID")]), Ok(Value::Int(1)));
    assert_eq!(got(&[text("display_name")]), Ok(text("First Author")));
    assert_eq!(got(&[text("first_name")]), Ok(text("First")));
    assert_eq!(got(&[text("last_name")]), Ok(text("Last")));
    let outside = classic().get(&scope, "get_the_author_meta", &[text("ID")]);
    assert_eq!(outside, Ok(text("")));
    assert_eq!(printed(&[text("description")]), Ok(b"Bio one".to_vec()));
    assert_eq!(
        printed(&[text("description"), Value::Int(2)]),
        Ok(b"Bio two".to_vec())
    );
    // Unshown users, non-empty non-integers and private fields are unserved.
    assert_eq!(got(&[text("description"), Value::Int(9)]), Err(Unserved));
    assert_eq!(got(&[text("description"), text("1")]), Err(Unserved));
    for private in [
        "user_email",
        "email",
        "user_pass",
        "pass",
        "activation_key",
        "status",
        "nickname",
    ] {
        assert_eq!(got(&[text(private)]), Err(Unserved), "{private}");
        assert_eq!(printed(&[text(private)]), Err(Unserved), "{private}");
    }
    // `the_author_meta()` runs `get_the_author_{mapped}` then `the_author_{raw}`.
    let answers = [
        ("get_the_author_user_url", text("got-url")),
        ("the_author_url", text("shown-url")),
    ];
    let (out, fired) =
        hyscribe_testkit::hooks::recorded(&answers, || printed(&[text("url"), Value::Int(2)]));
    assert_eq!(out, Ok(b"shown-url".to_vec()));
    assert_eq!(fired.len(), 2);
    assert_eq!(fired[0].0, "get_the_author_user_url");
    assert_eq!(fired[0].1, text("https://example.test"));
    assert_eq!(fired[0].2, [Value::Int(2), Value::Int(2)]);
    assert_eq!(fired[1].0, "the_author_url");
    assert_eq!(fired[1].1, text("got-url"));
    assert_eq!(fired[1].2, [Value::Int(2)]);
}

/// The conditional tags of the page's kind follow its request alone.
#[test]
fn the_conditional_tags_of_a_page_s_kind_follow_the_request() {
    let site = Fixture::default();
    let dated = |vars: &[(&str, i64)]| Request {
        date: true,
        vars: map_of(
            &vars
                .iter()
                .map(|(name, to)| (*name, Value::Int(*to)))
                .collect::<Vec<_>>(),
        ),
        ..Request::default()
    };
    let with = |edit: fn(&mut Request)| {
        let mut request = Request::default();
        edit(&mut request);
        request
    };
    for (request, tags) in [
        (Request::default(), &[][..]),
        (with(|r| r.attachment = true), &["is_attachment"]),
        (dated(&[("year", 2024)]), &["is_date", "is_year"]),
        (
            dated(&[("year", 2024), ("monthnum", 5)]),
            &["is_date", "is_month"],
        ),
        (
            dated(&[("monthnum", 5), ("day", 6)]),
            &["is_date", "is_day"],
        ),
        (dated(&[("day", 6), ("hour", 7)]), &["is_date", "is_time"]),
        (with(|r| r.search = Some(b"a".to_vec())), &["is_search"]),
        (with(|r| r.preview = true), &["is_preview"]),
        (with(|r| r.feed = true), &["is_feed"]),
        (with(|r| r.embed = true), &["is_embed"]),
    ] {
        for tag in [
            "is_attachment",
            "is_date",
            "is_year",
            "is_month",
            "is_day",
            "is_time",
            "is_search",
            "is_preview",
            "is_feed",
            "is_embed",
            "in_the_loop",
            "has_custom_logo",
        ] {
            let held = conditional(&site, &request, tag, &[]);
            assert_eq!(held, Ok(tags.contains(&tag)), "{tag} of {tags:?}");
        }
    }
}

/// `has_nav_menu()`: a location the theme registers and a menu fills.
#[test]
fn a_location_has_a_menu_where_the_theme_registers_it() {
    let mods = b"a:1:{s:18:\"nav_menu_locations\";a:2:{s:7:\"primary\";i:2;s:3:\"old\";i:3;}}";
    let site = Fixture {
        options: HashMap::from([("theme_mods_", &mods[..])]),
        ..Fixture::default()
    };
    let has = |args: &[Value]| {
        on_posts(&[], &|_| {}, |page, scope| {
            let menus = ["primary".to_owned(), "footer".to_owned()];
            let scope = Scope {
                site: &site,
                menus: &menus,
                ..*scope
            };
            page.is(&scope, "has_nav_menu", args)
        })
    };
    assert_eq!(has(&[text("primary")]), Ok(true));
    assert_eq!(has(&[text("footer")]), Ok(false));
    assert_eq!(has(&[text("old")]), Ok(false));
    assert_eq!(has(&[]), Err(Unserved));
}

/// A sidebar's widget as the REST API renders it: nothing for one no class
/// registered, none where the sidebar's markup is not ported.
#[test]
fn a_rest_widget_is_rendered_in_its_sidebar() {
    let sidebar = |before: &[u8]| Sidebar {
        id: b"sidebar-1".to_vec(),
        name: Vec::new(),
        class: Vec::new(),
        before_widget: before.to_vec(),
        after_widget: b"</i>".to_vec(),
        before_title: Vec::new(),
        after_title: Vec::new(),
        before_sidebar: Vec::new(),
        after_sidebar: Vec::new(),
        args: Vec::new(),
    };
    let theme = crate::theme::load("twentytwentyfive", None);
    let request = Request::default();
    let settings = b"a:2:{i:2;a:1:{s:4:\"text\";s:1:\"x\";}s:12:\"_multiwidget\";i:1;}";
    let site = Fixture {
        options: [("widget_text", &settings[..])].into(),
        ..Fixture::default()
    };
    let mut rendering = crate::rest::Rendering::new(&theme, &site, &request);
    let mut shown =
        |id: &str, before: &[u8]| rendering.sidebar_widget(id.as_bytes(), &sidebar(before));
    assert_eq!(shown("nope-2", b"<i>"), Some(Vec::new()));
    assert_eq!(shown("text-2", b"%3$s"), None);
    let text = String::from_utf8(shown("text-2", b"<i>").unwrap()).unwrap();
    assert!(text.starts_with("<i>") && text.ends_with("</i>"), "{text}");
    assert!(text.contains("<div class=\"textwidget\">x</div>"), "{text}");
}

/// `is_comment_feed()` as `WP_Query` sets it, and `is_single()` and
/// `is_page()` of a post that is not there.
#[test]
fn a_feed_of_comments_and_a_missing_post_are_known() {
    let site = Fixture::default();
    let asked = |vars: &[(&str, &str)], change: fn(&mut Request)| {
        let entry = |(name, value): &(&str, &str)| (Key::String((*name).into()), text(value));
        let mut request = Request {
            vars: Value::Array(vars.iter().map(entry).collect()),
            feed: true,
            ..Request::default()
        };
        change(&mut request);
        request
    };
    let is = |request: &Request, name: &str, args: &[Value]| {
        conditional(&site, request, name, args).unwrap()
    };
    let comments = |vars: &[(&str, &str)], change| is(&asked(vars, change), "is_comment_feed", &[]);
    let same: fn(&mut Request) = |_| {};
    let single: fn(&mut Request) = |request| request.singular = true;
    assert!(!comments(&[("feed", "rss2")], same));
    assert!(comments(&[("feed", "comments-rss2")], same));
    assert!(comments(&[("feed", "rss2"), ("withcomments", "1")], same));
    assert!(!comments(&[("feed", "rss2"), ("withcomments", "")], same));
    assert!(comments(&[("feed", "rss2")], single));
    assert!(!comments(
        &[("feed", "rss2"), ("withoutcomments", "1")],
        single
    ));
    assert!(!comments(&[("feed", "comments-rss2")], |r| r.not_found = true));
    assert!(!comments(&[("feed", "comments-rss2")], |r| r.feed = false));
    for (var, page) in [("p", false), ("page_id", true), ("pagename", true)] {
        let request = asked(&[(var, "9")], single);
        assert_eq!(is(&request, "is_page", &[]), page, "{var}");
        assert_eq!(is(&request, "is_single", &[]), !page, "{var}");
        assert!(!is(&request, "is_page", &[text("9")]));
        assert!(!is(&request, "is_single", &[text("9")]));
        let archive = asked(&[(var, "9")], same);
        assert!(!is(&archive, "is_page", &[]) && !is(&archive, "is_single", &[]));
    }
}

#[test]
fn missing_posts_go_through_only_the_modified_date_and_time_filters() {
    for (name, args, format) in [
        ("get_the_modified_date", vec![], text("")),
        (
            "get_the_modified_date",
            vec![text("Y"), Value::Null],
            text("Y"),
        ),
        (
            "get_the_modified_time",
            vec![text("H:i"), Value::Int(2)],
            text("H:i"),
        ),
    ] {
        let (answer, fired) = hyscribe_testkit::hooks::recorded(&[(name, text("missing"))], || {
            on_shelf_page(&[], &|_| false, |page, scope| page.get(scope, name, &args))
        });
        assert_eq!(answer, Ok(text("missing")));
        assert!(fired.contains(&(name.into(), Value::Bool(false), vec![format, Value::Null])));
        assert!(!fired.iter().any(|call| call.0 == "get_post_modified_time"));
    }
}

#[test]
fn a_missing_modified_time_can_still_be_printed() {
    on_shelf_page(&[], &|_| false, |page, scope| {
        assert_eq!(
            page.get(scope, "get_the_modified_time", &[]),
            Ok(Value::Bool(false))
        );
        let (shown, fired) = hyscribe_testkit::hooks::recorded(
            &[("get_the_modified_time", text("unknown"))],
            || {
                assert_eq!(page.get(scope, "get_the_time", &[]), Ok(Value::Bool(false)));
                page.print(scope, ("the_modified_time", &[]))
            },
        );
        assert_eq!(shown.unwrap(), b"unknown");
        assert!(!fired.iter().any(|call| call.0 == "get_the_time"));
        assert!(fired.contains(&("the_modified_time".into(), text("unknown"), vec![text("")])));
    });
}

/// `the_title( $before, $after, $display )` prints, and returns the title
/// instead for a false `$display`, nothing for a post without one.
#[test]
fn the_title_prints_or_answers_by_its_display_flag() {
    let titled = Post {
        title: b"Hello".to_vec(),
        ..post(1, "post")
    };
    let args = |display: Value| [text("<b>"), text("</b>"), display];
    let site = Fixture::default();
    let run = |posts: Vec<Post>, display: Value| {
        on_page(&site, posts, (&|_| true, false), |page, scope| {
            let args = args(display);
            (
                page.print(scope, ("the_title", &args)),
                page.get(scope, "the_title", &args),
            )
        })
    };
    let (printed, answered) = run(vec![titled.clone()], Value::Bool(false));
    assert_eq!(printed, Ok(Vec::new()));
    assert_eq!(answered, Ok(text("<b>Hello</b>")));
    let (printed, _) = run(vec![titled], Value::Bool(true));
    assert_eq!(printed, Ok(b"<b>Hello</b>".to_vec()));
    let (printed, answered) = run(vec![post(2, "post")], Value::Bool(false));
    assert_eq!(printed, Ok(Vec::new()));
    assert_eq!(answered, Ok(Value::Null));
    // Away from any post there is no title to answer.
    let args = args(Value::Bool(false));
    assert_eq!(
        get(&site, &Request::default(), "the_title", &args),
        Err(Unserved)
    );
}

/// `the_category()` and `get_the_category_list()` name a post by the last
/// argument as `get_post()` does: one that is none lists no category, and
/// an array, or the `$parents` that links the parents too, is not served.
#[test]
fn the_category_names_its_post_and_refuses_what_is_not_ported() {
    let site = Fixture::default();
    let on_post = |tag: fn(&mut Classic, &Scope<'_>, &[Value]) -> Result<Value, Unserved>,
                   args: Vec<Value>| {
        let shown = on_page(
            &site,
            vec![post(1, "post")],
            (&|_| true, false),
            |page, scope| tag(page, scope, &args),
        );
        shown.map(|value| value.to_php_string())
    };
    let array = Value::Array(vec![(Key::Int(0), text("1"))]);
    let printed = |args: Vec<Value>| {
        on_post(
            |page, scope, args| {
                let shown = page.print(scope, ("the_category", args))?;
                Ok(Value::String(shown))
            },
            args,
        )
    };
    assert_eq!(
        printed(vec![text(", "), text(""), Value::Int(999)]),
        Ok(Vec::new())
    );
    assert_eq!(
        printed(vec![text(", "), text(""), array.clone()]),
        Err(Unserved)
    );
    assert_eq!(printed(vec![text(", "), text("multiple")]), Err(Unserved));
    assert_eq!(printed(vec![text(", ")]), Ok(b"Uncategorized".to_vec()));
    let listed = |args: Vec<Value>| {
        on_post(
            |page, scope, args| page.get(scope, "get_the_category_list", args),
            args,
        )
    };
    assert_eq!(
        listed(vec![text(", "), text(""), Value::Int(999)]),
        Ok(Vec::new())
    );
    assert_eq!(listed(vec![text(", "), text(""), array]), Err(Unserved));
    assert_eq!(listed(vec![text(", "), text("multiple")]), Err(Unserved));
}

/// `get_next_comments_link( $label, $max_page, $page )` before any comments
/// are set up: a link while the next page is one of `$max_page`.
#[test]
fn the_next_comments_link_needs_no_comments_for_a_page_count_given() {
    let site = Fixture::default();
    let next = |args: &[Value]| {
        let shown = on_page(
            &site,
            vec![post(1, "post")],
            (&|_| true, false),
            |page, scope| page.get(scope, "get_next_comments_link", args),
        );
        String::from_utf8(shown.unwrap().to_php_string()).unwrap()
    };
    let label = text("Newer");
    let second = next(&[label.clone(), Value::Int(2)]);
    assert!(second.contains("cpage=2"), "{second}");
    assert!(second.ends_with(">Newer</a>"), "{second}");
    assert_eq!(next(&[label.clone(), Value::Int(2), Value::Int(0)]), second);
    let third = next(&[label.clone(), Value::Int(3), Value::Int(2)]);
    assert!(third.contains("cpage=3"), "{third}");
    assert_eq!(next(&[label.clone(), Value::Int(1)]), "");
    assert_eq!(next(&[label]), "");
}
