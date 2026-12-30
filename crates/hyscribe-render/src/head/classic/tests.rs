// SPDX-License-Identifier: AGPL-3.0-or-later

//! The buffer's own logic; `hyscribe-http`'s tests check the head and
//! footer against PHP's on the default install's pages
//! (`reference/classic-head`).

use super::*;

fn link(handle: &str) -> Link {
    Link {
        handle: handle.into(),
        href: format!("http://x/{handle}.css"),
        version: None,
        media: "all".into(),
        after: Vec::new(),
        css: None,
    }
}

fn enqueued(late: &[u8]) -> Mutex<Enqueued> {
    Mutex::new(Enqueued {
        global: b"<global>".to_vec(),
        late: late.to_vec(),
        ..Enqueued::default()
    })
}

#[test]
fn the_buffer_fills_the_hole_and_puts_late_styles_before_the_head_ends() {
    let page = b"<head>\n<!-- h -->\n<title>t</title></HEAD\n><body></head>";
    let hoisted = hoist(page, &enqueued(b"<late>"), "<!-- h -->");
    assert_eq!(
        hoisted,
        b"<head>\n<global>\n<title>t</title><late>\n</HEAD\n><body></head>"
    );
    // No late styles: the hole only.
    let hoisted = hoist(page, &enqueued(b""), "<!-- h -->");
    assert_eq!(
        hoisted,
        b"<head>\n<global>\n<title>t</title></HEAD\n><body></head>"
    );
    // A page whose head printed no hole, or that has no end of its head.
    assert_eq!(hoist(page, &enqueued(b"<late>"), "<!-- x -->"), page);
    let hoisted = hoist(b"<!-- h --></header>", &enqueued(b"<late>"), "<!-- h -->");
    assert_eq!(hoisted, b"<global></header>");
}

#[test]
fn the_end_of_the_head_is_a_closer_in_any_case() {
    for (html, at) in [
        (&b"</head>"[..], Some(0)),
        (b"x</Head >", Some(1)),
        (b"</head/>", Some(0)),
        (b"</heading></head\t>", Some(10)),
        (b"</head", None),
        (b"<head>", None),
    ] {
        assert_eq!(head_end(html), at, "{html:?}");
    }
}

#[test]
fn a_handle_is_enqueued_once() {
    let mut enqueued = Enqueued::default();
    enqueued.enqueue_style(link("a"));
    enqueued.enqueue_style(link("a"));
    assert_eq!(enqueued.styles, [Queued::Link(link("a"))]);
}

/// An inline style joins its handle's queued stylesheet, not another's or
/// core's.
#[test]
fn an_inline_style_joins_its_handle() {
    let mut enqueued = Enqueued::default();
    enqueued.style(Queued::Core("wp-emoji-styles"));
    enqueued.enqueue_style(link("a"));
    enqueued.enqueue_style(link("b"));
    enqueued.add_inline_style("b", "b{}");
    enqueued.add_inline_style("wp-emoji-styles", "x{}");
    let b = Link {
        after: vec!["b{}".into()],
        ..link("b")
    };
    let queued = [
        Queued::Core("wp-emoji-styles"),
        Queued::Link(link("a")),
        Queued::Link(b),
    ];
    assert_eq!(enqueued.styles, queued);
}

/// A site that writes nothing makes no lookup.
#[test]
fn a_site_that_writes_nothing_keeps_no_lookup() {
    let installed = crate::fixture::DefaultInstall { home: Vec::new() };
    installed.custom_css_post_lookup("hello-elementor");
}

/// A site whose user shows the toolbar, or not, and whose toolbar is a mark.
struct Bar(bool);

impl Site for Bar {
    fn option(&self, _: &str) -> Option<Vec<u8>> {
        None
    }

    fn home_url(&self) -> Vec<u8> {
        b"http://x".to_vec()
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

    fn viewer(&self) -> hyscribe_model::Viewer {
        hyscribe_model::Viewer {
            toolbar: self.0,
            ..Default::default()
        }
    }

    fn toolbar(&self, _: &Request, _: &ClassicBar) -> String {
        "<bar>".into()
    }
}

/// The head links the toolbar's styles first, for a user who shows it, and
/// the footer renders it only when the template never opened the body.
#[test]
fn the_toolbar_has_its_styles_in_the_head_and_its_place_in_the_footer() {
    let theme = crate::theme::load("twentytwentyfive", None);
    let request = Request::default();
    let title = DocumentTitle {
        title: String::new(),
        page: None,
        context: crate::head::title::Context::Site(String::new()),
    };
    let page = |site: &'static Bar, body_opened| {
        let queue = Mutex::new(Enqueued::default());
        let page = ClassicPage {
            theme: &theme,
            global: theme.global_styles(),
            site,
            request: &request,
            title: &title,
            supports: &|_| false,
            stylesheet: "t",
            enqueued: &queue,
            hole: "<!-- hole -->",
            body_opened,
            content_styles: &[],
            block_supports: &Default::default(),
            background: &[],
            own_file: &|_| false,
        };
        let text = |bytes: Vec<u8>| String::from_utf8(bytes).unwrap();
        (text(page.wp_head()), text(page.wp_footer()))
    };
    let (head, footer) = page(&Bar(true), false);
    let dashicons = head.find("dashicons.min.css").unwrap();
    let bar = head.find("admin-bar.min.css").unwrap();
    assert!(dashicons < bar);
    assert!(head.split_at(bar).1.contains("margin-top: 32px"));
    assert_eq!(footer.matches("<bar>").count(), 1);
    let (_, footer) = page(&Bar(true), true);
    assert!(!footer.contains("<bar>"));
    let (head, _) = page(&Bar(false), false);
    assert!(!head.contains("admin-bar.min.css"));
    assert!(!head.contains("dashicons"));
}

/// A style not yet printed is dequeued by its handle; a printed one, core's
/// and another handle's stay, and the queue answers for each handle.
#[test]
fn a_dequeued_style_leaves_the_queue_unless_printed() {
    let mut enqueued = Enqueued::default();
    enqueued.style(Queued::Core("core"));
    enqueued.enqueue_style(link("a"));
    enqueued.enqueue_style(link("b"));
    enqueued.enqueue_style(link("c"));
    enqueued.printed = 2;
    enqueued.dequeue_style("core");
    enqueued.dequeue_style("a");
    enqueued.dequeue_style("c");
    enqueued.dequeue_style("absent");
    assert_eq!(
        enqueued.styles,
        [
            Queued::Core("core"),
            Queued::Link(link("a")),
            Queued::Link(link("b"))
        ]
    );
    enqueued.printed = 1;
    enqueued.dequeue_style("b");
    assert_eq!(
        enqueued.styles,
        [Queued::Core("core"), Queued::Link(link("a"))]
    );
    assert!(enqueued.is_enqueued("a"));
    assert!(enqueued.is_enqueued("core"));
    assert!(!enqueued.is_enqueued("b"));
}

/// Only the extension styles the head printed are printed.
#[test]
fn the_head_has_printed_the_styles_before_its_mark() {
    let mut enqueued = Enqueued::default();
    enqueued.style(Queued::Core("core"));
    enqueued.enqueue_style(link("a"));
    enqueued.enqueue_style(link("b"));
    assert!(!enqueued.is_printed("a"));
    enqueued.printed = 2;
    assert!(enqueued.is_printed("a"));
    assert!(!enqueued.is_printed("b"));
    assert!(!enqueued.is_printed("core"));
    assert!(!enqueued.is_printed("absent"));
}

#[test]
fn the_core_block_styles_follow_the_block_library_or_come_late() {
    let kept = |late: &[u8]| {
        let kept = enqueued(late);
        kept.lock().unwrap().core_blocks = b"<blocks>\n".to_vec();
        kept
    };
    let library = b"<head><style id=\"wp-block-library-inline-css\">a</style>\n<!-- h -->\n</head>";
    let hoisted = hoist(library, &kept(b""), "<!-- h -->");
    let expected =
        b"<head><style id=\"wp-block-library-inline-css\">a</style>\n<blocks>\n\n<global>\n</head>";
    assert_eq!(
        String::from_utf8_lossy(&hoisted),
        String::from_utf8_lossy(expected)
    );
    // No block library to follow, or its style never ends: before the late ones.
    for page in [
        &b"<head><!-- h --></head>"[..],
        b"<head><style id=\"wp-block-library-inline-css\"><!-- h --></head>",
    ] {
        let hoisted = hoist(page, &kept(b"<late>"), "<!-- h -->");
        let tail = String::from_utf8(hoisted).unwrap();
        assert!(
            tail.ends_with("<global><blocks>\n<late>\n</head>"),
            "{tail}"
        );
    }
}

#[test]
fn the_content_s_block_styles_are_on_the_page() {
    let mut queue = Enqueued::default();
    assert!(!queue.is_enqueued("wp-block-quote"));
    queue.blocks.push("wp-block-quote".into());
    assert!(queue.is_enqueued("wp-block-quote"));
    assert!(!queue.is_enqueued("wp-block-heading"));
    queue.style(Queued::Core("wp-emoji-styles"));
    assert!(queue.is_enqueued("wp-emoji-styles"));
    assert!(!queue.is_enqueued("wp-block-library"));
}

/// A site whose extensions queue `@wordpress/a11y`.
struct WithA11y;

impl Site for WithA11y {
    fn option(&self, _: &str) -> Option<Vec<u8>> {
        None
    }

    fn home_url(&self) -> Vec<u8> {
        b"http://x".to_vec()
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

    fn extension_modules(&self) -> crate::site::ExtensionModules {
        crate::site::ExtensionModules {
            queue: vec!["@wordpress/a11y".into()],
            ..Default::default()
        }
    }
}

/// The footer prints the content's core block styles, in the registry's
/// order, inlined, after the block library's, which the buffer moves up.
#[test]
fn the_footer_hoists_the_content_s_block_styles_after_the_library() {
    let theme = crate::theme::load("twentytwentyfive", None);
    let request = Request::default();
    let title = DocumentTitle {
        title: String::new(),
        page: None,
        context: crate::head::title::Context::Site(String::new()),
    };
    let queue = Mutex::new(Enqueued::default());
    let styles = ["wp-block-quote".to_string(), "wp-block-heading".to_string()];
    let page = ClassicPage {
        theme: &theme,
        global: theme.global_styles(),
        site: &Bar(false),
        request: &request,
        title: &title,
        supports: &|_| false,
        stylesheet: "t",
        enqueued: &queue,
        hole: "<!-- hole -->",
        body_opened: false,
        content_styles: &styles,
        block_supports: &Default::default(),
        background: &[],
        own_file: &|_| false,
    };
    let head = page.wp_head();
    let footer = page.wp_footer();
    let text = [
        &b"<head>\n"[..],
        &head,
        b"</head>\n<body>\n",
        &footer,
        b"</body>",
    ]
    .concat();
    let text = String::from_utf8(hoist(&text, &queue, "<!-- hole -->")).unwrap();
    let at = |id: &str| {
        text.find(&format!("<style id=\"{id}-inline-css\">"))
            .unwrap()
    };
    let (library, heading, quote) = (
        at("wp-block-library"),
        at("wp-block-heading"),
        at("wp-block-quote"),
    );
    assert!(library < heading && heading < quote, "{text}");
    assert!(quote < at("global-styles"));
    assert_eq!(text.matches("wp-block-quote-inline-css").count(), 1);
}

/// A registered block style of a block that is not core's is printed after
/// the blocks' own styles where the block library is, and only there.
#[test]
fn the_styles_of_other_blocks_follow_the_block_library() {
    let mut theme = crate::theme::twentytwentyfive();
    let style = |block: &str, css: &str| (block.to_string(), css.to_string());
    theme.inline_block_styles = vec![style("core/quote", ".q{}")];
    assert!(library_extra(&theme).is_empty());
    let others = [
        style("acme/box", ".x{}"),
        style("acme/quote", ".y{}</style>"),
    ];
    theme.inline_block_styles.extend(others);
    let extra = String::from_utf8(library_extra(&theme)).unwrap();
    assert!(extra.starts_with("<style id=\"wp-block-library-inline-css-extra\">\n.x{}\n.y{}"));
    assert!(extra.ends_with("\n/*# sourceURL=wp-block-library-inline-css */\n</style>\n"));
    assert_eq!(extra.matches("</style").count(), 1, "{extra}");
    let queue = Mutex::new(Enqueued {
        extra: b"<extra>\n".to_vec(),
        ..Enqueued::default()
    });
    let hoisted = |head: &str| {
        let page = hoist(
            format!("{head}<!-- h --></head>").as_bytes(),
            &queue,
            "<!-- h -->",
        );
        String::from_utf8(page).unwrap()
    };
    let library = "<style id=\"wp-block-library-inline-css\">a</style>";
    assert_eq!(
        hoisted(&format!("{library}\n")),
        format!("{library}\n<extra>\n\n</head>")
    );
    assert_eq!(hoisted("<b>"), "<b></head>");
    for (handle, block, own) in [
        ("wp-block-quote", "core/quote", true),
        ("wp-block-quote-theme", "core/quote", false),
        ("quote", "core/quote", false),
        ("wp-block-quote", "acme/quote", false),
        ("wp-block-quote", "quote", false),
    ] {
        assert_eq!(of_block(handle, block), own, "{handle} {block}");
    }
}

/// A classic theme's footer prints the a11y live regions after the footer
/// scripts when `@wordpress/a11y` is loaded, and omits them otherwise.
#[test]
fn a_classic_footer_prints_the_a11y_regions_when_loaded() {
    let theme = crate::theme::load("twentytwentyfive", None);
    let request = Request::default();
    let title = DocumentTitle {
        title: String::new(),
        page: None,
        context: crate::head::title::Context::Site(String::new()),
    };
    let footer = |site: &dyn Site| {
        let queue = Mutex::new(Enqueued::default());
        let page = ClassicPage {
            theme: &theme,
            global: theme.global_styles(),
            site,
            request: &request,
            title: &title,
            supports: &|_| false,
            stylesheet: "t",
            enqueued: &queue,
            hole: "<!-- hole -->",
            body_opened: false,
            content_styles: &[],
            block_supports: &Default::default(),
            background: &[],
            own_file: &|_| false,
        };
        String::from_utf8(page.wp_footer()).unwrap()
    };
    let loaded = footer(&WithA11y);
    let emoji = loaded.find("wp-emoji-loader.min.js").unwrap();
    let regions = loaded.find("a11y-speak-polite").unwrap();
    assert!(emoji < regions, "{loaded}");
    assert!(!footer(&Bar(false)).contains("a11y-speak-polite"));
}

/// The font faces of the settings, a file of the theme's at its own address
/// or, where it has none, its parent's: for a theme without a `theme.json` as
/// well.
#[test]
fn a_classic_theme_prints_the_font_faces_of_its_settings() {
    let theme = crate::theme::load("hyscribe-fixture-child", None);
    let json = br#"{"version":3,"settings":{"typography":{"fontFamilies":[{"name":"K","slug":"k","fontFamily":"K, serif","fontFace":[{"fontFamily":"K","src":["file:./fonts/own.woff2"]},{"fontFamily":"K","fontWeight":"700","src":["file:./fonts/parent.woff2"]}]}]}}}"#;
    let request = Request::default();
    let title = DocumentTitle {
        title: String::new(),
        page: None,
        context: crate::head::title::Context::Site(String::new()),
    };
    let head = |json: Option<&[u8]>| {
        let global = crate::theme::classic_global_styles((json, None), None, &|_| {
            hyscribe_phpser::Value::Bool(false)
        });
        let queue = Mutex::new(Enqueued::default());
        let page = ClassicPage {
            theme: &theme,
            global: &global,
            site: &Bar(false),
            request: &request,
            title: &title,
            supports: &|_| false,
            stylesheet: "hyscribe-fixture-child",
            enqueued: &queue,
            hole: "<!-- hole -->",
            body_opened: false,
            content_styles: &[],
            block_supports: &Default::default(),
            background: &[],
            own_file: &|path| path == "fonts/own.woff2",
        };
        String::from_utf8(page.wp_head()).unwrap()
    };
    let fonts = head(Some(json));
    for url in [
        "/wp-content/themes/hyscribe-fixture-child/fonts/own.woff2'",
        "/wp-content/themes/twentytwentyfive/fonts/parent.woff2'",
    ] {
        assert!(fonts.contains(url), "{url}\n{fonts}");
    }
    assert!(!head(None).contains("wp-fonts-local"));
}

/// The block supports styles are enqueued in the footer, the layout rules
/// before and the duotone filters after its first styles, and move to the end
/// of the head; the filters' SVGs stay in the footer. Without any, nothing.
#[test]
fn the_footer_hoists_the_block_supports_styles() {
    let theme = crate::theme::load("twentytwentyfive", None);
    let request = Request::default();
    let title = DocumentTitle {
        title: String::new(),
        page: None,
        context: crate::head::title::Context::Site(String::new()),
    };
    let printed = |block_supports: &BlockSupports| {
        let queue = Mutex::new(Enqueued::default());
        let page = ClassicPage {
            theme: &theme,
            global: theme.global_styles(),
            site: &Bar(false),
            request: &request,
            title: &title,
            supports: &|_| false,
            stylesheet: "t",
            enqueued: &queue,
            hole: "<!-- hole -->",
            body_opened: false,
            content_styles: &[],
            block_supports,
            background: &[],
            own_file: &|_| false,
        };
        let head = page.wp_head();
        let footer = page.wp_footer();
        let text = [&b"<head>\n"[..], &head, b"</head>\n", &footer].concat();
        String::from_utf8(hoist(&text, &queue, "<!-- hole -->")).unwrap()
    };
    let text = printed(&BlockSupports {
        rules: ".a{b:c;}".into(),
        duotone: vec![":root{d:e;}".into(), ".f{g:h;}".into()],
        svgs: b"<svg></svg>".to_vec(),
    });
    let styles = "<style id=\"core-block-supports-inline-css\">\n.a{b:c;}\n\
        /*# sourceURL=core-block-supports-inline-css */\n</style>\n\
        <style id=\"core-block-supports-duotone-inline-css\">\n:root{d:e;}\n.f{g:h;}\n\
        /*# sourceURL=core-block-supports-duotone-inline-css */\n</style>\n\n</head>";
    assert!(text.contains(styles), "{text}");
    let footer = text.split("</head>").nth(1).unwrap();
    assert_eq!(footer.matches("<svg></svg>").count(), 1);
    assert!(!printed(&BlockSupports::default()).contains("core-block-supports"));
}
