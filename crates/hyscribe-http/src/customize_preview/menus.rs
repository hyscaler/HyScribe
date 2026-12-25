// SPDX-License-Identifier: AGPL-3.0-or-later

//! The menus and items a preview changes: `preview()` of
//! `WP_Customize_Nav_Menu_Setting` and `WP_Customize_Nav_Menu_Item_Setting`.

use hyscribe_model::{Post, Term};
use hyscribe_phpser::{Key, Value, encode};
use hyscribe_render::formatting::sanitize_title;
use hyscribe_render::site::PreviewedItem;

use crate::customize::chain::{Lookup, Setting, Site};
use crate::customize::menus::{Menus, field};
use crate::customize::settings::Sanitized;

/// The changes, in the order the request carries them.
#[derive(Debug, Default)]
pub(crate) struct Previewed {
    /// Each menu by its ID, none where it is deleted. A new menu's ID is its
    /// placeholder's, below zero, as unsigned.
    menus: Vec<(u64, Option<Term>)>,
    pub(crate) items: Vec<PreviewedItem>,
    /// What the frame is shown of each setting.
    pub(super) shown: Vec<(String, Value)>,
    pub(super) validities: Vec<(String, Vec<String>)>,
}

impl Previewed {
    /// The menu and item settings among `values`, each validated and
    /// sanitized. Their one capability is what `begin()` asks of `user`.
    pub(super) fn new(chain: &Site, values: &[(String, Value)], user: u64) -> Previewed {
        let mut previewed = Previewed::default();
        for (id, given) in values {
            let Lookup::Known(setting) = chain.find(id) else {
                continue;
            };
            // A location is a theme mod, laid with the others.
            let named = match &setting {
                Setting::Menus(named) if *named != Menus::Location => *named,
                _ => continue,
            };
            let problems = setting.problems(chain, id, given);
            let messages = problems.iter().map(|(_, message)| message.clone());
            previewed.validities.push((id.clone(), messages.collect()));
            let clean = problems.is_empty();
            let clean = clean.then(|| setting.sanitize(chain, id, given));
            let Some(Sanitized::Value(value)) = clean else {
                continue;
            };
            if let Menus::Menu(id) = named {
                previewed.menus.push((id.cast_unsigned(), menu(id, &value)));
            }
            if let Menus::Item(id) = named {
                previewed.items.push(item((id, user), &value));
            }
            previewed.shown.push((id.clone(), value));
        }
        previewed
    }

    /// The menu `id` as previewed, none where it is not.
    pub(crate) fn menu(&self, id: u64) -> Option<Option<&Term>> {
        let mut menus = self.menus.iter();
        let found = menus.find(|(known, _)| *known == id);
        found.map(|(_, menu)| menu.as_ref())
    }

    /// `filter_wp_get_nav_menus()` over the menus `terms`.
    pub(crate) fn over(&self, mut terms: Vec<Term>) -> Vec<Term> {
        terms.retain(|term| self.menu(term.id).is_none());
        terms.extend(self.menus.iter().filter_map(|(_, menu)| menu.clone()));
        terms
    }
}

/// `$menu_obj` of the value, none where the menu is deleted.
fn menu(id: i64, value: &Value) -> Option<Term> {
    value.as_array()?;
    let name = field(value, "name").to_php_string();
    Some(Term {
        id: id.cast_unsigned(),
        slug: sanitize_title(&name),
        name,
        description: field(value, "description").to_php_string(),
        parent: field(value, "parent").to_int().cast_unsigned(),
        count: 0,
    })
}

/// `value_as_wp_post_nav_menu_item()`, as the post and meta it stands for.
fn item((id, user): (i64, u64), value: &Value) -> PreviewedItem {
    let text = |name: &str| field(value, name).to_php_string();
    let deleted = value.as_array().is_none() || field(value, "_invalid") == Value::Bool(true);
    let menu = field(value, "nav_menu_term_id").to_int();
    let classes = text("classes");
    let classes = classes.split(|&byte| byte == b' ');
    let classes = classes.map(|class| Value::String(class.to_vec()));
    let classes = Value::Array((0..).map(Key::Int).zip(classes).collect());
    PreviewedItem {
        menu: (!deleted && menu != 0).then(|| menu.cast_unsigned()),
        post: Post {
            id: id.cast_unsigned(),
            author: user,
            title: text("title"),
            excerpt: text("attr_title"),
            content: text("description"),
            status: String::from_utf8_lossy(&text("status")).into_owned(),
            menu_order: field(value, "position").to_int(),
            post_type: "nav_menu_item".into(),
            ..Post::default()
        },
        meta: vec![
            ("_menu_item_type", text("type")),
            ("_menu_item_object", text("object")),
            ("_menu_item_object_id", text("object_id")),
            ("_menu_item_menu_item_parent", text("menu_item_parent")),
            ("_menu_item_target", text("target")),
            ("_menu_item_classes", encode(&classes)),
            ("_menu_item_xfn", text("xfn")),
            ("_menu_item_url", text("url")),
        ],
    }
}
