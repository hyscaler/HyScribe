// SPDX-License-Identifier: AGPL-3.0-or-later

use hyscribe_phpser::{encode, parse_str};
use hyscribe_render::IMAGE_SIZES;
use hyscribe_testkit::unhex;

use super::*;

/// What PHP makes of [`CASES`], `reference/widgets/update-golden.php`.
const GOLDEN: &str = include_str!("../../../tests/golden/widget-update.tsv");
const CASES: &str = include_str!("../../../../../reference/widgets/update.list");

/// Every case of `reference/widgets/update.list` stores PHP's instance, byte
/// for byte, or is refused where PHP throws.
#[test]
fn every_class_updates_as_php() {
    let sizes = IMAGE_SIZES.map(String::from);
    let mut compared = 0;
    for (number, case) in (1..).zip(CASES.lines()) {
        let [base, unfiltered, query, old, feed] = case.split('\t').collect::<Vec<_>>()[..] else {
            continue;
        };
        compared += 1;
        let php = GOLDEN
            .lines()
            .find_map(|line| line.strip_prefix(&format!("{number}\t")))
            .unwrap();
        let sent = parse_str(query.as_bytes());
        let none = Value::Array(Vec::new());
        let old = json_decode(old.as_bytes()).unwrap();
        let with = Updating {
            unfiltered_html: unfiltered == "1",
            upload_host: b"127.0.0.1:8081",
            sizes: &sizes,
            feed: match feed {
                "ok" => Some(Ok(b"http://pages.test/".to_vec())),
                "fail" => Some(Err(b"WP HTTP Error: Refused <b>here</b>".to_vec())),
                _ => None,
            },
        };
        let new = sent.get_str("fields").unwrap_or(&none);
        let ours = update_widget(base, new, old.as_array().unwrap().to_vec(), &with);
        let ours = ours.map(|ours| encode(&Value::Array(ours)));
        let php = (php != "fatal").then(|| unhex(php));
        assert_eq!(
            ours.as_deref().map(String::from_utf8_lossy),
            php.as_deref().map(String::from_utf8_lossy),
            "{case}"
        );
    }
    assert_eq!(compared, 67);
}

/// Text PHP's kses is not handed: an array without `unfiltered_html`.
#[test]
fn an_array_for_text_is_refused() {
    let with = Updating {
        unfiltered_html: false,
        upload_host: b"",
        sizes: &[],
        feed: None,
    };
    let list = Value::Array(vec![(Key::Int(0), text("x"))]);
    for (base, field) in [
        ("block", "content"),
        ("custom_html", "content"),
        ("text", "text"),
        ("rss", "url"),
    ] {
        let new = Value::Array(vec![entry(field, list.clone())]);
        let ours = update_widget(base, &new, Vec::new(), &with);
        assert_eq!(ours, None, "{base}");
    }
}
