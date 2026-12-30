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
