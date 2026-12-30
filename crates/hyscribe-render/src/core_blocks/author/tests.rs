// SPDX-License-Identifier: AGPL-3.0-or-later

use std::sync::LazyLock;

use hyscribe_model::{Post, PostQuery, Term, User};
use hyscribe_phpser::json_decode;
use hyscribe_testkit::unhex;

use crate::blocks::parse_blocks;
use crate::core_blocks::render;
use crate::fixture::DefaultInstall;
use crate::site::{Request, Site};
use crate::template::Renderer;
use crate::theme::twentytwentyfive;
use crate::types::PostType;

/// The default install, its admin with a biography.
struct Described {
    site: DefaultInstall,
    description: Vec<u8>,
}

impl Site for Described {
    fn option(&self, name: &str) -> Option<Vec<u8>> {
        self.site.option(name)
    }

    fn home_url(&self) -> Vec<u8> {
        self.site.home_url()
    }

    fn post(&self, id: u64) -> Option<Post> {
        self.site.post(id)
    }

    fn post_terms(&self, post_id: u64, taxonomy: &str) -> Vec<Term> {
        self.site.post_terms(post_id, taxonomy)
    }

    fn post_meta(&self, post_id: u64, key: &str) -> Option<Vec<u8>> {
        self.site.post_meta(post_id, key)
    }

    fn query(&self, query: &PostQuery) -> Vec<Post> {
        self.site.query(query)
    }

    fn user(&self, id: u64) -> Option<User> {
        let user = self.site.user(id)?;
        Some(User {
            description: self.description.clone(),
            ..user
        })
    }
}

/// Every case of `reference/post-author/golden.sh`, through the render
/// callbacks alone, as the oracle leaves out the elements support.
#[test]
fn matches_php() {
    let theme = twentytwentyfive();
    let golden = include_str!("../../../tests/golden/post-author.tsv");
    let mut failures = Vec::new();
    for line in golden.lines() {
        let fields: Vec<&str> = line.split('\t').collect();
        let (markup, post, description, php) = (
            unhex(fields[0]),
            fields[1].parse().unwrap(),
            unhex(fields[2]),
            unhex(fields[3]),
        );
        let site = Described {
            site: DefaultInstall {
                home: b"http://127.0.0.1:8081".to_vec(),
            },
            description,
        };
        let request = Request {
            post: Some(post),
            ..Request::default()
        };
        let context = Renderer::new(&theme, &site, &request).context;
        let block = &parse_blocks(&markup)[0];
        let name = block.name.as_deref().unwrap();
        let ours = render(
            &context,
            name,
            block.attrs.as_deref().unwrap_or_default(),
            b"",
        )
        .unwrap();
        if ours != php {
            failures.push(format!(
                "{} {post}\n  php:  {}\n  ours: {}",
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
    assert_eq!(golden.lines().count(), 96);
}

/// Posts by user 1 of other types than the default install has.
struct Typed;

impl Site for Typed {
    fn post_types(&self) -> &[PostType] {
        static TYPES: LazyLock<Vec<PostType>> = LazyLock::new(|| {
            let kind = |name, args: &[u8]| PostType::registered(name, &json_decode(args).unwrap());
            vec![
                kind("note", br#"{"supports":["title"]}"#),
                kind("book", br#"{"supports":["title","author"]}"#),
            ]
        });
        &TYPES
    }

    fn option(&self, _: &str) -> Option<Vec<u8>> {
        None
    }

    fn home_url(&self) -> Vec<u8> {
        Vec::new()
    }

    fn post(&self, id: u64) -> Option<Post> {
        let post_type = match id {
            1 => "attachment",
            2 => "revision",
            3 => "wp_block",
            4 => "wp_template",
            5 => "wp_template_part",
            7 => "book",
            8 => "note",
            _ => "wp_navigation",
        };
        Some(Post {
            id,
            author: 1,
            post_type: post_type.into(),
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
        Some(User {
            id,
            display_name: b"admin".to_vec(),
            ..User::default()
        })
    }
}

/// `post_type_supports( $type, 'author' )`: attachments, revisions and the
/// types of patterns and templates have authors (7.2 adds the last three),
/// navigation menus do not, an extension's types as they were registered;
/// with no post, nothing shows.
#[test]
fn post_types_and_no_post() {
    let theme = twentytwentyfive();
    let shows = |post| {
        let request = Request {
            post,
            ..Request::default()
        };
        let context = Renderer::new(&theme, &Typed, &request).context;
        let author = render(&context, "core/post-author", &[], b"").unwrap();
        let biography = render(&context, "core/post-author-biography", &[], b"").unwrap();
        assert_eq!(biography, [] as [u8; 0]);
        !author.is_empty()
    };
    assert_eq!(
        [1, 2, 3, 4, 5, 6, 7, 8].map(|id| shows(Some(id))),
        [true, true, true, true, true, false, true, false]
    );
    assert!(!shows(None));
}

/// A post author block that hides its avatar still gets it, as PHP does,
/// which counts as one of the three page images that are not lazy loaded:
/// after three such blocks the next avatar loads lazily.
#[test]
fn a_hidden_avatar_counts_as_a_page_image() {
    let theme = twentytwentyfive();
    let site = DefaultInstall {
        home: b"http://127.0.0.1:8081".to_vec(),
    };
    let request = Request {
        post: Some(1),
        singular: true,
        ..Request::default()
    };
    let hidden = r#"<!-- wp:post-author {"showAvatar":false} /-->"#;
    let shown = r#"<!-- wp:post-author {"avatarSize":24} /-->"#;
    let page = |hidden_authors: usize| {
        let markup = format!("{}{shown}", hidden.repeat(hidden_authors));
        let ours = Renderer::new(&theme, &site, &request).render(markup.as_bytes());
        String::from_utf8(ours).unwrap()
    };
    assert!(page(0).contains("<img"));
    assert!(!page(0).contains("loading='lazy'"));
    assert!(!page(2).contains("loading='lazy'"));
    assert!(page(3).contains("loading='lazy'"));
}

/// `get_the_author_{$field}` is applied to the name, biography and bio the
/// author blocks print, handed the author's ID twice as a string.
#[test]
fn the_author_filters_are_applied() {
    use crate::recorder::Recorder;
    use hyscribe_model::hooks::scoped;
    use hyscribe_phpser::Value;

    let theme = twentytwentyfive();
    let site = Described {
        site: DefaultInstall {
            home: b"http://127.0.0.1:8081".to_vec(),
        },
        description: b"Bio".to_vec(),
    };
    let request = Request {
        post: Some(1),
        ..Request::default()
    };
    let context = Renderer::new(&theme, &site, &request).context;
    let show = |name: &str, attrs: &[u8]| {
        let markup = format!(
            "<!-- wp:{} {} /-->",
            name.trim_start_matches("core/"),
            String::from_utf8_lossy(attrs)
        );
        let block = &parse_blocks(markup.as_bytes())[0];
        let attrs = block.attrs.as_deref().unwrap_or_default();
        String::from_utf8(render(&context, name, attrs, b"").unwrap()).unwrap()
    };
    let (extension, calls) = Recorder::answering(
        &[
            "get_the_author_display_name",
            "get_the_author_description",
            "get_the_author_user_description",
        ],
        "<!--m-->",
    );
    let (name, biography, both) = scoped(&extension, || {
        (
            show("core/post-author-name", b"{}"),
            show("core/post-author-biography", b"{}"),
            show("core/post-author", br#"{"showBio":true}"#),
        )
    });
    assert!(name.contains("<!--m--></div>"), "{name}");
    assert!(biography.contains("Bio<!--m--></div>"), "{biography}");
    assert!(both.contains("Bio<!--m--></p>"), "{both}");
    assert!(!show("core/post-author-name", b"{}").contains("<!--m-->"));
    let calls = calls.lock().unwrap();
    let hooks: Vec<&str> = calls.iter().map(|(hook, _)| hook.as_str()).collect();
    assert_eq!(
        hooks,
        [
            "get_the_author_display_name",
            "get_the_author_description",
            "get_the_author_display_name",
            "get_the_author_user_description",
        ]
    );
    let id = Value::String(b"1".to_vec());
    assert_eq!(calls[0].1[1..], [id.clone(), id]);
}
