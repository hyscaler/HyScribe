// SPDX-License-Identifier: AGPL-3.0-or-later

use std::collections::HashMap;

use hyscribe_model::Term;
use hyscribe_phpser::{Key, json_decode};
use hyscribe_testkit::unhex;

use super::*;

/// Terms, thumbnail and sticky posts of one golden case.
struct Fixture {
    terms: HashMap<String, Vec<Term>>,
    thumbnail: Vec<u8>,
    sticky: Vec<u8>,
}

impl Site for Fixture {
    fn option(&self, name: &str) -> Option<Vec<u8>> {
        (name == "sticky_posts").then(|| self.sticky.clone())
    }

    fn home_url(&self) -> Vec<u8> {
        Vec::new()
    }

    fn post(&self, _: u64) -> Option<Post> {
        None
    }

    fn post_terms(&self, _: u64, taxonomy: &str) -> Vec<Term> {
        self.terms.get(taxonomy).cloned().unwrap_or_default()
    }

    fn post_meta(&self, _: u64, key: &str) -> Option<Vec<u8>> {
        (key == "_thumbnail_id").then(|| self.thumbnail.clone())
    }

    fn query(&self, _: &hyscribe_model::PostQuery) -> Vec<Post> {
        Vec::new()
    }
}

fn text(value: &Value, name: &str) -> String {
    String::from_utf8(value.get_str(name).unwrap().to_php_string()).unwrap()
}

/// The `class` cases of `reference/core-blocks/golden.sh`.
#[test]
fn post_classes_match_php() {
    let golden = include_str!("../../tests/golden/core-blocks.tsv");
    let mut count = 0;
    for line in golden.lines().filter(|line| line.starts_with("class\t")) {
        let mut fields = line.split('\t').skip(1).map(unhex);
        let mut field = || fields.next().unwrap();
        let (case, row, php) = (
            json_decode(&field()).unwrap(),
            json_decode(&field()).unwrap(),
            field(),
        );
        let terms = case
            .get_str("terms")
            .and_then(Value::as_array)
            .unwrap_or_default()
            .iter()
            .map(|(taxonomy, list)| {
                let Key::String(taxonomy) = taxonomy else {
                    panic!("{taxonomy:?}")
                };
                let list = list
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|(_, term)| Term {
                        id: term.get(&Key::Int(0)).unwrap().to_int() as u64,
                        slug: term.get(&Key::Int(1)).unwrap().to_php_string(),
                        ..Term::default()
                    })
                    .collect();
                (String::from_utf8(taxonomy.clone()).unwrap(), list)
            })
            .collect();
        let site = Fixture {
            terms,
            thumbnail: case.get_str("thumbnail").unwrap().to_php_string(),
            sticky: case.get_str("sticky").unwrap().to_php_string(),
        };
        let request = Request {
            home: case.get_str("home") == Some(&Value::Bool(true)),
            paged: if case.get_str("paged") == Some(&Value::Bool(true)) {
                2
            } else {
                0
            },
            ..Request::default()
        };
        let post = Post {
            id: row.get_str("ID").unwrap().to_int() as u64,
            status: text(&row, "post_status"),
            password: row.get_str("post_password").unwrap().to_php_string(),
            post_type: text(&row, "post_type"),
            ..Post::default()
        };
        let ours = post_class(&site, Some(&request), "wp-block-post", &post);
        assert_eq!(
            String::from_utf8_lossy(&ours),
            String::from_utf8_lossy(&php),
            "{case:?}"
        );
        count += 1;
    }
    assert!(count >= 64);
}

/// What a callback of `reference/post-class/golden.php` does to the classes.
struct PostClassFilter(&'static str);

impl hyscribe_model::hooks::Dispatch for PostClassFilter {
    fn attached(&self, hook: &str) -> bool {
        hook == "post_class" && self.0 != "none"
    }

    fn filter(&self, hook: &str, value: Value, args: &[Value]) -> Value {
        assert_eq!(hook, "post_class");
        let mut classes: Vec<Vec<u8>> = value
            .as_array()
            .unwrap()
            .iter()
            .map(|(_, class)| class.to_php_string())
            .collect();
        let given: Vec<Vec<u8>> = args[0]
            .as_array()
            .unwrap()
            .iter()
            .map(|(_, class)| class.to_php_string())
            .collect();
        let id = args[1].to_int();
        match self.0 {
            "add" => classes
                .extend(["product", "type-product", "instock"].map(|c| c.as_bytes().to_vec())),
            "remove" => classes.retain(|c| c != b"hentry" && c != b"status-publish"),
            "repeat" => classes
                .extend(["hentry", "post-1", "again", "again"].map(|c| c.as_bytes().to_vec())),
            "replace" => classes = vec![b"only".to_vec()],
            "raw" => classes.push(b"a\"b<c".to_vec()),
            "args" => {
                let given = given.join(&b'_');
                classes.push([b"args-", &given[..], format!("-{id}").as_bytes()].concat());
            }
            "first" => classes.insert(0, b"first".to_vec()),
            other => panic!("{other}"),
        }
        let list = classes
            .into_iter()
            .enumerate()
            .map(|(at, class)| (Key::Int(at as i64), Value::String(class)))
            .collect();
        Value::Array(list)
    }

    fn action(&self, _: &str, _: &[Value]) {}
}

/// `get_post_class()` under the `post_class` filter: its classes escaped
/// before the callbacks see them, the extra classes and the ID as their
/// arguments, repeats dropped after them, as PHP does
/// (`reference/post-class/golden.php`).
#[test]
fn post_class_filter_matches_php() {
    let golden = include_str!("../../tests/golden/post-class-filter.tsv");
    let mut count = 0;
    for line in golden.lines() {
        let fields: Vec<&str> = line.split('\t').collect();
        let &[name, id, class, php] = fields.as_slice() else {
            panic!("{line}");
        };
        let names = [
            "none", "add", "remove", "repeat", "replace", "raw", "args", "first",
        ];
        let name = names.into_iter().find(|known| *known == name).unwrap();
        let (id, class) = (id.parse::<u64>().unwrap(), unhex(class));
        let page = id == 2;
        let site = Fixture {
            terms: HashMap::from([(
                "category".to_string(),
                if page {
                    Vec::new()
                } else {
                    vec![Term {
                        id: 1,
                        slug: b"uncategorized".to_vec(),
                        ..Term::default()
                    }]
                },
            )]),
            thumbnail: Vec::new(),
            sticky: Vec::new(),
        };
        let post = Post {
            id,
            status: "publish".into(),
            post_type: if page { "page" } else { "post" }.into(),
            ..Post::default()
        };
        let dispatch: std::sync::Arc<dyn hyscribe_model::hooks::Dispatch> =
            std::sync::Arc::new(PostClassFilter(name));
        let class = String::from_utf8(class).unwrap();
        let ours = hyscribe_model::hooks::scoped(&dispatch, || {
            post_class(&site, Some(&Request::default()), &class, &post)
        });
        assert_eq!(
            String::from_utf8_lossy(&ours),
            String::from_utf8_lossy(&unhex(php)),
            "{line}"
        );
        count += 1;
    }
    assert_eq!(count, 32);
}

/// The admin's classes: no bare post type, and `status-sticky`.
#[test]
fn admin_post_classes() {
    let site = Fixture {
        terms: HashMap::from([(
            "category".to_string(),
            vec![Term {
                id: 1,
                slug: b"uncategorized".to_vec(),
                ..Term::default()
            }],
        )]),
        thumbnail: Vec::new(),
        sticky: b"a:1:{i:0;i:7;}".to_vec(),
    };
    let post = |id| Post {
        id,
        status: "publish".into(),
        post_type: "post".into(),
        ..Post::default()
    };
    let class = |id| String::from_utf8(post_class(&site, None, "iedit", &post(id))).unwrap();
    assert_eq!(
        class(7),
        "iedit post-7 type-post status-publish format-standard status-sticky hentry category-uncategorized"
    );
    assert_eq!(
        class(8),
        "iedit post-8 type-post status-publish format-standard hentry category-uncategorized"
    );
    let locked = Post {
        password: b"secret".to_vec(),
        ..post(8)
    };
    assert!(password_required_in_admin(&locked) && !password_required_in_admin(&post(8)));
}

/// The body classes of term archives in `terms.tsv` from
/// `reference/head/golden.sh`, over the terms of
/// `reference/default-install/terms.sql`.
#[test]
fn term_archive_body_classes_match_php() {
    let golden = include_str!("../../tests/golden/terms.tsv");
    let site = crate::fixture::DefaultInstall { home: Vec::new() };
    let term = |id, slug: &str| Term {
        id,
        slug: slug.into(),
        ..Term::default()
    };
    let cases = [
        (
            "/?tag=foo",
            Archive::Term(Taxonomy::Tag, Some(term(2, "foo"))),
        ),
        (
            "/?m=2026&tag=foo",
            Archive::Term(Taxonomy::Tag, Some(term(2, "foo"))),
        ),
        (
            "/?post_format=aside",
            Archive::Term(Taxonomy::Format, Some(term(3, "post-format-aside"))),
        ),
        (
            "/?post_format=,post-format-aside",
            Archive::Term(Taxonomy::Format, None),
        ),
        (
            "/?s=hello&taxonomy=foo&term=x",
            Archive::Term(Taxonomy::Format, None),
        ),
        (
            "/?post_format=aside&page=2",
            Archive::Term(Taxonomy::Format, Some(term(3, "post-format-aside"))),
        ),
        (
            "/?tag=foo&page=2",
            Archive::Term(Taxonomy::Tag, Some(term(2, "foo"))),
        ),
    ];
    for (path, archive) in cases {
        let line = golden
            .lines()
            .find(|line| {
                line.starts_with(&format!("{}\t", hyscribe_phpser::bin2hex(path.as_bytes())))
            })
            .unwrap();
        let page = String::from_utf8(unhex(line.rsplit('\t').next().unwrap())).unwrap();
        let php = page
            .split("<body class=\"")
            .nth(1)
            .unwrap()
            .split('"')
            .next()
            .unwrap();
        let request = Request {
            archive: Some(archive),
            date: path.contains("m=2026"),
            search: path.contains("s=hello").then(|| b"hello".to_vec()),
            page: if path.ends_with("&page=2") { 2 } else { 0 },
            ..Request::default()
        };
        let ours = body_class(&site, &request, ("twentytwentyfive", "twentytwentyfive"));
        assert_eq!(String::from_utf8_lossy(&ours), php, "{path}");
    }
}

/// A page with a published child page is a parent, as on the Theme Test
/// Data's page hierarchy (`reference/pages/golden.sh ttd`).
#[test]
fn pages_with_published_children_are_parents() {
    struct Pages(Vec<Post>);
    impl Site for Pages {
        fn option(&self, _: &str) -> Option<Vec<u8>> {
            None
        }
        fn home_url(&self) -> Vec<u8> {
            Vec::new()
        }
        fn post(&self, _: u64) -> Option<Post> {
            None
        }
        fn post_terms(&self, _: u64, _: &str) -> Vec<Term> {
            Vec::new()
        }
        fn post_meta(&self, _: u64, _: &str) -> Option<Vec<u8>> {
            None
        }
        fn query(&self, query: &PostQuery) -> Vec<Post> {
            crate::fixture::select(self.0.clone(), query, &|_, _| Vec::new())
        }
    }
    let page = |id, parent, status: &str| Post {
        id,
        parent,
        post_type: "page".into(),
        status: status.into(),
        ..Post::default()
    };
    let site = Pages(vec![
        page(1, 0, "publish"),
        page(2, 1, "publish"),
        page(3, 2, "draft"),
    ]);
    let class = |page: &Post| {
        let request = Request {
            posts: vec![page.clone()],
            singular: true,
            ..Request::default()
        };
        String::from_utf8(body_class(&site, &request, ("t", "t"))).unwrap()
    };
    assert!(class(&site.0[0]).contains(" page-id-1 page-parent "));
    assert!(class(&site.0[1]).contains(" page-id-2 page-child parent-pageid-1 "));
}

/// The `body` cases of `reference/core-blocks/golden.sh`.
#[test]
fn body_classes_match_php() {
    let golden = include_str!("../../tests/golden/core-blocks.tsv");
    let site = crate::fixture::DefaultInstall { home: Vec::new() };
    let mut count = 0;
    for line in golden.lines().filter(|line| line.starts_with("body\t")) {
        let mut fields = line.split('\t').skip(1).map(unhex);
        let request = String::from_utf8(fields.next().unwrap()).unwrap();
        let php = fields.next().unwrap();
        let ours = body_class(
            &site,
            &site.request(&request),
            ("twentytwentyfive", "twentytwentyfive"),
        );
        assert_eq!(
            String::from_utf8_lossy(&ours),
            String::from_utf8_lossy(&php),
            "{request}"
        );
        count += 1;
    }
    assert!(count >= 14);
}

/// `body_class` gets the escaped classes and no `$css_class`; what it
/// answers is made unique, then escaped again joined.
#[test]
fn body_classes_go_through_their_filter() {
    let site = crate::fixture::DefaultInstall { home: Vec::new() };
    let request = Request {
        not_found: true,
        ..Request::default()
    };
    let list = |all: &[&str]| {
        let all = all.iter().zip(0..);
        let all = all.map(|(s, n)| (Key::Int(n), Value::String(s.as_bytes().to_vec())));
        Value::Array(all.collect())
    };
    let answers = [("body_class", list(&["a\"b", "x", "x", "&amp;"]))];
    let (classes, fired) =
        hyscribe_testkit::hooks::recorded(&answers, || body_class(&site, &request, ("t", "t")));
    assert_eq!(String::from_utf8_lossy(&classes), "a&quot;b x &amp;");
    let given = list(&["error404", "wp-embed-responsive", "wp-theme-t"]);
    assert_eq!(fired, [("body_class".into(), given, vec![list(&[])])]);
}

/// An attachment asked for as one is `attachment`; one found by name is a
/// single post that is not, as the page of `/?attachment_id=611` and of
/// `/?name=...&post_type=attachment` have it in PHP.
#[test]
fn attachment_body_classes() {
    let site = crate::fixture::DefaultInstall { home: Vec::new() };
    let class = |mime: &str, attachment: bool| {
        let request = Request {
            posts: vec![Post {
                id: 611,
                post_type: "attachment".into(),
                mime_type: mime.into(),
                ..Post::default()
            }],
            singular: true,
            attachment,
            ..Request::default()
        };
        String::from_utf8(body_class(&site, &request, ("t", "t"))).unwrap()
    };
    assert_eq!(
        class("image/jpeg", true),
        "attachment wp-singular attachment-template-default single single-attachment \
         postid-611 attachmentid-611 attachment-jpeg wp-embed-responsive wp-theme-t"
    );
    assert_eq!(
        class("image/jpeg", false),
        "wp-singular attachment-template-default single single-attachment postid-611 \
         wp-embed-responsive wp-theme-t"
    );
    for (mime, suffix) in [
        ("audio/mpeg", "mpeg"),
        ("application/pdf", "pdf"),
        ("video/quicktime", "quicktime"),
        ("text/plain", "plain"),
        ("music/x", "x"),
        ("other/type", "other/type"),
        ("", ""),
    ] {
        assert!(
            class(mime, true).contains(&format!(" attachment-{suffix} wp-embed")),
            "{mime}"
        );
    }
}

/// The admin prefixes neither a protected nor a private post's title.
#[test]
fn admin_titles_have_no_prefix() {
    let post = Post {
        title: b" \"Quoted\" ".to_vec(),
        password: b"secret".to_vec(),
        status: "private".into(),
        ..Post::default()
    };
    assert_eq!(admin_title(&post), "&#8220;Quoted&#8221;".as_bytes());
    assert_eq!(
        the_title(&post),
        "Protected:  &#8220;Quoted&#8221;".as_bytes()
    );
}

/// An attachment with a thumbnail, as an audio file with its cover, has
/// `has-post-thumbnail` but on its own attachment page (`is_attachment(
/// $post )`).
#[test]
fn attachments_have_thumbnails_but_on_their_page() {
    let site = Fixture {
        terms: HashMap::new(),
        thumbnail: b"10".to_vec(),
        sticky: Vec::new(),
    };
    let post = Post {
        id: 9,
        status: "inherit".into(),
        post_type: "attachment".into(),
        ..Post::default()
    };
    let has = |request: Request| {
        let class = post_class(&site, Some(&request), "", &post);
        String::from_utf8(class)
            .unwrap()
            .contains("has-post-thumbnail")
    };
    let page = |queried_object_id| Request {
        attachment: true,
        queried_object_id,
        ..Request::default()
    };
    assert!(has(Request::default()));
    assert!(has(page(8)));
    assert!(!has(page(9)));
    assert!(has(Request {
        queried_object_id: 9,
        ..Request::default()
    }));
}

/// A post with a password is `post-password-required` until the visitor has
/// given it, then `post-password-protected`.
#[test]
fn a_password_given_changes_the_class() {
    let site = Fixture {
        terms: HashMap::new(),
        thumbnail: Vec::new(),
        sticky: Vec::new(),
    };
    let class = |password: &str, asking: bool| {
        let post = Post {
            id: 9,
            password: password.into(),
            ..Post::default()
        };
        String::from_utf8(post_class_asking(&site, None, "", &post, asking)).unwrap()
    };
    assert!(class("x", true).contains("post-password-required"));
    assert!(class("x", false).contains("post-password-protected"));
    assert!(!class("", false).contains("post-password"));
}

/// A paged post type archive is `post-type-paged-N`, and the class of its
/// kind, `post-type-archive`, is its own.
#[test]
fn a_paged_post_type_archive_has_its_class() {
    use crate::site::PostTypeObject;
    struct Bare;
    impl Site for Bare {
        fn option(&self, _: &str) -> Option<Vec<u8>> {
            None
        }
        fn home_url(&self) -> Vec<u8> {
            Vec::new()
        }
        fn post(&self, _: u64) -> Option<Post> {
            None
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
    }
    let request = Request {
        archive: Some(Archive::PostType(
            "ext_item".into(),
            PostTypeObject {
                label: "Items".into(),
                has_archive: b"items".to_vec(),
                hierarchical: false,
                public: true,
            },
        )),
        paged: 2,
        ..Request::default()
    };
    let class = String::from_utf8(body_class(&Bare, &request, ("t", "t"))).unwrap();
    assert!(class.contains(" paged-2 post-type-paged-2 "), "{class}");
}

/// A post of an extension's type has the classes of the core taxonomies its
/// own registration names, not those another type names, and of the public
/// taxonomies registered for it.
#[test]
fn a_type_s_own_taxonomies_give_its_classes() {
    struct Typed(Vec<crate::types::PostType>, Vec<crate::types::Taxonomy>);
    impl Site for Typed {
        fn option(&self, _: &str) -> Option<Vec<u8>> {
            None
        }
        fn home_url(&self) -> Vec<u8> {
            Vec::new()
        }
        fn post(&self, _: u64) -> Option<Post> {
            None
        }
        fn post_terms(&self, _: u64, taxonomy: &str) -> Vec<Term> {
            let news = Term {
                id: 7,
                slug: b"news".to_vec(),
                ..Term::default()
            };
            Vec::from_iter((taxonomy != "post_tag").then_some(news))
        }
        fn post_meta(&self, _: u64, _: &str) -> Option<Vec<u8>> {
            None
        }
        fn query(&self, _: &PostQuery) -> Vec<Post> {
            Vec::new()
        }
        fn post_types(&self) -> &[crate::types::PostType] {
            &self.0
        }
        fn taxonomies(&self) -> &[crate::types::Taxonomy] {
            &self.1
        }
    }
    let named = json_decode(br#"{"public":true,"taxonomies":["post_tag","category"]}"#).unwrap();
    let tagged = json_decode(br#"{"public":true,"taxonomies":["post_tag"]}"#).unwrap();
    let names = crate::types::names_taxonomy;
    assert!(names(&named, b"category") && !names(&named, b"post_format"));
    assert!(!names(&tagged, b"category"));
    let hidden = json_decode(br#"{"public":false}"#).unwrap();
    let linked = |name: &str, of: &str, args: &Value| {
        crate::types::Taxonomy::registered(name, &[of.to_string()], args)
    };
    let types = vec![
        crate::types::PostType::registered("ext_named", &named),
        crate::types::PostType::registered("ext_tagged", &tagged),
    ];
    let taxonomies = vec![
        linked("ext_genre", "ext_tagged", &named),
        linked("ext_hidden", "ext_tagged", &hidden),
    ];
    let site = Typed(types, taxonomies);
    let has = |post_type: &str, of: &str| {
        let post = Post {
            id: 9,
            post_type: post_type.into(),
            ..Post::default()
        };
        let class = post_class(&site, Some(&Request::default()), "", &post);
        String::from_utf8(class)
            .unwrap()
            .contains(&format!("{of}-news"))
    };
    assert!(has("ext_named", "category") && !has("ext_named", "ext_genre"));
    assert!(!has("ext_tagged", "category") && has("ext_tagged", "ext_genre"));
    assert!(!has("ext_tagged", "ext_hidden"));
}

/// A `post_class` callback of a REST request finds the post the classes are
/// of, as the controller sets it.
#[test]
fn a_rest_post_s_classes_know_the_global_post() {
    /// Answers the global post for the classes.
    struct Asks;
    impl hyscribe_model::hooks::Dispatch for Asks {
        fn attached(&self, hook: &str) -> bool {
            hook == "post_class"
        }

        fn filter(&self, _: &str, _: Value, _: &[Value]) -> Value {
            let global = crate::global::global().unwrap();
            let post = format!("{}-{}", global.post.unwrap(), global.in_the_loop);
            Value::Array(vec![(Key::Int(0), Value::String(post.into_bytes()))])
        }

        fn action(&self, _: &str, _: &[Value]) {}
    }
    let theme = crate::theme::twentytwentyfive();
    let site = crate::fixture::DefaultInstall {
        home: b"http://127.0.0.1:8081".to_vec(),
    };
    let request = Request::default();
    let rendering = crate::rest::Rendering::new(&theme, &site, &request);
    let post = site.post(1).unwrap();
    let asks: std::sync::Arc<dyn hyscribe_model::hooks::Dispatch> = std::sync::Arc::new(Asks);
    let class = hyscribe_model::hooks::scoped(&asks, || rendering.post_class(&post));
    assert_eq!(class, b"1-false");
}
