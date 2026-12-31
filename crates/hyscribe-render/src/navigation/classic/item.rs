// SPDX-License-Identifier: AGPL-3.0-or-later

//! `wp_setup_nav_menu_item()` of a `nav_menu_item` post, as the front end
//! runs it (without the post states only the admin loads): what the item
//! links to and how it is titled. An item whose object is gone is invalid,
//! which `wp_get_nav_menu_items()` leaves out.

use std::sync::OnceLock;

use hyscribe_model::Post;
use hyscribe_phpser::{Key, Maybe, Value, json_decode, maybe_unserialize};

use hyscribe_kses::strip_tags;

use crate::excerpt::wp_trim_words;
use crate::formatting::{CORE_SHORTCODE_TAGS, wptexturize};
use crate::permalinks::{permalink, term_link};
use crate::post::title_filters;
use crate::site::{NavMenuItem, Site};

/// Every registered post type by name: its fields when shown in REST,
/// else `false`; and the same for taxonomies. Both are exported by
/// `reference/wordpress/export.sh`.
const POST_TYPES: &[u8] =
    include_bytes!("../../../../../wordpress/wp-includes/rest-post-types.json");
const TAXONOMIES: &[u8] =
    include_bytes!("../../../../../wordpress/wp-includes/rest-taxonomies.json");

/// The registry entry of `name` in the JSON `data`, decoded once into `cell`.
fn registered<'a>(cell: &'a OnceLock<Value>, data: &[u8], name: &str) -> Option<&'a Value> {
    let all = cell.get_or_init(|| json_decode(data).unwrap_or(Value::Null));
    let entries: &[(Key, Value)] = all.as_array().unwrap_or_default();
    let found = entries
        .iter()
        .find(|(key, _)| key.to_php_string() == name.as_bytes());
    found.map(|(_, fields)| fields)
}

/// The registry entry of a core post type.
fn post_types(name: &str) -> Option<&'static Value> {
    static TYPES: OnceLock<Value> = OnceLock::new();
    registered(&TYPES, POST_TYPES, name)
}

/// The registry entry of a core taxonomy.
fn taxonomies(name: &str) -> Option<&'static Value> {
    static REGISTRY: OnceLock<Value> = OnceLock::new();
    registered(&REGISTRY, TAXONOMIES, name)
}

fn label_of(entry: &Value, label: &str) -> Option<Vec<u8>> {
    let label = entry.get_path(&["labels", label]);
    label.map(Value::to_php_string)
}

/// `get_post_type_object( $name )->labels->{$label}` of a core post type:
/// `None` when it is not registered, `Some( None )` when REST, which exports
/// the labels, does not show it.
pub fn post_type_label(name: &str, label: &str) -> Option<Option<Vec<u8>>> {
    post_types(name).map(|entry| label_of(entry, label))
}

/// `get_taxonomy( $name )->labels->{$label}` of a core taxonomy, as
/// [`post_type_label`].
pub fn taxonomy_label(name: &str, label: &str) -> Option<Option<Vec<u8>>> {
    taxonomies(name).map(|entry| label_of(entry, label))
}

/// Why an item is left out.
pub(super) enum Skip {
    /// `wp_get_nav_menu_items()` drops it on the front end.
    Invalid,
    /// It is of a kind not ported.
    NotPorted,
}

/// What an item links to: the title of its object, its URL (`None` for the
/// `false` of an archive without one) and its `type_label`.
type Target = (Vec<u8>, Option<Vec<u8>>, Vec<u8>);

/// `wp_setup_nav_menu_item()` of `post` with its `meta`.
pub(super) fn setup(
    site: &dyn Site,
    post: &Post,
    meta: &dyn Fn(&str) -> Vec<u8>,
) -> Result<NavMenuItem, Skip> {
    let kind = meta("_menu_item_type");
    let object = meta("_menu_item_object");
    let object_id = meta("_menu_item_object_id");
    let name = String::from_utf8_lossy(&object).into_owned();
    let id = Value::String(object_id.clone()).to_int();
    let own = post.title.clone();
    let linked = match &kind[..] {
        b"post_type" => post_type(site, &name, id),
        b"post_type_archive" => archive(site, &name),
        b"taxonomy" => taxonomy(site, &name, id),
        _ => Ok((
            Vec::new(),
            Some(meta("_menu_item_url")),
            b"Custom Link".to_vec(),
        )),
    };
    let (original, url, type_label) = linked?;
    // A custom link has no object to take a title from.
    let title = if own.is_empty() { original } else { own };
    let hooks = site.hooks();
    let description = wp_trim_words(&post.content, 200, b"&hellip;");
    Ok(NavMenuItem {
        id: post.id,
        db_id: post.id,
        menu_item_parent: meta("_menu_item_menu_item_parent"),
        kind,
        object,
        object_id,
        post_parent: post.parent,
        title,
        url,
        target: meta("_menu_item_target"),
        attr_title: hooks.nav_menu_attr_title(title_format(&post.excerpt)),
        description: hooks.nav_menu_description(title_format(&description)),
        classes: stored_classes(meta("_menu_item_classes")),
        xfn: meta("_menu_item_xfn"),
        type_label,
        post: post.clone(),
        ..NavMenuItem::default()
    })
}

/// Core's `wptexturize` and `strip_tags` on `nav_menu_attr_title` and
/// `nav_menu_description`, before extensions' callbacks.
fn title_format(text: &[u8]) -> Vec<u8> {
    strip_tags(&wptexturize(text, &CORE_SHORTCODE_TAGS))
}

/// `#%d (no title)` for an object without a title.
fn titled(title: Vec<u8>, id: i64) -> Vec<u8> {
    if title.is_empty() {
        return format!("#{id} (no title)").into_bytes();
    }
    title
}

/// An item of a post: invalid when its type is not registered, or its post
/// is gone or trashed.
fn post_type(site: &dyn Site, name: &str, id: i64) -> Result<Target, Skip> {
    let label = post_type_label(name, "singular_name").ok_or(Skip::Invalid)?;
    let label = label.ok_or(Skip::NotPorted)?;
    let found = u64::try_from(id).ok().and_then(|id| site.post(id));
    let found = found.filter(|post| post.status != "trash");
    let found = found.ok_or(Skip::Invalid)?;
    let title = titled(title_filters(&found.title, found.id.cast_signed()), id);
    Ok((title, Some(permalink(site, &found)), label))
}

/// `get_post_type_archive_link( $name )`: the posts page or the home page
/// for `post`, else the archive an extension's type has, none without one
/// (`false`).
pub fn post_type_archive_url(site: &dyn Site, name: &str) -> Option<Vec<u8>> {
    if name != "post" {
        return crate::permalinks::post_type_archive_link(site, name);
    }
    let option = |name: &str| Value::String(site.option(name).unwrap_or_default());
    let page_for_posts = option("page_for_posts");
    if option("show_on_front").to_php_string() == b"page" && !page_for_posts.is_empty() {
        // `get_permalink()` of a page that is gone is `false`.
        let posts = u64::try_from(page_for_posts.to_int()).ok();
        return posts
            .and_then(|id| site.post(id))
            .map(|page| permalink(site, &page));
    }
    Some(site.home_url())
}

/// An item of a post type's archive.
fn archive(site: &dyn Site, name: &str) -> Result<Target, Skip> {
    let label = post_type_label(name, "archives").ok_or(Skip::Invalid)?;
    let label = label.ok_or(Skip::NotPorted)?;
    let type_label = b"Post Type Archive".to_vec();
    Ok((label, post_type_archive_url(site, name), type_label))
}

/// An item of a term: invalid when its taxonomy is not registered or its
/// term is gone; only the taxonomies visitors query have links ported.
fn taxonomy(site: &dyn Site, name: &str, id: i64) -> Result<Target, Skip> {
    let label = taxonomy_label(name, "singular_name").ok_or(Skip::Invalid)?;
    let label = match name {
        "category" | "post_tag" => label.unwrap_or_default(),
        // Not shown in REST, so not in the registry's labels.
        "post_format" => b"Format".to_vec(),
        _ => return Err(Skip::NotPorted),
    };
    let term = u64::try_from(id).ok().and_then(|id| site.term(id, name));
    let term = term.ok_or(Skip::Invalid)?;
    let link = term_link(site, name, &term);
    Ok((titled(term.name, id), Some(link), label))
}

/// `(array) get_post_meta( $id, '_menu_item_classes', true )`.
fn stored_classes(stored: Vec<u8>) -> Vec<Vec<u8>> {
    match maybe_unserialize(&stored) {
        Maybe::Value(Value::Array(items)) => items
            .iter()
            .map(|(_, value)| value.to_php_string())
            .collect(),
        Maybe::Value(value) => vec![value.to_php_string()],
        Maybe::Plain(_) | Maybe::Invalid(_) => vec![stored],
    }
}
