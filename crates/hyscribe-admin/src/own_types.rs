// SPDX-License-Identifier: AGPL-3.0-or-later

//! The post types and taxonomies an extension registered, as the admin
//! reads them: `WP_Post_Type::set_props()`'s and `WP_Taxonomy::set_props()`'s
//! screens, menus, labels, supports and capabilities.

use hyscribe_auth::caps::TypeCaps;
use hyscribe_phpser::{Key, Value, lookup};

use crate::own_taxonomies::TaxLabels;
use crate::text;

/// `$args[ $key ]` when it is not `null`.
fn given<'a>(args: &'a [(Key, Value)], key: &str) -> Option<&'a Value> {
    lookup(args, key).filter(|value| **value != Value::Null)
}

fn truthy(args: &[(Key, Value)], key: &str, default: bool) -> bool {
    given(args, key).map_or(default, |value| !value.is_empty())
}

/// The labels the list and the menu print.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Labels {
    /// `name`.
    pub name: String,
    /// `menu_name`.
    pub menu_name: String,
    /// `all_items`.
    pub all_items: String,
    /// `singular_name`.
    pub singular_name: String,
    /// `name_admin_bar`: its item of the toolbar's New menu.
    pub name_admin_bar: String,
    /// `view_items`.
    pub view_items: String,
    /// `add_new_item`.
    pub add_new_item: String,
    /// `search_items`.
    pub search_items: String,
    /// `not_found`.
    pub not_found: String,
    /// `not_found_in_trash`.
    pub not_found_in_trash: String,
    /// `filter_items_list`.
    pub filter_items_list: String,
    /// `items_list_navigation`.
    pub items_list_navigation: String,
    /// `items_list`.
    pub items_list: String,
    /// `filter_by_date`.
    pub filter_by_date: String,
    /// `edit_item`.
    pub edit_item: String,
    /// `view_item`.
    pub view_item: String,
    /// `insert_into_item`.
    pub insert_into_item: String,
    /// `uploaded_to_this_item`.
    pub uploaded_to_this_item: String,
    /// `attributes`.
    pub attributes: String,
    /// `featured_image`.
    pub featured_image: String,
    /// `set_featured_image`.
    pub set_featured_image: String,
    /// `remove_featured_image`.
    pub remove_featured_image: String,
    /// `item_link`, where the extension gives one.
    pub item_link: Option<String>,
    /// `item_link_description`, where the extension gives one.
    pub item_link_description: Option<String>,
}

impl Labels {
    /// `get_post_type_labels()`'s defaults: a page's for a hierarchical
    /// type, else a post's.
    pub fn defaults(hierarchical: bool) -> Labels {
        let (one, many) = if hierarchical {
            ("Page", "Pages")
        } else {
            ("Post", "Posts")
        };
        let lower = many.to_ascii_lowercase();
        Labels {
            name: many.into(),
            menu_name: many.into(),
            all_items: format!("All {many}"),
            singular_name: one.into(),
            name_admin_bar: one.into(),
            view_items: format!("View {many}"),
            add_new_item: format!("Add {one}"),
            search_items: format!("Search {many}"),
            not_found: format!("No {lower} found."),
            not_found_in_trash: format!("No {lower} found in Trash."),
            filter_items_list: format!("Filter {lower} list"),
            items_list_navigation: format!("{many} list navigation"),
            items_list: format!("{many} list"),
            filter_by_date: "Filter by date".into(),
            edit_item: format!("Edit {one}"),
            view_item: format!("View {one}"),
            insert_into_item: format!("Insert into {}", one.to_ascii_lowercase()),
            uploaded_to_this_item: format!("Uploaded to this {}", one.to_ascii_lowercase()),
            attributes: format!("{one} Attributes"),
            featured_image: "Featured image".into(),
            set_featured_image: "Set featured image".into(),
            remove_featured_image: "Remove featured image".into(),
            item_link: None,
            item_link_description: None,
        }
    }

    /// `_get_custom_object_labels()` of `args` over the defaults.
    fn of(kind: &str, args: &[(Key, Value)], hierarchical: bool) -> Labels {
        let labels = given(args, "labels")
            .and_then(Value::as_array)
            .unwrap_or_default();
        let label = |key| given(labels, key).map(|value| text(&value.to_php_string()));
        let name = label("name")
            .filter(|name| !Value::String(name.clone().into_bytes()).is_empty())
            .or_else(|| given(args, "label").map(|value| text(&value.to_php_string())));
        let singular = label("singular_name").or_else(|| name.clone());
        let menu_name = label("menu_name").or_else(|| name.clone());
        let all_items = label("all_items").or_else(|| menu_name.clone());
        let defaults = Labels::defaults(hierarchical);
        Labels {
            name_admin_bar: label("name_admin_bar")
                .or_else(|| singular.clone())
                .unwrap_or_else(|| kind.into()),
            singular_name: singular.unwrap_or(defaults.singular_name),
            view_items: label("view_items").unwrap_or(defaults.view_items),
            menu_name: menu_name.unwrap_or(defaults.menu_name),
            all_items: all_items.unwrap_or(defaults.all_items),
            add_new_item: label("add_new_item").unwrap_or(defaults.add_new_item),
            search_items: label("search_items").unwrap_or(defaults.search_items),
            not_found: label("not_found").unwrap_or(defaults.not_found),
            not_found_in_trash: label("not_found_in_trash").unwrap_or(defaults.not_found_in_trash),
            filter_items_list: label("filter_items_list").unwrap_or(defaults.filter_items_list),
            items_list_navigation: label("items_list_navigation")
                .unwrap_or(defaults.items_list_navigation),
            items_list: label("items_list").unwrap_or(defaults.items_list),
            filter_by_date: label("filter_by_date").unwrap_or(defaults.filter_by_date),
            edit_item: label("edit_item").unwrap_or(defaults.edit_item),
            view_item: label("view_item").unwrap_or(defaults.view_item),
            insert_into_item: label("insert_into_item").unwrap_or(defaults.insert_into_item),
            uploaded_to_this_item: label("uploaded_to_this_item")
                .unwrap_or(defaults.uploaded_to_this_item),
            attributes: label("attributes").unwrap_or(defaults.attributes),
            featured_image: label("featured_image").unwrap_or(defaults.featured_image),
            set_featured_image: label("set_featured_image").unwrap_or(defaults.set_featured_image),
            remove_featured_image: label("remove_featured_image")
                .unwrap_or(defaults.remove_featured_image),
            item_link: label("item_link"),
            item_link_description: label("item_link_description"),
            name: name.unwrap_or(defaults.name),
        }
    }
}

/// The meta box of a taxonomy in the classic editor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TermsBox {
    /// `post_categories_meta_box()`: checkboxes.
    Categories,
    /// `post_tags_meta_box()`: names with commas between.
    Tags,
    /// The extension's own: the action its callback is on.
    Own(String),
}

/// A taxonomy of an extension's post type, as its list and Quick Edit show it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OwnTaxonomy {
    /// Its name.
    pub name: String,
    /// `hierarchical`.
    pub hierarchical: bool,
    /// `show_admin_column`: a column of its terms in the list.
    pub show_admin_column: bool,
    /// `show_in_quick_edit`.
    pub show_in_quick_edit: bool,
    /// `query_var`, as the admin sets it: none when `false`.
    pub query_var: Option<String>,
    /// `labels->name`.
    pub label: String,
    /// `labels->no_terms`.
    pub no_terms: String,
    /// `labels->separate_items_with_commas`.
    pub separate: String,
    /// `cap->assign_terms`.
    pub assign_terms: String,
    /// `cap->edit_terms`.
    pub edit_terms: String,
    /// `meta_box_cb`, with `show_ui`: none for a taxonomy without a box, or
    /// with a callback that is not one of core's two.
    pub terms_box: Option<TermsBox>,
    /// The labels its meta box prints.
    pub labels: TaxLabels,
}

impl OwnTaxonomy {
    /// The taxonomy core registers under `name`: categories and tags.
    pub fn core(name: &str) -> Option<OwnTaxonomy> {
        let hierarchical = match name {
            "category" => true,
            "post_tag" => false,
            _ => return None,
        };
        let (label, no_terms, separate, assign_terms, query_var) = if hierarchical {
            (
                "Categories",
                "No categories",
                "",
                "edit_posts",
                "category_name",
            )
        } else {
            (
                "Tags",
                "No tags",
                "Separate tags with commas",
                "assign_post_tags",
                "tag",
            )
        };
        Some(OwnTaxonomy {
            name: name.into(),
            hierarchical,
            show_admin_column: true,
            show_in_quick_edit: true,
            query_var: Some(query_var.into()),
            label: label.into(),
            no_terms: no_terms.into(),
            separate: separate.into(),
            assign_terms: assign_terms.into(),
            edit_terms: if hierarchical {
                "edit_categories".into()
            } else {
                "edit_post_tags".into()
            },
            terms_box: Some(default_box(hierarchical)),
            labels: TaxLabels::registered(hierarchical, &[]),
        })
    }

    /// `register_taxonomy( $name, $object_type, $args )` in the admin.
    pub fn registered(name: &str, args: &Value) -> OwnTaxonomy {
        let args = args.as_array().unwrap_or_default();
        let hierarchical = truthy(args, "hierarchical", false);
        let show_ui = truthy(args, "show_ui", truthy(args, "public", true));
        let labels = given(args, "labels")
            .and_then(Value::as_array)
            .unwrap_or_default();
        let label = |key| given(labels, key).map(|value| text(&value.to_php_string()));
        let (name_default, no_terms, separate) = if hierarchical {
            ("Categories", "No categories", "")
        } else {
            ("Tags", "No tags", "Separate tags with commas")
        };
        let caps = given(args, "capabilities")
            .and_then(Value::as_array)
            .unwrap_or_default();
        OwnTaxonomy {
            name: name.into(),
            hierarchical,
            show_admin_column: truthy(args, "show_admin_column", false),
            show_in_quick_edit: truthy(args, "show_in_quick_edit", show_ui),
            query_var: match given(args, "query_var") {
                Some(Value::Bool(false)) => None,
                None | Some(Value::Bool(true)) => Some(name.into()),
                Some(value) => Some(text(&hyscribe_render::formatting::sanitize_title(
                    &value.to_php_string(),
                ))),
            },
            label: label("name")
                .filter(|name| !name.is_empty())
                .unwrap_or_else(|| name_default.into()),
            no_terms: label("no_terms").unwrap_or_else(|| no_terms.into()),
            separate: label("separate_items_with_commas").unwrap_or_else(|| separate.into()),
            assign_terms: given(caps, "assign_terms")
                .map_or_else(|| "edit_posts".into(), |cap| text(&cap.to_php_string())),
            edit_terms: given(caps, "edit_terms").map_or_else(
                || "manage_categories".into(),
                |cap| text(&cap.to_php_string()),
            ),
            terms_box: match given(args, "meta_box_cb").map(Value::to_php_string) {
                _ if !show_ui => None,
                None => Some(default_box(hierarchical)),
                Some(name) if name == b"post_categories_meta_box" => Some(TermsBox::Categories),
                Some(name) if name == b"post_tags_meta_box" => Some(TermsBox::Tags),
                Some(name) => (!name.is_empty()).then(|| TermsBox::Own(text(&name))),
            },
            labels: TaxLabels::registered(hierarchical, args),
        }
    }
}

/// The meta box `register_taxonomy()` gives a taxonomy without a
/// `meta_box_cb`.
fn default_box(hierarchical: bool) -> TermsBox {
    if hierarchical {
        TermsBox::Categories
    } else {
        TermsBox::Tags
    }
}

/// A post type an extension registered, as the admin shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OwnType {
    /// Its name.
    pub name: String,
    /// `hierarchical`.
    pub hierarchical: bool,
    /// `public`.
    pub public: bool,
    /// `show_ui`: a list screen and editing screens.
    pub show_ui: bool,
    /// `show_in_menu` is `true`: a menu of its own, not one under another.
    pub own_menu: bool,
    /// `show_in_admin_bar`.
    pub in_admin_bar: bool,
    /// `menu_position`, when an integer.
    pub menu_position: Option<i64>,
    /// `menu_icon`, when a string.
    pub menu_icon: Option<String>,
    /// `publicly_queryable`: `is_post_type_viewable()`.
    pub viewable: bool,
    /// `show_in_rest`: the block editor's items on `wp/v2`.
    pub show_in_rest: bool,
    /// `show_in_nav_menus`.
    pub in_nav_menus: bool,
    /// `rest_get_route_for_post_type_items()`.
    pub items_route: String,
    /// `template`: the blocks a new post's editor starts with.
    pub template: Value,
    /// `template_lock`: what of them the editor keeps, `all`, `insert` or
    /// `contentOnly`.
    pub template_lock: Value,
    /// Its labels.
    pub labels: Labels,
    /// `supports`.
    pub supports: Vec<String>,
    /// The capabilities of this registration, by their WordPress keys.
    pub caps: TypeCaps,
    /// Its taxonomies, in the order registered.
    pub taxonomies: Vec<OwnTaxonomy>,
}

impl OwnType {
    /// `register_post_type( $name, $args )` in the admin, with
    /// `taxonomies`, those registered over it.
    pub fn registered(name: &str, args: &Value, taxonomies: Vec<OwnTaxonomy>) -> OwnType {
        let caps = TypeCaps::registered(args);
        let args = args.as_array().unwrap_or_default();
        // `taxonomies` names core's categories and tags, which come first.
        let mut named: Vec<OwnTaxonomy> = Vec::new();
        for (_, listed) in given(args, "taxonomies")
            .and_then(Value::as_array)
            .unwrap_or_default()
        {
            let listed = text(&listed.to_php_string());
            if named.iter().all(|taxonomy| taxonomy.name != listed) {
                named.extend(OwnTaxonomy::core(&listed));
            }
        }
        named.extend(taxonomies);
        let taxonomies = named;
        let public = truthy(args, "public", false);
        let hierarchical = truthy(args, "hierarchical", false);
        let show_ui = truthy(args, "show_ui", public);
        let in_menu = given(args, "show_in_menu").filter(|_| show_ui);
        let own_menu = in_menu.map_or(show_ui, |value| *value == Value::Bool(true));
        let shown_in_menu = in_menu.map_or(show_ui, |value| !value.is_empty());
        // `add_supports()`: title and editor unless told otherwise.
        let supports = match given(args, "supports") {
            Some(Value::Bool(false)) => Vec::new(),
            Some(Value::Array(features)) if !features.is_empty() => features
                .iter()
                .map(|(key, value)| match (key, value) {
                    (Key::String(feature), Value::Array(_)) => text(feature),
                    (_, value) => text(&value.to_php_string()),
                })
                .collect(),
            _ => vec!["title".into(), "editor".into()],
        };
        OwnType {
            name: name.into(),
            hierarchical,
            public,
            show_ui,
            in_admin_bar: truthy(args, "show_in_admin_bar", shown_in_menu),
            own_menu,
            menu_position: match given(args, "menu_position") {
                Some(Value::Int(position)) => Some(*position),
                _ => None,
            },
            menu_icon: match given(args, "menu_icon") {
                Some(Value::String(icon)) => Some(text(icon)),
                _ => None,
            },
            viewable: truthy(args, "publicly_queryable", public),
            show_in_rest: truthy(args, "show_in_rest", false),
            in_nav_menus: truthy(args, "show_in_nav_menus", public),
            items_route: {
                let given = |key, default: &str| {
                    let given = given(args, key).filter(|value| !value.is_empty());
                    given.map_or_else(|| default.into(), |value| text(&value.to_php_string()))
                };
                let namespace: String = given("rest_namespace", "wp/v2");
                format!("/{namespace}/{}", given("rest_base", name))
            },
            template: given(args, "template").cloned().unwrap_or_default(),
            template_lock: given(args, "template_lock").cloned().unwrap_or_default(),
            labels: Labels::of(name, args, hierarchical),
            supports,
            caps,
            taxonomies,
        }
    }

    /// The registered name of a capability by its WordPress key.
    pub fn cap(&self, cap: &str) -> String {
        self.caps.name(cap)
    }

    /// `post_type_supports( $name, $feature )`.
    pub fn supports(&self, feature: &str) -> bool {
        self.supports.iter().any(|given| given == feature)
    }

    /// `use_block_editor_for_post_type()` before the extensions' filter:
    /// the type supports the editor and has REST items.
    pub fn block_editor(&self) -> bool {
        self.show_in_rest && self.supports("editor")
    }
}

#[cfg(test)]
mod tests;
