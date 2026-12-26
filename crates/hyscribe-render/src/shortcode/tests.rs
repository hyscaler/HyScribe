// SPDX-License-Identifier: AGPL-3.0-or-later

use hyscribe_phpser::{Value, encode};
use hyscribe_testkit::unhex;

use super::*;
use crate::formatting::CORE_SHORTCODE_TAGS;

const GOLDEN: &str = include_str!("../../tests/golden/shortcodes.tsv");

/// The rows of one kind of `reference/shortcodes/golden.sh`: the input and
/// PHP's answer.
fn rows(kind: &str) -> Vec<(Vec<u8>, Vec<u8>)> {
    GOLDEN
        .lines()
        .map(|line| line.split('\t').collect::<Vec<&str>>())
        .filter(|fields| fields[0] == kind)
        .map(|fields| (unhex(fields[1]), unhex(fields[2])))
        .collect()
}

/// Every answer of `function` over the rows of `kind` is PHP's.
fn matches_php(kind: &str, function: impl Fn(&[u8]) -> Vec<u8>) -> usize {
    let rows = rows(kind);
    let failures: Vec<String> = rows
        .iter()
        .filter(|(input, php)| function(input) != *php)
        .map(|(input, php)| {
            format!(
                "{:?}\n  php:  {:?}\n  ours: {:?}",
                String::from_utf8_lossy(input),
                String::from_utf8_lossy(php),
                String::from_utf8_lossy(&function(input))
            )
        })
        .collect();
    assert!(
        failures.is_empty(),
        "{} differ:\n{}",
        failures.len(),
        failures.join("\n")
    );
    rows.len()
}

#[test]
fn parsed_attributes_match_php() {
    let cases = matches_php("atts", |text| {
        encode(&Value::Array(shortcode_parse_atts(text)))
    });
    assert_eq!(cases, 48);
}

#[test]
fn stripped_shortcodes_match_php() {
    let cases = matches_php("strip", |text| strip_shortcodes(text, &CORE_SHORTCODE_TAGS));
    assert_eq!(cases, 18);
}

#[test]
fn unwrapped_shortcodes_match_php() {
    let cases = matches_php("unautop", |text| {
        shortcode_unautop(text, &CORE_SHORTCODE_TAGS)
    });
    assert_eq!(cases, 27);
}

#[test]
fn tags_are_those_after_a_bracket_in_registration_order() {
    let registered: [&[u8]; 3] = [b"b", b"a", b"c"];
    assert_eq!(tags_in(&registered, b"no brackets a b"), [] as [&[u8]; 0]);
    assert_eq!(
        tags_in(&registered, b"[a] [b x] [c] [d]"),
        [b"b", b"a", b"c"]
    );
    // Names stop at the characters a tag cannot hold, and are whole.
    assert_eq!(
        tags_in(&registered, b"[a=1] [b/] [c<] [a&] [[b]"),
        [b"b", b"a", b"c"]
    );
    assert_eq!(
        tags_in(&registered, b"[ a] [] [\x01a] [ax] [bb]"),
        [] as [&[u8]; 0]
    );
}

#[test]
fn a_shortcode_is_found_with_its_parts() {
    let tags: [&[u8]; 2] = [b"one", b"two"];
    let text = b"a [[one x]] b [two y=1]body[/two]] c [one/] [one] [two";
    let mut seen = Vec::new();
    let out = replace_shortcodes(text, &tags, &mut |m| {
        seen.push((
            m.start,
            m.end,
            m.open,
            m.tag.to_vec(),
            m.atts.to_vec(),
            m.content.map(<[u8]>::to_vec),
            m.close,
        ));
        format!("<{}>", String::from_utf8_lossy(m.tag)).into_bytes()
    });
    assert_eq!(
        String::from_utf8(out).unwrap(),
        "a <one> b <two> c <one> <one> [two"
    );
    assert_eq!(
        seen[0],
        (2, 11, true, b"one".to_vec(), b" x".to_vec(), None, true)
    );
    assert_eq!(
        seen[1],
        (
            14,
            34,
            false,
            b"two".to_vec(),
            b" y=1".to_vec(),
            Some(b"body".to_vec()),
            true
        )
    );
}

#[test]
fn brackets_in_elements_are_hidden_until_unescaped() {
    let text = b"[a] <b title=\"[a]\">[a]</b> &#91;a&#93; <!-- [a] --> <i";
    let hidden = escape_brackets_in_elements(text);
    assert_eq!(
        String::from_utf8(hidden.clone()).unwrap(),
        "[a] <b title=\"&#91;a&#93;\">[a]</b> &#091;a&#093; <!-- &#91;a&#93; --> <i"
    );
    assert_eq!(
        String::from_utf8(unescape_invalid_shortcodes(&hidden)).unwrap(),
        "[a] <b title=\"[a]\">[a]</b> &#091;a&#093; <!-- [a] --> <i"
    );
}

#[test]
fn no_tags_leave_the_text_as_it_is() {
    assert_eq!(
        replace_shortcodes(b"[a]", &[], &mut |_| unreachable!()),
        b"[a]"
    );
    assert_eq!(shortcode_unautop(b"<p>[a]</p>", &[]), b"<p>[a]</p>");
}

#[test]
fn defaults_fill_what_the_attributes_do_not_name() {
    let atts = shortcode_parse_atts(b"b=2 c=\"x\" 5=6");
    let pairs = [
        ("a", Value::Int(1)),
        ("b", Value::Int(0)),
        ("5", Value::Null),
    ];
    let out = shortcode_atts(&pairs, &atts);
    assert_eq!(out[0], ("a".to_string(), Value::Int(1)));
    assert_eq!(out[1], ("b".to_string(), Value::String(b"2".to_vec())));
    assert_eq!(out[2].1, Value::String(b"6".to_vec()));
}

/// The sources of images are what is quoted after each `src=`, of one
/// character at least, as `get_post_galleries()` finds them.
#[test]
fn image_sources_are_those_quoted() {
    let sources = |html: &str| {
        let found = image_sources(html.as_bytes());
        let found = found.into_iter().map(|url| String::from_utf8(url).unwrap());
        found.collect::<Vec<_>>()
    };
    assert_eq!(sources(r#"<img SRC="a" src='b"c' src=d>"#), ["a", "b\"c"]);
    assert_eq!(sources(r#"src=""'x" src='y'"#), ["\"'x", "y"]);
    assert_eq!(sources(r#"src="a"src="b"#), ["a"]);
    for none in ["", "src=", "src=\"", "src=\"\"", "src='a\""] {
        assert_eq!(sources(none), [""; 0], "{none}");
    }
}

/// As many attributes as a post holds parse in linear time, each name kept
/// once and the words under the next free number.
#[test]
fn many_attributes_parse_in_linear_time() {
    let many = 200_000;
    let named: String = (0..many).map(|n| format!("a{n}=x ")).collect();
    let words = "w ".repeat(many);
    let atts = shortcode_parse_atts(format!("{named}A0=y 7=z {words}").as_bytes());
    assert_eq!(atts.len(), 2 * many + 1);
    let text = |text: &[u8]| Value::String(text.to_vec());
    assert_eq!(atts[0], (Key::String(b"a0".to_vec()), text(b"y")));
    assert_eq!(atts[many], (Key::Int(7), text(b"z")));
    assert_eq!(atts[many + 1], (Key::Int(8), text(b"w")));
    assert_eq!(atts.last(), Some(&(Key::Int(7 + many as i64), text(b"w"))));
    let lower = shortcode_parse_atts(b"5=a 2=b w 6=c");
    let keys: Vec<Key> = lower.into_iter().map(|(key, _)| key).collect();
    assert_eq!(keys, [5, 2, 6].map(Key::Int));
}

/// The spaces after a closing tag are read once, however many opening tags
/// look for the paragraph's end there.
#[test]
fn spaces_after_a_closing_tag_are_read_once() {
    let many = 300_000;
    let text = format!("{}[/a]{}x", "<p>[a]".repeat(many), " ".repeat(many));
    assert!(shortcode_unautop(text.as_bytes(), &[b"a"]) == text.as_bytes());
    let closed = b"<p>[a]<p>[a]x[/a] \n</p>";
    assert_eq!(shortcode_unautop(closed, &[b"a"]), b"[a]<p>[a]x[/a]");
}

/// The sources PHP's `preg_match_all()` finds, one right after another too
/// (`reference/theme-tags/arguments-golden.php`).
#[test]
fn image_sources_are_php_s() {
    let mut count = 0;
    for line in include_str!("../../tests/golden/tag-arguments.tsv").lines() {
        let fields: Vec<&str> = line.split('\t').collect();
        if fields[0] != "image sources" {
            continue;
        }
        count += 1;
        let decoded = |at: usize| hyscribe_phpser::json_decode(fields[at].as_bytes()).unwrap();
        let php = decoded(2);
        let php: Vec<Vec<u8>> = php
            .as_array()
            .unwrap()
            .iter()
            .map(|(_, source)| source.to_php_string())
            .collect();
        assert_eq!(image_sources(&decoded(1).to_php_string()), php, "{line}");
    }
    assert_eq!(count, 3);
}
