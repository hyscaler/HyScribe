// SPDX-License-Identifier: AGPL-3.0-or-later

use hyscribe_model::{Comment, Post, PostQuery, Term, User};
use hyscribe_phpser::{Value, json_decode};
use hyscribe_testkit::unhex;

use super::*;
use crate::fixture::DefaultInstall;
use crate::theme::twentytwentyfive;

/// The default install with a case's changes to options and post 1.
struct Changed {
    base: DefaultInstall,
    state: Value,
}

impl Changed {
    fn text(&self, path: &[&str]) -> Option<Vec<u8>> {
        self.state.get_path(path).map(Value::to_php_string)
    }
}

impl Site for Changed {
    fn option(&self, name: &str) -> Option<Vec<u8>> {
        match name {
            "siteurl" => Some(b"http://127.0.0.1:8081".to_vec()),
            _ => self
                .text(&["options", name])
                .or_else(|| self.base.option(name)),
        }
    }
    fn home_url(&self) -> Vec<u8> {
        self.base.home_url()
    }
    fn post(&self, id: u64) -> Option<Post> {
        let post = self.base.post(id)?;
        // The oracle's changes are to post 1; its counts are of every post.
        let field = |name| self.text(&["post", name]).filter(|_| id == 1);
        Some(Post {
            comment_status: field("comment_status").map_or(post.comment_status.clone(), |s| {
                String::from_utf8(s).unwrap()
            }),
            comment_count: field("comment_count")
                .or_else(|| self.text(&["counts", &id.to_string()]))
                .map_or(post.comment_count, |n| Value::String(n).to_int()),
            content: field("post_content").unwrap_or(post.content.clone()),
            excerpt: field("post_excerpt").unwrap_or(post.excerpt.clone()),
            title: field("post_title").unwrap_or(post.title.clone()),
            password: field("post_password").unwrap_or(post.password.clone()),
            ..post
        })
    }
    fn post_terms(&self, id: u64, taxonomy: &str) -> Vec<Term> {
        let terms = self.base.post_terms(id, taxonomy);
        match (
            taxonomy,
            self.state.get_str("tags"),
            self.text(&["category"]),
        ) {
            ("post_tag", Some(Value::Array(tags)), _) => tags
                .iter()
                .map(|(_, name)| Term {
                    name: name.to_php_string(),
                    ..Term::default()
                })
                .collect(),
            ("category", _, Some(name)) => terms
                .into_iter()
                .map(|term| Term {
                    name: name.clone(),
                    ..term
                })
                .collect(),
            _ => terms,
        }
    }
    fn post_meta(&self, id: u64, key: &str) -> Option<Vec<u8>> {
        match key {
            "enclosure" => self.text(&["enclosure"]),
            _ => self.base.post_meta(id, key),
        }
    }
    fn query(&self, query: &PostQuery) -> Vec<Post> {
        self.base.query(query)
    }
    fn comments(&self, post_id: u64) -> Vec<Comment> {
        self.base.comments(post_id)
    }
    fn comment(&self, id: u64) -> Option<Comment> {
        feed_comments(&self.state)
            .into_iter()
            .find(|comment| comment.id == id)
            .or_else(|| self.base.comment(id))
    }
    fn user(&self, id: u64) -> Option<User> {
        self.base.user(id).map(|user| User {
            url: self.text(&["user_url"]).unwrap_or(user.url.clone()),
            ..user
        })
    }
}

/// The PHP feed with HyScribe's generator, as ours prints it.
fn with_hyscribe(feed: &[u8]) -> String {
    let (repository, version) = (env!("CARGO_PKG_REPOSITORY"), env!("CARGO_PKG_VERSION"));
    String::from_utf8(feed.to_vec())
        .unwrap()
        .replace(
            "https://wordpress.org/?v=7.2",
            &format!("{repository}?v={version}"),
        )
        .replace(
            "<generator uri=\"https://wordpress.org/\" version=\"7.2\">WordPress</generator>",
            &format!("<generator uri=\"{repository}\" version=\"{version}\">HyScribe</generator>"),
        )
        .replace(
            "<!-- generator=\"WordPress/7.2\" -->",
            &format!("<!-- generator=\"HyScribe/{version}\" -->"),
        )
}

/// Where `ours` parts from `php`, with some context.
fn difference(php: &str, ours: &[u8]) -> String {
    let ours = String::from_utf8_lossy(ours);
    let at = ours
        .bytes()
        .zip(php.bytes())
        .take_while(|(a, b)| a == b)
        .count();
    format!(
        "\n  php:  {:?}\n  ours: {:?}",
        php.get(at.saturating_sub(60)..php.len().min(at + 160))
            .unwrap_or_default(),
        ours.get(at.saturating_sub(60)..ours.len().min(at + 160))
            .unwrap_or_default(),
    )
}

#[test]
fn feed_guids_filter_before_the_comment_anchor_and_url_escaping() {
    use hyscribe_testkit::hooks::recorded;

    let theme = twentytwentyfive();
    let site = DefaultInstall {
        home: b"http://127.0.0.1:8081".to_vec(),
    };
    let post = site.post(1).unwrap();
    let comments = site.comments(1);
    let request = Request {
        posts: vec![post.clone()],
        ..site.request("")
    };
    let hook = "get_the_guid";
    let guid = Value::String(b"https://example.test/?x=1&y=2".to_vec());
    let (feeds, fired) = recorded(&[(hook, guid)], || {
        [
            rss2(&theme, &site, &request, b"Posts", None, None),
            atom(&theme, &site, &request, b"Posts", None, None),
            rss2_comments(&theme, &site, &request, b"Comments", false, &comments, None),
            atom_comments(&theme, &site, &request, b"Comments", &comments, None),
        ]
    });
    let calls: Vec<_> = fired
        .into_iter()
        .filter(|(name, ..)| name == hook)
        .collect();
    assert_eq!(calls.len(), 5);
    for (_, value, args) in calls {
        assert_eq!(value.as_bytes().unwrap(), post.guid);
        assert_eq!(args, [Value::Int(1)]);
    }
    for (i, feed) in feeds.into_iter().enumerate() {
        let feed = String::from_utf8(feed).unwrap();
        let anchor = if i < 2 { "" } else { "#comment-1" };
        assert!(feed.contains(&format!(">https://example.test/?x=1&#038;y=2{anchor}<")));
    }
    for answer in [Value::Null, Value::String(vec![b'a'; 8193])] {
        let (kept, _) = recorded(&[(hook, answer)], || get_the_guid(&post));
        assert_eq!(kept.as_ref(), post.guid);
    }
    let (limit, _) = recorded(&[(hook, Value::String(vec![b'a'; 8192]))], || {
        get_the_guid(&post)
    });
    assert_eq!(limit.len(), 8192);
}

/// Every case of `reference/feed/golden.sh`: the home feed with options
/// and post 1 changed, in RSS2 and Atom.
#[test]
fn matches_php() {
    let theme = twentytwentyfive();
    let golden = include_str!("../../tests/golden/feed.tsv");
    let mut failures = Vec::new();
    for line in golden.lines() {
        let fields: Vec<Vec<u8>> = line.split('\t').map(unhex).collect();
        let site = Changed {
            base: DefaultInstall {
                home: b"http://127.0.0.1:8081".to_vec(),
            },
            state: json_decode(&fields[0]).unwrap(),
        };
        let (php, php_atom) = (with_hyscribe(&fields[1]), with_hyscribe(&fields[2]));
        let (php_rdf, php_rss) = (with_hyscribe(&fields[3]), with_hyscribe(&fields[4]));
        let title = php
            .get(php.find("<title>").unwrap() + 7..php.find("</title>").unwrap())
            .unwrap();
        let request = Request {
            uri: b"/?feed=rss2".to_vec(),
            posts: vec![site.post(1).unwrap()],
            ..site.base.request("")
        };
        let last = Some("2026-10-27 08:08:15");
        let ours = rss2(&theme, &site, &request, title.as_bytes(), last, None);
        if ours != php.as_bytes() {
            failures.push(format!("rss2 {}{}", line.len(), difference(&php, &ours)));
        }
        let request = Request {
            uri: b"/?feed=atom".to_vec(),
            ..request
        };
        let ours = atom(&theme, &site, &request, title.as_bytes(), last, None);
        if ours != php_atom.as_bytes() {
            failures.push(format!(
                "atom {:?}{}",
                site.state,
                difference(&php_atom, &ours)
            ));
        }
        let request = Request {
            uri: b"/?feed=rdf".to_vec(),
            ..request
        };
        let ours = rdf(&theme, &site, &request, title.as_bytes(), last);
        if ours != php_rdf.as_bytes() {
            failures.push(format!(
                "rdf {:?}{}",
                site.state,
                difference(&php_rdf, &ours)
            ));
        }
        let request = Request {
            uri: b"/?feed=comments-rss".to_vec(),
            ..request
        };
        let ours = rss092(&theme, &site, &request, title.as_bytes(), last);
        if ours != php_rss.as_bytes() {
            failures.push(format!(
                "rss {:?}{}",
                site.state,
                difference(&php_rss, &ours)
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "{} differ:\n{}",
        failures.len(),
        failures.join("\n")
    );
    assert_eq!(golden.lines().count(), 18);
}

/// A feed of no posts is built at the site's last change, if any.
#[test]
fn feed_without_posts() {
    let theme = twentytwentyfive();
    let site = DefaultInstall {
        home: b"http://127.0.0.1:8081".to_vec(),
    };
    let request = Request {
        feed: true,
        ..Request::default()
    };
    let feed = |last| String::from_utf8(rss2(&theme, &site, &request, b"T", last, None)).unwrap();
    assert!(
        feed(Some("2026-10-27 08:08:15"))
            .contains("<lastBuildDate>Tue, 27 Oct 2026 08:08:15 +0000</lastBuildDate>")
    );
    assert!(feed(None).contains("<lastBuildDate></lastBuildDate>"));
    assert!(feed(None).ends_with("</generator>\n</channel>\n</rss>\n"));
}

/// The site icon's image is titled with the feed's title, or with the
/// site's name when that is empty, and the Atom feed's icon is a tag.
#[test]
fn icon_titles() {
    let theme = twentytwentyfive();
    let site = DefaultInstall {
        home: b"http://127.0.0.1:8081".to_vec(),
    };
    let request = Request {
        feed: true,
        ..Request::default()
    };
    let icon = Some(&b"http://127.0.0.1:8081/i.png"[..]);
    let feed = |title: &[u8]| rss2(&theme, &site, &request, title, None, icon);
    let titled = String::from_utf8(feed(b"T")).unwrap();
    assert!(
        titled
            .contains("\n<image>\n\t<url>http://127.0.0.1:8081/i.png</url>\n\t<title>T</title>\n")
    );
    let unnamed = String::from_utf8(feed(b"")).unwrap();
    assert!(unnamed.contains("<title>HyScribe Default Install</title>\n\t<link>"));
    let atom = atom(&theme, &site, &request, b"T", None, icon);
    let atom = String::from_utf8(atom).unwrap();
    assert!(atom.contains("</generator>\n<icon>http://127.0.0.1:8081/i.png</icon>\n"));
}

/// `bloginfo_rss()` turns a named entity of the description into a numeric
/// one, in each feed that prints it, where `get_bloginfo_rss()` leaves it.
#[test]
fn the_description_is_printed_with_numeric_entities() {
    let theme = twentytwentyfive();
    let site = Changed {
        base: DefaultInstall {
            home: b"http://127.0.0.1:8081".to_vec(),
        },
        state: json_decode(br#"{"options":{"blogdescription":"Caf&eacute; &amp; more"}}"#).unwrap(),
    };
    let request = Request {
        feed: true,
        ..Request::default()
    };
    let rss = String::from_utf8(rss2(&theme, &site, &request, b"T", None, None)).unwrap();
    assert!(
        rss.contains("<description>Caf&#233; &#38; more</description>"),
        "{rss}"
    );
    let atom = String::from_utf8(atom(&theme, &site, &request, b"T", None, None)).unwrap();
    assert!(
        atom.contains("<subtitle type=\"text\">Caf&#233; &#38; more</subtitle>"),
        "{atom}"
    );
    assert_eq!(bloginfo(b"Caf&eacute;"), b"Caf&eacute;");
}

/// The comments of a case, as the oracle's feed query found them.
fn feed_comments(state: &Value) -> Vec<Comment> {
    let text = |row: &Value, name| row.get_str(name).unwrap().to_php_string();
    let number = |row: &Value, name| row.get_str(name).unwrap().to_int() as u64;
    state
        .get_str("comments")
        .and_then(Value::as_array)
        .unwrap_or_default()
        .iter()
        .map(|(_, row)| Comment {
            id: number(row, "comment_ID"),
            post_id: number(row, "comment_post_ID"),
            author: text(row, "comment_author"),
            author_email: text(row, "comment_author_email"),
            author_url: text(row, "comment_author_url"),
            author_ip: text(row, "comment_author_IP"),
            date: String::from_utf8(text(row, "comment_date")).unwrap(),
            date_gmt: String::from_utf8(text(row, "comment_date_gmt")).unwrap(),
            content: text(row, "comment_content"),
            comment_type: text(row, "comment_type"),
            parent: number(row, "comment_parent"),
            user_id: number(row, "user_id"),
        })
        .collect()
}

/// Every comment feed case of `reference/feed/golden.sh`.
#[test]
fn comment_feeds_match_php() {
    let theme = twentytwentyfive();
    let golden = include_str!("../../tests/golden/comment-feeds.tsv");
    let mut failures = Vec::new();
    for line in golden.lines() {
        let fields: Vec<Vec<u8>> = line.split('\t').map(unhex).collect();
        let state = String::from_utf8_lossy(&fields[0]).into_owned();
        let site = Changed {
            base: DefaultInstall {
                home: b"http://127.0.0.1:8081".to_vec(),
            },
            state: json_decode(&fields[0]).unwrap(),
        };
        let (php, php_atom) = (with_hyscribe(&fields[1]), with_hyscribe(&fields[2]));
        let query = site.state.get_str("query").unwrap();
        let id = |name| query.get_str(name).map(|id| id.to_int() as u64);
        let (single, page) = (id("p"), id("page_id"));
        let search = query.get_str("s").map(Value::to_php_string);
        let post = single.or(page).unwrap_or(1);
        let uri = format!(
            "/?{}",
            query
                .as_array()
                .unwrap()
                .iter()
                .map(|(k, v)| format!(
                    "{}={}",
                    String::from_utf8(k.to_php_string()).unwrap(),
                    String::from_utf8(hyscribe_phpser::urlencode(&v.to_php_string())).unwrap()
                ))
                .collect::<Vec<_>>()
                .join("&")
        );
        let request = Request {
            singular: single.or(page).is_some(),
            search,
            uri: uri.into_bytes(),
            posts: vec![site.post(post).unwrap()],
            ..site.base.request("")
        };
        let title = php
            .get(php.find("Comments for ").map_or(0, |at| at + 13)..php.find("\t</title>").unwrap())
            .unwrap();
        let ours = rss2_comments(
            &theme,
            &site,
            &request,
            title.as_bytes(),
            single.is_some(),
            &feed_comments(&site.state),
            Some("2026-10-27 08:08:15"),
        );
        if ours != php.as_bytes() {
            failures.push(format!("rss2 {state}{}", difference(&php, &ours)));
        }
        let atom_uri = String::from_utf8(request.uri.clone())
            .unwrap()
            .replace("rss2", "atom");
        let request = Request {
            uri: atom_uri.into_bytes(),
            ..request
        };
        let ours = atom_comments(
            &theme,
            &site,
            &request,
            title.as_bytes(),
            &feed_comments(&site.state),
            Some("2026-10-27 08:08:15"),
        );
        if ours != php_atom.as_bytes() {
            failures.push(format!("atom {state}{}", difference(&php_atom, &ours)));
        }
    }
    assert!(
        failures.is_empty(),
        "{} differ:\n{}",
        failures.len(),
        failures.join("\n")
    );
    assert_eq!(golden.lines().count(), 12);
}

/// `get_self_link()` keeps the site's scheme.
#[test]
fn a_feed_links_itself_over_the_site_s_scheme() {
    let request = Request {
        uri: b"/feed/".to_vec(),
        ..Request::default()
    };
    for home in ["https://example.test", "http://example.test:8081"] {
        let site = DefaultInstall { home: home.into() };
        let link = String::from_utf8(self_link(&site, &request)).unwrap();
        assert_eq!(link, format!("{home}/feed/"));
    }
}

/// The filters of a feed's items run with the item's post the global one,
/// in the loop for a post's feed and outside it for a comment's, each item
/// with its own, and nothing stays published after.
#[test]
fn a_feed_item_is_the_global_post_for_its_filters() {
    use hyscribe_model::hooks::{Dispatch, scoped};
    use std::sync::{Arc, Mutex};

    const HOOKS: [&str; 4] = ["get_the_guid", "the_title", "excerpt_more", "the_content"];
    #[derive(Default)]
    struct Asked(Mutex<Vec<(String, Option<u64>, bool)>>);
    impl Dispatch for Asked {
        fn attached(&self, hook: &str) -> bool {
            HOOKS.contains(&hook) || hook == "excerpt_length"
        }
        fn filter(&self, hook: &str, value: Value, _: &[Value]) -> Value {
            let found = crate::global::global();
            let (post, looping) = found.map_or((None, false), |g| (g.post, g.in_the_loop));
            self.0.lock().unwrap().push((hook.into(), post, looping));
            match hook {
                "excerpt_length" => Value::Int(2),
                _ => value,
            }
        }
        fn action(&self, _: &str, _: &[Value]) {}
    }

    let theme = twentytwentyfive();
    let site = DefaultInstall {
        home: b"http://127.0.0.1:8081".to_vec(),
    };
    let first = site.post(1).unwrap();
    let second = Post {
        id: 2,
        guid: b"http://127.0.0.1:8081/?p=2".to_vec(),
        ..first.clone()
    };
    let request = Request {
        posts: vec![first, second],
        ..site.request("")
    };
    let comments = site.comments(1);
    let feeds: [(&str, &dyn Fn() -> Vec<u8>); 6] = [
        ("rss2", &|| rss2(&theme, &site, &request, b"T", None, None)),
        ("rdf", &|| rdf(&theme, &site, &request, b"T", None)),
        ("rss092", &|| rss092(&theme, &site, &request, b"T", None)),
        ("atom", &|| atom(&theme, &site, &request, b"T", None, None)),
        ("rss2 comments", &|| {
            rss2_comments(&theme, &site, &request, b"T", false, &comments, None)
        }),
        ("atom comments", &|| {
            atom_comments(&theme, &site, &request, b"T", &comments, None)
        }),
    ];
    for (name, feed) in feeds {
        let asked = Arc::new(Asked::default());
        let dispatch: Arc<dyn Dispatch> = asked.clone();
        scoped(&dispatch, feed);
        assert!(crate::global::global().is_none(), "{name}");
        let seen = asked.0.lock().unwrap().clone();
        let ran = |hook: &str| -> Vec<(Option<u64>, bool)> {
            let named = seen.iter().filter(|(called, ..)| called == hook);
            named.map(|(_, post, looping)| (*post, *looping)).collect()
        };
        if name.ends_with("comments") {
            // Each comment's post, as `$GLOBALS['post']` is set for it.
            let guids = ran("get_the_guid");
            assert!(!guids.is_empty(), "{name}");
            assert!(
                guids.iter().all(|found| *found == (Some(1), false)),
                "{name}"
            );
            continue;
        }
        let each = |hook: &str| {
            let mut posts = ran(hook);
            posts.dedup();
            posts
        };
        let looped = vec![(Some(1), true), (Some(2), true)];
        assert_eq!(each("the_title"), looped, "{name}");
        assert_eq!(each("excerpt_more"), looped, "{name}");
        if ["rss2", "atom"].contains(&name) {
            assert_eq!(each("get_the_guid"), looped, "{name}");
        }
    }
}
