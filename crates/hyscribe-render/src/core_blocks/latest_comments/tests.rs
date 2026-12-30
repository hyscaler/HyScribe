// SPDX-License-Identifier: AGPL-3.0-or-later

use hyscribe_model::{Comment, Post, PostQuery, Term};
use hyscribe_testkit::unhex;

use crate::blocks::parse_blocks;
use crate::core_blocks::render;
use crate::fixture::DefaultInstall;
use crate::site::{Request, Site};
use crate::template::Renderer;
use crate::theme::twentytwentyfive;

/// Every case of `reference/latest-comments/golden.sh`, through the
/// render callback, as the oracle leaves out the elements support.
#[test]
fn matches_php() {
    let theme = twentytwentyfive();
    let site = DefaultInstall {
        home: b"http://127.0.0.1:8081".to_vec(),
    };
    let request = Request {
        home: true,
        post: Some(1),
        ..Request::default()
    };
    let golden = include_str!("../../../tests/golden/latest-comments.tsv");
    let mut failures = Vec::new();
    for line in golden.lines() {
        let (markup, php) = line.split_once('\t').unwrap();
        let (markup, php) = (unhex(markup), unhex(php));
        let context = Renderer::new(&theme, &site, &request).context;
        let block = &parse_blocks(&markup)[0];
        let attrs = block.attrs.as_deref().unwrap_or_default();
        let ours = render(&context, block.name.as_deref().unwrap(), attrs, b"").unwrap();
        if ours != php {
            failures.push(format!(
                "{}\n  php:  {}\n  ours: {}",
                String::from_utf8_lossy(&markup),
                String::from_utf8_lossy(&php),
                String::from_utf8_lossy(&ours)
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "{} differ:\n{}",
        failures.len(),
        failures[..failures.len().min(4)].join("\n")
    );
    assert_eq!(golden.lines().count(), 12);
}

/// Comments the default install has none like, on posts 1 (protected) and
/// 2 (untitled).
#[derive(Default)]
struct Odd {
    comments: Vec<Comment>,
    /// The post the user may edit.
    edits: u64,
}

impl Site for Odd {
    fn option(&self, _: &str) -> Option<Vec<u8>> {
        None
    }

    fn home_url(&self) -> Vec<u8> {
        Vec::new()
    }

    fn post(&self, id: u64) -> Option<Post> {
        Some(Post {
            id,
            title: if id == 1 {
                b"Locked".to_vec()
            } else {
                Vec::new()
            },
            password: if id == 1 { b"pw".to_vec() } else { Vec::new() },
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

    fn can_edit_post(&self, id: u64) -> bool {
        self.edits == id
    }

    fn recent_comments(&self, _: u64) -> Vec<Comment> {
        self.comments.clone()
    }
}

/// Anonymous and user comments without a site, on a protected post and an
/// untitled one; and a site with no comments.
#[test]
fn odd_comments() {
    let theme = twentytwentyfive();
    let request = Request::default();
    let html = |site: &dyn Site, markup: &[u8]| {
        let context = Renderer::new(&theme, site, &request).context;
        let block = &parse_blocks(markup)[0];
        let attrs = block.attrs.as_deref().unwrap_or_default();
        String::from_utf8(render(&context, "core/latest-comments", attrs, b"").unwrap()).unwrap()
    };
    let comment = |id, post_id, user_id| Comment {
        id,
        post_id,
        user_id,
        content: b"Some <b>text</b>".to_vec(),
        date: "2026-01-01 00:00:00".into(),
        ..Comment::default()
    };
    let site = Odd {
        comments: vec![comment(1, 1, 0), comment(2, 2, 3)],
        ..Odd::default()
    };
    let excerpts = html(&site, b"<!-- wp:latest-comments /-->");
    assert!(
        excerpts
            .contains("<span class=\"wp-block-latest-comments__comment-author\">Anonymous</span>")
    );
    assert!(
        excerpts.contains("href=\"/?author=3\">Anonymous</a>"),
        "{excerpts}"
    );
    assert!(excerpts.contains(">Protected: Locked</a>") && excerpts.contains(">(no title)</a>"));
    assert!(
        excerpts.contains("<p>Password protected</p>") && excerpts.contains("<p>Some text</p>")
    );
    let full = html(
        &site,
        br#"<!-- wp:latest-comments {"displayContent":"full"} /-->"#,
    );
    assert!(full.contains("<p>Password protected</p>") && full.contains("<p>Some <b>text</b></p>"));
    assert_eq!(
        html(&Odd::default(), b"<!-- wp:latest-comments /-->"),
        "<div class=\"has-avatars has-dates has-excerpts no-comments wp-block-latest-comments\">No comments to show.</div>"
    );
}

/// A protected post's comment shows where the REST API asks for no password:
/// the post the request unlocked, or one the user may edit.
#[test]
fn passwords_asked_for() {
    use crate::rest::{Passwords, Rendering};
    let theme = twentytwentyfive();
    let request = Request::default();
    let hidden = |passwords, edits| {
        let site = Odd {
            comments: vec![Comment {
                post_id: 1,
                content: b"Some text".to_vec(),
                ..Comment::default()
            }],
            edits,
        };
        let mut rendering = Rendering::new(&theme, &site, &request);
        rendering.ask(passwords);
        let html = rendering.render_block("core/latest-comments", Vec::new(), None);
        let html = String::from_utf8(html).unwrap();
        assert_ne!(
            html.contains("Some text"),
            html.contains("Password protected")
        );
        let hidden = html.contains("Password protected");
        let post = site.post(1).unwrap();
        assert_eq!(rendering.password_required(&post), hidden);
        let class = String::from_utf8(rendering.post_class(&post)).unwrap();
        let state = ["post-password-protected", "post-password-required"][usize::from(hidden)];
        assert!(class.split(' ').any(|own| own == state), "{class}");
        hidden
    };
    assert!(hidden(Passwords::Asked, 1));
    assert!(hidden(Passwords::Editable, 2) && !hidden(Passwords::Editable, 1));
    assert!(hidden(Passwords::Given(2), 2) && !hidden(Passwords::Given(2), 1));
    assert!(!hidden(Passwords::Given(1), 0));
}

#[test]
fn comment_filters_run_after_password_protection_and_before_paragraphs() {
    use hyscribe_phpser::Value;
    let theme = twentytwentyfive();
    let request = Request::default();
    let site = Odd {
        comments: vec![Comment {
            id: 37,
            post_id: 1,
            author_email: b"private@example.org".to_vec(),
            content: b"hidden text".to_vec(),
            ..Comment::default()
        }],
        ..Odd::default()
    };
    let context = Renderer::new(&theme, &site, &request).context;
    let attrs = br#"<!-- wp:latest-comments {"displayContent":null,"displayAvatar":false,"displayDate":false} /-->"#;
    let parsed = parse_blocks(attrs);
    let render = || {
        let attrs = parsed[0].attrs.as_deref().unwrap();
        render(&context, "core/latest-comments", attrs, b"").unwrap()
    };
    let text = |s: &str| Value::String(s.as_bytes().to_vec());
    let answers = [
        ("comment_excerpt_length", Value::Int(1)),
        ("get_comment_excerpt", text("Filtered")),
    ];
    let (html, fired) = hyscribe_testkit::hooks::recorded(&answers, render);
    assert!(String::from_utf8(html).unwrap().contains("<p>Filtered</p>"));
    let calls: Vec<_> = fired
        .into_iter()
        .filter(|f| f.0.contains("comment_excerpt"))
        .collect();
    assert_eq!(
        calls,
        [
            ("comment_excerpt_length".into(), Value::Int(20), vec![]),
            (
                "get_comment_excerpt".into(),
                text("Password&hellip;"),
                vec![text("37"), Value::Int(37)]
            ),
        ]
    );
}
