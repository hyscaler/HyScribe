// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;

/// `get_file_data()`: the first line naming the header, after `<?php` or
/// comment marks, without regard to case, up to a comment's close, and
/// nothing for a missing, empty or `0` value.
#[test]
fn headers_are_read_as_get_file_data_reads_them() {
    let css = b"/*\r Theme Name: Kite */\n\t* version: 1.0 ?> rest\n  <?PHP Author: Ann\n@#Tags: a\x0c*/\nDescription:\nTemplate:0\nRequires PHP: 0\nText Domain: \x0b\x00 x \t\n";
    let read = |name| String::from_utf8(file_data(css, name)).unwrap();
    assert_eq!(read("Theme Name"), "Kite");
    assert_eq!(read("Version"), "1.0");
    assert_eq!(read("Author"), "Ann");
    assert_eq!(read("Tags"), "a");
    assert_eq!(read("Description"), "");
    assert_eq!(read("Template"), "");
    // ` 0` is a value PHP takes as true.
    assert_eq!(read("Requires PHP"), "0");
    assert_eq!(read("Text Domain"), "x");
    assert_eq!(read("Author URI"), "");
    // A key that is longer than the line, or not followed by a colon.
    assert_eq!(file_data(b"Theme", "Theme Name"), b"");
    assert_eq!(file_data(b"Theme Name x", "Theme Name"), b"");
    assert_eq!(file_data(b"<?ph", "Theme Name"), b"");
    assert_eq!(file_data(b"Theme Name:  */", "Theme Name"), b"");
    // Only the first 8 KiB are read.
    let mut long = vec![b' '; HEADER_BYTES];
    long.extend_from_slice(b"\nVersion: 2");
    assert_eq!(file_data(&long, "Version"), b"");
    let mut near = vec![b' '; 8 * 1024 - 16];
    near.extend_from_slice(b"\nVersion: 2");
    assert_eq!(file_data(&near, "Version"), b"2");
}

/// `WP_Theme::get()` and `display()`: a default theme's name in another
/// folder, tags by their place, links and marks sanitized, and what stands
/// for an empty name and author.
#[test]
fn a_theme_s_headers_are_sanitized_and_marked_up() {
    let css = b"Theme Name: Twenty Ten\nAuthor: Ann <b>Lee</b><script>\nAuthor URI: https://a.test/?a=1&b=2\nDescription: It's \"it\"\nTags: one, ,0,<i>two</i>\nVersion: <b>1</b>\nTemplate: kite\nText Domain: tt\nRequires at least: 7.0\nRequires PHP: 8.1\nTheme URI: javascript:x";
    let text = |bytes: &[u8]| String::from_utf8(bytes.to_vec()).unwrap();
    let named = Headers::read("mine", css);
    assert_eq!(text(&named.name), "Twenty Ten/mine");
    assert_eq!(named.shown_name(), named.name);
    assert_eq!(named.tags, [(0, "one".into()), (3, "two".into())]);
    assert_eq!(named.template, "kite");
    assert_eq!(text(&named.version), "1");
    assert_eq!(text(&named.text_domain), "tt");
    assert_eq!(
        (text(&named.requires_wp), text(&named.requires_php)),
        ("7.0".into(), "8.1".into())
    );
    assert_eq!(text(&named.theme_uri), "");
    assert_eq!(text(&named.author_uri), "https://a.test/?a=1&b=2");
    let author = text(&named.shown_author());
    assert!(
        author.starts_with("<a href=\"https://a.test/?a=1&#038;b=2\">Ann "),
        "{author}"
    );
    assert!(author.ends_with("</a>"), "{author}");
    assert_eq!(
        text(&named.shown_description()),
        "It&#8217;s &#8220;it&#8221;"
    );
    assert_eq!(text(&Headers::read("twentyten", css).name), "Twenty Ten");

    let bare = Headers::read("a&b", b"");
    assert_eq!(
        (bare.template.as_str(), text(&bare.name)),
        ("a&b", String::new())
    );
    assert_eq!(text(&bare.shown_name()), "a&amp;b");
    assert_eq!(text(&bare.shown_author()), "Anonymous");
    assert_eq!(
        text(&Headers::read("x", b"Author: Ann").shown_author()),
        "Ann"
    );
}
