// SPDX-License-Identifier: AGPL-3.0-or-later

//! The tags a plugin or a ported theme asks for a post it names, and the
//! text and query tags beside them. What PHP answers is recorded in
//! `theme-tags-ports.tsv`, which the HTTP tests replay.

use super::*;
use crate::classic::text::text_tag;

const NONE: &dyn Fn(&mut Request) = &|_| {};

fn is(ids: &[u64], name: &str, args: &[Value]) -> Result<bool, Unserved> {
    on_posts(ids, NONE, |page, scope| page.is(scope, name, args))
}

fn get(ids: &[u64], name: &str, args: &[Value]) -> Result<Value, Unserved> {
    on_posts(ids, NONE, |page, scope| page.get(scope, name, args))
}

/// A post asks for its password by its ID or as the global one; no post
/// asks for none, and one the visitor may not see is not served.
#[test]
fn a_post_asks_for_its_password() {
    let asks = |ids: &[u64], args: &[Value]| is(ids, "post_password_required", args);
    assert_eq!(asks(&[8], &[]), Ok(true));
    assert_eq!(asks(&[1], &[]), Ok(false));
    assert_eq!(asks(&[1], &[Value::Int(8)]), Ok(true));
    assert_eq!(asks(&[8], &[Value::Int(1)]), Ok(false));
    assert_eq!(asks(&[], &[Value::Int(8)]), Ok(true));
    assert_eq!(asks(&[], &[]), Ok(false));
    assert_eq!(asks(&[], &[Value::Null]), Ok(false));
    assert_eq!(asks(&[1], &[Value::Int(2)]), Err(Unserved));
    assert_eq!(asks(&[8], &[Value::Null, Value::Null]), Err(Unserved));
    let form = get(&[1], "get_the_password_form", &[Value::Int(8)]);
    let form = form.unwrap().to_php_string();
    assert!(form.starts_with(b"<form action="), "{form:?}");
    assert_eq!(
        get(&[8], "get_the_password_form", &[]).map(|v| v.to_php_string()),
        Ok(form)
    );
    let hidden = get(&[1], "get_the_password_form", &[Value::Int(2)]);
    assert_eq!(hidden, Err(Unserved));
}

/// `has_block()` finds a block's opening in a text or a post, a core one
/// with its namespace or without.
#[test]
fn a_block_is_found_in_a_text_or_a_post() {
    let has = |args: &[Value]| is(&[19], "has_block", args);
    for (name, found) in [
        ("gallery", true),
        ("core/gallery", true),
        ("image", true),
        ("gall", false),
        ("own/gallery", false),
    ] {
        assert_eq!(has(&[text(name)]), Ok(found), "{name}");
    }
    let spelled = text("<!-- wp:core/quote --> <!-- wp:own/box {} -->");
    for (name, found) in [
        ("quote", true),
        ("core/quote", true),
        ("own/box", true),
        ("box", false),
    ] {
        assert_eq!(has(&[text(name), spelled.clone()]), Ok(found), "{name}");
    }
    assert_eq!(has(&[text("paragraph"), Value::Int(20)]), Ok(true));
    assert_eq!(has(&[text("paragraph"), Value::Int(2)]), Ok(false));
    assert_eq!(has(&[]), Err(Unserved));
    assert_eq!(has(&[Value::Int(1)]), Err(Unserved));
}

/// An attachment's caption and metadata and a post's parent; false for
/// another post, a missing one and one the visitor may not see.
#[test]
fn a_named_post_gives_its_caption_parent_and_metadata() {
    let of = |name: &str, id: i64| get(&[10], name, &[Value::Int(id)]);
    let no = || Ok(Value::Bool(false));
    assert_eq!(of("wp_get_attachment_caption", 7), Ok(text("Cap")));
    assert_eq!(of("wp_get_attachment_caption", 1), no());
    assert_eq!(of("wp_get_attachment_caption", 2), no());
    assert_eq!(of("wp_get_post_parent_id", 16), Ok(Value::Int(1)));
    assert_eq!(of("wp_get_post_parent_id", 1), Ok(Value::Int(0)));
    assert_eq!(of("wp_get_post_parent_id", 2), no());
    let width = Value::Array(vec![(Key::String(b"width".to_vec()), Value::Int(5))]);
    assert_eq!(of("wp_get_attachment_metadata", 24), Ok(width));
    // An empty array is not kept as one.
    assert_eq!(of("wp_get_attachment_metadata", 23), no());
    assert_eq!(of("wp_get_attachment_metadata", 7), no());
}

/// `get_query_var( 'order' )` as `WP_Query` leaves it; no other var is here.
#[test]
fn the_query_s_order_is_as_wordpress_leaves_it() {
    let order = |vars: &str, args: &[Value]| {
        let edit = |request: &mut Request| {
            request.vars = hyscribe_phpser::parse_str(vars.as_bytes());
        };
        on_posts(&[1], &edit, |page, scope| {
            page.get(scope, "get_query_var", args)
        })
    };
    for (vars, answer) in [
        ("", "DESC"),
        ("order=asc", "ASC"),
        ("order=ASC&orderby=date", "ASC"),
        ("order=bogus", "DESC"),
        ("orderby=rand", ""),
        ("orderby=rand&order=asc", ""),
    ] {
        assert_eq!(order(vars, &[text("order")]), Ok(text(answer)), "{vars}");
    }
    let or = [text("order"), text("x")];
    assert_eq!(order("order=asc", &or), Ok(text("ASC")));
    assert_eq!(order("order=asc", &[text("orderby")]), Err(Unserved));
}

/// The text tags: links made, quotes curled and markup kept as a list says.
#[test]
fn the_text_tags_change_a_text() {
    let linked = get(&[1], "make_clickable", &[text("see http://a.test/b")]);
    let linked = String::from_utf8(linked.unwrap().to_php_string()).unwrap();
    assert!(
        linked.starts_with("see <a href=\"http://a.test/b\""),
        "{linked}"
    );
    let curled = text_tag("wptexturize", &[text("\"a\"")]);
    assert_eq!(curled, Some(Ok(text("&#8220;a&#8221;"))));
    let kept = |allowed: Value| {
        let args = [text("<b>a</b><i>c</i>"), allowed];
        on_posts(&[1], NONE, |page, scope| {
            page.print(scope, ("wp_kses", &args))
        })
    };
    let bold = (Key::String(b"b".to_vec()), Value::Array(Vec::new()));
    assert_eq!(kept(Value::Array(vec![bold])), Ok(b"<b>a</b>c".to_vec()));
    assert_eq!(kept(text("post")), Err(Unserved));
}

/// A plugin's own comments template has the comments of a post shown on its
/// own; the type of a post is told of one the visitor may see.
#[test]
fn a_plugin_s_comments_are_of_a_post_on_its_own() {
    let set_up = |ids: &[u64], singular| {
        let edit = |request: &mut Request| request.singular = singular;
        on_posts(ids, &edit, |page, scope| {
            (page.set_up_comments(scope), page.comments.is_some())
        })
    };
    assert_eq!(set_up(&[1], true), (true, true));
    assert_eq!(set_up(&[1], false), (false, false));
    assert_eq!(set_up(&[], true), (false, false));
    let kind = |given: Option<Value>| {
        on_posts(&[1], NONE, |page, scope| {
            page.type_of(scope, given.as_ref())
        })
    };
    assert_eq!(kind(None).as_deref(), Some("post"));
    assert_eq!(kind(Some(Value::Int(11))).as_deref(), Some("book"));
    assert_eq!(kind(Some(Value::Int(2))), None);
}

/// `get_comments_number()` is the global post's count as its filter answers
/// it, and nothing without a post.
#[test]
fn the_comments_are_counted() {
    let count = || get(&[1], "get_comments_number", &[]);
    assert_eq!(count(), Ok(text("0")));
    let answers = [("get_comments_number", Value::Int(5))];
    let (counted, _) = hyscribe_testkit::hooks::recorded(&answers, count);
    assert_eq!(counted, Ok(Value::Int(5)));
    assert_eq!(get(&[], "get_comments_number", &[]), Err(Unserved));
}
