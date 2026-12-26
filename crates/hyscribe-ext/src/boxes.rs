// SPDX-License-Identifier: AGPL-3.0-or-later

//! The meta boxes of an editor (`$wp_meta_boxes`) as the extensions add and
//! remove them (SDK 0.10): `add_meta_box()`'s moves of a box by its ID, kept
//! as PHP keeps them, and `remove_meta_box()`'s marks.

use crate::extension::{BoxEvent, MetaBox};

/// The priorities `add_meta_box()` and `remove_meta_box()` walk.
const PRIORITIES: [&str; 4] = ["high", "core", "default", "low"];

/// One place of `$wp_meta_boxes[ $screen ][ $context ][ $priority ][ $id ]`:
/// the box, or none for the `false` `remove_meta_box()` leaves, which the
/// extension that removed it owns.
struct Slot {
    context: String,
    priority: String,
    id: String,
    entry: Option<(usize, MetaBox)>,
    owner: usize,
}

impl Slot {
    fn at(&self, bx: &MetaBox) -> bool {
        self.id == bx.id && self.context == bx.context && self.priority == bx.priority
    }
}

/// `add_meta_box()` of `bx` for the extension `ext`.
fn add(slots: &mut Vec<Slot>, ext: usize, bx: MetaBox) {
    let mut at = 0;
    while let Some(slot) = slots.get(at) {
        // Another extension's mark of its own removal is none of this box's.
        let foreign = slot.entry.is_none() && slot.owner != ext;
        if slot.id != bx.id || foreign {
            at += 1;
            continue;
        }
        if bx.priority == "core" {
            // A box removed stays removed, and one already added stays, moved
            // up from the default priority.
            if slot.entry.is_some() && slot.priority == "default" {
                let mut moved = slots.remove(at);
                "core".clone_into(&mut moved.priority);
                moved.entry = moved.entry.map(|(owner, held)| {
                    let priority = "core".to_string();
                    (owner, MetaBox { priority, ..held })
                });
                slots.push(moved);
            }
            return;
        }
        // An ID can be in only one priority and one context.
        if bx.priority != slot.priority || bx.context != slot.context {
            slots.remove(at);
        } else {
            at += 1;
        }
    }
    match slots.iter_mut().find(|slot| slot.at(&bx)) {
        Some(slot) => {
            slot.entry = Some((ext, bx));
            slot.owner = ext;
        }
        None => slots.push(Slot {
            context: bx.context.clone(),
            priority: bx.priority.clone(),
            id: bx.id.clone(),
            owner: ext,
            entry: Some((ext, bx)),
        }),
    }
}

/// `remove_meta_box()` of the box `id` in `context`, by the extension `ext`,
/// which takes down its own box only.
fn remove(slots: &mut Vec<Slot>, ext: usize, (id, context): (&str, &str)) {
    for priority in PRIORITIES {
        let held =
            |slot: &Slot| slot.id == id && slot.context == context && slot.priority == priority;
        match slots.iter_mut().find(|slot| held(slot)) {
            Some(slot) if slot.entry.as_ref().is_some_and(|(owner, _)| *owner != ext) => {}
            Some(slot) => {
                slot.entry = None;
                slot.owner = ext;
            }
            None => slots.push(Slot {
                context: context.into(),
                priority: priority.into(),
                id: id.into(),
                entry: None,
                owner: ext,
            }),
        }
    }
}

/// The boxes `events` leave on the screen of the post type `screen`, each
/// with its extension's place, in the order they stand in `$wp_meta_boxes`.
pub(crate) fn resolve(events: Vec<(usize, BoxEvent)>, screen: &str) -> Vec<(usize, MetaBox)> {
    let mut slots = Vec::new();
    for (ext, event) in events {
        match event {
            BoxEvent::Add(bx) if bx.screen == screen => add(&mut slots, ext, bx),
            BoxEvent::Remove {
                id,
                screen: on,
                context,
            } if on == screen => remove(&mut slots, ext, (&id, &context)),
            _ => {}
        }
    }
    slots.into_iter().filter_map(|slot| slot.entry).collect()
}

#[cfg(test)]
mod tests;
