// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;

/// The format's `%s` is the content, whose own signs stay.
#[test]
fn the_format_takes_the_content() {
    assert_eq!(printf("<b>%s</b>", "5% %s"), "<b>5% %s</b>");
    assert_eq!(printf("%%s 1%% %s%%", "x"), "%s 1% x%");
    assert_eq!(printf("no content", "x"), "no content");
}

/// Content closes no textarea, however it is written.
#[test]
fn content_stays_in_its_textarea() {
    let shown = |content: &str, rich| editor_content(content.into(), b"html", rich);
    assert_eq!(
        shown("é</TextArea ></textarea><b>", false),
        "é&lt;/textarea >&lt;/textarea><b>"
    );
    assert_eq!(shown("<b>\"&amp;", true), "&lt;b&gt;\"&amp;amp;");
    assert_eq!(
        text(&format_for_editor(Value::String(vec![0xff])).to_php_string()),
        ""
    );
}

/// A text of nothing but closing tags is read once, not again for each.
#[test]
fn many_closing_tags_take_one_pass() {
    let tags = 100_000;
    let began = std::time::Instant::now();
    let shown = editor_content("</TEXTAREA".repeat(tags).into(), b"html", false);
    assert!(began.elapsed() < std::time::Duration::from_secs(20));
    assert!(shown == "&lt;/textarea".repeat(tags));
}

/// The height is within bounds, and the user's own for the content of a
/// post that does not grow.
#[test]
fn the_height_is_within_bounds() {
    let height = |given: i64, size: i64, post: bool, grows: bool| {
        let tinymce = vec![entry("wp_autoresize_on", Value::Bool(grows))];
        let editor = WpEditor::new(Given {
            id: "content",
            set: vec![
                entry("editor_height", Value::Int(given)),
                entry("tinymce", Value::Array(tinymce)),
            ],
            post,
            size,
            ..Given::default()
        });
        editor.setting("editor_height").map(Value::to_int)
    };
    assert_eq!(height(300, 0, true, false), Some(300));
    assert_eq!(height(300, 420, true, false), Some(420));
    assert_eq!(height(300, 420, true, true), Some(300));
    assert_eq!(height(300, 420, false, false), Some(300));
    assert_eq!(height(300, 9000, true, false), Some(5000));
    assert_eq!(height(49, 0, true, false), Some(50));
    assert_eq!(height(0, 420, true, false), None);
}

/// An editor whose text has blocks is not run through `wpautop()`.
#[test]
fn text_with_blocks_keeps_its_lines() {
    let autop = |blocks| {
        let given = Given {
            blocks,
            ..Given::default()
        };
        WpEditor::new(given).setting("wpautop").is_some()
    };
    assert!(autop(false));
    assert!(!autop(true));
}

/// The link dialog comes with TinyMCE's `wplink` or a `link` button.
#[test]
fn the_link_dialog_comes_with_what_opens_it() {
    let site = crate::tests::Role("administrator");
    let links = |buttons: &str, plugin: Option<&str>| {
        let tags = Value::Array(vec![entry("buttons", string(buttons))]);
        let editor = WpEditor::new(Given {
            id: "content",
            set: vec![entry("quicktags", tags)],
            ..Given::default()
        });
        let visual = plugin.map(|plugin| Visual {
            plugins: vec![plugin.into()],
            settings: "{}".into(),
            loader: String::new(),
        });
        let footer = footer(&site, &[&editor], visual);
        assert!(footer.tags);
        assert_eq!(footer.html.contains("wp-link-wrap"), footer.links);
        footer.links
    };
    assert!(links("em,link", None));
    assert!(!links("em,ul", None));
    assert!(links("em,ul", Some("wplink")));
    assert!(!links("em,ul", Some("lists")));
}

/// A filter gives a comment's editor media buttons where the page has the
/// library.
#[test]
fn media_buttons_need_the_library() {
    let on = Value::Array(vec![entry("media_buttons", Value::Bool(true))]);
    let answers = [("wp_editor_settings", on)];
    for library in [true, false] {
        let run = || plain("content", Vec::new(), library).media;
        let (media, _) = hyscribe_testkit::hooks::recorded(&answers, run);
        assert_eq!(media, library);
        assert!(!run());
    }
}
