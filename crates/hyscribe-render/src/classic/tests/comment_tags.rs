// SPDX-License-Identifier: AGPL-3.0-or-later

//! The comment links and pagination tags of `classic/comment_tags.rs` over a
//! post with four comments, one to a page, as PHP answered them
//! (`theme-tags-hello-elementor.tsv`, `page_comments=1&comments_per_page=1`):
//! on the newest page and on the first.

use hyscribe_phpser::{encode, parse_str};

use super::archive_tags::site;
use super::*;

fn query(args: &str) -> Value {
    parse_str(args.as_bytes())
}

/// What a post of four comments answers: the address, then each tag as
/// printed (`P`), as a value (`G`) or as a serialized value (`S`), its
/// arguments and PHP's answer.
#[allow(clippy::type_complexity)]
fn recorded() -> Vec<(
    &'static str,
    Vec<(char, &'static str, Vec<Value>, &'static str)>,
)> {
    vec![
        (
            "/?p=1",
            vec![
                (
                    'P',
                    "the_comments_navigation",
                    vec![],
                    "\n\t<nav class=\"navigation comment-navigation\" aria-label=\"Comments\">\n\t\t<h2 class=\"screen-reader-text\">Comments navigation</h2>\n\t\t<div class=\"nav-links\"><div class=\"nav-previous\"><a href=\"http://127.0.0.1:8081/?p=1&#038;cpage=3#comments\" >Older comments</a></div></div>\n\t</nav>",
                ),
                ('G', "get_comment_pages_count", vec![], "4"),
                (
                    'S',
                    "get_previous_comments_link",
                    vec![],
                    "s:86:\"<a href=\"http://127.0.0.1:8081/?p=1&#038;cpage=3#comments\" >&laquo; Older Comments</a>\";",
                ),
                (
                    'S',
                    "get_previous_comments_link",
                    vec![text("Back & forth")],
                    "s:81:\"<a href=\"http://127.0.0.1:8081/?p=1&#038;cpage=3#comments\" >Back &#038; forth</a>\";",
                ),
                ('S', "get_next_comments_link", vec![], "N;"),
                // A page given stands for the query var's: these are the
                // answers recorded for the first page and the newest.
                (
                    'S',
                    "get_next_comments_link",
                    vec![text(""), Value::Int(0), Value::Int(1)],
                    "s:86:\"<a href=\"http://127.0.0.1:8081/?p=1&#038;cpage=2#comments\" >Newer Comments &raquo;</a>\";",
                ),
                (
                    'S',
                    "get_next_comments_link",
                    vec![text(""), Value::Int(0), Value::Null],
                    "N;",
                ),
                (
                    'S',
                    "get_previous_comments_link",
                    vec![text(""), Value::Int(1)],
                    "N;",
                ),
                (
                    'S',
                    "get_previous_comments_link",
                    vec![text(""), Value::Int(4)],
                    "s:86:\"<a href=\"http://127.0.0.1:8081/?p=1&#038;cpage=3#comments\" >&laquo; Older Comments</a>\";",
                ),
                (
                    'S',
                    "get_next_comments_link",
                    vec![text("More"), Value::Int(5)],
                    "s:55:\"<a href=\"http://127.0.0.1:8081/?p=1#comments\" >More</a>\";",
                ),
                (
                    'P',
                    "previous_comments_link",
                    vec![text("&larr; Before")],
                    "<a href=\"http://127.0.0.1:8081/?p=1&#038;cpage=3#comments\" >&larr; Before</a>",
                ),
                (
                    'P',
                    "next_comments_link",
                    vec![text("After &rarr;"), Value::Int(9)],
                    "<a href=\"http://127.0.0.1:8081/?p=1&#038;cpage=5#comments\" >After &rarr;</a>",
                ),
                (
                    'P',
                    "paginate_comments_links",
                    vec![],
                    "<a class=\"prev page-numbers\" href=\"/?p=1&#038;cpage=3#comments\">&laquo; Previous</a>\n<a class=\"page-numbers\" href=\"/?p=1&#038;cpage=1#comments\">1</a>\n<a class=\"page-numbers\" href=\"/?p=1&#038;cpage=2#comments\">2</a>\n<a class=\"page-numbers\" href=\"/?p=1&#038;cpage=3#comments\">3</a>\n<span aria-current=\"page\" class=\"page-numbers current\">4</span>",
                ),
                (
                    'S',
                    "paginate_comments_links",
                    vec![query("type=array&echo=")],
                    "a:5:{i:0;s:84:\"<a class=\"prev page-numbers\" href=\"/?p=1&#038;cpage=3#comments\">&laquo; Previous</a>\";i:1;s:64:\"<a class=\"page-numbers\" href=\"/?p=1&#038;cpage=1#comments\">1</a>\";i:2;s:64:\"<a class=\"page-numbers\" href=\"/?p=1&#038;cpage=2#comments\">2</a>\";i:3;s:64:\"<a class=\"page-numbers\" href=\"/?p=1&#038;cpage=3#comments\">3</a>\";i:4;s:63:\"<span aria-current=\"page\" class=\"page-numbers current\">4</span>\";}",
                ),
                (
                    'S',
                    "paginate_comments_links",
                    vec![query(
                        "type=list&echo=&prev_text=<&next_text=>&add_fragment=",
                    )],
                    "s:375:\"<ul class='page-numbers'>\n\t<li><a class=\"prev page-numbers\" href=\"/?p=1&#038;cpage=3\"><</a></li>\n\t<li><a class=\"page-numbers\" href=\"/?p=1&#038;cpage=1\">1</a></li>\n\t<li><a class=\"page-numbers\" href=\"/?p=1&#038;cpage=2\">2</a></li>\n\t<li><a class=\"page-numbers\" href=\"/?p=1&#038;cpage=3\">3</a></li>\n\t<li><span aria-current=\"page\" class=\"page-numbers current\">4</span></li>\n</ul>\n\";",
                ),
                (
                    'S',
                    "paginate_comments_links",
                    vec![query("echo=&total=4&current=2&base=/c/%25%23%25/&format=")],
                    "s:379:\"<a class=\"prev page-numbers\" href=\"/c/1/?p=1#comments\">&laquo; Previous</a>\n<a class=\"page-numbers\" href=\"/c/1/?p=1#comments\">1</a>\n<span aria-current=\"page\" class=\"page-numbers current\">2</span>\n<a class=\"page-numbers\" href=\"/c/3/?p=1#comments\">3</a>\n<a class=\"page-numbers\" href=\"/c/4/?p=1#comments\">4</a>\n<a class=\"next page-numbers\" href=\"/c/3/?p=1#comments\">Next &raquo;</a>\";",
                ),
                (
                    'P',
                    "the_comments_pagination",
                    vec![],
                    "\n\t<nav class=\"navigation comments-pagination\" aria-label=\"Comments pagination\">\n\t\t<h2 class=\"screen-reader-text\">Comments pagination</h2>\n\t\t<div class=\"nav-links\"><a class=\"prev page-numbers\" href=\"/?p=1&#038;cpage=3#comments\">&laquo; Previous</a>\n<a class=\"page-numbers\" href=\"/?p=1&#038;cpage=1#comments\">1</a>\n<a class=\"page-numbers\" href=\"/?p=1&#038;cpage=2#comments\">2</a>\n<a class=\"page-numbers\" href=\"/?p=1&#038;cpage=3#comments\">3</a>\n<span aria-current=\"page\" class=\"page-numbers current\">4</span></div>\n\t</nav>",
                ),
                (
                    'P',
                    "the_comments_pagination",
                    vec![query(
                        "prev_text=Old&next_text=New&screen_reader_text=Pages&type=array",
                    )],
                    "\n\t<nav class=\"navigation comments-pagination\" aria-label=\"Pages\">\n\t\t<h2 class=\"screen-reader-text\">Pages</h2>\n\t\t<div class=\"nav-links\"><a class=\"prev page-numbers\" href=\"/?p=1&#038;cpage=3#comments\">Old</a>\n<a class=\"page-numbers\" href=\"/?p=1&#038;cpage=1#comments\">1</a>\n<a class=\"page-numbers\" href=\"/?p=1&#038;cpage=2#comments\">2</a>\n<a class=\"page-numbers\" href=\"/?p=1&#038;cpage=3#comments\">3</a>\n<span aria-current=\"page\" class=\"page-numbers current\">4</span></div>\n\t</nav>",
                ),
                (
                    'P',
                    "the_comments_navigation",
                    vec![query(
                        "prev_text=Back&next_text=Forward&screen_reader_text=Discussion&class=discuss",
                    )],
                    "\n\t<nav class=\"navigation discuss\" aria-label=\"Discussion\">\n\t\t<h2 class=\"screen-reader-text\">Discussion</h2>\n\t\t<div class=\"nav-links\"><div class=\"nav-previous\"><a href=\"http://127.0.0.1:8081/?p=1&#038;cpage=3#comments\" >Back</a></div></div>\n\t</nav>",
                ),
            ],
        ),
        (
            "/?p=1&cpage=1",
            vec![
                (
                    'P',
                    "the_comments_navigation",
                    vec![],
                    "\n\t<nav class=\"navigation comment-navigation\" aria-label=\"Comments\">\n\t\t<h2 class=\"screen-reader-text\">Comments navigation</h2>\n\t\t<div class=\"nav-links\"><div class=\"nav-next\"><a href=\"http://127.0.0.1:8081/?p=1&#038;cpage=2#comments\" >Newer comments</a></div></div>\n\t</nav>",
                ),
                ('G', "get_comment_pages_count", vec![], "4"),
                ('S', "get_previous_comments_link", vec![], "N;"),
                (
                    'S',
                    "get_previous_comments_link",
                    vec![text(""), Value::Int(4)],
                    "s:86:\"<a href=\"http://127.0.0.1:8081/?p=1&#038;cpage=3#comments\" >&laquo; Older Comments</a>\";",
                ),
                (
                    'S',
                    "get_next_comments_link",
                    vec![text(""), Value::Int(0), Value::Int(4)],
                    "N;",
                ),
                // A page that is none is the first.
                (
                    'S',
                    "get_next_comments_link",
                    vec![text(""), Value::Int(0), text("x")],
                    "s:86:\"<a href=\"http://127.0.0.1:8081/?p=1&#038;cpage=2#comments\" >Newer Comments &raquo;</a>\";",
                ),
                (
                    'S',
                    "get_previous_comments_link",
                    vec![text("Back & forth")],
                    "N;",
                ),
                (
                    'S',
                    "get_next_comments_link",
                    vec![],
                    "s:86:\"<a href=\"http://127.0.0.1:8081/?p=1&#038;cpage=2#comments\" >Newer Comments &raquo;</a>\";",
                ),
                (
                    'S',
                    "get_next_comments_link",
                    vec![text("More"), Value::Int(5)],
                    "s:68:\"<a href=\"http://127.0.0.1:8081/?p=1&#038;cpage=2#comments\" >More</a>\";",
                ),
                (
                    'P',
                    "previous_comments_link",
                    vec![text("&larr; Before")],
                    "",
                ),
                (
                    'P',
                    "next_comments_link",
                    vec![text("After &rarr;"), Value::Int(9)],
                    "<a href=\"http://127.0.0.1:8081/?p=1&#038;cpage=2#comments\" >After &rarr;</a>",
                ),
                (
                    'P',
                    "paginate_comments_links",
                    vec![],
                    "<span aria-current=\"page\" class=\"page-numbers current\">1</span>\n<a class=\"page-numbers\" href=\"/?p=1&#038;cpage=2#comments\">2</a>\n<a class=\"page-numbers\" href=\"/?p=1&#038;cpage=3#comments\">3</a>\n<a class=\"page-numbers\" href=\"/?p=1&#038;cpage=4#comments\">4</a>\n<a class=\"next page-numbers\" href=\"/?p=1&#038;cpage=2#comments\">Next &raquo;</a>",
                ),
                (
                    'S',
                    "paginate_comments_links",
                    vec![query("type=array&echo=")],
                    "a:5:{i:0;s:63:\"<span aria-current=\"page\" class=\"page-numbers current\">1</span>\";i:1;s:64:\"<a class=\"page-numbers\" href=\"/?p=1&#038;cpage=2#comments\">2</a>\";i:2;s:64:\"<a class=\"page-numbers\" href=\"/?p=1&#038;cpage=3#comments\">3</a>\";i:3;s:64:\"<a class=\"page-numbers\" href=\"/?p=1&#038;cpage=4#comments\">4</a>\";i:4;s:80:\"<a class=\"next page-numbers\" href=\"/?p=1&#038;cpage=2#comments\">Next &raquo;</a>\";}",
                ),
                (
                    'S',
                    "paginate_comments_links",
                    vec![query(
                        "type=list&echo=&prev_text=<&next_text=>&add_fragment=",
                    )],
                    "s:375:\"<ul class='page-numbers'>\n\t<li><span aria-current=\"page\" class=\"page-numbers current\">1</span></li>\n\t<li><a class=\"page-numbers\" href=\"/?p=1&#038;cpage=2\">2</a></li>\n\t<li><a class=\"page-numbers\" href=\"/?p=1&#038;cpage=3\">3</a></li>\n\t<li><a class=\"page-numbers\" href=\"/?p=1&#038;cpage=4\">4</a></li>\n\t<li><a class=\"next page-numbers\" href=\"/?p=1&#038;cpage=2\">></a></li>\n</ul>\n\";",
                ),
                (
                    'S',
                    "paginate_comments_links",
                    vec![query("echo=&total=4&current=2&base=/c/%25%23%25/&format=")],
                    "s:444:\"<a class=\"prev page-numbers\" href=\"/c/1/?p=1&#038;cpage=1#comments\">&laquo; Previous</a>\n<a class=\"page-numbers\" href=\"/c/1/?p=1&#038;cpage=1#comments\">1</a>\n<span aria-current=\"page\" class=\"page-numbers current\">2</span>\n<a class=\"page-numbers\" href=\"/c/3/?p=1&#038;cpage=1#comments\">3</a>\n<a class=\"page-numbers\" href=\"/c/4/?p=1&#038;cpage=1#comments\">4</a>\n<a class=\"next page-numbers\" href=\"/c/3/?p=1&#038;cpage=1#comments\">Next &raquo;</a>\";",
                ),
                (
                    'P',
                    "the_comments_pagination",
                    vec![],
                    "\n\t<nav class=\"navigation comments-pagination\" aria-label=\"Comments pagination\">\n\t\t<h2 class=\"screen-reader-text\">Comments pagination</h2>\n\t\t<div class=\"nav-links\"><span aria-current=\"page\" class=\"page-numbers current\">1</span>\n<a class=\"page-numbers\" href=\"/?p=1&#038;cpage=2#comments\">2</a>\n<a class=\"page-numbers\" href=\"/?p=1&#038;cpage=3#comments\">3</a>\n<a class=\"page-numbers\" href=\"/?p=1&#038;cpage=4#comments\">4</a>\n<a class=\"next page-numbers\" href=\"/?p=1&#038;cpage=2#comments\">Next &raquo;</a></div>\n\t</nav>",
                ),
                (
                    'P',
                    "the_comments_pagination",
                    vec![query(
                        "prev_text=Old&next_text=New&screen_reader_text=Pages&type=array",
                    )],
                    "\n\t<nav class=\"navigation comments-pagination\" aria-label=\"Pages\">\n\t\t<h2 class=\"screen-reader-text\">Pages</h2>\n\t\t<div class=\"nav-links\"><span aria-current=\"page\" class=\"page-numbers current\">1</span>\n<a class=\"page-numbers\" href=\"/?p=1&#038;cpage=2#comments\">2</a>\n<a class=\"page-numbers\" href=\"/?p=1&#038;cpage=3#comments\">3</a>\n<a class=\"page-numbers\" href=\"/?p=1&#038;cpage=4#comments\">4</a>\n<a class=\"next page-numbers\" href=\"/?p=1&#038;cpage=2#comments\">New</a></div>\n\t</nav>",
                ),
                (
                    'P',
                    "the_comments_navigation",
                    vec![query(
                        "prev_text=Back&next_text=Forward&screen_reader_text=Discussion&class=discuss",
                    )],
                    "\n\t<nav class=\"navigation discuss\" aria-label=\"Discussion\">\n\t\t<h2 class=\"screen-reader-text\">Discussion</h2>\n\t\t<div class=\"nav-links\"><div class=\"nav-next\"><a href=\"http://127.0.0.1:8081/?p=1&#038;cpage=2#comments\" >Forward</a></div></div>\n\t</nav>",
                ),
            ],
        ),
    ]
}

fn comment(id: u64) -> hyscribe_model::Comment {
    hyscribe_model::Comment {
        id,
        post_id: 1,
        comment_type: b"comment".to_vec(),
        date_gmt: format!("2026-10-2{id} 09:00:00"),
        ..hyscribe_model::Comment::default()
    }
}

#[test]
fn the_comment_page_tags_answer_as_php_does() {
    for (uri, tags) in recorded() {
        let mut site = site();
        for (name, value) in [
            ("page_comments", &b"1"[..]),
            ("comments_per_page", b"1"),
            ("default_comments_page", b"newest"),
            ("thread_comments", b"1"),
        ] {
            site.options.insert(name, value);
        }
        site.comments = (1..=4).map(comment).collect();
        let hello = Post {
            comment_count: 4,
            comment_status: "open".into(),
            status: "publish".into(),
            ..post(1, "post")
        };
        site.posts.push(hello.clone());
        let request = Request {
            uri: uri.into(),
            posts: vec![hello],
            post: Some(1),
            singular: true,
            vars: query(uri.trim_start_matches("/?")),
            get: query(uri.trim_start_matches("/?")),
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
            theme_json: false,
            global: None,
            has_template: &|_| true,
            custom_background: &|| Ok(false),
            header: &|| None,
            mods: &|_, default| Ok(default),
            default_headers: &[],
        };
        let mut page = classic();
        page.the_post();
        page.print(&scope, ("comments_template", &[])).unwrap();
        for (kind, tag, args, shown) in tags {
            let answer = match kind {
                'P' => page.print(&scope, (tag, &args)),
                'G' => page
                    .get(&scope, tag, &args)
                    .map(|value| value.to_php_string()),
                _ => page.get(&scope, tag, &args).map(|value| encode(&value)),
            };
            let answer = String::from_utf8(answer.unwrap()).unwrap();
            assert_eq!(answer, shown, "{uri} {tag} {args:?}");
        }
        for tag in ["get_the_comments_navigation", "get_the_comments_pagination"] {
            for (args, label) in [
                ("screen_reader_text=Talk", "Talk"),
                ("screen_reader_text=Talk&aria_label=", "Talk"),
                ("screen_reader_text=Talk&aria_label=Own", "Own"),
            ] {
                let html = page
                    .get(&scope, tag, &[query(args)])
                    .unwrap()
                    .to_php_string();
                assert!(
                    String::from_utf8(html)
                        .unwrap()
                        .contains(&format!("aria-label=\"{label}\""))
                );
            }
        }
        // Arguments that are none of PHP's, or links past the bounds of a
        // page, are not served.
        let many = Value::Array(vec![
            (Key::String("total".into()), Value::Int(1 << 40)),
            (Key::String("show_all".into()), Value::Bool(true)),
        ]);
        for tag in ["the_comments_navigation", "the_comments_pagination"] {
            let args = [Value::Int(1)];
            assert_eq!(page.print(&scope, (tag, &args)), Err(Unserved), "{tag}");
        }
        assert_eq!(
            page.get(&scope, "get_the_comments_navigation", &[Value::Int(1)]),
            Err(Unserved)
        );
        assert_eq!(
            page.print(
                &scope,
                ("paginate_comments_links", std::slice::from_ref(&many))
            ),
            Err(Unserved)
        );
        assert_eq!(
            page.get(&scope, "paginate_comments_links", &[many]),
            Err(Unserved)
        );
    }
}

/// Comment links without a comments thread, and the argument errors the
/// pagination tags propagate.
#[test]
fn comment_links_without_a_thread_and_invalid_pagination_arguments() {
    let mut fixture = site();
    let hello = Post {
        comment_count: 2,
        comment_status: "open".into(),
        status: "publish".into(),
        ..post(1, "post")
    };
    fixture.posts.push(hello.clone());
    let request = Request {
        uri: b"/?p=1&cpage=2".to_vec(),
        posts: vec![hello],
        singular: true,
        vars: query("p=1&cpage=2"),
        get: query("p=1&cpage=2"),
        ..Request::default()
    };
    let theme = crate::theme::load("twentytwentyfive", None);
    let scope = Scope {
        theme: &theme,
        site: &fixture,
        request: &request,
        supports: &|_| false,
        menus: &[],
        sidebars: &[],
        theme_json: false,
        global: None,
        has_template: &|_| true,
        custom_background: &|| Ok(false),
        header: &|| None,
        mods: &|_, default| Ok(default),
        default_headers: &[],
    };
    let mut page = classic();
    assert_eq!(
        page.get(&scope, "get_previous_comments_link", &[]),
        Ok(text("<a href=\"#comments\" >&laquo; Older Comments</a>"))
    );
    assert_eq!(
        page.get(&scope, "get_next_comments_link", &[]),
        Ok(Value::Null)
    );
    assert_eq!(
        page.get(&scope, "paginate_comments_links", &[text("bad")]),
        Err(Unserved)
    );
    assert_eq!(
        page.get(&scope, "get_the_comments_navigation", &[text("bad")]),
        Ok(text(""))
    );
    assert_eq!(
        page.get(&scope, "get_the_comments_pagination", &[text("bad")]),
        Err(Unserved)
    );
    assert_eq!(
        page.get(&scope, "get_the_comments_pagination", &[query("unknown=1")]),
        Err(Unserved)
    );
    let oversized = map_of(&[
        ("base", text("%_%")),
        ("format", text(&"x".repeat(65_537))),
        ("total", text("3")),
    ]);
    assert_eq!(
        page.get(&scope, "paginate_comments_links", &[oversized]),
        Err(Unserved)
    );

    let empty = Request::default();
    let scope = Scope {
        request: &empty,
        ..scope
    };
    assert_eq!(
        page.get(&scope, "get_comments_number_text", &[]),
        Err(Unserved)
    );
    assert_eq!(
        page.print(&scope, ("comments_popup_link", &[])),
        Err(Unserved)
    );
}
