// SPDX-License-Identifier: AGPL-3.0-or-later

//! The taxonomies an extension registered, as the term screens read them:
//! `WP_Taxonomy::set_props()` and `get_taxonomy_labels()`, with the
//! capabilities and the menu they give a screen.

use hyscribe_auth::caps::OwnCaps;
use hyscribe_phpser::{Key, Value, is_empty_string, lookup, urlencode};

use crate::text;

/// `$args[ $key ]` when it is not `null`.
fn given<'a>(args: &'a [(Key, Value)], key: &str) -> Option<&'a Value> {
    lookup(args, key).filter(|value| **value != Value::Null)
}

fn truthy(args: &[(Key, Value)], key: &str, default: bool) -> bool {
    given(args, key).map_or(default, |value| !value.is_empty())
}

/// The labels the term screens print, `WP_Taxonomy::get_default_labels()`
/// over what `register_taxonomy()` gave.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaxLabels {
    /// `name`.
    pub name: String,
    /// `singular_name`.
    pub singular_name: String,
    /// `menu_name`.
    pub menu_name: String,
    /// `search_items`.
    pub search_items: String,
    /// `parent_item`.
    pub parent_item: String,
    /// `parent_item_colon`.
    pub parent_item_colon: String,
    /// `all_items`.
    pub all_items: String,
    /// `most_used`.
    pub most_used: String,
    /// `new_item_name`.
    pub new_item_name: String,
    /// `add_or_remove_items`.
    pub add_or_remove_items: String,
    /// `choose_from_most_used`.
    pub choose_from_most_used: String,
    /// `name_field_description`.
    pub name_field_description: String,
    /// `slug_field_description`.
    pub slug_field_description: String,
    /// `parent_field_description`.
    pub parent_field_description: String,
    /// `desc_field_description`.
    pub desc_field_description: String,
    /// `edit_item`.
    pub edit_item: String,
    /// `view_item`.
    pub view_item: String,
    /// `update_item`.
    pub update_item: String,
    /// `add_new_item`.
    pub add_new_item: String,
    /// `not_found`.
    pub not_found: String,
    /// `items_list_navigation`.
    pub items_list_navigation: String,
    /// `items_list`.
    pub items_list: String,
    /// `back_to_items`.
    pub back_to_items: String,
    /// `item_link`, where the extension gives one.
    pub item_link: Option<String>,
    /// `item_link_description`, where the extension gives one.
    pub item_link_description: Option<String>,
}

const NAME_FIELD: &str = "The name is how it appears on your site.";
const SLUG_FIELD: &str = "The &#8220;slug&#8221; is the URL-friendly version of the name. It is usually all lowercase and contains only letters, numbers, and hyphens.";
const PARENT_FIELD: &str = "Assign a parent term to create a hierarchy. The term Jazz, for example, would be the parent of Bebop and Big Band.";
const DESC_FIELD: &str =
    "The description is not prominent by default; however, some themes may show it.";

impl TaxLabels {
    /// `get_taxonomy_labels()` of a taxonomy given `args`: the labels it
    /// names, else the defaults of a flat or a hierarchical taxonomy.
    pub fn registered(hierarchical: bool, args: &[(Key, Value)]) -> TaxLabels {
        let labels = given(args, "labels")
            .and_then(Value::as_array)
            .unwrap_or_default();
        let label = |key: &str| given(labels, key).map(|value| text(&value.to_php_string()));
        let (name, singular) = if hierarchical {
            ("Categories", "Category")
        } else {
            ("Tags", "Tag")
        };
        let both =
            |flat: &str, nested: &str| (if hierarchical { nested } else { flat }).to_string();
        // `_get_custom_object_labels()`: `label` stands for an empty name.
        let custom_name = label("name")
            .filter(|name| !is_empty_string(name.as_bytes()))
            .or_else(|| given(args, "label").map(|value| text(&value.to_php_string())));
        let custom_singular = label("singular_name").or_else(|| custom_name.clone());
        let pick = |key: &str, fallback: String| label(key).unwrap_or(fallback);
        let custom_menu = label("menu_name").or_else(|| custom_name.clone());
        TaxLabels {
            all_items: label("all_items")
                .or_else(|| custom_menu.clone())
                .unwrap_or_else(|| format!("All {name}")),
            menu_name: custom_menu.unwrap_or_else(|| name.into()),
            name: custom_name.unwrap_or_else(|| name.into()),
            singular_name: custom_singular.unwrap_or_else(|| singular.into()),
            search_items: pick("search_items", both("Search Tags", "Search Categories")),
            parent_item: pick("parent_item", both("", "Parent Category")),
            parent_item_colon: pick("parent_item_colon", both("", "Parent Category:")),
            most_used: pick("most_used", "Most Used".into()),
            new_item_name: pick("new_item_name", format!("New {singular} Name")),
            add_or_remove_items: pick("add_or_remove_items", both("Add or remove tags", "")),
            choose_from_most_used: pick(
                "choose_from_most_used",
                both("Choose from the most used tags", ""),
            ),
            name_field_description: pick("name_field_description", NAME_FIELD.into()),
            slug_field_description: pick("slug_field_description", SLUG_FIELD.into()),
            parent_field_description: pick("parent_field_description", both("", PARENT_FIELD)),
            desc_field_description: pick("desc_field_description", DESC_FIELD.into()),
            edit_item: pick("edit_item", both("Edit Tag", "Edit Category")),
            view_item: pick("view_item", both("View Tag", "View Category")),
            update_item: pick("update_item", both("Update Tag", "Update Category")),
            add_new_item: pick("add_new_item", both("Add Tag", "Add Category")),
            not_found: pick("not_found", both("No tags found.", "No categories found.")),
            items_list_navigation: pick(
                "items_list_navigation",
                both("Tags list navigation", "Categories list navigation"),
            ),
            items_list: pick("items_list", both("Tags list", "Categories list")),
            item_link: label("item_link"),
            item_link_description: label("item_link_description"),
            back_to_items: pick(
                "back_to_items",
                both("&larr; Go to Tags", "&larr; Go to Categories"),
            ),
        }
    }
}

/// A taxonomy an extension registered, as its term screens show it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaxonomyScreen {
    /// Its name.
    pub name: String,
    /// `$object_type`: the post types it is registered for.
    pub object_types: Vec<String>,
    /// `hierarchical`.
    pub hierarchical: bool,
    /// `show_ui`: a screen to manage its terms.
    pub show_ui: bool,
    /// `show_in_menu`: an item under the menu of each post type.
    pub show_in_menu: bool,
    /// `show_in_quick_edit`: a box in Quick Edit, and its terms saved there.
    pub quick_edit: bool,
    /// `publicly_queryable`: `is_taxonomy_viewable()`.
    pub viewable: bool,
    /// `show_in_nav_menus`.
    pub in_nav_menus: bool,
    /// `show_in_rest`.
    pub show_in_rest: bool,
    /// `query_var` as the admin sets it: none when `false`.
    pub query_var: Option<String>,
    /// `cap->manage_terms`.
    pub manage_terms: String,
    /// `cap->edit_terms`.
    pub edit_terms: String,
    /// `cap->delete_terms`.
    pub delete_terms: String,
    /// `cap->assign_terms`.
    pub assign_terms: String,
    /// `default_term` is set: `default_term_<name>` holds a term deleting
    /// others hands to the objects left without one.
    pub default_term: bool,
    /// Its `update_count_callback` where it is not `_update_post_term_count`:
    /// the name of a callback of the extension's own.
    pub counter: Option<String>,
    /// Its labels.
    pub labels: TaxLabels,
}

impl TaxonomyScreen {
    /// `register_taxonomy( $name, $object_types, $args )` in the admin.
    pub fn registered(name: &str, object_types: &[String], args: &Value) -> TaxonomyScreen {
        let caps = OwnCaps::registered(args);
        let args = args.as_array().unwrap_or_default();
        let hierarchical = truthy(args, "hierarchical", false);
        let public = truthy(args, "public", true);
        let show_ui = truthy(args, "show_ui", public);
        TaxonomyScreen {
            name: name.into(),
            object_types: object_types.to_vec(),
            hierarchical,
            show_ui,
            show_in_menu: truthy(args, "show_in_menu", show_ui),
            quick_edit: truthy(args, "show_in_quick_edit", show_ui),
            viewable: truthy(args, "publicly_queryable", public),
            in_nav_menus: truthy(args, "show_in_nav_menus", public),
            show_in_rest: truthy(args, "show_in_rest", false),
            query_var: match given(args, "query_var") {
                Some(Value::Bool(false)) => None,
                None | Some(Value::Bool(true)) => Some(name.into()),
                Some(value) => Some(text(&hyscribe_render::formatting::sanitize_title(
                    &value.to_php_string(),
                ))),
            },
            manage_terms: caps.manage_terms,
            edit_terms: caps.edit_terms,
            delete_terms: caps.delete_terms,
            assign_terms: caps.assign_terms,
            default_term: truthy(args, "default_term", false),
            counter: given(args, "update_count_callback")
                .filter(|callback| !callback.is_empty())
                .map(|callback| text(&callback.to_php_string()))
                .filter(|callback| callback != "_update_post_term_count"),
            labels: TaxLabels::registered(hierarchical, args),
        }
    }

    /// Its item of the menu of `post_type`: the title, the capability and
    /// the screen's file, if it has one there.
    pub fn menu_item(&self, post_type: &str) -> Option<(String, String, String)> {
        if !self.show_ui || !self.show_in_menu || !self.object_types.iter().any(|t| t == post_type)
        {
            return None;
        }
        let name = text(&urlencode(self.name.as_bytes()));
        let file = if post_type == "post" {
            format!("edit-tags.php?taxonomy={name}")
        } else {
            let post_type = text(&urlencode(post_type.as_bytes()));
            format!("edit-tags.php?taxonomy={name}&amp;post_type={post_type}")
        };
        Some((
            hyscribe_kses::esc_attr(self.labels.menu_name.as_bytes()),
            self.manage_terms.clone(),
            file,
        ))
    }
}

#[cfg(test)]
mod tests;
