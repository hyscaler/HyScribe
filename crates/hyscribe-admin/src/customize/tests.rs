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
        ..frame
    };
    let bare = page(&Role("h9ssl:administrator"), &Browser::default(), &bare);
    assert!(!bare.contains("_wpCustomizeWidgetsSettings") && !bare.contains(IN_PANEL));
    assert!(!bare.contains("wp.customizeWidgets.initialize( "));
    assert_eq!(
        css_editor_settings("https://example.test"),
        CSS_EDITOR.replace("%site_url%", "https://example.test")
    );
}
