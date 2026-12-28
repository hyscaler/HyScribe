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

/// Values that name one another do not grow without a bound: such a style is
/// left as it is, and so is one whose variables take too long to read.
#[test]
fn a_style_that_grows_too_much_is_left() {
    let names: Vec<String> = (0..23).map(|n| format!("var(--v{n})")).collect();
    let twice = names.windows(2).map(|w| (w[0].clone(), w[1].repeat(2)));
    let mut values: Values = twice.collect();
    values.insert("var(--a)".into(), "a".repeat(1 << 16));
    values.insert("var(--b)".into(), "b".into());
    let text = |text: String| Value::String(text.into_bytes());
    for grown in [
        names.join(" "),
        "var(--a) ".repeat(1 << 11),
        "var(--b,".repeat(1 << 14),
        "var(".repeat(1 << 14) + ",",
    ] {
        let mut styles = text(grown.clone());
        convert(&mut styles, &values);
        assert!(
            styles == text(grown.clone()),
            "{}",
            grown.get(..20).unwrap()
        );
    }
    let mut styles = text("var(--b) var(--b)".into());
    convert(&mut styles, &values);
    assert_eq!(styles, text("b b".into()));
}

/// The last value of a name is the one its variable has.
#[test]
fn a_later_origin_names_the_value() {
    let one = |n| ("--x".to_string(), Value::Int(n));
    assert_eq!(named([one(1), one(2)].into_iter())["var(--x)"], "2");
}
