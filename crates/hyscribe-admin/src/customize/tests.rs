// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;
use crate::tests::Role;

#[test]
fn the_frame_renders_each_enqueue_and_request_variant() {
    let enqueues = [
        Enqueue::Script("accordion"),
        Enqueue::Localize(
            "customize-controls",
            "testSettings",
            "{\"answer\":42}".into(),
        ),
        Enqueue::CodeEditor,
        Enqueue::Media,
    ];
    let menus = MenuTemplates {
        nonce: "columns-nonce".into(),
        ..MenuTemplates::default()
    };
    let frame = Frame {
        return_url: "https://example.test/wp-admin/",
        blogname: "Example",
        site_title: "Example",
        block_theme: false,
        embed_responsive: true,
        ios: false,
        theme_active: false,
        title_template: "%s &#8212; Example",
        enqueues: &enqueues,
        widgets: Some(("{\"shelf\":1}", "<i>to add</i>")),
        menus: ("{\"menus\":1}", &menus),
        own_templates: Default::default(),
        controls: 20,
        header_templates: true,
        address: ("http://h/hs-admin/customize", "http://h"),
        pane: "<script id=\"pane-settings\"></script>",
    };
    let output = page(&Role("h9ssl:administrator"), &Browser::default(), &frame);
    for expected in [
        "\"secure\":\"1\"",
        "wp-embed-responsive",
        "Activate &amp; Publish",
        "accordion",
        "var testSettings = {\"answer\":\"42\"};",
        "jQuery.extend( wp.codeEditor.defaultSettings",
        "id=\"tmpl-header-choice\"",
        "id=\"pane-settings\"",
        "var _wpCustomizeWidgetsSettings = {\"shelf\":1};",
        "var _wpCustomizeNavMenusSettings = {\"menus\":1};",
        "value=\"columns-nonce\"",
        IN_PANEL,
        "<i>to add</i>",
        "wp.customizeWidgets.initialize( ",
        // The last of the 11 controls the templates make after the frame's.
        "\"instanceNumber\":31,",
    ] {
        assert!(output.contains(expected), "missing {expected}");
    }
    // The theme has a `theme.json`.
    assert!(!output.contains("wp-editor-classic-layout-styles"));
    let coloured = page(&Role("poptions:administrator"), &Browser::default(), &frame);
    assert!(coloured.contains("css/colors/ocean/colors.min.css"));
    // The live theme on a phone, on a site without an icon.
    let phone = Browser {
        mobile_hint: Some(b"?1"),
        ..Browser::default()
    };
    let live = Frame {
        embed_responsive: false,
        ios: true,
        theme_active: true,
        own_templates: Default::default(),
        controls: 20,
        header_templates: false,
        ..frame
    };
    let shown = page(&Role("administrator"), &phone, &live);
    for expected in [
        "wp-customizer js mobile ios locale-en-us",
        "value=\"Publish\"",
        "<link rel=\"icon\" href=\"/favicon.ico\" sizes=\"32x32\" />",
    ] {
        assert!(shown.contains(expected), "missing {expected}");
    }
    for unexpected in [
        "wp-embed-responsive\"",
        "id=\"tmpl-header-choice\"",
        "wp.customizeWidgets.initialize( ",
    ] {
        assert!(!shown.contains(unexpected), "{unexpected}");
    }
    let iconed = page(&Role("h9icon:administrator"), &Browser::default(), &frame);
    assert!(iconed.contains("rel=\"apple-touch-icon\""), "{iconed}");
    assert!(!iconed.contains("/favicon.ico"));
    // The scheme WordPress builds into core has no stylesheet of its own.
    let fresh = page(&Role("pfresh:administrator"), &Browser::default(), &frame);
    assert!(!fresh.contains("css/colors/"), "{fresh}");
    let bare = Frame {
        widgets: None,
        own_templates: frame.own_templates.clone(),
        ..frame
    };
    // The Widgets panel, of a theme with widgets, fires the admin's action.
    let fired = |frame: &Frame| {
        let shown = || page(&Role("h9ssl:administrator"), &Browser::default(), frame);
        let (_, fired) = hyscribe_testkit::hooks::recorded(&[], shown);
        let names = [
            "customize_controls_enqueue_scripts",
            "admin_enqueue_scripts",
        ];
        let fired = fired.into_iter();
        let fired = fired.filter(|(hook, ..)| names.contains(&hook.as_str()));
        fired
            .map(|(hook, _, args)| (hook, args))
            .collect::<Vec<_>>()
    };
    let own = ("customize_controls_enqueue_scripts".to_string(), Vec::new());
    let screen = hyscribe_phpser::Value::String(b"widgets.php".to_vec());
    let panel = ("admin_enqueue_scripts".to_string(), vec![screen]);
    let with_panel = fired(&frame);
    assert_eq!(with_panel, [own.clone(), panel.clone()]);
    let blocks = Frame {
        embed_responsive: true,
        own_templates: frame.own_templates.clone(),
        ..frame
    };
    assert_eq!(fired(&blocks), [own.clone(), panel]);
    let shown = || page(&Role("h9ssl:administrator"), &Browser::default(), &blocks);
    let (_, all) = hyscribe_testkit::hooks::recorded(&[], shown);
    let mut all = all.into_iter();
    let settings = all.find(|(hook, ..)| hook == "block_editor_settings_all");
    let context = crate::page::object(vec![
        ("name", text("core/customize-widgets")),
        ("post", hyscribe_phpser::Value::Null),
    ]);
    assert_eq!(settings.unwrap().2, [context]);
    assert_eq!(fired(&bare), [own]);
    let bare = page(&Role("h9ssl:administrator"), &Browser::default(), &bare);
    assert!(!bare.contains("_wpCustomizeWidgetsSettings") && !bare.contains(IN_PANEL));
    assert!(!bare.contains("wp.customizeWidgets.initialize( "));
    assert_eq!(
        css_editor_settings("https://example.test"),
        CSS_EDITOR.replace("%site_url%", "https://example.test")
    );
}

/// The templates of a theme's own types print as PHP prints them, each kind
/// after core's of it, a type like core's with core's.
#[test]
fn a_theme_s_types_print_their_templates() {
    let own = |kind, name: &str, templates: &[&str]| {
        let templates: Vec<String> = templates.iter().map(|text| text.to_string()).collect();
        own_template(kind, name, &templates)
    };
    let panels = own(
        Templated::Panel,
        "own-panel",
        &[
            "<li>{{{ data.description }}}</li>",
            "<li id=\"accordion-panel-{{ data.id }}\">{{ data.badge }}</li>",
        ],
    );
    let sections = own(
        Templated::Section,
        "own-upsell",
        &[
            "<li class=\"own-{{ data.type }}\"><# if ( data.pro_url ) { #><a href=\"{{ data.pro_url }}\">{{ data.title }}</a><# } #></li>",
        ],
    );
    let range = own(
        Templated::Control,
        "own-range",
        &[
            "<label>{{ data.label }}</label><# _.each( data.units, function( unit ) { #>{{ unit }}<# } ); #>",
        ],
    );
    let controls = range + &template_like(Templated::Control, "own-color", "color");
    let php = include_str!("../../tests/golden/customize-types.html");
    let printed: String = [&panels, &sections, &controls]
        .map(|own| {
            own.strip_suffix("\t\t")
                .unwrap()
                .replace("\n\t\t\t\t<script", "\n\t\t<script")
        })
        .concat();
    assert_eq!(printed, php);
    let menus = MenuTemplates::default();
    let frame = Frame {
        return_url: "",
        blogname: "",
        site_title: "",
        block_theme: false,
        embed_responsive: false,
        ios: false,
        theme_active: true,
        title_template: "%s",
        enqueues: &[],
        widgets: None,
        menus: ("{}", &menus),
        own_templates: [panels, sections, controls],
        controls: 20,
        address: ("", ""),
        header_templates: false,
        pane: "",
    };
    let page = page(&Role("administrator"), &Browser::default(), &frame);
    let at = |id: &str| {
        page.find(&format!(
            "\t\t<script type=\"text/html\" id=\"tmpl-customize-{id}\">"
        ))
        .unwrap()
    };
    let order = [
        "panel-themes",
        "panel-own-panel-content",
        "panel-nav_menus-content",
        "section-themes",
        "section-own-upsell",
        "control-color-content",
        "control-date_time-content",
        "control-own-range-content",
        "control-own-color-content",
        "control-nav_menu-content",
    ];
    assert!(order.map(at).is_sorted());
    // A panel and a section may be like the default one alone.
    for kind in [Templated::Panel, Templated::Section] {
        assert!(template_like(kind, "own", "default").contains("{{ data.id }}"));
        assert_eq!(core_template(kind, "color"), None);
    }
    assert_eq!(core_template(Templated::Control, "default"), None);
}
