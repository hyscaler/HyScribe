// SPDX-License-Identifier: AGPL-3.0-or-later

use std::sync::{Arc, Mutex};

use hyscribe_model::hooks::{Dispatch, scoped};

use super::*;
use crate::fixture::DefaultInstall;
use crate::site::{Request, Site};
use crate::theme::twentytwentyfive;

/// The default install with pages of its own and some options.
struct Tree {
    base: DefaultInstall,
    pages: Vec<Post>,
    options: Vec<(&'static str, &'static [u8])>,
}

impl Site for Tree {
    fn option(&self, name: &str) -> Option<Vec<u8>> {
        match self.options.iter().find(|(known, _)| *known == name) {
            Some((_, value)) => Some(value.to_vec()),
            None => self.base.option(name),
        }
    }

    fn home_url(&self) -> Vec<u8> {
        self.base.home_url()
    }

    fn post(&self, id: u64) -> Option<Post> {
        self.pages
            .iter()
            .find(|page| page.id == id)
            .cloned()
            .or_else(|| self.base.post(id))
    }

    fn post_terms(&self, post_id: u64, taxonomy: &str) -> Vec<hyscribe_model::Term> {
        self.base.post_terms(post_id, taxonomy)
    }

    fn post_meta(&self, post_id: u64, key: &str) -> Option<Vec<u8>> {
        self.base.post_meta(post_id, key)
    }

    fn query(&self, query: &PostQuery) -> Vec<Post> {
        let mut pages = self.pages.clone();
        let one_of = |ids: &[u64], id: u64| ids.is_empty() || ids.contains(&id);
        pages.retain(|page| {
            !query.exclude.contains(&page.id)
                && one_of(&query.parents, page.parent)
                && one_of(&query.authors, page.author)
                && query
                    .include
                    .as_ref()
                    .is_none_or(|ids| ids.contains(&page.id))
        });
        if matches!(query.order[..], [(OrderBy::Id, false)]) {
            pages.reverse();
        }
        let pages = pages.into_iter().skip(query.offset as usize);
        pages.take(query.limit as usize).collect()
    }
}

fn page(id: u64, parent: u64, title: &str) -> Post {
    Post {
        id,
        parent,
        title: title.as_bytes().to_vec(),
        post_type: "page".into(),
        status: "publish".into(),
        date: "2026-03-04 05:06:07".into(),
        modified: "2027-01-02 03:04:05".into(),
        ..Post::default()
    }
}

fn tree(options: Vec<(&'static str, &'static [u8])>) -> Tree {
    Tree {
        base: DefaultInstall {
            home: b"http://127.0.0.1:8081".to_vec(),
        },
        pages: vec![
            page(10, 0, "Top"),
            page(11, 10, "Child"),
            page(12, 11, "Grand"),
            page(13, 99, "Orphan"),
            page(14, 0, ""),
        ],
        options,
    }
}

fn text(value: &str) -> Value {
    Value::String(value.into())
}

fn args(pairs: &[(&str, Value)]) -> Vec<(Key, Value)> {
    named(
        pairs
            .iter()
            .map(|(name, value)| (*name, value.clone()))
            .collect(),
    )
}

/// `run` over a context for `query` on `site`, hooks answered by `dispatch`.
fn with<R>(
    site: &Tree,
    query: &str,
    dispatch: Option<Arc<dyn Dispatch>>,
    run: impl FnOnce(&Context<'_>) -> R,
) -> R {
    asked(site, &site.base.request(query), dispatch, run)
}

/// [`with`] for a request of its own.
fn asked<R>(
    site: &Tree,
    request: &Request,
    dispatch: Option<Arc<dyn Dispatch>>,
    run: impl FnOnce(&Context<'_>) -> R,
) -> R {
    let theme = twentytwentyfive();
    let context = Context {
        theme: &theme,
        site,
        request,
        post_id: None,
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
    match dispatch {
        Some(dispatch) => scoped(&dispatch, || run(&context)),
        None => run(&context),
    }
}

fn listed(pairs: &[(&str, Value)]) -> String {
    let site = tree(vec![]);
    let given = args(pairs);
    let html = with(&site, "", None, |context| list_pages(context, &given));
    String::from_utf8(html.unwrap()).unwrap()
}

/// Every level, one level, a flat list, a limit, and what a depth below
/// minus one lists.
#[test]
fn depth_decides_what_is_listed() {
    let all = listed(&[("title_li", text(""))]);
    assert!(all.contains("<ul class='children'>\n\t<li class=\"page_item page-item-11"));
    assert!(all.contains("page-item-13"), "orphans follow, flat: {all}");
    let flat = listed(&[("title_li", text("")), ("depth", Value::Int(-1))]);
    assert!(!flat.contains("children'"));
    assert!(flat.contains("page-item-12"));
    let one = listed(&[("title_li", text("")), ("depth", Value::Int(1))]);
    assert!(!one.contains("page-item-11") && !one.contains("page-item-13"));
    assert!(one.contains("page_item_has_children"));
    let two = listed(&[("title_li", text("")), ("depth", Value::Int(2))]);
    assert!(two.contains("page-item-11") && !two.contains("page-item-12"));
    let none = listed(&[("title_li", text("")), ("depth", Value::Int(-2))]);
    assert_eq!(none, "");
}

/// Without a top level item the walk starts from the first one whose parent
/// is not listed, and in a circle of parents from the first.
#[test]
fn a_walk_without_a_top_level_starts_at_a_parent_not_listed() {
    let root = |items: &[(u64, u64)]| walk_root(items, |&item| item);
    assert_eq!(root(&[(12, 11), (11, 10), (15, 9)]), Some(10));
    assert_eq!(root(&[(1, 2), (2, 1)]), Some(2));
    assert_eq!(root(&[]), None);
    let html = listed(&[
        ("include", text("11,12")),
        ("sort_column", text("ID")),
        ("sort_order", text("DESC")),
    ]);
    let (child, grand) = (html.find("page-item-11"), html.find("page-item-12"));
    assert!(child < grand && html.contains("<ul class='children'>"));
}

/// The title item wraps the list, an untitled page is named by its ID, a
/// date follows by its argument and `item_spacing` keeps or drops the
/// white space.
#[test]
fn the_list_is_wrapped_and_dated() {
    let wrapped = listed(&[("depth", Value::Int(1))]);
    assert!(wrapped.starts_with("<li class=\"pagenav\">Pages<ul>"));
    assert!(wrapped.ends_with("</ul></li>"));
    assert!(wrapped.contains(">#14 (no title)</a>"));
    let modified = listed(&[
        ("title_li", text("")),
        ("depth", Value::Int(1)),
        ("show_date", text("modified")),
        ("date_format", text("Y")),
    ]);
    assert!(modified.contains("Top</a> 2027</li>"));
    let created = listed(&[
        ("title_li", text("")),
        ("depth", Value::Int(1)),
        ("show_date", text("1")),
        ("date_format", text("Y")),
    ]);
    assert!(created.contains("Top</a> 2026</li>"));
    let discard = listed(&[("title_li", text("")), ("item_spacing", text("discard"))]);
    assert!(!discard.contains('\n') && !discard.contains('\t'));
    let other = |spacing: &str| listed(&[("item_spacing", text(spacing))]);
    assert_eq!(other("wide"), other("preserve"));
    let spans = listed(&[
        ("title_li", text("")),
        ("depth", Value::Int(1)),
        ("link_before", text("<b>")),
        ("link_after", text("</b>")),
    ]);
    assert!(spans.contains("<b>Top</b></a>"));
}

/// A walker, other types and statuses, a page's meta and an author's login
/// are not a theme's to list by.
#[test]
fn arguments_past_the_published_pages_are_not_taken() {
    let site = tree(vec![]);
    for (name, value) in [
        ("walker", text("Walker_X")),
        ("post_type", text("post")),
        ("post_type", Value::Array(vec![(Key::Int(0), text("page"))])),
        ("post_status", text("draft")),
        ("meta_key", text("_secret")),
        ("meta_value", text("x")),
        ("authors", text("1,admin")),
    ] {
        let given = args(&[(name, value)]);
        let html = with(&site, "", None, |context| list_pages(context, &given));
        assert_eq!(html, None, "{name}");
    }
    let given = args(&[
        ("post_type", text("page")),
        ("post_status", text("publish")),
        ("meta_key", text("")),
        ("walker", Value::Null),
    ]);
    assert!(with(&site, "", None, |context| list_pages(context, &given)).is_some());
}

/// The IDs `given` lists, in order.
fn ids_listed(given: &[(&str, Value)]) -> Vec<u64> {
    let html = listed(given);
    let ids = html.split("page-item-").skip(1);
    ids.map(|rest| {
        let end = rest.find(|c: char| !c.is_ascii_digit());
        rest.get(..end.unwrap()).unwrap().parse().unwrap()
    })
    .collect()
}

/// The arguments that pick pages, over the tree 10 > 11 > 12, 13 whose
/// parent is not listed and 14; as `theme-tags-lists.tsv` has them of PHP.
#[test]
fn arguments_pick_the_pages() {
    let list = |values: &[i64]| {
        let values = values.iter().map(|&id| (Key::Int(id), Value::Int(id)));
        Value::Array(values.collect())
    };
    let int = Value::Int;
    let flat = ("depth", Value::Int(-1));
    for (given, ids) in [
        (vec![("child_of", int(10))], vec![11, 12]),
        (vec![("child_of", int(11))], vec![12]),
        (vec![("child_of", int(-1))], vec![]),
        (vec![("child_of", int(0))], vec![10, 11, 12, 13, 14]),
        (vec![("authors", text("1"))], vec![]),
        (vec![("authors", text("0"))], vec![10, 11, 12, 13, 14]),
        (vec![("include", text("12, 14"))], vec![12, 14]),
        (
            vec![
                ("include", text("12,14")),
                ("child_of", int(10)),
                ("exclude", text("14")),
                ("parent", int(0)),
            ],
            vec![12, 14],
        ),
        (vec![("exclude_tree", int(11))], vec![10, 13, 14]),
        (vec![("exclude_tree", text("11 14"))], vec![10, 13]),
        (vec![("exclude", list(&[12, 14, 0]))], vec![10, 11, 13]),
        (vec![("exclude", text("12 x14"))], vec![10, 11, 13, 14]),
        (vec![("parent", int(0))], vec![10, 14]),
        (vec![("parent", list(&[10, -99]))], vec![11, 13]),
        (vec![("parent", int(-1))], vec![10, 11, 12, 13, 14]),
        (vec![("parent", text("abc"))], vec![10, 11, 12, 13, 14]),
        (vec![("number", int(2))], vec![10, 11]),
        (vec![("number", int(-2))], vec![10, 11]),
        (vec![("number", int(2)), ("offset", int(3))], vec![13, 14]),
        (vec![("number", int(1)), ("offset", int(-3))], vec![13]),
        (vec![("offset", int(3))], vec![10, 11, 12, 13, 14]),
        (
            vec![("number", int(-1)), ("offset", int(3))],
            vec![10, 11, 12, 13, 14],
        ),
        (
            vec![("sort_column", text("ID")), ("sort_order", text("desc"))],
            vec![14, 13, 12, 11, 10],
        ),
    ] {
        let named: Vec<(&str, Value)> = given.iter().cloned().chain([flat.clone()]).collect();
        assert_eq!(ids_listed(&named), ids, "{given:?}");
    }
}

/// The order `get_pages()` asks for: every column in the order given, the
/// title for none.
#[test]
fn pages_are_sorted_by_each_column() {
    let order = |given: &[(&str, Value)]| page_order(&args(given), &PostQuery::default());
    let (column, way) = ("sort_column", "sort_order");
    let title = |ascending| vec![(OrderBy::Title, ascending)];
    assert_eq!(order(&[]), title(true));
    assert_eq!(order(&[(way, text(""))]), title(true));
    assert_eq!(order(&[(way, text("asc"))]), title(true));
    assert_eq!(order(&[(way, text("DESC"))]), title(false));
    assert_eq!(
        order(&[
            (column, text("menu_order, post_modified_gmt")),
            (way, text("DESC"))
        ]),
        [(OrderBy::MenuOrder, false), (OrderBy::Modified, false)]
    );
    assert_eq!(
        order(&[(column, text("modified_gmt\0"))]),
        [(OrderBy::Modified, true)]
    );
}

/// Pages that are each other's parents are listed once.
#[test]
fn a_circle_of_pages_ends() {
    let circle = [page(1, 2, "a"), page(2, 1, "b"), page(3, 2, "c")];
    let ids = |id| -> Vec<u64> {
        let found = page_children(id, &circle);
        found.iter().map(|page| page.id).collect()
    };
    assert_eq!(ids(1), [2, 1, 3]);
    assert_eq!(ids(9), []);
}

/// Pages that are listed none leave no wrapper, and the current page, its
/// ancestors and parent are marked.
#[test]
fn the_current_page_is_marked() {
    let site = tree(vec![]);
    let given = args(&[("title_li", text(""))]);
    let mut request = site.base.request("");
    request.singular = true;
    request.queried_object_id = 12;
    request.home = false;
    let theme = twentytwentyfive();
    let context = Context {
        theme: &theme,
        site: &site,
        request: &request,
        post_id: None,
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
    let html = String::from_utf8(list_pages(&context, &given).unwrap()).unwrap();
    assert!(html.contains("page-item-10 page_item_has_children current_page_ancestor\""));
    assert!(html.contains(
        "page-item-11 page_item_has_children current_page_ancestor current_page_parent\""
    ));
    assert!(html.contains(
        "current_page_item\"><a href=\"http://127.0.0.1:8081/?page_id=12\" aria-current=\"page\""
    ));
    let empty = Tree {
        pages: Vec::new(),
        ..tree(vec![])
    };
    let none = with(&empty, "", None, |context| list_pages(context, &given));
    assert_eq!(none, Some(Vec::new()));
}

/// A page menu: its container, the home item, the exclusion of the page
/// that is the front page, and a container it makes up.
#[test]
fn a_page_menu_is_wrapped() {
    let site = tree(vec![("show_on_front", b"page"), ("page_on_front", b"13")]);
    let menu = |pairs: &[(&str, Value)]| {
        let given = args(pairs);
        let html = with(&site, "", None, |context| wp_page_menu(context, &given));
        String::from_utf8(html.unwrap()).unwrap()
    };
    let plain = menu(&[("depth", Value::Int(1))]);
    assert!(plain.starts_with("<div class=\"menu\"><ul><li class=\"page_item page-item-10"));
    assert!(plain.ends_with("</ul></div>"));
    let home = menu(&[("depth", Value::Int(1)), ("show_home", Value::Bool(true))]);
    assert!(home.contains(
        "<ul><li class=\"current_page_item\"><a href=\"http://127.0.0.1:8081/\">Home</a></li>"
    ));
    assert!(
        !home.contains("page-item-13"),
        "the front page is left out: {home}"
    );
    for one in [Value::Int(1), text("1")] {
        let shown = menu(&[("depth", Value::Int(1)), ("show_home", one)]);
        assert!(shown.contains(">Home</a>"));
    }
    let named = menu(&[
        ("depth", Value::Int(1)),
        ("show_home", text("Start")),
        ("exclude", text("10")),
        ("link_before", text("<i>")),
    ]);
    assert!(named.contains("<i>Start</a>"));
    assert!(named.contains("page-item-14"));
    assert!(!named.contains("page-item-10") && !named.contains("page-item-13"));
    let listed = menu(&[
        ("show_home", Value::Int(1)),
        ("exclude", Value::Array(vec![(Key::Int(0), Value::Int(14))])),
    ]);
    assert!(listed.contains("page-item-10"));
    assert!(!listed.contains("page-item-14") && !listed.contains("page-item-13"));
    let nothing = menu(&[
        ("container", text("")),
        ("menu_id", text("m")),
        ("depth", Value::Int(1)),
    ]);
    assert!(nothing.starts_with("<div id=\"m\" class=\"menu\">"));
    let spaced = menu(&[("item_spacing", text("nope")), ("container", text("nav"))]);
    assert!(spaced.ends_with("</nav>"));
    let from_nav = menu(&[
        ("fallback_cb", text("wp_page_menu")),
        ("item_spacing", text("preserve")),
        ("depth", Value::Int(1)),
    ]);
    assert!(from_nav.starts_with("<div class=\"menu\"><ul>\n<li"));
    let ul = menu(&[
        ("fallback_cb", text("wp_page_menu")),
        ("container", text("ul")),
    ]);
    assert!(ul.starts_with("<ul class=\"menu\"><ul><li"));
}

/// A site with no front page that is a page, and a front page and a page
/// not paged, show Home as the current item; a paged one does not.
#[test]
fn home_is_current_on_the_front_page_only() {
    let site = tree(vec![]);
    let given = args(&[("show_home", Value::Bool(true)), ("depth", Value::Int(1))]);
    let front = with(&site, "", None, |context| wp_page_menu(context, &given));
    assert!(
        String::from_utf8(front.unwrap())
            .unwrap()
            .contains("<li class=\"current_page_item\"><a href=\"http://127.0.0.1:8081/\">Home")
    );
    let other = with(&site, "p=1", None, |context| wp_page_menu(context, &given));
    assert!(
        String::from_utf8(other.unwrap())
            .unwrap()
            .contains("<li ><a href=\"http://127.0.0.1:8081/\">Home")
    );
    let paged = with(&site, "paged=2", None, |context| {
        wp_page_menu(context, &given)
    });
    assert!(
        String::from_utf8(paged.unwrap())
            .unwrap()
            .contains("<li ><a")
    );
}

/// What the filters see and answer.
struct Marks {
    seen: Mutex<Vec<(String, Vec<Value>)>>,
}

impl Dispatch for Marks {
    fn attached(&self, _: &str) -> bool {
        true
    }

    fn filter(&self, hook: &str, value: Value, given: &[Value]) -> Value {
        self.seen
            .lock()
            .unwrap()
            .push((hook.to_string(), given.to_vec()));
        match (hook, value) {
            ("wp_list_pages_excludes", Value::Array(mut ids)) => {
                ids.push((Key::Int(9), text("11")));
                Value::Array(ids)
            }
            ("page_css_class", Value::Array(mut classes)) => {
                classes.push((Key::Int(9), text("extra")));
                Value::Array(classes)
            }
            ("page_menu_link_attributes", Value::Array(mut atts)) => {
                atts.push((Key::String(b"data-x".to_vec()), text("a\"b")));
                atts.push((Key::String(b"rel".to_vec()), text("")));
                atts.push((Key::String(b"hidden".to_vec()), Value::Bool(false)));
                atts.push((Key::String(b"tabindex".to_vec()), Value::Int(0)));
                atts.push((Key::String(b"list".to_vec()), Value::Array(Vec::new())));
                Value::Array(atts)
            }
            ("wp_page_menu_args", Value::Array(mut menu)) => {
                menu.push((Key::String(b"depth".to_vec()), Value::Int(1)));
                Value::Array(menu)
            }
            ("wp_list_pages" | "wp_page_menu", Value::String(mut html)) => {
                html.extend(format!("<{hook}>").bytes());
                Value::String(html)
            }
            (_, value) => value,
        }
    }

    fn action(&self, _: &str, _: &[Value]) {}
}

/// The filters of a page list and a page menu are given the pages, depth,
/// arguments and current page, and what they answer is used.
#[test]
fn the_page_filters_are_applied() {
    let site = tree(vec![]);
    let marks = Arc::new(Marks {
        seen: Mutex::new(Vec::new()),
    });
    let dispatch: Arc<dyn Dispatch> = marks.clone();
    let given = args(&[("title_li", text("")), ("exclude", text("14"))]);
    let html = with(&site, "", Some(dispatch.clone()), |context| {
        list_pages(context, &given)
    });
    let html = String::from_utf8(html.unwrap()).unwrap();
    assert!(
        !html.contains("page-item-11"),
        "excluded by the filter: {html}"
    );
    assert!(html.contains("page_item page-item-10 extra\""));
    assert!(html.contains(
        "<a href=\"http://127.0.0.1:8081/?page_id=10\" data-x=\"a&quot;b\" tabindex=\"0\">"
    ));
    assert!(html.ends_with("<wp_list_pages>"));
    {
        let seen = marks.seen.lock().unwrap();
        let find = |hook: &str| seen.iter().find(|(name, _)| name == hook).unwrap();
        assert_eq!(find("wp_list_pages_excludes").1, Vec::<Value>::new());
        let (_, css) = find("page_css_class");
        assert!(matches!(&css[0], Value::Object { class, .. } if class == b"WP_Post"));
        assert_eq!(css[1], Value::Int(0));
        assert!(matches!(&css[2], Value::Array(_)));
        let (_, all) = find("wp_list_pages");
        assert!(matches!(&all[1], Value::Array(pages) if pages.len() == 3));
    }
    let given = args(&[("container", text("div"))]);
    let menu = with(&site, "", Some(dispatch), |context| {
        wp_page_menu(context, &given)
    });
    let menu = String::from_utf8(menu.unwrap()).unwrap();
    assert!(
        !menu.contains("page-item-11"),
        "depth 1 by the filter: {menu}"
    );
    assert!(menu.ends_with("</ul></div><wp_page_menu>"));
}

/// The page filters are handed a page with a password without its content
/// and excerpt, and any other page with them.
#[test]
fn a_page_with_a_password_crosses_without_its_text() {
    let mut site = tree(vec![]);
    for page in &mut site.pages {
        page.content = b"body".to_vec();
        page.excerpt = b"summary".to_vec();
    }
    site.pages[0].password = b"secret".to_vec();
    let marks = Arc::new(Marks {
        seen: Mutex::new(Vec::new()),
    });
    let dispatch: Arc<dyn Dispatch> = marks.clone();
    let html = with(&site, "", Some(dispatch), |context| {
        list_pages(context, &[])
    });
    assert!(html.is_some());
    let seen = marks.seen.lock().unwrap();
    for hook in [
        "wp_list_pages",
        "page_css_class",
        "page_menu_link_attributes",
    ] {
        let mut pages: Vec<&Value> = Vec::new();
        for (_, given) in seen.iter().filter(|(name, _)| name == hook) {
            match given.get(1) {
                Some(Value::Array(list)) => pages.extend(list.iter().map(|(_, page)| page)),
                _ => pages.push(&given[0]),
            }
        }
        assert!(pages.len() > 1, "{hook}");
        for page in pages {
            let Value::Object { properties, .. } = page else {
                panic!("{hook} is handed a post");
            };
            let field = |name: &str| {
                let key = Key::String(name.into());
                let found = properties.iter().find(|(known, _)| *known == key);
                found.unwrap().1.to_php_string()
            };
            let texts = [field("post_content"), field("post_excerpt")];
            let expected = match field("ID") == b"10" {
                true => [Vec::new(), Vec::new()],
                false => [b"body".to_vec(), b"summary".to_vec()],
            };
            assert_eq!(texts, expected, "{hook}");
        }
    }
}

/// A page whose classes an extension took away has no `class` attribute.
#[test]
fn a_page_without_classes_has_no_class_attribute() {
    let site = tree(vec![]);
    let given = args(&[("title_li", text(""))]);
    let answers = [("page_css_class", Value::Array(Vec::new()))];
    let (html, _) = hyscribe_testkit::hooks::recorded(&answers, || {
        with(&site, "", None, |context| list_pages(context, &given))
    });
    let html = String::from_utf8(html.unwrap()).unwrap();
    assert!(html.starts_with("<li><a href="), "{html}");
}

/// The input and PHP's answer of each line of `kind`
/// (`reference/theme-tags/arguments-golden.php`).
fn golden(kind: &str) -> Vec<(Value, Value)> {
    let decoded = |json: &str| hyscribe_phpser::json_decode(json.as_bytes()).unwrap();
    include_str!("../../tests/golden/tag-arguments.tsv")
        .lines()
        .map(|line| line.split('\t').collect::<Vec<_>>())
        .filter(|fields| fields[0] == kind)
        .map(|fields| (decoded(fields[1]), decoded(fields[2])))
        .collect()
}

/// `wp_list_pages_excludes` is handed the IDs of `exclude`, a text or an
/// array, each once and none of them 0, a page menu's front page last.
#[test]
fn the_pages_left_out_are_read_as_php_reads_them() {
    let site = tree(vec![("show_on_front", b"page"), ("page_on_front", b"13")]);
    for (kind, count) in [("excluded pages", 14), ("excluded from the menu", 6)] {
        let cases = golden(kind);
        assert_eq!(cases.len(), count);
        for (exclude, php) in cases {
            let mut given = args(&[("exclude", exclude.clone())]);
            if count == 6 {
                given.extend(args(&[("show_home", Value::Int(1))]));
            }
            let (_, fired) = hyscribe_testkit::hooks::recorded(&[], || {
                with(&site, "", None, |context| match count {
                    6 => wp_page_menu(context, &given),
                    _ => list_pages(context, &given),
                })
            });
            let handed = fired
                .into_iter()
                .find(|(hook, ..)| hook == "wp_list_pages_excludes");
            assert_eq!(handed.unwrap().1, php, "{kind} {exclude:?}");
        }
    }
    let kept = listed(&[("title_li", text("")), ("exclude", text("10 14"))]);
    assert!(!kept.contains("page-item-10") && !kept.contains("page-item-14"));
    assert!(kept.contains("page-item-13"));
}

/// The default install's page, with `options`.
fn sample(options: Vec<(&'static str, &'static [u8])>) -> Tree {
    Tree {
        base: DefaultInstall {
            home: b"http://example.test".to_vec(),
        },
        pages: vec![page(2, 0, "Sample Page")],
        options,
    }
}

/// The page for posts is marked on a post and an archive, and any page on
/// its own.
#[test]
fn the_page_for_posts_is_marked_where_no_page_is_shown() {
    let site = sample(vec![("page_for_posts", b"2")]);
    let given = args(&[("title_li", text(""))]);
    let cases = golden("listed pages");
    assert_eq!(cases.len(), 3);
    for (vars, php) in cases {
        let query = String::from_utf8(vars.to_php_string()).unwrap();
        let mut request = site.base.request(&query);
        request.queried_object_id = request.post.unwrap_or(1);
        let html = asked(&site, &request, None, |context| list_pages(context, &given));
        assert_eq!(html.map(Value::String), Some(php), "{query}");
    }
}

/// A page menu takes its own `before` and `after` unless it stands in for a
/// navigation menu whose container is no list.
#[test]
fn a_page_menu_is_wrapped_as_php_wraps_it() {
    let site = sample(vec![]);
    let cases = golden("page menu");
    assert_eq!(cases.len(), 7);
    for (given, php) in cases {
        let given = given.as_array().unwrap();
        let menu = with(&site, "p=1", None, |context| wp_page_menu(context, given));
        assert_eq!(menu.map(Value::String), Some(php), "{given:?}");
    }
}

/// An address an extension gives a page's link is escaped as an address,
/// its other attributes as text.
#[test]
fn a_page_s_link_is_escaped_as_an_address() {
    let site = sample(vec![]);
    let given = args(&[("title_li", text(""))]);
    let cases = golden("page link");
    assert_eq!(cases.len(), 3);
    for (href, php) in cases {
        let own = Value::Array(args(&[("href", href.clone()), ("title", href.clone())]));
        let answers = [("page_menu_link_attributes", own)];
        let (html, _) = hyscribe_testkit::hooks::recorded(&answers, || {
            with(&site, "p=1", None, |context| list_pages(context, &given))
        });
        assert_eq!(html.map(Value::String), Some(php), "{href:?}");
    }
}

/// The filters are handed the pages that have children, by their IDs, and
/// nothing of them where none has.
#[test]
fn the_pages_with_children_are_handed_to_the_filters() {
    let cases = golden("pages with children");
    assert_eq!(cases.len(), 5);
    for (listed, php) in cases {
        let number =
            |pair: &Value, at: usize| pair.as_array().unwrap()[at].1.to_int().unsigned_abs();
        let mut site = tree(vec![]);
        site.pages = listed
            .as_array()
            .unwrap()
            .iter()
            .map(|(_, pair)| page(number(pair, 0), number(pair, 1), "A"))
            .collect();
        let (_, fired) = hyscribe_testkit::hooks::recorded(&[], || {
            with(&site, "", None, |context| list_pages(context, &[]))
        });
        let (.., handed) = fired
            .into_iter()
            .rfind(|(hook, ..)| hook == "page_css_class")
            .unwrap();
        let with = get(handed[2].as_array().unwrap(), "pages_with_children");
        assert_eq!(with.unwrap_or(&Value::Null), &php, "{listed:?}");
    }
}

/// The pages `dropdown_pages()` is asked for with `given`.
fn dropdown(pages: &[Post], given: &[(&str, Value)]) -> Option<String> {
    let given = given.iter().map(|(name, value)| (*name, value.clone()));
    let site = |query: &PostQuery| {
        assert_eq!(query.post_types, ["ext_doc"]);
        pages.to_vec()
    };
    dropdown_pages(&site, "ext_doc", &named(given.collect()))
}

fn word(text: &str) -> Value {
    Value::String(text.into())
}

/// A page of the dropdown `id` under `parent`.
fn choice(id: u64, parent: u64) -> Post {
    Post {
        id,
        parent,
        title: format!("<{id}>").into(),
        password: b"secret".to_vec(),
        post_type: "ext_doc".into(),
        status: "publish".into(),
        ..Post::default()
    }
}

/// The arguments a filter gives the dropdown neither widen what it lists nor
/// print markup or a password.
#[test]
fn a_dropdown_takes_plain_arguments() {
    let pages = [choice(1, 0), choice(2, 1)];
    for (name, value, served) in [
        ("post_type", "ext_doc", true),
        ("post_type", "post", false),
        ("post_status", "publish", true),
        ("post_status", "private", false),
        ("meta_key", "", true),
        ("meta_key", "k", false),
        ("meta_value", "v", false),
        ("walker", "W", false),
        ("authors", "admin", false),
    ] {
        let shown = dropdown(&pages, &[(name, word(value))]);
        assert_eq!(shown.is_some(), served, "{name}={value}");
    }
    let types = Value::Array(vec![(Key::Int(0), word("ext_doc"))]);
    assert_eq!(dropdown(&pages, &[("post_type", types)]), None);
    assert_eq!(dropdown(&[], &[]).as_deref(), Some(""));
    let shown = dropdown(
        &pages,
        &[
            ("name", word("a'b")),
            ("class", word("c'")),
            ("value_field", word("post_password")),
            ("show_option_none", word("<i>")),
            ("option_none_value", word("\"")),
            ("show_option_no_change", word("&&")),
            ("selected", Value::Int(2)),
        ],
    );
    assert_eq!(
        shown.unwrap(),
        "<select name='a&#039;b' class='c&#039;' id='a&#039;b'>\n\
         \t<option value=\"-1\">&amp;&amp;</option>\n\
         \t<option value=\"&quot;\">&lt;i&gt;</option>\n\
         \t<option class=\"level-0\" value=\"1\">&lt;1&gt;</option>\n\
         \t<option class=\"level-1\" value=\"2\" selected=\"selected\">&nbsp;&nbsp;&nbsp;&lt;2&gt;</option>\n\
         </select>\n"
    );
}

/// An option's value may be another field of its page, and the pages of a
/// parent are listed though it is not.
#[test]
fn a_dropdown_takes_a_field_and_a_parent() {
    let page = Post {
        name: b"its-name".to_vec(),
        ..choice(2, 1)
    };
    let given = [
        ("parent", Value::Int(1)),
        ("value_field", word("post_name")),
    ];
    let shown = dropdown(&[page], &given).unwrap();
    assert!(shown.contains(" value=\"its-name\">"), "{shown}");
}

/// A page without a title is named by its ID.
#[test]
fn a_dropdown_names_an_untitled_page() {
    let page = Post {
        title: Vec::new(),
        ..choice(2, 0)
    };
    let shown = dropdown(&[page], &[]).unwrap();
    assert!(shown.contains(">#2 (no title)</option>"), "{shown}");
}

/// An option is indented by its depth, to a bound. Without `hierarchical` the
/// pages whose parent is not listed come last, and one is listed once however
/// they loop.
#[test]
fn a_dropdown_lists_each_page_once() {
    let options = |pages: &[Post], depth: i64, tree: i64| {
        let args = [
            ("depth", Value::Int(depth)),
            ("id", word("x")),
            ("hierarchical", Value::Int(tree)),
        ];
        let shown = dropdown(pages, &args).unwrap();
        assert!(
            shown.starts_with("<select name='page_id' id='x'>"),
            "{shown}"
        );
        let ids = shown.split(" value=\"").skip(1);
        let ids = ids.map(|rest| rest.split('"').next().unwrap().parse().unwrap());
        ids.collect::<Vec<u64>>()
    };
    let chain: Vec<Post> = (1..=70).map(|id| choice(id, id - 1)).collect();
    let shown = dropdown(&chain, &[]).unwrap();
    assert!(shown.contains(&format!("{}&lt;64&gt;", "&nbsp;".repeat(63 * 3))));
    assert!(shown.contains(&format!("{}&lt;70&gt;", "&nbsp;".repeat(64 * 3))));
    assert!(!shown.contains(&"&nbsp;".repeat(64 * 3 + 1)));
    assert_eq!(options(&chain, 2, 1), [1, 2]);
    assert_eq!(options(&chain[..3], -1, 1), [1, 2, 3]);
    assert!(options(&chain[..3], -2, 1).is_empty());
    let orphans = [choice(1, 0), choice(5, 9), choice(2, 1)];
    assert_eq!(options(&orphans, 0, 1), [1, 2]);
    assert_eq!(options(&orphans, 0, 0), [1, 2, 5]);
    assert_eq!(options(&orphans, 3, 0), [1, 2]);
    let below = [choice(5, 9), choice(6, 9)];
    assert_eq!(options(&below, 2, 0), [5, 6]);
    let looped = [choice(6, 7), choice(7, 6)];
    let mut found = options(&looped, 0, 0);
    found.sort_unstable();
    assert_eq!(found, [6, 7]);
}
