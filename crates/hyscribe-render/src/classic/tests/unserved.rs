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
        ("get_avatar", vec![array()]),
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
        ("get_permalink", vec![array()]),
        ("get_the_post_thumbnail", vec![array()]),
        (
            "get_the_post_thumbnail_url",
            vec![array(), text("thumbnail")],
        ),
        ("get_the_post_thumbnail_caption", vec![array()]),
        ("get_the_password_form", vec![array()]),
        ("wp_get_attachment_caption", vec![array()]),
        ("wp_get_post_parent_id", vec![array()]),
        ("wp_get_attachment_metadata", vec![array()]),
        ("wp_list_comments", vec![bad()]),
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

/// A theme's own total of one page leaves no links and no navigation, and
/// fewer pages than none around the current one are two.
#[test]
fn a_page_s_links_follow_the_theme_s_own_total_and_size() {
    let paged = &|request: &mut Request| request.max_pages = 9;
    let links = |name: &str, value: i64| {
        let args = map_of(&[(name, Value::Int(value))]);
        on_posts(&[9], paged, |page, scope| {
            page.print(scope, ("the_posts_pagination", &[args]))
        })
    };
    assert_eq!(links("total", 1), Ok(Vec::new()));
    assert_eq!(links("mid_size", -1), links("mid_size", 2));
    assert_ne!(links("mid_size", -1), links("mid_size", 1));
}

/// Archives are listed the latest first unless the theme asks otherwise,
/// and no link leads to the comments of a page without a post.
#[test]
fn archives_take_an_order_and_comment_links_a_post() {
    let listed = |order: &str| {
        let args = map_of(&[("echo", Value::Int(0)), ("order", text(order))]);
        let dated = Shelf {
            dated: true,
            ..Shelf::new()
        };
        let list = on_site(dated, &|_| {}, &[9], &|_| false, |page, scope| {
            page.get(scope, "wp_get_archives", &[args])
        });
        let list = String::from_utf8(list.unwrap().to_php_string()).unwrap();
        list.find("January 2026").unwrap() < list.find("February 2026").unwrap()
    };
    assert!(listed("ASC"));
    assert!(!listed("DESC"));
    let previous = on_posts(&[], &|_| {}, |page, scope| {
        page.get(scope, "get_previous_comments_link", &[])
    });
    assert_eq!(previous, Ok(Value::Null));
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
        ("has_block", vec![]),
        ("has_block", vec![text("paragraph"), array()]),
        ("post_password_required", vec![array()]),
        ("wp_is_json_request", vec![bad()]),
        ("$is_IE", vec![bad()]),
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

/// The tags of the comment being listed answer for it over the global post.
#[test]
fn tags_of_a_listed_comment_answer_over_a_post() {
    let _list = comment_list::open();
    let comment = hyscribe_model::Comment {
        id: 7,
        ..hyscribe_model::Comment::default()
    };
    comment_list::start(&comment, 1, 0);
    let (printed, got) = on_posts(&[9], &|_| {}, |page, scope| {
        let printed = page.print(scope, ("comment_ID", &[]));
        (printed, page.get(scope, "get_comment_ID", &[]))
    });
    assert_eq!(printed, Ok(b"7".to_vec()));
    assert_eq!(got, Ok(text("7")));
}

/// Each tag of a listed comment answers for it, named or not, and refuses
/// another comment and more arguments than it takes.
#[test]
fn each_tag_of_a_listed_comment_takes_its_own_arguments() {
    let _list = comment_list::open();
    let comment = hyscribe_model::Comment {
        id: 7,
        post_id: 9,
        author: b"Ann".to_vec(),
        author_url: b"https://ann.test".to_vec(),
        date: "2026-11-03 10:20:00".into(),
        content: b"Hi".to_vec(),
        ..hyscribe_model::Comment::default()
    };
    comment_list::start(&comment, 1, 0);
    let said = |name: &str, args: &[Value]| {
        on_posts(&[9], &|_| {}, |page, scope| {
            if name.starts_with("get_") {
                let value = page.get(scope, name, args)?;
                Ok(value.to_php_string())
            } else {
                page.print(scope, (name, args))
            }
        })
        .map(|said| String::from_utf8(said).unwrap())
    };
    let (own, other) = (Value::Int(7), Value::Int(8));
    let link = "<a href=\"https://ann.test\" class=\"url\" rel=\"ugc external nofollow\">Ann</a>";
    for (name, expected) in [
        ("comment_author", "Ann"),
        ("comment_author_link", link),
        ("comment_author_url", "https://ann.test"),
        ("comment_text", "<p>Hi</p>\n"),
        ("get_comment_author", "Ann"),
        ("get_comment_author_link", link),
        ("get_comment_author_url", "https://ann.test"),
        ("get_comment_text", "Hi"),
        ("get_comment_link", "/?page_id=9#comment-7"),
        ("get_comment_type", "comment"),
    ] {
        for args in [&[][..], std::slice::from_ref(&own)] {
            assert_eq!(said(name, args).as_deref(), Ok(expected), "{name}");
        }
        // The link takes its page too, none for null.
        let mut more = vec![own.clone(), Value::Null];
        if name == "get_comment_link" {
            assert_eq!(said(name, &more).as_deref(), Ok(expected));
            more.push(Value::Null);
        }
        for args in [&[other.clone()][..], &more] {
            assert_eq!(said(name, args), Err(Unserved), "{name} {args:?}");
        }
    }
    let none = |count: usize| vec![Value::Null; count];
    for (name, most, expected) in [
        ("comment_ID", 0, "7"),
        ("comment_time", 1, "10-20"),
        ("comment_date", 2, "2026/11"),
        ("get_comment_ID", 0, "7"),
        ("get_comment_time", 1, "10-20"),
        ("get_comment_date", 2, "2026/11"),
        ("comment_reply_link", 3, ""),
    ] {
        for count in [0, most] {
            let shown = said(name, &none(count));
            assert_eq!(shown.as_deref(), Ok(expected), "{name}");
        }
        assert_eq!(said(name, &none(most + 1)), Err(Unserved), "{name}");
    }
    for count in [0, 3] {
        let class = said("comment_class", &none(count)).unwrap();
        assert!(class.starts_with("class=\"comment "), "{class}");
    }
    let hidden = [Value::Null, Value::Null, Value::Null, Value::Bool(false)];
    assert_eq!(said("comment_class", &hidden).as_deref(), Ok(""));
    assert_eq!(said("comment_class", &none(5)), Err(Unserved));
    let avatar = [map_of(&[("comment_ID", own)]), Value::Int(48), Value::Null];
    // The site shows no avatars, which is `false`.
    assert_eq!(said("get_avatar", &avatar[..2]).as_deref(), Ok(""));
    assert_eq!(said("get_avatar", &avatar), Err(Unserved));
    // A tag of the page answers in a list too.
    assert_eq!(
        said("get_bloginfo", &[text("charset")]).as_deref(),
        Ok("UTF-8")
    );
}

/// A post closed to comments and pings links to none only while it has
/// none; its conditionals say what it is open to and filed under.
#[test]
fn a_closed_post_without_comments_has_no_comments_link() {
    let popup = |count: i64, comments: &'static str, pings: &'static str| {
        let edit = move |request: &mut Request| {
            let post = &mut request.posts[0];
            post.comment_count = count;
            post.comment_status = comments.into();
            post.ping_status = pings.into();
        };
        let (shown, open) = on_posts(&[9], &edit, |page, scope| {
            let shown = page.print(scope, ("comments_popup_link", &[]));
            (shown, page.is(scope, "comments_open", &[]))
        });
        assert_eq!(open, Ok(comments == "open"));
        shown.unwrap().starts_with(b"<a href=")
    };
    assert!(!popup(0, "closed", "closed"));
    assert!(popup(0, "closed", "open"));
    assert!(popup(0, "open", "closed"));
    assert!(popup(1, "closed", "closed"));
    for (id, filed) in [(1, true), (9, false)] {
        let answer = on_posts(&[id], &|_| {}, |page, scope| {
            page.is(scope, "has_category", &[])
        });
        assert_eq!(answer, Ok(filed), "{id}");
    }
}

/// The tags of a post's terms take no more arguments than PHP's.
#[test]
fn the_tags_of_terms_refuse_more_arguments() {
    let given = [Value::Int(9), text("category"), Value::Null, Value::Null];
    for name in ["wp_get_object_terms", "wp_get_post_terms"] {
        let answer =
            |args: &[Value]| on_posts(&[9], &|_| {}, |page, scope| page.get(scope, name, args));
        assert!(answer(&given[..3]).is_ok(), "{name}");
        assert_eq!(answer(&given), Err(Unserved), "{name}");
    }
}

/// A post next to another in a taxonomy an extension registered is found for
/// a post of the types it is registered for, and for no other.
#[test]
fn an_extension_s_taxonomy_joins_adjacent_posts_of_its_types() {
    let adjacent = |id: u64| {
        let args = [
            Value::Bool(true),
            text(""),
            Value::Bool(true),
            text("genre"),
        ];
        let got = on_posts(&[id], &|_| {}, |page, scope| {
            page.get(scope, "get_adjacent_post", &args)
        });
        property(&got.unwrap(), "ID").cloned()
    };
    assert_eq!(adjacent(1), Some(Value::Int(1)));
    assert_eq!(adjacent(9), None);
}

/// The default header a theme registers with its default image is the
/// custom header, and a video of the site's own is its attachment's URL.
#[test]
fn a_header_is_a_default_one_and_a_video_an_attachment() {
    let pictures = |name: &str| {
        map_of(&[
            ("url", text(&format!("%s/{name}.png"))),
            ("thumbnail_url", text(&format!("%s/{name}-small.png"))),
        ])
    };
    let registered = [
        (Key::String(b"other".to_vec()), pictures("other")),
        (Key::String(b"own".to_vec()), pictures("own")),
    ];
    let support = map_of(&[("default-image", text("%s/own.png"))]);
    let (header, video) = on_posts(&[9], &|_| {}, |page, scope| {
        let Value::Array(support) = &support else {
            panic!("a list")
        };
        let scope = Scope {
            header: &|| Some(support.clone()),
            default_headers: &registered,
            mods: &|name, default| match name {
                "header_video" => Ok(Value::Int(16)),
                _ => Ok(default),
            },
            ..*scope
        };
        let header = page.get(&scope, "get_custom_header", &[]);
        (header, page.get(&scope, "get_header_video_url", &[]))
    });
    let header = header.unwrap();
    let small = property(&header, "thumbnail_url").unwrap().to_php_string();
    assert!(small.ends_with(b"/own-small.png"), "{header:?}");
    let video = video.unwrap().to_php_string();
    assert!(video.ends_with(b"/2026/11/i16.png"), "{video:?}");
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
