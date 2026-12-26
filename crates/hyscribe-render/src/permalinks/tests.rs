// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;
use crate::site::Site;

const HOME: &str = "http://127.0.0.1:8081";

fn post(id: u64, post_type: &str, status: &str, name: &str, date: &str) -> Post {
    Post {
        id,
        post_type: post_type.into(),
        status: status.into(),
        name: name.as_bytes().to_vec(),
        date: date.into(),
        ..Post::default()
    }
}

/// The posts of `links-golden.php`, with the parts their links need.
fn posts() -> Vec<(&'static str, Post, &'static str)> {
    let date = "2026-05-06 07:08:09";
    vec![
        (
            "post 1",
            post(1, "post", "publish", "hello-world", "2026-10-27 08:08:15"),
            "",
        ),
        (
            "page 2",
            post(2, "page", "publish", "sample-page", date),
            "sample-page",
        ),
        (
            "draft page 3",
            post(3, "page", "draft", "privacy-policy", date),
            "privacy-policy",
        ),
        (
            "future post",
            post(7, "post", "future", "later", "2027-01-02 03:04:05"),
            "",
        ),
        (
            "draft post",
            post(8, "post", "draft", "", "2026-01-02 03:04:05"),
            "",
        ),
        (
            "private post",
            post(9, "post", "private", "secret", "2026-12-31 23:59:58"),
            "",
        ),
        (
            "nameless published",
            post(10, "post", "publish", "", date),
            "",
        ),
        (
            "unicode post",
            post(11, "post", "publish", "%e2%82%ac-price", date),
            "",
        ),
        (
            "child page",
            post(12, "page", "publish", "child", date),
            "sample-page/child",
        ),
    ]
}

/// Every setup of `reference/rewrite/golden.sh`, through
/// `links-golden.php`.
#[test]
fn links_match_php() {
    let golden = include_str!("../../tests/golden/pretty-links.tsv");
    let mut lines = 0;
    for setup in golden.split("setup\t").skip(1) {
        let (head, expected) = setup.split_once('\n').unwrap();
        let fields: Vec<&str> = head.split('\t').collect();
        let links = Permalinks::new(fields[0], fields[1], fields[2]);
        let front_page = fields[3].parse().ok();
        let plain = |post: &Post| {
            String::from_utf8(crate::link::permalink(HOME.as_bytes(), front_page, post)).unwrap()
        };
        let parts = |page_uri: &str| PostParts {
            category: "uncategorized".into(),
            author: "admin".into(),
            page_uri: page_uri.into(),
        };
        let link = |post: &Post, page_uri, front| {
            links
                .post_link(HOME, front, post, &parts(page_uri))
                .unwrap_or_else(|| plain(post))
        };
        let all = posts();
        let by_name = |name: &str| all.iter().find(|(n, _, _)| *n == name).unwrap();
        let permalink = |name: &str| {
            let (_, post, uri) = by_name(name);
            link(post, uri, front_page)
        };
        let page_link = |name: &str| {
            let (_, post, uri) = by_name(name);
            link(post, uri, None)
        };
        let term = |taxonomy: &str, slug: &str| links.term_link(HOME, taxonomy, &[slug]).unwrap();
        let mut ours = String::new();
        for line in expected.lines() {
            let (call, _) = line.split_once('\t').unwrap();
            let words: Vec<&str> = call.split(' ').collect();
            let rest = call.split_once(' ').map_or("", |(_, rest)| rest);
            let feed = |at: usize| words.get(at).copied().unwrap_or("rss2");
            let value = match words[0] {
                "permalink" => permalink(rest),
                "post_comments_feed_link" if words[1] == "unattached" => {
                    let structure: &'static str = Box::leak(fields[0].to_string().into_boxed_str());
                    let site = crate::fixture::site(vec![("permalink_structure", structure)]);
                    let loose = post(13, "attachment", "inherit", "loose", "");
                    let link = post_comments_feed_link(&site, &loose, feed(3));
                    format!("{HOME}{}", String::from_utf8(link).unwrap())
                }
                "post_comments_feed_link" => {
                    let name = format!("{} {}", words[1], words[2]);
                    links.feed_under(&page_link(&name), feed(3))
                }
                "term_link" => match words[1] {
                    "category" => term("category", "uncategorized"),
                    "tag" if words.get(2) == Some(&"child") => term("post_tag", "a-child-tag"),
                    "tag" => term("post_tag", "a-tag"),
                    _ => term("post_format", "post-format-aside"),
                },
                "term_feed_link" => links.feed_under(&term("category", "uncategorized"), feed(3)),
                "year_link" => links.date_link(HOME, 2026, None).unwrap(),
                "month_link" => links.date_link(HOME, 2026, Some((3, None))).unwrap(),
                "day_link" => links.date_link(HOME, 2026, Some((3, Some(7)))).unwrap(),
                "feed_link" => links
                    .feed_link(
                        HOME,
                        words
                            .get(1)
                            .filter(|f| !f.is_empty())
                            .copied()
                            .unwrap_or("rss2"),
                    )
                    .unwrap(),
                "search_link" => links.search_link(HOME, rest.as_bytes()).unwrap(),
                "search_feed_link" => {
                    let (search, feed) = match rest.strip_suffix(" atom") {
                        Some(search) => (search, "atom"),
                        None => (rest, "rss2"),
                    };
                    links
                        .search_feed_link(HOME, search.as_bytes(), feed)
                        .unwrap()
                }
                "search_comments_feed_link" => {
                    let search = rest.strip_suffix(" atom").unwrap();
                    links
                        .search_comments_feed_link(HOME, search.as_bytes(), "atom")
                        .unwrap()
                }
                "author_posts_url" => links.author_link(HOME, "admin").unwrap(),
                "author_feed_link" => {
                    links.feed_under(&links.author_link(HOME, "admin").unwrap(), "rss2")
                }
                "post_embed_url" => {
                    links.under(&permalink(&format!("{} {}", words[1], words[2])), "embed")
                }
                "trackback_url" => links.under(&permalink("post 1"), "trackback"),
                "sitemap_url" => {
                    let subtype = words.get(2).copied().unwrap_or_default();
                    let page = words.get(3).map_or(1, |p| p.parse().unwrap());
                    links.sitemap_url(HOME, words[1], subtype, page).unwrap()
                }
                "rest_url" => links.rest_url(HOME, words[1]).unwrap(),
                "pagenum_link" => links
                    .pagenum_link(HOME, words[1].as_bytes(), words[2].parse().unwrap())
                    .unwrap(),
                other => panic!("{other}"),
            };
            ours.push_str(&format!("{call}\t{value}\n"));
            lines += 1;
        }
        assert_eq!(ours, expected, "{head}");
    }
    assert_eq!(lines, 1340);
}

/// Without pretty permalinks the comments feed of an attachment with no
/// parent is asked for by `attachment_id`, as the feed link of an unattached
/// image is in the Theme Test Data's pages.
#[test]
fn plain_comments_feed_link_of_an_attachment() {
    let site = crate::fixture::site(Vec::new());
    let mut attachment = post(13, "attachment", "inherit", "loose", "");
    let link = |post: &Post, feed| String::from_utf8(post_comments_feed_link(&site, post, feed));
    assert_eq!(
        link(&attachment, "rss2").unwrap(),
        "/?feed=rss2&attachment_id=13"
    );
    attachment.parent = 1;
    assert_eq!(link(&attachment, "rss2").unwrap(), "/?feed=rss2&p=13");
    let page = post(2, "page", "publish", "sample-page", "");
    assert_eq!(link(&page, "atom").unwrap(), "/?feed=atom&page_id=2");
    // Under pretty permalinks, the unattached attachment's feed address is
    // its own and another post's is its link's.
    let site = crate::fixture::site(vec![("permalink_structure", "/%postname%/")]);
    let link = |post: &Post, feed| String::from_utf8(post_comments_feed_link(&site, post, feed));
    attachment.parent = 0;
    assert_eq!(
        link(&attachment, "atom").unwrap(),
        "/feed/atom/?attachment_id=13"
    );
    let hello = post(1, "post", "publish", "hello-world", "2026-10-27 08:08:15");
    assert_eq!(link(&hello, "rss2").unwrap(), "/hello-world/feed/");
    // One under a page is asked for below its own link.
    let mut site = crate::fixture::site(vec![("permalink_structure", "/%postname%/")]);
    site.posts = vec![post(2, "page", "publish", "sample-page", "")];
    attachment.parent = 2;
    assert_eq!(
        String::from_utf8(post_comments_feed_link(&site, &attachment, "rss2")).unwrap(),
        "/sample-page/loose/feed/"
    );
}

#[test]
fn plain_permalinks_have_no_pretty_links() {
    let links = Permalinks::default();
    let parts = PostParts::default();
    let page = post(2, "page", "publish", "sample-page", "");
    assert_eq!(
        links.post_link(HOME, Some(2), &page, &parts).unwrap(),
        format!("{HOME}/")
    );
    assert!(links.post_link(HOME, None, &page, &parts).is_none());
    assert!(links.term_link(HOME, "category", &["a"]).is_none());
    assert!(links.date_link(HOME, 2026, None).is_none());
    assert!(links.feed_link(HOME, "rss2").is_none());
    assert!(links.search_feed_link(HOME, b"a", "rss2").is_none());
    assert!(links.author_link(HOME, "a").is_none());
    assert!(links.sitemap_url(HOME, "index", "", 1).is_none());
    assert!(links.rest_url(HOME, "/").is_none());
    assert!(links.pagenum_link(HOME, b"/", 2).is_none());
    // `index.php`'s '.' is any character.
    assert!(Permalinks::new("/indexXphp/%postname%/", "", "").index());
    assert!(!Permalinks::new("/abcde.php/%postname%/", "", "").index());
    assert_eq!(tokens("/%year"), Vec::<&str>::new());
    assert_eq!(tokens("%%y%/%a%"), ["%%y%", "%a%"]);
    // PCRE reads bytes, and its '.' is not a newline.
    assert_eq!(tokens("/%\u{e9}/%a%"), ["%\u{e9}/%"]);
    assert_eq!(tokens("%a\n%b%"), ["%b%"]);
    assert_eq!(tokens("%\n%a%"), ["%a%"]);
    assert_eq!(tokens("50%/%a%/"), ["%/%"]);
    assert_eq!(strip_paging("x/page/"), "x/page/");
    assert_eq!(strip_paging("x/page//"), "x/page//");
    // Attachments and types core does not register keep their plain link,
    // as do taxonomies other than core's; only formats lose their prefix.
    let pretty = Permalinks::new("/%postname%/", "", "");
    for post_type in ["attachment", "book"] {
        let post = post(4, post_type, "publish", "x", "");
        assert!(pretty.post_link(HOME, None, &post, &parts).is_none());
    }
    assert!(pretty.term_link(HOME, "genre", &["x"]).is_none());
    assert_eq!(
        pretty
            .term_link(HOME, "category", &["post-format-x"])
            .unwrap(),
        format!("{HOME}/category/post-format-x/")
    );
    assert_eq!(
        pretty.sitemap_url(HOME, "users", "", 0).unwrap(),
        format!("{HOME}/wp-sitemap-users-1.xml")
    );
    let links = Permalinks::new("/%postname%/", "", "");
    let home = "http://example.test/blog";
    assert_eq!(home_path(home), "/blog");
    assert_eq!(home_path("http://example.test"), "");
    assert_eq!(
        links.pagenum_link(home, b"/BLOG/page/3/?a=1", 2).unwrap(),
        "http://example.test/blog/page/2/?a=1"
    );
    assert_eq!(collapse_slashes("//a///b"), "/a/b");
}

/// A site with nested categories and pages, for the walks up their parents.
struct Nested {
    structure: &'static str,
    default_category: &'static str,
    categories: Vec<u64>,
    /// Reads of users and post terms, which only `%author%` and
    /// `%category%` need.
    reads: std::cell::Cell<u32>,
}

fn term(id: u64, slug: &str, parent: u64) -> Term {
    Term {
        id,
        slug: slug.as_bytes().to_vec(),
        parent,
        ..Term::default()
    }
}

impl Site for Nested {
    fn option(&self, name: &str) -> Option<Vec<u8>> {
        let value = match name {
            "permalink_structure" => self.structure,
            "default_category" => self.default_category,
            "show_on_front" => "page",
            "page_on_front" => "4",
            _ => return None,
        };
        Some(value.as_bytes().to_vec())
    }

    fn home_url(&self) -> Vec<u8> {
        HOME.as_bytes().to_vec()
    }

    fn post(&self, id: u64) -> Option<Post> {
        let page = |id, name: &str, parent| Post {
            parent,
            ..post(id, "page", "publish", name, "")
        };
        // A loop: "a" sits under "c".
        [
            page(4, "a", 7),
            page(5, "", 4),
            page(6, "b%C3%A9", 5),
            page(7, "c", 6),
        ]
        .into_iter()
        .find(|p| p.id == id)
    }

    fn post_terms(&self, _post_id: u64, _taxonomy: &str) -> Vec<Term> {
        self.reads.set(self.reads.get() + 1);
        self.categories
            .iter()
            .filter_map(|id| self.term(*id, "category"))
            .collect()
    }

    fn post_meta(&self, _post_id: u64, _key: &str) -> Option<Vec<u8>> {
        None
    }

    fn query(&self, _query: &hyscribe_model::PostQuery) -> Vec<Post> {
        Vec::new()
    }

    fn term(&self, id: u64, _taxonomy: &str) -> Option<Term> {
        // A loop: 8 is its own parent's parent.
        [
            term(1, "top", 0),
            term(2, "mid", 1),
            term(3, "leaf", 2),
            term(8, "x", 9),
            term(9, "y", 8),
        ]
        .into_iter()
        .find(|t| t.id == id)
    }

    fn user(&self, id: u64) -> Option<hyscribe_model::User> {
        self.reads.set(self.reads.get() + 1);
        (id == 1).then(|| hyscribe_model::User {
            nicename: b"jo".to_vec(),
            ..hyscribe_model::User::default()
        })
    }
}

#[test]
fn links_walk_up_their_parents() {
    let site = |categories: Vec<u64>, default_category| Nested {
        structure: "/%category%/%author%/%postname%/",
        default_category,
        categories,
        reads: Default::default(),
    };
    let mut entry = post(10, "post", "publish", "entry", "2026-01-02 03:04:05");
    entry.author = 1;
    let link = |site: &Nested, post: &Post| String::from_utf8(permalink(site, post)).unwrap();
    // The category with the lowest ID, with those above it.
    assert_eq!(
        link(&site(vec![9, 3], ""), &entry),
        format!("{HOME}/top/mid/leaf/jo/entry/")
    );
    // A loop in the parents ends the walk; no category takes the default.
    assert_eq!(
        link(&site(vec![8], ""), &entry),
        format!("{HOME}/y/x/jo/entry/")
    );
    // The default category goes by its own slug alone.
    assert_eq!(
        link(&site(vec![], "2"), &entry),
        format!("{HOME}/mid/jo/entry/")
    );
    // `home_url()` drops the empty category's leading slash.
    assert_eq!(
        link(&site(vec![], "99"), &entry),
        format!("{HOME}/jo/entry/")
    );
    entry.author = 2;
    assert_eq!(
        link(&site(vec![1], ""), &entry),
        format!("{HOME}/top//entry/")
    );
    assert_eq!(
        category_paths(&site(vec![3, 1], ""), 10),
        ["top/mid/leaf", "top"]
    );
    // Pages: names from the top, an empty one skipped, a loop ended.
    let nested = site(vec![], "");
    let page = nested.post(7).unwrap();
    assert_eq!(link(&nested, &page), format!("{HOME}/a/b%C3%A9/c/"));
    let leaf = term(3, "leaf", 2);
    assert_eq!(
        String::from_utf8(term_link(&nested, "category", &leaf)).unwrap(),
        format!("{HOME}/category/top/mid/leaf/")
    );
    // A flat taxonomy's link ignores a stored parent.
    let child = term(3, "child", 2);
    assert_eq!(
        String::from_utf8(term_link(&nested, "post_tag", &child)).unwrap(),
        format!("{HOME}/tag/child/")
    );
    // Plain permalinks for the post types and taxonomies pretty ones skip.
    let book = post(11, "book", "publish", "b", "");
    assert_eq!(link(&nested, &book), format!("{HOME}/?post_type=book&p=11"));
    assert_eq!(
        String::from_utf8(author_posts_url(&nested, 1)).unwrap(),
        format!("{HOME}/author/jo/")
    );
    assert_eq!(
        String::from_utf8(author_posts_url(&nested, -1)).unwrap(),
        format!("{HOME}/author/")
    );
}

/// `get_search_link()`: under `search/` with pretty permalinks, its
/// slashes kept, and in the query with plain ones.
#[test]
fn search_links_pretty_and_plain() {
    let site = |structure| Nested {
        structure,
        default_category: "",
        categories: Vec::new(),
        reads: Default::default(),
    };
    let link = |structure, search: &[u8]| {
        String::from_utf8(search_link(&site(structure), search)).unwrap()
    };
    assert_eq!(
        link("/%postname%/", b"a b/c"),
        format!("{HOME}/search/a+b/c/")
    );
    assert_eq!(link("", b"a b/c"), format!("{HOME}/?s=a+b%2Fc"));
}

#[test]
fn comment_pages_under_pretty_permalinks() {
    let site = Nested {
        structure: "/%postname%/",
        default_category: "",
        categories: Vec::new(),
        reads: Default::default(),
    };
    let theme = crate::theme::twentytwentyfive();
    let request = crate::site::Request {
        post: Some(7),
        ..crate::site::Request::default()
    };
    let context = crate::core_blocks::Context {
        theme: &theme,
        site: &site,
        request: &request,
        post_id: None,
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
    let entry = post(10, "post", "publish", "entry", "2026-01-02 03:04:05");
    assert_eq!(
        String::from_utf8(permalink(&site, &entry)).unwrap(),
        format!("{HOME}/entry/")
    );
    // Neither the author nor the categories are read for this structure.
    assert_eq!(site.reads.get(), 0);
    let link = crate::comment_pages::comments_pagenum_link(&context, 2, 2);
    assert_eq!(
        String::from_utf8(link).unwrap(),
        format!("{HOME}/a/b%C3%A9/c/comment-page-2/#comments")
    );
}

#[test]
fn pages_of_a_link() {
    let site = |structure| Nested {
        structure,
        default_category: "",
        categories: Vec::new(),
        reads: Default::default(),
    };
    let link = format!("{HOME}/entry/");
    let paged = |structure| String::from_utf8(paged(&site(structure), link.as_bytes(), 2)).unwrap();
    assert_eq!(paged("/%postname%/"), format!("{HOME}/entry/2/"));
    assert_eq!(paged(""), format!("{HOME}/entry/?page=2"));
    // `_wp_link_page()`: a draft's in the query, the page on the front's
    // after `page/`.
    let page = |structure, post: &Post| {
        String::from_utf8(post_page(&site(structure), post, link.as_bytes(), 2)).unwrap()
    };
    let entry = post(10, "post", "publish", "entry", "");
    assert_eq!(page("/%postname%/", &entry), format!("{HOME}/entry/2/"));
    assert_eq!(page("", &entry), format!("{HOME}/entry/?page=2"));
    for status in ["draft", "pending"] {
        let draft = post(10, "post", status, "entry", "");
        assert_eq!(
            page("/%postname%/", &draft),
            format!("{HOME}/entry/?page=2")
        );
    }
    let front = post(4, "page", "publish", "a", "");
    assert_eq!(
        page("/%postname%/", &front),
        format!("{HOME}/entry/page/2/")
    );
}

#[test]
fn plain_term_feed_links() {
    let site = Nested {
        structure: "",
        default_category: "",
        categories: Vec::new(),
        reads: Default::default(),
    };
    let feed = |taxonomy, slug| {
        String::from_utf8(term_feed_link(&site, taxonomy, &term(5, slug, 0), "rss2")).unwrap()
    };
    assert_eq!(
        feed("post_tag", "a"),
        format!("{HOME}/?feed=rss2&amp;tag=a")
    );
    assert_eq!(
        feed("post_format", "post-format-aside"),
        format!("{HOME}/?feed=rss2&amp;post_format=post-format-aside")
    );
}

/// `get_attachment_link()`: under its parent's link, `attachment/` before a
/// numeric slug or with `%category%`, the token in a sample, its own path
/// without a parent, and none plain or under a parent's plain link.
#[test]
fn attachment_links() {
    let post = |name: &str| Post {
        name: name.as_bytes().to_vec(),
        ..Post::default()
    };
    let link = |structure, name, parent: Option<&str>, sample| {
        Permalinks::new(structure, "", "").attachment_link("http://h", &post(name), parent, sample)
    };
    let parent = Some("http://h/hello/");
    assert_eq!(
        link("/%postname%/", "a", parent, false).unwrap(),
        "http://h/hello/a/"
    );
    assert_eq!(
        link("/%postname%", "12", parent, false).unwrap(),
        "http://h/hello/attachment/12"
    );
    assert_eq!(
        link("/%category%/%postname%/", "a", parent, false).unwrap(),
        "http://h/hello/attachment/a/"
    );
    assert_eq!(
        link("/%postname%/", "a", parent, true).unwrap(),
        "http://h/hello/%postname%/"
    );
    assert_eq!(
        link("/%postname%/", "a", None, false).unwrap(),
        "http://h/a/"
    );
    assert!(link("/%postname%/", "a", None, true).is_none());
    assert!(link("/%postname%/", "a", Some("http://h/?p=1"), false).is_none());
    assert!(link("", "a", parent, false).is_none());
}

/// `get_option()` answers the taxonomy bases without the slashes at their
/// ends or a leading `/index.php/`, so they do in the terms' permastructs.
#[test]
fn the_taxonomy_bases_are_filtered_as_get_option_answers() {
    let links = Permalinks::new("/%postname%/", "/sections/", "/index.php/labels");
    assert_eq!(
        links.term_structure("category").as_deref(),
        Some("sections/%category%")
    );
    assert_eq!(links.category_slug(), "sections");
    assert_eq!(links.tag_slug(), "labels");
    // Slashes alone are no base.
    let links = Permalinks::new("/%postname%/", "/", "");
    assert_eq!(
        links.term_structure("category").as_deref(),
        Some("/category/%category%")
    );
    assert_eq!(links.category_slug(), "category");
}

/// A site with an extension's post types and taxonomies registered.
struct Shop {
    structure: &'static str,
    types: Vec<PostType>,
    taxonomies: Vec<Taxonomy>,
    readable: bool,
}

impl Site for Shop {
    fn option(&self, name: &str) -> Option<Vec<u8>> {
        (name == "permalink_structure").then(|| self.structure.as_bytes().to_vec())
    }

    fn home_url(&self) -> Vec<u8> {
        HOME.as_bytes().to_vec()
    }

    /// Post 5, a shown item.
    fn post(&self, id: u64) -> Option<Post> {
        (id == 5).then(|| post(5, "ext_item", "publish", "mine", ""))
    }

    fn post_terms(&self, _: u64, _: &str) -> Vec<Term> {
        Vec::new()
    }

    fn post_meta(&self, _: u64, _: &str) -> Option<Vec<u8>> {
        None
    }

    fn query(&self, _: &hyscribe_model::PostQuery) -> Vec<Post> {
        Vec::new()
    }

    fn can_read_post(&self, _: u64) -> bool {
        self.readable
    }

    fn post_types(&self) -> &[PostType] {
        &self.types
    }

    fn taxonomies(&self) -> &[Taxonomy] {
        &self.taxonomies
    }
}

/// A type has post formats where `supports` names them, as a value or as the
/// key of the feature's own arguments.
#[test]
fn an_extension_s_type_supports_formats_by_value_or_key() {
    for (args, formats) in [
        (r#"{"supports":["title","post-formats"]}"#, true),
        (r#"{"supports":{"post-formats":["aside"]}}"#, true),
        (r#"{"supports":["title"]}"#, false),
        (r#"{"supports":{"editor":["post-formats"]}}"#, false),
        (r#"{"supports":false}"#, false),
        ("{}", false),
    ] {
        let args = hyscribe_phpser::json_decode(args.as_bytes()).unwrap();
        let kind = PostType::registered("ext_item", &args);
        assert_eq!(kind.formats, formats, "{args:?}");
    }
}

/// An extension's term with no query var is linked by `taxonomy` and
/// `term`, and its archive's feeds, past the default one, by name.
#[test]
fn an_extension_s_links_without_a_query_var_or_with_a_named_feed() {
    let json = |text: &str| hyscribe_phpser::json_decode(text.as_bytes()).unwrap();
    let site = |structure| Shop {
        readable: false,
        structure,
        types: vec![PostType::registered(
            "ext_item",
            &json(r#"{"public":true,"has_archive":true,"rewrite":{"slug":"items"}}"#),
        )],
        taxonomies: vec![Taxonomy::registered(
            "ext_group",
            &["ext_item".to_string()],
            &json(r#"{"rewrite":false,"query_var":false}"#),
        )],
    };
    let plain = site("");
    assert_eq!(
        String::from_utf8(term_link(&plain, "ext_group", &term(1, "red", 0))).unwrap(),
        format!("{HOME}/?taxonomy=ext_group&term=red")
    );
    // A core taxonomy's link is core's, beside the extension's.
    assert_eq!(
        String::from_utf8(term_link(&plain, "category", &term(1, "red", 0))).unwrap(),
        format!("{HOME}/?cat=1")
    );
    let pretty = site("/%postname%/");
    assert_eq!(
        String::from_utf8(post_type_archive_feed_link(&pretty, "ext_item", "atom").unwrap())
            .unwrap(),
        format!("{HOME}/items/feed/atom/")
    );
    assert_eq!(
        String::from_utf8(post_type_archive_feed_link(&pretty, "ext_item", "rss2").unwrap())
            .unwrap(),
        format!("{HOME}/items/feed/")
    );
}

/// A private post of an extension's type has its link for a user who may
/// read it, and the plain one for the rest; a type with no archive, or none
/// registered, has no archive link or feed.
#[test]
fn an_extension_s_private_posts_and_archives_without_links() {
    let json = |text: &str| hyscribe_phpser::json_decode(text.as_bytes()).unwrap();
    let site = |readable| Shop {
        readable,
        structure: "/%postname%/",
        types: vec![PostType::registered(
            "ext_item",
            &json(r#"{"public":true,"rewrite":{"slug":"items"}}"#),
        )],
        taxonomies: Vec::new(),
    };
    let private = post(5, "ext_item", "private", "mine", "");
    let link = |site: &Shop| String::from_utf8(permalink(site, &private)).unwrap();
    assert_eq!(link(&site(true)), format!("{HOME}/items/mine/"));
    assert_eq!(
        link(&site(false)),
        format!("{HOME}/?post_type=ext_item&p=5")
    );
    let pretty = site(true);
    assert_eq!(post_type_archive_link(&pretty, "ext_item"), None);
    assert_eq!(post_type_archive_link(&pretty, "other"), None);
    assert_eq!(
        post_type_archive_feed_link(&pretty, "ext_item", "rss2"),
        None
    );
    assert_eq!(post_type_archive_feed_link(&pretty, "other", "rss2"), None);
}

/// `wp_force_plain_post_permalink()` leaves a private post its pretty link
/// for a user who may read it, and the plain one for the rest.
#[test]
fn a_private_post_has_its_pretty_link_for_who_may_read_it() {
    let link = |readable| {
        let site = Shop {
            readable,
            structure: "/%postname%/",
            types: Vec::new(),
            taxonomies: Vec::new(),
        };
        let private = post(9, "post", "private", "secret", "2026-12-31 23:59:58");
        String::from_utf8(permalink(&site, &private)).unwrap()
    };
    assert_eq!(link(true), format!("{HOME}/secret/"));
    assert_eq!(link(false), format!("{HOME}/?p=9"));
}

/// A file attached to a post of an extension's type is linked under it
/// where the type can be viewed, as `reference/classic-editor` records.
#[test]
fn a_file_is_linked_under_an_extension_s_post() {
    let link = |args: &str| {
        let args = hyscribe_phpser::json_decode(args.as_bytes()).unwrap();
        let site = Shop {
            readable: true,
            structure: "/%postname%/",
            types: vec![PostType::registered("ext_item", &args)],
            taxonomies: Vec::new(),
        };
        let file = Post {
            parent: 5,
            ..post(6, "attachment", "inherit", "cover", "")
        };
        String::from_utf8(permalink(&site, &file)).unwrap()
    };
    assert_eq!(
        link(r#"{"public":true,"rewrite":{"slug":"items"}}"#),
        format!("{HOME}/items/mine/cover/")
    );
    assert_eq!(
        link(r#"{"public":false,"rewrite":{"slug":"items"}}"#),
        format!("{HOME}/?attachment_id=6")
    );
}

#[test]
fn numeric_slugs_read_as_dates_where_the_structure_says() {
    let conflicts = |slug: &str, name: &str, structure: &str| {
        conflicts_with_date_archive(slug.as_bytes(), name.as_bytes(), structure.as_bytes())
    };
    assert!(conflicts("99", "", "/%postname%/"));
    assert!(conflicts("99", "earlier", "/0/%postname%/"));
    assert!(conflicts("12", "", "/%year%/%postname%/"));
    assert!(!conflicts("13", "", "/%year%/%postname%/"));
    assert!(conflicts("31", "", "/%monthnum%/%postname%/"));
    assert!(!conflicts("32", "", "/%monthnum%/%postname%/"));
    assert!(!conflicts("1", "", "/%category%/%postname%/"));
    assert!(!conflicts("1", "", ""));
    assert!(!conflicts("1", "", "/%post_id%/"));
    // The stored name is the same slug, so the link reads the post itself.
    assert!(!conflicts("1169", "1169", "/%postname%/"));
    // A slug of all zeros is no number, and neither is one with letters.
    assert!(!conflicts("00", "", "/%postname%/"));
    assert!(!conflicts("", "", "/%postname%/"));
    assert!(!conflicts("1169-2", "", "/%postname%/"));
    // A number past the integers casts to the biggest one, not to a year.
    assert!(!conflicts(
        "99999999999999999999999",
        "",
        "/%year%/%postname%/"
    ));
}

/// An extension's links by its structure, its query var or its plain form,
/// as the permalink structure and what the type or taxonomy registers say.
#[test]
fn an_extension_s_links_follow_the_structure_and_the_registration() {
    let json = |text: &str| hyscribe_phpser::json_decode(text.as_bytes()).unwrap();
    let site = |structure, feeds| Shop {
        readable: true,
        structure,
        types: vec![PostType::registered(
            "ext_item",
            &json(&format!(
                r#"{{"public":true,"has_archive":true,"query_var":"item","rewrite":{{"slug":"items","feeds":{feeds}}}}}"#
            )),
        )],
        taxonomies: vec![Taxonomy::registered(
            "ext_group",
            &["ext_item".to_string()],
            &json(r#"{"public":true,"query_var":"grp","rewrite":{"slug":"groups"}}"#),
        )],
    };
    let published = post(5, "ext_item", "publish", "one", "");
    let red = term(1, "red", 0);
    let pretty = site("/%postname%/", true);
    let plain = site("", true);
    let url = |bytes: Vec<u8>| String::from_utf8(bytes).unwrap();
    assert_eq!(
        url(permalink(&pretty, &published)),
        format!("{HOME}/items/one/")
    );
    assert_eq!(
        url(permalink(&plain, &published)),
        format!("{HOME}/?item=one")
    );
    assert_eq!(
        url(term_link(&pretty, "ext_group", &red)),
        format!("{HOME}/groups/red/")
    );
    assert_eq!(
        url(term_link(&plain, "ext_group", &red)),
        format!("{HOME}/?grp=red")
    );
    assert_eq!(
        url(post_type_archive_link(&pretty, "ext_item").unwrap()),
        format!("{HOME}/items/")
    );
    assert_eq!(
        url(post_type_archive_link(&plain, "ext_item").unwrap()),
        format!("{HOME}/?post_type=ext_item")
    );
    let feed = |site: &Shop| url(post_type_archive_feed_link(site, "ext_item", "rss2").unwrap());
    assert_eq!(feed(&pretty), format!("{HOME}/items/feed/"));
    assert_eq!(
        feed(&plain),
        format!("{HOME}/?post_type=ext_item&feed=rss2")
    );
    assert_eq!(
        feed(&site("/%postname%/", false)),
        format!("{HOME}/items/?feed=rss2")
    );
    // A core taxonomy's feed link is core's, beside the extension's.
    assert_eq!(
        url(term_feed_link(&plain, "genre", &red, "rss2")),
        format!("{HOME}/?feed=rss2&amp;genre=red")
    );
    assert_eq!(
        url(term_feed_link(&plain, "ext_group", &red, "rss2")),
        format!("{HOME}/?feed=rss2&amp;grp=red")
    );
}

/// A hierarchical type's link is its path of names, a hierarchical
/// taxonomy's its path of slugs, and a type's archive without the front
/// goes from the root; a type with no archive has no archive link.
#[test]
fn an_extension_s_hierarchical_and_rootless_links() {
    let json = |text: &str| hyscribe_phpser::json_decode(text.as_bytes()).unwrap();
    let site = |archive: &str| Shop {
        readable: true,
        structure: "/blog/%postname%/",
        types: vec![PostType::registered(
            "ext_doc",
            &json(&format!(
                r#"{{"public":true,"hierarchical":true,{archive}"rewrite":{{"slug":"docs","with_front":false}}}}"#
            )),
        )],
        taxonomies: vec![Taxonomy::registered(
            "ext_group",
            &["ext_doc".to_string()],
            &json(
                r#"{"public":true,"hierarchical":true,"rewrite":{"slug":"groups","hierarchical":true}}"#,
            ),
        )],
    };
    let url = |bytes: Vec<u8>| String::from_utf8(bytes).unwrap();
    let shop = site(r#""has_archive":true,"#);
    let guide = post(5, "ext_doc", "publish", "guide", "");
    assert_eq!(url(permalink(&shop, &guide)), format!("{HOME}/docs/guide/"));
    assert_eq!(
        url(term_link(&shop, "ext_group", &term(1, "red", 0))),
        format!("{HOME}/blog/groups/red/")
    );
    assert_eq!(
        url(post_type_archive_link(&shop, "ext_doc").unwrap()),
        format!("{HOME}/docs/")
    );
    assert_eq!(post_type_archive_link(&site(""), "ext_doc"), None);
}

/// A page's sample link under a parent: the ancestors' path is the
/// `editable_slug` filter's `urldecode()` of it, where the link `%pagename%`
/// stays a token.
#[test]
fn a_sample_link_decodes_the_ancestors_path() {
    let site = Nested {
        structure: "/%postname%/",
        default_category: "",
        categories: vec![],
        reads: Default::default(),
    };
    let sample = Post {
        parent: 4,
        ..post(20, "page", "publish", "%pagename%", "")
    };
    let link = permalink(&site, &sample);
    let decoded = sample_page_link(&site, &sample, link);
    assert_eq!(
        String::from_utf8(decoded).unwrap(),
        format!("{HOME}/b\u{e9}/c/a/%pagename%/")
    );
    // Without a parent, or with a plain link, nothing changes.
    let root = Post {
        parent: 0,
        ..sample.clone()
    };
    assert_eq!(
        sample_page_link(&site, &root, b"x/%pagename%/".to_vec()),
        b"x/%pagename%/"
    );
    assert_eq!(
        sample_page_link(&site, &sample, b"?page_id=20".to_vec()),
        b"?page_id=20"
    );
}

/// A sample link holds the token its slug is edited in; one of an extension's
/// type that is no path, or of a trashed post, holds none.
#[test]
fn a_sample_link_holds_the_token_of_its_type() {
    let json = |text: &str| hyscribe_phpser::json_decode(text.as_bytes()).unwrap();
    let site = |structure, args: &str| Shop {
        readable: true,
        structure,
        types: vec![PostType::registered("ext_item", &json(args))],
        taxonomies: vec![],
    };
    let items = r#"{"public":true,"query_var":"item","rewrite":{"slug":"items"}}"#;
    let pretty = site("/%postname%/", items);
    let plain = site("", items);
    let unwritten = site(
        "/%postname%/",
        r#"{"public":true,"query_var":"item","rewrite":false}"#,
    );
    for (site, kind, status, link) in [
        (&pretty, "ext_item", "draft", "/items/%pagename%/"),
        (&pretty, "ext_item", "trash", "/?post_type=ext_item&p=5"),
        (&plain, "ext_item", "publish", "/?item=one"),
        (&unwritten, "ext_item", "publish", "/?item=one"),
        (&pretty, "page", "draft", "/%pagename%/"),
        (&pretty, "post", "draft", "/%postname%/"),
    ] {
        let sample = sample_link(site, &post(5, kind, status, "one", ""));
        assert_eq!(
            String::from_utf8(sample).unwrap(),
            format!("{HOME}{link}"),
            "{kind} {status}"
        );
    }
}
