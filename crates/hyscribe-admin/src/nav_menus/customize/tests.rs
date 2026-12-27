// SPDX-License-Identifier: AGPL-3.0-or-later

use super::super::tests::asking;
use super::*;
use crate::tests::Role;

const ADMIN: Role = Role("m48two+content:administrator");

fn php(value: &Value, name: &str) -> String {
    text(&value.get_str(name).unwrap().to_php_string())
}

/// A stored item is read with the first by name of the menus that hold it, and
/// what is no menu item has the defaults.
#[test]
fn a_stored_item_has_the_menu_that_holds_it() {
    let (item, _, asked) = asking(|| stored_item(&ADMIN, 917));
    assert_eq!(item.get_str("nav_menu_term_id"), Some(&Value::Int(901)));
    assert_eq!(php(&item, "type"), "post_type_archive");
    assert_eq!(php(&item, "type_label"), "Post Type Archive");
    let [query] = &asked[..] else {
        panic!("{asked:?}");
    };
    assert_eq!(query.taxonomy, "nav_menu");
    assert_eq!(query.objects, [917]);
    assert!(matches!(query.order, Some((TermOrder::Name, false))));
    let side = stored_item(&ADMIN, 921);
    assert_eq!(side.get_str("nav_menu_term_id"), Some(&Value::Int(902)));
    assert_eq!(php(&side, "title"), "Side link");
    // A page, a post that is not there and one the preview would make.
    for id in [2, 99_999, -1] {
        let none = stored_item(&ADMIN, id);
        assert_eq!(none.get_str("object_id"), Some(&Value::Int(0)), "{id}");
        assert_eq!(php(&none, "type"), "custom", "{id}");
        assert_eq!(php(&none, "type_label"), "Custom Link", "{id}");
        assert_eq!(php(&none, "original_title"), "", "{id}");
    }
}

/// A previewed item's `original_title` and `type_label` follow what it links to.
#[test]
fn a_previewed_item_is_labelled_by_what_it_links_to() {
    let added = |kind: &str, name: &str, id: i64| {
        let given = object(vec![
            ("type", value(kind)),
            ("object", value(name)),
            ("object_id", Value::Int(id)),
        ]);
        let shown = previewed_value(&ADMIN, given);
        (php(&shown, "original_title"), php(&shown, "type_label"))
    };
    let of = |title: &str, label: &str| (title.to_string(), label.to_string());
    assert_eq!(added("post_type", "page", 2), of("Sample Page", "Page"));
    // A page without a title.
    let untitled = of("#932 (no title)", "Page");
    assert_eq!(added("post_type", "page", 932), untitled);
    assert_eq!(added("post_type", "page", 0), of("", "Page"));
    let category = of("Uncategorized", "Category");
    assert_eq!(added("taxonomy", "category", 1), category);
    assert_eq!(added("taxonomy", "category", 0), of("", "Category"));
    let archive = of("Post Archives", "Post Type Archive");
    assert_eq!(added("post_type_archive", "post", -9), archive);
    assert_eq!(added("custom", "", 0), of("", "Custom Link"));
    // A type or taxonomy nobody registered goes by its own name.
    for kind in ["post_type", "taxonomy"] {
        assert_eq!(added(kind, "ghost", 0), of("", "ghost"), "{kind}");
    }
    // A deleted item is false.
    assert_eq!(
        previewed_value(&ADMIN, Value::Bool(false)),
        Value::Bool(false)
    );
}

/// The form for a new page or post is there for who may publish one, and
/// each kind of section is indented as PHP prints it.
#[test]
fn a_section_offers_a_new_item_to_who_may_publish_it() {
    let types = item_types(&ADMIN);
    let shown = sections_of(&ADMIN, &types);
    for name in ["page", "post"] {
        assert!(shown.contains(&format!("id=\"create-item-input-{name}\"")));
    }
    let may_not = Role("m48two+content:subscriber");
    let kept = sections_of(&may_not, &types);
    assert!(!kept.contains("create-item-input"), "{kept}");
    for (kind, name, tabs) in [
        ("post_type", "page", 22),
        ("post_type", "post", 22),
        ("taxonomy", "category", 8),
    ] {
        let indent = "\t".repeat(tabs);
        let list = format!(
            "\n{indent}<ul class=\"available-menu-items-list\" data-type=\"{kind}\" data-object=\"{name}\""
        );
        assert!(kept.contains(&list), "{name}: {kept}");
    }
}

/// A section without a label of its type names the kind.
#[test]
fn a_section_without_a_label_names_its_kind() {
    let bare = object(vec![
        ("title", value("Things")),
        ("type", value("ext_kind")),
        ("object", value("ext_thing")),
    ]);
    let shown = sections_of(&ADMIN, &[bare]);
    assert!(shown.contains("data-type_label=\"ext_kind\""), "{shown}");
}

/// The settings of a changeset have the values it previews, and those it
/// holds no valid value of what is stored.
#[test]
fn a_changed_setting_without_a_value_keeps_what_is_stored() {
    let site = Role("m48two+content+previewed:administrator");
    let ids = [
        ("nav_menu[-1]", -1, true),
        ("nav_menu[901]", 901, true),
        ("nav_menu[-3]", -3, true),
        ("nav_menu_item[-2]", -2, false),
        ("nav_menu_item[921]", 921, false),
    ];
    let ids = ids.map(|(name, id, menu)| (name.to_string(), id, menu));
    let shown = customized(&site, &ids);
    let names: Vec<&str> = shown.changed.iter().map(|(name, _)| &**name).collect();
    assert_eq!(names, ids.each_ref().map(|(name, ..)| &**name));
    let menu = term(&site, 901, MENU).unwrap();
    let values: Vec<Value> = shown.changed.into_iter().map(|(_, value)| value).collect();
    assert_eq!(php(&values[0], "name"), "Drafted");
    assert_eq!(values[1], menu_value(&site, Some(&menu)));
    assert_eq!(values[2], menu_value(&site, None));
    assert_eq!(php(&values[3], "original_title"), "Sample Page");
    assert_eq!(values[4], stored_item(&site, 921));
}

/// The lists asked for together are given by type and object, one asked for
/// twice once; without a type and object there is nothing to list.
#[test]
fn the_lists_asked_for_together_are_named() {
    let asked = |json: &str| {
        let post = hyscribe_phpser::json_decode(json.as_bytes()).unwrap();
        let asked = Asked {
            get: &[],
            post: post.as_array().unwrap(),
            referer: None,
            uri: b"/hs-admin/admin-ajax",
            home: "http://wp.test",
            user: 1,
            now: 0,
            ip: b"",
            agent: b"",
            form: None,
        };
        let items = available(&ADMIN, &asked, &[])?;
        let lists = items.get_str("items").unwrap().as_array().unwrap().to_vec();
        let lists = lists.into_iter();
        Ok(lists
            .map(|(name, list)| (text(&name.to_php_string()), list))
            .collect::<Vec<_>>())
    };
    let missing = Err(value("nav_menus_missing_type_or_object_parameter"));
    assert_eq!(asked("[]"), missing);
    assert_eq!(asked(r#"{"type":"post_type"}"#), missing);
    assert_eq!(asked(r#"{"item_types":[{"type":"taxonomy"}]}"#), missing);
    let ghost = asked(r#"{"type":"post_type","object":"ghost"}"#);
    assert_eq!(ghost, Err(value("nav_menus_invalid_post_type")));
    let pages = |page| load(&ADMIN, ("post_type", "page"), page, &[]).unwrap();
    let one = asked(r#"{"type":"post_type","object":"page"}"#);
    assert_eq!(one, Ok(vec![("post_type:page".to_string(), pages(0))]));
    let both = asked(
        r#"{"item_types":[{"type":"post_type","object":"page"},{"type":"taxonomy","object":"category","page":"0"},{"type":"post_type","object":"page","page":"1"}]}"#,
    );
    let terms = load(&ADMIN, ("taxonomy", "category"), 0, &[]).unwrap();
    let expected = vec![
        ("post_type:page".to_string(), pages(1)),
        ("taxonomy:category".to_string(), terms),
    ];
    assert_eq!(both, Ok(expected));
}

/// To create an item's page or post takes both of its type's capabilities.
#[test]
fn a_new_page_takes_both_capabilities() {
    for name in ["page", "post"] {
        assert!(may_create(&ADMIN, name), "{name}");
        assert!(!may_create(&Role("records:drafter"), name), "{name}");
        assert!(!may_create(&Role("m48two:subscriber"), name), "{name}");
    }
    assert!(!may_create(&ADMIN, "attachment"));
}

/// The panel shows a menu's items of any status but the trash's and those no
/// one has saved.
#[test]
fn the_panel_asks_for_the_items_of_every_status() {
    let menu = Term {
        id: 901,
        ..Term::default()
    };
    for (any, out) in [
        (true, Some(vec!["trash".into(), "auto-draft".into()])),
        (false, None),
    ] {
        let (_, asked, _) = asking(|| menu_items(&ADMIN, &menu, any));
        let [query] = &asked[..] else {
            panic!("{asked:?}");
        };
        assert_eq!(query.post_types, ["nav_menu_item"]);
        assert_eq!(query.statuses_out, out);
    }
}

fn ids(items: &Value) -> Vec<String> {
    let items = items.as_array().unwrap().iter();
    items.map(|(_, item)| php(item, "id")).collect()
}

/// The lists of items to add read the newest posts ten at a time, the
/// attachments by the status they have, and the terms in most use.
#[test]
fn the_lists_read_ten_at_a_time() {
    for (name, page, statuses) in [
        ("page", 0, vec![]),
        ("post", 3, vec![]),
        ("attachment", 1, status("inherit")),
    ] {
        let (_, asked, _) = asking(|| load(&ADMIN, ("post_type", name), page, &[]));
        let [query] = &asked[..] else {
            panic!("{asked:?}");
        };
        assert_eq!(query.post_types, [name]);
        assert_eq!(query.statuses, statuses, "{name}");
        assert_eq!((query.limit, query.offset), (10, page * 10), "{name}");
        assert!(matches!(query.order[..], [(OrderBy::Date, false)]));
    }
    let (_, _, asked) = asking(|| load(&ADMIN, ("taxonomy", "category"), 2, &[]));
    let query = &asked[0];
    assert_eq!(query.taxonomy, "category");
    assert_eq!((query.limit, query.offset), (Some(10), 20));
    assert!(matches!(query.order, Some((TermOrder::Count, true))));
    let refused = load(&ADMIN, ("post_type", "ghost"), 0, &[]);
    assert_eq!(refused, Err(value("nav_menus_invalid_post_type")));
    let refused = load(&ADMIN, ("taxonomy", "ghost"), 0, &[]);
    assert_eq!(refused, Err(value("invalid_taxonomy")));
}

/// The first page of pages starts with the home page and the changeset's own
/// pages, then those the site's options name, listed once.
#[test]
fn the_first_pages_are_the_site_s_own() {
    let listed = |page: u32, created: &[u64]| {
        let (items, asked, _) = asking(|| load(&ADMIN, ("post_type", "page"), page, created));
        (ids(&items.unwrap()), asked[0].exclude.clone())
    };
    let (first, _) = listed(0, &[931, 934]);
    assert_eq!(first[..2], ["home", "post-931"]);
    assert!(!first.contains(&"post-934".to_string()), "{first:?}");
    let (second, exclude) = listed(1, &[931]);
    assert!(!second.contains(&"home".to_string()), "{second:?}");
    assert!(exclude.is_empty());
    let front = Role("m48two+content+front:administrator");
    let (items, asked, _) = asking(|| load(&front, ("post_type", "page"), 0, &[]));
    let shown = ids(&items.unwrap());
    assert!(!shown.contains(&"home".to_string()), "{shown:?}");
    let kept: Vec<String> = asked[0]
        .exclude
        .iter()
        .map(|id| format!("post-{id}"))
        .collect();
    assert!(!kept.is_empty());
    assert_eq!(shown[..kept.len()], kept[..]);
}

/// A search reads twenty posts and twenty terms a page, and on its first
/// page the posts the changeset made.
#[test]
fn a_search_reads_twenty_at_a_time() {
    let run = |page: u32, created: &[u64]| {
        let (_, posts, terms) = asking(|| search_items(&ADMIN, b"news", page, created));
        (posts, terms)
    };
    let (posts, terms) = run(3, &[931]);
    let [query] = &posts[..] else {
        panic!("{posts:?}");
    };
    assert_eq!(query.post_types, ["post", "page"]);
    assert_eq!((query.limit, query.offset), (20, 40));
    assert!(matches!(
        query.order[..],
        [(OrderBy::Relevance, false), (OrderBy::Date, false)]
    ));
    let named = &terms[0];
    assert_eq!(named.taxonomies.len(), TAXONOMIES.len());
    assert_eq!(named.name_like.as_deref(), Some("news"));
    assert_eq!((named.limit, named.offset), (Some(20), 40));
    assert!(matches!(named.order, Some((TermOrder::Name, false))));
    assert_eq!(run(1, &[]).0.len(), 1);
    let (posts, _) = run(1, &[931]);
    let [made, _] = &posts[..] else {
        panic!("{posts:?}");
    };
    assert_eq!(made.statuses, status("auto-draft"));
    assert_eq!(made.include, Some(vec![931]));
    assert_eq!((made.limit, made.offset), (u32::MAX, 0));
}

/// A search without a word lists the newest.
#[test]
fn a_search_without_a_word_lists_the_newest() {
    let (_, posts, _) = asking(|| search_items(&ADMIN, b"", 1, &[]));
    let [query] = &posts[..] else {
        panic!("{posts:?}");
    };
    assert!(matches!(query.order[..], [(OrderBy::Date, false)]));
}

/// A term found by name is read with the taxonomy it is of.
#[test]
fn a_found_term_is_of_its_taxonomy() {
    let (found, _, asked) = asking(|| found_terms(&ADMIN, b"news", 0));
    let [term] = &found[..] else {
        panic!("{found:?}");
    };
    assert_eq!(php(term, "id"), "term-904");
    assert_eq!(php(term, "object"), "category");
    assert_eq!(php(term, "type_label"), "Category");
    assert_eq!(asked.len(), 1 + TAXONOMIES.len());
    for (query, (name, _)) in asked[1..].iter().zip(TAXONOMIES) {
        assert_eq!(query.taxonomy, name);
        assert_eq!(query.include, [904]);
    }
    assert!(found_terms(&ADMIN, b"no such term", 0).is_empty());
}

/// "home" and its parts find the link to the home page while no page is the
/// front page.
#[test]
fn a_search_finds_the_home_page() {
    let front = Role("m48two+content+front:administrator");
    let has = |site: &Role, wanted: &[u8]| {
        ids(&search_items(site, wanted, 1, &[])).contains(&"home".to_string())
    };
    assert!(has(&ADMIN, b"Hom"));
    assert!(!has(&ADMIN, b"news"));
    assert!(!has(&front, b"Hom"));
}
