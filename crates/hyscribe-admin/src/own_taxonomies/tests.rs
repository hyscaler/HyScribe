// SPDX-License-Identifier: AGPL-3.0-or-later

use hyscribe_phpser::json_decode;

use super::{TaxLabels, TaxonomyScreen};

fn args(json: &str) -> hyscribe_phpser::Value {
    json_decode(json.as_bytes()).unwrap()
}

fn screen(name: &str, types: &[&str], json: &str) -> TaxonomyScreen {
    let types: Vec<String> = types.iter().map(|t| t.to_string()).collect();
    TaxonomyScreen::registered(name, &types, &args(json))
}

/// A taxonomy with no labels has a tag's or a category's defaults.
#[test]
fn labels_default_to_tags_and_categories() {
    let flat = screen("ext_flat", &["post"], "{}");
    assert_eq!(flat.labels.name, "Tags");
    assert_eq!(flat.labels.singular_name, "Tag");
    assert_eq!(flat.labels.menu_name, "Tags");
    assert_eq!(flat.labels.search_items, "Search Tags");
    assert_eq!(flat.labels.parent_item, "");
    assert_eq!(flat.labels.parent_field_description, "");
    assert_eq!(flat.labels.edit_item, "Edit Tag");
    assert_eq!(flat.labels.view_item, "View Tag");
    assert_eq!(flat.labels.update_item, "Update Tag");
    assert_eq!(flat.labels.add_new_item, "Add Tag");
    assert_eq!(flat.labels.not_found, "No tags found.");
    assert_eq!(flat.labels.items_list_navigation, "Tags list navigation");
    assert_eq!(flat.labels.items_list, "Tags list");
    assert_eq!(flat.labels.back_to_items, "&larr; Go to Tags");
    assert!(
        flat.labels
            .name_field_description
            .starts_with("The name is how")
    );
    assert!(flat.labels.slug_field_description.contains("URL-friendly"));
    assert!(flat.labels.desc_field_description.contains("not prominent"));
    let nested = screen("ext_nested", &["post"], r#"{"hierarchical":true}"#);
    assert_eq!(nested.labels.name, "Categories");
    assert_eq!(nested.labels.singular_name, "Category");
    assert_eq!(nested.labels.search_items, "Search Categories");
    assert_eq!(nested.labels.parent_item, "Parent Category");
    assert!(
        nested
            .labels
            .parent_field_description
            .starts_with("Assign a parent term")
    );
    assert_eq!(nested.labels.edit_item, "Edit Category");
    assert_eq!(nested.labels.view_item, "View Category");
    assert_eq!(nested.labels.update_item, "Update Category");
    assert_eq!(nested.labels.add_new_item, "Add Category");
    assert_eq!(nested.labels.not_found, "No categories found.");
    assert_eq!(
        nested.labels.items_list_navigation,
        "Categories list navigation"
    );
    assert_eq!(nested.labels.items_list, "Categories list");
    assert_eq!(nested.labels.back_to_items, "&larr; Go to Categories");
}

/// `label` stands for an empty `name`, a singular name for a missing one, and
/// the labels given win.
#[test]
fn labels_follow_what_the_extension_gave() {
    let label = screen("ext_a", &["post"], r#"{"label":"Brands"}"#);
    assert_eq!(label.labels.name, "Brands");
    assert_eq!(label.labels.singular_name, "Brands");
    assert_eq!(label.labels.menu_name, "Brands");
    let empty = screen(
        "ext_b",
        &["post"],
        r#"{"label":"Makes","labels":{"name":""}}"#,
    );
    assert_eq!(empty.labels.name, "Makes");
    let given = screen(
        "ext_c",
        &["post"],
        r#"{"labels":{"name":"Brands","singular_name":"Brand","menu_name":"Makers","search_items":"Find","parent_item":"Above","name_field_description":"N","slug_field_description":"S","parent_field_description":"P","desc_field_description":"D","edit_item":"E","view_item":"V","update_item":"U","add_new_item":"A","not_found":"None","items_list_navigation":"Nav","items_list":"List","back_to_items":"Back"},"hierarchical":true}"#,
    );
    let labels = &given.labels;
    let all = [
        &labels.name,
        &labels.singular_name,
        &labels.menu_name,
        &labels.search_items,
        &labels.parent_item,
        &labels.name_field_description,
        &labels.slug_field_description,
        &labels.parent_field_description,
        &labels.desc_field_description,
        &labels.edit_item,
        &labels.view_item,
        &labels.update_item,
        &labels.add_new_item,
        &labels.not_found,
        &labels.items_list_navigation,
        &labels.items_list,
        &labels.back_to_items,
    ];
    assert_eq!(
        all.map(String::as_str),
        [
            "Brands", "Brand", "Makers", "Find", "Above", "N", "S", "P", "D", "E", "V", "U", "A",
            "None", "Nav", "List", "Back"
        ]
    );
    // A singular name missing is the name, a menu name too.
    let named = TaxLabels::registered(
        false,
        args(r#"{"labels":{"name":"Marks"}}"#).as_array().unwrap(),
    );
    assert_eq!(
        (named.singular_name.as_str(), named.menu_name.as_str()),
        ("Marks", "Marks")
    );
}

/// Capabilities, `show_ui`, the menu and the query var as `WP_Taxonomy` sets them.
#[test]
fn flags_default_as_a_taxonomy_s_do() {
    let plain = screen("ext_plain", &["post"], "{}");
    assert_eq!(
        (
            plain.manage_terms.as_str(),
            plain.edit_terms.as_str(),
            plain.delete_terms.as_str(),
            plain.assign_terms.as_str()
        ),
        (
            "manage_categories",
            "manage_categories",
            "manage_categories",
            "edit_posts"
        )
    );
    assert!(plain.show_ui && plain.show_in_menu && plain.viewable && !plain.hierarchical);
    assert_eq!(plain.query_var.as_deref(), Some("ext_plain"));
    assert_eq!(plain.object_types, ["post"]);
    let own = screen(
        "ext_own",
        &["ext_item"],
        r#"{"capabilities":{"manage_terms":"a","edit_terms":"b","delete_terms":"c","assign_terms":"d"},"public":false,"show_ui":true,"query_var":"Brand Query"}"#,
    );
    assert_eq!(
        (
            own.manage_terms.as_str(),
            own.edit_terms.as_str(),
            own.delete_terms.as_str(),
            own.assign_terms.as_str()
        ),
        ("a", "b", "c", "d")
    );
    assert!(own.show_ui && own.show_in_menu && !own.viewable);
    assert_eq!(own.query_var.as_deref(), Some("brand-query"));
    let hidden = screen("ext_hidden", &["post"], r#"{"public":false}"#);
    assert!(!hidden.show_ui && !hidden.show_in_menu);
    let off = screen(
        "ext_off",
        &["post"],
        r#"{"query_var":false,"show_in_menu":false,"publicly_queryable":false}"#,
    );
    assert_eq!(off.query_var, None);
    assert!(off.show_ui && !off.show_in_menu && !off.viewable);
    let on = screen("ext_on", &["post"], r#"{"query_var":true}"#);
    assert_eq!(on.query_var.as_deref(), Some("ext_on"));
    // Arguments that are not an array are none.
    let none = TaxonomyScreen::registered("ext_none", &[], &hyscribe_phpser::Value::Null);
    assert!(none.show_ui && none.object_types.is_empty());
}

/// The item of a post type's menu, only for a taxonomy of it with a screen in the menu.
#[test]
fn the_menu_item_is_under_each_post_type_of_the_taxonomy() {
    let brand = screen(
        "ext_brand",
        &["ext_product", "post"],
        r#"{"labels":{"menu_name":"Brand <b>"},"capabilities":{"manage_terms":"edit_posts"}}"#,
    );
    assert_eq!(
        brand.menu_item("ext_product"),
        Some((
            "Brand &lt;b&gt;".into(),
            "edit_posts".into(),
            "edit-tags.php?taxonomy=ext_brand&amp;post_type=ext_product".into()
        ))
    );
    assert_eq!(
        brand.menu_item("post").unwrap().2,
        "edit-tags.php?taxonomy=ext_brand"
    );
    assert_eq!(brand.menu_item("page"), None);
    let quoted = screen("ext_'brand", &["a&b"], "{}");
    assert_eq!(
        quoted.menu_item("a&b").unwrap().2,
        "edit-tags.php?taxonomy=ext_%27brand&amp;post_type=a%26b"
    );
    let hidden = screen("ext_hidden", &["post"], r#"{"show_ui":false}"#);
    assert_eq!(hidden.menu_item("post"), None);
    let outside = screen("ext_outside", &["post"], r#"{"show_in_menu":false}"#);
    assert_eq!(outside.menu_item("post"), None);
}

/// Only an `update_count_callback` of the extension's own is kept: core's
/// own, an empty one and none leave the count to core.
#[test]
fn the_count_callback_is_kept_only_when_it_is_the_extension_s() {
    let counter = |json: &str| screen("ext_count", &["post"], json).counter;
    assert_eq!(
        counter(r#"{"update_count_callback":"ext_tally_count"}"#),
        Some("ext_tally_count".to_string())
    );
    assert_eq!(
        counter(r#"{"update_count_callback":"_update_post_term_count"}"#),
        None
    );
    assert_eq!(counter(r#"{"update_count_callback":""}"#), None);
    assert_eq!(counter("{}"), None);
}
