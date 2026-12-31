// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;

/// The fixture child of Twenty Twenty-Five (10.3), which these tests have
/// built in.
const CHILD: &str = "hyscribe-fixture-child";

#[test]
fn twentytwentyfive_is_built_in() {
    let theme = twentytwentyfive();
    assert_eq!(theme.slug(), "twentytwentyfive");
    let candidates = |slugs: &[&str]| slugs.iter().map(ToString::to_string).collect::<Vec<_>>();
    let (slug, content) = theme
        .template(&candidates(&["front-page", "home", "index"]))
        .unwrap();
    assert_eq!(slug, "home");
    assert!(content.starts_with(b"<!-- wp:template-part {\"slug\":\"header\"} /-->"));
    assert_eq!(
        theme
            .template(&candidates(&["single-post-x", "single"]))
            .unwrap()
            .0,
        "single"
    );
    assert!(theme.template(&candidates(&["nothing"])).is_none());

    let (header, area) = theme.part(b"header").unwrap();
    assert!(header.starts_with(b"<!-- wp:pattern"));
    assert_eq!(area, b"header");
    assert_eq!(theme.part(b"footer").unwrap().1, b"footer");
    assert_eq!(theme.part(b"sidebar").unwrap().1, b"uncategorized");
    assert!(theme.part(b"missing").is_none());
    assert!(theme.part(b"\xff").is_none());

    let query_loop = theme
        .pattern(b"twentytwentyfive/template-query-loop")
        .unwrap();
    assert!(query_loop.starts_with(b"<!-- wp:query"));
    assert!(theme.pattern(b"twentytwentyfive/missing").is_none());
}

#[test]
fn pattern_urls_move_to_the_site() {
    let exported =
        br#"<img src="http://127.0.0.1:8081/wp-content/themes/t/a.webp"> http://127.0.0.1:8081/o"#;
    let moved = under_site(exported, b"https://wp.test/sub");
    let expected =
        br#"<img src="https://wp.test/sub/wp-content/themes/t/a.webp"> http://127.0.0.1:8081/o"#;
    assert_eq!(moved, expected);
}

/// The entries of the JSON list `json`.
fn list(json: &[u8]) -> Vec<(Key, Value)> {
    json_decode(json).unwrap().as_array().unwrap().to_vec()
}

#[test]
fn malformed_theme_data_is_empty() {
    assert!(part_areas(&[]).is_empty());
    let parts = list(b"[1,{\"name\":\"x\"},{\"area\":\"y\"},{\"name\":\"a\",\"area\":\"b\"}]");
    assert_eq!(part_areas(&parts).len(), 1);
    assert!(patterns(b"[").is_empty());
    assert_eq!(
        patterns(b"{\"a\":{\"content\":\"x\"},\"b\":{\"title\":\"no content\"},\"c\":3,\"7\":{\"content\":\"y\"}}").len(),
        1
    );
}

#[test]
fn every_part_has_a_known_area() {
    let theme = twentytwentyfive();
    for slug in theme.parts.keys() {
        let (_, area) = theme.part(slug.as_bytes()).unwrap();
        assert!(
            [&b"header"[..], b"footer", b"uncategorized"].contains(&area),
            "{slug}"
        );
    }
}

#[test]
fn malformed_theme_data_is_skipped() {
    assert_eq!(
        registered_blocks(b"[[1, 2], [\"core/x\", \"no json\"]]"),
        [] as [hyscribe_theme_json::BlockType; 0]
    );
    assert_eq!(
        registered_blocks(b"[[\"core/x\"]]"),
        [] as [hyscribe_theme_json::BlockType; 0]
    );
    assert_eq!(style_partials(b"{\"0\": \"x\", \"a.json\": 3}"), []);
    assert_eq!(
        block_styles(br#"{"block_styles": [1, ["core/x"], ["core/x", {}], ["core/list", {"name": "checkmark-list"}], ["core/quote", {"name": "q", "inline_style": "q{}"}]]}"#),
        [
            ("core/list".into(), "checkmark-list".into(), String::new()),
            ("core/quote".into(), "q".into(), "q{}".into())
        ]
    );
}

#[test]
fn style_partials_reach_the_global_styles() {
    // The theme's section styles register block style variations.
    let global = twentytwentyfive().global;
    assert!(
        global
            .block_style("core/columns", &["variations", "section-1"])
            .is_some()
    );
}

/// The theme's style variations, sanitized, and its own global styles.
#[test]
fn style_variations_are_read() {
    let theme = twentytwentyfive();
    let titles: Vec<Vec<u8>> = theme
        .style_variations()
        .iter()
        .map(|variation| variation.get_str("title").unwrap().to_php_string())
        .collect();
    assert_eq!(titles.len(), 23);
    assert_eq!(titles[0], b"Evening");
    assert!(std::ptr::eq(theme.global_styles(), &*theme.global));
    // Built once per theme: the same slice answers every call.
    assert!(std::ptr::eq(
        theme.style_variations(),
        theme.style_variations()
    ));
    assert!(std::ptr::eq(theme.raw_variations(), theme.raw_variations()));
}

/// `get_file_data()` reads `Version` from `style.css`, case-insensitively
/// and after comment markers.
#[test]
fn reads_the_style_header() {
    let theme = twentytwentyfive();
    assert_eq!(header(theme.style_css(), "Version"), "1.6");
    assert_eq!(
        header("/*\n * version:  2.0 \nText: x\n*/", "Version"),
        "2.0"
    );
    assert_eq!(header("Theme Name: x", "Version"), "");
}

/// The theme's files as exported, and none of the port's own data.
#[test]
fn twentytwentyfive_files_are_built_in() {
    assert_eq!(
        theme_file("twentytwentyfive", "style.css"),
        Some((
            "text/css",
            &include_bytes!("../../../../themes/twentytwentyfive/style.css")[..]
        ))
    );
    assert_eq!(
        theme_file(
            "twentytwentyfive",
            "assets/fonts/manrope/Manrope-VariableFont_wght.woff2",
        )
        .map(|(content_type, bytes)| (content_type, bytes.len())),
        Some(("font/woff2", 53600))
    );
    for path in [
        "patterns.json",
        "styles.json",
        "registered.json",
        "functions.php",
        "nope.css",
    ] {
        assert_eq!(theme_file("twentytwentyfive", path), None, "{path}");
    }
}

#[test]
fn the_theme_is_named_by_its_header() {
    assert_eq!(twentytwentyfive().name(), "Twenty Twenty-Five");
}

/// `functions.php`'s post formats.
#[test]
fn post_formats_are_the_theme_s() {
    let theme = twentytwentyfive();
    let formats = theme.post_formats();
    assert_eq!(formats.first(), Some(&"aside"));
    assert_eq!(formats.len(), 9);
}

/// The lists of `theme.json`, as the templates' REST routes read them.
#[test]
fn theme_json_lists_are_read() {
    let theme = twentytwentyfive();
    let custom = theme.theme_json_list("customTemplates");
    let name = Value::String(b"page-no-title".to_vec());
    assert_eq!(custom.len(), 1);
    assert_eq!(custom[0].get_str("name"), Some(&name));
    assert_eq!(theme.theme_json_list("templateParts").len(), 7);
    assert_eq!(
        theme.theme_json_list("nope"),
        [] as [hyscribe_phpser::Value; 0]
    );
}

#[test]
fn page_templates_are_the_custom_ones_for_the_type() {
    let theme = twentytwentyfive();
    let no_title = ("page-no-title".to_string(), "Page No Title".to_string());
    assert_eq!(theme.page_templates("page"), vec![no_title]);
    assert_eq!(theme.page_templates("post"), [] as [(String, String); 0]);
    // Templates naming no post types are for pages and need a name, titled by
    // it if they have no title; the last of a title is kept, numbers sorted as numbers.
    let json = list(br#"[{"name":"z","title":"Zed"},{"name":"a","title":"Ay","postTypes":["post","page"]},{"name":"x"},{"title":"No name"},{"name":"t10","title":"10"},{"name":"old","title":"9"},{"name":"t9","title":"9"}]"#);
    let pairs = |list: &[(&str, &str)]| -> Vec<(String, String)> {
        list.iter()
            .map(|(a, b)| ((*a).into(), (*b).into()))
            .collect()
    };
    assert_eq!(
        custom_templates(&json, "page"),
        pairs(&[
            ("t9", "9"),
            ("t10", "10"),
            ("a", "Ay"),
            ("z", "Zed"),
            ("x", "x")
        ])
    );
    assert_eq!(custom_templates(&json, "post"), pairs(&[("a", "Ay")]));
    assert_eq!(custom_templates(&[], "page"), [] as [(String, String); 0]);
}

/// Every embedded theme is a theme of the folders of `themes/`, and an
/// unknown stylesheet falls back to the default as WordPress does.
#[test]
fn themes_are_chosen_by_slug() {
    let slugs: Vec<&str> = slugs().collect();
    assert_eq!(
        slugs,
        [
            "ipsum",
            "twentytwentyfive",
            "twentytwentyfour",
            "twentytwentythree",
            "twentytwentytwo",
            CHILD
        ]
    );
    for slug in &slugs {
        assert_eq!(resolve(slug), *slug);
        let theme = load(slug, None);
        assert_eq!(theme.slug(), *slug);
        assert!(theme.template(&["index".to_string()]).is_some(), "{slug}");
        assert!(theme.part(b"header").is_some(), "{slug}");
    }
    assert_eq!(resolve("nope"), DEFAULT);
    assert_eq!(load("nope", None).slug(), DEFAULT);
    assert_eq!(load("twentytwentyfour", None).name(), "Twenty Twenty-Four");
    assert_eq!(
        load("twentytwentythree", None).name(),
        "Twenty Twenty-Three"
    );
    assert_eq!(load("twentytwentytwo", None).name(), "Twenty Twenty-Two");
    assert_eq!(theme_file("nope", "style.css"), None);
    assert!(theme_file("twentytwentyfour", "style.css").is_some());
    assert_eq!(theme_file("twentytwentyfour", "patterns.json"), None);
}

/// The stylesheets a theme enqueues come from its export: Twenty
/// Twenty-Five's own on every page, Twenty Twenty-Four's for the button
/// block, Twenty Twenty-Three's none.
#[test]
fn the_themes_enqueued_stylesheets_are_read() {
    let five = twentytwentyfive();
    assert_eq!(five.styles.len(), 1);
    assert_eq!(five.styles[0].block, None);
    assert_eq!(five.styles[0].handle, "twentytwentyfive-style");
    assert_eq!(five.styles[0].src, "style.min.css");
    assert_eq!(five.styles[0].version.as_deref(), Some("1.6"));
    assert_eq!(
        five.styles[0].css.len(),
        include_str!("../../../../themes/twentytwentyfive/style.min.css").len()
    );

    let four = load("twentytwentyfour", None);
    assert_eq!(four.styles.len(), 1);
    assert_eq!(four.styles[0].block.as_deref(), Some("core/button"));
    assert_eq!(four.styles[0].src, "assets/css/button-outline.css");
    assert!(four.styles[0].css.contains(".is-style-outline"));
    assert_eq!(
        four.style_handles["core/button"],
        ["wp-block-button", "twentytwentyfour-button-style-outline"]
    );
    assert_eq!(five.style_handles["core/button"], ["wp-block-button"]);
    // The query block's handle is enqueued by an interactive query only.
    assert_eq!(five.style_handles["core/query"], [] as [String; 0]);
    assert!(load("twentytwentythree", None).styles.is_empty());
    // Theme support for wp-block-styles adds every core block's -theme handle.
    assert_eq!(
        load("twentytwentytwo", None).style_handles["core/group"],
        ["wp-block-group", "wp-block-group-theme"]
    );
    assert!(block_styles_support(br#"{"block_styles_support":true}"#));
    assert!(!block_styles_support(br#"{"block_styles_support":false}"#));
    assert!(!block_styles_support(b"{}"));
    // A pinned theme, with the stylesheet its functions.php enqueues.
    let two = load("twentytwentytwo", None);
    assert_eq!(two.styles.len(), 1);
    assert_eq!(two.styles[0].block, None);
    assert_eq!(two.styles[0].handle, "twentytwentytwo-style");
    assert_eq!(two.styles[0].src, "style.min.css");
    assert_eq!(two.styles[0].version.as_deref(), Some("2.2"));
}

/// Post formats come from the export, only the known ones, in WordPress's
/// order.
#[test]
fn post_formats_are_exported() {
    assert_eq!(
        load("twentytwentyfour", None).post_formats(),
        [] as [&str; 0]
    );
    let listed = br#"{"post_formats":["video","bogus","aside",7]}"#;
    assert_eq!(post_formats(listed), ["aside", "video"]);
    assert_eq!(post_formats(b"{}"), [] as [&str; 0]);
}

/// An export with a style missing its handle or source skips it, and one
/// whose file is not in the theme has no CSS.
#[test]
fn malformed_enqueued_styles_are_skipped() {
    static DATA: Data = Data {
        slug: "t",
        files: &[],
        patterns: b"",
        styles: b"",
        registered: br#"{"styles":[{"src":"a.css"},{"handle":"h"},{"handle":"x","src":"gone.css","block":null,"ver":false}]}"#,
    };
    let styles = own_styles(&DATA, None);
    assert_eq!(styles.len(), 1);
    assert_eq!((styles[0].handle.as_str(), styles[0].css), ("x", ""));
    assert_eq!((&styles[0].block, &styles[0].version), (&None, &None));
}

/// A theme folder lists the files of its folder with the extension, and
/// nothing named alike.
#[test]
fn a_folder_lists_its_own_files() {
    let data = Data {
        slug: "t",
        files: &[
            ("templates/a.html", "text/html", b"a"),
            ("templates/b.txt", "text/plain", b"b"),
            ("templatesx/c.html", "text/html", b"c"),
            ("templates", "", b"d"),
        ],
        patterns: b"",
        registered: b"",
        styles: b"",
    };
    let found: Vec<_> = data.folder("templates", ".html").collect();
    assert_eq!(found, [("a", &b"a"[..])]);
}

/// A theme's exported patterns: its own by slug, none for another's.
#[test]
fn patterns_are_looked_up_by_slug() {
    let four = load("twentytwentyfour", None);
    let entry = four.pattern_entry(b"twentytwentyfour/banner-hero").unwrap();
    let title = entry.get_str("title").map(Value::to_php_string);
    assert_eq!(title.unwrap(), b"Hero");
    assert!(four.pattern_entry(b"twentytwentyfive/header").is_none());
}

/// The Themes screen's entry of an embedded theme, and none for another.
#[test]
fn the_themes_screen_lists_embedded_themes() {
    let entry = screen_entry("twentytwentyfour").unwrap();
    let name = entry.get_str("name").map(Value::to_php_string);
    assert_eq!(name.unwrap(), b"Twenty Twenty-Four");
    assert!(screen_entry("gone").is_none());
}

/// The themes route's fields of an embedded theme, and none for another.
#[test]
fn the_themes_route_has_the_fields_of_embedded_themes() {
    let entry = rest_entry("twentytwentyfour").unwrap();
    let stylesheet = entry
        .iter()
        .find(|(key, _)| key.to_php_string() == b"stylesheet");
    assert_eq!(stylesheet.unwrap().1.to_php_string(), b"twentytwentyfour");
    assert!(rest_entry("gone").is_none());
}

/// The block styles a theme's own stylesheets enqueue in the editor, and
/// whether it adds an editor stylesheet, as its registered data says.
#[test]
fn the_editor_s_own_styles_follow_the_theme() {
    let four = load("twentytwentyfour", None);
    let styles = four.editor_styles();
    let (handle, src, version) = styles.first().unwrap();
    assert_eq!(*handle, "twentytwentyfour-button-style-outline");
    assert_eq!(
        src,
        "/wp-content/themes/twentytwentyfour/assets/css/button-outline.css"
    );
    assert_eq!(*version, "1.7");
    assert!(four.editor_style_files().is_empty());
    assert_eq!(
        load("twentytwentyfive", None).editor_style_files(),
        ["assets/css/editor-style.css"]
    );
    assert_eq!(
        load("twentytwentythree", None).editor_styles(),
        [] as [(&str, String, &str); 0]
    );
}

/// A child theme has only its own files, and its parent's are the ones it
/// has no file of the same name for.
#[test]
fn a_child_theme_finds_its_files_then_its_parent_s() {
    let child = load(CHILD, None);
    assert_eq!(
        (child.slug(), child.template_slug()),
        (CHILD, "twentytwentyfive")
    );
    assert_eq!(template_of(CHILD), Some("twentytwentyfive"));
    assert_eq!(template_of(DEFAULT), Some(DEFAULT));
    assert_eq!(template_of("gone"), None);
    assert_eq!(parent_name(CHILD).as_deref(), Some("Twenty Twenty-Five"));
    assert_eq!(parent_name(DEFAULT), None);
    assert_eq!(parent_name("gone"), None);
    let candidates = |slugs: &[&str]| slugs.iter().map(ToString::to_string).collect::<Vec<_>>();
    // Its own 404, then the parent's home.
    let (_, own) = child.template(&candidates(&["404"])).unwrap();
    assert!(own.windows(10).any(|w| w == b"is-child-n"));
    let (_, inherited) = child.template(&candidates(&["home"])).unwrap();
    let five = twentytwentyfive();
    assert_eq!(inherited, five.template(&candidates(&["home"])).unwrap().1);
    assert!(child.template(&candidates(&["child-wide"])).is_some());
    assert!(five.template(&candidates(&["child-wide"])).is_none());
    // Its footer replaces the parent's, the header is the parent's.
    let (footer, _) = child.part(b"footer").unwrap();
    assert!(footer.windows(8).any(|w| w == b"A child "));
    assert_eq!(
        child.part(b"header").unwrap().0,
        five.part(b"header").unwrap().0
    );
    // `templateParts` merge by position, so the child's first entry takes
    // the parent's first, the header's.
    assert_eq!(child.part(b"child-footer").unwrap().1, b"footer");
    assert_eq!(child.part(b"header").unwrap().1, b"uncategorized");
    assert_eq!(child.part(b"vertical-header").unwrap().1, b"header");
    assert_eq!(child.theme_json_list("templateParts").len(), 7);
    let pages = child.page_templates("page");
    assert_eq!(
        pages,
        [("child-wide".to_string(), "Child Wide".to_string())]
    );
    // The patterns of both, the child's replacing the parent's of its slug.
    assert!(child.pattern(b"hyscribe-fixture-child/note").is_some());
    assert!(child.pattern(b"twentytwentyfive/footer").is_some());
    let replaced = child.pattern(b"twentytwentyfive/hidden-404").unwrap();
    assert!(replaced.windows(14).any(|w| w == b"said the child"));
}

/// The listings of templates and parts, a child's own first.
#[test]
fn a_child_theme_lists_its_files_then_its_parent_s() {
    let child = load(CHILD, None);
    assert_eq!(
        child.file_slugs("template_files"),
        [
            "child-wide",
            "404",
            "archive",
            "home",
            "index",
            "page-no-title",
            "page",
            "search",
            "single"
        ]
    );
    let parts = child.file_slugs("part_files");
    assert_eq!(parts[..2], ["footer", "child-footer"]);
    assert_eq!(parts.len(), 8);
    let five = twentytwentyfive();
    assert_eq!(five.file_slugs("part_files").len(), 7);
    assert_eq!(five.file_slugs("nope"), [] as [String; 0]);
}

/// A child theme's `theme.json` is merged over its parent's, a list of
/// presets in the child replacing the parent's.
#[test]
fn a_child_theme_s_theme_json_is_merged_over_its_parent_s() {
    let child = load(CHILD, None);
    let palette = child
        .global
        .setting(&["color", "palette", "theme"])
        .unwrap();
    assert_eq!(palette.as_array().unwrap().len(), 5);
    let accent = &palette.as_array().unwrap()[2].1;
    assert_eq!(accent.get_str("color").unwrap().to_php_string(), b"#2E7D32");
    // What only the parent's has is kept.
    assert!(child.global.setting(&["layout", "contentSize"]).is_some());
}

/// Style variations of both themes, the parent's of a file name the child
/// has left out, the child's first.
#[test]
fn a_child_theme_s_style_variations_follow_its_files() {
    let titles: Vec<Vec<u8>> = load(CHILD, None)
        .style_variations()
        .iter()
        .map(|variation| variation.get_str("title").unwrap().to_php_string())
        .collect();
    assert_eq!(titles[0], b"Evening (child)");
    assert_eq!(titles[1], b"Child Night");
    // 23 variations of the parent, less those named `01-evening.json`, and
    // the child's own 2.
    assert!(!titles.contains(&b"Evening".to_vec()));
    assert_eq!(titles.len(), 23 - 2 + 2);
}

/// The stylesheet the parent enqueues is the parent's file, at the
/// parent's URL, with the child's version; URLs of files are the child's
/// when it has the file.
#[test]
fn a_child_theme_enqueues_its_parent_s_stylesheet() {
    let child = load(CHILD, None);
    assert_eq!(child.styles.len(), 1);
    let style = &child.styles[0];
    assert_eq!(
        (style.theme, style.src.as_str()),
        ("twentytwentyfive", "style.min.css")
    );
    assert_eq!(style.version.as_deref(), Some("1.0"));
    assert_eq!(
        style.css.len(),
        include_str!("../../../../themes/twentytwentyfive/style.min.css").len()
    );
    assert_eq!(
        child.editor_styles().len(),
        0,
        "the parent enqueues none of its own for blocks"
    );
    let uri = |path| child.file_uri("http://h", path);
    assert_eq!(
        uri("assets/images/child-mark.png"),
        "http://h/wp-content/themes/hyscribe-fixture-child/assets/images/child-mark.png"
    );
    assert_eq!(
        uri("assets/images/location.webp"),
        "http://h/wp-content/themes/twentytwentyfive/assets/images/location.webp"
    );
    let five = twentytwentyfive();
    assert_eq!(
        five.file_uri("http://h", "style.css"),
        "http://h/wp-content/themes/twentytwentyfive/style.css"
    );
    // A theme that is not a child has its stylesheet at its own URL.
    assert_eq!(five.styles[0].theme, "twentytwentyfive");
}

/// The child's own files are served at its URL, and the parent's are not.
#[test]
fn a_child_theme_serves_its_own_files() {
    assert_eq!(
        theme_file(CHILD, "screenshot.png").map(|(kind, bytes)| (kind, bytes.len())),
        Some(("image/png", 4476))
    );
    assert!(theme_file(CHILD, "style.min.css").is_none());
    assert!(theme_file(CHILD, "patterns.json").is_none());
    assert_eq!(load(CHILD, None).name(), "HyScribe Fixture Child");
    assert!(screen_entry(CHILD).is_some());
}

/// Ipsum is the default theme: a site without a theme of its own is served
/// with it, and Twenty Twenty-Five stays embedded for the sites upgraded
/// from 7.0 and 7.1.
#[test]
fn ipsum_is_the_default_theme() {
    assert_eq!(DEFAULT, "ipsum");
    assert_eq!(default_theme().slug(), "ipsum");
    assert_eq!(twentytwentyfive().slug(), "twentytwentyfive");
    assert_eq!(load("not-a-theme", None).slug(), "ipsum");
}

/// What a theme's `default_template_types` filter adds is listed after
/// core's, and a type the filter leaves alone is core's.
#[test]
fn a_theme_adds_template_types() {
    let ipsum = default_theme();
    let types = ipsum.default_template_types();
    let slugs: Vec<&[u8]> = types.iter().map(|(slug, _, _)| slug.as_slice()).collect();
    assert_eq!(slugs.len(), 28);
    assert_eq!(slugs[26..], [&b"index-sidebar"[..], b"archive-sidebar"]);
    let (_, title, description) = &types[26];
    assert_eq!(title, b"Index Sidebar");
    assert!(description.starts_with(b"Displays the latest posts beside a sidebar"));
    let own = crate::template_types::theme_default_type(&ipsum, b"archive-sidebar");
    assert_eq!(own.unwrap().0, b"All Archives Sidebar");
    let core = crate::template_types::theme_default_type(&ipsum, b"page");
    assert_eq!(core.unwrap().0, b"Pages");
    // Twenty Twenty-Five adds none.
    let five = twentytwentyfive();
    assert!(crate::template_types::theme_default_type(&five, b"index-sidebar").is_none());
    assert_eq!(five.default_template_types().len(), 26);
}

/// The block types a theme's `block_type_metadata` filter changes: Ipsum
/// turns on the Search block's ARIA label, no other theme does, and an
/// export naming a block that is not registered changes nothing.
#[test]
fn a_theme_changes_block_types() {
    let aria = |theme: &Theme| {
        let search = theme.block_type("core/search").unwrap();
        (
            search.supports.get_str("ariaLabel").cloned(),
            search
                .attributes
                .iter()
                .any(|(key, _)| *key == Key::String(b"ariaLabel".to_vec())),
        )
    };
    assert_eq!(aria(&default_theme()), (Some(Value::Bool(true)), true));
    assert_eq!(aria(&twentytwentyfive()), (None, false));
    assert!(default_theme().block_type("nope/nope").is_none());
    let changed = filtered_block_types(br#"{"block_types":{"nope/nope":{},"core/search":{}}}"#);
    assert_eq!(changed.len(), 1);
    // Fields it does not name stay the registry's.
    let search = &changed["core/search"];
    let core = crate::registry::block_type("core/search").unwrap();
    assert_eq!(search.supports, core.supports);
    assert_eq!(search.attributes, core.attributes);
    assert!(filtered_block_types(b"{}").is_empty());
}

/// A theme's editor stylesheets are those it names, `style.css` first for
/// Ipsum, and a child theme finds a parent's file as `get_theme_file_path()`
/// does.
#[test]
fn editor_stylesheets_are_the_themes_files() {
    let ipsum = default_theme();
    assert_eq!(
        ipsum.editor_style_files(),
        ["style.css", "assets/css/editor-style.css"]
    );
    let css = ipsum.file_bytes("assets/css/editor-style.css").unwrap();
    assert!(css.starts_with(b"/*\n * Editor-only overrides."));
    assert!(ipsum.file_bytes("nope.css").is_none());
    // The fixture child has no editor stylesheet of its own, its parent has.
    let child = load(CHILD, None);
    let parents = child.file_bytes("assets/css/editor-style.css");
    let five = twentytwentyfive();
    assert!(parents.is_some());
    assert_eq!(parents, five.file_bytes("assets/css/editor-style.css"));
    assert!(child.file_bytes("assets/images/child-mark.png").is_some());
}

/// A classic child theme without a `theme.json` has its parent's, and one
/// with its own has it merged over its parent's; none has the base layout.
#[test]
fn a_classic_child_takes_its_parent_s_theme_json() {
    let support = |_: &str| Value::Null;
    let global = |theme: Option<&[u8]>, parent: Option<&[u8]>| {
        classic_global_styles((theme, parent), None, &support)
    };
    let parent = br#"{"version":3,"settings":{"color":{"custom":false}}}"#;
    let child = br#"{"version":3,"settings":{"layout":{"contentSize":"123px"}}}"#;
    assert!(global(None, None).base_layout());
    let inherited = global(None, Some(parent));
    assert!(!inherited.base_layout());
    let custom = |global: &GlobalStyles| global.setting(&["color", "custom"]).cloned();
    assert_eq!(custom(&inherited), Some(Value::Bool(false)));
    let merged = global(Some(child), Some(parent));
    assert_eq!(custom(&merged), Some(Value::Bool(false)));
    let size = merged.setting(&["layout", "contentSize"]);
    assert_eq!(size, Some(&Value::String(b"123px".to_vec())));
    assert_eq!(custom(&global(Some(child), None)), Some(Value::Bool(true)));
}

/// The core blocks' style handles are in the registry's order, dynamic
/// blocks first, and have none of a theme's.
#[test]
fn core_style_handles_follow_the_registry() {
    let handles = core_style_handles();
    let at = |handle: &str| handles.iter().position(|known| known == handle).unwrap();
    assert!(at("wp-block-heading") < at("wp-block-paragraph"));
    assert!(at("wp-block-paragraph") < at("wp-block-quote"));
    assert!(handles.iter().all(|handle| !handle.ends_with("-theme")));
    // None is one of those a preview queues before them.
    let queued = [
        "wp-img-auto-sizes-contain",
        "wp-emoji-styles",
        "wp-block-library",
    ];
    assert!(
        handles
            .iter()
            .all(|handle| !queued.contains(&handle.as_str()))
    );
    assert!(
        handles
            .iter()
            .all(|handle| handle != "classic-theme-styles")
    );
    assert!(!handles.iter().any(|handle| handle == "wp-block-query"));
    // The post comments form's block names the button's again.
    let buttons = handles.iter().filter(|handle| *handle == "wp-block-button");
    assert_eq!(buttons.count(), 1);
}

/// The theme of a package `kite`, a child of `string` when `child`, with
/// `features` and `formats`.
pub(crate) fn package(child: bool, features: &[(&str, &str)], formats: &[&'static str]) -> Theme {
    packaged(package_files(child, features, formats))
}

/// The package [`package`] makes a theme of.
fn package_files(child: bool, features: &[(&str, &str)], formats: &[&'static str]) -> Package {
    let feature = |(name, value): &(&str, &str)| {
        let value = json_decode(value.as_bytes()).unwrap();
        (name.to_string(), value)
    };
    let own = |path: &str, json: &str| (path.to_string(), json.as_bytes().to_vec());
    Package {
        slug: "kite".into(),
        template: if child { "string" } else { "kite" }.into(),
        style: "Theme Name: Kite\nVersion: 3".into(),
        global: Arc::new(classic_global_styles((None, None), None, &|_| {
            Value::Bool(false)
        })),
        features: features.iter().map(feature).collect(),
        formats: formats.to_vec(),
        templates: vec![
            (
                "wide.php".into(),
                "Wide".into(),
                vec!["page".into(), "post".into()],
            ),
            ("bare.php".into(), "Bare".into(), vec!["page".into()]),
        ],
        variations: Box::new(move || {
            let files = vec![
                own("kite/styles/night.json", r#"{"title":"Night"}"#),
                own(
                    "kite/styles/blocks/card.json",
                    r#"{"title":"Card","blockTypes":["core/group"]}"#,
                ),
                own("kite/styles/day.json", r#"{"title":"","version":3}"#),
                own("kite/styles/broken.json", "{"),
            ];
            let parent = vec![
                own("string/styles/day.json", r#"{"title":"Its parent's"}"#),
                own("string/styles/dusk.json", r#"{"version":3}"#),
            ];
            (files, if child { parent } else { Vec::new() })
        }),
        parts: Box::new(Default::default),
        registers: Default::default(),
    }
}

/// A child's parts come before those of its parent it has no file for, each
/// in the area its `theme.json` gives it.
#[test]
fn a_package_s_parts_are_its_files_and_its_parent_s() {
    let part = |slug: &str, markup: &str| (slug.to_string(), markup.as_bytes().to_vec());
    let json = br#"{"version":3,"templateParts":[{"name":"head","area":"header"}]}"#;
    let mut package = package_files(true, &[], &[]);
    package.global = Arc::new(classic_global_styles((Some(json), None), None, &|_| {
        Value::Bool(false)
    }));
    package.parts = Box::new(move || {
        let own = vec![part("side", "own side"), part("head", "own head")];
        let parent = vec![
            part("zip", "z"),
            part("side", "its side"),
            part("foot", "f"),
        ];
        (own, parent)
    });
    let theme = packaged(package);
    assert_eq!(
        theme.file_slugs("part_files"),
        ["head", "side", "foot", "zip"]
    );
    assert_eq!(theme.file_slugs("template_files"), [""; 0]);
    let read = |slug: &[u8]| {
        let (part, area) = theme.part(slug)?;
        let owned = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
        Some((owned(part), owned(area)))
    };
    let some = |part: &str, area: &str| Some((part.to_string(), area.to_string()));
    assert_eq!(read(b"head"), some("own head", "header"));
    assert_eq!(read(b"side"), some("own side", "uncategorized"));
    assert_eq!(read(b"zip"), some("z", "uncategorized"));
    assert_eq!(read(b"none"), None);
    assert_eq!(read(b"\xff"), None);
}

/// `build_template_part_block_variations()`: an area with a part is no
/// longer inserted by its name, and each part is.
#[test]
fn a_package_s_parts_are_variations_where_it_supports_them() {
    let json = br#"{"version":3,"templateParts":[
        {"name":"head","area":"header","title":"First"},
        {"name":"head","area":"header","title":"Head"},
        {"name":"over","area":"navigation-overlay","title":""},
        {"name":"odd","area":"nowhere"}]}"#;
    let theme = |supported: bool| {
        let support = [("block-template-parts", "true")];
        let features = if supported { &support[..] } else { &[] };
        let mut package = package_files(false, features, &[]);
        package.global = Arc::new(classic_global_styles((Some(json), None), None, &|_| {
            Value::Bool(false)
        }));
        let part = |slug: &str| (slug.to_string(), Vec::new());
        package.parts = Box::new(move || (["head", "over", "odd"].map(part).into(), Vec::new()));
        packaged(package)
    };
    let core = json_decode(
        br#"[{"name":"area_header","scope":[]},{"name":"area_footer"},{"name":"instance_x"},{}]"#,
    )
    .unwrap();
    let shown = |theme: &Theme| {
        let shown = theme.block_variations(b"core/template-part", &core);
        String::from_utf8(hyscribe_phpser::json_encode(&shown).unwrap()).unwrap()
    };
    let areas = r#"[{"name":"area_header","scope":["inserter"]},{"name":"area_footer","scope":["inserter"]}]"#;
    assert_eq!(shown(&theme(false)), areas);
    let instance = |slug: &str, title: &str, area: &str, scope: &str, icon: &str| {
        let attributes = format!(r#"{{"slug":"{slug}","theme":"kite","area":"{area}"}}"#);
        format!(
            r#"{{"name":"instance_{slug}","title":"{title}","description":"1","attributes":{attributes},"scope":[{scope}],"icon":"{icon}","example":{{"attributes":{attributes}}}}}"#
        )
    };
    let inserter = "\"inserter\"";
    let expected = [
        r#"{"name":"area_header","scope":[]}"#.into(),
        r#"{"name":"area_footer","scope":["inserter"]}"#.into(),
        instance("head", "Head", "header", inserter, "header"),
        instance("odd", "odd", "uncategorized", inserter, "layout"),
        instance(
            "over",
            "over",
            "navigation-overlay",
            "",
            "navigation-overlay",
        ),
    ];
    assert_eq!(shown(&theme(true)), format!("[{}]", expected.join(",")));
}

/// The block styles, patterns and categories a setup registered are the
/// theme's own, with the CSS and handles of its styles.
#[test]
fn a_package_s_registrations_are_the_theme_s() {
    let json = |text: &str| json_decode(text.as_bytes()).unwrap();
    let mut package = package_files(false, &[], &[]);
    package.registers = Registers {
        block_styles: vec![
            (
                "core/quote".into(),
                json(r#"{"name":"a","inline_style":"q{}","style_handle":"h"}"#),
            ),
            (
                "acme/box".into(),
                json(r#"{"name":"b","inline_style":"","style_handle":"i"}"#),
            ),
        ],
        patterns: vec![
            ("t/a".into(), json(r#"{"name":"t/a","content":"A"}"#)),
            ("t/b".into(), json(r#"{"name":"t/b"}"#)),
        ],
        categories: vec![("t".into(), json(r#"{"name":"t"}"#))],
    };
    let theme = packaged(package);
    let css = [("core/quote".to_string(), "q{}".to_string())];
    assert_eq!(theme.inline_block_styles, css);
    assert_eq!(theme.style_handles["core/quote"], ["wp-block-quote", "h"]);
    assert_eq!(theme.style_handles["acme/box"], ["i"]);
    assert!(theme.pattern_entry(b"t/a").is_some());
    assert!(theme.pattern_entry(b"t/c").is_none());
    assert_eq!(theme.patterns.len(), 1);
    assert_eq!(theme.patterns[&b"t/a"[..]], b"A");
    let shown = |list: &str| {
        let items = theme.registered(list).iter().map(|(_, item)| item.clone());
        let items = Value::Array((0..).map(Key::Int).zip(items).collect());
        String::from_utf8(hyscribe_phpser::json_encode(&items).unwrap()).unwrap()
    };
    assert_eq!(shown("pattern_categories"), r#"[{"name":"t"}]"#);
    assert_eq!(
        shown("patterns"),
        r#"[{"name":"t\/a","content":"A"},{"name":"t\/b"}]"#
    );
    assert_eq!(
        shown("block_styles"),
        r#"[["core\/quote",{"name":"a","inline_style":"q{}","style_handle":"h"}],["acme\/box",{"name":"b","inline_style":"","style_handle":"i"}]]"#
    );
}

#[test]
fn a_package_is_a_classic_theme() {
    let theme = package(false, &[("block-templates", "true")], &["aside"]);
    assert_eq!((theme.slug(), theme.template_slug()), ("kite", "kite"));
    assert_eq!(
        (theme.name(), theme.header("Version")),
        ("Kite".into(), "3".into())
    );
    assert!(!theme.is_block_theme());
    assert!(!theme.has_theme_json());
    assert!(theme.has_block_templates());
    assert_eq!(theme.support("block-templates"), Some(&Value::Bool(true)));
    assert_eq!(theme.support("align-wide"), None);
    assert_eq!(theme.post_formats(), ["aside"]);
    assert!(theme.template(&["index".to_string()]).is_none());
    let types = theme.registered("rest");
    let types = types[0].1.as_array().unwrap();
    assert_eq!(types.len(), 26);
    assert_eq!(
        types[0].1.get_str("slug"),
        Some(&Value::String(b"index".to_vec()))
    );
    assert!(format!("{theme:?}").contains("Packaged { templates: [(\"wide.php\""));
    let block = twentytwentyfive();
    assert!(block.is_block_theme() && block.has_block_templates() && block.has_theme_json());
    assert_eq!(block.support("post-thumbnails"), None);
    assert!(!package(true, &[], &[]).has_block_templates());
}

#[test]
fn a_package_s_page_templates_are_its_files_by_title() {
    let theme = package(false, &[], &[]);
    let named = |post_type| theme.page_templates(post_type);
    let (bare, wide) = (
        ("bare.php".into(), "Bare".into()),
        ("wide.php".into(), "Wide".into()),
    );
    assert_eq!(named("page"), [bare, wide.clone()]);
    assert_eq!(named("post"), [wide]);
    assert_eq!(named("attachment"), []);
}

#[test]
fn a_package_s_variations_are_named_for_their_files() {
    let titles = |theme: &Theme| -> Vec<Vec<u8>> {
        let titles = theme.raw_variations().iter();
        titles
            .map(|one| one.get_str("title").unwrap().to_php_string())
            .collect()
    };
    assert_eq!(titles(&package(false, &[], &[])), [&b"day"[..], b"Night"]);
    let child = package(true, &[], &[]);
    assert_eq!(titles(&child), [&b"day"[..], b"Night", b"dusk"]);
    // The untitled one keeps its other fields, and one title.
    let day = child.raw_variations()[0].as_array().unwrap();
    assert_eq!(day.len(), 2);
    assert_eq!(
        child.raw_variations()[0].get_str("version"),
        Some(&Value::Int(3))
    );
}

#[test]
fn thumbnails_are_for_the_post_types_a_package_names() {
    let theme = |features: &[(&str, &str)]| package(false, features, &[]);
    assert!(!theme(&[]).thumbnails_for("post"));
    assert!(theme(&[("post-thumbnails", "true")]).thumbnails_for("post"));
    let listed = theme(&[("post-thumbnails", r#"[["page"]]"#)]);
    assert!(listed.thumbnails_for("page"));
    assert!(!listed.thumbnails_for("post"));
    assert!(twentytwentyfive().thumbnails_for("post"));
}

/// The areas an extension's filter answers are the template part block's
/// variations, without the two core hides, and no other block's.
#[test]
fn filtered_areas_are_the_part_block_s_variations() {
    let theme = twentytwentyfive();
    let json = |text: &str| json_decode(text.as_bytes()).unwrap();
    let core = json(r#"[{"name":"area_header"}]"#);
    let areas = r#"[{"area":"uncategorized"},{"area":"header"},{"area":"side"},{"area":"navigation-overlay"}]"#;
    let answers = [("default_wp_template_part_areas", json(areas))];
    let shown = |block: &[u8]| {
        let shown = || theme.block_variations(block, &core);
        hyscribe_testkit::hooks::recorded(&answers, shown).0
    };
    let part = shown(b"core/template-part");
    let names = part.as_array().unwrap().iter();
    let names = names.map(|(_, area)| area.get_str("name").unwrap().to_php_string());
    let mut names: Vec<Vec<u8>> = names.collect();
    names.retain(|name| name.starts_with(b"area_"));
    assert_eq!(names, [b"area_header".to_vec(), b"area_side".to_vec()]);
    assert_eq!(shown(b"core/group"), core);
}

#[test]
fn a_package_s_block_variations_are_core_s_for_a_classic_theme() {
    let core = json_decode(
        br#"[{"name":"area_header","scope":["block"],"title":"H"},{"name":"header"},{"name":"post_format"}]"#,
    )
    .unwrap();
    let shown = |theme: &Theme, block: &[u8]| {
        String::from_utf8(
            hyscribe_phpser::json_encode(&theme.block_variations(block, &core)).unwrap(),
        )
        .unwrap()
    };
    let (plain, formats) = (package(false, &[], &[]), package(false, &[], &["aside"]));
    assert_eq!(
        shown(&plain, b"core/template-part"),
        r#"[{"name":"area_header","scope":["inserter"],"title":"H"}]"#
    );
    assert_eq!(
        shown(&plain, b"core/navigation-link"),
        r#"[{"name":"area_header","scope":["block"],"title":"H"},{"name":"header"}]"#
    );
    assert_eq!(
        formats.block_variations(b"core/navigation-link", &core),
        core
    );
    assert_eq!(plain.block_variations(b"core/group", &core), core);
    assert_eq!(
        twentytwentyfive().block_variations(b"core/none", &core),
        core
    );
}

/// `wp-block-styles` gives core's blocks their `-theme` handles.
#[test]
fn a_package_s_blocks_have_their_theme_styles_when_supported() {
    let handles = |theme: &Theme| theme.style_handles["core/quote"].clone();
    let plain = handles(&package(false, &[], &[]));
    let themed = handles(&package(false, &[("wp-block-styles", "true")], &[]));
    assert_eq!(plain, ["wp-block-quote"]);
    assert_eq!(themed, ["wp-block-quote", "wp-block-quote-theme"]);
}

/// A plugin's pattern is found by its whole name.
#[test]
fn a_plugin_s_pattern_is_found_by_name() {
    let plugins = PluginPatterns {
        patterns: vec![("a/x".into(), Value::Int(1)), ("a/y".into(), Value::Int(2))],
        ..PluginPatterns::default()
    };
    assert_eq!(plugins.pattern(b"a/y"), Some(&Value::Int(2)));
    assert_eq!(plugins.pattern(b"a/x"), Some(&Value::Int(1)));
    assert_eq!(plugins.pattern(b"a"), None);
}

#[test]
fn mods_move_only_what_the_old_name_held() {
    use std::cell::RefCell;
    let moved = RefCell::new(Vec::new());
    let read = |options: &[(&str, &str)], header: &str| {
        moved.borrow_mut().clear();
        let stored = |name: &str| {
            let found = options.iter().find(|(known, _)| *known == name);
            found.map(|(_, value)| value.as_bytes().to_vec())
        };
        let read = mods(
            "t",
            stored,
            || header.to_owned(),
            |name| {
                moved.borrow_mut().push(name.to_owned());
            },
        );
        (read, moved.borrow().clone())
    };
    let old = r#"a:1:{s:1:"k";i:1;}"#;
    let entries = vec![(Key::String(b"k".to_vec()), Value::Int(1))];
    let named = [("current_theme", "Named"), ("mods_Named", old)];
    let found = (Value::Array(entries.clone()), vec!["Named".to_owned()]);
    assert_eq!(read(&named, "Header"), found);
    let header = [("mods_Header", old)];
    let found = (Value::Array(entries.clone()), vec!["Header".to_owned()]);
    assert_eq!(read(&header, "Header"), found);
    let none = [("current_theme", "Named")];
    assert_eq!(
        read(&none, "Header"),
        (Value::Array(Vec::new()), Vec::new())
    );
    let modern = [("theme_mods_t", old), ("mods_Header", "a:0:{}")];
    assert_eq!(read(&modern, "Header"), (Value::Array(entries), Vec::new()));
    let plain = [("theme_mods_t", "text")];
    assert_eq!(
        read(&plain, "Header"),
        (Value::Array(Vec::new()), Vec::new())
    );
}
