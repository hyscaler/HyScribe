// SPDX-License-Identifier: AGPL-3.0-or-later

//! The tags that refuse what they do not port: arguments of a kind PHP
//! would take but this answers none for, and a tag that needs a global post
//! on a page that has none.

use super::*;
use crate::core_blocks::comment_list;

fn bad() -> Value {
    Value::Int(1)
}

fn array() -> Value {
    map_of(&[("x", Value::Int(1))])
}

/// More terms to leave out than a link takes.
fn many() -> Value {
    Value::Array(
        (0..101)
            .map(|at| (Key::Int(at), Value::Int(at + 1)))
            .collect(),
    )
}

fn object() -> Value {
    Value::Object {
        class: b"stdClass".to_vec(),
        properties: Vec::new(),
    }
}

fn excluding(terms: Value) -> Value {
    map_of(&[("exclude", terms)])
}

/// The names and arguments `get` refuses, on a page with the post 9 and on
/// one without a post.
fn refused_values(on_post: bool) -> Vec<(&'static str, Vec<Value>)> {
    let mut cases = vec![
        ("paginate_links", vec![bad()]),
        ("wp_list_pages", vec![bad()]),
        ("wp_get_archives", vec![bad()]),
        ("wp_page_menu", vec![bad()]),
        ("get_categories", vec![bad()]),
        ("wp_logout_url", vec![]),
        ("get_avatar", vec![]),
        ("get_avatar", vec![text("99999999999999999999999999")]),
        (
            "wp_get_post_terms",
            vec![Value::Int(9), text("category"), bad()],
        ),
        ("wp_get_post_categories", vec![Value::Int(9), bad()]),
        (
            "wp_get_object_terms",
            vec![Value::Int(9), text("category"), bad()],
        ),
        ("get_the_category", vec![array()]),
        ("wp_get_object_terms", vec![many(), text("category")]),
        ("get_the_date", vec![text(""), array()]),
        ("get_post_thumbnail_id", vec![array()]),
        (
            "get_the_post_thumbnail_url",
            vec![array(), text("thumbnail")],
        ),
        ("get_the_post_thumbnail_caption", vec![array()]),
        ("get_post_class", vec![text(""), array()]),
        ("get_post_mime_type", vec![array()]),
        ("get_post_format", vec![array()]),
        ("get_page_template_slug", vec![array()]),
        (
            "get_the_content",
            vec![Value::Null, Value::Bool(false), array()],
        ),
        ("get_post_field", vec![text("post_author"), array()]),
        (
            "get_previous_post_link",
            vec![text(""), text(""), Value::Bool(false), many()],
        ),
        (
            "get_next_post_link",
            vec![text(""), text(""), Value::Bool(false), many()],
        ),
        ("wp_attachment_is_image", vec![array()]),
        ("get_post_gallery", vec![array()]),
        ("wp_get_post_terms", vec![Value::Int(9), text("nope")]),
        (
            "wp_get_post_categories",
            vec![Value::Int(9), map_of(&[("orderby", text("term_order"))])],
        ),
        ("get_categories", vec![excluding(object())]),
    ];
    if on_post {
        cases.extend([
            ("get_adjacent_post", vec![Value::Bool(false), many()]),
            ("get_previous_post", vec![Value::Bool(false), many()]),
            ("get_next_post", vec![Value::Bool(false), many()]),
            ("paginate_comments_links", vec![bad()]),
        ]);
    } else {
        cases.extend([
            ("get_trackback_url", vec![]),
            ("wp_attachment_is_image", vec![]),
            ("get_previous_image_link", vec![]),
            ("get_next_image_link", vec![]),
            ("get_post_gallery", vec![]),
            ("get_comment_text", vec![]),
        ]);
    }
    cases
}

#[test]
fn values_not_ported_are_not_served() {
    let mut wrong = Vec::new();
    for on_post in [true, false] {
        let ids: &[u64] = if on_post { &[9] } else { &[] };
        for (name, args) in refused_values(on_post) {
            let got = on_posts(ids, &|_| {}, |page, scope| page.get(scope, name, &args));
            if got != Err(Unserved) {
                wrong.push(format!("{name} {on_post}: {got:?}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn printed_tags_not_ported_are_not_served() {
    let mut wrong = Vec::new();
    let cases: Vec<(&str, Vec<Value>)> = vec![
        ("wp_get_archives", vec![bad()]),
        ("wp_page_menu", vec![bad()]),
        ("wp_list_comments", vec![bad()]),
        ("wp_list_pages", vec![bad()]),
        ("have_comments", vec![bad()]),
        (
            "previous_post_link",
            vec![text(""), text(""), Value::Bool(false), many()],
        ),
        (
            "next_post_link",
            vec![text(""), text(""), Value::Bool(false), many()],
        ),
    ];
    for on_post in [true, false] {
        let ids: &[u64] = if on_post { &[9] } else { &[] };
        for (name, args) in &cases {
            let got = on_posts(ids, &|_| {}, |page, scope| page.print(scope, (name, args)));
            if got != Err(Unserved) {
                wrong.push(format!("{name} {on_post}: {got:?}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// A page of links that would be longer or more than a page may hold, and a
/// link to the posts around one whose excluded terms are more than a link
/// takes, are not served.
#[test]
fn links_past_the_bounds_of_a_page_are_not_served() {
    let paged = &|request: &mut Request| request.max_pages = 5;
    let long = map_of(&[("base", text("%_%")), ("format", text(&"x".repeat(70_000)))]);
    let many_pages = map_of(&[
        ("total", Value::Int(1 << 40)),
        ("show_all", Value::Bool(true)),
    ]);
    for args in [long, many_pages] {
        for tag in ["the_posts_pagination", "paginate_links"] {
            let printed = on_posts(&[9], paged, |page, scope| {
                page.print(scope, (tag, std::slice::from_ref(&args)))
            });
            assert_eq!(printed, Err(Unserved), "{tag}");
        }
        let got = on_posts(&[9], paged, |page, scope| {
            page.get(scope, "paginate_links", std::slice::from_ref(&args))
        });
        assert_eq!(got, Err(Unserved));
    }
    let excluded = map_of(&[("excluded_terms", many())]);
    let printed = on_posts(&[9], &|_| {}, |page, scope| {
        page.print(
            scope,
            ("the_post_navigation", std::slice::from_ref(&excluded)),
        )
    });
    assert_eq!(printed, Err(Unserved));
}

/// The tags of a post's terms have no terms for a post none names, as
/// PHP's post ID defaults to 0.
#[test]
fn the_terms_of_no_post_are_none() {
    let terms = |name: &str, args: &[Value]| {
        on_posts(&[9], &|_| {}, |page, scope| page.get(scope, name, args))
    };
    let none = Ok(Value::Array(Vec::new()));
    assert_eq!(terms("wp_get_post_categories", &[]), none);
    assert_eq!(terms("wp_get_post_terms", &[]), none);
    assert_ne!(terms("wp_get_post_categories", &[Value::Int(9)]), none);
}

/// The conditional tags refuse arguments they do not port, and a header
/// where the theme's mods cannot be read.
#[test]
fn conditional_tags_refuse_what_they_do_not_port() {
    let cases = [
        ("wp_attachment_is_image", vec![array()]),
        ("is_sticky", vec![array()]),
        ("comments_open", vec![Value::Int(5)]),
        ("has_header_image", vec![bad()]),
        ("is_nav_menu", vec![]),
    ];
    for (name, args) in cases {
        let got = on_posts(&[9], &|_| {}, |page, scope| page.is(scope, name, &args));
        assert_eq!(got, Err(Unserved), "{name}");
    }
    let header = on_posts(&[9], &|_| {}, |page, scope| {
        let scope = Scope {
            mods: &|_, _| Err(Unserved),
            ..*scope
        };
        page.is(&scope, "has_header_image", &[])
    });
    assert_eq!(header, Err(Unserved));
}

/// The tags of the global post, and of a comment being listed, are refused
/// on a page without a post.
#[test]
fn tags_of_a_post_are_refused_without_one() {
    let print = |name: &str| on_posts(&[], &|_| {}, |page, scope| page.print(scope, (name, &[])));
    for name in ["the_post_thumbnail", "comments_number"] {
        assert_eq!(print(name), Err(Unserved), "{name}");
    }
    let _list = comment_list::open();
    comment_list::start(&hyscribe_model::Comment::default(), 1, 0);
    assert_eq!(print("comment_ID"), Err(Unserved));
    let got = on_posts(&[], &|_| {}, |page, scope| {
        page.get(scope, "get_comment_ID", &[])
    });
    assert_eq!(got, Err(Unserved));
}

/// A theme's texts that repeat a comment count or a date past what a page
/// may hold are refused where the link is made, the next post's too.
#[test]
fn texts_that_repeat_too_much_are_refused() {
    let many = |place: &str, count: usize| text(&place.repeat(count));
    let commented = &|request: &mut Request| request.posts[0].comment_count = 1_000_000;
    let popup = on_posts(&[9], commented, |page, scope| {
        let args = [Value::Null, Value::Null, many("%", 1 << 20)];
        page.print(scope, ("comments_popup_link", &args))
    });
    assert_eq!(popup, Err(Unserved));
    let navigation = |name: &str| {
        let args = map_of(&[
            (name, many("%date", 1_300_000)),
            ("excluded_terms", text("1")),
        ]);
        on_posts(&[9], &|_| {}, |page, scope| {
            page.get(scope, "get_the_post_navigation", &[args])
        })
    };
    assert_eq!(navigation("prev_text"), Err(Unserved));
    assert_eq!(navigation("next_text"), Err(Unserved));
}
