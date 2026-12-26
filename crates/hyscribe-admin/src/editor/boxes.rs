// SPDX-License-Identifier: AGPL-3.0-or-later

//! The meta boxes of the block editor: `do_meta_boxes()` for the three
//! locations and the `setAvailableMetaBoxesPerLocation` script of
//! `the_block_editor_meta_boxes()`, over the boxes the extensions add.

use hyscribe_model::Post;
use hyscribe_phpser::{Key, Value};

use crate::dashboard::{listed, postbox, user_array};
use crate::page::{json, object, text};
use crate::posts::{ExtBox, PostsSite};

/// The locations the block editor prints, in order.
const LOCATIONS: [&str; 3] = ["side", "normal", "advanced"];

/// The priorities `do_meta_boxes()` walks, in order.
const PRIORITIES: [&str; 5] = ["high", "sorted", "core", "default", "low"];

/// A meta box as the editor prints it: where it stands and what it holds.
pub struct Placed {
    /// `side`, `normal` or `advanced`.
    location: String,
    /// Its id.
    id: String,
    /// Its title, markup.
    title: String,
    /// What its callback printed.
    inside: String,
    /// Whether the user closed it.
    closed: bool,
}

/// The extensions' boxes of `post`'s editor in the order the editor prints
/// them, those the user ordered moved to the `sorted` priority of their
/// choice as `do_meta_boxes()` does it, each with what its callback prints;
/// a box whose callback failed stays, with an empty body, as it is in the
/// script's list.
pub(crate) fn place(site: &dyn PostsSite, post: &Post) -> Vec<Placed> {
    let mut boxes = site.extension_boxes(post);
    if boxes.is_empty() {
        return Vec::new();
    }
    arrange(site, &post.post_type, &mut boxes);
    let closed = listed(site, &format!("closedpostboxes_{}", post.post_type));
    boxes
        .into_iter()
        .map(|ext| Placed {
            closed: closed.contains(&ext.id),
            inside: site.extension_box(post, &ext.id).unwrap_or_default(),
            location: ext.context,
            id: ext.id,
            title: ext.title,
        })
        .collect()
}

/// `do_meta_boxes()`'s order of `boxes` on the screen of `post_type`: by
/// location and priority, those the user ordered in the `sorted` priority of
/// their choice; a box in neither is not printed.
pub(crate) fn arrange(site: &dyn PostsSite, post_type: &str, boxes: &mut Vec<ExtBox>) {
    let order = user_array(site, &format!("meta-box-order_{post_type}"));
    for (context, ids) in order {
        let context = String::from_utf8_lossy(&context.to_php_string()).into_owned();
        for id in String::from_utf8_lossy(&ids.to_php_string()).split(',') {
            sort_into(boxes, id, &context);
        }
    }
    let place = |ext: &ExtBox| {
        let location = LOCATIONS.iter().position(|name| *name == ext.context)?;
        let priority = PRIORITIES.iter().position(|name| *name == ext.priority)?;
        Some((location, priority))
    };
    boxes.retain(|ext| place(ext).is_some());
    boxes.sort_by_key(place);
}

/// `add_meta_box( $id, null, null, $screen, $context, 'sorted' )`: the box
/// moves to the end of the `sorted` priority of `context`, as the user
/// left it; one that is there already loses its title, which PHP does not
/// print a box without.
fn sort_into(boxes: &mut Vec<ExtBox>, id: &str, context: &str) {
    let Some(at) = boxes.iter().position(|b| b.id == id) else {
        return;
    };
    let mut held = boxes.remove(at);
    if held.priority != "sorted" {
        held.context = context.into();
        held.priority = "sorted".into();
        boxes.push(held);
    } else if held.context != context {
        boxes.insert(at, held);
    }
}

/// What `do_meta_boxes()` prints inside the `{location}-sortables` of the
/// block editor.
pub(crate) fn sortables(placed: &[Placed], location: &str) -> String {
    placed
        .iter()
        .filter(|b| b.location == location)
        .map(|b| postbox(&b.id, &b.title, b.closed, false, &b.inside))
        .collect()
}

/// The inline script of `wp-edit-post` that lists the boxes of each
/// location.
pub(crate) fn available_script(placed: &[Placed]) -> String {
    let each = |location: &str| {
        let boxes = placed
            .iter()
            .filter(|b| b.location == location)
            .map(|b| object(vec![("id", text(&b.id)), ("title", text(&b.title))]))
            .collect::<Vec<Value>>();
        let numbered = boxes.into_iter().enumerate();
        Value::Array(numbered.map(|(i, v)| (Key::Int(i as i64), v)).collect())
    };
    let locations = LOCATIONS.iter().map(|name| (*name, each(name))).collect();
    format!(
        "window._wpLoadBlockEditor.then( function() {{\n\t\twp.data.dispatch( 'core/edit-post' ).setAvailableMetaBoxesPerLocation( {} );\n\t}} );",
        json(&object(locations))
    )
}

#[cfg(test)]
mod tests;
