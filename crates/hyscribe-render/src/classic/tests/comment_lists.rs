// SPDX-License-Identifier: AGPL-3.0-or-later

//! `wp_list_comments()` against PHP's lists of `reference/comment-callback`,
//! as a visitor: `hyscribe-http` replays them for the commenters and users.

use std::sync::{Arc, LazyLock};

use hyscribe_model::hooks::{Dispatch, scoped};
use hyscribe_phpser::{json_decode, json_encode};
use hyscribe_testkit::{Dump, default_install, unhex};
use sha2::{Digest, Sha256};

use super::*;
use crate::fixture::Source;

/// The default install with the comments a golden was recorded over, under
/// the options of one of its pages.
#[derive(Clone)]
struct Discussed {
    dump: &'static Dump,
    options: Value,
}

impl Source for Discussed {
    fn dump(&self) -> &'static Dump {
        self.dump
    }

    fn home(&self) -> Vec<u8> {
        b"http://127.0.0.1:8081".to_vec()
    }

    fn filtered(&self, name: &str) -> Option<Vec<u8>> {
        let own = self.options.get_str(name).map(Value::to_php_string);
        own.or_else(|| (name == "siteurl").then(|| self.home()))
    }
}

/// The default install's dump with the comments `added` inserts, which are
/// written by hand: a column list, and spaces between the values.
fn dump_with(added: &[&str]) -> &'static Dump {
    let mut dump = default_install(hyscribe_testkit::TEST_INSTALL).unwrap();
    for sql in added {
        let (_, insert) = sql.split_once("INSERT INTO wp_comments").unwrap();
        let (_, rows) = insert.split_once("VALUES").unwrap();
        let (rows, _) = rows.split_once(");\n").unwrap();
        let parts = rows.split('\'').enumerate();
        let parts = parts.map(|(at, part)| match at % 2 {
            0 => part.split_whitespace().collect(),
            _ => part.to_string(),
        });
        let rows = parts.collect::<Vec<String>>().join("'");
        let sql = format!("INSERT INTO `wp_comments` VALUES {rows});");
        dump.rows.extend(Dump::parse(sql.as_bytes()).unwrap().rows);
    }
    Box::leak(Box::new(dump))
}

/// `run` on `site`'s page of `request`, its first post set up, with HTML5
/// comment lists supported or not.
fn on_page<R>(
    site: &Discussed,
    (request, html5): (&Request, bool),
    run: impl FnOnce(&mut Classic, &Scope<'_>) -> R,
) -> R {
    static THEME: LazyLock<crate::theme::Theme> =
        LazyLock::new(|| crate::theme::load("twentytwentyfive", None));
    let scope = Scope {
        theme: &*THEME,
        site,
        request,
        supports: &|feature| html5 && feature == "html5/comment-list",
        menus: &[],
        sidebars: &[],
        theme_json: true,
        global: None,
        has_template: &|_| false,
        custom_background: &|| Ok(false),
        header: &|| None,
        mods: &|_, default| Ok(default),
        default_headers: &[],
    };
    let mut page = classic();
    page.the_post();
    run(&mut page, &scope)
}

/// A page of a golden: the site, the request and each list's name and value.
type Recorded<'a> = (Discussed, Request, Vec<(&'a str, &'a str)>);

/// The pages of `golden` a visitor without cookies asked for.
fn pages<'a>(golden: &'a str, dump: &'static Dump) -> Vec<Recorded<'a>> {
    let recorded = golden.strip_prefix("page\t").unwrap().split("\npage\t");
    let mut pages = Vec::new();
    for page in recorded {
        let (head, tags) = page.split_once('\n').unwrap();
        let fields: Vec<&str> = head.split('\t').collect();
        let options = parse_str(fields[0].as_bytes());
        if options
            .get_str("_cookie")
            .or(options.get_str("_login"))
            .is_some()
        {
            continue;
        }
        let site = Discussed { dump, options };
        let uri = unhex(fields[1]);
        let query = uri.strip_prefix(b"/?").unwrap_or_default();
        let request = Request {
            vars: parse_str(query),
            posts: site.post(1).into_iter().collect(),
            post: Some(1),
            singular: true,
            uri,
            ..Request::default()
        };
        let tags = tags.lines().map(|line| {
            let tag = line.strip_prefix("tag\t").unwrap();
            tag.split_once('\t').unwrap()
        });
        pages.push((site, request, tags.collect()));
    }
    pages
}

/// `wp_json_encode( array( $depth, $args ) )` without the callbacks.
fn told(depth: &Value, args: &Value) -> Vec<u8> {
    let kept = args.as_array().unwrap().iter();
    let kept = kept.filter(|(key, _)| {
        !matches!(key, Key::String(name) if name == b"callback" || name == b"end-callback")
    });
    let both = [depth.clone(), Value::Array(kept.cloned().collect())];
    json_encode(&Value::Array((0..).map(Key::Int).zip(both).collect())).unwrap()
}

/// A theme whose callbacks print with the comment tags of their own page.
struct Callbacks(
    Discussed,
    fn(&mut Classic, &Scope<'_>, u32, [&Value; 3]) -> Vec<u8>,
);

impl Dispatch for Callbacks {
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
        let request = Request {
            posts: self.0.post(1).into_iter().collect(),
            singular: true,
            ..Request::default()
        };
        let printed = on_page(&self.0, (&request, true), |page, scope| {
            self.1(page, scope, number, [comment, args, depth])
        });
        Some(Value::String(printed))
    }
}

/// The lines of a list that place its comments: the items' tags and ends,
/// the lists of replies and what a callback was given.
fn laid_out(list: &[u8]) -> Vec<String> {
    let list = String::from_utf8(list.to_vec()).unwrap();
    let placed = |line: &&str| {
        let marks = [" id=\"comment-", "<!-- end ", "<!-- #comment-", "children"];
        line.starts_with('[') || marks.iter().any(|mark| line.contains(mark))
    };
    list.lines().filter(placed).map(str::to_string).collect()
}

/// The callbacks of `reference/comment-callback/cases.php`, of which this
/// prints the lines [`laid_out`] keeps.
fn placing(
    page: &mut Classic,
    scope: &Scope<'_>,
    number: u32,
    [comment, args, depth]: [&Value; 3],
) -> Vec<u8> {
    let children = args.get_str("has_children") == Some(&Value::Bool(true));
    let div = args.get_str("style") == Some(&text("div"));
    let tag: &[u8] = if div { b"div" } else { b"li" };
    let global = page.print(scope, ("comment_ID", &[])).unwrap();
    if number == 2 {
        let id = comment.get_str("comment_ID").unwrap().to_php_string();
        let end = format!(" depth {} {children} -->\n", depth.to_int());
        return [
            b"</",
            tag,
            b"><!-- end ",
            &id,
            b" global ",
            &global,
            end.as_bytes(),
        ]
        .concat();
    }
    let parent = text(if children { "parent" } else { "" });
    let class = page.print(scope, ("comment_class", &[parent, comment.clone()]));
    let told = told(depth, args);
    [
        b"<",
        tag,
        b" id=\"comment-",
        &global,
        b"\" ",
        &class.unwrap(),
        b">\n",
        &told,
        b"\n",
    ]
    .concat()
}

/// Replies nest, end and are handed to a theme's callbacks as PHP does it,
/// threaded, flat, reversed and in pages.
#[test]
fn a_list_lays_its_comments_out_as_php() {
    let dump = dump_with(&[
        include_str!("../../../../../reference/theme-tags/content.sql"),
        include_str!("../../../../../reference/comment-callback/content.sql"),
    ]);
    let golden = include_str!("../../../../hyscribe-http/tests/golden/comment-callback.tsv");
    let mut compared = 0;
    for (site, request, lists) in pages(golden, dump) {
        let port: Arc<dyn Dispatch> = Arc::new(Callbacks(site.clone(), placing));
        for (name, php) in lists {
            let args = match name.strip_prefix("1:").unwrap() {
                "callback-ol" => r#"{"style": "ol", "callback": 1}"#,
                "callback-div-end" => r#"{"style": "div", "callback": 1, "end-callback": 2}"#,
                "callback-extra" => {
                    r#"{"callback": 1, "end-callback": 2, "avatar_size": 24, "short_ping": true, "theme_own": "x"}"#
                }
                "end-only" => r#"{"style": "ul", "end-callback": 2}"#,
                "div-core" => r#"{"style": "div"}"#,
                _ => r#"{"style": "div", "short_ping": true}"#,
            };
            let args = json_decode(args.as_bytes()).unwrap();
            let list = on_page(&site, (&request, true), |page, scope| {
                assert!(page.set_up_comments(scope));
                scoped(&port, || page.print(scope, ("wp_list_comments", &[args])))
            });
            assert_eq!(laid_out(&list.unwrap()), laid_out(&unhex(php)), "{name}");
            compared += 1;
        }
    }
    assert_eq!(compared, 42);
}

/// The callbacks of `reference/comment-callback/arguments.php`.
fn linking(
    page: &mut Classic,
    scope: &Scope<'_>,
    number: u32,
    [comment, args, depth]: [&Value; 3],
) -> Vec<u8> {
    let mut get = |name: &str, args: &[Value]| page.get(scope, name, args).unwrap().to_php_string();
    let id = get("get_comment_ID", &[]);
    if number == 2 {
        return [&b"</li>"[..], &id, b" ", &depth.to_php_string(), b"\n"].concat();
    }
    let own = comment.get_str("comment_ID").unwrap().clone();
    let links = [
        vec![comment.clone()],
        vec![comment.clone(), args.clone()],
        vec![own, Value::Int(3)],
        vec![comment.clone(), map_of(&[("per_page", Value::Int(4))])],
        vec![comment.clone(), map_of(&[("cpage", Value::Int(7))])],
    ];
    let links = links.map(|args| get("get_comment_link", &args)).join(&b' ');
    [
        &b"<li>"[..],
        &id,
        b"\n",
        &links,
        b"\n",
        &told(depth, args),
        b"\n",
    ]
    .concat()
}

/// A list by its arguments is printed or returned as PHP does it, and leaves
/// the comment page the links after it name.
#[test]
fn a_list_follows_its_arguments_as_php_s() {
    let dump = dump_with(&[
        include_str!("../../../../../reference/theme-tags/content.sql"),
        include_str!("../../../../../reference/comment-callback/content.sql"),
        include_str!("../../../../../reference/comment-callback/arguments.sql"),
    ]);
    let golden = include_str!("../../../../hyscribe-http/tests/golden/comment-arguments.tsv");
    let lists = include_str!("../../../../../reference/comment-callback/arguments.list");
    let lists: Vec<(&str, Value)> = lists
        .lines()
        .filter_map(|line| line.split_once('\t'))
        .map(|(name, args)| (name, json_decode(args.as_bytes()).unwrap()))
        .collect();
    let (mut compared, mut failures) = (0, Vec::new());
    for (site, request, recorded) in pages(golden, dump) {
        let port: Arc<dyn Dispatch> = Arc::new(Callbacks(site.clone(), linking));
        // One page prints them all, as the images before one decide its `loading`.
        let print = |page: &mut Classic, scope: &Scope<'_>, tag: &str| {
            let (name, of) = tag.split_once(':').unwrap_or((tag, ""));
            let (_, args) = lists.iter().find(|(list, _)| *list == name).unwrap();
            let args = std::slice::from_ref(args);
            if of == "links" {
                let links = ["previous_comments_link", "next_comments_link"];
                let links = links.map(|link| page.print(scope, (link, &[])).unwrap());
                return links.join(&b' ');
            }
            assert!(page.set_up_comments(scope));
            let list = scoped(&port, || match of {
                "" => page.print(scope, ("wp_list_comments", args)),
                _ => page
                    .get(scope, "wp_list_comments", args)
                    .map(|list| list.to_php_string()),
            });
            list.unwrap()
        };
        on_page(&site, (&request, false), |page, scope| {
            for (tag, php) in recorded {
                let ours = print(page, scope, tag);
                let hex =
                    |bytes: &[u8]| bytes.iter().map(|b| format!("{b:02x}")).collect::<String>();
                let kept = match ours.len() {
                    0..=64 => hex(&ours),
                    _ => format!("sha256:{}", hex(&Sha256::digest(&ours))),
                };
                if kept != php {
                    failures.push(format!("{tag}: {}", String::from_utf8_lossy(&ours)));
                }
                compared += 1;
            }
        });
    }
    let shown = failures.first().map_or("", String::as_str);
    assert!(failures.is_empty(), "{} differ\n{shown}", failures.len());
    assert_eq!(compared, 1536);
}
