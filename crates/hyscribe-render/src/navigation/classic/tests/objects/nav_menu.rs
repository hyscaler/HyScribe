// SPDX-License-Identifier: AGPL-3.0-or-later

//! `wp_nav_menu()` against `reference/nav-menu/golden.sh`: the menus its
//! golden lists, as the database held them, printed for each case.

use hyscribe_phpser::{encode, json_decode};

use super::*;
use crate::navigation::classic::{NavMenu, NavMenuArgs, Printed, wp_nav_menu};

const GOLDEN: &str = include_str!("../../../../../tests/golden/nav-menu.tsv");

pub(super) fn json(text: &str) -> Value {
    json_decode(text.as_bytes()).unwrap()
}

pub(super) fn text(value: &Value) -> String {
    String::from_utf8(value.to_php_string()).unwrap()
}

/// The default install with the golden's menus, items and options.
fn golden_site() -> Menus {
    golden_site_of(GOLDEN)
}

/// The same over the menus of another golden, which also lists the pages
/// it made as `post` lines.
pub(super) fn golden_site_of(golden: &str) -> Menus {
    let mut site = site("Unused");
    site.terms.clear();
    site.options.clear();
    site.post_mut(3).status = "publish".into();
    for line in golden.lines() {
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
            "post" => {
                let fields = json(fields[1]);
                let field = |at: usize| &fields.as_array().unwrap()[at].1;
                let (title, name, kind) = (text(field(1)), text(field(2)), text(field(3)));
                site.posts
                    .retain(|post| post.id != field(0).to_int() as u64);
                site.posts.push(post(
                    field(0).to_int() as u64,
                    (&title, &name, &kind),
                    &text(field(4)),
                    field(5).to_int() as u64,
                ));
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
    NavMenuArgs::parse(&site("Unused"), &json(json_args))
}

pub(super) fn request_of(page: &str) -> Request {
    match page.split_once(':') {
        Some(("post", id)) => singular(id.parse().unwrap(), &format!("/?p={id}")),
        Some(("page", id)) => singular(id.parse().unwrap(), &format!("/?page_id={id}")),
        _ => home(),
    }
}

pub(super) fn hex(text: &str) -> Vec<u8> {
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
        if !fields[4].is_empty() {
            continue;
        }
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
    // The fallback is `wp_page_menu()`, which the caller prints.
    assert!(matches!(not_ported(missing), NavMenu::PageMenu(_)));
    let empty = NavMenuArgs {
        menu: Value::String(b"Empty".to_vec()),
        ..NavMenuArgs::default()
    };
    assert!(matches!(not_ported(empty.clone()), NavMenu::PageMenu(_)));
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

/// `items_wrap` names the items, and each item prints what the arguments put
/// around it, within a bound.
#[test]
fn a_menu_is_printed_within_a_bound() {
    let site = golden_site();
    let shown = |args: NavMenuArgs| {
        let args = NavMenuArgs {
            theme_location: b"menu-1".to_vec(),
            ..args
        };
        match wp_nav_menu(&site, &home(), &args, &mut Printed::default()) {
            NavMenu::Printed(markup) => Some(markup.len()),
            other => {
                assert_eq!(other, NavMenu::NotPorted);
                None
            }
        }
    };
    let wrap = |times: usize| NavMenuArgs {
        menu_class: vec![b'x'; 1 << 20],
        items_wrap: "%2$s".repeat(times).into(),
        ..NavMenuArgs::default()
    };
    assert_eq!(shown(wrap(8)).map(|all| all >> 20), Some(8));
    assert_eq!(shown(wrap(9)), None);
    let around = |bytes: usize| NavMenuArgs {
        before: vec![b'x'; bytes],
        ..NavMenuArgs::default()
    };
    assert!(shown(around(1000)).is_some());
    assert_eq!(shown(around(5 << 20)), None);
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

/// A menu without an item at the top starts from the first one whose parent
/// is not in it, not from the first.
#[test]
fn a_menu_without_a_top_starts_at_a_parent_not_listed() {
    let mut site = Menus::default();
    site.menu(2, "Menu", "menu");
    site.link(2, 21, 22, ("Below", "/below"));
    site.link(2, 22, 7, ("Above", "/above"));
    let args = NavMenuArgs {
        menu: Value::Int(2),
        ..NavMenuArgs::default()
    };
    let menu = printed(wp_nav_menu(&site, &home(), &args, &mut Printed::default()));
    assert!(menu.find("Above") < menu.find("Below"), "{menu}");
    assert_eq!(menu.matches("sub-menu").count(), 1, "{menu}");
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

/// What a callback on `wp_nav_menu_objects` does in the golden's variants
/// (`reference/nav-menu/golden.php`'s `$objects`), as PHP's closures do it
/// to the objects, and the `ext_own` property that `nav_menu_item_title`
/// then reads.
struct Objects(&'static str);

fn property(item: &Value, name: &str) -> Value {
    match item {
        Value::Object { properties, .. } | Value::Array(properties) => properties
            .iter()
            .find(|(key, _)| key.to_php_string() == name.as_bytes())
            .map_or(Value::Null, |(_, value)| value.clone()),
        _ => Value::Null,
    }
}

fn set(item: &mut Value, name: &str, value: Value) {
    let (Value::Object { properties, .. } | Value::Array(properties)) = item else {
        panic!("{item:?}");
    };
    let key = Key::String(name.as_bytes().to_vec());
    match properties.iter_mut().find(|(known, _)| *known == key) {
        Some((_, known)) => *known = value,
        None => properties.push((key, value)),
    }
}

fn items_of(items: &Value) -> Vec<(Key, Value)> {
    items.as_array().unwrap().to_vec()
}

impl hyscribe_model::hooks::Dispatch for Objects {
    fn attached(&self, _: &str) -> bool {
        true
    }

    fn filter(&self, hook: &str, value: Value, args: &[Value]) -> Value {
        let string = |text: &str| Value::String(text.as_bytes().to_vec());
        match hook {
            "nav_menu_item_title" => match property(&args[0], "ext_own") {
                Value::Null => value,
                own => string(&format!("{} [{}]", text(&value), text(&own))),
            },
            "wp_nav_menu_objects" if !self.0.starts_with("args-") => self.objects(value, &args[0]),
            "nav_menu_item_args" => self.item_args(value, &args[0], &args[1]),
            _ => value,
        }
    }

    fn action(&self, _: &str, _: &[Value]) {}

    fn printing(
        &self,
        _: &str,
        _: &[Value],
        core: &mut dyn FnMut(Option<i32>) -> Vec<u8>,
    ) -> Vec<u8> {
        core(None)
    }
}

impl Objects {
    /// What the golden's `$item_args` callbacks do to the arguments.
    fn item_args(&self, mut object: Value, item: &Value, depth: &Value) -> Value {
        let string = |text: &str| Value::String(text.as_bytes().to_vec());
        match self.0 {
            "args-marks" => {
                let after = format!("<u>{}</u>", text(&property(&object, "menu_class")));
                set(
                    &mut object,
                    "before",
                    string(&format!("<i>{}</i>", text(depth))),
                );
                set(&mut object, "link_before", string("<b>"));
                let id = text(&property(item, "ID"));
                set(&mut object, "link_after", string(&format!("[{id}]</b>")));
                set(&mut object, "after", string(&after));
            }
            "args-depth" => set(&mut object, "depth", Value::Int(1)),
            _ => {}
        }
        object
    }

    fn objects(&self, items: Value, args: &Value) -> Value {
        let string = |text: &str| Value::String(text.as_bytes().to_vec());
        let mut all = items_of(&items);
        match self.0 {
            "drop" => {
                all.retain(|(_, item)| {
                    !["Home", "B"].contains(&text(&property(item, "title")).as_str())
                });
            }
            "reverse" => {
                all.reverse();
                all = all
                    .into_iter()
                    .zip(0..)
                    .map(|((_, item), at)| (Key::Int(at), item))
                    .collect();
            }
            "edit" => {
                for (_, item) in &mut all {
                    let id = text(&property(item, "ID"));
                    let title = format!("{} *", text(&property(item, "title")));
                    let mut classes = items_of(&property(item, "classes"));
                    let next = i64::try_from(classes.len()).unwrap();
                    classes.push((Key::Int(next), string("ext-class")));
                    let xfn = format!(
                        "args:{}:{}:{}",
                        text(&property(args, "theme_location")),
                        text(&property(args, "depth")),
                        text(&property(args, "menu_class")),
                    );
                    set(item, "classes", Value::Array(classes));
                    set(item, "target", string("_blank"));
                    set(item, "attr_title", string(&format!("x {id}")));
                    set(item, "xfn", string(&xfn));
                    set(item, "ext_own", string(&format!("own-{id}")));
                    if title.trim_matches([' ', '*']) == "Grandchild" {
                        set(item, "url", Value::Bool(false));
                    }
                    set(item, "title", string(&title));
                }
            }
            "add" => {
                let mut top = all[0].1.clone();
                let first = property(&top, "db_id");
                for (name, value) in [
                    ("ID", Value::Int(90001)),
                    ("db_id", Value::Int(90001)),
                    ("title", string("Added")),
                    ("url", string("https://example.test/added")),
                    ("menu_item_parent", Value::Int(0)),
                    (
                        "classes",
                        Value::Array(vec![(Key::Int(0), string("added"))]),
                    ),
                    ("type", string("custom")),
                    ("object", string("custom")),
                    ("object_id", Value::Int(90001)),
                    ("menu_order", Value::Int(90)),
                ] {
                    set(&mut top, name, value);
                }
                let mut kid = top.clone();
                for (name, value) in [
                    ("ID", Value::Int(90002)),
                    ("db_id", Value::Int(90002)),
                    ("title", string("Added kid")),
                    ("url", string("https://example.test/added-kid")),
                    ("menu_item_parent", first),
                    ("menu_order", Value::Int(91)),
                ] {
                    set(&mut kid, name, value);
                }
                all.push((Key::Int(90), top));
                all.push((Key::Int(91), kid));
            }
            _ => all.clear(),
        }
        Value::Array(all)
    }
}

/// Each case of the golden prints what PHP printed with a callback on
/// `wp_nav_menu_objects` for the ones that name one: items taken out, put in the other order, edited with a
/// property of the callback's own, and added.
#[test]
fn objects_filtered_by_extensions_print_as_php_prints_them() {
    let site = golden_site();
    let mut printed = Printed::default();
    let mut cases = 0;
    // The IDs printed before are kept from case to case, the cases with no
    // callback among them.
    for line in GOLDEN.lines().filter(|line| line.starts_with("case\t")) {
        let fields: Vec<&str> = line.split('\t').collect();
        let expected = match fields[3] {
            "false" => NavMenu::False,
            markup => NavMenu::Printed(hex(markup)),
        };
        let mut run = || {
            wp_nav_menu(
                &site,
                &request_of(fields[2]),
                &args_of(fields[1]),
                &mut printed,
            )
        };
        let menu = if fields[4].is_empty() {
            run()
        } else {
            let dispatch: std::sync::Arc<dyn hyscribe_model::hooks::Dispatch> =
                std::sync::Arc::new(Objects(fields[4].to_string().leak()));
            hyscribe_model::hooks::scoped(&dispatch, run)
        };
        let shown = |menu: &NavMenu| match menu {
            NavMenu::Printed(markup) => String::from_utf8_lossy(markup).into_owned(),
            other => format!("{other:?}"),
        };
        assert_eq!(
            shown(&menu),
            shown(&expected),
            "{} {}",
            fields[1],
            fields[4]
        );
        cases += usize::from(!fields[4].is_empty());
    }
    assert_eq!(cases, 13);
}

/// The filter gets the items as `wp_nav_menu()` sorted them, keyed by their
/// menu order, and the arguments, after `wp_nav_menu_args` and before the
/// walker's filters.
#[test]
fn objects_are_handed_the_sorted_items_and_the_arguments() {
    let site = golden_site();
    let (_, fired) = hooked(
        &site,
        r#"{"theme_location":"menu-1","fallback_cb":false}"#,
        &[],
    );
    let at = |name: &str| fired.iter().position(|(hook, ..)| hook == name).unwrap();
    assert!(at("wp_nav_menu_args") < at("wp_nav_menu_objects"));
    assert!(at("wp_nav_menu_objects") < at("nav_menu_css_class"));
    let (_, items, given) = &fired[at("wp_nav_menu_objects")];
    let [args] = &given[..] else {
        panic!("{given:?}");
    };
    assert_eq!(
        property(args, "theme_location"),
        Value::String(b"menu-1".to_vec())
    );
    let items = items_of(items);
    assert_eq!(items.len(), 11);
    let keys: Vec<Key> = items.iter().map(|(key, _)| key.clone()).collect();
    assert_eq!(keys[..3], [Key::Int(1), Key::Int(2), Key::Int(3)]);
    assert_eq!(keys[10], Key::Int(11));
    // The item the children name has its class before the filter runs.
    let parent = text(&property(&items[1].1, "ID"));
    assert_eq!(text(&property(&items[2].1, "menu_item_parent")), parent);
    let classes = |item: &Value| -> Vec<String> {
        items_of(&property(item, "classes"))
            .iter()
            .map(|(_, class)| text(class))
            .collect()
    };
    let has_children = "menu-item-has-children".to_string();
    assert!(classes(&items[1].1).contains(&has_children));
    assert!(!classes(&items[0].1).contains(&has_children));
}

/// An answer that is not an array keeps the items; an element that is no
/// object is left out; an answer too long for a menu is not taken.
#[test]
fn objects_answers_of_the_wrong_type_are_not_taken() {
    let site = golden_site();
    let args = r#"{"theme_location":"menu-1","fallback_cb":false}"#;
    let plain = printed(hooked(&site, args, &[]).0);
    let wrong = [("wp_nav_menu_objects", Value::String(b"x".to_vec()))];
    assert_eq!(printed(hooked(&site, args, &wrong).0), plain);
    let kept = [(
        "wp_nav_menu_objects",
        Value::Array(vec![(Key::Int(1), Value::Int(1))]),
    )];
    assert_eq!(printed(hooked(&site, args, &kept).0), "False");
    let many = Value::Array((0..5000).map(|at| (Key::Int(at), Value::Int(at))).collect());
    let long = [("wp_nav_menu_objects", many)];
    assert_eq!(printed(hooked(&site, args, &long).0), plain);
}

const MENU_ARGS: &str = r#"{"theme_location":"menu-1","fallback_cb":false}"#;

/// The items `wp_nav_menu_objects` is handed, as the walker would print them.
fn handed(site: &Menus) -> Vec<(Key, Value)> {
    let (_, fired) = hooked(site, MENU_ARGS, &[]);
    let at = fired
        .iter()
        .position(|(hook, ..)| hook == "wp_nav_menu_objects")
        .unwrap();
    items_of(&fired[at].1)
}

/// The items `nav_menu_item_title` was handed, in the order they print.
fn shown(site: &Menus, answer: Vec<(Key, Value)>) -> Vec<Value> {
    let answers = [("wp_nav_menu_objects", Value::Array(answer))];
    let (_, fired) = hooked(site, MENU_ARGS, &answers);
    fired
        .iter()
        .filter(|(hook, ..)| hook == "nav_menu_item_title")
        .map(|(_, _, args)| args[0].clone())
        .collect()
}

fn named(item: &Value) -> Vec<Vec<u8>> {
    let Value::Object { properties, .. } = item else {
        panic!("{item:?}");
    };
    properties
        .iter()
        .map(|(key, _)| key.to_php_string())
        .collect()
}

/// An item with the classes a callback sets as a string, one given as an
/// array of its properties and one added are read back as such; none of
/// the properties core reads is kept twice.
#[test]
fn objects_answers_are_read_back_as_items() {
    let site = golden_site();
    let mut answer = handed(&site);
    let string = |text: &str| Value::String(text.as_bytes().to_vec());
    let ids: Vec<String> = answer
        .iter()
        .map(|(_, item)| text(&property(item, "ID")))
        .collect();
    set(&mut answer[0].1, "classes", string("solo"));
    set(&mut answer[1].1, "classes", string(""));
    let Value::Object { properties, .. } = answer[2].1.clone() else {
        panic!();
    };
    answer[2].1 = Value::Array(properties);
    let mut added = answer[0].1.clone();
    for (name, value) in [
        ("ID", Value::Int(90001)),
        ("db_id", Value::Int(90001)),
        ("menu_item_parent", Value::Int(0)),
        ("menu_order", Value::Int(90)),
        ("ext_own", string("mine")),
    ] {
        set(&mut added, name, value);
    }
    answer.push((Key::Int(90), added));
    let seen = shown(&site, answer);
    assert_eq!(seen.len(), 12);
    for item in &seen {
        let mut names = named(item);
        let all = names.len();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), all, "{item:?}");
    }
    let by = |id: &str| {
        seen.iter()
            .find(|item| text(&property(item, "ID")) == id)
            .unwrap()
    };
    let classes = |item: &Value| items_of(&property(item, "classes")).len();
    assert_eq!(classes(by(&ids[0])), 1);
    assert_eq!(
        text(&items_of(&property(by(&ids[0]), "classes"))[0].1),
        "solo"
    );
    assert_eq!(classes(by(&ids[1])), 0);
    assert!(!property(by(&ids[2]), "title").is_empty());
    let new = by("90001");
    assert_eq!(text(&property(new, "post_type")), "nav_menu_item");
    assert_eq!(text(&property(new, "ext_own")), "mine");
}

/// An answer may hold as many items as were handed and 4096 more.
#[test]
fn objects_answers_may_add_a_bounded_number_of_items() {
    let site = golden_site();
    let base = handed(&site);
    let with = |extra: usize| {
        let mut answer = base.clone();
        for at in 0..extra {
            let mut item = base[0].1.clone();
            let id = i64::try_from(100_000 + at).unwrap();
            set(&mut item, "ID", Value::Int(id));
            set(&mut item, "db_id", Value::Int(id));
            set(&mut item, "menu_item_parent", Value::Int(0));
            answer.push((Key::Int(id), item));
        }
        shown(&site, answer).len()
    };
    assert_eq!(with(4096), base.len() + 4096);
    assert_eq!(with(4097), base.len());
}

/// `nav_menu_item_args` is handed the menu's arguments, the item and its
/// depth, before the filters of the item's own markup.
#[test]
fn item_args_are_handed_the_arguments_the_item_and_its_depth() {
    let site = golden_site();
    let (_, fired) = hooked(&site, MENU_ARGS, &[]);
    let at = |name: &str| fired.iter().position(|(hook, ..)| hook == name).unwrap();
    assert!(at("nav_menu_item_args") < at("nav_menu_css_class"));
    let (_, object, given) = &fired[at("nav_menu_item_args")];
    assert_eq!(
        property(object, "theme_location"),
        Value::String(b"menu-1".to_vec())
    );
    let [item, Value::Int(0)] = &given[..] else {
        panic!("{given:?}");
    };
    assert_eq!(property(item, "menu_order"), Value::Int(1));
}

/// What an extension answers is what the item prints with, and the answer
/// that is no array is not taken.
#[test]
fn item_args_answers_are_read_back_for_the_item() {
    let site = golden_site();
    let plain = printed(hooked(&site, MENU_ARGS, &[]).0);
    assert!(!plain.contains("<b>Home</b></a>"));
    let key = |name: &str| Key::String(name.as_bytes().to_vec());
    let string = |text: &str| Value::String(text.as_bytes().to_vec());
    let answer = Value::Array(vec![
        (key("link_before"), string("<b>")),
        (key("link_after"), string("</b>")),
    ]);
    let marked = printed(hooked(&site, MENU_ARGS, &[("nav_menu_item_args", answer)]).0);
    assert!(marked.contains("<b>Home</b></a>"), "{marked}");
    let wrong = [("nav_menu_item_args", string("x"))];
    assert_eq!(printed(hooked(&site, MENU_ARGS, &wrong).0), plain);
}

/// The item's arguments are the menu's own while no extension has a
/// callback on `nav_menu_item_args`, and what one answers as an array, kept
/// in the object's class, once one has.
#[test]
fn item_args_are_taken_only_from_an_extension() {
    use crate::navigation::classic::nav_menu::item_args;
    use crate::site::NavMenuItem;
    use hyscribe_phpser::Key;

    let object = Value::Object {
        class: b"stdClass".to_vec(),
        properties: vec![(Key::String(b"menu".to_vec()), Value::Int(2))],
    };
    let item = NavMenuItem::default();
    let depth = Value::Int(0);
    assert!(item_args(&object, &item, &depth).is_none());
    let answer = Value::Array(vec![(Key::String(b"menu".to_vec()), Value::Int(3))]);
    let (taken, _) = hyscribe_testkit::hooks::recorded(&[("nav_menu_item_args", answer)], || {
        item_args(&object, &item, &depth)
    });
    let (_, kept) = taken.unwrap();
    assert_eq!(
        kept,
        Value::Object {
            class: b"stdClass".to_vec(),
            properties: vec![(Key::String(b"menu".to_vec()), Value::Int(3))],
        }
    );
    // An answer that is no array is not taken: the arguments stay.
    let (same, _) =
        hyscribe_testkit::hooks::recorded(&[("nav_menu_item_args", Value::Int(1))], || {
            item_args(&object, &item, &depth)
        });
    assert_eq!(same.unwrap().1, object);
    let (plain, _) =
        hyscribe_testkit::hooks::recorded(&[], || item_args(&Value::Null, &item, &depth));
    assert!(plain.is_none());
}

/// A menu whose stored term count is 0 still prints its published items,
/// while a menu with no items keeps its fallback.
#[test]
fn a_menu_counting_zero_still_prints_its_published_items() {
    let mut site = golden_site();
    let show = |site: &Menus, args: &str| {
        wp_nav_menu(site, &home(), &args_of(args), &mut Printed::default())
    };
    let expected = show(&site, r#"{"menu":"Main"}"#);
    assert!(matches!(expected, NavMenu::Printed(_)));
    for term in &mut site.terms {
        term.count = 0;
    }
    assert_eq!(show(&site, r#"{"menu":"Main"}"#), expected);
    assert!(matches!(show(&site, "{}"), NavMenu::Printed(_)));
    let empty = show(&site, r#"{"menu":"Empty"}"#);
    assert!(matches!(empty, NavMenu::PageMenu(_)));
    let located = show(&site, r#"{"menu":"Empty","theme_location":"menu-3"}"#);
    assert_eq!(located, NavMenu::False);
}
