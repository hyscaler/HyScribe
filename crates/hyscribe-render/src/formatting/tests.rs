// SPDX-License-Identifier: AGPL-3.0-or-later

//! Expected outputs are PHP WordPress 7.2's, with the default install's
//! shortcodes plus `code`.

use super::*;

/// Core's shortcodes, plus the `code` one the PHP generator adds.
fn shortcode_tags() -> Vec<&'static [u8]> {
    CORE_SHORTCODE_TAGS
        .into_iter()
        .chain([&b"code"[..]])
        .collect()
}

const SMILIES_URL: &[u8] = b"http://127.0.0.1:8081/wp-includes/images/smilies/";

fn texturizes(cases: &[(&str, &str)]) {
    for &(input, expected) in cases {
        let ours = wptexturize(input.as_bytes(), &shortcode_tags());
        assert_eq!(String::from_utf8_lossy(&ours), expected, "{input:?}");
    }
}

fn converts(cases: &[(&str, &str)]) {
    for &(input, expected) in cases {
        let ours = convert_smilies(input.as_bytes(), SMILIES_URL);
        assert_eq!(String::from_utf8_lossy(&ours), expected, "{input:?}");
    }
}

#[test]
fn shortcodes_need_registering_and_mentioning() {
    // Without registered names, a shortcode is text.
    assert_eq!(wptexturize(b"[code]\"x\"", &[]), b"[code]&#8221;x&#8221;");
    // A registered name only counts where the text mentions it.
    assert_eq!(shortcode_names(b"[a [/b [/ [c=1 [] [&"), [b"a", b"b", b"c"]);
}

#[test]
fn texturizes_invalid_utf8() {
    assert_eq!(wptexturize(b"\xff'\xc2", &[]), b"\xff&#8217;\xc2");
}

#[test]
fn quotes_and_apostrophes() {
    texturizes(&[
        ("\"Hello,\" she said.", "&#8220;Hello,&#8221; she said."),
        ("'Single,' he said.", "&#8216;Single,&#8217; he said."),
        ("It's John's.", "It&#8217;s John&#8217;s."),
        ("don't 'quote' me", "don&#8217;t &#8216;quote&#8217; me"),
        (
            "'cause 'tis 'tain't 'twere 'twas 'twill 'til 'bout 'nuff 'round 'em",
            "&#8217;cause &#8217;tis &#8217;tain&#8217;t &#8217;twere &#8217;twas &#8217;twill &#8217;til &#8217;bout &#8217;nuff &#8217;round &#8217;em",
        ),
        (
            "(\"a\") ['b'] {\"c\"} -\"d\" -'e'",
            "(&#8220;a&#8221;) [&#8216;b&#8217;] {&#8220;c&#8221;} -&#8220;d&#8221; -&#8216;e&#8217;",
        ),
        (
            "&lt;\"a\"&gt; &lt;'b'&gt;",
            "&lt;&#8220;a&#8221;&gt; &lt;&#8216;b&#8217;&gt;",
        ),
        ("x'", "x&#8217;"),
        ("'", "&#8216;"),
        ("\"", "&#8220;"),
        ("``a''", "&#8220;a&#8221;"),
        ("a' b", "a&#8217; b"),
        ("a'\tb", "a&#8217;\tb"),
        ("a'\u{a0}b", "a&#8217;\u{a0}b"),
        ("a'&nbsp;b", "a&#8217;&nbsp;b"),
        ("\u{a0}'x'", "\u{a0}&#8216;x&#8217;"),
        ("&nbsp;\"x\"", "&nbsp;&#8220;x&#8221;"),
        ("\"\u{a0}x\"", "&#8221;\u{a0}x&#8221;"),
        ("a'.", "a&#8217;."),
        ("a',", "a&#8217;,"),
        ("a':", "a&#8217;:"),
        ("a';", "a&#8217;;"),
        ("a'!", "a&#8217;!"),
        ("a'?", "a&#8217;?"),
        ("a'\"", "a'&#8221;"),
        ("a''", "a&#8221;"),
        ("a'(", "a'("),
        ("a')", "a&#8217;)"),
        ("a'{", "a'{"),
        ("a'}", "a&#8217;}"),
        ("a'[", "a'["),
        ("a']", "a&#8217;]"),
        ("a'-", "a&#8217;-"),
        ("a'&lt;", "a'&lt;"),
        ("a'&gt;", "a&#8217;&gt;"),
        ("a'&amp;", "a&#8217;&amp;"),
        ("\"x\" ", "&#8220;x&#8221; "),
        ("\"x\"\n", "&#8220;x&#8221;\n"),
        ("a\"b", "a&#8221;b"),
        ("\" x\"", "&#8221; x&#8221;"),
        ("\"x\"&gt;", "&#8220;x&#8221;&gt;"),
        ("\"x\"-", "&#8220;x&#8221;-"),
        ("'x'\n", "&#8216;x&#8217;\n"),
        ("\"a\"b\"", "&#8220;a&#8221;b&#8221;"),
        ("'a'b'", "&#8216;a&#8217;b&#8217;"),
    ]);
}

#[test]
fn years_and_numbers() {
    texturizes(&[
        (
            "'99 '99s '99's '9 '99% '999 '99.0 '99,5 '99. '99,",
            "&#8217;99 &#8217;99s &#8217;99&#8217;s &#8216;9 &#8216;99% &#8216;999 &#8216;99.0 &#8216;99,5 &#8217;99. &#8217;99,",
        ),
        (
            "'99' '99\" '99'. '99\"!",
            "&#8217;99&#8217; &#8217;99&#8221; &#8217;99&#8217;. &#8217;99&#8221;!",
        ),
        ("'99'x '99\"x", "&#8217;99&#8217;x &#8217;99&#8243;x"),
        (
            "'42' '0.42' \"42\" \"4,2.\" '4x' \"4x\"",
            "&#8217;42&#8217; &#8216;0.42&#8217; &#8220;42&#8221; &#8220;4,2.&#8221; &#8216;4x&#8217; &#8220;4x&#8221;",
        ),
        ("x '12' y", "x &#8217;12&#8217; y"),
        ("'12'x", "&#8217;12&#8217;x"),
        ("x\"12\"", "x&#8221;12&#8243;"),
        ("x'12'", "x&#8217;12&#8217;"),
    ]);
}

#[test]
fn primes() {
    texturizes(&[
        (
            "9' 9\" 5'10\" 6' tall",
            "9&#8242; 9&#8243; 5&#8217;10&#8221; 6&#8242; tall",
        ),
        (
            "\"It's 9' long,\" he said.",
            "&#8220;It&#8217;s 9&#8242; long,&#8221; he said.",
        ),
        (
            "'It's 9' long,' he said.",
            "&#8216;It&#8217;s 9&#8242; long,&#8217; he said.",
        ),
        ("\"a 9\" b 7\".\"", "&#8220;a 9&#8243; b 7&#8243;.&#8221;"),
        ("\"5\" and 6\"", "&#8220;5&#8221; and 6&#8243;"),
        ("\"x\" y\" z\".", "&#8220;x&#8221; y&#8221; z&#8221;."),
        ("'a' b' c'.", "&#8216;a&#8217; b&#8217; c&#8217;."),
        ("\"a 2\" b 3\" c\"", "&#8220;a 2&#8243; b 3&#8243; c&#8221;"),
        ("\"one 2\" three 4\"", "&#8220;one 2&#8243; three 4&#8221;"),
        ("'one 2' three 4'.", "&#8216;one 2&#8242; three 4&#8217;."),
        ("\"a 2\" b 3\".", "&#8220;a 2&#8243; b 3&#8221;."),
        ("\"2\" 3\"", "&#8220;2&#8221; 3&#8243;"),
        ("'2' 3'", "&#8216;2&#8217; 3&#8242;"),
        ("\"x 2\"y 3\"z", "&#8220;x 2&#8243;y 3&#8243;z"),
        ("'x 2'y 3'z", "&#8216;x 2&#8217;y 3&#8217;z"),
        ("\"x\" y\" 3\"", "&#8220;x&#8221; y&#8221; 3&#8243;"),
        ("9'&gt;", "9&#8242;&gt;"),
        ("9'&lt;", "9&#8242;&lt;"),
        ("'x' y' 3'", "&#8216;x&#8217; y&#8217; 3&#8242;"),
        ("\"x 'y' z\"", "&#8220;x &#8216;y&#8217; z&#8221;"),
        ("'x \"y\" z'", "&#8216;x &#8220;y&#8221; z&#8217;"),
    ]);
}

#[test]
fn dashes_and_symbols() {
    texturizes(&[
        ("a - b", "a &#8211; b"),
        ("a -- b", "a &#8212; b"),
        ("a --- b", "a &#8212; b"),
        ("a--b", "a&#8211;b"),
        ("a---b", "a&#8212;b"),
        ("a----b", "a&#8212;-b"),
        ("xn--abc", "xn--abc"),
        ("-", "&#8211;"),
        ("--", "&#8212;"),
        ("-\n", "&#8211;\n"),
        ("\u{a0}-\u{a0}", "\u{a0}&#8211;\u{a0}"),
        ("&nbsp;--&nbsp;", "&nbsp;&#8212;&nbsp;"),
        ("a-b", "a-b"),
        ("Wait...", "Wait&#8230;"),
        ("Name (tm)", "Name &#8482;"),
        ("Name(tm)", "Name(tm)"),
    ]);
}

#[test]
fn times() {
    texturizes(&[
        ("9x9", "9&#215;9"),
        ("10x10", "10&#215;10"),
        ("1.5x2.5", "1.5&#215;2.5"),
        ("0x9999", "0x9999"),
        ("0x1", "0x1"),
        ("00x1", "00&#215;1"),
        ("1x2x3", "1x2x3"),
        ("a9x9", "a9x9"),
        ("9x9a", "9x9a"),
        ("9x9.", "9&#215;9."),
        ("1.x2 3x4", "1.&#215;2 3&#215;4"),
        ("1.x2", "1.x2"),
        ("12 3x4", "12 3&#215;4"),
        ("9x.9", "9x.9"),
        ("9x9_", "9x9_"),
        ("1x2.,3", "1&#215;2.,3"),
        ("1x2.,", "1&#215;2.,"),
        ("01.x2", "01.x2"),
        ("12 34 5x6", "12 34 5&#215;6"),
        ("9x.9 1x1", "9x.9 1&#215;1"),
        ("123x4.,", "123&#215;4.,"),
        ("a 9x9 b", "a 9&#215;9 b"),
        ("12345x6x7", "12345x6x7"),
        ("9x9 and 1.x2", "9&#215;9 and 1.&#215;2"),
        ("1x2.a3x4", "1&#215;2.a3x4"),
    ]);
}

#[test]
fn ampersands() {
    texturizes(&[
        ("a & b", "a &#038; b"),
        (
            "&amp; &AMP; &#038; &#x26; &#X2a; &#xZZ; &#; &#x; &a1; &a5; &; &",
            "&amp; &AMP; &#038; &#x26; &#X2a; &#038;#xZZ; &#038;#; &#038;#x; &a1; &#038;a5; &#038;; &#038;",
        ),
        ("&abcdefgh; &abcdefghi;", "&abcdefgh; &#038;abcdefghi;"),
        ("<a href=\"x&y\">&</a>", "<a href=\"x&#038;y\">&#038;</a>"),
        ("<a title=\"&amp;&x\">", "<a title=\"&amp;&#038;x\">"),
    ]);
}

#[test]
fn html() {
    texturizes(&[
        ("<p>\"a\"</p>", "<p>&#8220;a&#8221;</p>"),
        (
            "<a href=\"it's\">it's</a>",
            "<a href=\"it's\">it&#8217;s</a>",
        ),
        ("<!-- \"c\" -->\"d\"", "<!-- \"c\" -->&#8220;d&#8221;"),
        ("<!-- \"unclosed", "<!-- \"unclosed"),
        ("<!-->\"x\"", "<!-->&#8220;x&#8221;"),
        ("<!--->\"x\"", "<!--->&#8220;x&#8221;"),
        ("<!-- a -- b -->\"x\"", "<!-- a -- b -->&#8220;x&#8221;"),
        (
            "<!-- a & \"b\" -->\"c\"",
            "<!-- a & \"b\" -->&#8220;c&#8221;",
        ),
        ("abc<!-->\"x\"", "abc<!-->&#8220;x&#8221;"),
        (
            "<!-- a > \"b\" -->\"c\"",
            "<!-- a > \"b\" -->&#8220;c&#8221;",
        ),
        ("x <!-- <pre> -->\"c\"", "x <!-- <pre> -->&#8220;c&#8221;"),
        ("<\"x\"", "<\"x\""),
        ("a < b > \"c\"", "a < b > &#8220;c&#8221;"),
        ("<p", "<p"),
        ("<<p>>\"x\"", "<<p>>&#8221;x&#8221;"),
        ("<", "<"),
        ("</>\"x\"", "</>&#8220;x&#8221;"),
    ]);
}

#[test]
fn no_texturize_elements() {
    texturizes(&[
        ("<pre>\"x\"</pre>\"y\"", "<pre>\"x\"</pre>&#8220;y&#8221;"),
        (
            "<code>\"x\"</code>\"y\"",
            "<code>\"x\"</code>&#8220;y&#8221;",
        ),
        (
            "<kbd>\"x\"</kbd><style>\"x\"</style><script>\"x\"</script><tt>\"x\"</tt>\"y\"",
            "<kbd>\"x\"</kbd><style>\"x\"</style><script>\"x\"</script><tt>\"x\"</tt>&#8220;y&#8221;",
        ),
        (
            "<pre class=\"a\">\"x\"</pre>\"y\"",
            "<pre class=\"a\">\"x\"</pre>&#8220;y&#8221;",
        ),
        ("<PRE>\"x\"</PRE>", "<PRE>&#8220;x&#8221;</PRE>"),
        ("<prex>\"x\"</prex>", "<prex>&#8220;x&#8221;</prex>"),
        ("<pre>\"x\"", "<pre>\"x\""),
        ("</pre>\"x\"", "</pre>&#8220;x&#8221;"),
        (
            "<pre><code>\"x\"</code>\"y\"</pre>\"z\"",
            "<pre><code>\"x\"</code>\"y\"</pre>&#8220;z&#8221;",
        ),
        (
            "<pre>\"a\"</code>\"b\"</pre>\"c\"",
            "<pre>\"a\"</code>\"b\"</pre>&#8220;c&#8221;",
        ),
        (
            "<pre\n>\"x\"</pre>\"y\"",
            "<pre\n>&#8220;x&#8221;</pre>&#8220;y&#8221;",
        ),
        ("<pre>\"x\"</pre >\"y\"", "<pre>\"x\"</pre >&#8220;y&#8221;"),
        ("<pre/>\"x\"", "<pre/>&#8220;x&#8221;"),
        ("<pre \"x\"", "<pre \"x\""),
        ("<pre>&</pre>", "<pre>&</pre>"),
    ]);
}

#[test]
fn shortcodes() {
    texturizes(&[
        (
            "[caption]\"x\"[/caption]",
            "[caption]&#8220;x&#8221;[/caption]",
        ),
        (
            "[caption id=\"1\"]\"x\"[/caption]",
            "[caption id=\"1\"]&#8220;x&#8221;[/caption]",
        ),
        ("[[caption]]\"x\"", "[[caption]]&#8220;x&#8221;"),
        (
            "[[caption]\"x\"[/caption]]",
            "[[caption]&#8220;x&#8221;[/caption]]",
        ),
        ("[caption]]\"x\"", "[caption]]&#8220;x&#8221;"),
        ("[caption/]\"x\"", "[caption/]&#8220;x&#8221;"),
        ("[captionx]\"x\"", "[captionx]&#8221;x&#8221;"),
        ("[caption=1]\"x\"", "[caption=1]&#8221;x&#8221;"),
        (
            "[caption <b>\"x\"</b>]\"y\"",
            "[caption <b>\"x\"</b>]&#8220;y&#8221;",
        ),
        (
            "[caption \"x\" <b]\"y\"",
            "[caption &#8220;x&#8221; <b]\"y\"",
        ),
        ("[caption \"x\"", "[caption &#8220;x&#8221;"),
        ("[caption >]\"x\"", "[caption >]&#8221;x&#8221;"),
        (
            "[code]\"x\"[/code]\"y\"",
            "[code]\"x\"[/code]&#8220;y&#8221;",
        ),
        (
            "[code]\"a\"[code]\"b\"[/code]\"c\"[/code]\"d\"",
            "[code]\"a\"[code]\"b\"[/code]\"c\"[/code]&#8220;d&#8221;",
        ),
        ("[[code]]\"x\"", "[[code]]&#8220;x&#8221;"),
        ("[code]]\"x\"", "[code]]&#8220;x&#8221;"),
        ("[/code]\"x\"", "[/code]&#8220;x&#8221;"),
        (
            "[code]<pre>\"a\"[/code]\"b\"</pre>\"c\"",
            "[code]<pre>\"a\"[/code]\"b\"</pre>&#8220;c&#8221;",
        ),
        ("[code\t]\"x\"[/code]", "[code\t]&#8220;x&#8221;[/code]"),
        ("[code\n]\"x\"[/code]", "[code\n]&#8220;x&#8221;[/code]"),
        ("[code\x0b]\"x\"[/code]", "[code\x0b]&#8220;x&#8221;[/code]"),
        ("[code\x0c]\"x\"[/code]", "[code\x0c]&#8220;x&#8221;[/code]"),
        ("[code\r]\"x\"[/code]", "[code\r]&#8220;x&#8221;[/code]"),
        ("[unknown]\"x\"", "[unknown]&#8221;x&#8221;"),
        ("[]\"x\"", "[]&#8221;x&#8221;"),
        ("[/]\"x\"", "[/]&#8221;x&#8221;"),
        ("[&]\"x\"", "[&#038;]&#8221;x&#8221;"),
        ("[//code]\"x\"", "[//code]&#8221;x&#8221;"),
        ("[/[code]\"x\"", "[/[code]\"x\""),
        ("[code/]\"x\"", "[code/]&#8220;x&#8221;"),
        ("[x=\"[code]\"]\"y\"", "[x=&#8221;[code]\"]\"y\""),
        ("[code <b<c>]\"x\"", "[code <b<c>]\"x\""),
        ("[code <b>]\"x\"[/code]", "[code <b>]\"x\"[/code]"),
        ("[code", "[code"),
        ("[ code]\"x\"", "[ code]&#8221;x&#8221;"),
        ("[code x]]\"y\"", "[code x]]&#8220;y&#8221;"),
        ("[code <b]]\"x\"", "[code <b]]\"x\""),
    ]);
}

#[test]
fn smilies() {
    converts(&[
        ("", ""),
        (":)", "\u{1f642}"),
        (" :) ", " \u{1f642} "),
        ("a:)", "a:)"),
        (":)a", ":)a"),
        (":):)", ":):)"),
        (":)\n:(", "\u{1f642}\n\u{1f641}"),
        ("\t:)\r", "\t\u{1f642}\r"),
        ("\u{a0}:)\u{a0}", "\u{a0}\u{1f642}\u{a0}"),
        ("&nbsp;:)&nbsp;", "&nbsp;\u{1f642}&nbsp;"),
        (
            ":mrgreen:",
            "<img src=\"http://127.0.0.1:8081/wp-includes/images/smilies/mrgreen.png\" alt=\":mrgreen:\" class=\"wp-smiley\" style=\"height: 1em; max-height: 1em;\" />",
        ),
        (
            ":???: :?: :? :!: 8-O 8O ;) :-|",
            "\u{1f615} \u{2753} \u{1f615} \u{2757} \u{1f62f} \u{1f62f} \u{1f609} \u{1f610}",
        ),
        ("x:mrgreen:", "x:mrgreen:"),
        (":??", ":??"),
    ]);
}

#[test]
fn smilies_ignored_elements() {
    converts(&[
        ("<p> :) </p>", "<p> \u{1f642} </p>"),
        ("<code> :) </code> :)", "<code> :) </code> \u{1f642}"),
        (
            "<code class=\"x\"> :) </code> :)",
            "<code class=\"x\"> :) </code> \u{1f642}",
        ),
        ("<pre> :) </pre> :)", "<pre> :) </pre> \u{1f642}"),
        (
            "<style> :) </style><script> :) </script><textarea> :) </textarea> :)",
            "<style> :) </style><script> :) </script><textarea> :) </textarea> \u{1f642}",
        ),
        ("<codex> :) </codex> :)", "<codex> :) </codex> :)"),
        ("<code> :) </CODE> :)", "<code> :) </CODE> :)"),
        ("<CODE> :) </CODE> :)", "<CODE> \u{1f642} </CODE> \u{1f642}"),
        (
            "<code><pre> :) </pre> :) </code> :)",
            "<code><pre> :) </pre> :) </code> \u{1f642}",
        ),
        ("<code> :) </code > :)", "<code> :) </code > :)"),
        ("<p><a :)", "<p><a :)"),
        ("<a :)", "<a :)"),
        ("x<a :)", "x<a \u{1f642}"),
        (":) >", "\u{1f642} >"),
        ("<p title=\":)\"> :)", "<p title=\":)\"> \u{1f642}"),
        ("<code :)", "<code :)"),
    ]);
}

#[test]
fn convert_chars_encodes_bare_ampersands() {
    // convert_chars() in PHP WordPress 7.1.3.
    for (text, php) in [
        ("a & b", "a &#038; b"),
        ("&amp;", "&amp;"),
        ("&x;", "&#038;x;"),
        ("&#1;", "&#1;"),
        ("&abcdefghi;", "&abcdefghi;"),
        ("&&amp;", "&&amp;"),
        ("&", "&"),
        ("&AMP;x", "&AMP;x"),
        ("&a5;", "&#038;a5;"),
        ("x&\n", "x&#038;\n"),
    ] {
        assert_eq!(convert_chars(text.as_bytes()), php.as_bytes(), "{text:?}");
    }
}

#[test]
fn capital_p_dangit_in_titles() {
    for (text, php) in [
        ("Wordpress", "WordPress"),
        ("wordpress Wordpress!", "wordpress WordPress!"),
        ("WordPress", "WordPress"),
        ("Wordpres", "Wordpres"),
    ] {
        assert_eq!(
            capital_p_dangit_title(text.as_bytes()),
            php.as_bytes(),
            "{text:?}"
        );
    }
}

#[test]
fn sanitize_title_like_php() {
    // sanitize_title() in PHP WordPress 7.1.3.
    for (title, php) in [
        ("core/group", "core-group"),
        ("is-layout-flow", "is-layout-flow"),
        ("Space Between", "space-between"),
        ("  A.b--c  ", "a-b-c"),
        ("x&amp;y", "xy"),
        ("<b>t</b>%41%zz", "t%41zz"),
        ("columns-3", "columns-3"),
        ("a_b", "a_b"),
        ("t\tab\nc", "tabc"),
        ("a & b;c", "a-c"),
        ("&\n;x", "x"),
        ("100%", "100"),
        ("a%c2%a0b%c2%adc%e2%80%80d%c3%97e", "a-bc-dxe"),
        ("-x-", "x"),
        ("x&;y", "xy"),
        ("&#8212;z", "z"),
    ] {
        assert_eq!(
            String::from_utf8(sanitize_title(title.as_bytes())).unwrap(),
            php,
            "{title:?}"
        );
    }
}

/// `reference/formatting/golden.php accents`: every code point up to U+20FF
/// that `remove_accents()` changes, the rest unchanged, and mixed, decomposed,
/// Latin-1 and invalid UTF-8 cases, with `sanitize_title()` of each.
#[test]
fn remove_accents_matches_php() {
    let golden = include_str!("../../tests/golden/remove-accents.tsv");
    let mut changed = std::collections::HashSet::new();
    let mut failures = Vec::new();
    for line in golden.lines() {
        let mut fields = line.split('\t').map(hyscribe_testkit::unhex);
        let (text, php, title) = (
            fields.next().unwrap(),
            fields.next().unwrap(),
            fields.next().unwrap(),
        );
        changed.insert(text.clone());
        let ours = (remove_accents(&text).into_owned(), sanitize_title(&text));
        if ours != (php.clone(), title.clone()) {
            failures.push(format!("{text:x?}: php {php:x?} {title:x?} ours {ours:x?}"));
        }
    }
    for c in (0x80..=0x20ff).filter_map(char::from_u32) {
        let text = c.to_string().into_bytes();
        if !changed.contains(&text) && *remove_accents(&text) != *text {
            failures.push(format!("{c:?} changed"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert_eq!(golden.lines().count(), 403);
}

/// Every case of `reference/formatting/sanitize-query-golden.php`.
#[test]
fn sanitize_title_for_query_matches_php() {
    let golden = include_str!("../../tests/golden/sanitize-title-query.tsv");
    let mut failures = Vec::new();
    for line in golden.lines() {
        let mut fields = line.split('\t').map(hyscribe_testkit::unhex);
        let (title, php) = (fields.next().unwrap(), fields.next().unwrap());
        let ours = sanitize_title_for_query(&title);
        if ours != php {
            failures.push(format!(
                "{:?}: php {:?} ours {:?}",
                String::from_utf8_lossy(&title),
                String::from_utf8_lossy(&php),
                String::from_utf8_lossy(&ours)
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert_eq!(golden.lines().count(), 58);
}

#[test]
fn sanitize_text_field_matches_php() {
    let golden = include_str!("../../tests/golden/sanitize-text-field.tsv");
    let mut failures = Vec::new();
    for line in golden.lines() {
        let mut fields = line.split('\t').map(hyscribe_testkit::unhex);
        let (text, php) = (fields.next().unwrap(), fields.next().unwrap());
        let ours = sanitize_text_field(&text);
        if ours != php {
            failures.push(format!("{text:x?}: php {php:x?} ours {ours:x?}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert_eq!(golden.lines().count(), 1535);
}

/// Random strings of `characters`, 60,000 of up to 40.
fn random(characters: &[u8]) -> impl Iterator<Item = Vec<u8>> {
    let mut state = 1_u32;
    (0..60_000).map(move |n| {
        (0..n % 41)
            .map(|_| {
                state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                characters[(state >> 16) as usize % characters.len()]
            })
            .collect()
    })
}

/// PHP's rounds, each taking one octet off wherever it is, then the spaces
/// left collapsed again.
#[test]
fn octets_go_as_in_rounds() {
    let collapsed =
        |text: &[u8]| hyscribe_phpser::php_trim(&hyscribe_kses::collapse_breaks(text)).to_vec();
    for text in random(b"%%%%4aFgx \n\0") {
        let mut rounds = collapsed(&text);
        while let Some(octet) = rounds
            .windows(3)
            .find(|w| w[0] == b'%' && w[1].is_ascii_hexdigit() && w[2].is_ascii_hexdigit())
            .map(<[u8]>::to_vec)
        {
            rounds = replace(&rounds, &octet, b"");
        }
        assert_eq!(sanitize_text_field(&text), collapsed(&rounds), "{text:?}");
    }
}

/// `/&.+?;/` tried at each character in turn.
#[test]
fn entities_go_as_the_pattern_finds_them() {
    for text in random(b"&&&&;;;ab\n") {
        let mut out = Vec::new();
        let mut at = 0;
        while at < text.len() {
            let line = text[at..].split(|&b| b == b'\n').next().unwrap();
            let end = line.iter().skip(2).position(|&b| b == b';');
            match end.filter(|_| text[at] == b'&') {
                Some(end) => at += end + 3,
                None => {
                    out.push(text[at]);
                    at += 1;
                }
            }
        }
        assert_eq!(without_entities(&text), out, "{text:?}");
    }
}

/// The names and texts a visitor may post are as long as a body: a search
/// of the rest at each character would take many minutes.
#[test]
fn a_whole_body_is_sanitized_in_one_pass() {
    let long = 2 << 20;
    let nested = [b"%".repeat(long / 3), b"41".repeat(long / 3)].concat();
    assert_eq!(sanitize_text_field(&nested), b"");
    let (letters, entities) = (b"a".repeat(long), b"&".repeat(long));
    assert_eq!(sanitize_user(&letters), letters);
    assert_eq!(sanitize_user(&entities), entities);
    assert_eq!(sanitize_title(&[&entities[..], b"\xff"].concat()), b"");
}

#[test]
fn sanitize_user_matches_php() {
    let golden = include_str!("../../tests/golden/sanitize-user.tsv");
    let mut failures = Vec::new();
    for line in golden.lines() {
        let mut fields = line.split('\t').map(hyscribe_testkit::unhex);
        let (text, php) = (fields.next().unwrap(), fields.next().unwrap());
        let ours = sanitize_user(&text);
        if ours != php {
            failures.push(format!("{text:x?}: php {php:x?} ours {ours:x?}"));
        }
        let (php, ours) = (fields.next().unwrap(), sanitize_user_strict(&text));
        if ours != php {
            failures.push(format!("{text:x?}: strict php {php:x?} ours {ours:x?}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert_eq!(golden.lines().count(), 1532);
}

/// The admin's display filters of user names and emails, as PHP runs them
/// (`reference/formatting/golden.php user-display`).
#[test]
fn user_fields_display_as_php_s() {
    let golden = include_str!("../../tests/golden/user-display.tsv");
    let mut failures = Vec::new();
    for line in golden.lines() {
        let f: Vec<Vec<u8>> = line.split('\t').map(hyscribe_testkit::unhex).collect();
        if user_name_display(&f[0]) != f[1] || user_email_display(&f[0]) != f[2] {
            failures.push(line.to_string());
        }
    }
    assert!(
        failures.is_empty(),
        "{} of {}: {:?}",
        failures.len(),
        golden.lines().count(),
        failures.first()
    );
}

#[test]
fn whitespace_normalizes_as_php() {
    assert_eq!(normalize_whitespace(b" a\r\n\n b \t c\t"), b"a\n b c");
    assert_eq!(normalize_whitespace(b"a\n\tb"), b"a\n b");
    assert_eq!(normalize_whitespace(b"a  \n\nb"), b"a \nb");
}

/// `html_entity_decode()` leaves references to controls but tab and line
/// ends as written, as `reference/url-details/parse-golden.php` shows, and
/// a single quote's under `ENT_COMPAT` only.
#[test]
fn entity_decoding_leaves_controls_and_quotes_as_php_does() {
    let text = b"&#1;&#9;&#10;&#13;&#31;&#32;&#126;&#127;&#159;&#160;&#39;&#x27;&quot;";
    let kept = "&#1;\t\n\r&#31; ~&#127;&#159;\u{a0}";
    assert_eq!(
        String::from_utf8(html_entity_decode(text)).unwrap(),
        format!("{kept}&#39;&#x27;\"")
    );
    assert_eq!(
        String::from_utf8(html_entity_decode_quotes(text)).unwrap(),
        format!("{kept}''\"")
    );
}

/// Entity decoding is linear: a reference is read only up to its first
/// byte that is neither a letter, a digit nor `#`, so a megabyte with no
/// `;` decodes at once, where reading to the next `;` took minutes.
#[test]
fn entity_decoding_is_linear() {
    let started = std::time::Instant::now();
    let size = 1 << 20;
    for text in [
        b"a".repeat(size),
        b"&".repeat(size),
        b"&a".repeat(size / 2),
        b"&#1".repeat(size / 3),
    ] {
        assert_eq!(html_entity_decode(&text), text);
        assert_eq!(html_entity_decode_quotes(&text), text);
        assert_eq!(ent2ncr(&text), text);
    }
    assert!(started.elapsed().as_secs() < 10, "{:?}", started.elapsed());
    // A reference ends at its `;`; another byte before it leaves it as is.
    let decoded = html_entity_decode(b"&amp;&am p;&a#mp;&#65;&#x;&");
    assert_eq!(decoded, b"&&am p;&a#mp;A&#x;&");
    assert_eq!(ent2ncr(b"&nbsp;x&nbsp"), b"&#160;x&nbsp");
}

/// `strpos()` skips over the literal's first byte where the rest differs.
#[test]
fn find_passes_false_starts() {
    assert_eq!(find(b"aab aabc", 0, b"aabc"), Some(4));
    assert_eq!(find(b"aab aabc", 1, b"aab"), Some(4));
    assert_eq!(find(b"aab", 0, b"aabc"), None);
    assert_eq!(find(b"ab", 5, b"a"), None);
    assert_eq!(find(b"ab", 1, b""), Some(1));
}

/// A match of no length takes its byte; others copy what lies between.
#[test]
fn matches_replace_around_what_they_keep() {
    let none = replace_matches(b"abc", |_, _| None);
    assert_eq!(none, (b"abc".to_vec(), 0));
    let empty = replace_matches(b"abc", |_, _| Some((0, b"-".to_vec())));
    assert_eq!(empty, (b"---".to_vec(), 3));
    let long = replace_matches(b"xabyabz", |s, i| {
        has(s, i, b"ab").then(|| (2, b"_".to_vec()))
    });
    assert_eq!(long, (b"x_y_z".to_vec(), 2));
    assert_eq!(replaced(b"xyz", b"q", b"r"), None);
    assert_eq!(replaced(b"xqz", b"q", b"r"), Some(b"xrz".to_vec()));
}

#[test]
fn slugs_truncate_as_php() {
    assert_eq!(wp_truncate_slug(b"abc-", 10), b"abc");
    assert_eq!(wp_truncate_slug(b"abcd", 4), b"abcd");
    assert_eq!(wp_truncate_slug(b"abcdef", 3), b"abc");
    assert_eq!(wp_truncate_slug(b"ab-cd", 3), b"ab");
    // A percent-encoded slug is cut on a character boundary.
    assert_eq!(wp_truncate_slug(b"%c3%a9%c3%a9", 6), b"%c3%a9");
    assert_eq!(wp_truncate_slug(b"%c3%a9%c3%a9", 8), b"%c3%a9");
    assert_eq!(wp_truncate_slug(b"a-%e2%82%ac", 7), b"a");
    assert_eq!(wp_truncate_slug(b"%e2%82%ac", 9), b"%e2%82%ac");
    assert_eq!(wp_truncate_slug(b"%f0%9f%98%80", 12), b"%f0%9f%98%80");
    assert_eq!(wp_truncate_slug(b"%f0%9f%98%80", 11), b"");
}

#[test]
fn uri_encoding_counts_bytes() {
    assert_eq!(utf8_uri_encode("aé".as_bytes(), 0, false), b"a%c3%a9");
    assert_eq!(utf8_uri_encode(b"a b", 0, true), b"a%20b");
    assert_eq!(utf8_uri_encode(b"a b", 4, true), b"a%20");
    assert_eq!(utf8_uri_encode(b"abc", 2, false), b"ab");
    assert_eq!(utf8_uri_encode("éé".as_bytes(), 8, false), b"%c3%a9");
    assert_eq!(utf8_uri_encode("€".as_bytes(), 8, false), b"");
}

/// `illegal_user_logins` as PHP reads it: a list of names compared without
/// regard to case, an answer that is no list as a list of itself, numbers
/// by their digits, and an entry that is no scalar naming nothing.
#[test]
fn illegal_logins_read_as_php_reads_them() {
    use hyscribe_phpser::{Float, Key};
    let text = |name: &str| Value::String(name.as_bytes().to_vec());
    let list = |entries: Vec<Value>| {
        let entries = entries.into_iter().zip(0..);
        Value::Array(entries.map(|(entry, n)| (Key::Int(n), entry)).collect())
    };
    let listed = |answer: Value, login: &str| {
        let answers = [("illegal_user_logins", answer)];
        let (listed, fired) =
            hyscribe_testkit::hooks::recorded(&answers, || illegal_user_login(login.as_bytes()));
        // The filter is asked with no list, no arguments.
        assert_eq!(
            fired,
            [("illegal_user_logins".into(), Value::Array(vec![]), vec![])]
        );
        listed
    };
    let names = list(vec![text("Admin"), text("root")]);
    for (login, expected) in [
        ("admin", true),
        ("ADMIN", true),
        ("Root", true),
        ("administrator", false),
        ("", false),
    ] {
        assert_eq!(listed(names.clone(), login), expected, "{login}");
    }
    let scalars = list(vec![
        Value::Int(123),
        Value::Float(Float::from_f64(1.5)),
        Value::Bool(true),
    ]);
    for (login, expected) in [("123", true), ("1.5", true), ("1", true), ("2", false)] {
        assert_eq!(listed(scalars.clone(), login), expected, "{login}");
    }
    let nested = list(vec![list(vec![text("deep")]), Value::Null]);
    assert!(!listed(nested.clone(), "deep") && !listed(nested.clone(), "Array"));
    assert!(listed(nested, ""));
    assert!(listed(text("single"), "SINGLE") && !listed(text("single"), "other"));
    assert!(listed(Value::Int(7), "7") && !listed(Value::Bool(false), "x"));
    assert!(!listed(Value::Null, "x") && !listed(Value::Array(vec![]), "x"));
    // `(array) null` is no list at all, so no empty login either, where
    // `false` makes a list of an empty string.
    assert!(!listed(Value::Null, "") && listed(Value::Bool(false), ""));
    // With no extension attached nothing is listed.
    assert!(!illegal_user_login(b"admin"));
}

/// The messages of the errors `wp_insert_user()` and `wp_update_user()`
/// return, each as `wp-includes/user.php` words it; any other code has none.
#[test]
fn insert_errors_have_the_messages_of_wp_insert_user() {
    for (code, message) in [
        ("invalid_user_id", "Invalid user ID."),
        (
            "empty_user_login",
            "Cannot create a user with an empty login name.",
        ),
        (
            "user_login_too_long",
            "Username may not be longer than 60 characters.",
        ),
        (
            "existing_user_login",
            "Sorry, that username already exists!",
        ),
        ("invalid_username", "Sorry, that username is not allowed."),
        (
            "empty_user_nicename",
            "Cannot create a user with an empty nicename.",
        ),
        (
            "user_nicename_too_long",
            "Nicename may not be longer than 50 characters.",
        ),
        (
            "existing_user_email",
            "Sorry, that email address is already used!",
        ),
        (
            "user_url_too_long",
            "User URL may not be longer than 100 characters.",
        ),
        (
            "user_not_stored",
            "The email address may not be longer than 100 characters, nor the display name than 250.",
        ),
    ] {
        assert_eq!(insert_error_message(code), Some(message), "{code}");
    }
    assert_eq!(insert_error_message("another_code"), None);
    assert_eq!(insert_error_message(""), None);
}

/// A text longer than the bound is still named once, as nothing repeats.
#[test]
fn a_long_value_is_named_once() {
    let long = vec![b'x'; 9 << 20];
    assert!(sprintf(b"%s", &[&long]).is_some_and(|made| made == long));
    assert_eq!(sprintf(b"%1$s and %1$s", &[&long]), None);
    assert!(expand(b"%", b"%", &long).is_some_and(|made| made == long));
    assert_eq!(expand(b"% and %", b"%", &long), None);
    assert_eq!(
        expand(b"[%link%link]", b"%link", b"a"),
        Some(b"[aa]".to_vec())
    );
    assert!(repeats(1, long.len()) && repeats(0, long.len()));
    assert!(!repeats(2, long.len()));
}

/// `sanitize_title()` runs `remove_accents()` in the `save` context, then
/// `sanitize_title_with_dashes()` at priority 10 among extension callbacks
/// on `sanitize_title`, and falls back when the answer is empty or `false`.
#[test]
fn sanitize_title_fires_its_filter_around_core() {
    use std::sync::{Arc, Mutex};

    use hyscribe_model::hooks::{Dispatch, scoped};

    struct Hook {
        priority: i32,
        answer: Value,
        seen: Mutex<Vec<(Value, Vec<Value>)>>,
    }
    impl Dispatch for Hook {
        fn attached(&self, hook: &str) -> bool {
            hook == "sanitize_title"
        }

        fn filter(&self, _: &str, value: Value, args: &[Value]) -> Value {
            self.seen.lock().unwrap().push((value, args.to_vec()));
            self.answer.clone()
        }

        fn filtering(
            &self,
            hook: &str,
            value: Value,
            args: &[Value],
            core: &mut dyn FnMut(Option<i32>, Value) -> Value,
        ) -> Value {
            let value = core(Some(self.priority), value);
            let value = self.filter(hook, value, args);
            core(None, value)
        }

        fn action(&self, _: &str, _: &[Value]) {}
    }
    let text = |s: &str| Value::String(s.as_bytes().to_vec());
    // Without a filter: save removes accents, query does not, empty falls back.
    assert_eq!(
        sanitize_title_with("Caf\u{e9}".as_bytes(), b"fb", b"save"),
        b"cafe"
    );
    assert_eq!(
        sanitize_title_with("Caf\u{e9}".as_bytes(), b"fb", b"query"),
        b"caf%c3%a9"
    );
    assert_eq!(sanitize_title_with(b"!!!", b"fb", b"save"), b"fb");
    // Priority 5 runs before core's 10: receives accent-stripped value in save,
    // raw value in query/display, and core sanitizes its answer.
    let early = Arc::new(Hook {
        priority: 5,
        answer: text("A B"),
        seen: Mutex::default(),
    });
    let dispatch: Arc<dyn Dispatch> = early.clone();
    let save = scoped(&dispatch, || sanitize_title("Caf\u{e9}".as_bytes()));
    let query = scoped(&dispatch, || {
        sanitize_title_for_query("Caf\u{e9}".as_bytes())
    });
    let display = scoped(&dispatch, || {
        sanitize_title_with("Caf\u{e9}".as_bytes(), b"fb", b"display")
    });
    assert_eq!(
        (save, query, display),
        (b"a-b".to_vec(), b"a-b".to_vec(), b"a-b".to_vec())
    );
    assert_eq!(
        *early.seen.lock().unwrap(),
        [
            (text("Cafe"), vec![text("Caf\u{e9}"), text("save")]),
            (text("Caf\u{e9}"), vec![text("Caf\u{e9}"), text("query")]),
            (text("Caf\u{e9}"), vec![text("Caf\u{e9}"), text("display")]),
        ]
    );
    // Priority 10 runs after core's 10: receives the dashed slug and can
    // replace it, return empty or false for fallback, or return another scalar.
    let run_after = |answer: Value| {
        let late = Arc::new(Hook {
            priority: 10,
            answer,
            seen: Mutex::default(),
        });
        let dispatch: Arc<dyn Dispatch> = late.clone();
        let slug = scoped(&dispatch, || {
            sanitize_title_with(b"Hello World", b"fb", b"save")
        });
        (slug, late.seen.lock().unwrap().clone())
    };
    let (custom, seen) = run_after(text("Custom_Slug"));
    assert_eq!(custom, b"Custom_Slug");
    assert_eq!(
        seen,
        [(text("hello-world"), vec![text("Hello World"), text("save")])]
    );
    assert_eq!(run_after(text("")).0, b"fb");
    assert_eq!(run_after(Value::Bool(false)).0, b"fb");
    assert_eq!(run_after(Value::Int(7)).0, b"7");
}
