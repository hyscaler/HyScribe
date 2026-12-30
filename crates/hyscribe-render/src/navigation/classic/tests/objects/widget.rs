// SPDX-License-Identifier: AGPL-3.0-or-later

//! The Navigation Menu widget against `reference/nav-menu-widget/golden.sh`:
//! the widget in a legacy widget block and in a sidebar, over the menus and
//! pages the golden lists, with the callbacks its flags name.

use std::sync::Arc;

use hyscribe_model::hooks::{self, Dispatch};
use hyscribe_phpser::Key;

use super::nav_menu::{golden_site_of, hex, json, text};
use super::*;
use crate::navigation::classic::Printed;
use crate::widgets::{Args, Placed};

const GOLDEN: &str = include_str!("../../../../../tests/golden/nav-menu-widget.tsv");

fn named<'a>(pairs: &'a [(Key, Value)], name: &str) -> Option<&'a Value> {
    let found = pairs
        .iter()
        .find(|(key, _)| key.to_php_string() == name.as_bytes());
    found.map(|(_, value)| value)
}

fn put(pairs: &mut Vec<(Key, Value)>, name: &str, value: Value) {
    let key = Key::String(name.as_bytes().to_vec());
    match pairs.iter_mut().find(|(set, _)| *set == key) {
        Some((_, old)) => *old = value,
        None => pairs.push((key, value)),
    }
}

/// The callbacks of the golden script's flags.
struct Flagged(Vec<String>);

impl Flagged {
    fn args(&self) -> Option<&str> {
        self.0
            .iter()
            .map(String::as_str)
            .find(|flag| flag.starts_with("args-"))
    }
}

impl Dispatch for Flagged {
    fn attached(&self, hook: &str) -> bool {
        match hook {
            "navigation_widgets_format" => self.0.iter().any(|flag| flag == "xhtml"),
            "widget_nav_menu_args" => self.args().is_some(),
            _ => false,
        }
    }

    fn filter(&self, hook: &str, value: Value, args: &[Value]) -> Value {
        let Value::Array(mut given) = value else {
            return Value::String(b"xhtml".to_vec());
        };
        assert_eq!(hook, "widget_nav_menu_args");
        let [
            Value::Object { properties, .. },
            Value::Array(wrappers),
            Value::Array(instance),
        ] = args
        else {
            panic!("{args:?}");
        };
        let word = |name| text(named(wrappers, name).unwrap_or(&Value::String(b"none".to_vec())));
        let string = |text: &str| Value::String(text.as_bytes().to_vec());
        match self.args().unwrap() {
            "args-class" => {
                let slug = text(named(properties, "slug").unwrap());
                let class = format!(
                    "w{}-{slug}-{}-{}-{}-{}",
                    wrappers.len(),
                    instance.len(),
                    word("widget_id"),
                    word("widget_name"),
                    given.len()
                );
                put(&mut given, "menu_class", string(&class));
            }
            "args-ids" => {
                let class = format!(
                    "{}-{}-{}",
                    word("widget_id"),
                    word("widget_name"),
                    word("before_widget")
                );
                put(&mut given, "menu_class", string(&class));
            }
            "args-depth" => put(&mut given, "depth", Value::Int(1)),
            "args-echo" => put(&mut given, "echo", Value::Bool(false)),
            "args-menu" => put(&mut given, "menu", string("Footer links")),
            "args-fallback" => {
                put(&mut given, "fallback_cb", string("wp_page_menu"));
                put(&mut given, "menu", string("Empty"));
            }
            "args-extra" => {
                put(&mut given, "container", string("nav"));
                put(&mut given, "container_class", string("extra"));
                put(&mut given, "before", string("<i>"));
            }
            other => panic!("{other}"),
        }
        Value::Array(given)
    }

    fn action(&self, _: &str, _: &[Value]) {}
}

fn dispatch(flags: &str) -> Arc<dyn Dispatch> {
    Arc::new(Flagged(flags.split(',').map(str::to_string).collect()))
}

/// Every case prints what PHP printed: the widget in a legacy widget
/// block, then the one a sidebar holds.
#[test]
fn widget_prints_as_php_prints_it() {
    let theme = twentytwentyfive();
    let mut site = golden_site_of(GOLDEN);
    let request = home();
    // PHP keeps the menus' printed IDs for the whole run.
    let mut printed = Printed::default();
    let mut failures = Vec::new();
    let (mut blocks, mut sidebars) = (0, 0);
    for line in GOLDEN.lines() {
        let fields: Vec<&str> = line.split('\t').collect();
        let (name, flags) = (fields.get(1).copied().unwrap_or(""), fields.get(2).copied());
        site.html5
            .set(flags.is_some_and(|flags| flags.contains("html5")));
        let ours = match fields[0] {
            "case" if name == "fallback" => continue,
            "case" => {
                blocks += 1;
                hooks::scoped(&dispatch(flags.unwrap()), || {
                    let mut renderer = Renderer::new(&theme, &site, &request);
                    renderer.nav_printed = printed.clone();
                    let html = renderer.render(&hex(fields[3]));
                    printed = renderer.nav_printed.clone();
                    html
                })
            }
            "sidebar" => {
                sidebars += 1;
                let value = Value::Array(vec![
                    (Key::Int(2), json(fields[4])),
                    (Key::String(b"_multiwidget".to_vec()), Value::Int(1)),
                ]);
                site.options.retain(|(name, _)| *name != "widget_nav_menu");
                site.options.push((
                    "widget_nav_menu",
                    String::from_utf8(hyscribe_phpser::encode(&value)).unwrap(),
                ));
                let args = Args {
                    before_widget: b"<section id=\"%1$s\" class=\"widget %2$s\">".to_vec(),
                    after_widget: b"</section>".to_vec(),
                    before_title: b"<h2>".to_vec(),
                    after_title: b"</h2>".to_vec(),
                };
                hooks::scoped(&dispatch(flags.unwrap()), || {
                    let mut renderer = Renderer::new(&theme, &site, &request);
                    renderer.nav_printed = printed.clone();
                    let placed = renderer.sidebar_widget(fields[3].as_bytes(), &args);
                    printed = renderer.nav_printed.clone();
                    match placed {
                        Placed::Shown(shown) => shown,
                        _ => b"not placed".to_vec(),
                    }
                })
            }
            _ => continue,
        };
        let php = String::from_utf8(hex(fields.last().unwrap())).unwrap();
        let ours = String::from_utf8_lossy(&ours).into_owned();
        if ours != php {
            failures.push(format!("{name}\n  php:  {php:?}\n  ours: {ours:?}"));
        }
    }
    assert!(
        failures.is_empty(),
        "{} differ:\n{}",
        failures.len(),
        failures.join("\n")
    );
    assert_eq!((blocks, sidebars), (26, 4));
}

/// A menu that falls back to the page menu is not ported: a sidebar leaves
/// the widget unplaced and a legacy widget block shows nothing.
#[test]
fn a_page_menu_fallback_is_not_ported() {
    let theme = twentytwentyfive();
    let mut site = golden_site_of(GOLDEN);
    let request = home();
    let value = Value::Array(vec![
        (Key::Int(2), json(r#"{"title":"Menu","nav_menu":"2"}"#)),
        (Key::String(b"_multiwidget".to_vec()), Value::Int(1)),
    ]);
    let stored = String::from_utf8(hyscribe_phpser::encode(&value)).unwrap();
    site.options.retain(|(name, _)| *name != "widget_nav_menu");
    site.options.push(("widget_nav_menu", stored));
    let args = Args {
        before_widget: b"<section>".to_vec(),
        after_widget: b"</section>".to_vec(),
        before_title: b"<h2>".to_vec(),
        after_title: b"</h2>".to_vec(),
    };
    hooks::scoped(&dispatch("args-fallback"), || {
        let mut renderer = Renderer::new(&theme, &site, &request);
        let placed = renderer.sidebar_widget(b"nav_menu-2", &args);
        assert!(matches!(placed, Placed::NotPorted));
    });
    let block = fields_of(GOLDEN, "fallback");
    hooks::scoped(&dispatch("args-fallback"), || {
        let html = Renderer::new(&theme, &site, &request).render(&hex(&block));
        assert_eq!(html, b"");
    });
}

/// The block markup of the golden's case `name`.
fn fields_of(golden: &str, name: &str) -> String {
    let case = golden.lines().find(|line| {
        let fields: Vec<&str> = line.split('\t').collect();
        fields[0] == "case" && fields[1] == name
    });
    case.unwrap().split('\t').nth(3).unwrap().to_string()
}
