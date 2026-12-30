// SPDX-License-Identifier: AGPL-3.0-or-later

use std::collections::HashMap;

use super::*;
use crate::theme::twentytwentyfive;

/// A theme with the given parts and patterns, for structure tests.
fn theme(parts: &[(&'static str, &'static [u8])], patterns: &[(&str, &str)]) -> Theme {
    Theme {
        slug: "test".into(),
        templates: HashMap::new(),
        parts: parts.iter().copied().collect(),
        areas: [(b"top".to_vec(), b"header".to_vec())]
            .into_iter()
            .collect(),
        patterns: patterns
            .iter()
            .map(|(slug, content)| (slug.as_bytes().to_vec(), content.as_bytes().to_vec()))
            .collect(),
        style_handles: HashMap::new(),
        inline_block_styles: Vec::new(),
        ..twentytwentyfive()
    }
}

/// The default install's title and tagline, nothing else.
struct DefaultInstall;

impl Site for DefaultInstall {
    fn option(&self, name: &str) -> Option<Vec<u8>> {
        match name {
            "blogname" => Some(b"HyScribe Default Install".to_vec()),
            _ => None,
        }
    }

    fn home_url(&self) -> Vec<u8> {
        b"http://example.test".to_vec()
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
}

/// A feed's posts are in the loop, as a singular page's are: the first
/// large image has the high priority and a later one none; a page of other
/// posts is outside the loop and its images are lazy.
#[test]
fn images_of_a_feed_are_in_the_loop() {
    let theme = twentytwentyfive();
    let image = br#"<img width="600" height="400" src="http://example.test/a.jpg">"#;
    let filtered = |request: Request| {
        let renderer = Renderer::new(&theme, &DefaultInstall, &request);
        let loading = renderer.context.loading.clone();
        let first = crate::content_tags::wp_filter_content_tags(&DefaultInstall, &loading, image);
        let second = crate::content_tags::wp_filter_content_tags(&DefaultInstall, &loading, image);
        (
            String::from_utf8(first).unwrap(),
            String::from_utf8(second).unwrap(),
        )
    };
    let feed = filtered(Request {
        feed: true,
        ..Request::default()
    });
    assert!(feed.0.contains(r#"fetchpriority="high""#), "{}", feed.0);
    assert!(!feed.1.contains("fetchpriority"), "{}", feed.1);
    let archive = filtered(Request::default());
    assert!(archive.0.contains(r#"loading="lazy""#), "{}", archive.0);
}

fn render(theme: &Theme, markup: &str) -> String {
    String::from_utf8(render_content(
        theme,
        &DefaultInstall,
        &Request::default(),
        markup.as_bytes(),
    ))
    .unwrap()
}

#[test]
fn the_home_template_expands_parts_and_patterns() {
    let theme = twentytwentyfive();
    let (_, template) = theme.template(&["home".to_string()]).unwrap();
    let html = String::from_utf8(
        render_template(&theme, &DefaultInstall, &Request::default(), template).0,
    )
    .unwrap();
    assert!(html.starts_with(
        r##"<a class="skip-link screen-reader-text" id="wp-skip-link" href="#wp--skip-link--target">Skip to content</a><div class="wp-site-blocks"><header class="wp-block-template-part">"##
    ));
    assert!(html.contains(
        r#"<main id="wp--skip-link--target" class="wp-block-group has-global-padding is-layout-constrained wp-block-group-is-layout-constrained""#
    ));
    assert!(html.contains("<footer class=\"wp-block-template-part\">"));
    assert!(html.ends_with("</footer>\n</div>"));
    assert!(!html.contains("wp:pattern"));
    assert!(html.contains(
        r#"<p class="wp-block-site-title"><a href="http://example.test" target="_self" rel="home">HyScribe Default Install</a></p>"#
    ));
}

#[test]
fn template_parts() {
    let theme = theme(
        &[
            ("top", b"<p>top</p>"),
            ("plain", b"plain"),
            ("loop", b"<!-- wp:template-part {\"slug\":\"loop\"} /-->x"),
        ],
        &[],
    );
    assert_eq!(
        render(&theme, "<!-- wp:template-part {\"slug\":\"top\"} /-->"),
        "<header class=\"wp-block-template-part\"><p>top</p></header>"
    );
    assert_eq!(
        render(&theme, "<!-- wp:template-part {\"slug\":\"plain\"} /-->"),
        "<div class=\"wp-block-template-part\">plain</div>"
    );
    assert_eq!(
        render(
            &theme,
            "<!-- wp:template-part {\"slug\":\"plain\",\"tagName\":\"aside\"} /-->"
        ),
        "<aside class=\"wp-block-template-part\">plain</aside>"
    );
    // A tag tag_escape() would change falls back to the area's.
    assert_eq!(
        render(
            &theme,
            "<!-- wp:template-part {\"slug\":\"top\",\"tagName\":\"Div\"} /-->"
        ),
        "<header class=\"wp-block-template-part\"><p>top</p></header>"
    );
    assert_eq!(
        render(
            &theme,
            "<!-- wp:template-part {\"slug\":\"top\",\"tagName\":\"\"} /-->"
        ),
        "<header class=\"wp-block-template-part\"><p>top</p></header>"
    );
    // A part that includes itself stops at the second level.
    assert_eq!(
        render(&theme, "<!-- wp:template-part {\"slug\":\"loop\"} /-->"),
        "<div class=\"wp-block-template-part\">x</div>"
    );
    for missing in [
        "<!-- wp:template-part {\"slug\":\"none\"} /-->",
        "<!-- wp:template-part /-->",
        "<!-- wp:template-part {\"slug\":\"top\",\"theme\":\"other\"} /-->",
    ] {
        assert_eq!(render(&theme, missing), "", "{missing}");
    }
    assert!(
        render(
            &theme,
            "<!-- wp:template-part {\"slug\":\"top\",\"theme\":\"test\"} /-->"
        )
        .contains("top")
    );
}

/// [`DefaultInstall`] with the template parts of `shop`.
struct Shop;

impl Site for Shop {
    fn option(&self, name: &str) -> Option<Vec<u8>> {
        DefaultInstall.option(name)
    }
    fn home_url(&self) -> Vec<u8> {
        DefaultInstall.home_url()
    }
    fn post(&self, id: u64) -> Option<hyscribe_model::Post> {
        DefaultInstall.post(id)
    }
    fn post_terms(&self, id: u64, taxonomy: &str) -> Vec<hyscribe_model::Term> {
        DefaultInstall.post_terms(id, taxonomy)
    }
    fn post_meta(&self, id: u64, key: &str) -> Option<Vec<u8>> {
        DefaultInstall.post_meta(id, key)
    }
    fn query(&self, query: &hyscribe_model::PostQuery) -> Vec<hyscribe_model::Post> {
        DefaultInstall.query(query)
    }
    fn registered_parts(&self) -> Vec<hyscribe_model::block_templates::RegisteredPart> {
        let part = |slug: &str, content: &str| hyscribe_model::block_templates::RegisteredPart {
            plugin: "shop".into(),
            slug: slug.into(),
            content: content.into(),
            area: "header".into(),
            ..Default::default()
        };
        vec![
            part("cart", "<p>cart ]]> end</p>"),
            part(
                "outer",
                "o<!-- wp:template-part {\"slug\":\"cart\",\"theme\":\"shop/shop\"} /-->",
            ),
            part(
                "loop",
                "l<!-- wp:template-part {\"slug\":\"loop\",\"theme\":\"shop/shop\"} /-->",
            ),
            part("empty", ""),
        ]
    }
}

/// A block of a plugin's theme shows its part in a `div`, or the `tagName`
/// a tag; not the area's tag nor core's content filters, as a store
/// plugin's callback renders it. Another theme, the bare namespace, a slug
/// not registered and an empty part show nothing, and a part that includes
/// itself stops at the second level.
#[test]
fn a_plugins_template_part_is_rendered_where_its_theme_is_named() {
    let theme = theme(&[("cart", b"<p>mine</p>")], &[]);
    let render = |markup: &str| {
        let html = render_content(&theme, &Shop, &Request::default(), markup.as_bytes());
        String::from_utf8(html).unwrap()
    };
    let part = |slug: &str, theme: &str, extra: &str| {
        format!("<!-- wp:template-part {{\"slug\":\"{slug}\",\"theme\":\"{theme}\"{extra}}} /-->")
    };
    assert_eq!(
        render(&part("cart", "shop/shop", "")),
        "<div class=\"wp-block-template-part\"><p>cart ]]&gt; end</p></div>"
    );
    assert_eq!(
        render(&part("cart", "shop/shop", ",\"tagName\":\"section\"")),
        "<section class=\"wp-block-template-part\"><p>cart ]]&gt; end</p></section>"
    );
    for tag in ["Section", "", "bad tag"] {
        let extra = format!(",\"tagName\":\"{tag}\"");
        assert!(
            render(&part("cart", "shop/shop", &extra)).starts_with("<div "),
            "{tag}"
        );
    }
    assert_eq!(
        render(&part("outer", "shop/shop", "")),
        "<div class=\"wp-block-template-part\">o<div class=\"wp-block-template-part\"><p>cart ]]&gt; end</p></div></div>"
    );
    assert_eq!(
        render(&part("loop", "shop/shop", "")),
        "<div class=\"wp-block-template-part\">l</div>"
    );
    for nothing in [
        part("cart", "shop", ""),
        part("cart", "other/other", ""),
        part("none", "shop/shop", ""),
        part("empty", "shop/shop", ""),
        "<!-- wp:template-part {\"theme\":\"shop/shop\"} /-->".to_string(),
    ] {
        assert_eq!(render(&nothing), "", "{nothing}");
    }
    // The theme's own part of the slug is the theme's.
    assert!(render("<!-- wp:template-part {\"slug\":\"cart\"} /-->").contains("mine"));
}

#[test]
fn patterns() {
    let theme = theme(
        &[],
        &[
            ("a", "<!-- wp:pattern {\"slug\":\"b\"} /-->!"),
            ("b", "<p>b</p>"),
            ("self", "<!-- wp:pattern {\"slug\":\"self\"} /-->s"),
        ],
    );
    assert_eq!(
        render(&theme, "<!-- wp:pattern {\"slug\":\"a\"} /-->"),
        "<p>b</p>!"
    );
    assert_eq!(
        render(&theme, "<!-- wp:pattern {\"slug\":\"self\"} /-->"),
        "s"
    );
    assert_eq!(
        render(&theme, "<!-- wp:pattern {\"slug\":\"none\"} /-->"),
        ""
    );
    assert_eq!(render(&theme, "<!-- wp:pattern {\"slug\":1} /-->"), "");
}

#[test]
fn saved_markup_keeps_inner_blocks_in_place() {
    let theme = theme(&[], &[("p", "P")]);
    assert_eq!(
        render(
            &theme,
            "a<!-- wp:group --><div>1<!-- wp:pattern {\"slug\":\"p\"} /-->2</div><!-- /wp:group -->b"
        ),
        "a<div class=\"is-layout-flow wp-block-group-is-layout-flow\">1P2</div>b"
    );
    // More placeholders than inner blocks cannot come from the parser, but
    // must not panic.
    let mut odd = Block {
        name: Some("core/group".into()),
        attrs: Some(Vec::new()),
        inner_blocks: Vec::new(),
        inner_html: Vec::new(),
        inner_content: vec![None, Some(b"x".to_vec())],
    };
    let request = Request::default();
    let mut renderer = Renderer::new(&theme, &DefaultInstall, &request);
    assert_eq!(renderer.block(&odd), b"x");
    odd.attrs = None;
    assert_eq!(attr(&odd, "slug"), None);
}

#[test]
fn tag_names() {
    assert!(is_tag_name(b"header"));
    assert!(is_tag_name(b"my-tag_1:x"));
    for bad in [&b""[..], b"Header", b"a b", b"a>"] {
        assert!(!is_tag_name(bad), "{bad:?}");
    }
    assert_eq!(area_tag(b"footer"), b"footer");
    assert_eq!(area_tag(b"menu"), b"div");
}

#[test]
fn skip_links_follow_the_main_element() {
    assert_eq!(
        add_skip_link(b"<div>no main</div>".to_vec()),
        b"<div>no main</div>"
    );
    let linked = |html: &str| String::from_utf8(add_skip_link(html.as_bytes().to_vec())).unwrap();
    assert_eq!(
        linked(r#"<div><main id="top">x</main></div>"#),
        r##"<a class="skip-link screen-reader-text" id="wp-skip-link" href="#top">Skip to content</a><div><main id="top">x</main></div>"##
    );
    assert!(linked(r#"<main id="">x</main>"#).contains(r#"<main id="wp--skip-link--target">"#));
    assert!(linked(r#"<main id>x</main>"#).contains(r#"<main id="wp--skip-link--target">"#));
}

#[test]
fn template_filters_run_on_the_rendered_template() {
    struct Smiling;
    impl Site for Smiling {
        fn option(&self, name: &str) -> Option<Vec<u8>> {
            match name {
                "use_smilies" => Some(b"1".to_vec()),
                "siteurl" => Some(b"http://example.test".to_vec()),
                _ => None,
            }
        }
        fn home_url(&self) -> Vec<u8> {
            Vec::new()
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
    }
    let theme = twentytwentyfive();
    let html = |site: &dyn Site| {
        String::from_utf8(
            render_template(
                &theme,
                site,
                &Request::default(),
                b"<p>\"Hi\" :mrgreen: ]]></p>",
            )
            .0,
        )
        .unwrap()
    };
    assert_eq!(
        html(&Smiling),
        r#"<div class="wp-site-blocks"><p>&#8220;Hi&#8221; <img src="http://example.test/wp-includes/images/smilies/mrgreen.png" alt=":mrgreen:" class="wp-smiley" style="height: 1em; max-height: 1em;" /> ]]&gt;</p></div>"#
    );
    assert_eq!(
        html(&DefaultInstall),
        r#"<div class="wp-site-blocks"><p>&#8220;Hi&#8221; :mrgreen: ]]&gt;</p></div>"#
    );
}

#[test]
fn unregistered_blocks_render_their_markup() {
    let theme = twentytwentyfive();
    assert_eq!(
        render(
            &theme,
            "<!-- wp:my/block --><div>x</div><!-- /wp:my/block -->"
        ),
        "<div>x</div>"
    );
}

#[test]
fn layout_classes_go_on_the_inner_wrapper() {
    let theme = twentytwentyfive();
    let html = render(
        &theme,
        r#"<!-- wp:group {"layout":{"type":"flex"}} --><div class="wp-block-group"><div class="wp-block-group__inner-container"><!-- wp:paragraph --><p>x</p><!-- /wp:paragraph --></div></div><!-- /wp:group -->"#,
    );
    assert!(html.starts_with(r#"<div class="wp-block-group"><div class="wp-block-group__inner-container is-layout-flex "#), "{html}");
}

/// Both block filters run after core's support callbacks, `parentLayout` in
/// the parsed block below a layout; an answer that is not text is not taken.
#[test]
fn blocks_are_filtered_with_their_parsed_block() {
    let theme = twentytwentyfive();
    let markup = r#"<!-- wp:group {"layout":{"type":"flex"}} --><div class="wp-block-group"><!-- wp:paragraph --><p>x</p><!-- /wp:paragraph --></div><!-- /wp:group -->freeform"#;
    let answers = [(
        "render_block_core/paragraph",
        Value::String(b"<p>y</p>".to_vec()),
    )];
    let (html, fired) = hyscribe_testkit::hooks::recorded(&answers, || render(&theme, markup));
    // Core's paragraph class comes after an extension at 10 here, as the
    // recorder runs core's callbacks last.
    assert!(
        html.contains("<p class=\"wp-block-paragraph\">y</p></div>freeform"),
        "{html}"
    );
    let hooks: Vec<&str> = fired.iter().map(|(hook, ..)| hook.as_str()).collect();
    // `render_block_data` and `render_block_context` run for every block,
    // before its filters.
    let expected = [
        "render_block_data",
        "render_block_context",
        "render_block_data",
        "render_block_context",
        "render_block",
        "render_block_core/paragraph",
        "render_block",
        "render_block_core/group",
        "render_block_data",
        "render_block_context",
        "render_block",
        "render_block_",
    ];
    assert_eq!(
        hooks
            .iter()
            .filter(|hook| hook.starts_with("render_block"))
            .copied()
            .collect::<Vec<_>>(),
        expected
    );
    let (_, value, args) = fired
        .iter()
        .find(|(hook, ..)| hook == "render_block")
        .unwrap();
    assert_eq!(value, &Value::String(b"<p>x</p>".to_vec()));
    let layout = args[0]
        .get_str("parentLayout")
        .and_then(|layout| layout.get_str("type"));
    assert_eq!(layout, Some(&Value::String(b"flex".to_vec())));
    let group = fired
        .iter()
        .find(|(hook, ..)| hook == "render_block_core/group")
        .unwrap();
    assert_eq!(group.2[0].get_str("parentLayout"), None);
    assert!(
        group
            .1
            .to_php_string()
            .starts_with(b"<div class=\"wp-block-group is-layout-flex")
    );
    let answers = [("render_block", Value::Int(1))];
    let (kept, _) = hyscribe_testkit::hooks::recorded(&answers, || render(&theme, markup));
    assert_eq!(kept, render(&theme, markup));
}

/// HTTP requests render on 2 MiB worker stacks.
#[test]
fn the_deepest_blocks_fit_a_worker_stack() {
    let depth = crate::blocks::MAX_BLOCK_DEPTH;
    let markup = [
        r#"<!-- wp:group {"layout":{"type":"constrained"}} --><div class="wp-block-group">"#
            .repeat(depth),
        "</div><!-- /wp:group -->".repeat(depth),
    ]
    .concat();
    let html = std::thread::Builder::new()
        .stack_size(2 << 20)
        .spawn(move || render(&twentytwentyfive(), &markup))
        .unwrap()
        .join()
        .unwrap();
    assert_eq!(html.matches("<div class=\"wp-block-group").count(), depth);
}

/// Published synced patterns, each as deep as the parser allows with the
/// next pattern at the bottom, without end.
struct PatternChain;

impl Site for PatternChain {
    fn option(&self, _: &str) -> Option<Vec<u8>> {
        None
    }

    fn home_url(&self) -> Vec<u8> {
        b"http://example.test".to_vec()
    }

    fn post(&self, id: u64) -> Option<hyscribe_model::Post> {
        let depth = crate::blocks::MAX_BLOCK_DEPTH - 1;
        let content = [
            "<!-- wp:group --><div class=\"wp-block-group\">".repeat(depth),
            format!("<!-- wp:block {{\"ref\":{}}} /-->", id + 1),
            "</div><!-- /wp:group -->".repeat(depth),
        ]
        .concat();
        Some(hyscribe_model::Post {
            id,
            post_type: "wp_block".into(),
            status: "publish".into(),
            content: content.into_bytes(),
            ..Default::default()
        })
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
}

/// Every parse starts its own nesting count, so rendering counts the
/// blocks it is inside across synced patterns, post content and template
/// parts, and renders nothing past [`MAX_RENDER_DEPTH`].
#[test]
fn chained_patterns_stop_at_the_render_depth() {
    let html = std::thread::Builder::new()
        .stack_size(2 << 20)
        .spawn(|| {
            let html = render_content(
                &twentytwentyfive(),
                &PatternChain,
                &Request::default(),
                br#"<!-- wp:block {"ref":1} /-->"#,
            );
            String::from_utf8(html).unwrap()
        })
        .unwrap()
        .join()
        .unwrap();
    // Each pattern's groups, and the pattern blocks themselves, which
    // render no wrapper of their own.
    let groups = MAX_RENDER_DEPTH - MAX_RENDER_DEPTH / crate::blocks::MAX_BLOCK_DEPTH;
    assert_eq!(html.matches("<div class=\"wp-block-group").count(), groups);
}

/// Patterns that hold two of the next grow twofold each: what one rendering
/// inserts is bounded.
#[test]
fn patterns_inserted_are_bounded_in_size() {
    let mut theme = twentytwentyfive();
    let half = MOST_INSERTED / 2;
    theme.patterns.insert(b"t/half".to_vec(), vec![b'a'; half]);
    theme.patterns.insert(b"t/one".to_vec(), b"b".to_vec());
    let block = |slug: &str| format!("<!-- wp:pattern {{\"slug\":\"t/{slug}\"}} /-->");
    let markup = [block("half"), block("half"), block("one")].concat();
    let html = render(&theme, &markup);
    assert_eq!(html.matches('a').count(), MOST_INSERTED);
    assert!(!html.contains('b'));
    let markup = [block("half"), block("one"), block("half"), block("one")].concat();
    let html = render(&theme, &markup);
    assert_eq!(html.matches('a').count(), half);
    assert_eq!(html.matches('b').count(), 2);
}

/// The depth counts blocks rendered inside others, not blocks rendered
/// before: a page of more blocks side by side renders them all.
#[test]
fn blocks_side_by_side_do_not_count_as_depth() {
    let blocks = MAX_RENDER_DEPTH + 1;
    let markup =
        "<!-- wp:group --><div class=\"wp-block-group\"></div><!-- /wp:group -->".repeat(blocks);
    let html = render(&twentytwentyfive(), &markup);
    assert_eq!(html.matches("<div class=\"wp-block-group").count(), blocks);
}

#[test]
fn replacing_nothing_keeps_the_subject() {
    assert_eq!(replace(b"abc", b"", b"x"), b"abc");
}

#[test]
fn sites_without_user_data_have_no_users() {
    assert_eq!(DefaultInstall.user(1), None);
    let post = hyscribe_model::Post::default();
    assert_eq!(
        DefaultInstall.adjacent_post(&post, true, None, &[], &[]),
        None
    );
    assert_eq!(
        DefaultInstall.comments(1),
        [] as [hyscribe_model::Comment; 0]
    );
    // Nor anyone who may read what is not public or edit a post.
    assert!(!DefaultInstall.can_read_post(1) && !DefaultInstall.can_edit_post(1));
}

/// Every case of `reference/details/golden.sh`: images of a details block
/// shown closed load with low priority.
#[test]
fn details_images_match_php() {
    let theme = crate::theme::twentytwentyfive();
    let request = crate::site::Request::default();
    let site = crate::fixture::DefaultInstall {
        home: b"http://127.0.0.1:8081".to_vec(),
    };
    let golden = include_str!("../../tests/golden/details.tsv");
    for line in golden.lines() {
        let (markup, php) = line.split_once('\t').unwrap();
        let (markup, php) = (
            hyscribe_testkit::unhex(markup),
            hyscribe_testkit::unhex(php),
        );
        let ours = Renderer::new(&theme, &site, &request).render(&markup);
        assert_eq!(
            String::from_utf8_lossy(&ours),
            String::from_utf8_lossy(&php),
            "{}",
            String::from_utf8_lossy(&markup)
        );
    }
    assert_eq!(golden.lines().count(), 7);
}

/// Every case of `reference/widget-group/golden.sh`: the title, then the
/// inner blocks without the group's own markup.
#[test]
fn widget_groups_match_php() {
    let theme = crate::theme::twentytwentyfive();
    let request = crate::site::Request::default();
    let site = crate::fixture::DefaultInstall {
        home: b"http://127.0.0.1:8081".to_vec(),
    };
    let golden = include_str!("../../tests/golden/widget-group.tsv");
    for line in golden.lines() {
        let (markup, php) = line.split_once('\t').unwrap();
        let (markup, php) = (
            hyscribe_testkit::unhex(markup),
            hyscribe_testkit::unhex(php),
        );
        let ours = Renderer::new(&theme, &site, &request).render(&markup);
        assert_eq!(
            String::from_utf8_lossy(&ours),
            String::from_utf8_lossy(&php),
            "{}",
            String::from_utf8_lossy(&markup)
        );
    }
    assert_eq!(golden.lines().count(), 6);
}

/// Every case of `reference/synced-pattern/golden.sh`, over the patterns
/// it inserted and rolled back.
#[test]
fn synced_patterns_match_php() {
    let golden = include_str!("../../tests/golden/synced-pattern.tsv");
    let mut site = crate::fixture::site(vec![]);
    let mut cases = Vec::new();
    for line in golden.lines() {
        let fields: Vec<&str> = line.split('\t').collect();
        if fields[0] == "post" {
            site.posts.push(hyscribe_model::Post {
                id: fields[1].parse().unwrap(),
                post_type: fields[2].into(),
                status: fields[3].into(),
                password: hyscribe_testkit::unhex(fields[4]),
                content: hyscribe_testkit::unhex(fields[5]),
                ..Default::default()
            });
        } else {
            cases.push((
                hyscribe_testkit::unhex(fields[1]),
                hyscribe_testkit::unhex(fields[2]),
            ));
        }
    }
    let theme = crate::theme::twentytwentyfive();
    let request = crate::site::Request::default();
    for (markup, php) in &cases {
        let ours = render_content(&theme, &site, &request, markup);
        assert_eq!(
            String::from_utf8_lossy(&ours),
            String::from_utf8_lossy(php),
            "{}",
            String::from_utf8_lossy(markup)
        );
    }
    assert_eq!(cases.len(), 13);
}

/// An empty template renders nothing and enqueues no skip link, as the
/// blank page of `reference/pages/golden.sh site-edits` shows.
#[test]
fn empty_templates_render_nothing() {
    let theme = twentytwentyfive();
    let site = crate::fixture::DefaultInstall { home: Vec::new() };
    let request = Request::default();
    for template in [&b""[..], b"0"] {
        let (html, assets) = render_template(&theme, &site, &request, template);
        assert_eq!(html, [] as [u8; 0]);
        let head = crate::head::wp_head(
            &theme,
            &site,
            &request,
            &assets,
            &crate::head::DocumentTitle::of_site("T"),
        );
        assert!(!String::from_utf8(head).unwrap().contains("skip-link"));
    }
    let (_, assets) = render_template(&theme, &site, &request, b"<p>x</p>");
    let head = crate::head::wp_head(
        &theme,
        &site,
        &request,
        &assets,
        &crate::head::DocumentTitle::of_site("T"),
    );
    assert!(String::from_utf8(head).unwrap().contains("skip-link"));
}

/// A block with `fitText` gets the class and directives that size its text
/// and enqueues the script module; one that is already interactive keeps its
/// namespace, an empty one stays empty, and a block without it is untouched.
#[test]
fn fit_text_marks_the_first_tag() {
    let theme = twentytwentyfive();
    let request = Request::default();
    let mut renderer = Renderer::new(&theme, &DefaultInstall, &request);
    let html = renderer.render(
        b"<!-- wp:heading {\"fitText\":true} --><h2 class=\"wp-block-heading\">Hi</h2><!-- /wp:heading -->",
    );
    let html = String::from_utf8(html).unwrap();
    assert_eq!(
        html,
        "<h2 data-wp-context---core-fit-text=\"core/fit-text::{&quot;fontSize&quot;:&quot;&quot;}\" data-wp-init---core-fit-text=\"core/fit-text::callbacks.init\" data-wp-interactive data-wp-style--font-size=\"core/fit-text::context.fontSize\" class=\"wp-block-heading has-fit-text\">Hi</h2>"
    );
    assert_eq!(
        renderer.assets.modules,
        ["@wordpress/block-editor/utils/fit-text-frontend"]
    );
    let kept = render(
        &theme,
        "<!-- wp:heading {\"fitText\":true} --><h2 data-wp-interactive=\"x/y\">Hi</h2><!-- /wp:heading -->",
    );
    assert!(kept.contains("data-wp-interactive=\"x/y\""));
    assert!(kept.contains("has-fit-text"));
    let valued = render(
        &theme,
        "<!-- wp:heading {\"fitText\":true} --><h2 data-wp-interactive>Hi</h2><!-- /wp:heading -->",
    );
    assert_eq!(valued.matches("data-wp-interactive").count(), 1);
    let empty = render(&theme, "<!-- wp:heading {\"fitText\":true} /-->");
    assert!(empty.is_empty());
    // Output with no tag has nothing to mark.
    let bare = render(
        &theme,
        "<!-- wp:heading {\"fitText\":true} -->Hi<!-- /wp:heading -->",
    );
    assert!(!bare.contains("has-fit-text"), "{bare}");
    let off = render(
        &theme,
        "<!-- wp:heading {\"fitText\":false} --><h2>Hi</h2><!-- /wp:heading -->",
    );
    assert_eq!(off, "<h2 class=\"wp-block-heading\">Hi</h2>");
}

/// A comments block that its callback alone decides renders none of its
/// inner blocks, so they take nothing from the page (here, an id).
#[test]
fn a_comments_block_without_comments_skips_its_inner_blocks() {
    let theme = twentytwentyfive();
    let request = Request::default();
    let markup = b"<!-- wp:comments --><div class=\"wp-block-comments\"><!-- wp:search /--></div><!-- /wp:comments -->";
    let mut renderer = Renderer::new(&theme, &DefaultInstall, &request);
    assert!(renderer.render(markup).is_empty());
    assert_eq!(renderer.unique_id, 0);
    let legacy = b"<!-- wp:comments {\"legacy\":true} --><div class=\"wp-block-comments\"><!-- wp:search /--></div><!-- /wp:comments -->";
    let mut renderer = Renderer::new(&theme, &DefaultInstall, &request);
    renderer.render(legacy);
    assert_eq!(renderer.unique_id, 0);
}

/// A block with a position the theme allows gets a container class counted
/// with the page's unique IDs.
#[test]
fn a_position_gets_a_container_class() {
    let user = br#"{"version":3,"isGlobalStylesUserThemeJSON":true,"settings":{"position":{"sticky":true}}}"#;
    let theme = crate::theme::twentytwentyfive_with(user, &[]);
    let request = Request::default();
    let mut renderer = Renderer::new(&theme, &DefaultInstall, &request);
    renderer.unique_id = 7;
    let html = renderer.render(
        b"<!-- wp:group {\"style\":{\"position\":{\"type\":\"sticky\",\"top\":\"0px\"}}} --><div class=\"wp-block-group\"></div><!-- /wp:group -->",
    );
    let html = String::from_utf8(html).unwrap();
    assert!(html.contains("is-position-sticky"), "{html}");
    assert!(html.contains("wp-container-8"), "{html}");
    assert_eq!(renderer.unique_id, 8);
}

/// A theme pattern is handed to the hooks with the properties its file gave.
#[test]
fn a_registered_pattern_keeps_its_properties() {
    let key = |name: &str| Key::String(name.as_bytes().to_vec());
    let text = |value: &str| Value::String(value.as_bytes().to_vec());
    let entry = Value::Array(vec![
        (key("title"), text("Hero")),
        (key("name"), text("stale")),
        (key("content"), text("old")),
    ]);
    let registered = registered_pattern(Some(&entry), b"t/hero", b"new");
    assert_eq!(registered.get_str("name"), Some(&text("t/hero")));
    assert_eq!(registered.get_str("title"), Some(&text("Hero")));
    assert_eq!(registered.get_str("content"), Some(&text("new")));
    assert_eq!(registered.as_array().unwrap().len(), 3);
    let bare = registered_pattern(None, b"t/hero", b"new");
    assert_eq!(bare.as_array().unwrap().len(), 2);
}

/// A site whose extension derives its state from the element's `id`.
struct Deriving;

impl crate::site::Site for Deriving {
    fn option(&self, _: &str) -> Option<Vec<u8>> {
        None
    }

    fn home_url(&self) -> Vec<u8> {
        Vec::new()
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

    fn extension_interactivity(&self) -> crate::site::Interactivity {
        let own = (
            Key::String(b"own".to_vec()),
            crate::interactivity::closure(),
        );
        crate::site::Interactivity {
            state: vec![(Key::String(b"x/store".to_vec()), Value::Array(vec![own]))].into(),
            config: Arc::default(),
        }
    }

    fn extension_derived(&self, asked: &Derived<'_>) -> Option<Value> {
        asked.element.get_path(&["attributes", "id"]).cloned()
    }
}

/// The state an extension derives is asked of the site as a block with
/// `supports.interactivity` renders, and listed for the browser.
#[test]
fn a_block_s_derived_state_is_the_site_s() {
    let (theme, request) = (twentytwentyfive(), Request::default());
    let mut renderer = Renderer::new(&theme, &Deriving, &request);
    let markup = br#"<!-- wp:accordion --><div data-wp-interactive="x/store"><b id="a" data-wp-text="state.own">z</b></div><!-- /wp:accordion -->"#;
    let html = String::from_utf8(renderer.render(markup)).unwrap();
    assert!(html.contains(r#"data-wp-text="state.own">a</b>"#), "{html}");
    let listed = hyscribe_phpser::json_encode(&Value::Array(renderer.assets.derived)).unwrap();
    assert_eq!(listed, br#"{"x\/store":["state.own"]}"#);
}

/// Styles enqueued while a template renders, handed over once, and when it
/// started and ended.
#[derive(Default)]
struct Enqueuing {
    styles: std::cell::RefCell<Vec<String>>,
    phases: std::cell::RefCell<Vec<bool>>,
}

impl Site for Enqueuing {
    fn option(&self, name: &str) -> Option<Vec<u8>> {
        DefaultInstall.option(name)
    }

    fn home_url(&self) -> Vec<u8> {
        DefaultInstall.home_url()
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

    fn template_phase(&self, running: bool) {
        self.phases.borrow_mut().push(running);
    }

    fn rendered_styles(&self) -> Vec<String> {
        self.styles.take()
    }
}

/// What the extensions enqueue while a template renders is among its styles,
/// where it was enqueued and once.
#[test]
fn styles_enqueued_in_a_template_are_queued() {
    let site = Enqueuing::default();
    let theme = twentytwentyfive();
    let request = Request::default();
    let mut renderer = Renderer::new(&theme, &site, &request);
    site.styles.replace(vec!["one".into(), "two".into()]);
    renderer.enqueue_style("block");
    site.styles.replace(vec!["two".into(), "three".into()]);
    renderer.queue_rendered();
    assert_eq!(renderer.assets.styles, ["one", "two", "block", "three"]);
    site.styles.replace(vec!["last".into()]);
    let (_, assets) = render_template(&theme, &site, &request, b"<p>x</p>");
    assert_eq!(assets.styles, ["last"]);
    assert_eq!(site.phases.take(), [true, false]);
}

/// A block with fit text keeps the static font size of its markup, which
/// the script sizes, while another block's custom size becomes the fluid
/// one of the theme.
#[test]
fn fit_text_keeps_the_static_font_size() {
    let theme = twentytwentyfive();
    let heading = |attrs: &str| {
        render(
            &theme,
            &format!(
                "<!-- wp:heading {{{attrs}\"style\":{{\"typography\":{{\"fontSize\":\"2.5rem\"}}}}}} --><h2 class=\"wp-block-heading\" style=\"font-size:2.5rem\">Hi</h2><!-- /wp:heading -->"
            ),
        )
    };
    let fits = heading("\"fitText\":true,");
    assert!(fits.contains("font-size:2.5rem\""), "{fits}");
    assert!(!fits.contains("clamp("), "{fits}");
    let fluid = heading("");
    assert!(fluid.contains("font-size:clamp("), "{fluid}");
    assert!(!fluid.contains("font-size:2.5rem"), "{fluid}");
}
