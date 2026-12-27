// SPDX-License-Identifier: AGPL-3.0-or-later

use std::sync::Mutex;

use hyscribe_model::{Post, Term};

use super::*;
use crate::site::Previewing;
use hyscribe_model::PostQuery;

/// A page that signs, or not, and keeps the menus it is told of.
struct Page {
    signs: bool,
    menus: Mutex<Vec<(String, Value)>>,
}

impl Previewing for Page {
    fn menu(&self, hmac: &str, args: &Value) {
        self.menus.lock().unwrap().push((hmac.into(), args.clone()));
    }
    fn sidebar(&self, _: &[u8]) {}
    fn widget(&self, _: &[u8]) {}
    fn begins(&self, _: &[u8]) -> (i64, bool) {
        (1, true)
    }
    fn only(&self, _: &[u8]) -> Option<Vec<u8>> {
        None
    }
}

impl Site for Page {
    fn option(&self, _: &str) -> Option<Vec<u8>> {
        None
    }
    fn home_url(&self) -> Vec<u8> {
        Vec::new()
    }
    fn post(&self, _: u64) -> Option<Post> {
        None
    }
    fn post_terms(&self, _: u64, _: &str) -> Vec<Term> {
        Vec::new()
    }
    fn post_meta(&self, _: u64, _: &str) -> Option<Vec<u8>> {
        None
    }
    fn query(&self, _: &PostQuery) -> Vec<Post> {
        Vec::new()
    }
    fn wp_hash(&self, data: &[u8]) -> Option<String> {
        self.signs.then(|| format!("<{}>", data.len()))
    }
    fn previewing(&self) -> Option<&dyn Previewing> {
        Some(self)
    }
}

fn page(signs: bool) -> Page {
    Page {
        signs,
        menus: Mutex::default(),
    }
}

fn text(text: &str) -> Value {
    Value::String(text.into())
}

/// The arguments of a menu at a location, with `changes`.
fn args(changes: &[(&str, Value)]) -> Vec<(Key, Value)> {
    let mut args = Vec::new();
    for (name, value) in [
        ("walker", text("")),
        ("menu", text("")),
        ("theme_location", text("primary")),
        ("container", text("div")),
        ("items_wrap", text("%3$s")),
        ("fallback_cb", Value::Bool(false)),
        ("echo", Value::Bool(true)),
    ] {
        set(&mut args, name, value);
    }
    for (name, value) in changes {
        set(&mut args, name, value.clone());
    }
    args
}

/// The menu with the term ID 7 as `wp_nav_menu()` may be handed it.
fn term() -> Value {
    Value::Object {
        class: b"WP_Term".to_vec(),
        properties: vec![(key("term_id"), Value::Int(7))],
    }
}

/// `filter_wp_nav_menu_args()`'s conditions, one by one.
#[test]
fn a_menu_is_refreshed_where_php_can() {
    let site = page(true);
    let can = |changes: &[(&str, Value)]| {
        let mut args = args(changes);
        export(&site, &mut args);
        get(&args, "can_partial_refresh") == Some(&Value::Bool(true))
    };
    let nowhere = ("theme_location", text(""));
    let object = Value::Array(vec![(Key::Int(0), Value::Int(1))]);
    assert!(can(&[]));
    assert!(!can(&[("echo", Value::Bool(false))]));
    assert!(can(&[("fallback_cb", text("wp_page_menu"))]));
    assert!(!can(&[("fallback_cb", object.clone())]));
    assert!(can(&[("walker", text("Walker"))]));
    assert!(!can(&[("walker", object)]));
    assert!(!can(std::slice::from_ref(&nowhere)));
    for (menu, found) in [
        (text("7"), true),
        (Value::Int(7), true),
        (term(), true),
        (text("main"), false),
        (text("0"), false),
    ] {
        let given = [nowhere.clone(), ("menu", menu)];
        assert_eq!(can(&given), found, "{given:?}");
    }
    let bare = ("container", Value::Bool(false));
    assert!(!can(std::slice::from_ref(&bare)));
    assert!(can(&[bare.clone(), ("items_wrap", text("<ul>%3$s</ul>"))]));
    assert!(!can(&[bare, ("items_wrap", Value::Null)]));
    assert!(!can(&[("echo", Value::Null)]));
}

/// The frame gets the arguments sorted and signed, a menu by its ID, and of
/// one it cannot refresh no callback.
#[test]
fn the_frame_gets_signed_arguments() {
    let site = page(true);
    let walks = Value::Array(vec![(Key::Int(0), Value::Int(1))]);
    let mut given = args(&[("menu", term()), ("walker", walks.clone())]);
    export(&site, &mut given);
    let (hmac, exported) = site.menus.lock().unwrap().remove(0);
    let sorted = exported.as_array().unwrap();
    let names = sorted.iter().map(|(name, _)| name.to_php_string());
    let names = names.map(|name| String::from_utf8(name).unwrap());
    assert_eq!(
        names.collect::<Vec<_>>().join(" "),
        "can_partial_refresh container echo fallback_cb items_wrap menu theme_location walker args_hmac"
    );
    let signed = &sorted[..sorted.len() - 1];
    let bytes = encode(&Value::Array(signed.to_vec())).len();
    assert_eq!(
        hmac,
        format!("<{}>", bytes + "customize_nav_menu_args|".len())
    );
    assert_eq!(exported.get_str("args_hmac"), Some(&text(&hmac)));
    assert_eq!(exported.get_str("menu"), Some(&Value::Int(7)));
    for name in ["walker", "fallback_cb"] {
        assert_eq!(exported.get_str(name), Some(&text("")), "{name}");
    }
    // The menu itself is printed with what it was given.
    assert_eq!(get(&given, "walker"), Some(&walks));
    assert_eq!(marked(b"<div>".to_vec(), &given), b"<div>");
    // Without a salt nothing is signed, and nothing sent.
    let unsigned = page(false);
    let mut given = args(&[]);
    export(&unsigned, &mut given);
    assert!(unsigned.menus.lock().unwrap().is_empty());
    assert_eq!(marked(b"<div>".to_vec(), &given), b"<div>");
}

/// A preview's menu is signed from the arguments `wp_nav_menu()` was given.
#[test]
fn a_preview_s_menu_is_signed_as_it_is_asked_for() {
    let site = page(true);
    let given = [
        ("theme_location", text("primary")),
        ("item_spacing", text("odd")),
        ("ext_own", text("kept")),
    ];
    let given = given.map(|(name, value)| (key(name), value));
    let args = super::super::NavMenuArgs::parse(&site, &Value::Array(given.into()));
    assert_eq!(args.item_spacing, b"preserve");
    let own = text("kept");
    assert_eq!(get(&args.array, "ext_own"), Some(&own));
    let (hmac, exported) = site.menus.lock().unwrap().remove(0);
    assert_eq!(exported.get_str("args_hmac"), Some(&text(&hmac)));
    assert_eq!(exported.get_str("ext_own"), Some(&own));
    assert_eq!(get(&args.array, EXPORTED), Some(&exported));
}

/// The attributes stand after the name of the first tag.
#[test]
fn a_menu_s_container_names_its_partial() {
    let mut given = args(&[]);
    export(&page(true), &mut given);
    let shown = |markup: &str| String::from_utf8(marked(markup.into(), &given)).unwrap();
    let menu = shown("<nav_2 class=\"x\"><b></b></nav_2>");
    let start = "<nav_2  data-customize-partial-id=\"nav_menu_instance[&lt;";
    assert!(menu.starts_with(start), "{menu}");
    assert!(menu.ends_with("}\" class=\"x\"><b></b></nav_2>"), "{menu}");
    for bare in ["", "text", "<", "< b>", " <b>"] {
        assert_eq!(shown(bare), bare);
    }
}
