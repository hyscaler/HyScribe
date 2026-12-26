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
        header_templates: true,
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
    ] {
        assert!(output.contains(expected), "missing {expected}");
    }
    let coloured = page(&Role("poptions:administrator"), &Browser::default(), &frame);
    assert!(coloured.contains("css/colors/ocean/colors.min.css"));
    let bare = Frame {
        widgets: None,
        ..frame
    };
    let bare = page(&Role("h9ssl:administrator"), &Browser::default(), &bare);
    assert!(!bare.contains("_wpCustomizeWidgetsSettings") && !bare.contains(IN_PANEL));
    assert_eq!(
        css_editor_settings("https://example.test"),
        CSS_EDITOR.replace("%site_url%", "https://example.test")
    );
}
