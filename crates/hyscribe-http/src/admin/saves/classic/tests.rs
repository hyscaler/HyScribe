// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;

const HOME: &str = "http://site.test";

fn linked(content: &str) -> Option<String> {
    let link = |id| format!("http://site.test/file-{id}/").into_bytes();
    attachment_links(content.as_bytes(), HOME, &link).map(|fixed| text(&fixed))
}

/// `_fix_attachment_links()` gives a link its attachment's permalink only
/// where `href` and `rel` name the same attachment of the site.
#[test]
fn attachment_links_take_the_permalink() {
    let anchor = |href: &str, rel: &str| format!("a <a href={href} rel={rel}>b</a> c");
    let fixed = linked(&anchor(
        "\"http://site.test/?attachment_id=7\"",
        "\"attachment wp-att-7\"",
    ));
    assert_eq!(
        fixed.as_deref(),
        Some("a <a href=\"http://site.test/file-7/\" rel=\"attachment wp-att-7\">b</a> c")
    );
    // Single quotes stay, and the scheme is not compared.
    let fixed = linked(&anchor(
        "'https://site.test/?attachment_id=7'",
        "'wp-att-7'",
    ));
    assert_eq!(
        fixed.as_deref(),
        Some("a <a href='http://site.test/file-7/' rel='wp-att-7'>b</a> c")
    );
    for (href, rel) in [
        ("\"http://site.test/?attachment_id=7\"", "\"wp-att-8\""),
        ("\"http://site.test/?attachment_id=7\"", "\"attachment\""),
        ("\"http://site.test/?attachment_id=7\"", "wp-att-7"),
        ("\"http://other.test/?attachment_id=7\"", "\"wp-att-7\""),
        ("\"http://site.test/?attachment_id=x\"", "\"wp-att-0\""),
        ("\"http://site.test/?attachment_id=7'", "\"wp-att-7\""),
        ("http://site.test/?attachment_id=7", "\"wp-att-7\""),
        ("\"http://site.test/?p=7\"", "\"wp-att-7\""),
    ] {
        assert_eq!(linked(&anchor(href, rel)), None, "{href} {rel}");
    }
    for cut in ["<a href=", "<a href=\"x", "<a href=\"x\"", "<a >x", "<a >"] {
        assert_eq!(linked(cut), None, "{cut}");
    }
    // The second of two links, and the same link twice.
    let one = "<a href=\"http://site.test/?attachment_id=7\" rel=\"wp-att-7\">b</a>";
    let fixed = linked(&format!("<a href=\"/\">x</a>{one}{one}")).unwrap();
    assert_eq!(fixed.matches("/file-7/").count(), 2);
}

/// The first `rel` with a quote that names an attachment counts, and the
/// last number in it.
#[test]
fn a_rel_attribute_names_its_attachment() {
    for (attributes, id) in [
        ("rel=\"wp-att-12\"", 12),
        ("rel=x rel='a wp-att-3'", 3),
        ("rel=\"tag\" rel=\"wp-att-4\"", 4),
        ("rel=\"wp-att-1 wp-att-2\"", 2),
        ("rel=\"wp-att-5", 5),
        ("rel=\"wp-att-x\"", 0),
        ("rel=", 0),
        ("", 0),
    ] {
        assert_eq!(rel_id(attributes.as_bytes()), id, "{attributes}");
    }
}

/// What the classic form does not send, or sends as text, is refused.
#[test]
fn other_fields_than_the_form_s_are_refused() {
    let sent = |name: &str, value: Value| {
        let mut data = Data(Vec::new());
        data.set(name, value);
        sent_by_the_form(&data).is_ok()
    };
    let word = || Value::String(b"x".to_vec());
    for name in [
        "_format_link_url",
        "id3_artist",
        "tags_input",
        "post_format",
    ] {
        assert!(!sent(name, word()), "{name}");
    }
    for name in ["content", "metavalue", "post_title"] {
        assert!(sent(name, word()), "{name}");
        assert!(!sent(name, Value::Array(Vec::new())), "{name}");
    }
    assert!(sent("meta", Value::Array(Vec::new())));
}
