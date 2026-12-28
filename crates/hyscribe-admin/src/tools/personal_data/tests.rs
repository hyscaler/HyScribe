// SPDX-License-Identifier: AGPL-3.0-or-later

//! The report where `reference/privacy/golden.sh`'s exports do not reach.

use super::*;

const ABOUT: About = About {
    email: b"a@example.test",
    name: b"Site",
    url: b"http://a.test",
    time: "2026-12-22 10:00:00",
};

fn item(group: [&str; 3], id: &str, pairs: &[(&str, &str)]) -> Value {
    let pairs = pairs.iter();
    let pairs = pairs.map(|(name, value)| pair(name, text(value.as_bytes())));
    datum(group, id, pairs.collect())
}

fn html(raw: Vec<Value>) -> String {
    report(&ABOUT, &grouped(&list(raw))).unwrap().html
}

/// Items of one group are put together where the group first came, under
/// its first label; an item given twice is one with its later pairs first;
/// a description of `0` is none, as `empty()` says.
#[test]
fn items_are_put_in_their_groups() {
    let raw = list(vec![
        item(["b", "Bee", "0"], "1", &[("one", "1")]),
        item(["a", "Ay", "All of it"], "x", &[("two", "2")]),
        item(
            ["b", "Other", "Other"],
            "1",
            &[("three", "3"), ("four", "4")],
        ),
        item(["b", "Other", ""], "2", &[("five", "5")]),
        Value::Null,
    ]);
    let json = json_encode(&grouped(&raw)).unwrap();
    let ours = concat!(
        r#"{"b":{"group_label":"Bee","group_description":"","items":{"1":["#,
        r#"{"name":"three","value":"3"},{"name":"four","value":"4"},{"name":"one","value":"1"}],"#,
        r#""2":[{"name":"five","value":"5"}]}},"#,
        r#""a":{"group_label":"Ay","group_description":"All of it","items":{"x":[{"name":"two","value":"2"}]}},"#,
        r#""":{"group_label":"","group_description":"","items":{"":[]}}}"#,
    );
    assert_eq!(String::from_utf8(json).unwrap(), ours);
}

/// Labels, descriptions and names are text, and a value keeps only the
/// markup of a comment: nothing an exporter gives runs in the report.
#[test]
fn what_exporters_give_is_escaped() {
    let bad = "<script>alert(1)</script><img src=x onerror=alert(1)>";
    let page = html(vec![item(
        [bad, bad, bad],
        bad,
        &[
            (bad, bad),
            ("link", "http://a.test/?a=1&b=\"><script>alert(1)</script>"),
            ("safe", "https://a.test/?a=1&b=2"),
            ("space", "http://a.test/ x"),
            ("other", "javascript:alert(1)"),
            (
                "markup",
                "<b onclick=\"alert(1)\">bold</b> <a href=\"javascript:alert(1)\">x</a>",
            ),
        ],
    )]);
    for never in [
        "<script",
        "<img",
        " onclick",
        "=\"javascript:",
        "\"><script",
    ] {
        assert!(!page.contains(never), "{never}: {page}");
    }
    assert!(
        page.contains("<th>&lt;script&gt;alert(1)&lt;/script&gt;"),
        "{page}"
    );
    let safe = "<td><a href=\"https://a.test/?a=1&#38;b=2\">https://a.test/?a=1&amp;b=2</a></td>";
    assert!(page.contains(safe), "{page}");
    assert!(page.contains("<td>http://a.test/ x</td>"), "{page}");
    assert!(page.contains("<b>bold</b>"), "{page}");
}

/// A report of nothing but itself has no contents and no way back up, a
/// longer one both, and counts what is more than one.
#[test]
fn a_report_of_several_groups_has_a_table_of_contents() {
    let page = html(Vec::new());
    assert!(!page.contains("Table of Contents") && !page.contains("Go to top"));
    assert!(page.contains("<h2 id=\"about-about\">About</h2>"));
    let page = html(vec![
        item(["g", "Group", ""], "1", &[]),
        item(["g", "Group", ""], "2", &[]),
    ]);
    let count = "Group <span class=\"count\">(2)</span>";
    assert!(page.contains(&format!("<li><a href=\"#group-g\">{count}</a></li>")));
    assert!(page.contains(&format!("<h2 id=\"group-g\">{count}</h2><div><table>")));
    assert!(page.contains("<h2 id=\"about-about\">About</h2>"));
    assert_eq!(page.matches("Go to top").count(), 2);
}

/// Text that is not UTF-8 stops the report, as `wp_json_encode()` fails.
#[test]
fn text_that_is_not_utf_8_stops_the_report() {
    let raw = datum(["g", "G", ""], "1", vec![pair("name", text(b"\xff"))]);
    assert!(report(&ABOUT, &grouped(&list(vec![raw]))).is_none());
}

/// Core's entry takes the place of one an earlier callback added under its
/// key, as `$erasers['wordpress-comments'] = array( ... )` does.
#[test]
fn core_s_entry_replaces_one_of_its_key() {
    let fields = [("eraser_friendly_name", "Core"), ("callback", "core")];
    let (priority, add) = registered(10, "core", fields);
    assert_eq!(priority, 10);
    let both = add(Value::Array(vec![
        entry("core", Value::Null),
        entry("own", Value::Int(1)),
    ]));
    let entries = both.as_array().unwrap();
    let name = |at: usize| entries[at].1.get_str("eraser_friendly_name").cloned();
    assert_eq!((entries.len(), name(0)), (2, Some(text(b"Core"))));
    assert_eq!(entries[1], entry("own", Value::Int(1)));
}
