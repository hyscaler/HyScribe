// SPDX-License-Identifier: AGPL-3.0-or-later

use hyscribe_model::Term;

use super::*;
use crate::fixture::DefaultInstall;
use crate::site::Site;
use crate::theme::twentytwentyfive;

/// The default install, where the user may edit every comment, with its
/// comments on pages or not.
struct Editor(DefaultInstall, bool);

impl Site for Editor {
    fn option(&self, name: &str) -> Option<Vec<u8>> {
        if self.1 && name == "page_comments" {
            return Some(b"1".to_vec());
        }
        self.0.option(name)
    }

    fn home_url(&self) -> Vec<u8> {
        self.0.home_url()
    }

    fn post(&self, id: u64) -> Option<hyscribe_model::Post> {
        self.0.post(id)
    }

    fn post_terms(&self, post_id: u64, taxonomy: &str) -> Vec<Term> {
        self.0.post_terms(post_id, taxonomy)
    }

    fn post_meta(&self, post_id: u64, key: &str) -> Option<Vec<u8>> {
        self.0.post_meta(post_id, key)
    }

    fn query(&self, query: &hyscribe_model::PostQuery) -> Vec<hyscribe_model::Post> {
        self.0.query(query)
    }

    fn edit_comment_link(&self, id: u64) -> Option<Vec<u8>> {
        Some(format!("http://127.0.0.1:8081/edit/{id}").into_bytes())
    }
}

fn text(s: &str) -> Value {
    Value::String(s.as_bytes().to_vec())
}

fn comment() -> Comment {
    Comment {
        id: 1,
        post_id: 1,
        author: b"Ann".to_vec(),
        ..Comment::default()
    }
}

/// Runs `probe` over post 1's page with comment 1 the current one.
fn listing<R>(probe: impl FnOnce(&Context<'_>) -> R) -> R {
    listing_in(false, probe)
}

/// [`listing`], with the comments on pages when `paged`.
fn listing_in<R>(paged: bool, probe: impl FnOnce(&Context<'_>) -> R) -> R {
    let home = b"http://127.0.0.1:8081".to_vec();
    let site = Editor(DefaultInstall { home }, paged);
    let theme = twentytwentyfive();
    let request = site.0.request("p=1");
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
    let _list = open();
    start(&comment(), 1, 0);
    probe(&context)
}

/// What the printing tag `name` shows for the current comment.
fn shown_by(context: &Context<'_>, name: &str, args: &[Value]) -> Result<Vec<u8>, Unserved> {
    print(context, &current().unwrap(), (name, args))
}

/// What the tag `name` answers for the current comment.
fn answer_of(context: &Context<'_>, name: &str, args: &[Value]) -> Result<Value, Unserved> {
    get(context, &current().unwrap(), (name, args))
}

fn array(pairs: &[(&str, i64)]) -> Value {
    Value::Array(
        pairs
            .iter()
            .map(|(key, value)| (key_of(key), Value::Int(*value)))
            .collect(),
    )
}

/// The edit link's text, before and after are the theme's, or the default
/// where it gave none.
#[test]
fn the_edit_link_takes_the_text_before_and_after_the_theme_gave() {
    let shown = |args: &[Value]| {
        let link = listing(|context| shown_by(context, "edit_comment_link", args));
        String::from_utf8(link.unwrap()).unwrap()
    };
    let given = shown(&[text("Fix"), text("<p>"), text("</p>")]);
    assert!(
        given.starts_with("<p><a") && given.ends_with("Fix</a></p>"),
        "{given}"
    );
    let default = shown(&[Value::Null, Value::Null]);
    assert!(
        default.ends_with("Edit This</a>") && default.starts_with("<a"),
        "{default}"
    );
}

/// `get_comment_link()`'s page: a page size of 0 has no pages, and one of
/// its own is no reason to read the site's.
#[test]
fn a_comment_link_without_a_page_size_names_no_page() {
    let page = |context: &Context<'_>, given: &[(&str, i64)]| {
        let given: Vec<_> = given
            .iter()
            .map(|(k, v)| (key_of(k), Value::Int(*v)))
            .collect();
        link_page(context, &given, 9)
    };
    listing_in(true, |context| {
        assert_eq!(page(context, &[]), 9);
        assert_eq!(page(context, &[("page", 3)]), 3);
        assert_eq!(page(context, &[("page", 3), ("per_page", 4)]), 3);
        assert_eq!(page(context, &[("page", 3), ("per_page", 0)]), 0);
        assert_eq!(page(context, &[("cpage", 7), ("per_page", 0)]), 7);
    });
    listing(|context| assert_eq!(page(context, &[("page", 3)]), 0));
}

/// A tag names the current comment only by nothing, 0, its ID or an array
/// with its ID, and takes no more arguments than PHP's does.
#[test]
fn the_tags_name_the_current_comment_only() {
    let current = Current {
        comment: comment(),
        depth: 1,
        link_page: 0,
    };
    assert!(!names(Some(&array(&[("comment_ID", 2)])), &current));
    assert!(!names(Some(&array(&[("other", 1)])), &current));
    assert!(names(Some(&array(&[("comment_ID", 1)])), &current));
    assert!(names(Some(&Value::Int(0)), &current));
    assert!(names(Some(&Value::Null), &current));
    // The first argument names the comment, or there is one argument at most.
    let (other, extra) = ([Value::Int(999)], [Value::Null, Value::Null]);
    let first = [
        "comment_author",
        "comment_author_link",
        "comment_author_url",
        "comment_text",
        "comment_excerpt",
    ];
    let gets = [
        "get_comment_author",
        "get_comment_author_link",
        "get_comment_author_url",
        "get_comment_text",
        "get_comment_excerpt",
        "get_comment_type",
    ];
    listing(|context| {
        for name in first {
            assert!(shown_by(context, name, &other).is_err(), "{name}");
            assert!(shown_by(context, name, &extra).is_err(), "{name}");
        }
        for name in gets {
            assert!(answer_of(context, name, &other).is_err(), "{name}");
            assert!(answer_of(context, name, &extra).is_err(), "{name}");
        }
        // The link's second argument is its page, none for null.
        assert!(answer_of(context, "get_comment_link", &other).is_err());
        let link = |args: &[Value]| answer_of(context, "get_comment_link", args).ok();
        assert!(link(&[]).is_some());
        assert_eq!(link(&extra), link(&[]));
        assert_eq!(link(&[Value::Null, Value::Null, Value::Null]), None);
        // The date names the comment by its second argument.
        let second = [Value::Null, Value::Int(999)];
        let three = [Value::Null, Value::Null, Value::Null];
        for args in [&second[..], &three[..]] {
            assert!(shown_by(context, "comment_date", args).is_err());
            assert!(answer_of(context, "get_comment_date", args).is_err());
        }
    });
}

/// `end_el()` runs at the depth of its element, the comment the last one
/// started.
#[test]
fn the_end_of_an_item_has_its_own_depth() {
    let _list = open();
    start(&comment(), 1, 0);
    ending(4);
    assert_eq!(current().map(|current| current.depth), Some(4));
}

fn args_of(pairs: &[(&str, i64)]) -> Value {
    array(pairs)
}

/// The reply link goes below the depth the theme gave and no deeper than its
/// maximum; it takes the arguments and the comment, and no other post.
#[test]
fn the_reply_link_follows_the_depths_and_arguments_given() {
    listing(|context| {
        let reply = |args: &[Value]| answer_of(context, "get_comment_reply_link", args);
        let at = |depth: i64, max: i64| args_of(&[("depth", depth), ("max_depth", max)]);
        let is_link = |answer: Result<Value, Unserved>| matches!(answer, Ok(Value::String(link)) if link.starts_with(b"<a "));
        assert!(is_link(reply(&[at(1, 5)])));
        assert!(is_link(reply(&[at(1, 5), Value::Null, Value::Null])));
        assert!(is_link(reply(&[at(4, 5)])));
        assert_eq!(reply(&[at(5, 5)]), Ok(Value::Null));
        assert_eq!(reply(&[at(0, 5)]), Ok(Value::Null));
        assert_eq!(reply(&[at(6, 5)]), Ok(Value::Null));
        let four = [at(1, 5), Value::Null, Value::Null, Value::Null];
        assert!(reply(&four).is_err());
        assert!(shown_by(context, "comment_reply_link", &four).is_err());
        assert!(reply(&[at(1, 5), Value::Null, Value::Int(5)]).is_err());
        // The avatar of another comment is not the current one's.
        let other = args_of(&[("comment_ID", 2)]);
        assert!(answer_of(context, "get_avatar", &[other]).is_err());
    });
}

/// An extension's filters answer for the tags of a callback as they do in
/// the comment blocks: the date, the time, the edit link and the avatar.
#[test]
fn an_extension_s_filters_apply_to_the_tags_of_a_callback() {
    use crate::recorder::Recorder;
    use hyscribe_model::hooks::scoped;
    let (extension, calls) = Recorder::answering(
        &[
            "get_comment_date",
            "get_comment_time",
            "edit_comment_link",
            "get_avatar",
        ],
        "~",
    );
    listing(|context| {
        let comment_args = [array(&[("comment_ID", 1)])];
        scoped(&extension, || {
            let marked = |answer: Vec<u8>| answer.ends_with(b"~");
            assert!(marked(
                shown_by(context, "comment_date", &[text("Y")]).unwrap()
            ));
            assert!(marked(
                shown_by(context, "comment_time", &[text("H")]).unwrap()
            ));
            assert!(marked(shown_by(context, "edit_comment_link", &[]).unwrap()));
            let get_text = |name: &str, args: &[Value]| match answer_of(context, name, args) {
                Ok(Value::String(bytes)) => bytes,
                other => panic!("{name}: {other:?}"),
            };
            assert!(marked(get_text("get_comment_date", &[text("Y")])));
            assert!(marked(get_text("get_comment_time", &[text("H")])));
            assert!(marked(get_text("get_avatar", &comment_args)));
        });
        // What the filters were handed: the format as given and the ID.
        let seen = calls.lock().unwrap();
        let date = seen.iter().find(|(hook, _)| hook == "get_comment_date");
        let date = date.expect("the date filter ran");
        assert_eq!(date.1[1], text("Y"));
        assert_eq!(date.1[2], Value::Int(1));
        let hooks: Vec<&str> = seen.iter().map(|(hook, _)| hook.as_str()).collect();
        for hook in ["get_comment_time", "edit_comment_link", "get_avatar"] {
            assert!(hooks.contains(&hook), "{hook} {hooks:?}");
        }
    });
}

/// The reply link reads "Reply to" the author where the arguments ask it to,
/// and escapes the element they name, against PHP's answers
/// (`reference/theme-tags/arguments-golden.php`).
#[test]
fn the_reply_link_shows_its_text_and_escapes_its_element() {
    let decoded = |json: &str| hyscribe_phpser::json_decode(json.as_bytes()).unwrap();
    let mut count = 0;
    for line in include_str!("../../../tests/golden/tag-arguments.tsv").lines() {
        let fields: Vec<&str> = line.split('\t').collect();
        if fields[0] != "reply" {
            continue;
        }
        count += 1;
        let Value::Array(mut args) = decoded(fields[1]) else {
            panic!("{line}")
        };
        args.push((key_of("depth"), Value::Int(1)));
        args.push((key_of("max_depth"), Value::Int(5)));
        let ours = listing(|context| {
            answer_of(
                context,
                "get_comment_reply_link",
                &[Value::Array(args.clone())],
            )
        });
        let ours = String::from_utf8(ours.unwrap().to_php_string()).unwrap();
        let php = String::from_utf8(decoded(fields[2]).to_php_string()).unwrap();
        let php = php.replace("http://example.test", "http://127.0.0.1:8081");
        assert_eq!(
            ours,
            php.replace("A WordPress Commenter", "Ann"),
            "{args:?}"
        );
    }
    assert_eq!(count, 4);
}

#[test]
fn comment_excerpts_are_filtered_again_only_when_printed() {
    listing(|context| {
        let mut own = comment();
        own.content = b"One\rTwo\n<b>Three</b> & Four".to_vec();
        start(&own, 1, 0);
        assert!(printing("comment_excerpt").is_some());
        assert!(answering("get_comment_excerpt", &[]).is_some());
        assert_eq!(
            answer_of(context, "get_comment_excerpt", &[Value::Int(1)]),
            Ok(text("One Two Three & Four"))
        );
        let answers = [("get_comment_excerpt", text("One & Two"))];
        let (html, fired) = hyscribe_testkit::hooks::recorded(&answers, || {
            shown_by(context, "comment_excerpt", &[]).unwrap()
        });
        assert_eq!(html, b"One &#038; Two");
        assert_eq!(
            fired.last().unwrap(),
            &("comment_excerpt".into(), text("One & Two"), vec![text("1")])
        );
    });
}

/// `get_comment_type()` answers the comment's own type, and `comment` for
/// a comment with none.
#[test]
fn a_comment_has_its_own_type_or_is_a_comment() {
    listing(|context| {
        assert_eq!(
            answer_of(context, "get_comment_type", &[]),
            Ok(text("comment"))
        );
        let note = Comment {
            comment_type: b"pingback".to_vec(),
            ..comment()
        };
        start(&note, 1, 0);
        assert_eq!(
            answer_of(context, "get_comment_type", &[]),
            Ok(text("pingback"))
        );
    });
}
