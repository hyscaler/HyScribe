// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;
use crate::fixture::site;
use crate::site::Request;
use crate::theme::twentytwentyfive;

/// The item `comment` of type `kind` is in a list with `short_ping` as given.
fn item(kind: &str, short_ping: bool) -> String {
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
    let style = Style {
        avatar: 32,
        ol: false,
        short_ping,
        div: false,
        callbacks: None,
    };
    let held = HashSet::new();
    let list = List {
        context: &context,
        all: std::slice::from_ref(&comment),
        held: &held,
        link_page: 0,
        paged: false,
        style: &style,
    };
    list.item(&comment, 0, "pingback even thread-even depth-1")
}

/// `wp_list_comments( array( 'short_ping' => true ) )` prints a pingback or
/// a trackback as the short line and a comment, or either without the
/// argument, as the full item.
#[test]
fn a_short_ping_is_the_authors_link_alone() {
    for kind in ["pingback", "trackback"] {
        let short = item(kind, true);
        assert!(
            short.starts_with("\t\t<li id=\"comment-7\" class=\"pingback even"),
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
