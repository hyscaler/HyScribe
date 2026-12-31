// SPDX-License-Identifier: AGPL-3.0-or-later

use hyscribe_phpser::{Value, encode};
use hyscribe_testkit::unhex;

use super::*;
use crate::header::getimagesize;
use crate::meta::{SiteText, wp_read_image_metadata};
use crate::tests::corpus;

/// The small JPEG with an APP1 segment of each of `bodies` after its start,
/// as `reference/uploads/alt-golden.php` makes it.
fn with_segments(bodies: &[Vec<u8>]) -> Vec<u8> {
    let photo = corpus("small.jpg");
    let mut out = vec![0xFF, 0xD8];
    for body in bodies {
        out.extend([0xFF, 0xE1]);
        out.extend(((body.len() + 2) as u16).to_be_bytes());
        out.extend(body);
    }
    out.extend(&photo[2..]);
    out
}

/// The cases of `alt.tsv` that PHP answers where this reader is
/// [`Unported`], each for a reason.
const UNPORTED: [&str; 17] = [
    "locale-with-quote",
    "locale-short-with-quote",
    "locale-with-double-quote",
    "locale-not-ascii",
    "locale-cut-in-a-letter",
    "xmpmeta-without-rdf",
    "without-description",
    "undeclared-prefix-elsewhere",
    "undeclared-prefix-attribute",
    "undeclared-prefix-before",
    "undeclared-iptc-prefix",
    "xml-prefix-redeclared",
    "xml-declaration-inside",
    "lang-in-other-namespace",
    "stray-end-first",
    "rdf-bound-empty",
    "xmlns-prefix-declared",
];

#[test]
fn matches_wp_read_image_metadata_over_xmp_packets() {
    let (mut cases, mut wrong) = (0, Vec::new());
    for line in include_str!("../../../tests/golden/alt.tsv").lines() {
        let mut fields = line.split('\t').skip(1);
        let name = fields.next().unwrap();
        let locale = unhex(fields.next().unwrap());
        let bodies: Vec<Vec<u8>> = fields.next().unwrap().split(',').map(unhex).collect();
        let result = fields.next().unwrap();
        let file = with_segments(&bodies);
        let site = SiteText {
            locale,
            ..SiteText::default()
        };
        let size = getimagesize(&file).unwrap();
        let ours = wp_read_image_metadata(&file, &size, &site).map(|m| encode(&Value::Array(m)));
        let php = (result != "error").then(|| unhex(result));
        let matches = if UNPORTED.contains(&name) {
            ours == Err(Unported) && php.is_some()
        } else {
            ours.clone().ok() == php
        };
        if !matches {
            // The `alt` of each, the last field of the metadata.
            let show = |bytes: Option<&[u8]>| {
                let text = String::from_utf8_lossy(bytes.unwrap_or(b"-")).into_owned();
                text.split("\"alt\";").nth(1).unwrap_or("-").to_string()
            };
            wrong.push(format!(
                "{name}: ours {} php {}",
                show(ours.as_deref().ok()),
                show(php.as_deref())
            ));
        }
        cases += 1;
    }
    assert_eq!(wrong, Vec::<String>::new());
    assert_eq!(cases, 159);
}

/// A packet of `body` between the tags of a root that binds only `x`.
fn packet(body: &str) -> Vec<u8> {
    format!("<x:xmpmeta xmlns:x=\"adobe:ns:meta/\">{body}</x:xmpmeta>").into_bytes()
}

#[test]
fn leaves_what_it_cannot_tell_from_libxml() {
    let alt = |file: &[u8], locale: &[u8]| alt_text(file, locale);
    let simple = packet("");
    assert_eq!(alt(&simple, b"en_US"), Ok(Vec::new()));
    // A name beyond libxml's own limit, a packet beyond its text node, a
    // locale that could end the XPath text.
    let long = packet(&format!("<{}/>", "a".repeat(MAX_NAME + 1)));
    assert_eq!(alt(&long, b"en_US"), Err(Unported));
    let name = packet(&format!("<{}/>", "a".repeat(MAX_NAME)));
    assert_eq!(alt(&name, b"en_US"), Ok(Vec::new()));
    let attribute = packet(&format!("<a {}=\"v\"/>", "a".repeat(MAX_NAME + 1)));
    assert_eq!(alt(&attribute, b"en_US"), Err(Unported));
    let attribute = packet(&format!("<a {}=\"v\"/>", "a".repeat(MAX_NAME)));
    assert_eq!(alt(&attribute, b"en_US"), Ok(Vec::new()));
    let mut big = packet("");
    big.splice(big.len() - 12..big.len() - 12, vec![b' '; MAX_XMP]);
    assert_eq!(alt(&big, b"en_US"), Err(Unported));
    let packet_len = packet("").len();
    let exact = packet(&" ".repeat(MAX_XMP - packet_len));
    assert_eq!(exact.len(), MAX_XMP);
    assert_eq!(alt(&exact, b"en_US"), Ok(Vec::new()));
    assert_eq!(alt(&simple, b"en'US"), Err(Unported));
    assert_eq!(alt(&simple, b"e\"S"), Err(Unported));
    // No packet at all, or the end of one before its start.
    assert_eq!(alt(b"<x:xmpmeta>", b"en_US"), Ok(Vec::new()));
    assert_eq!(alt(b"</x:xmpmeta>", b"en_US"), Ok(Vec::new()));
    assert_eq!(alt(b"</x:xmpmeta><x:xmpmeta>", b"en_US"), Err(Unported));
}

/// Text after a root that closed itself, or none that opens, gives no alt text.
#[test]
fn text_outside_the_root_gives_no_alt_text() {
    let closed = b"<x:xmpmeta xmlns:x=\"adobe:ns:meta/\"/>tail</x:xmpmeta>";
    assert_eq!(alt_text(closed, b"en_US"), Ok(Vec::new()));
}
