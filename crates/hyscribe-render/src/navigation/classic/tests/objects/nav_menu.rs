// SPDX-License-Identifier: AGPL-3.0-or-later

//! `wp_nav_menu()` against `reference/nav-menu/golden.sh`: the menus its
//! golden lists, as the database held them, printed for each case.

use hyscribe_phpser::{encode, json_decode};

use super::*;
use crate::navigation::classic::{NavMenu, NavMenuArgs, Printed, wp_nav_menu};

const GOLDEN: &str = include_str!("../../../../../tests/golden/nav-menu.tsv");

fn json(text: &str) -> Value {
    json_decode(text.as_bytes()).unwrap()
}

fn text(value: &Value) -> String {
    String::from_utf8(value.to_php_string()).unwrap()
}

/// The default install with the golden's menus, items and options.
fn golden_site() -> Menus {
    let mut site = site("Unused");
    site.terms.clear();
    site.options.clear();
    site.post_mut(3).status = "publish".into();
    for line in GOLDEN.lines() {
        let fields: Vec<&str> = line.split('\t').collect();
        match fields[0] {
            "menu" => site.menu(
                fields[1].parse().unwrap(),
                &text(&json(fields[2])),
                &text(&json(fields[3])),
            ),
            "item" => {
                let menu: u64 = fields[1].parse().unwrap();
                let item = json(fields[2]);
                let field = |name: &str| item.get_str(name).unwrap();
                let post = Post {
                    id: field("ID").to_int() as u64,
                    title: field("post_title").to_php_string(),
                    excerpt: field("post_excerpt").to_php_string(),
                    content: field("post_content").to_php_string(),
                    parent: field("post_parent").to_int() as u64,
                    menu_order: field("menu_order").to_int(),
                    post_type: "nav_menu_item".into(),
                    status: text(field("post_status")),
                    ..Post::default()
                };
                let meta = item
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter(|(key, _)| key.to_php_string().starts_with(b"_menu_item_"))
                    .map(|(key, value)| {
                        let key: &'static str =
                            String::from_utf8(key.to_php_string()).unwrap().leak();
                        (key, text(value))
                    })
                    .collect();
                site.terms
                    .iter_mut()
                    .filter(|term| term.id == menu)
                    .for_each(|term| term.count += 1);
                site.entries.push(Entry { menu, post, meta });
            }
            "option" => {
                let name: &'static str = fields[1].to_string().leak();
                let value = json(fields[2]);
                let stored = match value {
                    Value::Array(_) => String::from_utf8(encode(&value)).unwrap(),
                    value => text(&value),
                };
                site.options.push((name, stored));
            }
            _ => {}
        }
    }
    site
}

/// The arguments of a case, as `wp_parse_args()` leaves them.
fn args_of(json_args: &str) -> NavMenuArgs {
    NavMenuArgs::parse(&json(json_args))
}

fn request_of(page: &str) -> Request {
    match page.split_once(':') {
        Some(("post", id)) => singular(id.parse().unwrap(), &format!("/?p={id}")),
        Some(("page", id)) => singular(id.parse().unwrap(), &format!("/?page_id={id}")),
        _ => home(),
    }
}

fn hex(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(text.get(at..at + 2).unwrap(), 16).unwrap())
        .collect()
}

/// Every case prints what PHP printed, the IDs printed before kept from
/// case to case as PHP's static list keeps them.
#[test]
fn menus_print_as_php_prints_them() {
    let site = golden_site();
    let mut printed = Printed::default();
    let mut cases = 0;
    for line in GOLDEN.lines().filter(|line| line.starts_with("case\t")) {
        let fields: Vec<&str> = line.split('\t').collect();
        let expected = match fields[3] {
            "false" => NavMenu::False,
            markup => NavMenu::Printed(hex(markup)),
        };
        let menu = wp_nav_menu(
            &site,
            &request_of(fields[2]),
            &args_of(fields[1]),
            &mut printed,
        );
        let shown = |menu: &NavMenu| match menu {
            NavMenu::Printed(markup) => String::from_utf8_lossy(markup).into_owned(),
            other => format!("{other:?}"),
        };
        assert_eq!(
            shown(&menu),
            shown(&expected),
            "{} {}",
            fields[1],
            fields[2]
        );
        cases += 1;
    }
    assert_eq!(cases, 32);
}

/// `wp_page_menu`, the default fallback, is not ported: no menu, an empty
/// one without a location, and a format PHP refuses answer that.
#[test]
fn what_is_not_ported_says_so() {
    let site = golden_site();
    let not_ported =
        |args: NavMenuArgs| wp_nav_menu(&site, &home(), &args, &mut Printed::default());
    // A location without a menu; a missing menu without a location would
    // take the first menu with items instead.
    let missing = NavMenuArgs {
        menu: Value::String(b"Missing".to_vec()),
        theme_location: b"menu-9".to_vec(),
        ..NavMenuArgs::default()
    };
    assert_eq!(not_ported(missing), NavMenu::NotPorted);
    let empty = NavMenuArgs {
        menu: Value::String(b"Empty".to_vec()),
        ..NavMenuArgs::default()
    };
    assert_eq!(not_ported(empty.clone()), NavMenu::NotPorted);
    // With a location, an empty menu falls back to nothing.
    let located = NavMenuArgs {
        theme_location: b"menu-3".to_vec(),
        ..empty
    };
    assert_eq!(not_ported(located), NavMenu::False);
    for wrap in [
        "%d",
        "%1s",
        "%4$s",
        "%0$s",
        "%",
        "%x$s",
        "%99999999999999999999$s",
        "%18446744073709551616$s",
    ] {
        let args = NavMenuArgs {
            theme_location: b"menu-2".to_vec(),
            items_wrap: wrap.into(),
            fallback: false,
            ..NavMenuArgs::default()
        };
        assert_eq!(not_ported(args), NavMenu::NotPorted, "{wrap}");
    }
    // An item of a kind not ported.
    let mut site = golden_site();
    site.entries[0].set("_menu_item_type", "taxonomy");
    site.entries[0].set("_menu_item_object", "wp_pattern_category");
    let args = NavMenuArgs {
        theme_location: b"menu-1".to_vec(),
        ..NavMenuArgs::default()
    };
    assert_eq!(
        wp_nav_menu(&site, &home(), &args, &mut Printed::default()),
        NavMenu::NotPorted
    );
    // Also in the first menu with items, taken without a menu or location.
    let footer = site
        .entries
        .iter_mut()
        .find(|entry| entry.menu == 3)
        .unwrap();
    footer.set("_menu_item_type", "taxonomy");
    footer.set("_menu_item_object", "wp_pattern_category");
    let args = NavMenuArgs {
        fallback: false,
        ..NavMenuArgs::default()
    };
    assert_eq!(
        wp_nav_menu(&site, &home(), &args, &mut Printed::default()),
        NavMenu::NotPorted
    );
}

/// A menu ID numbered past PHP's integers, which PHP counts on in floats,
/// is not ported; up to them it counts on.
#[test]
fn ids_count_on_up_to_the_largest_integer() {
    let mut site = golden_site();
    site.terms[1].slug = b"links-9223372036854775806".to_vec();
    let args = NavMenuArgs {
        menu: Value::String(b"Footer links".to_vec()),
        container: Vec::new(),
        fallback: false,
        ..NavMenuArgs::default()
    };
    let mut printed = Printed::default();
    let mut id_of = |site: &Menus| match wp_nav_menu(site, &home(), &args, &mut printed) {
        NavMenu::Printed(menu) => String::from_utf8(menu)
            .unwrap()
            .get(8..38)
            .unwrap()
            .to_string(),
        other => format!("{other:?}"),
    };
    assert_eq!(id_of(&site), "menu-links-9223372036854775806");
    assert_eq!(id_of(&site), "menu-links-9223372036854775807");
    assert_eq!(id_of(&site), "NotPorted");
    site.terms[1].slug = b"links-99999999999999999999".to_vec();
    let mut printed = Printed::default();
    let mut once = || wp_nav_menu(&site, &home(), &args, &mut printed);
    assert!(matches!(once(), NavMenu::Printed(_)));
    assert_eq!(once(), NavMenu::NotPorted);
}

/// The hooks of one `wp_nav_menu()` of `args` over the golden's menus, with
/// `answers`: the markup and what each hook was handed.
fn hooked(
    site: &Menus,
    args: &str,
    answers: &[(&str, Value)],
) -> (NavMenu, Vec<hyscribe_testkit::hooks::Fired>) {
    hyscribe_testkit::hooks::recorded(answers, || {
        wp_nav_menu(site, &home(), &args_of(args), &mut Printed::default())
    })
}

fn printed(menu: NavMenu) -> String {
    match menu {
        NavMenu::Printed(markup) => String::from_utf8(markup).unwrap(),
        other => format!("{other:?}"),
    }
}

/// The walker's filters take the item, the arguments and the depth in
/// WordPress's order, a menu found by its location as `WP_Term`.
#[test]
fn the_walker_s_filters_are_handed_the_item_and_the_arguments() {
    let mut site = golden_site();
    site.entries[0].set("_menu_item_type", "post_type_archive");
    site.entries[0].set("_menu_item_object", "post");
    let (_, fired) = hooked(
        &site,
        r#"{"theme_location":"menu-1","depth":2,"ext_extra":"kept"}"#,
        &[],
    );
    let named = |name: &str| {
        fired
            .iter()
            .filter(|(hook, ..)| hook == name)
            .collect::<Vec<_>>()
    };
    let [(_, args, _)] = &named("wp_nav_menu_args")[..] else {
        panic!("{fired:?}");
    };
    assert_eq!(args.get_str("depth"), Some(&Value::Int(2)));
    let (_, classes, given) = named("nav_menu_css_class")[0];
    let [item, object, Value::Int(0)] = &given[..] else {
        panic!("{given:?}");
    };
    // `array_filter()` keeps the keys: the stored empty class is gone.
    assert_eq!(classes.as_array().unwrap()[0].0, Key::Int(1));
    let field = |value: &Value, name: &str| match value {
        Value::Object { properties, .. } => {
            let found = properties
                .iter()
                .find(|(key, _)| key.to_php_string() == name.as_bytes());
            found.map_or(Value::Null, |(_, value)| value.clone())
        }
        _ => Value::Null,
    };
    // An argument `wp_nav_menu()` does not know stays among them.
    assert_eq!(field(object, "ext_extra"), Value::String(b"kept".to_vec()));
    let menu = field(object, "menu");
    assert_eq!(field(&menu, "slug"), Value::String(b"main".to_vec()));
    assert_eq!(
        field(&menu, "taxonomy"),
        Value::String(b"nav_menu".to_vec())
    );
    assert_eq!(
        field(item, "type_label"),
        Value::String(b"Post Type Archive".to_vec())
    );
    let Value::Object { properties, .. } = item else {
        panic!("{item:?}");
    };
    let names: Vec<Vec<u8>> = properties
        .iter()
        .map(|(name, _)| name.to_php_string())
        .collect();
    let at = |name: &[u8]| names.iter().position(|known| known == name);
    assert!(at(b"title") < at(b"type_label") && at(b"type_label") < at(b"url"));
    assert_eq!(field(item, "menu_order"), Value::Int(1));
    let (_, _, start) = named("walker_nav_menu_start_el")[0];
    assert_eq!(
        (&start[1], field(&start[2], "menu_class")),
        (&Value::Int(0), Value::String(b"menu".to_vec()))
    );
    for hook in [
        "nav_menu_item_id",
        "nav_menu_item_attributes",
        "nav_menu_item_title",
        "nav_menu_link_attributes",
    ] {
        assert_eq!(named(hook)[0].2.len(), 3, "{hook}");
    }
    let (_, sub, given) = named("nav_menu_submenu_css_class")[0];
    assert_eq!(
        (sub, given.len()),
        (
            &Value::Array(vec![(Key::Int(0), Value::String(b"sub-menu".to_vec()))]),
            2
        )
    );
    assert_eq!(
        named("wp_nav_menu_items")[0].2,
        std::slice::from_ref(object)
    );
    assert_eq!(named("wp_nav_menu_main_items").len(), 1);
    assert_eq!(named("wp_nav_menu").len(), 1);
}

/// Answers of the wrong type keep what they were handed; attributes print
/// when they are scalars other than false and empty text.
#[test]
fn the_walker_s_answers_are_taken_as_php_takes_them() {
    let site = golden_site();
    let args = r#"{"menu":"Footer links","fallback_cb":false}"#;
    let (plain, _) = hooked(&site, args, &[]);
    let plain = printed(plain);
    let wrong = [
        ("wp_nav_menu_args", Value::Int(1)),
        ("nav_menu_css_class", Value::String(b"x".to_vec())),
        ("nav_menu_item_id", Value::Int(1)),
        ("wp_nav_menu_container_allowedtags", Value::Bool(true)),
    ];
    assert_eq!(printed(hooked(&site, args, &wrong).0), plain);
    let key = |name: &str| Key::String(name.as_bytes().to_vec());
    let atts = Value::Array(vec![
        (key("data-int"), Value::Int(0)),
        (key("data-true"), Value::Bool(true)),
        (key("data-false"), Value::Bool(false)),
        (key("data-null"), Value::Null),
        (key("data-list"), Value::Array(Vec::new())),
        (key("href"), Value::String(b"https://a.test/ x".to_vec())),
    ]);
    let answers = [
        ("nav_menu_link_attributes", atts),
        (
            "wp_nav_menu_container_allowedtags",
            Value::Array(Vec::new()),
        ),
    ];
    let menu = printed(hooked(&site, args, &answers).0);
    assert!(menu.starts_with("<ul id=\"menu-footer-links\""), "{menu}");
    assert!(
        menu.contains("<a data-int=\"0\" data-true=\"1\" href=\"https://a.test/%20x\">"),
        "{menu}"
    );
}

/// Each kind of item has its type's label and its fields in
/// `wp_setup_nav_menu_item()`'s order; a menu given by name stays as given.
#[test]
fn items_are_handed_over_as_their_kind_sets_them_up() {
    let mut site = golden_site();
    let taxonomy = site
        .entries
        .iter()
        .position(|entry| {
            entry
                .meta
                .iter()
                .any(|(key, value)| *key == "_menu_item_type" && value == "taxonomy")
        })
        .unwrap();
    let mut formats = site.entries[taxonomy].clone();
    formats.post.id = 9001;
    formats.set("_menu_item_object", "post_format");
    site.entries.insert(taxonomy + 1, formats);
    let (_, fired) = hooked(
        &site,
        r#"{"menu":"Main","container_class":"","fallback_cb":false}"#,
        &[],
    );
    let items: Vec<&Value> = fired
        .iter()
        .filter(|(hook, ..)| hook == "nav_menu_css_class")
        .map(|(_, _, args)| &args[0])
        .collect();
    let properties = |value: &Value| match value {
        Value::Object { properties, .. } => properties.clone(),
        _ => Vec::new(),
    };
    let field = |value: &Value, name: &str| {
        let found = properties(value)
            .into_iter()
            .find(|(key, _)| key.to_php_string() == name.as_bytes());
        found.map_or(Value::Null, |(_, value)| value)
    };
    let labels: Vec<Vec<u8>> = items
        .iter()
        .map(|item| field(item, "type_label").to_php_string())
        .collect();
    for label in ["Page", "Category", "Format", "Custom Link"] {
        assert!(
            labels.contains(&label.as_bytes().to_vec()),
            "{label} in {labels:?}"
        );
    }
    let ids: Vec<Value> = items.iter().map(|item| field(item, "ID")).collect();
    assert!(ids.contains(&Value::Int(9001)), "{ids:?}");
    for item in items {
        let names: Vec<Vec<u8>> = properties(item)
            .into_iter()
            .map(|(name, _)| name.to_php_string())
            .collect();
        let at = |name: &[u8]| names.iter().position(|known| known == name);
        let order = match field(item, "type").to_php_string().as_slice() {
            b"custom" => [at(b"type_label"), at(b"title"), at(b"url")],
            _ => [at(b"type_label"), at(b"url"), at(b"title")],
        };
        assert!(order[0] < order[1] && order[1] < order[2], "{names:?}");
    }
    let (.., args) = fired
        .iter()
        .find(|(hook, ..)| hook == "wp_nav_menu")
        .unwrap();
    let handed = &args[0];
    assert_eq!(field(handed, "menu"), Value::String(b"Main".to_vec()));
    assert_eq!(field(handed, "container_class"), Value::String(Vec::new()));
}

/// A chain of menu items deeper than the walker's cut prints nested to the
/// cut and flat below it, without a stack overflow on a small stack.
#[test]
fn menu_chain_deeper_than_the_cut() {
    let (sender, receiver) = std::sync::mpsc::channel();
    std::thread::Builder::new()
        .stack_size(256 * 1024)
        .spawn(move || {
            let mut site = Menus::default();
            site.menu(2, "Chain", "chain");
            for id in 1..=300 {
                site.link(2, id, id - 1, ("Item", "https://example.test/"));
            }
            let args = NavMenuArgs {
                menu: Value::String(b"Chain".to_vec()),
                ..NavMenuArgs::default()
            };
            let menu = wp_nav_menu(&site, &home(), &args, &mut Printed::default());
            let NavMenu::Printed(html) = menu else {
                panic!("{menu:?}")
            };
            let _ = sender.send(String::from_utf8(html).unwrap());
        })
        .unwrap();
    let html = receiver
        .recv_timeout(std::time::Duration::from_secs(20))
        .expect("the render did not finish");
    assert_eq!(
        html.matches("<ul class=\"sub-menu\">").count(),
        crate::pages::MAX_TREE_DEPTH
    );
    assert_eq!(html.matches("<li id=").count(), 300);
}
