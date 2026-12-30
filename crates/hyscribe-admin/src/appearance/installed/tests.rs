// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;

/// What `wp_prepare_themes_for_js()` shows of a theme's headers.
#[test]
fn headers_are_shown_as_wp_theme_displays_them() {
    let css = b"/*\nTheme Name: <em>Kite</em><script>x</script>\nAuthor: Ann <b>B</b>\nAuthor URI: http://a.test/?x=1&y=2\nDescription: It's \"kite\" <a href=\"http://k.test\" onclick=\"x\">site</a>\nTags: one-column, fixed-width, custom-menu, , 0, <b>blue</b>\nVersion: 1.<i>2</i>\nText Domain: kite\n*/";
    let kite = shown("kite", css);
    assert_eq!(kite.name, "<em>Kite</em>");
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
