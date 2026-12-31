// SPDX-License-Identifier: AGPL-3.0-or-later

use hyscribe_testkit::unhex;

use crate::core_blocks::tag_cloud::tests::{Tagged, golden_terms};
use crate::site::{Request, Site};
use crate::template::Renderer;
use crate::theme::twentytwentyfive;

/// The default install with the options `reference/legacy-widget/golden.sh`
/// set and rolled back, signing as its `salt` filter does.
struct Widgets {
    install: crate::fixture::DefaultInstall,
    options: Vec<(String, Vec<u8>)>,
}

impl Site for Widgets {
    fn option(&self, name: &str) -> Option<Vec<u8>> {
        let set = self.options.iter().find(|(n, _)| n == name);
        set.map(|(_, value)| value.clone())
            .or_else(|| self.install.option(name))
    }
    fn home_url(&self) -> Vec<u8> {
        self.install.home_url()
    }
    fn post(&self, id: u64) -> Option<hyscribe_model::Post> {
        self.install.post(id)
    }
    fn post_terms(&self, post_id: u64, taxonomy: &str) -> Vec<hyscribe_model::Term> {
        self.install.post_terms(post_id, taxonomy)
    }
    fn post_meta(&self, post_id: u64, key: &str) -> Option<Vec<u8>> {
        self.install.post_meta(post_id, key)
    }
    fn query(&self, query: &hyscribe_model::PostQuery) -> Vec<hyscribe_model::Post> {
        self.install.query(query)
    }
    fn date_counts(
        &self,
        post_type: &str,
        period: hyscribe_model::Period,
    ) -> Vec<hyscribe_model::DateCount> {
        self.install.date_counts(post_type, period)
    }
    fn wp_hash(&self, data: &[u8]) -> Option<String> {
        Some(hyscribe_phpser::hash_hmac_md5(data, b"test-salt"))
    }
}

/// Every case of `reference/legacy-widget/golden.sh`.
#[test]
fn legacy_widgets_match_php() {
    let golden = include_str!("../../tests/golden/legacy-widget.tsv");
    let lines: Vec<Vec<&str>> = golden.lines().map(|l| l.split('\t').collect()).collect();
    // Options apply from where the oracle set them; its `WP_SITEURL`
    // overrides the stored one.
    let mut options = vec![("siteurl".to_string(), b"http://127.0.0.1:8081".to_vec())];
    let theme = twentytwentyfive();
    let mut failures = Vec::new();
    for f in &lines {
        if f[0] == "option" {
            options.insert(0, (f[1].to_string(), unhex(f[2])));
            continue;
        }
        let site = Widgets {
            install: crate::fixture::DefaultInstall {
                home: b"http://127.0.0.1:8081".to_vec(),
            },
            options: options.clone(),
        };
        let request = Request {
            search_query: unhex(f[1]),
            ..Default::default()
        };
        let (markup, php) = (unhex(f[2]), unhex(f[3]));
        let ours = Renderer::new(&theme, &site, &request).render(&markup);
        if ours != php {
            failures.push(format!(
                "{} / {}\n  php:  {}\n  ours: {}",
                String::from_utf8_lossy(&markup),
                f[1],
                String::from_utf8_lossy(&php),
                String::from_utf8_lossy(&ours)
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "{} differ:\n{}",
        failures.len(),
        failures.join("\n")
    );
    assert_eq!(lines.len(), 108);
}

/// A block naming a stored widget shows it where it is inactive, as a block
/// theme has no other sidebar, and one naming a widget nobody registered
/// shows nothing.
#[test]
fn a_block_shows_the_stored_widget_it_names() {
    let shown = |sidebars: &[u8], block: &str| {
        let site = Widgets {
            install: crate::fixture::DefaultInstall {
                home: b"http://127.0.0.1:8081".to_vec(),
            },
            options: vec![
                ("sidebars_widgets".into(), sidebars.to_vec()),
                (
                    "widget_text".into(),
                    br#"a:1:{i:2;a:2:{s:5:"title";s:4:"Kept";s:4:"text";s:4:"Body";}}"#.to_vec(),
                ),
            ],
        };
        let request = Request::default();
        let html = Renderer::new(&twentytwentyfive(), &site, &request).render(block.as_bytes());
        String::from_utf8(html).unwrap()
    };
    let inactive = br#"a:1:{s:19:"wp_inactive_widgets";a:1:{i:0;s:6:"text-2";}}"#;
    let placed = br#"a:1:{s:9:"sidebar-1";a:1:{i:0;s:6:"text-2";}}"#;
    let named = r#"<!-- wp:legacy-widget {"id":"text-2"} /-->"#;
    let html = shown(inactive, named);
    assert!(html.contains("Kept") && html.contains("Body"), "{html}");
    assert_eq!(shown(placed, named), "");
    let unknown = r#"<!-- wp:legacy-widget {"idBase":"nobody"} /-->"#;
    assert_eq!(shown(inactive, unknown), "");
}

/// Without the salts `wp_hash()` signs with, no instance checks out.
#[test]
fn no_salts_no_signed_instances() {
    let site = crate::fixture::DefaultInstall {
        home: b"http://127.0.0.1:8081".to_vec(),
    };
    let request = Request::default();
    let markup = br#"<!-- wp:legacy-widget {"idBase":"search","instance":{"encoded":"YTowOnt9","hash":"x"}} /-->"#;
    assert_eq!(site.wp_hash(b"a:0:{}"), None);
    let html = Renderer::new(&twentytwentyfive(), &site, &request).render(markup);
    assert_eq!(html, [] as [u8; 0]);
}

/// The default install with `reference/recent-posts-widget/golden.sh`'s
/// published posts and pages, newest first.
struct Recent {
    install: crate::fixture::DefaultInstall,
    posts: Vec<hyscribe_model::Post>,
}

impl Site for Recent {
    fn option(&self, name: &str) -> Option<Vec<u8>> {
        self.install.option(name)
    }
    fn home_url(&self) -> Vec<u8> {
        self.install.home_url()
    }
    fn post(&self, id: u64) -> Option<hyscribe_model::Post> {
        self.posts.iter().find(|post| post.id == id).cloned()
    }
    fn post_terms(&self, _: u64, _: &str) -> Vec<hyscribe_model::Term> {
        Vec::new()
    }
    fn post_meta(&self, _: u64, _: &str) -> Option<Vec<u8>> {
        None
    }
    /// Those of the types asked for, newest first, as many as asked for.
    fn query(&self, query: &hyscribe_model::PostQuery) -> Vec<hyscribe_model::Post> {
        let limit = usize::try_from(query.limit).unwrap();
        let typed = |post: &&hyscribe_model::Post| {
            query.post_types.is_empty() || query.post_types.contains(&post.post_type)
        };
        self.posts
            .iter()
            .filter(typed)
            .take(limit)
            .cloned()
            .collect()
    }
    fn wp_hash(&self, data: &[u8]) -> Option<String> {
        Some(hyscribe_phpser::hash_hmac_md5(data, b"test-salt"))
    }
}

/// Every case of `reference/recent-posts-widget/golden.sh`.
#[test]
fn recent_posts_match_php() {
    let golden = include_str!("../../tests/golden/recent-posts-widget.tsv");
    let theme = twentytwentyfive();
    let mut failures = Vec::new();
    for line in golden.lines() {
        let f: Vec<&str> = line.split('\t').collect();
        let state = hyscribe_phpser::json_decode(&unhex(f[2])).unwrap();
        let field = |row: &hyscribe_phpser::Value, i| {
            row.get(&hyscribe_phpser::Key::Int(i))
                .unwrap()
                .to_php_string()
        };
        let posts = state.get_str("posts").unwrap().as_array().unwrap();
        let site = Recent {
            install: crate::fixture::DefaultInstall {
                home: b"http://127.0.0.1:8081".to_vec(),
            },
            posts: posts
                .iter()
                .map(|(_, row)| hyscribe_model::Post {
                    id: String::from_utf8(field(row, 0)).unwrap().parse().unwrap(),
                    title: field(row, 1),
                    date: String::from_utf8(field(row, 2)).unwrap(),
                    password: field(row, 3),
                    status: "publish".into(),
                    post_type: String::from_utf8(field(row, 4)).unwrap(),
                    ..hyscribe_model::Post::default()
                })
                .collect(),
        };
        let request = Request {
            queried_object_id: state.get_str("queried").unwrap().to_int() as u64,
            ..Default::default()
        };
        let (markup, php) = (unhex(f[0]), unhex(f[3]));
        let ours = Renderer::new(&theme, &site, &request).render(&markup);
        if ours != php {
            failures.push(format!(
                "{} {}\n  php:  {:?}\n  ours: {:?}",
                String::from_utf8_lossy(&markup),
                f[1],
                String::from_utf8_lossy(&php),
                String::from_utf8_lossy(&ours)
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "{} differ:\n{}",
        failures.len(),
        failures[..failures.len().min(2)].join("\n")
    );
    assert_eq!(golden.lines().count(), 34);
}

/// A site serving the comments, posts and users of a state.
struct Talk {
    install: crate::fixture::DefaultInstall,
    comments: Vec<hyscribe_model::Comment>,
    posts: Vec<hyscribe_model::Post>,
    users: Vec<hyscribe_model::User>,
}

impl Site for Talk {
    fn option(&self, name: &str) -> Option<Vec<u8>> {
        self.install.option(name)
    }
    fn home_url(&self) -> Vec<u8> {
        self.install.home_url()
    }
    fn post(&self, id: u64) -> Option<hyscribe_model::Post> {
        self.posts.iter().find(|post| post.id == id).cloned()
    }
    fn post_terms(&self, _: u64, _: &str) -> Vec<hyscribe_model::Term> {
        Vec::new()
    }
    fn post_meta(&self, _: u64, _: &str) -> Option<Vec<u8>> {
        None
    }
    fn query(&self, _: &hyscribe_model::PostQuery) -> Vec<hyscribe_model::Post> {
        Vec::new()
    }
    fn recent_comments(&self, limit: u64) -> Vec<hyscribe_model::Comment> {
        let limit = usize::try_from(limit).unwrap_or(usize::MAX);
        self.comments.iter().take(limit).cloned().collect()
    }
    fn user(&self, id: u64) -> Option<hyscribe_model::User> {
        self.users.iter().find(|user| user.id == id).cloned()
    }
    fn wp_hash(&self, data: &[u8]) -> Option<String> {
        Some(hyscribe_phpser::hash_hmac_md5(data, b"test-salt"))
    }
}

/// Every case of `reference/recent-comments-widget/golden.sh`, in order:
/// only the first widget of the run is `#recentcomments`.
#[test]
fn recent_comments_match_php() {
    let golden = include_str!("../../tests/golden/recent-comments-widget.tsv");
    let theme = twentytwentyfive();
    let request = Request::default();
    let mut shown = false;
    let mut failures = Vec::new();
    for line in golden.lines() {
        let f: Vec<&str> = line.split('\t').collect();
        let state = hyscribe_phpser::json_decode(&unhex(f[1])).unwrap();
        let rows = |name| {
            state
                .get_str(name)
                .unwrap()
                .as_array()
                .unwrap()
                .iter()
                .map(|(_, row)| row.clone())
                .collect::<Vec<_>>()
        };
        let text = |row: &hyscribe_phpser::Value, i| {
            row.get(&hyscribe_phpser::Key::Int(i))
                .unwrap()
                .to_php_string()
        };
        let int = |row: &hyscribe_phpser::Value, i| {
            row.get(&hyscribe_phpser::Key::Int(i)).unwrap().to_int() as u64
        };
        let site = Talk {
            install: crate::fixture::DefaultInstall {
                home: b"http://127.0.0.1:8081".to_vec(),
            },
            comments: rows("comments")
                .iter()
                .map(|row| hyscribe_model::Comment {
                    id: int(row, 0),
                    post_id: int(row, 1),
                    author: text(row, 2),
                    author_url: text(row, 3),
                    user_id: int(row, 4),
                    ..hyscribe_model::Comment::default()
                })
                .collect(),
            posts: rows("posts")
                .iter()
                .map(|row| hyscribe_model::Post {
                    id: int(row, 0),
                    title: text(row, 1),
                    password: text(row, 2),
                    post_type: String::from_utf8(text(row, 3)).unwrap(),
                    name: text(row, 4),
                    date: String::from_utf8(text(row, 5)).unwrap(),
                    status: "publish".into(),
                    ..hyscribe_model::Post::default()
                })
                .collect(),
            users: rows("users")
                .iter()
                .map(|row| hyscribe_model::User {
                    id: int(row, 0),
                    display_name: text(row, 1),
                    ..hyscribe_model::User::default()
                })
                .collect(),
        };
        let (markup, php) = (unhex(f[0]), unhex(f[2]));
        let mut renderer = Renderer::new(&theme, &site, &request);
        renderer.recent_comments_shown = shown;
        let ours = renderer.render(&markup);
        shown = renderer.recent_comments_shown;
        if ours != php {
            failures.push(format!(
                "{}\n  php:  {:?}\n  ours: {:?}",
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
        failures[..failures.len().min(2)].join("\n")
    );
    assert_eq!(golden.lines().count(), 11);
}

/// Every case of `reference/tag-cloud-widget/golden.sh`.
#[test]
fn tag_cloud_matches_php() {
    let golden = include_str!("../../tests/golden/tag-cloud-widget.tsv");
    let theme = twentytwentyfive();
    let request = Request::default();
    let mut failures = Vec::new();
    for line in golden.lines() {
        let f: Vec<&str> = line.split('\t').collect();
        let site = Tagged {
            site: crate::fixture::DefaultInstall {
                home: b"http://127.0.0.1:8081".to_vec(),
            },
            terms: golden_terms(&unhex(f[1])),
        };
        let (markup, php) = (unhex(f[0]), unhex(f[2]));
        let ours = Renderer::new(&theme, &site, &request).render(&markup);
        if ours != php {
            failures.push(format!(
                "{} {}\n  php:  {:?}\n  ours: {:?}",
                String::from_utf8_lossy(&markup),
                String::from_utf8_lossy(&unhex(f[1])),
                String::from_utf8_lossy(&php),
                String::from_utf8_lossy(&ours)
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "{} differ:\n{}",
        failures.len(),
        failures[..failures.len().min(2)].join("\n")
    );
    assert_eq!(golden.lines().count(), 64);
}

/// The default install with the posts, pages and reading options of a
/// state.
struct Paged {
    install: crate::fixture::DefaultInstall,
    posts: Vec<hyscribe_model::Post>,
    options: hyscribe_phpser::Value,
}

impl Site for Paged {
    fn option(&self, name: &str) -> Option<Vec<u8>> {
        match self.options.get_str(name) {
            Some(value) => Some(value.to_php_string()),
            None => self.install.option(name),
        }
    }
    fn home_url(&self) -> Vec<u8> {
        self.install.home_url()
    }
    fn post(&self, id: u64) -> Option<hyscribe_model::Post> {
        self.posts.iter().find(|post| post.id == id).cloned()
    }
    fn post_terms(&self, _: u64, _: &str) -> Vec<hyscribe_model::Term> {
        Vec::new()
    }
    fn post_meta(&self, _: u64, _: &str) -> Option<Vec<u8>> {
        None
    }
    /// The published posts of the types asked for, less those excluded,
    /// sorted by the columns the golden uses (titles compare as MySQL's
    /// collation does for these).
    fn query(&self, query: &hyscribe_model::PostQuery) -> Vec<hyscribe_model::Post> {
        use hyscribe_model::OrderBy;
        // get_pages() asks for every published page, and only those.
        assert_eq!(query.statuses, [] as [hyscribe_model::StatusFilter; 0]);
        assert_eq!(query.limit, u32::MAX);
        let mut posts: Vec<_> = self
            .posts
            .iter()
            .filter(|post| {
                query.post_types.contains(&post.post_type)
                    && post.status == "publish"
                    && !query.exclude.contains(&post.id)
            })
            .cloned()
            .collect();
        posts.sort_by(|a, b| {
            query
                .order
                .iter()
                .map(|(by, ascending)| {
                    let order = match by {
                        OrderBy::Title => a
                            .title
                            .to_ascii_lowercase()
                            .cmp(&b.title.to_ascii_lowercase()),
                        OrderBy::MenuOrder => a.menu_order.cmp(&b.menu_order),
                        OrderBy::Id => a.id.cmp(&b.id),
                        OrderBy::Date => a.date.cmp(&b.date),
                        OrderBy::Modified => a.modified.cmp(&b.modified),
                        other => panic!("no {other:?} order in the golden"),
                    };
                    if *ascending { order } else { order.reverse() }
                })
                .find(|order| order.is_ne())
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        posts
    }
    fn wp_hash(&self, data: &[u8]) -> Option<String> {
        Some(hyscribe_phpser::hash_hmac_md5(data, b"test-salt"))
    }
}

/// A chain of pages deeper than the walker's cut lists without a stack
/// overflow, on a thread with a small stack.
#[test]
fn page_chain_deeper_than_the_cut() {
    let (sender, receiver) = std::sync::mpsc::channel();
    std::thread::Builder::new()
        .stack_size(256 * 1024)
        .spawn(move || {
            let site = Paged {
                install: crate::fixture::DefaultInstall {
                    home: b"http://127.0.0.1:8081".to_vec(),
                },
                posts: (1..=3000)
                    .map(|id| hyscribe_model::Post {
                        id,
                        title: b"p".to_vec(),
                        parent: id - 1,
                        date: "2026-01-01 00:00:00".into(),
                        modified: "2026-01-01 00:00:00".into(),
                        post_type: "page".into(),
                        status: "publish".into(),
                        ..hyscribe_model::Post::default()
                    })
                    .collect(),
                options: hyscribe_phpser::Value::Array(Vec::new()),
            };
            let theme = twentytwentyfive();
            let markup = br#"<!-- wp:legacy-widget {"idBase":"pages","instance":{"encoded":"YTowOnt9","hash":"08e183a043564a1e1d748a0a4d7ae5df"}} /-->"#;
            let html = Renderer::new(&theme, &site, &Request::default()).render(markup);
            let _ = sender.send(String::from_utf8(html).unwrap());
        })
        .unwrap();
    let html = receiver
        .recv_timeout(std::time::Duration::from_secs(20))
        .expect("the render did not finish");
    assert_eq!(html.matches("</li>").count(), 3000);
    assert_eq!(
        html.matches("<ul class='children'>").count(),
        crate::pages::MAX_TREE_DEPTH
    );
}

/// Every case of `reference/pages-widget/golden.sh`.
#[test]
fn pages_match_php() {
    let golden = include_str!("../../tests/golden/pages-widget.tsv");
    let theme = twentytwentyfive();
    let mut failures = Vec::new();
    for line in golden.lines() {
        let f: Vec<&str> = line.split('\t').collect();
        let state = hyscribe_phpser::json_decode(&unhex(f[2])).unwrap();
        let text = |row: &hyscribe_phpser::Value, i| {
            row.get(&hyscribe_phpser::Key::Int(i))
                .unwrap()
                .to_php_string()
        };
        let int = |row: &hyscribe_phpser::Value, i| {
            row.get(&hyscribe_phpser::Key::Int(i)).unwrap().to_int()
        };
        let string = |row: &hyscribe_phpser::Value, i| String::from_utf8(text(row, i)).unwrap();
        let site = Paged {
            install: crate::fixture::DefaultInstall {
                home: b"http://127.0.0.1:8081".to_vec(),
            },
            posts: state
                .get_str("posts")
                .unwrap()
                .as_array()
                .unwrap()
                .iter()
                .map(|(_, row)| hyscribe_model::Post {
                    id: int(row, 0) as u64,
                    title: text(row, 1),
                    parent: int(row, 2) as u64,
                    menu_order: int(row, 3),
                    password: text(row, 4),
                    date: string(row, 5),
                    name: text(row, 6),
                    post_type: string(row, 7),
                    status: string(row, 8),
                    modified: string(row, 9),
                    ..hyscribe_model::Post::default()
                })
                .collect(),
            options: state.get_str("options").unwrap().clone(),
        };
        let flag = |name| state.get_str(name).is_some_and(|v| !v.is_empty());
        let request = Request {
            singular: flag("singular"),
            home: flag("home"),
            queried_object_id: state.get_str("queried").unwrap().to_int() as u64,
            ..Default::default()
        };
        let (markup, php) = (unhex(f[0]), unhex(f[3]));
        let ours = Renderer::new(&theme, &site, &request).render(&markup);
        if ours != php {
            failures.push(format!(
                "{} {}\n  php:  {:?}\n  ours: {:?}",
                String::from_utf8_lossy(&markup),
                f[1],
                String::from_utf8_lossy(&php),
                String::from_utf8_lossy(&ours)
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "{} differ:\n{}",
        failures.len(),
        failures[..failures.len().min(2)].join("\n")
    );
    assert_eq!(golden.lines().count(), 136);
}

/// The default install with `reference/media-image-widget/golden.sh`'s
/// attachments and their meta.
struct Attached {
    install: crate::fixture::DefaultInstall,
    attachments: Vec<(hyscribe_model::Post, hyscribe_phpser::Value)>,
    /// The options the oracle stored, as stored.
    options: Vec<(String, Vec<u8>)>,
    /// The sizes a theme added.
    added: Vec<hyscribe_model::image_sizes::AddedSize>,
}

/// The site a golden's state describes: its attachments, each a row of ID,
/// MIME type, excerpt and GUID, then title and status when it has seven
/// fields, then its meta; and its options, if any.
fn attached(state: &hyscribe_phpser::Value) -> Attached {
    use hyscribe_phpser::{Key, Value};
    let rows = state.get_str("attachments").unwrap().as_array().unwrap();
    let attachments = rows
        .iter()
        .map(|(_, row)| {
            let fields: Vec<&Value> = row.as_array().unwrap().iter().map(|(_, v)| v).collect();
            let text = |i: usize| fields[i].to_php_string();
            let (title, status) = match fields.len() {
                7 => (text(4), String::from_utf8(text(5)).unwrap()),
                _ => (Vec::new(), "inherit".to_string()),
            };
            let post = hyscribe_model::Post {
                id: fields[0].to_int() as u64,
                post_type: "attachment".into(),
                mime_type: String::from_utf8(text(1)).unwrap(),
                excerpt: text(2),
                guid: text(3),
                title,
                status,
                ..hyscribe_model::Post::default()
            };
            (post, fields[fields.len() - 1].clone())
        })
        .collect();
    let options = state
        .get(&Key::String(b"options".to_vec()))
        .and_then(Value::as_array);
    Attached {
        install: crate::fixture::DefaultInstall {
            home: b"http://127.0.0.1:8081".to_vec(),
        },
        attachments,
        added: Vec::new(),
        options: options
            .unwrap_or_default()
            .iter()
            .map(|(name, value)| {
                let name = String::from_utf8(name.to_php_string()).unwrap();
                (name, value.to_php_string())
            })
            .collect(),
    }
}

impl Site for Attached {
    fn added_image_sizes(&self) -> Vec<hyscribe_model::image_sizes::AddedSize> {
        self.added.clone()
    }
    fn option(&self, name: &str) -> Option<Vec<u8>> {
        let stored = self.options.iter().find(|(n, _)| n == name);
        match name {
            "siteurl" => Some(b"http://127.0.0.1:8081".to_vec()),
            _ => stored
                .map(|(_, value)| value.clone())
                .or_else(|| self.install.option(name)),
        }
    }
    fn home_url(&self) -> Vec<u8> {
        self.install.home_url()
    }
    fn post(&self, id: u64) -> Option<hyscribe_model::Post> {
        let attached = self.attachments.iter().find(|(post, _)| post.id == id);
        attached
            .map(|(post, _)| post.clone())
            .or_else(|| self.install.post(id))
    }
    fn post_terms(&self, _: u64, _: &str) -> Vec<hyscribe_model::Term> {
        Vec::new()
    }
    fn query(&self, _: &hyscribe_model::PostQuery) -> Vec<hyscribe_model::Post> {
        Vec::new()
    }
    /// The first value `get_post_meta( $id )` gave, as stored.
    fn post_meta(&self, post_id: u64, key: &str) -> Option<Vec<u8>> {
        let (_, meta) = self
            .attachments
            .iter()
            .find(|(post, _)| post.id == post_id)?;
        let values = meta.get_str(key)?;
        Some(values.get(&hyscribe_phpser::Key::Int(0))?.to_php_string())
    }
    fn wp_hash(&self, data: &[u8]) -> Option<String> {
        Some(hyscribe_phpser::hash_hmac_md5(data, b"test-salt"))
    }
}

/// Every case of `reference/media-image-widget/golden.sh`. Where PHP throws
/// a `TypeError` (a URL's image with no width, in the loop, multiplied for
/// its priority), the image is rendered as outside the loop but in view.
#[test]
fn media_image_matches_php() {
    let golden = include_str!("../../tests/golden/media-image-widget.tsv");
    let lines: Vec<Vec<&str>> = golden.lines().map(|l| l.split('\t').collect()).collect();
    let theme = twentytwentyfive();
    let mut failures = Vec::new();
    let mut thrown = 0;
    for f in &lines {
        let state = hyscribe_phpser::json_decode(&unhex(f[2])).unwrap();
        let sizes = state.get_str("sizes").unwrap().as_array().unwrap();
        let sizes: Vec<Vec<u8>> = sizes.iter().map(|(_, size)| size.to_php_string()).collect();
        assert_eq!(
            sizes,
            super::media::IMAGE_SIZES.map(|size| size.as_bytes().to_vec())
        );
        assert!(!state.get_str("html5").unwrap().is_empty());
        let site = attached(&state);
        let query = unhex(f[1]);
        let request = Request {
            singular: !query.is_empty(),
            queried_object_id: if query.is_empty() { 0 } else { 1 },
            ..Default::default()
        };
        let markup = unhex(f[0]);
        let mut php = unhex(f[3]);
        if php == b"TypeError" {
            thrown += 1;
            let outside = lines
                .iter()
                .find(|other| other[0] == f[0] && other[1].is_empty())
                .unwrap();
            php = String::from_utf8(unhex(outside[3]))
                .unwrap()
                .replace(" loading=\"lazy\"", "")
                .into_bytes();
        }
        let ours = Renderer::new(&theme, &site, &request).render(&markup);
        if ours != php {
            failures.push(format!(
                "{} {}\n  php:  {:?}\n  ours: {:?}",
                String::from_utf8_lossy(&markup),
                f[1],
                String::from_utf8_lossy(&php),
                String::from_utf8_lossy(&ours)
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "{} differ:\n{}",
        failures.len(),
        failures[..failures.len().min(3)].join("\n")
    );
    assert_eq!((lines.len(), thrown), (100, 6));
}

/// The default install with `reference/media-gallery-widget/golden.sh`'s
/// attachments, answering `gallery_shortcode()`'s query.
struct Galleried {
    attached: Attached,
    /// The `posts_per_page` option, when the case sets it.
    per_page: Option<Vec<u8>>,
}

impl Site for Galleried {
    fn option(&self, name: &str) -> Option<Vec<u8>> {
        match (name, &self.per_page) {
            ("posts_per_page", Some(per_page)) => Some(per_page.clone()),
            _ => self.attached.option(name),
        }
    }
    fn home_url(&self) -> Vec<u8> {
        self.attached.home_url()
    }
    fn post(&self, id: u64) -> Option<hyscribe_model::Post> {
        self.attached.post(id)
    }
    fn post_terms(&self, _: u64, _: &str) -> Vec<hyscribe_model::Term> {
        Vec::new()
    }
    fn post_meta(&self, post_id: u64, key: &str) -> Option<Vec<u8>> {
        self.attached.post_meta(post_id, key)
    }
    /// Attachments of the statuses and MIME type asked, among those
    /// included, in the orders the golden uses.
    fn query(&self, query: &hyscribe_model::PostQuery) -> Vec<hyscribe_model::Post> {
        use hyscribe_model::OrderBy;
        assert_eq!(query.post_types, ["attachment"]);
        assert_eq!(query.mime_types, ["image/%"]);
        // No `post__in` lists them all, up to the option's.
        let include = query.include.clone();
        let per_page = match self.per_page.as_deref() {
            None => 10,
            Some(b"-1") => u32::MAX,
            Some(b"0") => 1,
            Some(b"-3") => 3,
            Some(other) => panic!("no {other:?} posts_per_page in the golden"),
        };
        let limit = include.as_ref().map_or(per_page, |ids| ids.len() as u32);
        assert_eq!(query.limit, limit);
        let mut found: Vec<hyscribe_model::Post> = self
            .attached
            .attachments
            .iter()
            .map(|(post, _)| post.clone())
            .filter(|post| {
                include.as_ref().is_none_or(|ids| ids.contains(&post.id))
                    && query.statuses.iter().any(|s| s.status == post.status)
                    && post.mime_type.starts_with("image/")
            })
            .collect();
        let [(by, ascending)] = query.order[..] else {
            panic!("one order: {:?}", query.order)
        };
        match by {
            OrderBy::Included => {
                let include = include.unwrap();
                found.sort_by_key(|post| include.iter().position(|id| *id == post.id))
            }
            // The attachments share a date, which MariaDB breaks by ID.
            OrderBy::Id | OrderBy::Date => found.sort_by_key(|post| post.id),
            OrderBy::Title => found.sort_by(|a, b| a.title.cmp(&b.title)),
            OrderBy::Random => assert_eq!(found.len(), 1),
            other => panic!("no {other:?} order in the golden"),
        }
        if !ascending && by != OrderBy::Included {
            found.reverse();
        }
        found.truncate(limit as usize);
        found
    }
    fn wp_hash(&self, data: &[u8]) -> Option<String> {
        self.attached.wp_hash(data)
    }
}

/// Every case of `reference/media-gallery-widget/golden.sh`, in order, as
/// `gallery_shortcode()` numbers its galleries through the whole run.
#[test]
fn media_gallery_matches_php() {
    let golden = include_str!("../../tests/golden/media-gallery-widget.tsv");
    let theme = twentytwentyfive();
    let mut failures = Vec::new();
    let mut galleries = 0;
    for line in golden.lines() {
        let f: Vec<&str> = line.split('\t').collect();
        let state = hyscribe_phpser::json_decode(&unhex(f[2])).unwrap();
        let site = Galleried {
            attached: attached(&state),
            per_page: state
                .get_str("posts_per_page")
                .map(hyscribe_phpser::Value::to_php_string),
        };
        let query = unhex(f[1]);
        let request = Request {
            singular: !query.is_empty(),
            queried_object_id: if query.is_empty() { 0 } else { 1 },
            post: Some(state.get_str("post").unwrap().to_int() as u64),
            ..Default::default()
        };
        let (markup, php) = (unhex(f[0]), unhex(f[3]));
        let mut renderer = Renderer::new(&theme, &site, &request);
        renderer.gallery_instances = galleries;
        let ours = renderer.render(&markup);
        galleries = renderer.gallery_instances;
        if ours != php {
            failures.push(format!(
                "{} {}\n  php:  {:?}\n  ours: {:?}",
                String::from_utf8_lossy(&markup),
                f[1],
                String::from_utf8_lossy(&php),
                String::from_utf8_lossy(&ours)
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "{} differ:\n{}",
        failures.len(),
        failures[..failures.len().min(3)].join("\n")
    );
    assert_eq!((golden.lines().count(), galleries), (85, 73));
}

/// Every case of `reference/block-widget/golden.sh`: the class names its
/// first block gives, then the widgets in order, as `wp_unique_id()`
/// numbers through the whole run.
#[test]
fn block_widget_matches_php() {
    let golden = include_str!("../../tests/golden/block-widget.tsv");
    let theme = twentytwentyfive();
    let mut failures = Vec::new();
    let (mut classes, mut unique) = (0, 0);
    for line in golden.lines() {
        let f: Vec<&str> = line.split('\t').collect();
        if f[0] == "class" {
            let class = super::block_widget_class(&unhex(f[1]));
            assert_eq!(class.as_bytes(), unhex(f[2]), "{:?}", unhex(f[1]));
            classes += 1;
            continue;
        }
        let state = hyscribe_phpser::json_decode(&unhex(f[2])).unwrap();
        let site = attached(&state);
        let mode = unhex(f[1]);
        let request = Request {
            singular: !mode.is_empty(),
            queried_object_id: if mode.is_empty() { 0 } else { 1 },
            ..Default::default()
        };
        let (markup, php) = (unhex(f[0]), unhex(f[3]));
        let mut renderer = Renderer::new(&theme, &site, &request);
        renderer.unique_id = unique;
        let ours = if mode == b"content" {
            renderer.the_content(&hyscribe_model::Post {
                content: markup.clone(),
                ..hyscribe_model::Post::default()
            })
        } else {
            renderer.render(&markup)
        };
        unique = renderer.unique_id;
        if ours != php {
            failures.push(format!(
                "{} {}\n  php:  {:?}\n  ours: {:?}",
                String::from_utf8_lossy(&markup),
                f[1],
                String::from_utf8_lossy(&php),
                String::from_utf8_lossy(&ours)
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "{} differ:\n{}",
        failures.len(),
        failures[..failures.len().min(3)].join("\n")
    );
    assert_eq!((golden.lines().count(), classes, unique), (64, 19, 3));
}

/// Every case of `reference/text-widget/golden.sh`: `do_blocks()` outside
/// and in the loop, and `the_content` of a post and of an attachment, whose
/// own content `prepend_attachment()` adds to and the widget does not.
#[test]
fn text_widget_matches_php() {
    let golden = include_str!("../../tests/golden/text-widget.tsv");
    let theme = twentytwentyfive();
    let mut failures = Vec::new();
    for line in golden.lines() {
        let f: Vec<&str> = line.split('\t').collect();
        let state = hyscribe_phpser::json_decode(&unhex(f[2])).unwrap();
        let site = attached(&state);
        let photo = site.attachments[0].0.id;
        let mode = unhex(f[1]);
        let queried = match mode.as_slice() {
            b"" => 0,
            b"attachment" => photo,
            _ => 1,
        };
        let request = Request {
            singular: !mode.is_empty(),
            queried_object_id: queried,
            ..Default::default()
        };
        let (markup, php) = (unhex(f[0]), unhex(f[3]));
        let ours = match mode.as_slice() {
            b"content" | b"attachment" => {
                let post = hyscribe_model::Post {
                    content: markup.clone(),
                    ..site.post(queried).unwrap()
                };
                crate::rest::Rendering::new(&theme, &site, &request).the_content(&post)
            }
            _ => Renderer::new(&theme, &site, &request).render(&markup),
        };
        if ours != php {
            failures.push(format!(
                "{} {}\n  php:  {:?}\n  ours: {:?}",
                String::from_utf8_lossy(&markup),
                f[1],
                String::from_utf8_lossy(&php),
                String::from_utf8_lossy(&ours)
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "{} differ:\n{}",
        failures.len(),
        failures[..failures.len().min(3)].join("\n")
    );
    assert_eq!(golden.lines().count(), 28);
}

/// The core widgets in the order `wp_widgets_init()` registers them.
#[test]
fn core_widgets_are_registered_in_order() {
    let widgets: Vec<&str> = crate::core_widgets().collect();
    assert_eq!(widgets.len(), 18);
    assert_eq!(widgets.first(), Some(&"pages"));
    assert_eq!(widgets.last(), Some(&"block"));
}

/// `sidebars_widgets` is handed the stored widgets without `array_version`;
/// its answer is taken when it is an array.
#[test]
fn sidebars_widgets_are_filtered() {
    use hyscribe_phpser::{Key, Value};
    let stored = br#"a:2:{s:9:"sidebar-1";a:1:{i:0;s:7:"block-2";}s:13:"array_version";i:3;}"#;
    let site = Widgets {
        install: crate::fixture::DefaultInstall {
            home: b"http://127.0.0.1:8081".to_vec(),
        },
        options: vec![("sidebars_widgets".into(), stored.to_vec())],
    };
    let own = Value::Array(vec![(Key::Int(0), Value::Null)]);
    let answered = [("sidebars_widgets", own.clone())];
    let (widgets, fired) =
        hyscribe_testkit::hooks::recorded(&answered, || super::sidebars_widgets(&site));
    assert_eq!(Value::Array(widgets), own);
    let handed = fired[0].1.as_array().unwrap();
    assert_eq!(handed.len(), 1);
    assert_eq!(handed[0].0, Key::String(b"sidebar-1".to_vec()));
    let wrong = [("sidebars_widgets", Value::Int(1))];
    let (widgets, _) = hyscribe_testkit::hooks::recorded(&wrong, || super::sidebars_widgets(&site));
    assert_eq!(Value::Array(widgets), fired[0].1);
}

/// A size a theme added is one the media image widget names.
#[test]
fn media_image_names_an_added_size() {
    let golden = include_str!("../../tests/golden/media-image-widget.tsv");
    let state = golden.lines().next().unwrap().split('\t').nth(2).unwrap();
    let mut site = attached(&hyscribe_phpser::json_decode(&unhex(state)).unwrap());
    site.added.push(hyscribe_model::image_sizes::AddedSize {
        name: "wide".into(),
        width: 900,
        height: 0,
        crop: hyscribe_phpser::Value::Bool(false),
    });
    let serialized = br#"a:2:{s:13:"attachment_id";i:24;s:4:"size";s:4:"wide";}"#;
    let hash = hyscribe_phpser::hash_hmac_md5(serialized, b"test-salt");
    let markup = format!(
        r#"<!-- wp:legacy-widget {{"idBase":"media_image","instance":{{"encoded":"{}","hash":"{hash}"}}}} /-->"#,
        "YToyOntzOjEzOiJhdHRhY2htZW50X2lkIjtpOjI0O3M6NDoic2l6ZSI7czo0OiJ3aWRlIjt9"
    );
    let request = Request::default();
    let ours = Renderer::new(&twentytwentyfive(), &site, &request).render(markup.as_bytes());
    let ours = String::from_utf8_lossy(&ours);
    assert!(ours.contains("size-wide"), "{ours}");
}

/// The core widgets as `WP_Widget::_register()` registers them: each stored
/// instance numbered in digits, else instance 1; none where `get_settings()`
/// would store the settings, missing, false, invalid or in the old form.
#[test]
fn registered_widgets_are_php_s() {
    let stored = |archives: &'static [u8]| {
        move |name: &str| match name {
            "widget_archives" => Some(archives.to_vec()),
            _ => Some(b"a:0:{}".to_vec()),
        }
    };
    let ids = |widgets: Vec<crate::RegisteredWidget>| {
        let ids = widgets
            .iter()
            .map(|widget| String::from_utf8_lossy(&widget.id).into_owned());
        ids.collect::<Vec<_>>()
    };
    let numbered = b"a:3:{i:2;a:0:{}s:1:\"x\";a:0:{}s:12:\"_multiwidget\";i:1;}";
    let widgets = crate::registered_widgets(&stored(numbered)).unwrap();
    assert_eq!(ids(widgets)[..3], ["pages-1", "calendar-1", "archives-2"]);
    let scalar = crate::registered_widgets(&stored(b"s:1:\"x\";")).unwrap();
    assert_eq!(ids(scalar)[2], "archives-1");
    for refused in [&b"b:0;"[..], b"a:9:{}", b"a:1:{i:2;a:0:{}}"] {
        assert!(crate::registered_widgets(&stored(refused)).is_none());
    }
    assert!(crate::registered_widgets(&|_| None).is_none());
}

/// An extension whose `ext_widget` and replacement `search` print what
/// `$args` and the instance hold, and whose `ext_mute` prints nothing a
/// callback can answer.
struct Classes;

impl hyscribe_model::hooks::Dispatch for Classes {
    fn attached(&self, _: &str) -> bool {
        false
    }
    fn filter(
        &self,
        _: &str,
        value: hyscribe_phpser::Value,
        _: &[hyscribe_phpser::Value],
    ) -> hyscribe_phpser::Value {
        value
    }
    fn action(&self, _: &str, _: &[hyscribe_phpser::Value]) {}
    fn widget_type(&self, id_base: &str) -> Option<hyscribe_model::hooks::ExtWidget> {
        matches!(id_base, "ext_widget" | "ext_mute" | "search").then(|| {
            hyscribe_model::hooks::ExtWidget {
                id_base: id_base.into(),
                name: "Ext Widget".into(),
                class_name: "widget_ext".into(),
                description: String::new(),
            }
        })
    }
    fn widget_forms(&self) -> Vec<hyscribe_model::hooks::ExtWidget> {
        let own = ["ext_widget", "search"].map(|id_base| self.widget_type(id_base));
        own.into_iter().flatten().collect()
    }
    fn render_widget(&self, id_base: &str, args: [hyscribe_phpser::Value; 2]) -> Option<Vec<u8>> {
        let [wrappers, instance] = args;
        let field = |value: &hyscribe_phpser::Value, name: &str| {
            value
                .get(&hyscribe_phpser::Key::String(name.into()))
                .map(|v| v.to_php_string())
        };
        matches!(id_base, "ext_widget" | "search").then(|| {
            let mut out = field(&wrappers, "before_widget").unwrap_or_default();
            for name in ["widget_id", "widget_name", "before_title", "after_title"] {
                out.extend(field(&wrappers, name).unwrap_or_default());
                out.push(b'|');
            }
            out.extend(field(&instance, "title").unwrap_or_default());
            out.extend(field(&wrappers, "after_widget").unwrap_or_default());
            out
        })
    }
}

/// A widget class an extension registered with a form follows core's, one in
/// the place of a core class is listed once.
#[test]
fn registered_widgets_list_those_of_extensions() {
    let dispatch: std::sync::Arc<dyn hyscribe_model::hooks::Dispatch> =
        std::sync::Arc::new(Classes);
    let option = |name: &str| (name != "widget_ext_widget").then(|| b"a:0:{}".to_vec());
    let widgets = hyscribe_model::hooks::scoped(&dispatch, || crate::registered_widgets(&option));
    let bases: Vec<String> = widgets.unwrap().into_iter().map(|own| own.base).collect();
    let mut expected: Vec<&str> = crate::core_widgets().collect();
    expected.push("ext_widget");
    assert_eq!(bases, expected);
}

/// The search widget prints the HTML5 form where the theme takes it for
/// `search-form`, and not where it takes others alone.
#[test]
fn the_search_widget_follows_the_theme_s_html5_kinds() {
    use hyscribe_phpser::{Key, Value};
    let site = crate::fixture::DefaultInstall {
        home: b"http://127.0.0.1:8081".to_vec(),
    };
    let request = Request::default();
    let instance = Value::Array(Vec::new());
    let printed = |kind: &[u8]| {
        let mut theme = twentytwentyfive();
        let kinds = Value::Array(vec![(Key::Int(0), Value::String(kind.to_vec()))]);
        theme.registered = Value::Array(vec![(Key::String(b"html5".to_vec()), kinds)]);
        let mut renderer = Renderer::new(&theme, &site, &request);
        let args = crate::widgets::Args {
            before_widget: Vec::new(),
            after_widget: Vec::new(),
            before_title: Vec::new(),
            after_title: Vec::new(),
        };
        String::from_utf8(renderer.search_widget(&args, &instance)).unwrap()
    };
    assert!(printed(b"search-form").contains("type=\"search\""));
    assert!(printed(b"comment-form").contains("type=\"text\""));
}

/// A theme that supports `navigation-widgets` gets a widget's list in a
/// `nav` named by its title, else by the widget's own name.
#[test]
fn a_list_widget_is_a_navigation_where_the_theme_supports_it() {
    use hyscribe_phpser::{Key, Value};
    let site = crate::fixture::DefaultInstall {
        home: b"http://127.0.0.1:8081".to_vec(),
    };
    let request = Request::default();
    let text = |text: &str| Value::String(text.as_bytes().to_vec());
    let key = |name: &str| Key::String(name.as_bytes().to_vec());
    let printed = |kind: &str, widget: &str, title: &str| {
        let mut theme = twentytwentyfive();
        let kinds = Value::Array(vec![(Key::Int(0), text(kind))]);
        theme.registered = Value::Array(vec![(key("html5"), kinds)]);
        let mut renderer = Renderer::new(&theme, &site, &request);
        let widget = super::WIDGETS.iter().find(|w| w.id_base == widget).unwrap();
        let instance = Value::Array(vec![(key("title"), text(title))]);
        let args = crate::widgets::Args::default();
        let shown = renderer.widget(widget, b"2", &args, &instance).unwrap();
        String::from_utf8(shown).unwrap()
    };
    for (widget, name) in [
        ("archives", "Archives"),
        ("categories", "Categories"),
        ("pages", "Pages"),
        ("meta", "Meta"),
        ("recent-posts", "Recent Posts"),
        ("recent-comments", "Recent Comments"),
    ] {
        let list = printed("navigation-widgets", widget, "");
        assert!(
            list.contains(&format!("<nav aria-label=\"{name}\">")),
            "{list}"
        );
        assert_eq!(list.matches("</nav>").count(), 1, "{list}");
        let named = printed("navigation-widgets", widget, " Mine ");
        assert!(named.contains("<nav aria-label=\"Mine\">"), "{named}");
        let plain = printed("search-form", widget, "");
        assert!(!plain.contains("<nav"), "{plain}");
    }
}

/// `display_callback()` of a widget class an extension registered: its id
/// is `{id_base}-{number}`, its `before_widget` takes the id and the class,
/// and what is not registered, stored or printed is skipped.
#[test]
fn extension_widgets_print_in_a_sidebar() {
    use crate::widgets::{Args, Placed};
    let stored = br#"a:3:{i:2;a:1:{s:5:"title";s:3:"Hey";}i:3;b:0;s:12:"_multiwidget";i:1;}"#;
    let site = Widgets {
        install: crate::fixture::DefaultInstall {
            home: b"http://127.0.0.1:8081".to_vec(),
        },
        options: vec![
            ("widget_ext_widget".into(), stored.to_vec()),
            ("widget_ext_mute".into(), stored.to_vec()),
            ("widget_search".into(), stored.to_vec()),
        ],
    };
    let theme = twentytwentyfive();
    let request = Request::default();
    let args = |before: &[u8]| Args {
        before_widget: before.to_vec(),
        after_widget: b"</section>".to_vec(),
        before_title: b"<h2>".to_vec(),
        after_title: b"</h2>".to_vec(),
    };
    let wrapped = args(b"<section id=\"%1$s\" class=\"widget %2$s\">");
    let shown = |placed: Placed| match placed {
        Placed::Shown(printed) => String::from_utf8_lossy(&printed).into_owned(),
        Placed::Unregistered => "unregistered".into(),
        Placed::NotPorted => "not ported".into(),
    };
    let mut renderer = Renderer::new(&theme, &site, &request);
    // No extension is running: a widget of a plugin that is not active.
    assert_eq!(
        shown(renderer.sidebar_widget(b"ext_widget-2", &wrapped)),
        "unregistered"
    );
    // Core's own widget: an instance that is `false` prints nothing, and a
    // `before_widget` PHP's `sprintf()` refuses is not ported.
    assert_eq!(shown(renderer.sidebar_widget(b"search-3", &wrapped)), "");
    assert_eq!(
        shown(renderer.sidebar_widget(b"search-2", &args(b"%d"))),
        "not ported"
    );
    let dispatch: std::sync::Arc<dyn hyscribe_model::hooks::Dispatch> =
        std::sync::Arc::new(Classes);
    hyscribe_model::hooks::scoped(&dispatch, || {
        let mut renderer = Renderer::new(&theme, &site, &request);
        let mut run = |id: &[u8], args: &Args| shown(renderer.sidebar_widget(id, args));
        let expected = "<section id=\"ext_widget-2\" class=\"widget widget_ext\">\
            ext_widget-2|Ext Widget|<h2>|</h2>|Hey</section>";
        assert_eq!(run(b"ext_widget-2", &wrapped), expected);
        // A plugin registered after core replaces its widget of the base.
        let expected = "<section id=\"search-2\" class=\"widget widget_ext\">\
            search-2|Ext Widget|<h2>|</h2>|Hey</section>";
        assert_eq!(run(b"search-2", &wrapped), expected);
        // A stored instance that is `false` prints nothing.
        assert_eq!(run(b"ext_widget-3", &wrapped), "");
        // No stored instance, no class, no number, not a name.
        assert_eq!(run(b"ext_widget-9", &wrapped), "unregistered");
        assert_eq!(run(b"other-2", &wrapped), "unregistered");
        assert_eq!(run(b"ext_widget", &wrapped), "unregistered");
        assert_eq!(run(b"\xff-2", &wrapped), "unregistered");
        // A callback that prints no text is skipped.
        assert_eq!(run(b"ext_mute-2", &wrapped), "unregistered");
        // A `before_widget` PHP's `sprintf()` refuses.
        assert_eq!(run(b"ext_widget-2", &args(b"%d")), "not ported");
        // Registered once for each stored instance, or as number 1.
        assert_eq!(super::last_id(&site, "ext_widget"), b"ext_widget-3");
        assert_eq!(super::last_id(&site, "ext_new"), b"ext_new-1");
        // The class alone, through a positional argument.
        assert_eq!(
            run(b"ext_widget-2", &args(b"%2$s")),
            "widget_extext_widget-2|Ext Widget|<h2>|</h2>|Hey</section>"
        );
    });
}

/// A Legacy Widget block of a widget class an extension registered prints
/// it between the block's own wrappers, one that prints no text nothing.
#[test]
fn extension_widgets_print_in_a_legacy_widget_block() {
    let site = Widgets {
        install: crate::fixture::DefaultInstall {
            home: b"http://127.0.0.1:8081".to_vec(),
        },
        options: Vec::new(),
    };
    let theme = twentytwentyfive();
    let request = Request::default();
    let render = |base: &str| {
        let block = format!("<!-- wp:legacy-widget {{\"idBase\":\"{base}\"}} /-->");
        let printed = Renderer::new(&theme, &site, &request).render(block.as_bytes());
        String::from_utf8(printed).unwrap()
    };
    let dispatch: std::sync::Arc<dyn hyscribe_model::hooks::Dispatch> =
        std::sync::Arc::new(Classes);
    let running = |base: &str| hyscribe_model::hooks::scoped(&dispatch, || render(base));
    assert_eq!(
        running("ext_widget"),
        "<div class=\"widget widget_ext\">ext_widget-1|Ext Widget|\
            <h2 class=\"widgettitle\">|</h2>|</div>"
    );
    assert_eq!(running("ext_mute"), "");
    assert_eq!(render("ext_widget"), "");
}

/// The media widgets' fields and defaults are those of the schemas PHP
/// exports to the Widgets screen's scripts, in their order.
#[test]
fn media_schemas_are_php_s() {
    for (base, script) in [
        (
            "media_audio",
            include_str!("../../../hyscribe-admin/src/widgets/media-audio.js"),
        ),
        (
            "media_image",
            include_str!("../../../hyscribe-admin/src/widgets/media-image.js"),
        ),
        (
            "media_gallery",
            include_str!("../../../hyscribe-admin/src/widgets/media-gallery.js"),
        ),
        (
            "media_video",
            include_str!("../../../hyscribe-admin/src/widgets/media-video.js"),
        ),
    ] {
        let (_, schema) = script.split_once(".prototype.schema = ").unwrap();
        let (schema, _) = schema.split_once(';').unwrap();
        let schema = hyscribe_phpser::json_decode(schema.as_bytes()).unwrap();
        let fields = schema.as_array().unwrap().iter().map(|(name, field)| {
            // An array's default, `[]`, is the form's empty value.
            let default = field.get_str("default").unwrap();
            let default = match default {
                hyscribe_phpser::Value::Array(_) => Vec::new(),
                default => default.to_php_string(),
            };
            (name.to_php_string(), default)
        });
        let ours = super::media_schema(base).iter();
        let ours =
            ours.map(|(name, default)| (name.as_bytes().to_vec(), default.as_bytes().to_vec()));
        assert_eq!(
            ours.collect::<Vec<_>>(),
            fields.collect::<Vec<_>>(),
            "{base}"
        );
    }
}

/// The widgets' filters are handed the widget as its `id_base` and number,
/// and `widget_custom_html_content`'s answer is printed.
#[test]
fn the_widget_filters_are_handed_plain_data() {
    use crate::recorder::Recorder;
    use hyscribe_model::hooks::scoped;
    use hyscribe_phpser::{Key, Value};

    // A signed instance of the golden: `title` "Some \"HTML\"", `content` "<p>Hi <b>there</p>".
    let golden = include_str!("../../tests/golden/legacy-widget.tsv");
    let line = golden
        .lines()
        .map(|l| l.split('\t').collect::<Vec<_>>())
        .find(|f| {
            f[0] != "option"
                && unhex(f[2])
                    .starts_with(b"<!-- wp:legacy-widget {\"idBase\":\"custom_html\",\"instance\"")
        })
        .unwrap();
    let markup = String::from_utf8(unhex(line[2])).unwrap();
    let site = Widgets {
        install: crate::fixture::DefaultInstall {
            home: b"http://127.0.0.1:8081".to_vec(),
        },
        options: vec![("siteurl".to_string(), b"http://127.0.0.1:8081".to_vec())],
    };
    let theme = twentytwentyfive();
    let request = Request::default();
    let render = |markup: &str| {
        String::from_utf8(Renderer::new(&theme, &site, &request).render(markup.as_bytes())).unwrap()
    };
    let html = markup.as_str();
    let (extension, calls) = Recorder::answering(&["widget_custom_html_content"], "<!--m-->");
    let marked = scoped(&extension, || render(html));
    assert!(marked.contains("<!--m--></div>"), "{marked}");
    assert!(!render(html).contains("<!--m-->"));
    {
        let calls = calls.lock().unwrap();
        assert_eq!(calls.len(), 1);
        let key = |name: &str| Key::String(name.as_bytes().to_vec());
        let given = String::from_utf8_lossy(&calls[0].1[0].to_php_string()).into_owned();
        assert!(given.contains("there"), "{given:?} {marked}");
        assert!(calls[0].1[1].get(&key("content")).is_some());
        // The instance's own title, merged over the defaults, once each.
        let merged = calls[0].1[1].as_array().unwrap();
        assert_eq!(merged.len(), 2);
        assert_eq!(
            calls[0].1[1].get(&key("title")),
            Some(&Value::String(b"Some \"HTML\"".to_vec()))
        );
        assert_eq!(
            calls[0].1[2].get(&key("id_base")),
            Some(&Value::String(b"custom_html".to_vec()))
        );
        assert_eq!(calls[0].1[2].get(&key("number")), Some(&Value::Int(-1)));
    }
}

/// `widget_tag_cloud_args` is handed the arguments `wp_tag_cloud()` gets
/// and the instance; an answer's taxonomy, count and sizes are the cloud's.
#[test]
fn the_tag_cloud_widget_filter_is_handed_its_arguments() {
    use crate::recorder::Recorder;
    use hyscribe_model::hooks::scoped;
    use hyscribe_phpser::{Key, Value};

    let golden = include_str!("../../tests/golden/tag-cloud-widget.tsv");
    let line = golden
        .lines()
        .map(|l| l.split('\t').collect::<Vec<_>>())
        .find(|f| !unhex(f[2]).is_empty())
        .unwrap();
    let site = Tagged {
        site: crate::fixture::DefaultInstall {
            home: b"http://127.0.0.1:8081".to_vec(),
        },
        terms: golden_terms(&unhex(line[1])),
    };
    let theme = twentytwentyfive();
    let request = Request::default();
    let markup = unhex(line[0]);
    let (extension, calls) = Recorder::answering(&["widget_tag_cloud_args"], "");
    let html = scoped(&extension, || {
        Renderer::new(&theme, &site, &request).render(&markup)
    });
    assert_eq!(html, unhex(line[2]));
    let calls = calls.lock().unwrap();
    assert_eq!(calls.len(), 1);
    let key = |name: &str| Key::String(name.as_bytes().to_vec());
    assert_eq!(calls[0].1[0].get(&key("echo")), Some(&Value::Bool(false)));
    assert_eq!(
        calls[0].1[0].get(&key("taxonomy")),
        Some(&Value::String(b"post_tag".to_vec()))
    );
    assert!(calls[0].1[1].as_array().is_some());
}

use hyscribe_phpser::Value;

/// An extension that answers `widget_tag_cloud_args` with arguments of its own.
struct Sizing(Value);

impl hyscribe_model::hooks::Dispatch for Sizing {
    fn attached(&self, hook: &str) -> bool {
        hook == "widget_tag_cloud_args"
    }

    fn filter(&self, _: &str, _: Value, _: &[Value]) -> Value {
        self.0.clone()
    }

    fn action(&self, _: &str, _: &[Value]) {}
}

/// The sizes, the number and the count an answer of `widget_tag_cloud_args`
/// sets are the cloud's, and a taxonomy it names that is none leaves no cloud.
#[test]
fn the_tag_cloud_widget_takes_the_sizes_and_number_of_the_filters_answer() {
    use hyscribe_model::hooks::scoped;
    use hyscribe_phpser::Key;

    let golden = include_str!("../../tests/golden/tag-cloud-widget.tsv");
    let line = golden
        .lines()
        .map(|l| l.split('\t').collect::<Vec<_>>())
        .find(|f| !unhex(f[2]).is_empty())
        .unwrap();
    let site = Tagged {
        site: crate::fixture::DefaultInstall {
            home: b"http://127.0.0.1:8081".to_vec(),
        },
        terms: golden_terms(&unhex(line[1])),
    };
    let theme = twentytwentyfive();
    let request = Request::default();
    let markup = unhex(line[0]);
    let answered = |answer: Value| {
        let extension: std::sync::Arc<dyn hyscribe_model::hooks::Dispatch> =
            std::sync::Arc::new(Sizing(answer));
        let html = scoped(&extension, || {
            Renderer::new(&theme, &site, &request).render(&markup)
        });
        String::from_utf8(html).unwrap()
    };
    let render = |answer: Vec<(&str, Value)>| {
        let answer = answer.into_iter();
        let answer = answer.map(|(name, value)| (Key::String(name.as_bytes().to_vec()), value));
        answered(Value::Array(answer.collect()))
    };
    let text = |text: &str| Value::String(text.as_bytes().to_vec());
    let plain = render(vec![("taxonomy", text("post_tag"))]);
    let sized = render(vec![
        ("taxonomy", text("post_tag")),
        ("smallest", text("10")),
        ("largest", text("30")),
        ("number", Value::Int(1)),
        ("show_count", Value::Bool(true)),
    ]);
    assert_ne!(plain, sized);
    assert!(sized.contains("font-size: "), "{sized}");
    assert!(sized.matches("<a ").count() <= 1, "{sized}");
    let none = render(vec![("taxonomy", text("no_such_taxonomy"))]);
    assert!(!none.contains("tag-cloud-link"), "{none}");
    // The widget's own taxonomy stays where the answer names none or is none.
    assert_eq!(render(vec![]), plain);
    assert_eq!(answered(Value::Bool(false)), plain);
}

/// An instance as a legacy widget block signs it, of the widget `base`.
fn signed(base: &str, instance: &[u8]) -> String {
    let encoded = hyscribe_phpser::base64_encode(instance);
    let hash = hyscribe_phpser::hash_hmac_md5(instance, b"test-salt");
    format!(
        r#"<!-- wp:legacy-widget {{"idBase":"{base}","instance":{{"encoded":"{encoded}","hash":"{hash}"}}}} /-->"#
    )
}

/// `widget_custom_html_content` is handed what else an instance holds.
#[test]
fn the_html_widgets_filter_is_handed_the_whole_instance() {
    use hyscribe_phpser::Key;
    let site = Widgets {
        install: crate::fixture::DefaultInstall {
            home: b"http://127.0.0.1:8081".to_vec(),
        },
        options: Vec::new(),
    };
    let theme = twentytwentyfive();
    let request = Request::default();
    let markup = signed(
        "custom_html",
        br#"a:2:{s:7:"content";s:1:"x";s:4:"kept";i:1;}"#,
    );
    let answers = [("widget_custom_html_content", Value::String(b"y".to_vec()))];
    let (_, fired) = hyscribe_testkit::hooks::recorded(&answers, || {
        Renderer::new(&theme, &site, &request).render(markup.as_bytes())
    });
    let (.., given) = fired
        .iter()
        .find(|fired| fired.0 == "widget_custom_html_content")
        .unwrap();
    let key = |name: &str| Key::String(name.as_bytes().to_vec());
    let text = |text: &str| Value::String(text.as_bytes().to_vec());
    let whole = Value::Array(vec![
        (key("title"), text("")),
        (key("content"), text("x")),
        (key("kept"), Value::Int(1)),
    ]);
    assert_eq!(given[0], whole);
}

/// A core widget in markup `sprintf()` refuses keeps a sidebar from being
/// served, and one whose settings are `false` prints nothing.
#[test]
fn a_core_widget_needs_markup_and_settings() {
    use crate::widgets::{Args, Placed};
    let stored = b"a:3:{i:2;b:0;i:3;a:0:{}s:12:\"_multiwidget\";i:1;}";
    let site = Widgets {
        install: crate::fixture::DefaultInstall {
            home: b"http://127.0.0.1:8081".to_vec(),
        },
        options: vec![("widget_search".into(), stored.to_vec())],
    };
    let theme = twentytwentyfive();
    let request = Request::default();
    let mut renderer = Renderer::new(&theme, &site, &request);
    let mut placed = |id: &[u8], before: &[u8]| {
        let args = Args {
            before_widget: before.to_vec(),
            ..Args::default()
        };
        renderer.sidebar_widget(id, &args)
    };
    assert!(matches!(
        placed(b"search-3", b"<li %3$s>"),
        Placed::NotPorted
    ));
    assert!(matches!(placed(b"search-2", b"<li>"), Placed::Shown(shown) if shown.is_empty()));
    assert!(
        matches!(placed(b"search-3", b"<li>"), Placed::Shown(shown) if shown.starts_with(b"<li>"))
    );
}

/// The audio and video widgets print nothing where they stand alone and
/// keep a sidebar from being served.
#[test]
fn the_player_widgets_are_not_ported() {
    use crate::widgets::{Args, Placed};
    let stored = b"a:2:{i:2;a:1:{s:3:\"url\";s:1:\"a\";}s:12:\"_multiwidget\";i:1;}";
    let site = Widgets {
        install: crate::fixture::DefaultInstall {
            home: b"http://127.0.0.1:8081".to_vec(),
        },
        options: vec![
            ("widget_media_audio".into(), stored.to_vec()),
            ("widget_media_video".into(), stored.to_vec()),
        ],
    };
    let theme = twentytwentyfive();
    let request = Request::default();
    let mut renderer = Renderer::new(&theme, &site, &request);
    for base in ["media_audio", "media_video"] {
        let id = format!("{base}-2");
        let placed = renderer.sidebar_widget(id.as_bytes(), &Args::default());
        assert!(matches!(placed, Placed::NotPorted), "{base}");
        let markup = format!("<!-- wp:legacy-widget {{\"idBase\":\"{base}\"}} /-->");
        assert_eq!(renderer.render(markup.as_bytes()), b"", "{base}");
    }
}

/// `wp_meta` prints at the end of the Meta widget's list, in a sidebar and in
/// the legacy widget block alike.
#[test]
fn wp_meta_prints_in_the_meta_widget() {
    let site = Widgets {
        install: crate::fixture::DefaultInstall {
            home: b"http://127.0.0.1:8081".to_vec(),
        },
        options: vec![("siteurl".to_string(), b"http://127.0.0.1:8081".to_vec())],
    };
    let theme = twentytwentyfive();
    let request = Request::default();
    let block = br#"<!-- wp:legacy-widget {"idBase":"meta"} /-->"#;
    let shown = |prints: &[(&str, &str)]| {
        let run = || Renderer::new(&theme, &site, &request).render(block);
        let (html, fired) = hyscribe_testkit::hooks::recorded_printing(&[], prints, run);
        let times = fired.iter().filter(|(hook, ..)| hook == "wp_meta").count();
        (String::from_utf8(html).unwrap(), times)
    };
    let (plain, times) = shown(&[]);
    assert_eq!(times, 1);
    let (html, _) = shown(&[("wp_meta", "<li>Ext</li>")]);
    assert_eq!(html.replacen("<li>Ext</li>", "", 1), plain);
    assert!(
        html.contains("WordPress.org</a></li><li>Ext</li>\n\t\t</ul>"),
        "{html}"
    );
}

fn data(json: &str) -> Value {
    hyscribe_phpser::json_decode(json.as_bytes()).unwrap()
}

fn sample_widget(site: &dyn Site, base: &str, settings: &str) -> Option<String> {
    let theme = twentytwentyfive();
    let request = Request::default();
    let widget = super::WIDGETS.iter().find(|w| w.id_base == base).unwrap();
    let args = super::Args {
        before_widget: b"<div class=\"widget_block\">".to_vec(),
        after_widget: b"</div>".to_vec(),
        before_title: b"<h2>".to_vec(),
        after_title: b"</h2>".to_vec(),
    };
    let mut renderer = Renderer::new(&theme, site, &request);
    renderer
        .widget(widget, b"3", &args, &data(settings))
        .map(|html| String::from_utf8(html).unwrap())
}

struct WidgetPriorities;

impl hyscribe_model::hooks::Dispatch for WidgetPriorities {
    fn attached(&self, name: &str) -> bool {
        matches!(
            name,
            "widget_title" | "widget_text" | "widget_text_content" | "widget_block_content"
        )
    }

    fn action(&self, _: &str, _: &[Value]) {}

    fn filter(&self, _: &str, value: Value, _: &[Value]) -> Value {
        value
    }

    fn filtering(
        &self,
        hook: &str,
        value: Value,
        args: &[Value],
        core: &mut dyn FnMut(Option<i32>, Value) -> Value,
    ) -> Value {
        let text = |bytes: &[u8]| Value::String(bytes.to_vec());
        assert_eq!(args.len(), 2);
        assert_eq!(core(Some(7), value.clone()), value);
        let at_ten = core(Some(10), value);
        match hook {
            "widget_title" => {
                assert_eq!(args[1], text(b"text"));
                assert_eq!(args[0].get_str("filter"), Some(&text(b"content")));
                assert_eq!(at_ten, text(b"&lt;x&gt;"));
                core(None, text(b"<b>Title</b>"))
            }
            "widget_text" | "widget_text_content" => {
                assert_eq!(
                    args[0],
                    data(r#"{"title":"<x>","text":"[demo]","filter":true,"visual":true}"#)
                );
                assert_eq!(args[1], data(r#"{"id_base":"text","number":3}"#));
                assert_eq!(at_ten.to_php_string().trim_ascii(), b"[demo]");
                let done = core(Some(11), at_ten);
                let expected = if hook == "widget_text" {
                    "[demo]"
                } else {
                    "expanded"
                };
                assert_eq!(done.to_php_string().trim_ascii(), expected.as_bytes());
                core(None, done)
            }
            _ => {
                assert_eq!(args[1], data(r#"{"id_base":"block","number":3}"#));
                assert_eq!(at_ten, text(b"<p class=\"wp-block-paragraph\">x</p>"));
                core(None, text(b"[demo]"))
            }
        }
    }

    fn shortcode_tags(&self) -> Vec<String> {
        vec!["demo".into()]
    }

    fn shortcode(&self, _: &str, _: Value, _: Value) -> Option<Value> {
        Some(Value::String(b"expanded".to_vec()))
    }
}

#[test]
fn text_and_block_callbacks_run_among_core_filters() {
    let site = crate::fixture::DefaultInstall {
        home: b"http://wp.test".to_vec(),
    };
    let dispatch: std::sync::Arc<dyn hyscribe_model::hooks::Dispatch> =
        std::sync::Arc::new(WidgetPriorities);
    hyscribe_model::hooks::scoped(&dispatch, || {
        let text = sample_widget(
            &site,
            "text",
            r#"{"title":"<x>","text":"[demo]","filter":"content"}"#,
        )
        .unwrap();
        assert!(text.contains("<h2><b>Title</b></h2>"), "{text}");
        assert!(text.contains("expanded") && !text.contains("<p>"), "{text}");
        let block = sample_widget(
            &site,
            "block",
            r#"{"content":"<!-- wp:paragraph --><p>x</p><!-- /wp:paragraph -->"}"#,
        )
        .unwrap();
        assert_eq!(
            block,
            r#"<div class="widget_block widget_text">expanded</div>"#
        );
    });
    for filter in [true, false] {
        let settings = format!(r#"{{"text":"[gallery]","filter":{filter}}}"#);
        let shown = sample_widget(&site, "text", &settings).unwrap();
        assert!(
            !shown.contains("[gallery]") && !shown.contains("<p>"),
            "{shown}"
        );
    }
}

#[test]
fn custom_html_simulates_text_and_block_defaults_cross_the_hooks() {
    use hyscribe_testkit::hooks::recorded;
    let site = crate::fixture::DefaultInstall {
        home: b"http://wp.test".to_vec(),
    };
    let answers = [("widget_text", Value::String(b"changed".to_vec()))];
    let (html, fired) = recorded(&answers, || {
        sample_widget(&site, "custom_html", r#"{"content":"old","extra":1}"#)
    });
    assert!(html.unwrap().contains("changed"));
    let calls: Vec<_> = fired
        .iter()
        .filter(|(hook, ..)| hook.starts_with("widget_"))
        .collect();
    assert_eq!(calls.len(), 3);
    assert_eq!(
        calls[0].2,
        vec![
            data(r#"{"title":"","content":"old","extra":1}"#),
            data(r#""custom_html""#)
        ]
    );
    assert_eq!(
        calls[1].2,
        vec![
            data(r#"{"title":"","extra":1,"text":"old","filter":false,"visual":false}"#),
            data(r#"{"id_base":"custom_html","number":3}"#)
        ]
    );
    assert_eq!(calls[2].1, answers[0].1);
    // A legacy text widget is handed its own settings.
    let (_, fired) = recorded(&[], || {
        sample_widget(&site, "text", r#"{"text":"old","filter":false}"#)
    });
    let handed = fired.iter().find(|call| call.0 == "widget_text").unwrap();
    assert_eq!(handed.2[0], data(r#"{"text":"old","filter":false}"#));
    // Without content, the simulated Text widget has empty text.
    let (_, fired) = recorded(&answers, || sample_widget(&site, "custom_html", "{}"));
    let simulated = fired
        .iter()
        .filter(|(hook, ..)| hook == "widget_text")
        .map(|call| call.2[0].get_str("text").cloned())
        .collect::<Vec<_>>();
    assert_eq!(simulated, [Some(Value::String(Vec::new()))]);
    let (html, fired) = recorded(&[], || sample_widget(&site, "block", "{}"));
    assert_eq!(html.unwrap(), r#"<div class="widget_block"></div>"#);
    let (named, renamed) = recorded(
        &[("widget_block_dynamic_classname", data(r#""a\"b""#))],
        || sample_widget(&site, "block", r#"{"content":"<!-- wp:search /-->"}"#),
    );
    assert!(named.unwrap().starts_with(r#"<div class="a&quot;b">"#));
    let class = renamed
        .iter()
        .find(|f| f.0 == "widget_block_dynamic_classname")
        .unwrap();
    assert_eq!(class.1, super::text_value("widget_block widget_search"));
    assert_eq!(class.2, [super::text_value("core/search")]);
    let block = fired
        .iter()
        .find(|f| f.0 == "widget_block_content")
        .unwrap();
    assert_eq!(block.2[0], data(r#"{"content":""}"#));
}

#[test]
fn media_filters_get_typed_defaults_after_the_title_and_cannot_bypass_checks() {
    use hyscribe_testkit::hooks::recorded;
    let site = attached(&data(
        r#"{"attachments":[[20,"image/jpeg","","http://wp.test/photo.jpg",{}]]}"#,
    ));
    let image = r#"{"url":"http://wp.test/old","title":"First","extra":1}"#;
    let answer = data(r#"{"url":"http://wp.test/new","title":"Last","alt":"a\"b"}"#);
    let (html, calls) = recorded(&[("widget_media_image_instance", answer)], || {
        sample_widget(&site, "media_image", image)
    });
    let html = html.unwrap();
    assert!(
        html.contains("<h2>First</h2><img")
            && html.contains("http://wp.test/new")
            && html.contains("a&quot;b"),
        "{html}"
    );
    let widgets: Vec<_> = calls
        .iter()
        .filter(|f| f.0.starts_with("widget_"))
        .collect();
    assert_eq!(widgets[0].0, "widget_title");
    assert_eq!(widgets[0].2[1], data(r#""media_image""#));
    assert_eq!(widgets[1].0, "widget_media_image_instance");
    assert_eq!(widgets[1].1, widgets[0].2[0]);
    assert_eq!(
        widgets[1].1,
        data(
            r#"{"size":"medium","width":0,"height":0,"caption":"","alt":"","link_type":"custom","link_url":"","image_classes":"","link_classes":"","link_rel":"","link_target_blank":false,"image_title":"","attachment_id":0,"url":"http://wp.test/old","title":"First","extra":1}"#
        )
    );
    assert_eq!(
        widgets[1].2[0].get_str("widget_id"),
        Some(&data(r#""media_image-3""#))
    );
    assert_eq!(
        widgets[1].2[1],
        data(r#"{"id_base":"media_image","number":3}"#)
    );
    let (html, _) = recorded(
        &[(
            "widget_media_image_instance",
            data(r#"{"attachment_id":1}"#),
        )],
        || sample_widget(&site, "media_image", image),
    );
    assert!(!html.unwrap().contains("<img"));
    let gallery = r#"{"ids":[20],"title":"Photos"}"#;
    for ids in ["[1]", "[]", r#"", ""#] {
        let answer = data(&format!(r#"{{"ids":{ids}}}"#));
        let (html, calls) = recorded(&[("widget_media_gallery_instance", answer)], || {
            sample_widget(&site, "media_gallery", gallery)
        });
        assert!(html.unwrap().ends_with("<h2>Photos</h2></div>"));
        let call = calls
            .iter()
            .find(|f| f.0 == "widget_media_gallery_instance")
            .unwrap();
        assert_eq!(
            call.1,
            data(
                r#"{"title":"Photos","ids":[20],"columns":3,"size":"thumbnail","link_type":"post","orderby_random":false}"#
            )
        );
        assert_eq!(
            call.2[0].get_str("widget_name"),
            Some(&data(r#""Gallery""#))
        );
        assert_eq!(call.2[1], data(r#"{"id_base":"media_gallery","number":3}"#));
    }
    let (html, calls) = recorded(&[], || {
        sample_widget(&site, "media_gallery", r#"{"ids":[1]}"#)
    });
    assert_eq!(html.unwrap(), "");
    assert!(calls.iter().all(|call| !call.0.starts_with("widget_")));
    let markup = signed("media_image", &hyscribe_phpser::encode(&data(image)));
    let signed_site = Widgets {
        install: site.install,
        options: vec![],
    };
    let (_, calls) = recorded(&[], || {
        Renderer::new(&twentytwentyfive(), &signed_site, &Request::default())
            .render(markup.as_bytes())
    });
    let call = calls
        .iter()
        .find(|f| f.0 == "widget_media_image_instance")
        .unwrap();
    assert_eq!(call.2[0].as_array().unwrap().len(), 4);
    assert_eq!(call.2[1], data(r#"{"id_base":"media_image","number":-1}"#));
}

#[test]
fn list_filters_take_php_arguments_after_the_title() {
    use hyscribe_testkit::hooks::recorded;
    let site = crate::fixture::DefaultInstall {
        home: b"http://wp.test".to_vec(),
    };
    for (base, hook, expected) in [
        (
            "recent-posts",
            "widget_posts_args",
            r#"{"posts_per_page":2,"no_found_rows":true,"post_status":"publish","ignore_sticky_posts":true}"#,
        ),
        (
            "recent-comments",
            "widget_comments_args",
            r#"{"number":2,"status":"approve","post_status":"publish"}"#,
        ),
        (
            "pages",
            "widget_pages_args",
            r#"{"title_li":"","echo":0,"sort_column":"menu_order, post_title","exclude":"4"}"#,
        ),
        (
            "archives",
            "widget_archives_args",
            r#"{"type":"monthly","show_post_count":"1"}"#,
        ),
        (
            "archives",
            "widget_archives_dropdown_args",
            r#"{"type":"monthly","format":"option","show_post_count":"1"}"#,
        ),
        (
            "categories",
            "widget_categories_args",
            r#"{"orderby":"name","show_count":true,"hierarchical":false,"title_li":""}"#,
        ),
        (
            "categories",
            "widget_categories_dropdown_args",
            r#"{"orderby":"name","show_count":true,"hierarchical":false,"show_option_none":"Select Category","id":"cat"}"#,
        ),
    ] {
        let dropdown = hook.contains("dropdown");
        let instance = format!(r#"{{"number":-2,"count":1,"exclude":"4","dropdown":{dropdown}}}"#);
        let (html, calls) = recorded(&[], || sample_widget(&site, base, &instance));
        assert!(html.is_some(), "{hook}");
        let position = |name| calls.iter().position(|call| call.0 == name).unwrap();
        let title = position("widget_title");
        let query = position(hook);
        assert!(title < query);
        assert_eq!(calls[title].2, [data(&instance), super::text_value(base)]);
        assert_eq!(calls[query].1, data(expected), "{hook}");
        assert_eq!(calls[query].2, [data(&instance)]);
        if !dropdown && matches!(base, "archives" | "categories") {
            assert!(position("navigation_widgets_format") < query);
        }
    }
    let (html, calls) = recorded(
        &[("widget_meta_poweredby", super::text_value("<li>New</li>"))],
        || sample_widget(&site, "meta", "{}"),
    );
    let html = html.unwrap();
    assert!(html.contains("<li>New</li>") && !html.contains("WordPress.org"));
    let powered = calls
        .iter()
        .position(|call| call.0 == "widget_meta_poweredby")
        .unwrap();
    assert_eq!(calls[powered].2, [data("{}")]);
    assert_eq!(
        calls[powered].1,
        super::text_value(r#"<li><a href="https://wordpress.org/">WordPress.org</a></li>"#)
    );
    assert!(powered < calls.iter().position(|call| call.0 == "wp_meta").unwrap());
}

/// The default install with posts in two months.
struct TwoMonths(crate::fixture::DefaultInstall);

impl Site for TwoMonths {
    fn option(&self, name: &str) -> Option<Vec<u8>> {
        self.0.option(name)
    }
    fn home_url(&self) -> Vec<u8> {
        self.0.home_url()
    }
    fn post(&self, id: u64) -> Option<hyscribe_model::Post> {
        self.0.post(id)
    }
    fn post_terms(&self, post_id: u64, taxonomy: &str) -> Vec<hyscribe_model::Term> {
        self.0.post_terms(post_id, taxonomy)
    }
    fn post_meta(&self, post_id: u64, key: &str) -> Option<Vec<u8>> {
        self.0.post_meta(post_id, key)
    }
    fn query(&self, query: &hyscribe_model::PostQuery) -> Vec<hyscribe_model::Post> {
        self.0.query(query)
    }
    fn date_counts(&self, _: &str, _: hyscribe_model::Period) -> Vec<hyscribe_model::DateCount> {
        [(2026, 10), (2026, 9)]
            .into_iter()
            .map(|(year, month)| hyscribe_model::DateCount {
                year,
                month,
                day: 0,
                week: 0,
                posts: 1,
            })
            .collect()
    }
}

/// Links that would print more than may be printed leave the Archives
/// widget out, and the widget prints with what is short of it.
#[test]
fn an_archives_widget_whose_links_would_print_too_much_prints_nothing() {
    use hyscribe_testkit::hooks::recorded;
    let site = TwoMonths(crate::fixture::DefaultInstall {
        home: b"http://wp.test".to_vec(),
    });
    let answer = |before: usize| {
        let json = format!(r#"{{"before":"{}"}}"#, "x".repeat(before));
        recorded(&[("widget_archives_args", data(&json))], || {
            sample_widget(&site, "archives", "{}")
        })
        .0
    };
    assert_eq!(answer(5 << 20), None);
    let short = answer(1 << 20).unwrap();
    assert!(short.len() > 2 << 20);
}

#[test]
fn widget_queries_take_bounded_changes_and_refuse_other_lists() {
    use hyscribe_testkit::hooks::recorded;
    let install = || crate::fixture::DefaultInstall {
        home: b"http://wp.test".to_vec(),
    };
    let site = install();
    let answer = |site: &dyn Site, base: &str, hook: &str, json: &str| {
        let settings = if hook.contains("dropdown") {
            r#"{"dropdown":true}"#
        } else {
            "{}"
        };
        recorded(&[(hook, data(json))], || {
            sample_widget(site, base, settings)
        })
        .0
    };
    for (base, hook, json) in [
        (
            "recent-posts",
            "widget_posts_args",
            r#"{"posts_per_page":-1}"#,
        ),
        (
            "recent-posts",
            "widget_posts_args",
            r#"{"posts_per_page":101}"#,
        ),
        (
            "recent-posts",
            "widget_posts_args",
            r#"{"posts_per_page":"bad"}"#,
        ),
        (
            "recent-posts",
            "widget_posts_args",
            r#"{"posts_per_page":1,"nopaging":true}"#,
        ),
        (
            "recent-comments",
            "widget_comments_args",
            r#"{"number":1,"status":"hold"}"#,
        ),
        (
            "recent-comments",
            "widget_comments_args",
            r#"{"number":1,"post_status":"draft"}"#,
        ),
        (
            "recent-comments",
            "widget_comments_args",
            r#"{"number":1,"user_id":1}"#,
        ),
        ("recent-comments", "widget_comments_args", r#"{"number":0}"#),
        // An answer with no count leaves the widget's own.
        ("recent-posts", "widget_posts_args", "{}"),
        ("recent-comments", "widget_comments_args", "{}"),
        ("pages", "widget_pages_args", "5"),
        ("pages", "widget_pages_args", r#"{"post_status":"private"}"#),
        ("pages", "widget_pages_args", r#"{"number":101}"#),
        (
            "archives",
            "widget_archives_args",
            r#"{"post_type":"wp_template"}"#,
        ),
        ("archives", "widget_archives_args", r#"{"limit":101}"#),
        (
            "categories",
            "widget_categories_args",
            r#"{"taxonomy":"nav_menu"}"#,
        ),
        (
            "categories",
            "widget_categories_args",
            r#"{"orderby":"unknown"}"#,
        ),
        (
            "categories",
            "widget_categories_dropdown_args",
            r#"{"walker":"other"}"#,
        ),
    ] {
        // A refused answer leaves core's own arguments, so the widget still prints.
        let settings = if hook.contains("dropdown") {
            r#"{"dropdown":true}"#
        } else {
            "{}"
        };
        let core = sample_widget(&site, base, settings);
        assert!(core.is_some(), "{hook} {json}");
        assert_eq!(answer(&site, base, hook, json), core, "{hook} {json}");
    }
    let recent = Recent {
        install: install(),
        posts: (1..=2)
            .map(|id| hyscribe_model::Post {
                id,
                post_type: "post".into(),
                title: format!("Post {id}").into_bytes(),
                status: "publish".into(),
                ..Default::default()
            })
            .collect(),
    };
    let posts = |json| answer(&recent, "recent-posts", "widget_posts_args", json).unwrap();
    let one = posts(r#"{"posts_per_page":1}"#);
    assert!(one.contains("Post 1") && !one.contains("Post 2"), "{one}");
    assert_eq!(posts(r#"{"posts_per_page":1,"post_status":"draft"}"#), "");
    let counted = |number: u32, posts_per_page: u32| {
        recorded(
            &[(
                "widget_posts_args",
                data(&format!(r#"{{"posts_per_page":{posts_per_page}}}"#)),
            )],
            || {
                sample_widget(
                    &recent,
                    "recent-posts",
                    &format!(r#"{{"number":{number}}}"#),
                )
            },
        )
        .0
    };
    assert!(counted(150, 150).is_some());
    let core = |number: u32| {
        sample_widget(
            &recent,
            "recent-posts",
            &format!(r#"{{"number":{number}}}"#),
        )
    };
    assert_eq!(counted(150, 151), core(150));
    assert_eq!(counted(5, 101), core(5));
    let with_page = Recent {
        install: install(),
        posts: vec![hyscribe_model::Post {
            id: 3,
            post_type: "page".into(),
            title: b"About".to_vec(),
            name: b"about".to_vec(),
            status: "publish".into(),
            ..Default::default()
        }],
    };
    let pages = |json| answer(&with_page, "pages", "widget_pages_args", json).unwrap();
    let shown = pages(r#"{"title_li":"","echo":0}"#);
    assert!(
        shown.starts_with("<div") && shown.contains("About"),
        "{shown}"
    );
    let echoed = pages(r#"{"title_li":"","echo":1}"#);
    assert!(
        echoed.len() > shown.len() && echoed.ends_with(&shown),
        "{echoed}"
    );
    let silent = answer(&site, "archives", "widget_archives_args", r#"{"echo":0}"#);
    assert!(silent.is_some());
    for count in [100, 101] {
        let ids: Vec<String> = (1..=count).map(|id| id.to_string()).collect();
        let json = format!(r#"{{"include":"{}"}}"#, ids.join(","));
        let shown = answer(&site, "pages", "widget_pages_args", &json);
        assert!(shown.is_some(), "{count}");
    }
    for number in [100, 101] {
        let json = format!(r#"{{"number":{number}}}"#);
        let shown = answer(&site, "pages", "widget_pages_args", &json);
        assert!(shown.is_some(), "{number}");
    }
    let archives = |kind: &str| {
        let json = format!(
            r#"{{"type":"{kind}","limit":1,"order":"ASC","format":"option","show_post_count":1}}"#
        );
        answer(&site, "archives", "widget_archives_dropdown_args", &json).unwrap()
    };
    for (kind, label) in [
        ("yearly", "Year"),
        ("monthly", "Month"),
        ("weekly", "Week"),
        ("daily", "Day"),
        ("alpha", "Post"),
    ] {
        let html = archives(kind);
        assert!(html.contains(&format!("Select {label}")), "{html}");
    }
    let dropdown = answer(
        &site,
        "categories",
        "widget_categories_dropdown_args",
        r#"{"id":"new","name":"cats","show_option_none":"<Pick>","selected":1}"#,
    )
    .unwrap();
    assert!(
        dropdown.contains("name='cats' id='new'") && dropdown.contains("&lt;Pick&gt;"),
        "{dropdown}"
    );
    let args = data(r#"{"show_count":true,"hierarchical":true,"title_li":"","hide_empty":false}"#);
    let (_, calls) = recorded(&[("widget_categories_args", args.clone())], || {
        sample_widget(&site, "categories", "{}")
    });
    assert_eq!(
        calls
            .iter()
            .find(|call| call.0 == "wp_list_categories")
            .unwrap()
            .2,
        [args]
    );
}

/// A default install with two categories, one of them unused.
struct Termed(crate::fixture::DefaultInstall);

impl Site for Termed {
    fn option(&self, name: &str) -> Option<Vec<u8>> {
        self.0.option(name)
    }
    fn home_url(&self) -> Vec<u8> {
        self.0.home_url()
    }
    fn post(&self, _: u64) -> Option<hyscribe_model::Post> {
        None
    }
    fn post_terms(&self, _: u64, _: &str) -> Vec<hyscribe_model::Term> {
        Vec::new()
    }
    fn post_meta(&self, _: u64, _: &str) -> Option<Vec<u8>> {
        None
    }
    fn query(&self, _: &hyscribe_model::PostQuery) -> Vec<hyscribe_model::Post> {
        Vec::new()
    }
    fn taxonomy_terms(&self, _: &str) -> Vec<hyscribe_model::Term> {
        [(2, "Used", 2), (3, "Empty", 0)]
            .map(|(id, name, count)| hyscribe_model::Term {
                id,
                name: name.into(),
                slug: name.to_lowercase().into(),
                count,
                ..Default::default()
            })
            .into()
    }
}

/// A site with one menu, whose slug ends in a number past PHP's integers.
struct HugeMenu(crate::fixture::DefaultInstall);

impl Site for HugeMenu {
    fn option(&self, name: &str) -> Option<Vec<u8>> {
        self.0.option(name)
    }
    fn home_url(&self) -> Vec<u8> {
        self.0.home_url()
    }
    fn post(&self, _: u64) -> Option<hyscribe_model::Post> {
        None
    }
    fn post_terms(&self, _: u64, _: &str) -> Vec<hyscribe_model::Term> {
        Vec::new()
    }
    fn post_meta(&self, _: u64, _: &str) -> Option<Vec<u8>> {
        None
    }
    fn query(&self, _: &hyscribe_model::PostQuery) -> Vec<hyscribe_model::Post> {
        Vec::new()
    }
    fn taxonomy_terms(&self, _: &str) -> Vec<hyscribe_model::Term> {
        vec![hyscribe_model::Term {
            id: 2,
            name: b"Huge".to_vec(),
            slug: b"m-99999999999999999999".to_vec(),
            ..Default::default()
        }]
    }
}

/// A menu `wp_nav_menu()` does not port, after another with its ID, is not
/// printed, as the same widget twice would make its ID count past the
/// integers.
#[test]
fn a_menu_widget_whose_menu_is_not_ported_is_not_printed() {
    let site = HugeMenu(crate::fixture::DefaultInstall {
        home: b"http://wp.test".to_vec(),
    });
    let theme = twentytwentyfive();
    let request = Request::default();
    let widget = super::WIDGETS
        .iter()
        .find(|w| w.id_base == "nav_menu")
        .unwrap();
    let args = super::Args {
        before_widget: b"<div>".to_vec(),
        after_widget: b"</div>".to_vec(),
        before_title: b"<h2>".to_vec(),
        after_title: b"</h2>".to_vec(),
    };
    let mut renderer = Renderer::new(&theme, &site, &request);
    let instance = data(r#"{"nav_menu":2}"#);
    let mut show = || renderer.widget(widget, b"3", &args, &instance);
    assert!(show().is_some());
    assert_eq!(show(), None);
}

#[test]
fn category_arguments_of_an_extension_choose_the_flags() {
    use hyscribe_testkit::hooks::recorded;
    let site = Termed(crate::fixture::DefaultInstall {
        home: b"http://wp.test".to_vec(),
    });
    let (plain, _) = recorded(&[], || sample_widget(&site, "categories", "{}"));
    let plain = plain.unwrap();
    assert!(plain.contains("Used") && !plain.contains("Empty") && !plain.contains("(2)"));
    let answer = data(r#"{"show_count":true,"hide_empty":false,"title_li":""}"#);
    let (html, _) = recorded(&[("widget_categories_args", answer)], || {
        sample_widget(&site, "categories", "{}")
    });
    let html = html.unwrap();
    assert!(html.contains("Empty") && html.contains("(2)"), "{html}");
    // An answer that is not served leaves core's arguments, counts and all.
    for (json, counted) in [
        (
            r#"{"show_count":true,"orderby":"name","taxonomy":"category"}"#,
            true,
        ),
        (r#"{"show_count":true,"walker":"x"}"#, false),
        (r#"{"show_count":true,"orderby":"count"}"#, false),
        (r#"{"show_count":true,"taxonomy":"nav_menu"}"#, false),
        (r#"{"show_count":true,"title_li":"x"}"#, false),
    ] {
        let (html, _) = recorded(&[("widget_categories_args", data(json))], || {
            sample_widget(&site, "categories", "{}")
        });
        assert_eq!(html.unwrap().contains("(2)"), counted, "{json}");
    }
}

#[test]
fn calendar_and_menu_widgets_are_served_with_their_titles() {
    use hyscribe_testkit::hooks::recorded;
    let site = crate::fixture::DefaultInstall {
        home: b"http://wp.test".to_vec(),
    };
    let (html, calls) = recorded(&[], || sample_widget(&site, "calendar", "{}"));
    assert!(html.unwrap().contains("calendar_wrap"));
    let title = calls.iter().find(|call| call.0 == "widget_title").unwrap();
    assert_eq!(title.2, [data("{}"), super::text_value("calendar")]);
    // A menu that is gone prints nothing, not even the title.
    assert_eq!(sample_widget(&site, "nav_menu", "{}").as_deref(), Some(""));
    let site = Termed(site);
    let menu = sample_widget(&site, "nav_menu", r#"{"nav_menu":2,"title":"Menus"}"#).unwrap();
    assert_eq!(menu, r#"<div class="widget_block"><h2>Menus</h2></div>"#);
}

#[test]
fn a_text_widget_on_an_archive_lists_no_unattached_gallery() {
    use hyscribe_testkit::hooks::recorded;
    let site = Galleried {
        attached: attached(&data(
            r#"{"attachments":[[20,"image/jpeg","","http://wp.test/photo.jpg",{}]]}"#,
        )),
        per_page: None,
    };
    let shown = |text: &str| {
        let settings = format!(r#"{{"text":"{text}"}}"#);
        sample_widget(&site, "text", &settings).unwrap()
    };
    assert!(!shown("[gallery]").contains("<figure"));
    let html = sample_widget(&site, "custom_html", r#"{"content":"[gallery]"}"#).unwrap();
    assert!(!html.contains("<figure"), "{html}");
    let rows: Vec<String> = (1..=101)
        .map(|id| format!(r#"[{id},"image/jpeg","","http://wp.test/p{id}.jpg",{{}}]"#))
        .collect();
    let many = Galleried {
        attached: attached(&data(&format!(r#"{{"attachments":[{}]}}"#, rows.join(",")))),
        per_page: None,
    };
    let answered = |ids: &str| {
        let answer = data(&format!(r#"{{"ids":{ids},"orderby":"post__in"}}"#));
        recorded(&[("widget_media_gallery_instance", answer)], || {
            sample_widget(&many, "media_gallery", r#"{"ids":[1]}"#).unwrap()
        })
        .0
    };
    let all: Vec<String> = (1..=101).map(|id| id.to_string()).collect();
    for refused in ["[]", "[500]", r#"", ""#, &format!("[{}]", all.join(","))] {
        assert!(!answered(refused).contains("<figure"), "{refused}");
    }
    assert!(answered("[2,3]").contains("<figure"));
    assert!(shown(r#"[gallery include=\"20\" orderby=\"post__in\"]"#).contains("<figure"));
}

/// Every case of `reference/widget-shortcodes/golden.sh`: shortcodes in the
/// Text and Block widgets, with the global post of PHP's main query and the
/// gallery count of its whole run.
#[test]
fn widget_shortcodes_match_php() {
    let golden = include_str!("../../tests/golden/widget-shortcodes.tsv");
    let theme = twentytwentyfive();
    let (mut failures, mut galleries) = (Vec::new(), 0);
    for line in golden.lines() {
        let f: Vec<&str> = line.split('\t').collect();
        let state = data(std::str::from_utf8(&unhex(f[2])).unwrap());
        let site = Galleried {
            attached: attached(&state),
            per_page: None,
        };
        let mode = unhex(f[1]);
        let request = Request {
            singular: !mode.is_empty(),
            queried_object_id: u64::from(!mode.is_empty()),
            ..Default::default()
        };
        let (markup, php) = (unhex(f[0]), unhex(f[3]));
        let mut renderer = Renderer::new(&theme, &site, &request);
        renderer.context.post_id = Some(1);
        renderer.context.loading.in_the_loop = !mode.is_empty();
        renderer.gallery_instances = galleries;
        let ours = renderer.render(&markup);
        galleries = renderer.gallery_instances;
        if ours != php {
            failures.push(format!(
                "{} {}\n  php:  {:?}\n  ours: {:?}",
                String::from_utf8_lossy(&markup),
                f[1],
                String::from_utf8_lossy(&php),
                String::from_utf8_lossy(&ours)
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "{} differ:\n{}",
        failures.len(),
        failures[..failures.len().min(3)].join("\n")
    );
    assert_eq!(golden.lines().count(), 20);
}

#[test]
fn widget_embeds_without_a_post_stay_links() {
    let site = crate::fixture::DefaultInstall {
        home: b"http://wp.test".to_vec(),
    };
    let link = r#"<a href="http://example.test/v">http://example.test/v</a>"#;
    let visual = sample_widget(
        &site,
        "text",
        r#"{"text":"[embed]http://example.test/v[/embed]","filter":true,"visual":true}"#,
    )
    .unwrap();
    assert!(visual.contains(link), "{visual}");
    let block = sample_widget(
        &site,
        "block",
        r#"{"content":"<!-- wp:paragraph --><p>[embed]http://example.test/v[/embed]</p><!-- /wp:paragraph -->"}"#,
    )
    .unwrap();
    assert!(block.contains(link), "{block}");
}
