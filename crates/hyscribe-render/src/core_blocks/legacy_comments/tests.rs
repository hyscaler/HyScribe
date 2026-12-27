// SPDX-License-Identifier: AGPL-3.0-or-later

use std::sync::{Arc, LazyLock};

use hyscribe_model::hooks::{Dispatch, scoped};
use hyscribe_model::{PostQuery, Term, User};
use hyscribe_phpser::{json_encode, parse_str};

use super::*;
use crate::fixture::site;
use crate::site::{Request, Site};
use crate::theme::twentytwentyfive;

/// The item `comment` of type `kind` is in a list with `short_ping` as given.
fn item(kind: &str, short_ping: bool) -> String {
    in_list(kind, short_ping, |list, comment| {
        list.own_item(comment, 1, false)
    })
}

/// Runs `probe` over a comment of type `kind` and a list it is in.
fn in_list(
    kind: &str,
    short_ping: bool,
    probe: impl FnOnce(&List<'_, '_>, &Comment) -> String,
) -> String {
    on_page(&site(vec![]), &Request::default(), |context| {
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
            context,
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
    })
}

/// Runs `run` in the context of `site`'s page of `request`.
fn on_page<R>(site: &dyn Site, request: &Request, run: impl FnOnce(&Context<'_>) -> R) -> R {
    static THEME: LazyLock<crate::theme::Theme> = LazyLock::new(twentytwentyfive);
    run(&Context {
        theme: &THEME,
        site,
        request,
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
    })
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

/// The first post of `reference/comment-callback` with its approved
/// comments, and the options of the default install under a page's own.
#[derive(Clone)]
struct Discussed(Vec<(Key, Value)>);

impl Site for Discussed {
    fn option(&self, name: &str) -> Option<Vec<u8>> {
        let own = self.0.iter().find(|(key, _)| *key == key_of(name));
        let default = match name {
            "thread_comments" => "1",
            "thread_comments_depth" => "5",
            "comments_per_page" => "50",
            "default_comments_page" => "newest",
            "comment_order" => "asc",
            _ => return own.map(|(_, value)| value.to_php_string()),
        };
        Some(own.map_or(default.into(), |(_, value)| value.to_php_string()))
    }

    fn home_url(&self) -> Vec<u8> {
        b"http://127.0.0.1:8081".to_vec()
    }

    fn post(&self, id: u64) -> Option<Post> {
        (id == 1).then(|| Post {
            id,
            author: 1,
            post_type: "post".into(),
            status: "publish".into(),
            ..Post::default()
        })
    }

    fn post_terms(&self, _: u64, _: &str) -> Vec<Term> {
        Vec::new()
    }

    fn post_meta(&self, _: u64, _: &str) -> Option<Vec<u8>> {
        None
    }

    fn query(&self, _: &PostQuery) -> Vec<Post> {
        Vec::new()
    }

    fn user(&self, id: u64) -> Option<User> {
        (id == 1).then(|| User {
            id,
            nicename: b"admin".to_vec(),
            ..User::default()
        })
    }

    fn comments(&self, _: u64) -> Vec<Comment> {
        let rows = [
            (1, "comment", 0, 0),
            (961, "comment", 1, 0),
            (962, "comment", 0, 0),
            (963, "pingback", 0, 0),
            (964, "trackback", 0, 0),
            (966, "comment", 961, 0),
            (967, "comment", 966, 0),
            (968, "comment", 967, 0),
            (969, "comment", 968, 0),
            (970, "comment", 0, 1),
            (971, "", 0, 0),
        ];
        let comment = |(id, kind, parent, user_id): (u64, &str, u64, u64)| Comment {
            id,
            post_id: 1,
            comment_type: kind.into(),
            parent,
            user_id,
            ..Comment::default()
        };
        rows.map(comment).to_vec()
    }
}

fn key_of(name: &str) -> Key {
    Key::String(name.as_bytes().to_vec())
}

/// The callbacks of `reference/comment-callback/cases.php`, of which this
/// prints the lines [`laid_out`] keeps: 1 the item's tag and what it is
/// given, 2 the item's end.
impl Dispatch for Discussed {
    fn attached(&self, _: &str) -> bool {
        false
    }

    fn filter(&self, _: &str, value: Value, _: &[Value]) -> Value {
        value
    }

    fn action(&self, _: &str, _: &[Value]) {}

    fn theme_callback(&self, number: u32, _: &str, given: &[Value]) -> Option<Value> {
        let [comment, args, depth] = given else {
            panic!("{given:?}")
        };
        let shown = |name: &str, of: &Value| {
            String::from_utf8(of.get_str(name).unwrap().to_php_string()).unwrap()
        };
        let children = args.get_str("has_children") == Some(&Value::Bool(true));
        let tag = if shown("style", args) == "div" {
            "div"
        } else {
            "li"
        };
        let current = comment_list::printing("comment_class").unwrap();
        let print = |tag: (&str, &[Value])| {
            let printed = on_page(self, &Request::default(), |context| {
                comment_list::print(context, &current, tag).unwrap()
            });
            String::from_utf8(printed).unwrap()
        };
        let global = print(("comment_ID", &[]));
        let line = if number == 1 {
            let parent = if children { "parent" } else { "" };
            let class = [Value::String(parent.into()), comment.clone()];
            let class = print(("comment_class", &class));
            let kept = args.as_array().unwrap().iter();
            let kept =
                kept.filter(|(key, _)| ![key_of("callback"), key_of("end-callback")].contains(key));
            let told = Value::Array(vec![
                (Key::Int(0), depth.clone()),
                (Key::Int(1), Value::Array(kept.cloned().collect())),
            ]);
            let told = String::from_utf8(json_encode(&told).unwrap()).unwrap();
            format!("<{tag} id=\"comment-{global}\" {class}>\n{told}\n")
        } else {
            let (id, depth) = (shown("comment_ID", comment), depth.to_int());
            format!("</{tag}><!-- end {id} global {global} depth {depth} {children} -->\n")
        };
        Some(Value::String(line.into_bytes()))
    }
}

/// The lines of a list that place its comments: the items' tags and ends,
/// the lists of replies and what a callback was given.
fn laid_out(list: &str) -> Vec<&str> {
    let placed = |line: &&str| {
        let marks = [" id=\"comment-", "<!-- end ", "<!-- #comment-", "children"];
        line.starts_with('[') || marks.iter().any(|mark| line.contains(mark))
    };
    list.lines().filter(placed).collect()
}

/// Replies nest, end and are handed to a theme's callbacks as PHP does it,
/// threaded, flat, reversed and in pages (`reference/comment-callback`).
#[test]
fn a_list_lays_its_comments_out_as_php() {
    let golden = include_str!("../../../../hyscribe-http/tests/golden/comment-callback.tsv");
    let mut compared = 0;
    let mut page = (Value::Null, Request::default());
    for line in golden.lines() {
        let fields: Vec<&str> = line.split('\t').collect();
        let sent = |hex: &str| String::from_utf8(hyscribe_testkit::unhex(hex)).unwrap();
        if fields[0] == "page" {
            let uri = sent(fields[2]);
            let vars = parse_str(uri.trim_start_matches("/?").as_bytes());
            page = (
                parse_str(fields[1].as_bytes()),
                Request {
                    uri: uri.into_bytes(),
                    vars,
                    singular: true,
                    ..Request::default()
                },
            );
            continue;
        }
        let (options, request) = &page;
        // The visitors with held comments and the users are `hyscribe-http`'s.
        if options
            .get_str("_cookie")
            .or(options.get_str("_login"))
            .is_some()
        {
            continue;
        }
        let args = match fields[1].strip_prefix("1:").unwrap() {
            "callback-ol" => "style=ol&callback=1",
            "callback-div-end" => "style=div&callback=1&end-callback=2",
            "callback-extra" => "callback=1&end-callback=2&avatar_size=24&short_ping=1&theme_own=x",
            "end-only" => "style=ul&end-callback=2",
            "div-core" => "style=div",
            _ => "style=div&short_ping=1",
        };
        let mut args = parse_str(args.as_bytes()).as_array().unwrap().to_vec();
        for (key, value) in &mut args {
            match key {
                Key::String(name) if name == b"short_ping" => *value = Value::Bool(true),
                Key::String(name) if name == b"style" || name == b"theme_own" => {}
                _ => *value = Value::Int(value.to_int()),
            }
        }
        let site = Discussed(options.as_array().unwrap().to_vec());
        let port: Arc<dyn Dispatch> = Arc::new(site.clone());
        let list = scoped(&port, || {
            on_page(&site, request, |context| {
                let thread = Thread::of(context, &site.post(1).unwrap());
                let args = ListArgs::of(&args, true).unwrap();
                thread.list(context, &args).0.unwrap()
            })
        });
        assert_eq!(laid_out(&list), laid_out(&sent(fields[2])), "{line:.120}");
        compared += 1;
    }
    assert_eq!(compared, 42);
}
