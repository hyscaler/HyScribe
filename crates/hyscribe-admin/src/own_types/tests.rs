// SPDX-License-Identifier: AGPL-3.0-or-later

use hyscribe_phpser::Value;

use super::{Labels, OwnTaxonomy, OwnType, TermsBox};

fn args(json: &str) -> Value {
    hyscribe_phpser::json_decode(json.as_bytes()).unwrap()
}

#[test]
fn post_type_capabilities_follow_the_registered_bases_and_overrides() {
    let register = |json| OwnType::registered("ext_index", &args(json), Vec::new());
    let mapped = register(
        r#"{"capability_type":["index","indices"],"map_meta_cap":true,
        "capabilities":{"edit_posts":"maintain","delete_private_posts":"purge","other":"extra"}}"#,
    );
    for (key, expected) in [
        ("edit_post", "edit_index"),
        ("read_post", "read_index"),
        ("delete_post", "delete_index"),
        ("edit_posts", "maintain"),
        ("create_posts", "maintain"),
        ("edit_others_posts", "edit_others_indices"),
        ("delete_posts", "delete_indices"),
        ("publish_posts", "publish_indices"),
        ("read_private_posts", "read_private_indices"),
        ("read", "read"),
        ("delete_private_posts", "purge"),
        ("delete_published_posts", "delete_published_indices"),
        ("delete_others_posts", "delete_others_indices"),
        ("edit_private_posts", "edit_private_indices"),
        ("edit_published_posts", "edit_published_indices"),
        ("other", "extra"),
    ] {
        assert_eq!(mapped.cap(key), expected, "{key}");
    }
    let plain = register(r#"{"capability_type":"book"}"#);
    assert_eq!(plain.cap("edit_post"), "edit_book");
    assert_eq!(plain.cap("create_posts"), "edit_books");
    assert_eq!(plain.cap("read"), "");
    let page = register(r#"{"capability_type":"page","capabilities":{}}"#);
    assert_eq!(page.cap("edit_private_posts"), "edit_private_pages");
    assert_eq!(register("{}").cap("read"), "read");
    assert_eq!(register(r#"{"map_meta_cap":false}"#).cap("read"), "");
    let pair = register(r#"{"capability_type":["post","posts"]}"#);
    assert_eq!(pair.cap("read"), "");
    let custom = register(
        r#"{"capabilities":{"edit_post":"change_one","create_posts":"start","edit_private_posts":"change_hidden"}}"#,
    );
    assert_eq!(custom.cap("edit_post"), "change_one");
    assert_eq!(custom.cap("create_posts"), "start");
    assert_eq!(custom.cap("edit_private_posts"), "change_hidden");
    assert_eq!(custom.cap("delete_private_posts"), "");
    let unset = register(r#"{"capabilities":{"edit_posts":"write","create_posts":null}}"#);
    assert_eq!(unset.cap("create_posts"), "write");
}

#[test]
fn a_type_takes_wordpress_s_defaults() {
    let plain = OwnType::registered("ext_gadget", &args("{}"), Vec::new());
    assert!(!plain.show_ui && !plain.viewable && !plain.hierarchical);
    assert!(!plain.own_menu);
    assert!(!plain.public && !plain.in_admin_bar);
    // The toolbar names a type without labels by its own name.
    let defaults = Labels {
        name_admin_bar: "ext_gadget".into(),
        ..Labels::defaults(false)
    };
    assert_eq!(plain.labels, defaults);
    assert_eq!(plain.supports, ["title", "editor"]);
    assert_eq!(plain.cap("edit_others_posts"), "edit_others_posts");
    assert!(plain.supports("title") && !plain.supports("author"));

    let public = OwnType::registered(
        "ext_doc",
        &args(r#"{"public":true,"hierarchical":true}"#),
        Vec::new(),
    );
    assert!(public.show_ui && public.viewable && public.hierarchical);
    assert!(public.own_menu);
    assert!(public.public && public.in_admin_bar);
    assert_eq!(public.labels.view_items, "View Pages");
    assert_eq!(public.labels.add_new_item, "Add Page");
    assert_eq!(public.labels.not_found_in_trash, "No pages found in Trash.");
}

#[test]
fn a_type_reads_its_own_arguments() {
    let shop = OwnType::registered(
        "ext_coupon",
        &args(
            r#"{"public":false,"show_ui":true,"show_in_menu":"ext_shop","publicly_queryable":true,
            "menu_position":56,"menu_icon":"dashicons-tickets","capability_type":["coupon","coupons"],
            "supports":{"0":"title","excerpt":["x"]},"label":"Coupons",
            "labels":{"singular_name":"Coupon","add_new_item":"Add coupon","edit_item":"Edit coupon"}}"#,
        ),
        Vec::new(),
    );
    assert!(!shop.own_menu);
    assert!(shop.viewable);
    assert_eq!(
        (shop.menu_position, shop.menu_icon.as_deref()),
        (Some(56), Some("dashicons-tickets"))
    );
    assert_eq!(shop.cap("edit_posts"), "edit_coupons");
    assert_eq!(shop.supports, ["title", "excerpt"]);
    assert!(shop.in_admin_bar && !shop.public);
    let labels = &shop.labels;
    assert_eq!(
        (labels.name.as_str(), labels.name_admin_bar.as_str()),
        ("Coupons", "Coupon")
    );
    assert_eq!(
        (labels.menu_name.as_str(), labels.all_items.as_str()),
        ("Coupons", "Coupons")
    );
    assert_eq!(
        (labels.add_new_item.as_str(), labels.edit_item.as_str()),
        ("Add coupon", "Edit coupon")
    );

    let single = OwnType::registered(
        "ext_x",
        &args(
            r#"{"show_ui":true,"show_in_menu":false,"capability_type":"book","supports":false,"menu_position":"9","menu_icon":7,"show_in_admin_bar":true,"labels":{"name_admin_bar":"Bar","view_items":"See"}}"#,
        ),
        Vec::new(),
    );
    assert!(!single.own_menu);
    assert!(single.in_admin_bar);
    assert_eq!(
        (&*single.labels.name_admin_bar, &*single.labels.view_items),
        ("Bar", "See")
    );
    assert_eq!(single.cap("publish_posts"), "publish_books");
    assert!(single.supports.is_empty());
    assert_eq!((single.menu_position, single.menu_icon), (None, None));
    let odd = OwnType::registered(
        "ext_y",
        &args(r#"{"show_ui":true,"show_in_menu":1,"capability_type":[]}"#),
        Vec::new(),
    );
    let listed = OwnType::registered(
        "ext_z",
        &args(r#"{"label":"Shelves","labels":{"name":""},"supports":[]}"#),
        Vec::new(),
    );
    assert_eq!(listed.labels.name, "Shelves");
    assert_eq!(listed.supports, ["title", "editor"]);
    let named = OwnType::registered(
        "ext_z",
        &args(r#"{"label":"Shelves","labels":{"name":"Racks"}}"#),
        Vec::new(),
    );
    assert_eq!(named.labels.name, "Racks");
    // Only `true` itself gives a menu; what is true shows in the toolbar.
    assert!(!odd.own_menu && odd.in_admin_bar);
    // PHP's list() gets two missing bases, never the capabilities of posts.
    assert_eq!(odd.cap("edit_post"), "edit_");
    assert_eq!(odd.cap("edit_posts"), "edit_");
}

#[test]
fn a_taxonomy_takes_wordpress_s_defaults() {
    let tags = OwnTaxonomy::registered("ext_tag", &args("{}"));
    assert!(tags.show_in_quick_edit && !tags.show_admin_column && !tags.hierarchical);
    assert_eq!(tags.query_var.as_deref(), Some("ext_tag"));
    assert_eq!(
        (tags.label.as_str(), tags.no_terms.as_str()),
        ("Tags", "No tags")
    );
    assert_eq!(tags.separate, "Separate tags with commas");
    assert_eq!(tags.assign_terms, "edit_posts");

    let cats = OwnTaxonomy::registered(
        "ext_cat",
        &args(
            r#"{"hierarchical":true,"public":false,"show_admin_column":true,"query_var":"Shop Cat",
            "labels":{"name":"Product categories","no_terms":"None"},"capabilities":{"assign_terms":"edit_products"}}"#,
        ),
    );
    assert!(cats.hierarchical && cats.show_admin_column && !cats.show_in_quick_edit);
    assert_eq!(cats.query_var.as_deref(), Some("shop-cat"));
    assert_eq!(
        (
            cats.label.as_str(),
            cats.no_terms.as_str(),
            cats.separate.as_str()
        ),
        ("Product categories", "None", "")
    );
    assert_eq!(cats.assign_terms, "edit_products");
    let hidden = OwnTaxonomy::registered(
        "ext_h",
        &args(
            r#"{"query_var":false,"hierarchical":true,"show_in_quick_edit":true,"show_ui":false}"#,
        ),
    );
    assert_eq!(hidden.query_var, None);
    assert_eq!(
        (hidden.label.as_str(), hidden.no_terms.as_str()),
        ("Categories", "No categories")
    );
    assert!(hidden.show_in_quick_edit);
}

#[test]
fn core_taxonomies_a_type_names_come_first() {
    let own = OwnTaxonomy::registered("ext_tag", &args(r#"{"show_admin_column":true}"#));
    let kind = OwnType::registered(
        "ext_item",
        &args(r#"{"taxonomies":["post_tag","category","post_tag","ext_tag","nothing"]}"#),
        vec![own.clone()],
    );
    let names: Vec<&str> = kind.taxonomies.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(names, ["post_tag", "category", "ext_tag"]);
    assert_eq!(kind.taxonomies[0].query_var.as_deref(), Some("tag"));
    assert!(kind.taxonomies[1].hierarchical && kind.taxonomies[1].show_admin_column);
    assert_eq!(kind.taxonomies[2], own);
    assert_eq!(OwnTaxonomy::core("nav_menu"), None);
    let plain = OwnType::registered("ext_item", &args("{}"), Vec::new());
    assert!(plain.taxonomies.is_empty());
}

#[test]
fn the_block_editor_needs_rest_items_and_editor_support() {
    let register = |json| OwnType::registered("ext_index", &args(json), Vec::new());
    let editor = register(r#"{"show_in_rest":true,"supports":["title","editor"]}"#);
    assert!(editor.block_editor());
    assert!(!register(r#"{"show_in_rest":true,"supports":["title"]}"#).block_editor());
    assert!(!register(r#"{"supports":["title","editor"]}"#).block_editor());
}

/// `meta_box_cb`: core's two boxes by name, the one its hierarchy gives where
/// none is named, the extension's own, and none for `false` or a hidden
/// taxonomy.
#[test]
fn a_taxonomy_s_box_is_core_s_its_own_or_none() {
    let shown = |json| OwnTaxonomy::registered("ext_kind", &args(json)).terms_box;
    for (json, expected) in [
        ("{}", Some(TermsBox::Tags)),
        (r#"{"hierarchical":true}"#, Some(TermsBox::Categories)),
        (
            r#"{"meta_box_cb":"post_categories_meta_box"}"#,
            Some(TermsBox::Categories),
        ),
        (
            r#"{"hierarchical":true,"meta_box_cb":"post_tags_meta_box"}"#,
            Some(TermsBox::Tags),
        ),
        (r#"{"meta_box_cb":false}"#, None),
        (
            r#"{"meta_box_cb":"ext_box"}"#,
            Some(TermsBox::Own("ext_box".into())),
        ),
        (r#"{"public":false}"#, None),
        (
            r#"{"show_ui":false,"meta_box_cb":"post_tags_meta_box"}"#,
            None,
        ),
    ] {
        assert_eq!(shown(json), expected, "{json}");
    }
}
