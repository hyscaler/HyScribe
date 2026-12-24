// SPDX-License-Identifier: AGPL-3.0-or-later

//! `_wp_expand_nav_menu_post_data()`: the Menus screen posts its form as
//! one JSON field, `nav-menu-data`, to get past `max_input_vars`, and PHP
//! spreads its fields back into `$_POST`. The field is untrusted, so the
//! work is bounded (fuzz target `nav_menu_data`).

use std::collections::HashMap;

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
    let mut rest = keys;
    while let Some(at) = rest.windows(2).position(|pair| pair == b"][") {
        let (head, tail) = rest.split_at(at);
        parts.push(head);
        rest = tail.split_at(2).1;
    }
    parts.push(rest);
    parts
}

/// The array bits of a field name: what leads up to the first `[`, then the
/// keys between the first `[` and the last `]`; the last bit apart from the
/// ones before it, which are its parents.
fn split_path(name: &[u8]) -> (Vec<&[u8]>, &[u8]) {
    let mut halves = name.splitn(2, |byte| *byte == b'[');
    let first = halves.next().unwrap_or_default();
    let rest = halves.next().unwrap_or_default();
    let mut ends = rest.rsplitn(2, |byte| *byte == b']');
    ends.next();
    let keys = ends.next().unwrap_or_default();
    let (mut parents, mut last) = (Vec::new(), first);
    if !keys.is_empty() {
        for bit in split_keys(keys) {
            parents.push(last);
            last = bit;
        }
    }
    (parents, last)
}

/// All the bits of a field name's path, in order.
fn path(name: &[u8]) -> Vec<&[u8]> {
    let (mut bits, last) = split_path(name);
    bits.push(last);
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

/// A value of the form being built: a leaf, or an array of nodes indexed by
/// its keys when it has `map`.
#[derive(Default)]
struct Node {
    leaf: Value,
    map: Option<Map>,
}

impl Node {
    fn leaf(value: Value) -> Node {
        Node {
            leaf: value,
            map: None,
        }
    }

    fn into_value(self) -> Value {
        match self.map {
            Some(map) => Value::Array(map.into_entries()),
            None => self.leaf,
        }
    }
}

/// An array found by key, with the place each key was first set.
#[derive(Default)]
struct Map {
    nodes: HashMap<Key, (usize, Node)>,
}

impl Map {
    fn of(entries: Vec<(Key, Value)>) -> Map {
        let mut map = Map::default();
        for (key, value) in entries {
            *map.node(key) = Node::leaf(value);
        }
        map
    }

    /// The node at `key`, a null leaf when new.
    fn node(&mut self, key: Key) -> &mut Node {
        let next = self.nodes.len();
        &mut self.nodes.entry(key).or_insert((next, Node::default())).1
    }

    /// The array at `key`: what is there that is not an array becomes one.
    fn descend(&mut self, key: Key) -> &mut Map {
        let node = self.node(key);
        node.map
            .get_or_insert_with(|| match std::mem::take(&mut node.leaf) {
                Value::Array(entries) => Map::of(entries),
                _ => Map::default(),
            })
    }

    /// The entries in the order their keys were set.
    fn into_entries(self) -> Vec<(Key, Value)> {
        let mut nodes: Vec<_> = self.nodes.into_iter().collect();
        nodes.sort_by_key(|(_, (at, _))| *at);
        let value = |(key, (_, node)): (Key, (usize, Node))| (key, node.into_value());
        nodes.into_iter().map(value).collect()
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
        let (parents, last) = split_path(&name);
        if parents.len() >= MAX_PATH {
            continue;
        }
        let mut at = &mut form;
        for bit in parents {
            at = at.descend(Key::from_php_string(bit.to_vec()));
        }
        *at.node(Key::from_php_string(last.to_vec())) = Node::leaf(value);
    }
    form.into_entries()
}

#[cfg(test)]
mod tests;
