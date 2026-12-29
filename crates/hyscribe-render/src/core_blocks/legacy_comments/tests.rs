// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;
use crate::fixture::site;
use crate::site::Request;
use crate::theme::twentytwentyfive;

/// The item `comment` of type `kind` is in a list with `short_ping` as given.
fn item(kind: &str, short_ping: bool) -> String {
    in_list(kind, short_ping, |list, comment| {
        list.own_item(comment, 1, false)
    })
}

/// Runs `probe` over a comment of type `kind` and a list it is in.
fn in_list<T>(kind: &str, short_ping: bool, probe: impl FnOnce(&List<'_, '_>, &Comment) -> T) -> T {
    let theme = twentytwentyfive();
    let site = site(vec![]);
    let request = Request::default();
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
    let comment = Comment {
        id: 7,
        post_id: 1,
        author: b"Pinger".to_vec(),
        author_url: b"https://pinger.test/".to_vec(),
        content: b"Text".to_vec(),
        comment_type: kind.as_bytes().to_vec(),
        ..Comment::default()
    };
    let held = HashSet::new();
    let list = List {
        context: &context,
        held: &held,
        link_page: 0,
        listed_page: 0,
        args: &[],
        max_depth: 5,
        avatar: Some(32),
        ol: false,
        div: false,
        short_ping,
        html5: true,
        item: None,
        end: None,
    };
    probe(&list, &comment)
}

/// The tags at an item's end read the depth of the comment that ends.
#[test]
fn the_end_of_an_item_has_its_own_depth() {
    let class = in_list("", false, |list, comment| {
        let _list = comment_list::open();
        comment_list::start(comment, 3, 0);
        assert_eq!(list.end(&mut true, comment, (1, false)), CLOSE_ITEM);
        let ended = comment_list::printing("comment_class").unwrap();
        let class = comment_list::print(list.context, &ended, ("comment_class", &[])).unwrap();
        String::from_utf8(class).unwrap()
    });
    assert!(class.contains(" depth-2\""), "{class}");
}

/// `comment_class()` answers for the comment being listed; another comment,
/// or a post of its own, is refused on either's account.
#[test]
fn a_class_is_the_listed_comment_s_alone() {
    let printed = |args: &[Value]| {
        in_list("", false, |list, comment| {
            let _list = comment_list::open();
            comment_list::start(comment, 1, 0);
            let current = comment_list::printing("comment_class").unwrap();
            comment_list::print(list.context, &current, ("comment_class", args)).is_ok()
        })
    };
    let class = Value::String(b"own".to_vec());
    assert!(printed(&[class.clone(), Value::Int(7), Value::Null]));
    assert!(!printed(&[class.clone(), Value::Int(8)]));
    assert!(!printed(&[class, Value::Int(7), Value::Int(1)]));
}

/// `wp_list_comments( array( 'short_ping' => true ) )` prints a pingback or
/// a trackback as the short line and a comment, or either without the
/// argument, as the full item.
#[test]
fn a_short_ping_is_the_authors_link_alone() {
    for kind in ["pingback", "trackback"] {
        let short = item(kind, true);
        assert!(
            short.starts_with(&format!("\t\t<li id=\"comment-7\" class=\"{kind} even")),
            "{short}"
        );
        assert!(
            short.contains("Pingback: <a href=\"https://pinger.test/\""),
            "{short}"
        );
        assert!(short.ends_with("\t\t\t</div>\n\t\t"), "{short}");
        assert!(item(kind, false).contains("<article"));
    }
    assert!(item("comment", true).contains("<article"));
    assert!(item("", true).contains("<article"));
}

/// A count a filter answers as the number 1 is not PHP's `'1'`.
#[test]
fn the_heading_counts_the_responses() {
    let post = |comment_count| Post {
        comment_count,
        title: b"T".to_vec(),
        ..Post::default()
    };
    assert_eq!(title(&post(1)), "One response to &#8220;T&#8221;");
    assert_eq!(title(&post(2)), "2 responses to &#8220;T&#8221;");
    let answers = [("get_comments_number", Value::Int(1))];
    let (heading, _) = hyscribe_testkit::hooks::recorded(&answers, || title(&post(2)));
    assert_eq!(heading, "1 response to &#8220;T&#8221;");
}
