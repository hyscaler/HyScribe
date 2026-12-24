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
    location: &'static str,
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
/// a box whose callback failed is left out, and so is its entry in the
/// script's list.
pub(crate) fn place(site: &dyn PostsSite, post: &Post) -> Vec<Placed> {
    let mut boxes = site.extension_boxes(post);
    if boxes.is_empty() {
        return Vec::new();
    }
    let order = user_array(site, &format!("meta-box-order_{}", post.post_type));
    for (context, ids) in order {
        let context = String::from_utf8_lossy(&context.to_php_string()).into_owned();
        for id in String::from_utf8_lossy(&ids.to_php_string()).split(',') {
            sort_into(&mut boxes, id, &context);
        }
    }
    let closed = listed(site, &format!("closedpostboxes_{}", post.post_type));
    let mut placed = Vec::new();
    for location in LOCATIONS {
        for priority in PRIORITIES {
            let here = |b: &&ExtBox| b.context == location && b.priority == priority;
            for ext in boxes.iter().filter(here) {
                let Some(inside) = site.extension_box(post, &ext.id) else {
                    continue;
                };
                placed.push(Placed {
                    location,
                    closed: closed.contains(&ext.id),
                    id: ext.id.clone(),
                    title: ext.title.clone(),
                    inside,
                });
            }
        }
    }
    placed
}

/// `add_meta_box( $id, null, null, $screen, $context, 'sorted' )`: the box
/// moves to the end of the `sorted` priority of `context`, as the user
/// left it; one that is there already loses its title, which PHP does not
/// print a box without.
fn sort_into(boxes: &mut Vec<ExtBox>, id: &str, context: &str) {
    let Some(at) = boxes.iter().position(|b| b.id == id) else {
        return;
    };
    if boxes[at].priority != "sorted" {
        let mut moved = boxes.remove(at);
        moved.context = context.into();
        moved.priority = "sorted".into();
        boxes.push(moved);
    } else if boxes[at].context == context {
        boxes.remove(at);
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
