// SPDX-License-Identifier: AGPL-3.0-or-later

use hyscribe_model::{OrderBy, Post, PostQuery, Term};
use hyscribe_testkit::unhex;

use super::*;
use crate::fixture::DefaultInstall;
use crate::site::{Request, Site, Taxonomy};
use crate::theme::twentytwentyfive;

/// The fixture with `golden.php`'s in-memory state: its page tree as the
/// pages, with 101 as `page_on_front`, or a menu post the fallback finds.
struct Tree<'a> {
    base: &'a DefaultInstall,
    pages: Vec<Post>,
    menu: Option<Post>,
}

impl Tree<'_> {
    fn new(base: &DefaultInstall) -> Tree<'_> {
        let page = |id, parent, menu_order, title: &str| Post {
            id,
            parent,
            menu_order,
            title: title.as_bytes().to_vec(),
            post_type: "page".into(),
            status: "publish".into(),
            name: format!("page-{id}").into_bytes(),
            ..Post::default()
        };
        let pages = vec![
            page(101, 0, 0, "Alpha"),
            page(102, 101, 0, "Child"),
            page(103, 102, 0, "Grandchild"),
            page(104, 0, 1, "0"),
            page(105, 999, 0, "Orphan"),
            page(106, 0, 2, "<b>Bold</b> & co"),
            page(107, 101, 1, "Second child"),
        ];
        Tree {
            base,
            pages,
            menu: None,
        }
    }

    fn with_menu<'b>(base: &'b DefaultInstall, content: &[u8]) -> Tree<'b> {
        let menu = Post {
            id: 900,
            title: b"Menu".to_vec(),
            content: content.to_vec(),
            post_type: "wp_navigation".into(),
            status: "publish".into(),
            ..Post::default()
        };
        Tree {
            base,
            pages: Vec::new(),
            menu: Some(menu),
        }
    }
}

impl Site for Tree<'_> {
    fn option(&self, name: &str) -> Option<Vec<u8>> {
        match name {
            "page_on_front" if self.menu.is_none() => Some(b"101".to_vec()),
            _ => self.base.option(name),
        }
    }
    fn home_url(&self) -> Vec<u8> {
        self.base.home_url()
    }
    fn post(&self, id: u64) -> Option<Post> {
        // The menu, and a draft of it as 901.
        let draft = self.menu.iter().map(|menu| Post {
            id: 901,
            status: "draft".into(),
            ..menu.clone()
        });
        let menus = self.menu.iter().cloned().chain(draft);
        let page = self
            .pages
            .iter()
            .cloned()
            .chain(menus)
            .find(|post| post.id == id);
        page.or_else(|| self.base.post(id))
    }
    fn post_terms(&self, post_id: u64, taxonomy: &str) -> Vec<Term> {
        self.base.post_terms(post_id, taxonomy)
    }
    fn post_meta(&self, post_id: u64, key: &str) -> Option<Vec<u8>> {
        self.base.post_meta(post_id, key)
    }
    fn query(&self, query: &PostQuery) -> Vec<Post> {
        match (
            &self.menu,
            query.order.first() == Some(&(OrderBy::MenuOrder, true)),
        ) {
            (Some(menu), _) if query.post_types == ["wp_navigation"] => vec![menu.clone()]
                .into_iter()
                .take(query.limit as usize)
                .collect(),
            (None, true) => self.pages.clone(),
            _ => self.base.query(query),
        }
    }
}

/// Every case of `reference/navigation/golden.sh`.
#[test]
fn matches_php() {
    let theme = twentytwentyfive();
    let site = DefaultInstall {
        home: b"http://127.0.0.1:8081".to_vec(),
    };
    let golden = include_str!("../../tests/golden/navigation.tsv");
    let mut failures = Vec::new();
    for line in golden.lines() {
        let fields: Vec<_> = line.split('\t').collect();
        let (markup, counter, queried, pages, php, php_css) = (
            unhex(fields[0]),
            fields[1],
            fields[2],
            fields[3],
            unhex(fields[4]),
            unhex(fields[5]),
        );
        let mut request = Request::default();
        if let Some((kind, id)) = queried.split_once(':') {
            request.queried_object_id = id.parse().unwrap();
            if kind == "term" {
                request.archive = Some(Archive::Term(
                    Taxonomy::Category,
                    Some(Term {
                        id: request.queried_object_id,
                        name: "Uncategorized".into(),
                        slug: "uncategorized".into(),
                        ..Term::default()
                    }),
                ));
            }
        }
        // With `menu-global`, the menu is the global post.
        request.post = (pages == "menu-global").then_some(900);
        let tree = match pages {
            "tree" => Some(Tree::new(&site)),
            "menu-links" | "menu-global" => Some(Tree::with_menu(
                &site,
                b"\n\n<!-- wp:navigation-link {\"label\":\"Menu link\",\"url\":\"/m\"} /-->\n\n",
            )),
            "menu-blank" => Some(Tree::with_menu(&site, b"\n\n")),
            _ => None,
        };
        let site: &dyn Site = match &tree {
            Some(tree) => tree,
            None => &site,
        };
        let mut renderer = Renderer::new(&theme, site, &request);
        renderer.unique_id = counter.parse().unwrap();
        let ours = renderer.render(&markup);
        let css = crate::layout::stylesheet(&renderer.assets.rules);
        if ours != php || css.as_bytes() != php_css {
            failures.push(format!(
                "{}\n  php:  {}\n  ours: {}\n  php css:  {}\n  ours css: {css}",
                String::from_utf8_lossy(&markup),
                String::from_utf8_lossy(&php),
                String::from_utf8_lossy(&ours),
                String::from_utf8_lossy(&php_css)
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "{} differ:\n{}",
        failures.len(),
        failures[..failures.len().min(4)].join("\n")
    );
    assert!(golden.lines().count() > 50);
}

/// `get_post_ancestors()` stops where the parents loop back.
#[test]
fn ancestors_stop_at_a_loop() {
    let base = DefaultInstall { home: Vec::new() };
    let page = |id, parent| Post {
        id,
        parent,
        post_type: "page".into(),
        ..Post::default()
    };
    let site = Tree {
        base: &base,
        pages: vec![
            page(201, 202),
            page(202, 201),
            page(203, 204),
            page(204, 205),
            page(205, 204),
        ],
        menu: None,
    };
    assert_eq!(post_ancestors(&site, &page(201, 202)), [202]);
    assert_eq!(post_ancestors(&site, &page(203, 204)), [204, 205]);
    assert_eq!(post_ancestors(&site, &page(206, 0)), [] as [u64; 0]);
    assert_eq!(post_ancestors(&site, &page(207, 999)), [999]);
}

/// Every case of `reference/home-link/golden.sh`, in its order: the count
/// of navigation names carries over from case to case, as PHP's static
/// does for the request.
#[test]
fn home_links_match_php() {
    let theme = crate::theme::twentytwentyfive();
    let golden = include_str!("../../tests/golden/home-link.tsv");
    let mut names = std::collections::HashMap::new();
    let mut failures = Vec::new();
    for line in golden.lines() {
        let fields: Vec<&str> = line.split('\t').collect();
        let flag = |i: usize| fields[i] == "1";
        let site = PostsPage {
            site: crate::fixture::DefaultInstall {
                home: b"http://127.0.0.1:8081".to_vec(),
            },
            posts_page: fields[5].as_bytes().to_vec(),
        };
        let request = crate::site::Request {
            front_page: flag(2),
            home: flag(3),
            queried_object_id: fields[4].parse().unwrap(),
            ..crate::site::Request::default()
        };
        let markup = hyscribe_testkit::unhex(fields[0]);
        let mut renderer = crate::template::Renderer::new(&theme, &site, &request);
        renderer.navigation_names = std::mem::take(&mut names);
        let ours = renderer.render(&markup);
        names = std::mem::take(&mut renderer.navigation_names);
        let php = hyscribe_testkit::unhex(fields[6]);
        if ours != php {
            failures.push(format!(
                "{} {}\n  php:  {}\n  ours: {}",
                String::from_utf8_lossy(&markup),
                fields[1],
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
    assert_eq!(golden.lines().count(), 90);
}

/// The default install with `page_for_posts` set.
struct PostsPage {
    site: crate::fixture::DefaultInstall,
    posts_page: Vec<u8>,
}

impl crate::site::Site for PostsPage {
    fn option(&self, name: &str) -> Option<Vec<u8>> {
        match name {
            "page_for_posts" => Some(self.posts_page.clone()),
            _ => self.site.option(name),
        }
    }

    fn home_url(&self) -> Vec<u8> {
        self.site.home_url()
    }

    fn post(&self, id: u64) -> Option<hyscribe_model::Post> {
        self.site.post(id)
    }

    fn post_terms(&self, post_id: u64, taxonomy: &str) -> Vec<hyscribe_model::Term> {
        self.site.post_terms(post_id, taxonomy)
    }

    fn post_meta(&self, post_id: u64, key: &str) -> Option<Vec<u8>> {
        self.site.post_meta(post_id, key)
    }

    fn query(&self, query: &hyscribe_model::PostQuery) -> Vec<hyscribe_model::Post> {
        self.site.query(query)
    }
}

/// A submenu's shadow style is printed on its menu item and only then.
#[test]
fn a_submenu_shadow_styles_its_menu_item() {
    let theme = twentytwentyfive();
    let base = DefaultInstall {
        home: b"http://127.0.0.1:8081".to_vec(),
    };
    let request = Request::default();
    let render = |attrs: &str| {
        let markup = format!(
            "<!-- wp:navigation {{\"overlayMenu\":\"never\"}} --><!-- wp:navigation-submenu {{\"label\":\"More\",\"url\":\"/m\"{attrs}}} --><!-- wp:navigation-link {{\"label\":\"A\",\"url\":\"/a\"}} /--><!-- /wp:navigation-submenu --><!-- /wp:navigation -->"
        );
        let html = Renderer::new(&theme, &base, &request).render(markup.as_bytes());
        String::from_utf8(html).unwrap()
    };
    let shadowed = render(r#","style":{"shadow":"1px 2px 3px red"}"#);
    assert!(
        shadowed.contains("box-shadow:1px 2px 3px red"),
        "{shadowed}"
    );
    assert!(!render("").contains("box-shadow"));
    assert!(!render(r#","style":{"shadow":""}"#).contains("box-shadow"));
}

/// A navigation block's `overlay` names a template part of the active theme
/// (as `slug` or `theme//slug`): its blocks fill the overlay container, its
/// close button takes the close directive and its images `fetchpriority="low"`;
/// any other value leaves the default overlay.
#[test]
fn a_custom_overlay_is_a_template_part() {
    let theme = crate::theme::default_theme();
    let site = DefaultInstall {
        home: b"http://127.0.0.1:8081".to_vec(),
    };
    let request = Request::default();
    let render = |overlay: &str| {
        let markup = format!(
            "<!-- wp:navigation {{\"overlayMenu\":\"always\",\"overlayTextColor\":\"base\",\"overlay\":{overlay}}} /-->"
        );
        let html = Renderer::new(&theme, &site, &request).render(markup.as_bytes());
        String::from_utf8(html).unwrap()
    };
    let custom = render("\"navigation-overlay\"");
    assert!(custom.contains(
        "wp-block-navigation__responsive-container hidden-by-default disable-default-overlay"
    ));
    assert!(custom.contains("data-wp-context='{\"hasCustomOverlay\":true}'"));
    assert!(custom.contains("<div class=\"wp-block-navigation__overlay-container\">"));
    assert!(custom.contains("data-wp-on--click=\"actions.closeMenuOnClick\""));
    assert!(custom.contains("wp-block-navigation-overlay-close"));
    assert!(!custom.contains("wp-block-navigation__responsive-container-close"));
    assert!(custom.contains("disable-default-overlay\" "));
    // The same part by its full id.
    let by_id = render("\"ipsum//navigation-overlay\"");
    assert!(by_id.contains("wp-block-navigation__overlay-container"));
    for other in [
        "\"twentytwentyfive//navigation-overlay\"",
        "\"gone\"",
        "\"\"",
        "\"0\"",
        "7",
    ] {
        let plain = render(other);
        assert!(!plain.contains("overlay-container"), "{other}");
        assert!(plain.contains("wp-block-navigation__responsive-container-close"));
        assert!(plain.contains("has-base-color"));
        assert!(!plain.contains("hasCustomOverlay"));
    }
}

/// A navigation block inside an overlay loses its own overlay and knows it
/// is inside one, at any depth, with attributes set or not.
#[test]
fn nested_navigation_blocks_lose_their_overlays() {
    let blocks = &mut parse_blocks(
        br#"<!-- wp:group --><div><!-- wp:navigation {"overlayMenu":"always","x":1} /--><!-- wp:navigation /--></div><!-- /wp:group -->"#,
    );
    blocks.push(Block {
        name: Some("core/navigation".to_string()),
        attrs: None,
        inner_blocks: Vec::new(),
        inner_html: Vec::new(),
        inner_content: Vec::new(),
    });
    disable_nested_overlays(blocks);
    let flags = |block: &Block| {
        let attrs = Value::Array(block.attrs.clone().unwrap_or_default());
        (
            attrs.get_str("overlayMenu").cloned(),
            attrs.get_str("_isWithinOverlayTemplatePart").cloned(),
        )
    };
    let want = (
        Some(Value::String(b"never".to_vec())),
        Some(Value::Bool(true)),
    );
    let inner: Vec<&Block> = blocks[0]
        .inner_blocks
        .iter()
        .filter(|b| b.name.is_some())
        .collect();
    assert_eq!(inner.len(), 2);
    assert!(inner.iter().all(|b| flags(b) == want));
    assert_eq!(flags(&blocks[1]), want);
    assert_eq!(flags(&blocks[0]), (None, None));
}

/// Every image of an overlay is given a low fetch priority.
#[test]
fn the_overlay_images_are_fetched_last() {
    assert_eq!(
        super::low_priority_images(b"<p><img src=\"a.png\"><img src=\"b.png\"></p>"),
        b"<p><img fetchpriority=\"low\" src=\"a.png\"><img fetchpriority=\"low\" src=\"b.png\"></p>"
    );
}

/// A chain of pages deeper than the walker's cut lists nested to the cut,
/// without a stack overflow on a small stack.
#[test]
fn page_list_chain_deeper_than_the_cut() {
    let (sender, receiver) = std::sync::mpsc::channel();
    std::thread::Builder::new()
        .stack_size(256 * 1024)
        .spawn(move || {
            let base = DefaultInstall {
                home: b"http://127.0.0.1:8081".to_vec(),
            };
            let mut tree = Tree::new(&base);
            tree.pages = (1..=3000)
                .map(|id| Post {
                    id,
                    parent: id - 1,
                    title: b"p".to_vec(),
                    post_type: "page".into(),
                    status: "publish".into(),
                    name: format!("page-{id}").into_bytes(),
                    ..Post::default()
                })
                .collect();
            let theme = twentytwentyfive();
            let html = crate::template::Renderer::new(&theme, &tree, &Request::default())
                .render(b"<!-- wp:page-list /-->");
            let _ = sender.send(String::from_utf8(html).unwrap());
        })
        .unwrap();
    let html = receiver
        .recv_timeout(std::time::Duration::from_secs(20))
        .expect("the render did not finish");
    assert_eq!(
        html.matches("<ul class=\"wp-block-navigation__submenu-container\">")
            .count(),
        crate::pages::MAX_TREE_DEPTH
    );
}

/// A Page List inside a navigation submenu takes `core/isInsideSubmenu` from
/// the submenu's `isParentSubmenu`, which is on unless saved off: no list of
/// its own, and every item has the overlay's colours.
#[test]
fn a_page_list_in_a_submenu_has_no_list_of_its_own() {
    let theme = twentytwentyfive();
    let base = DefaultInstall {
        home: b"http://127.0.0.1:8081".to_vec(),
    };
    let tree = Tree::new(&base);
    let request = Request::default();
    let render = |inner: &str| {
        let markup = format!(
            "<!-- wp:navigation {{\"overlayMenu\":\"never\",\"overlayBackgroundColor\":\"contrast\"}} -->{inner}<!-- /wp:navigation -->"
        );
        let html = Renderer::new(&theme, &tree, &request).render(markup.as_bytes());
        String::from_utf8(html).unwrap()
    };
    let submenu = |attrs: &str, inner: &str| {
        format!(
            "<!-- wp:navigation-submenu {{\"label\":\"More\",\"url\":\"/m\"{attrs}}} -->{inner}<!-- /wp:navigation-submenu -->"
        )
    };
    let list = "<!-- wp:page-list /-->";
    let own = "<ul class=\"wp-block-page-list";
    let on = render(&submenu("", list));
    assert!(!on.contains(own), "{on}");
    assert!(
        on.contains("<li class=\"wp-block-pages-list__item wp-block-navigation-item")
            && on.contains("has-contrast-background-color"),
        "{on}"
    );
    let off = render(&submenu(r#","isParentSubmenu":false"#, list));
    assert!(off.contains(own), "{off}");
    // The inner submenu's own value is its list's, and the outer one comes back.
    let inner = submenu(r#","isParentSubmenu":false"#, list);
    let nested = render(&submenu("", &format!("{inner}{list}")));
    assert_eq!(nested.matches(own).count(), 1, "{nested}");
    assert!(render(list).contains(own));
}

/// The default install with a permalink structure and registered post types.
struct ArchiveSite {
    base: DefaultInstall,
    structure: &'static str,
    types: Vec<crate::types::PostType>,
}

impl Site for ArchiveSite {
    fn option(&self, name: &str) -> Option<Vec<u8>> {
        match name {
            "permalink_structure" => Some(self.structure.as_bytes().to_vec()),
            _ => self.base.option(name),
        }
    }
    fn home_url(&self) -> Vec<u8> {
        self.base.home_url()
    }
    fn post(&self, id: u64) -> Option<Post> {
        self.base.post(id)
    }
    fn post_terms(&self, post_id: u64, taxonomy: &str) -> Vec<Term> {
        self.base.post_terms(post_id, taxonomy)
    }
    fn post_meta(&self, post_id: u64, key: &str) -> Option<Vec<u8>> {
        self.base.post_meta(post_id, key)
    }
    fn query(&self, query: &PostQuery) -> Vec<Post> {
        self.base.query(query)
    }
    fn post_types(&self) -> &[crate::types::PostType] {
        &self.types
    }
}

/// A post link is never current on an author archive whose user ID equals the
/// post's; a custom taxonomy archive matches taxonomy links only; and a post
/// type archive marks links matching `get_post_type_archive_link()` as current
/// along with their ancestor submenus.
#[test]
fn active_items_match_their_queried_object_and_post_type_archives() {
    let theme = twentytwentyfive();
    let json = |text: &str| hyscribe_phpser::json_decode(text.as_bytes()).unwrap();
    let site = |structure| ArchiveSite {
        base: DefaultInstall {
            home: b"http://127.0.0.1:8081".to_vec(),
        },
        structure,
        types: vec![
            crate::types::PostType::registered(
                "ext_item",
                &json(r#"{"public":true,"has_archive":true,"rewrite":{"slug":"items"}}"#),
            ),
            crate::types::PostType::registered(
                "ext_plain",
                &json(r#"{"public":true,"has_archive":false}"#),
            ),
        ],
    };
    let pretty = site("/%postname%/");
    let plain = site("");
    let render = |site: &dyn Site, request: &Request, inner: &str| {
        let markup = format!(
            "<!-- wp:navigation {{\"overlayMenu\":\"never\"}} -->{inner}<!-- /wp:navigation -->"
        );
        let html = Renderer::new(&theme, site, request).render(markup.as_bytes());
        String::from_utf8(html).unwrap()
    };

    // Author archive with user ID 1: a post link to post 1 is not active.
    let author = Request {
        queried_object_id: 1,
        archive: Some(Archive::Author(
            1,
            Some(hyscribe_model::User {
                id: 1,
                ..Default::default()
            }),
        )),
        ..Request::default()
    };
    let post_links = concat!(
        r#"<!-- wp:navigation-link {"label":"Post","url":"/?p=1","id":1,"kind":"post-type","type":"post"} /-->"#,
        r#"<!-- wp:navigation-link {"label":"Default","url":"/?p=1","id":1} /-->"#,
        r#"<!-- wp:navigation-submenu {"label":"Sub","url":"/?p=1","id":1,"kind":"post-type"} -->"#,
        r#"<!-- wp:navigation-link {"label":"Child","url":"/c"} /-->"#,
        r#"<!-- /wp:navigation-submenu -->"#,
    );
    let on_author = render(&pretty, &author, post_links);
    assert!(!on_author.contains("current-menu-item"), "{on_author}");
    assert!(!on_author.contains("aria-current=\"page\""), "{on_author}");
    assert!(!on_author.contains("current-menu-ancestor"), "{on_author}");
    // On the singular post itself, all three are active.
    let singular = Request {
        queried_object_id: 1,
        singular: true,
        ..Request::default()
    };
    let count = |html: &str, needle: &str| html.matches(needle).count();
    let on_post = render(&pretty, &singular, post_links);
    assert_eq!(count(&on_post, "current-menu-item"), 3, "{on_post}");
    assert_eq!(count(&on_post, "aria-current=\"page\""), 3, "{on_post}");

    // Custom taxonomy archive: matches taxonomy links only when the term exists.
    let custom_term = Request {
        queried_object_id: 1,
        archive: Some(Archive::Custom(
            "ext_kind".into(),
            b"Kind".to_vec(),
            Some(Term {
                id: 1,
                name: "Red".into(),
                slug: "red".into(),
                ..Term::default()
            }),
        )),
        ..Request::default()
    };
    let tax_link = r#"<!-- wp:navigation-link {"label":"Red","url":"/kind/red/","id":1,"kind":"taxonomy"} /-->"#;
    let on_tax = render(&pretty, &custom_term, &format!("{tax_link}{post_links}"));
    assert_eq!(count(&on_tax, "current-menu-item"), 1, "{on_tax}");
    assert!(on_tax.contains("aria-current=\"page\">"), "{on_tax}");
    let missing_term = Request {
        queried_object_id: 1,
        archive: Some(Archive::Custom("ext_kind".into(), b"Kind".to_vec(), None)),
        ..Request::default()
    };
    assert!(!render(&pretty, &missing_term, tax_link).contains("current-menu-item"));

    // Post type archive: URL match marks links, submenus and their ancestors.
    let archive_of = |name: &str, slug: &[u8]| Request {
        archive: Some(Archive::PostType(
            name.into(),
            crate::site::PostTypeObject {
                label: b"Items".to_vec(),
                has_archive: slug.to_vec(),
                hierarchical: false,
                public: true,
            },
        )),
        ..Request::default()
    };
    let items_archive = archive_of("ext_item", b"items");
    let nested = concat!(
        r#"<!-- wp:navigation-submenu {"label":"Outer","url":"/outer"} -->"#,
        r#"<!-- wp:navigation-submenu {"label":"Inner","url":"/inner"} -->"#,
        r#"<!-- wp:navigation-link {"label":"Items","url":"http://127.0.0.1:8081/items/"} /-->"#,
        r#"<!-- /wp:navigation-submenu -->"#,
        r#"<!-- /wp:navigation-submenu -->"#,
        r#"<!-- wp:navigation-link {"label":"No slash","url":"http://127.0.0.1:8081/items"} /-->"#,
        r#"<!-- wp:navigation-link {"label":"No url"} /-->"#,
        r#"<!-- wp:navigation-link {"label":"Numeric url","url":7} /-->"#,
    );
    let on_pretty = render(&pretty, &items_archive, nested);
    assert_eq!(count(&on_pretty, "current-menu-item"), 1, "{on_pretty}");
    assert_eq!(count(&on_pretty, "aria-current=\"page\""), 1, "{on_pretty}");
    assert_eq!(count(&on_pretty, "current-menu-ancestor"), 2, "{on_pretty}");
    let active_sub = concat!(
        r#"<!-- wp:navigation-submenu {"label":"Outer","url":"/outer"} -->"#,
        r#"<!-- wp:navigation-submenu {"label":"Items","url":"http://127.0.0.1:8081/items/"} -->"#,
        r#"<!-- wp:navigation-link {"label":"Other","url":"/other"} /-->"#,
        r#"<!-- /wp:navigation-submenu -->"#,
        r#"<!-- /wp:navigation-submenu -->"#,
    );
    let on_sub = render(&pretty, &items_archive, active_sub);
    assert_eq!(count(&on_sub, "current-menu-item"), 1, "{on_sub}");
    assert_eq!(count(&on_sub, "aria-current=\"page\""), 1, "{on_sub}");
    assert_eq!(count(&on_sub, "current-menu-ancestor"), 1, "{on_sub}");
    // Plain permalinks match `/?post_type=ext_item`, not `/items/`.
    let plain_link = r#"<!-- wp:navigation-link {"label":"Items","url":"http://127.0.0.1:8081/?post_type=ext_item"} /-->"#;
    let on_plain = render(&plain, &items_archive, &format!("{plain_link}{nested}"));
    assert_eq!(count(&on_plain, "current-menu-item"), 1, "{on_plain}");
    assert!(!on_plain.contains("current-menu-ancestor"), "{on_plain}");
    // A post type without an archive link never marks a link active.
    let no_archive = archive_of("ext_plain", b"");
    let plain_other = r#"<!-- wp:navigation-link {"label":"Plain","url":"http://127.0.0.1:8081/?post_type=ext_plain"} /-->"#;
    assert!(!render(&plain, &no_archive, plain_other).contains("current-menu-item"));
}
