// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;
use crate::query::parse_str;

fn post(query: &str) -> Vec<(Key, Value)> {
    parse_str(query.as_bytes()).as_array().unwrap().to_vec()
}

fn data(fields: &[(&str, &str)]) -> Vec<(Key, Value)> {
    let json: Vec<String> = fields
        .iter()
        .map(|(name, value)| format!("{{\"name\":\"{name}\",\"value\":\"{value}\"}}"))
        .collect();
    let json = format!("[{}]", json.join(","));
    vec![(
        Key::String(b"nav-menu-data".to_vec()),
        Value::String(json.into_bytes()),
    )]
}

fn at(form: &[(Key, Value)], path: &[&str]) -> Option<Vec<u8>> {
    Value::Array(form.to_vec())
        .get_path(path)
        .map(Value::to_php_string)
}

/// `nav-menu-data`'s names lead into arrays, over what the form posted.
#[test]
fn the_fields_are_set_by_their_paths() {
    let mut form = post("a=1&b[x]=1&s=text");
    form.extend(data(&[
        ("a", "2"),
        ("b[y][3]", "4"),
        ("c[]", "5"),
        ("s[k]", "6"),
    ]));
    let form = wp_expand_nav_menu_post_data(&form);
    assert_eq!(at(&form, &["a"]), Some(b"2".to_vec()));
    assert_eq!(at(&form, &["b", "x"]), Some(b"1".to_vec()));
    assert_eq!(at(&form, &["b", "y", "3"]), Some(b"4".to_vec()));
    assert_eq!(at(&form, &["c"]), Some(b"5".to_vec()));
    assert_eq!(at(&form, &["s", "k"]), Some(b"6".to_vec()));
}

/// Keys keep the order they were first set in, as a PHP array does.
#[test]
fn the_keys_keep_their_first_order() {
    let mut form = post("z=1&a=1");
    form.extend(data(&[("m", "1"), ("z", "2"), ("a[b]", "3")]));
    let form = wp_expand_nav_menu_post_data(&form);
    let keys: Vec<&Key> = form.iter().map(|(key, _)| key).collect();
    let names: Vec<&[u8]> = keys
        .iter()
        .map(|key| match key {
            Key::String(name) => name.as_slice(),
            Key::Int(_) => b"",
        })
        .collect();
    assert_eq!(names, [&b"z"[..], b"a", b"m"]);
}

/// Entries without a name or a value, and data that is not a list, are
/// left out; a form without data is as it came.
#[test]
fn a_form_without_usable_data_is_as_it_came() {
    let mut odd = post("a=1");
    odd.push((
        Key::String(b"nav-menu-data".to_vec()),
        Value::String(br#"[{"name":"d"},7,{"value":"1"}]"#.to_vec()),
    ));
    assert_eq!(wp_expand_nav_menu_post_data(&odd), odd);
    let plain = post("a=1&nav-menu-data=x");
    assert_eq!(wp_expand_nav_menu_post_data(&plain), plain);
    assert!(wp_expand_nav_menu_post_data(&[]).is_empty());
}

/// A name with more than `parse_str()`'s nesting is dropped, one at the
/// limit is kept.
#[test]
fn a_name_nested_too_deep_is_dropped() {
    let deep = |levels: usize| format!("k{}", "[x]".repeat(levels));
    let form =
        wp_expand_nav_menu_post_data(&data(&[(&deep(MAX_PATH - 1), "1"), (&deep(MAX_PATH), "2")]));
    let mut kept = Value::Array(form);
    let mut depth = 0;
    while let Some((_, inner)) = kept.as_array().and_then(|entries| entries.first()).cloned() {
        kept = inner;
        depth += 1;
        if !matches!(kept, Value::Array(_)) {
            break;
        }
    }
    assert_eq!(depth, MAX_PATH);
    assert_eq!(kept, Value::String(b"1".to_vec()));
}

/// Fields past the bound are dropped, and a menu of thousands of items,
/// each with a dozen fields, is spread without scanning the form again for
/// every field.
#[test]
fn the_work_is_bounded() {
    let names: Vec<String> = (0..MAX_FIELDS + 10)
        .map(|n| format!("menu-item-title[{n}]"))
        .collect();
    let fields: Vec<(&str, &str)> = names.iter().map(|name| (name.as_str(), "t")).collect();
    let started = std::time::Instant::now();
    let form = wp_expand_nav_menu_post_data(&data(&fields));
    assert!(started.elapsed() < std::time::Duration::from_secs(10));
    let titles = at(&form, &["menu-item-title", &(MAX_FIELDS - 1).to_string()]);
    assert_eq!(titles, Some(b"t".to_vec()));
    let past = at(&form, &["menu-item-title", &MAX_FIELDS.to_string()]);
    assert_eq!(past, None);
}

/// Whether a field of the data leads with the name asked, or the form has it.
#[test]
fn the_data_sets_a_name_when_a_field_leads_with_it() {
    let mut form = post("a=1");
    form.extend(data(&[("menu-locations[primary]", "3"), ("b", "1")]));
    assert!(nav_menu_data_sets(&form, "a"));
    assert!(nav_menu_data_sets(&form, "menu-locations"));
    assert!(nav_menu_data_sets(&form, "b"));
    assert!(!nav_menu_data_sets(&form, "c"));
    assert!(!nav_menu_data_sets(&post("a=1"), "menu-locations"));
}

/// The keys between the brackets, as `explode( '][', ... )` splits them.
#[test]
fn the_keys_are_split_on_the_closing_and_opening_brackets() {
    assert_eq!(path(b"a"), [&b"a"[..]]);
    assert_eq!(path(b"a[b][c]"), [&b"a"[..], b"b", b"c"]);
    assert_eq!(path(b"a[b"), [&b"a"[..]]);
    assert_eq!(path(b"a[]"), [&b"a"[..]]);
    assert_eq!(path(b"a[b]c]"), [&b"a"[..], b"b]c"]);
    assert_eq!(path(b"[x]"), [&b""[..], b"x"]);
    assert_eq!(split_keys(b"a]["), [&b"a"[..], b""]);
}
