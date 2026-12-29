// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;
use crate::tests::Role;

/// An instance posted without a valid value is previewed as none where
/// nothing is stored, and as what is stored where something is.
#[test]
fn an_instance_without_a_valid_value_keeps_what_is_stored() {
    let site = Role("w84xplaced:administrator");
    let posted = [
        ("widget_text[2]".to_string(), None),
        ("widget_text[3]".to_string(), None),
        ("widget_search[4]".to_string(), Some(Value::Bool(true))),
        ("widget_texts[5]".to_string(), None),
        ("widget_text[6".to_string(), None),
        ("widget_text[7]".to_string(), Some(Value::Bool(true))),
    ];
    let shown = previewed(&site, "widget_text", &posted).unwrap();
    let Maybe::Value(shown) = maybe_unserialize(&shown) else {
        panic!("{shown:?}");
    };
    assert_eq!(shown.get_str("2"), Some(&Value::String(b"x".to_vec())));
    assert_eq!(shown.get_str("3"), Some(&Value::Array(Vec::new())));
    assert_eq!(shown.get_str("7"), Some(&Value::Bool(true)));
    for other in ["4", "5", "6"] {
        assert_eq!(shown.get_str(other), None, "{other}");
    }
    // One posted for an option the site has not is all there is.
    let posted = [("widget_ext[2]".to_string(), Some(Value::Int(1)))];
    let alone = previewed(&site, "widget_ext", &posted);
    assert_eq!(alone, Some(b"a:1:{i:2;i:1;}".to_vec()));
    // A widget nobody posted is as stored.
    let site: &dyn WidgetsSite = &site;
    assert_eq!(
        previewed(site, "widget_text", &[]),
        site.option("widget_text")
    );
}

/// Core's widgets are refreshed by themselves where the theme supports it.
#[test]
fn core_s_widgets_are_refreshed_by_themselves() {
    let listed = |base: &str| RegisteredWidget {
        id: format!("{base}-2").into_bytes(),
        base: base.into(),
        number: b"2".to_vec(),
        instance: None,
    };
    let widgets = [listed("text"), listed("text"), listed("my-pages")];
    let shown = refreshed(&Role("w84xrefresh:administrator"), &widgets);
    let expected = crate::page::object(vec![
        ("text", Value::Bool(true)),
        ("my-pages", Value::Bool(false)),
    ]);
    assert_eq!(shown, expected);
    let none = refreshed(&Role("w84xplaced:administrator"), &widgets);
    assert_eq!(none, Value::Array(Vec::new()));
}

/// A sidebar with the widgets `ids`, as the preview's setting.
fn placed(ids: &[&str]) -> (String, Option<Value>) {
    let ids = ids.iter().map(|id| Value::String(id.as_bytes().to_vec()));
    ("sidebars_widgets[sidebar-1]".into(), Some(items(ids)))
}

/// A sidebar shows the form of each widget it lists that is registered, in
/// its place in the list.
#[test]
fn a_sidebar_shows_the_forms_of_its_widgets() {
    let site = Role("w84three:administrator");
    let title = crate::page::object(vec![("title", Value::String(b"Hi & bye".to_vec()))]);
    let instances = |number: i64| {
        let key = format!("widget_search[{number}]");
        (key, Some(title.clone()))
    };
    let multi = ("widget_search[_multiwidget]".into(), Some(Value::Int(1)));
    let posted = [
        instances(8),
        instances(9),
        multi,
        placed(&["search-9", "gone-3", "search-8"]),
    ];
    let shown = customized(&site, &posted, ("/hs-admin/customize", false)).unwrap();
    assert_eq!(shown.sidebars.len(), 3);
    let [footer, header, below] = &shown.sidebars[..] else {
        panic!("{:?}", shown.sidebars);
    };
    assert_eq!((footer.count, header.count, below.count), (3, 2, 0));
    let forms: Vec<_> = footer.forms.iter().collect();
    let told = |form: &Form| (form.id.clone(), form.name.clone(), form.priority);
    let told: Vec<_> = forms.into_iter().map(told).collect();
    let search = |id: &str, at: i64| (id.to_string(), "Search".to_string(), at);
    assert_eq!(told, [search("search-9", 0), search("search-8", 2)]);
    let form = &footer.forms[0];
    assert!(form.content.contains("value=\"Hi &amp; bye\""));
    assert!(!form.control.contains("Hi &amp; bye"));
    assert!(shown.settings.contains("Your theme has 3 widget areas"));
}

/// Each sidebar is a block editor where the theme leaves it on: its widgets
/// have settings and no forms, and its description is the editor's.
#[test]
fn the_block_editor_takes_the_place_of_the_forms() {
    let site = Role("w84block:administrator");
    let shown = customized(&site, &[], ("/hs-admin/customize", false)).unwrap();
    assert!(shown.blocks);
    assert!(!shown.instances.is_empty() && !shown.templates.is_empty());
    assert!(shown.sidebars.iter().any(|shelf| shelf.count > 0));
    for shelf in &shown.sidebars {
        assert!(shelf.forms.is_empty() && shelf.description.is_empty());
    }
}

/// Nothing is shown where the theme has no sidebars, where the
/// screen would store its options anew, or for a widget without a form.
#[test]
fn what_the_customizer_would_store_is_not_answered() {
    let shown = |role, posted: &[(String, Option<Value>)]| {
        customized(&Role(role), posted, ("/hs-admin/customize", false)).is_some()
    };
    assert!(shown("w84tt1:administrator", &[]));
    for role in [
        "administrator",
        "w84xold:administrator",
        "w84xstring:administrator",
        "w84xplaced:administrator",
    ] {
        assert!(!shown(role, &[]), "{role}");
    }
    let told = |role| registered(&Role(role));
    for role in [
        "administrator",
        "w84xold:administrator",
        "w84xstring:administrator",
    ] {
        assert!(told(role).is_none(), "{role}");
    }
    let placed = told("w84xplaced:administrator").unwrap().placed;
    let text = (b"text-2".to_vec(), "widget_text[2]".to_string());
    assert_eq!(placed, [("sidebar-1".to_string(), vec![text])]);
}

/// The strings count the sidebars the page does not show.
#[test]
fn the_strings_count_the_other_sidebars() {
    let told = |sidebars: usize| {
        let strings = l10n(sidebars);
        let some = strings.get_str("someAreasShown").unwrap();
        let some = some.as_array().unwrap().iter();
        let some: Vec<String> = some.map(|(_, say)| text(&say.to_php_string())).collect();
        let none = strings.get_str("noAreasShown").unwrap();
        (some, text(&none.to_php_string()))
    };
    let hidden = "this particular page does not display";
    let other = format!("Your theme has 1 other widget area, but {hidden} it.");
    let one = format!("Your theme has 1 widget area, but {hidden} it.");
    assert_eq!(told(1), (vec![other.clone()], one));
    let two = format!("Your theme has 2 other widget areas, but {hidden} them.");
    let all = format!("Your theme has 3 widget areas, but {hidden} them.");
    assert_eq!(told(3), (vec![other, two], all));
}
