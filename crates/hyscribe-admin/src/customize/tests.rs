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
    ] {
        assert!(output.contains(expected), "missing {expected}");
    }
    let coloured = page(&Role("poptions:administrator"), &Browser::default(), &frame);
    assert!(coloured.contains("css/colors/ocean/colors.min.css"));
    // The scheme WordPress builds into core has no stylesheet of its own.
    let fresh = page(&Role("pfresh:administrator"), &Browser::default(), &frame);
    assert!(!fresh.contains("css/colors/"), "{fresh}");
    assert_eq!(
        css_editor_settings("https://example.test"),
        CSS_EDITOR.replace("%site_url%", "https://example.test")
    );
}
