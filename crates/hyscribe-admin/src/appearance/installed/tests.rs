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

/// What `wp_prepare_themes_for_js()` shows of a theme's headers.
#[test]
fn headers_are_shown_as_wp_theme_displays_them() {
    let css = b"/*\nTheme Name: <em>Kite</em><script>x</script>\nAuthor: Ann <b>B</b>\nAuthor URI: http://a.test/?x=1&y=2\nDescription: It's \"kite\" <a href=\"http://k.test\" onclick=\"x\">site</a>\nTags: one-column, fixed-width, custom-menu, , 0, <b>blue</b>\nVersion: 1.<i>2</i>\nText Domain: kite\n*/";
    let kite = shown("kite", css);
    assert_eq!(kite.name, "<em>Kite</em>x");
    assert_eq!(kite.author, "Ann B");
    assert_eq!(
        kite.author_and_uri,
        "<a href=\"http://a.test/?x=1&#038;y=2\">Ann B</a>"
    );
    assert_eq!(
        kite.description,
        "It&#8217;s &#8220;kite&#8221; <a href=\"http://k.test\">site</a>"
    );
    assert_eq!(kite.tags, "One Column, Fixed Layout, custom-menu, Blue");
    assert_eq!(kite.version, "1.2");
    assert_eq!(kite.template, "kite");
    // Without a text domain the tags are not translated; without a name the
    // folder names it, and without an author it is anonymous.
    let bare = shown("k<b>", b"Tags: one-column\nTemplate: base\n");
    assert_eq!(
        (
            bare.name.as_str(),
            bare.author_and_uri.as_str(),
            bare.tags.as_str()
        ),
        ("k&lt;b&gt;", "Anonymous", "one-column")
    );
    assert_eq!(bare.template, "base");
    let author = shown("k", b"Author: Ann\n");
    assert_eq!(author.author_and_uri, "Ann");
    // A default theme's name in another folder gains the folder.
    let pretender = shown("tt1", b"Theme Name: Twenty Twenty-One\n");
    assert_eq!(pretender.name, "Twenty Twenty-One/tt1");
    let own = shown("twentytwentyone", b"Theme Name: Twenty Twenty-One\n");
    assert_eq!(own.name, "Twenty Twenty-One");
}
