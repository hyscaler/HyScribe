// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;
use crate::embed::tests::Embeds;

/// `wp_embed_defaults()` without a `$content_width`.
const DEFAULTS: Size = Size {
    width: 500,
    height: 750,
};

/// `oembed_result` sees every embed and can drop one.
#[derive(Debug)]
struct Dropping;

impl crate::outbound::Hooks for Dropping {
    fn oembed_result(&self, html: Option<Vec<u8>>, url: &[u8], _: Size) -> Option<Vec<u8>> {
        // An empty embed fails as `false` does.
        html.map(|html| {
            if url.ends_with(b"link.html") {
                Vec::new()
            } else {
                html
            }
        })
    }

    fn embed_oembed_html(&self, html: Vec<u8>, _: &[u8], _: Size, post: u64) -> Vec<u8> {
        [format!("<!-- {post} -->").into_bytes(), html].concat()
    }
}

#[test]
fn hooks_change_results() {
    let mut site = Embeds::new();
    site.hooks = Box::new(Dropping);
    let page = |name: &str| format!("http://pages.test:8080/oembed/{name}.html").into_bytes();
    assert!(matches!(
        wp_oembed_get(&site, &page("link"), DEFAULTS),
        Got::Failed
    ));
    assert!(matches!(
        wp_oembed_get(&site, &page("photo"), DEFAULTS),
        Got::Html(_)
    ));
    let theme = crate::theme::twentytwentyfive();
    let request = crate::site::Request {
        post: Some(1),
        ..Default::default()
    };
    let html = crate::template::Renderer::new(&theme, &site, &request).autoembed(&page("photo"));
    assert!(html.starts_with(b"<!-- 1 --><a href="));
}

#[test]
fn reads_link_attributes_as_shortcodes_do() {
    let atts = attributes(br#" a="1" B='2' c=3 "quoted" d=  e=5 f g="x"#);
    let names: Vec<_> = atts
        .iter()
        .map(|(k, v)| (k.as_slice(), v.as_slice()))
        .collect();
    assert_eq!(
        names,
        [
            (&b"a"[..], &b"1"[..]),
            (b"b", b"2"),
            (b"c", b"3"),
            // `\s*` after `=` runs on to the next value, as in PHP.
            (b"d", b"e=5")
        ]
    );
    assert_eq!(
        links(b"<link a=b/><LINK c=d><link><link e=f"),
        [&b" a=b"[..], b" c=d"]
    );
    assert_eq!(
        htmlspecialchars_decode(b"&amp;&quot;&#039;&#39;&lt;&gt;&apos;"),
        b"&\"''<>&apos;"
    );
}

#[test]
fn reads_xml_answers() {
    let data =
        parse_xml(b"<oembed><type>rich</type><type>video</type><html>a<b>x</b>c</html></oembed>")
            .unwrap();
    assert_eq!(
        property(&data, b"type"),
        Some(&Value::String(b"video".to_vec()))
    );
    assert_eq!(
        property(&data, b"html"),
        Some(&Value::String(b"ac".to_vec()))
    );
    assert!(parse_xml(b"<oembed>").is_none());
    assert!(parse_json(b" [1] ").is_none());
    assert!(parse_json(b"{}").is_none());
}

#[test]
fn only_known_types_make_html() {
    let site = Embeds::new();
    let data = |json: &str| parse_json(json.as_bytes()).unwrap();
    assert_eq!(
        data2html(&site, &data(r#"{"type":1,"html":"x"}"#), b"u"),
        None
    );
    assert_eq!(
        data2html(&site, &data(r#"{"type":"other","html":"x"}"#), b"u"),
        None
    );
}

#[test]
fn incomplete_answers_make_no_html() {
    let site = Embeds::new();
    for json in [
        r#"{"a":1}"#,
        r#"{"type":"photo","width":1,"height":1}"#,
        r#"{"type":"photo","url":"u","width":1,"height":"x"}"#,
        r#"{"type":"rich"}"#,
        r#"{"type":"link"}"#,
    ] {
        let data = parse_json(json.as_bytes()).unwrap();
        assert_eq!(data2html(&site, &data, b"u"), None, "{json}");
    }
    assert!(parse_json(b"{x").is_none());
    let data = parse_json(br#"{"title":"T"}"#).unwrap();
    let titled = iframe_title(b"<iframe src=x".to_vec(), &data);
    assert_eq!(titled, b"<iframe title=\"T\" src=x");
    for html in [&b"<a></iframe>"[..], b"<b>x</b></iframe>"] {
        assert_eq!(filter_oembed_result(&site, html.to_vec(), b"u"), None);
    }
    let bare = filter_oembed_result(&site, b"<iframe></iframe>".to_vec(), b"u").unwrap();
    assert!(bare.starts_with(b"<iframe class=\"wp-embedded-content\""));
    for html in [&b" src=x"[..], b" src=\"abc", b" src=\"a\nb\""] {
        assert_eq!(source(html), None);
    }
}

#[test]
fn matches_providers_as_their_patterns_say() {
    let site = Embeds::new();
    assert!(get_provider(&site, b"https://WWW.YOUTUBE.COM/watch?v=x").is_some());
    assert!(get_provider(&site, b"https://VIDEOPRESS.com/v/x").is_none());
    let videopress = get_provider(&site, b"https://videopress.com/v/x").unwrap();
    assert!(videopress.ends_with(b"?for=http%3A%2F%2F127.0.0.1%3A8081"));
    let page = b"http://pages.test:8080/oembed/rich.html";
    assert!(matches!(wp_oembed_get(&site, page, DEFAULTS), Got::Html(_)));
    assert_eq!(*site.limits.borrow(), [Some(153_600), None]);
}

#[test]
fn discovers_links_as_php_does() {
    let link = br#"<link type="application/json+oembed" href="x&amp;y">"#;
    // `</head>` at the start counts as not found, so the whole page is read.
    assert_eq!(
        discovered(&[&b"</head>"[..], link].concat()),
        Some(b"x&y".to_vec())
    );
    assert_eq!(discovered(&[&b"<p></head>"[..], link].concat()), None);
    let data = parse_json(br#"{"type":"link","title":""}"#).unwrap();
    assert_eq!(data2html(&Embeds::new(), &data, b"u"), None);
    for (text, expected) in [
        (&b" =x a=1"[..], vec![(&b"a"[..], &b"1"[..])]),
        (b"a=", vec![]),
        (b"ab=cd e=f", vec![(b"ab", b"cd"), (b"e", b"f")]),
        (b"'q'r=1", vec![]),
        (b"a=1x=2", vec![(b"a", b"1x=2")]),
    ] {
        let atts = attributes(text);
        let found: Vec<_> = atts
            .iter()
            .map(|(k, v)| (k.as_slice(), v.as_slice()))
            .collect();
        assert_eq!(found, expected, "{text:?}");
    }
}

#[test]
fn titles_frames_and_keeps_secrets() {
    let data = parse_json(br#"{"title":"D"}"#).unwrap();
    let titled = iframe_title(
        br#"<p>x</p><iframe title="A" src="y"></iframe>"#.to_vec(),
        &data,
    );
    assert_eq!(titled, br#"<p>x</p><iframe title="A" src="y"></iframe>"#);
    let only = iframe_title(br#"<iframe title="A"></iframe>"#.to_vec(), &data);
    assert_eq!(only, br#"<iframe title="A" ></iframe>"#);
    let found = source(b" src=\"https://a\" x").unwrap();
    assert_eq!(
        found,
        (b" src=\"https://a\"".to_vec(), b'"', b"https://a".to_vec())
    );
    let secret = hyscribe_auth::generate_password(10, false).unwrap();
    assert_eq!(secret.len(), 10);
    assert!(secret.bytes().all(|b| b.is_ascii_alphanumeric()));
    let distinct: std::collections::HashSet<char> = secret.chars().collect();
    assert!(distinct.len() > 3, "{secret}");
}

/// The secret is ten letters and digits, new each time; a failing random
/// source drops the embed.
#[test]
fn secrets_are_ten_letters_and_digits_and_differ() {
    let site = Embeds::new();
    let html = br#"<iframe src="https://a.test/e"></iframe>"#;
    let secret_of = || {
        let out = filter_oembed_result(&site, html.to_vec(), b"u").unwrap();
        let text = String::from_utf8(out).unwrap();
        let at = text.find("data-secret=\"").unwrap() + 13;
        text.get(at..at + 10).unwrap().to_string()
    };
    let secrets: Vec<String> = (0..20).map(|_| secret_of()).collect();
    assert!(
        secrets
            .iter()
            .all(|s| s.bytes().all(|b| b.is_ascii_alphanumeric()))
    );
    assert_ne!(secrets[0], secrets[1]);
    let failing = |_: usize, _: bool| Err(std::io::Error::other("no source"));
    assert_eq!(filter_with(&site, html.to_vec(), b"u", failing), None);
}

/// A URL longer than a request line has no provider, as each pattern is
/// tried at each of its schemes.
#[test]
fn a_url_past_the_limit_has_no_provider() {
    let site = Embeds::new();
    let url = |length: usize| {
        let mut url = b"https://youtu.be/".to_vec();
        url.resize(length, b'a');
        url
    };
    assert!(get_provider(&site, &url(MAX_URL)).is_some());
    assert!(get_provider(&site, &url(MAX_URL + 1)).is_none());
    assert!(get_provider(&site, b"xhttp://youtu.be/a").is_some());
}

/// `_strip_newlines()` drops the line breaks of an answer that has any, keeps
/// those inside `<pre>` blocks of any case, and leaves a lone carriage
/// return.
#[test]
fn line_breaks_go_except_in_pre_blocks() {
    let strip = |html: &str| String::from_utf8(strip_newlines(html.as_bytes().to_vec())).unwrap();
    assert_eq!(strip("a <b>\r\nc</b>\nd\re"), "a <b>c</b>d\re");
    assert_eq!(strip("<pre>a\nb</pre>"), "<pre>a\nb</pre>");
    let pre = "<p>a\nb</p><PRE class=\"x\">l1\n  l2\r\n</Pre>\n<p>c</p>";
    assert_eq!(
        strip(pre),
        "<p>ab</p><PRE class=\"x\">l1\n  l2\r\n</Pre><p>c</p>"
    );
    // Two blocks alike are both kept, and a block with nothing in it takes
    // the next one's end.
    let twice = "x\n<pre>a\nb</pre>\ny<pre>a\nb</pre>";
    assert_eq!(strip(twice), "x<pre>a\nb</pre>y<pre>a\nb</pre>");
    assert_eq!(
        strip("<pre></pre>\n<pre>x\n</pre>\n"),
        "<pre></pre>\n<pre>x\n</pre>"
    );
    // A tag that is never closed, or never ends, holds nothing.
    assert_eq!(strip("a\n<pre>b\nc"), "a<pre>bc");
    assert_eq!(strip("a\n<pre b\nc</pre>"), "a<pre bc</pre>");
    assert_eq!(strip("a\n<pre b\nc"), "a<pre bc");
    // No line break, nothing to do.
    assert_eq!(strip("a <pre>b</pre> c"), "a <pre>b</pre> c");
    // Past the limit the answer keeps its breaks, whose cost it bounds.
    let many = "<pre>a</pre>\n".repeat(MAX_PRE + 1);
    assert_eq!(strip(&many), many);
    let limit = "<pre>a</pre>\n".repeat(MAX_PRE);
    assert_eq!(strip(&limit), "<pre>a</pre>".repeat(MAX_PRE));
}

/// The filter runs on the HTML of every type of answer, not only rich ones.
#[test]
fn every_type_of_answer_is_stripped() {
    let site = Embeds::new();
    let data = parse_json(br#"{"type":"link","title":"a\nb"}"#).unwrap();
    let html = data2html(&site, &data, b"http://u.test/").unwrap();
    assert_eq!(html, b"<a href=\"http://u.test/\">ab</a>");
}
