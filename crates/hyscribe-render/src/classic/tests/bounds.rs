// SPDX-License-Identifier: AGPL-3.0-or-later

//! A text a theme or an extension gives may name a value, or be printed
//! again for each of a list, as often as it likes: what comes of it is
//! bounded, and refused past the bound.

use hyscribe_model::{DateCount, Period};

use super::super::sidebars::Sidebar;
use super::*;

const MIB: usize = 1 << 20;

/// Three of everything a tag lists.
struct Three;

impl Site for Three {
    fn option(&self, name: &str) -> Option<Vec<u8>> {
        let stored: &[u8] = match name {
            "sidebars_widgets" => {
                br#"a:1:{s:4:"side";a:2:{i:0;s:8:"search-2";i:1;s:8:"search-3";}}"#
            }
            "widget_search" => {
                br#"a:2:{i:2;a:1:{s:5:"title";s:0:"";}i:3;a:1:{s:5:"title";s:0:"";}}"#
            }
            _ => return None,
        };
        Some(stored.to_vec())
    }

    fn home_url(&self) -> Vec<u8> {
        Vec::new()
    }

    fn post(&self, id: u64) -> Option<Post> {
        Some(post(id, "post"))
    }

    fn post_terms(&self, _: u64, _: &str) -> Vec<Term> {
        [1, 2, 3].map(|id| term(id, "T")).to_vec()
    }

    fn post_meta(&self, _: u64, _: &str) -> Option<Vec<u8>> {
        None
    }

    fn query(&self, _: &PostQuery) -> Vec<Post> {
        let page = |id| Post {
            status: "publish".into(),
            date: "2026-01-01 00:00:00".into(),
            ..post(id, "page")
        };
        [1, 2, 3].map(page).to_vec()
    }

    fn adjacent_post(
        &self,
        _: &Post,
        _: bool,
        _: Option<(&str, &[u64])>,
        _: &[u64],
        _: &[hyscribe_model::StatusFilter],
    ) -> Option<Post> {
        Some(Post {
            title: vec![b'x'; MIB],
            ..post(2, "post")
        })
    }

    fn date_counts(&self, _: &str, _: Period) -> Vec<DateCount> {
        let count = |month| DateCount {
            year: 2026,
            month,
            day: 1,
            week: 1,
            posts: 1,
        };
        [3, 2, 1].map(count).to_vec()
    }
}

fn x(bytes: usize) -> Value {
    text(&"x".repeat(bytes))
}

/// What the tag `name` answers over [`Three`], the sidebar `side` given as
/// `sidebar`: the bytes of it.
fn answered(name: &str, args: &[Value], sidebar: &[(&str, Value)]) -> Result<usize, Unserved> {
    let mut given = vec![("id", text("side"))];
    given.extend(sidebar.iter().cloned());
    let sidebars: Vec<Sidebar> = Sidebar::registered(&map_of(&given), 1)
        .into_iter()
        .collect();
    let theme = crate::theme::load("twentytwentyfive", None);
    let request = Request {
        posts: vec![post(1, "post")],
        singular: true,
        ..Request::default()
    };
    let scope = Scope {
        theme: &theme,
        site: &Three,
        request: &request,
        supports: &|_| false,
        menus: &[],
        sidebars: &sidebars,
        theme_json: false,
        global: None,
        has_template: &|_| false,
        custom_background: &|| Ok(false),
        header: &|| None,
        mods: &|_, default| Ok(default),
        default_headers: &[],
    };
    let mut page = classic();
    page.the_post();
    match name {
        "dynamic_sidebar" => page
            .dynamic_sidebar(&scope, &args[0])
            .map(|html| html.len()),
        "the_tags" => page.print(&scope, (name, args)).map(|html| html.len()),
        _ => page
            .get(&scope, name, args)
            .map(|answer| answer.to_php_string().len()),
    }
}

/// `navigation_markup_template` naming its links, or its heading, again.
#[test]
fn a_navigation_template_names_its_arguments_within_a_bound() {
    let template = |times: usize| {
        let answers = vec![("navigation_markup_template", text(&"%2$s".repeat(times)))];
        let args = map_of(&[("screen_reader_text", x(MIB))]);
        let shown = || {
            on_shelf(|page, scope| {
                page.print(scope, ("the_post_navigation", std::slice::from_ref(&args)))
            })
        };
        filtered(answers, shown).0.map(|html| html.len())
    };
    assert_eq!(template(8), Ok(8 * MIB));
    assert_eq!(template(9), Err(Unserved));
}

/// `%title` and `%link` of the neighbouring post's link.
#[test]
fn an_adjacent_link_names_the_post_within_a_bound() {
    let link = |format: String, link: String| {
        let args = [text(&format), text(&link)];
        on_shelf(|page, scope| page.print(scope, ("previous_post_link", &args)))
            .map(|html| html.len())
    };
    let one = "x".repeat(MIB);
    assert!(link("%link".repeat(7), one.clone()).is_ok_and(|all| all > 7 * MIB));
    assert_eq!(link("%link".repeat(8), one), Err(Unserved));
    let titled = |times: usize| {
        let args = [text("%link"), text(&"%title".repeat(times))];
        answered("get_previous_post_link", &args, &[])
    };
    assert!(titled(8).is_ok_and(|all| all > 8 * MIB));
    assert_eq!(titled(9), Err(Unserved));
}

/// The `%` of a comments count.
#[test]
fn a_comments_count_is_named_within_a_bound() {
    let counted = |times: usize| {
        let args = [Value::Null, Value::Null, text(&"%".repeat(times))];
        let answers = vec![("get_comments_number", text("1234567"))];
        filtered(answers, || answered("get_comments_number_text", &args, &[])).0
    };
    assert_eq!(counted(2), Ok(2 * "1,234,567".len()));
    assert_eq!(counted(MIB), Err(Unserved));
}

/// What `wp_link_pages()` prints around each page, and what an extension
/// answers for each.
#[test]
fn page_links_are_printed_within_a_bound() {
    let around = |name: &str, bytes: usize| {
        let args = [map_of(&[(name, x(bytes))])];
        on_posts(&[9], &|_| {}, |page, scope| {
            page.get(scope, "wp_link_pages", &args)
        })
        .map(|html| html.to_php_string().len())
    };
    for name in ["link_before", "link_after", "pagelink"] {
        assert!(
            around(name, 3 * MIB).is_ok_and(|all| all > 6 * MIB),
            "{name}"
        );
        assert_eq!(around(name, 4 * MIB), Err(Unserved), "{name}");
    }
    let answers = |bytes| {
        let own = vec![("wp_link_pages_link", x(bytes))];
        filtered(own, || around("before", 1)).0
    };
    assert!(answers(3 * MIB).is_ok());
    assert_eq!(answers(4 * MIB), Err(Unserved));
}

/// The addresses an extension answers for the links of `paginate_links()`.
#[test]
fn page_addresses_of_an_extension_are_printed_within_a_bound() {
    let links = |bytes: usize| {
        let given = [
            ("total", Value::Int(3)),
            ("prev_next", Value::Bool(false)),
            ("show_all", Value::Bool(true)),
        ];
        let own = vec![("paginate_links", x(bytes))];
        filtered(own, || page_links(&given))
            .0
            .map(|links| links.len())
    };
    // The current page has no address.
    assert_eq!(links(3 * MIB), Ok(3));
    assert_eq!(links(4 * MIB), Err(Unserved));
}

/// The separators and wrappers of a list, printed for each of its entries.
#[test]
fn what_is_around_each_entry_is_printed_within_a_bound() {
    let tagged = |name: &str, args: &[Value]| answered(name, args, &[]);
    let quiet =
        |name: &'static str, bytes: usize| map_of(&[("echo", Value::Int(0)), (name, x(bytes))]);
    let limit = 8 * MIB;
    let tags = |bytes| tagged("get_the_tag_list", &[text(""), x(bytes)]);
    assert!(tags(limit / 3).is_ok_and(|all| all > 5 * MIB));
    assert_eq!(tags(limit / 3 + 1), Err(Unserved));
    let printed = |bytes| tagged("the_tags", &[text(""), x(bytes)]);
    assert!(printed(limit / 3).is_ok_and(|all| all > 5 * MIB));
    assert_eq!(printed(limit / 3 + 1), Err(Unserved));
    let categories = |bytes| tagged("get_the_category_list", &[x(bytes)]);
    assert!(categories(limit / 3).is_ok_and(|all| all > 5 * MIB));
    assert_eq!(categories(limit / 3 + 1), Err(Unserved));
    for (tag, before, after) in [
        ("wp_list_pages", "link_before", "link_after"),
        ("wp_get_archives", "before", "after"),
    ] {
        for name in [before, after] {
            let listed = |bytes| tagged(tag, &[quiet(name, bytes)]);
            assert!(
                listed(limit / 3).is_ok_and(|all| all > 7 * MIB),
                "{tag} {name}"
            );
            assert_eq!(listed(limit / 3 + 1), Err(Unserved), "{tag} {name}");
        }
    }
    let dated = |bytes| tagged("wp_list_pages", &[quiet("date_format", bytes)]);
    assert!(dated(limit / 3).is_ok());
    assert_eq!(dated(limit / 3 + 1), Err(Unserved));
    let posts = |bytes| {
        let given = [
            ("echo", Value::Int(0)),
            ("type", text("postbypost")),
            ("before", x(bytes)),
        ];
        tagged("wp_get_archives", &[map_of(&given)])
    };
    assert!(posts(limit / 3).is_ok_and(|all| all > 7 * MIB));
    assert_eq!(posts(limit / 3 + 1), Err(Unserved));
}

/// A sidebar's `before_sidebar` and `before_widget`, formats of its ID, and
/// the widgets of one together.
#[test]
fn a_sidebar_is_printed_within_a_bound() {
    let side = |sidebar: &[(&str, Value)]| answered("dynamic_sidebar", &[text("side")], sidebar);
    let class = ("class", x(MIB));
    let named = |times: usize| ("before_sidebar", text(&"%2$s".repeat(times)));
    assert!(side(&[class.clone(), named(7)]).is_ok_and(|all| all > 7 * MIB));
    assert_eq!(side(&[class, named(9)]), Err(Unserved));
    let widgets = |bytes| side(&[("after_widget", x(bytes))]);
    assert!(widgets(3 * MIB).is_ok_and(|all| all > 6 * MIB));
    assert_eq!(widgets(4 * MIB), Err(Unserved));
}
