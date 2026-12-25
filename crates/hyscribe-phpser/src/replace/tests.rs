// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;
use crate::json_encode;

fn changed(value: &str, replaced: u64) -> Rewrite {
    Rewrite::Changed {
        value: value.as_bytes().to_vec(),
        replaced,
    }
}

fn old_to_new(stored: &str) -> Rewrite {
    Replacer::new("http://old.test", "https://new.test")
        .unwrap()
        .rewrite(stored.as_bytes())
}

#[test]
fn an_empty_old_text_is_refused() {
    assert!(Replacer::new("", "x").is_none());
}

#[test]
fn the_searches_are_the_plain_and_the_json_forms() {
    let both = Replacer::new("http://old.test", "x").unwrap();
    assert_eq!(both.searches(), ("http://old.test", "http:\\/\\/old.test"));
    let plain = Replacer::new("old.test", "x").unwrap();
    assert_eq!(plain.searches(), ("old.test", "old.test"));
}

#[test]
fn plain_text_is_replaced_everywhere() {
    assert_eq!(
        old_to_new("a http://old.test/x b http://old.test"),
        changed("a https://new.test/x b https://new.test", 2)
    );
    assert_eq!(old_to_new("nothing"), Rewrite::Unchanged);
}

#[test]
fn serialized_lengths_follow_the_new_text() {
    assert_eq!(
        old_to_new("a:1:{s:1:\"u\";s:19:\"http://old.test/abc\";}"),
        changed("a:1:{s:1:\"u\";s:20:\"https://new.test/abc\";}", 1)
    );
}

#[test]
fn json_escaped_addresses_are_replaced_too() {
    assert_eq!(
        old_to_new("{\"u\":\"http:\\/\\/old.test\\/a\"}"),
        changed("{\"u\":\"https:\\/\\/new.test\\/a\"}", 1)
    );
}

#[test]
fn a_key_is_never_replaced() {
    assert_eq!(
        old_to_new("a:1:{s:15:\"http://old.test\";i:1;}"),
        Rewrite::Unchanged
    );
}

#[test]
fn a_value_that_does_not_decode_is_skipped() {
    assert_eq!(
        old_to_new("a:1:{s:1:\"a\";s:20:\"http://old.test/xyz\";}"),
        Rewrite::Skipped
    );
}

#[test]
fn a_serializable_payload_with_the_old_text_is_skipped() {
    assert_eq!(
        old_to_new("a:1:{i:0;C:3:\"Foo\":15:{http://old.test}}"),
        Rewrite::Skipped
    );
    assert_eq!(
        old_to_new("a:2:{i:0;C:3:\"Foo\":3:{abc}i:1;s:15:\"http://old.test\";}"),
        changed(
            "a:2:{i:0;C:3:\"Foo\":3:{abc}i:1;s:16:\"https://new.test\";}",
            1
        )
    );
}

#[test]
fn serialized_strings_nest_only_so_far() {
    let wrap = |inner: String| format!("s:{}:\"{inner}\";", inner.len());
    let mut stored = "http://old.test".to_string();
    for layers in 1..=NESTING + 1 {
        stored = wrap(stored);
        let found = old_to_new(&stored);
        if layers <= NESTING {
            assert!(
                matches!(found, Rewrite::Changed { replaced: 1, .. }),
                "{layers}"
            );
        } else {
            assert_eq!(found, Rewrite::Skipped);
        }
    }
}

/// A string inside that cannot be unpacked stops the replacement only where
/// it holds the old text.
#[test]
fn a_nested_value_without_the_old_text_is_left_as_it_is() {
    let address = "s:15:\"http://old.test\";";
    let wrap = |inner: String| format!("s:{}:\"{inner}\";", inner.len());
    let deep = (0..=NESTING).fold("other".to_string(), |inner, _| wrap(inner));
    for inner in ["a:1:{i:0;s:9:\"cut\";}".to_string(), deep] {
        let kept = wrap(inner);
        let stored = format!("a:2:{{i:0;{kept}i:1;{address}}}");
        let new = format!("a:2:{{i:0;{kept}i:1;s:16:\"https://new.test\";}}");
        assert_eq!(old_to_new(&stored), changed(&new, 1), "{stored}");
    }
    let cut = wrap("a:1:{i:0;s:9:\"http://old.test\";}".into());
    let stored = format!("a:2:{{i:0;{cut}i:1;{address}}}");
    assert_eq!(old_to_new(&stored), Rewrite::Skipped);
}

#[test]
fn an_untouched_nested_value_keeps_its_bytes() {
    let inner = "a:1:{i:0;d:0.10;}";
    let stored = format!(
        "a:2:{{i:0;s:{}:\"{inner}\";i:1;s:15:\"http://old.test\";}}",
        inner.len()
    );
    let Rewrite::Changed { value, .. } = old_to_new(&stored) else {
        panic!("not changed");
    };
    assert!(String::from_utf8(value).unwrap().contains(inner));
}

#[test]
fn objects_are_searched_by_their_properties() {
    assert_eq!(
        old_to_new("O:8:\"stdClass\":1:{s:1:\"u\";s:15:\"http://old.test\";}"),
        changed(
            "O:8:\"stdClass\":1:{s:1:\"u\";s:16:\"https://new.test\";}",
            1
        )
    );
}

#[test]
fn json_escapes_as_php_does() {
    for text in [
        "http://old.test",
        "caf\u{e9}",
        "a\"b\\c/d\t\r\n\u{8}\u{c}\u{1}\u{7f}",
        "\u{1F600} plain",
    ] {
        let php = json_encode(&Value::String(text.as_bytes().to_vec())).unwrap();
        let inner = php.get(1..php.len() - 1).unwrap();
        assert_eq!(json_escaped(text).as_bytes(), inner, "{text}");
    }
}
