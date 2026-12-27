// SPDX-License-Identifier: AGPL-3.0-or-later

//! The block variations the editors offer for the post types and taxonomies
//! an extension registers: a navigation link to each and the terms of each.

use hyscribe_phpser::{Key, Value};

use crate::menu::MenuUser;
use crate::own_taxonomies::TaxonomyScreen;
use crate::own_types::OwnType;
use crate::page::{object, text};

/// Blocks with the variations that follow the block's own.
pub type Variations = [(&'static str, Vec<Value>); 2];

/// The variations of the site's extensions, none where they register no
/// post type or taxonomy the editors show.
pub fn own_variations(site: &(impl MenuUser + ?Sized)) -> Option<Variations> {
    variations_of(&site.own_types(), &site.own_taxonomies())
}

/// [`own_variations`] of the types and taxonomies registered.
pub fn variations_of(types: &[OwnType], taxonomies: &[TaxonomyScreen]) -> Option<Variations> {
    let links = types.iter().filter(|own| own.in_nav_menus).map(post_type);
    let terms = taxonomies.iter().filter(|own| own.in_nav_menus);
    let links = links.chain(terms.map(taxonomy)).collect();
    let shown = taxonomies
        .iter()
        .filter(|own| own.viewable && own.show_in_rest);
    let variations = [
        ("core/navigation-link", links),
        ("core/post-terms", shown.map(post_terms).collect::<Vec<_>>()),
    ];
    let any = variations.iter().any(|(_, given)| !given.is_empty());
    any.then_some(variations)
}

/// The label an extension gave, unless it is empty or one of `core`'s, which
/// core gives every type.
fn named(label: Option<&String>, core: [&str; 2]) -> Option<String> {
    let label = label.filter(|label| !label.is_empty() && !core.contains(&label.as_str()));
    label.cloned()
}

/// `build_variation_for_navigation_link()`: without labels of its own it
/// names the type and its description is blank.
fn link(
    (name, kind): (&str, &str),
    singular: &str,
    (title, description): (Option<String>, Option<String>),
) -> Value {
    let title = title.unwrap_or_else(|| format!("{singular} link"));
    let attributes = object(vec![("type", text(name)), ("kind", text(kind))]);
    object(vec![
        ("name", text(name)),
        ("title", text(&title)),
        ("description", text(description.as_deref().unwrap_or(" "))),
        ("attributes", attributes),
    ])
}

fn post_type(own: &OwnType) -> Value {
    let labels = &own.labels;
    let title = named(labels.item_link.as_ref(), ["Post Link", "Page Link"]);
    let core = ["A link to a post.", "A link to a page."];
    let description = named(labels.item_link_description.as_ref(), core);
    let kind = (own.name.as_str(), "post-type");
    link(kind, &labels.singular_name, (title, description))
}

fn taxonomy(own: &TaxonomyScreen) -> Value {
    let labels = &own.labels;
    let title = named(labels.item_link.as_ref(), ["Tag Link", "Category Link"]);
    let core = ["A link to a tag.", "A link to a category."];
    let description = named(labels.item_link_description.as_ref(), core);
    let kind = (own.name.as_str(), "taxonomy");
    link(kind, &labels.singular_name, (title, description))
}

/// One of `block_core_post_terms_build_variations()`.
fn post_terms(own: &TaxonomyScreen) -> Value {
    let label = &own.labels.name;
    let list = |items: &[&str]| {
        let items = items.iter().zip(0..);
        Value::Array(items.map(|(item, i)| (Key::Int(i), text(item))).collect())
    };
    let description = format!("Display a list of assigned terms from the taxonomy: {label}");
    object(vec![
        ("name", text(&own.name)),
        ("title", text(label)),
        ("description", text(&description)),
        ("attributes", object(vec![("term", text(&own.name))])),
        ("isActive", list(&["term"])),
        ("scope", list(&["inserter", "transform"])),
    ])
}

#[cfg(test)]
mod tests {
    use hyscribe_phpser::json_decode;

    use super::*;

    /// A label the extension gives is kept; one core gives any type, and an
    /// empty one, is not.
    #[test]
    fn a_link_is_named_by_its_own_labels() {
        let labels = |json: &str| {
            let args = format!(r#"{{"labels":{json}}}"#);
            let args = json_decode(args.as_bytes()).unwrap();
            let own = OwnType::registered("ext_a", &args, Vec::new());
            let term = TaxonomyScreen::registered("ext_b", &[], &args);
            [post_type(&own), taxonomy(&term)].map(|link| {
                ["title", "description"].map(|key| {
                    String::from_utf8(link.get_str(key).unwrap().to_php_string()).unwrap()
                })
            })
        };
        let own = ["To it".to_string(), "There.".to_string()];
        assert_eq!(
            labels(r#"{"item_link":"To it","item_link_description":"There."}"#),
            [own.clone(), own]
        );
        assert_eq!(
            labels(r#"{"item_link":"","item_link_description":""}"#),
            [["Post link", " "], ["Tag link", " "]].map(|pair| pair.map(String::from))
        );
        for (link, description) in [
            ("Post Link", "A link to a post."),
            ("Page Link", "A link to a page."),
            ("Tag Link", "A link to a tag."),
            ("Category Link", "A link to a category."),
        ] {
            let json = format!(
                r#"{{"singular_name":"Thing","item_link":"{link}","item_link_description":"{description}"}}"#
            );
            let of_a_type = link.starts_with('P');
            let core = ["Thing link", " "].map(String::from);
            let kept = [link, description].map(String::from);
            let expected = if of_a_type {
                [core, kept]
            } else {
                [kept, core]
            };
            assert_eq!(labels(&json), expected, "{link}");
        }
    }
}
