// SPDX-License-Identifier: AGPL-3.0-or-later

//! `_wp_expand_nav_menu_post_data()`: the Menus screen posts its form as
//! one JSON field, `nav-menu-data`, to get past `max_input_vars`, and PHP
//! spreads its fields back into `$_POST`. The field is untrusted, so the
//! work is bounded (fuzz target `nav_menu_data`).

use std::collections::HashMap;
use std::collections::hash_map::Entry;

use crate::json::json_decode;
use crate::value::{Key, Value, lookup};

/// The fields taken from `nav-menu-data`: a menu of some thousands of
/// items posts about a dozen fields each. Fields past it are dropped, as
/// PHP drops the pairs past `max_input_vars`.
pub const MAX_FIELDS: usize = 100_000;

/// The path of a field name is at most this long, as `parse_str()`'s: a
/// field with a deeper name is dropped.
pub const MAX_PATH: usize = 64;

/// A field of `nav-menu-data`: its name and its value.
type Field = (Vec<u8>, Value);

/// The fields of `$_POST['nav-menu-data']`, the first [`MAX_FIELDS`] of the
/// entries that have a name and a value.
fn fields(post: &[(Key, Value)]) -> Vec<Field> {
    let data = lookup(post, "nav-menu-data").and_then(Value::as_bytes);
    let data = data.and_then(json_decode).unwrap_or_default();
    let entries = data.as_array().unwrap_or_default();
    let named = entries.iter().filter_map(|(_, field)| {
        let (name, value) = (field.get_str("name")?, field.get_str("value")?);
        Some((name.to_php_string(), value.clone()))
    });
    named.take(MAX_FIELDS).collect()
}

/// `explode( '][', $keys )`.
fn split_keys(keys: &[u8]) -> Vec<&[u8]> {
    let mut parts = Vec::new();
    let mut from = 0;
    let mut at = 0;
    while at < keys.len() {
        if keys.get(at..at + 2) == Some(b"][") {
            parts.push(keys.get(from..at).unwrap_or_default());
            at += 2;
            from = at;
        } else {
            at += 1;
        }
    }
    parts.push(keys.get(from..).unwrap_or_default());
    parts
}

/// The array bits of a field name: what leads up to the first `[`, then the
/// keys between the first `[` and the last `]`.
fn path(name: &[u8]) -> Vec<&[u8]> {
    let mut halves = name.splitn(2, |byte| *byte == b'[');
    let first = halves.next().unwrap_or_default();
    let rest = halves.next().unwrap_or_default();
    let mut ends = rest.rsplitn(2, |byte| *byte == b']');
    ends.next();
    let keys = ends.next().unwrap_or_default();
    let mut bits = vec![first];
    if !keys.is_empty() {
        bits.extend(split_keys(keys));
    }
    bits
}

/// Whether the expansion sets `$_POST[ $first ]`: the form has it, or a
/// field's name leads with it.
pub fn nav_menu_data_sets(post: &[(Key, Value)], first: &str) -> bool {
    lookup(post, first).is_some()
        || fields(post)
            .iter()
            .any(|(name, _)| path(name).first() == Some(&first.as_bytes()))
}

/// A value of the form being built: a leaf, or an array indexed by its keys.
enum Node {
    Leaf(Value),
    Map(Map),
}

/// An array in the order its keys were set, found by key.
#[derive(Default)]
struct Map {
    order: Vec<Key>,
    nodes: HashMap<Key, Node>,
}

impl Map {
    fn of(entries: Vec<(Key, Value)>) -> Map {
        let mut map = Map::default();
        for (key, value) in entries {
            *map.node(key) = Node::Leaf(value);
        }
        map
    }

    /// The node at `key`, a null leaf when new.
    fn node(&mut self, key: Key) -> &mut Node {
        match self.nodes.entry(key) {
            Entry::Occupied(taken) => taken.into_mut(),
            Entry::Vacant(free) => {
                self.order.push(free.key().clone());
                free.insert(Node::Leaf(Value::Null))
            }
        }
    }

    /// The array at `key`: what is there that is not an array becomes one.
    fn descend(&mut self, key: Key) -> &mut Map {
        let node = self.node(key);
        if let Node::Leaf(Value::Array(entries)) = node {
            *node = Node::Map(Map::of(std::mem::take(entries)));
        } else if !matches!(node, Node::Map(_)) {
            *node = Node::Map(Map::default());
        }
        match node {
            Node::Map(map) => map,
            Node::Leaf(_) => unreachable!("the node was made a map"),
        }
    }

    fn into_value(mut self) -> Value {
        let mut entries = Vec::with_capacity(self.order.len());
        for key in self.order {
            let value = match self.nodes.remove(&key) {
                Some(Node::Leaf(value)) => value,
                Some(Node::Map(map)) => map.into_value(),
                None => continue,
            };
            entries.push((key, value));
        }
        Value::Array(entries)
    }
}

/// `$_POST` with the fields `nav-menu-data` holds set in it, each by its
/// name's path; a field that PHP's regular expression reads as a path longer
/// than [`MAX_PATH`] is left out.
pub fn wp_expand_nav_menu_post_data(post: &[(Key, Value)]) -> Vec<(Key, Value)> {
    let fields = fields(post);
    if fields.is_empty() {
        return post.to_vec();
    }
    let mut form = Map::of(post.to_vec());
    for (name, value) in fields {
        let bits = path(&name);
        let Some((last, parents)) = bits.split_last() else {
            continue;
        };
        if bits.len() > MAX_PATH {
            continue;
        }
        let mut at = &mut form;
        for bit in parents {
            at = at.descend(Key::from_php_string(bit.to_vec()));
        }
        *at.node(Key::from_php_string(last.to_vec())) = Node::Leaf(value);
    }
    match form.into_value() {
        Value::Array(entries) => entries,
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests;
