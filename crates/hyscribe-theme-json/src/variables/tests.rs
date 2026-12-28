// SPDX-License-Identifier: AGPL-3.0-or-later

use hyscribe_phpser::json_decode;

use super::*;

fn decoded(json: &str) -> Value {
    json_decode(json.as_bytes()).unwrap()
}

/// Each text of `reference/theme-json/variables-golden.php`.
#[test]
fn a_style_has_its_variables_values_as_in_php() {
    let string = |text: &str| Value::String(text.into());
    let values = named(
        [
            ("--a", string("#aaa")),
            ("--b", string("var(--a)")),
            ("--n", Value::Int(12)),
            ("", string("none")),
            ("--c d", string("spaced")),
        ]
        .into_iter()
        .map(|(name, value)| (name.to_string(), value))
        .chain([("--n".into(), Value::Int(12))]),
    );
    let mut values = values;
    values.insert("--a".into(), "bare".into());
    let mut seen = 0;
    for row in include_str!("../../tests/golden/variables.tsv").lines() {
        let (text, php) = row.split_once('\t').unwrap();
        let mut styles = decoded(&format!(r#"{{"in":{{"x":{text}}},"n":3}}"#));
        convert(&mut styles, &values);
        assert_eq!(
            styles,
            decoded(&format!(r#"{{"in":{{"x":{php}}},"n":3}}"#)),
            "{text}"
        );
        seen += 1;
    }
    assert_eq!(seen, 40);
}

#[test]
fn a_path_that_leads_nowhere_answers_every_style() {
    let styles = decoded(r#"{"a":{"b":1,"0":"z"},"c":null}"#);
    let path = |names: &[&str]| names.iter().map(|n| n.to_string()).collect::<Vec<_>>();
    let read = |names: &[&str]| at(styles.clone(), &path(names));
    assert_eq!(read(&["a", "b"]), Value::Int(1));
    assert_eq!(read(&["a", "0"]), Value::String(b"z".to_vec()));
    assert_eq!(read(&["c"]), Value::Null);
    for nowhere in [&[][..], &["x"], &["a", "b", "c"], &["c", "d"]] {
        assert_eq!(read(nowhere), styles, "{nowhere:?}");
    }
}

/// The last value of a name is the one its variable has.
#[test]
fn a_later_origin_names_the_value() {
    let one = |n| ("--x".to_string(), Value::Int(n));
    assert_eq!(named([one(1), one(2)].into_iter())["var(--x)"], "2");
}
