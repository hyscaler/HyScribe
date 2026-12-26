// SPDX-License-Identifier: AGPL-3.0-or-later

//! The tags that refuse what they do not port: arguments of a kind PHP
//! would take but this answers none for, and a tag that needs a global post
//! on a page that has none.

use super::*;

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
