// SPDX-License-Identifier: AGPL-3.0-or-later

//! The fields a response gives: `_fields` as `rest_filter_response_fields()`
//! and `get_fields_for_response()` read it, and the context's as
//! `rest_filter_response_by_context()` keeps them.

use hyscribe_phpser::{Key, Value, is_empty_string};

use crate::request::Params;
use crate::response::Response;
use crate::schema::{is_list, parse_list};

/// A schema's properties and the contexts each is shown in.
pub(crate) type Properties = [(&'static str, &'static [&'static str])];

/// `trim()`.
fn trim(text: &[u8]) -> Vec<u8> {
    let space = |b: &u8| matches!(b, b' ' | b'\t' | b'\n' | b'\r' | 0 | 0x0b);
    let start = text.iter().position(|b| !space(b)).unwrap_or(text.len());
    let end = text
        .iter()
        .rposition(|b| !space(b))
        .map_or(start, |end| end + 1);
    text.get(start..end).unwrap_or_default().to_vec()
}

/// `_fields` as a list, trimmed: none when not set or empty.
fn requested(params: &Params) -> Vec<Vec<u8>> {
    params.get("_fields").map_or_else(Vec::new, |fields| {
        parse_list(fields)
            .iter()
            .map(|(_, field)| trim(&field.to_php_string()))
            .collect()
    })
}

/// The deepest level of a dotted `_fields` path that is read: a part below
/// it names nothing, as a field the response does not have.
const MAX_DEPTH: usize = 64;

/// The fields asked for, nested: a name with nothing under it is wanted
/// whole.
#[derive(Debug, Default)]
struct Tree(Vec<(Vec<u8>, Option<Tree>)>);

impl Tree {
    /// Adds `name`, at `depth`, and the parts under it; false under a field
    /// wanted whole.
    fn add(&mut self, name: &[u8], rest: &[&[u8]], depth: usize) -> bool {
        for (known, child) in &mut self.0 {
            if known == name {
                return fill(child, rest, depth);
            }
        }
        let mut child = Some(Tree::default());
        let added = fill(&mut child, rest, depth);
        self.0.push((name.to_vec(), child));
        added
    }
}

/// Adds `parts` under `node`, which is at `depth`; with none left, the node
/// is wanted whole. Parts under [`MAX_DEPTH`] add nothing, so the node keeps
/// only what else is asked of it, as a field not there leaves it.
fn fill(node: &mut Option<Tree>, parts: &[&[u8]], depth: usize) -> bool {
    match (parts.split_first(), node) {
        (None, node) => {
            *node = None;
            true
        }
        (Some(_), None) => false,
        (Some(_), Some(_)) if depth >= MAX_DEPTH => true,
        (Some((name, rest)), Some(tree)) => tree.add(name, rest, depth + 1),
    }
}

/// The tree of `fields`. A field under one already wanted whole ends the
/// list, as the `break 2` of PHP leaves the loop.
fn tree(fields: &[Vec<u8>]) -> Tree {
    let mut root = Some(Tree::default());
    for field in fields {
        let parts: Vec<&[u8]> = field.split(|&b| b == b'.').take(MAX_DEPTH + 1).collect();
        if !fill(&mut root, &parts, 0) {
            break;
        }
    }
    root.unwrap_or_default()
}

/// `_rest_array_intersect_key_recursive()`.
fn intersect(value: &Value, tree: &Tree) -> Value {
    let Value::Array(entries) = value else {
        return value.clone();
    };
    let kept = entries.iter().filter_map(|(key, item)| {
        let (_, wanted) = tree
            .0
            .iter()
            .find(|(name, _)| *name == key.to_php_string())?;
        let item = match wanted {
            Some(tree) => intersect(item, tree),
            None => item.clone(),
        };
        Some((key.clone(), item))
    });
    Value::Array(kept.collect())
}

/// `rest_filter_response_fields()` of a response's data.
pub(crate) fn filter_fields(data: Value, params: &Params) -> Value {
    let fields = requested(params);
    if fields.is_empty() {
        return data;
    }
    let tree = tree(&fields);
    match data {
        Value::Array(items) if is_list(&data) => Value::Array(
            items
                .into_iter()
                .map(|(key, item)| (key, intersect(&item, &tree)))
                .collect(),
        ),
        data => intersect(&data, &tree),
    }
}

/// `rest_is_field_included()`.
pub(crate) fn is_field_included(field: &str, fields: &[Vec<u8>]) -> bool {
    let field = field.as_bytes();
    let under = |a: &[u8], b: &[u8]| a.strip_prefix(b).is_some_and(|rest| rest.starts_with(b"."));
    fields
        .iter()
        .any(|accepted| accepted == field || under(accepted, field) || under(field, accepted))
}

/// Whether a response's links are wanted: `_links` or `_embedded`.
pub(crate) fn links_wanted(fields: &[Vec<u8>]) -> bool {
    is_field_included("_links", fields) || is_field_included("_embedded", fields)
}

/// Whether a property is shown in `context`.
fn shown(contexts: &[&str], context: &[u8]) -> bool {
    contexts.iter().any(|c| c.as_bytes() == context)
}

/// `get_fields_for_response()`: the properties shown in the request's
/// context, all of them without one, and `_links`, narrowed to those
/// `_fields` asks for.
pub(crate) fn fields_for_response(params: &Params, properties: &Properties) -> Vec<Vec<u8>> {
    let context = params.context();
    let all = is_empty_string(&context);
    let fields = properties
        .iter()
        .filter(|(_, contexts)| all || shown(contexts, &context))
        .map(|(name, _)| name.as_bytes().to_vec())
        .collect();
    narrowed(params, fields)
}

/// `get_fields_for_response()` of a schema whose properties, `fields`, name
/// no context: all of them in every context.
pub(crate) fn narrowed(params: &Params, mut fields: Vec<Vec<u8>>) -> Vec<Vec<u8>> {
    fields.push(b"_links".to_vec());
    if params.has("_embed") {
        fields.push(b"_embedded".to_vec());
    }
    let requested = requested(params);
    if requested.is_empty() {
        return fields;
    }
    requested
        .into_iter()
        .filter(|field| {
            let first = field.split(|&b| b == b'.').next().unwrap_or_default();
            fields.iter().any(|known| known == field || known == first)
        })
        .collect()
}

/// `rest_filter_response_by_context()` of an object whose properties are
/// all named: those not shown in `context` go.
pub(crate) fn filter_by_context(
    data: Vec<(Key, Value)>,
    properties: &Properties,
    context: &[u8],
) -> Vec<(Key, Value)> {
    data.into_iter()
        .filter(|(key, _)| {
            properties
                .iter()
                .find(|(name, _)| name.as_bytes() == key.to_php_string())
                .is_none_or(|(_, contexts)| shown(contexts, context))
        })
        .collect()
}

/// The properties PHP holds as a `stdClass`, which `_fields` keeps whole
/// where it would narrow an array: each of `names` in `data` that is an
/// array becomes one.
pub(crate) fn as_objects(data: &mut [(Key, Value)], names: &[&str]) {
    for (key, value) in data {
        if !names
            .iter()
            .any(|name| name.as_bytes() == key.to_php_string())
        {
            continue;
        }
        if let Value::Array(properties) = value {
            *value = Value::Object {
                class: b"stdClass".to_vec(),
                properties: std::mem::take(properties),
            };
        }
    }
}

/// The response of an item's `fields`, each computed only when `wanted`,
/// kept as `rest_filter_response_by_context()` keeps them in `context`.
pub(crate) fn item_response(
    fields: &[(&str, &dyn Fn() -> Value)],
    wanted: &[Vec<u8>],
    properties: &Properties,
    context: &[u8],
) -> Response {
    let data = fields
        .iter()
        .filter(|(name, _)| wanted.iter().any(|field| field == name.as_bytes()))
        .map(|(name, value)| (Key::String(name.as_bytes().to_vec()), value()))
        .collect();
    Response::new(
        Value::Array(filter_by_context(data, properties, context)),
        200,
    )
}

#[cfg(test)]
mod tests {
    use hyscribe_phpser::{decode, json_decode, json_encode};
    use hyscribe_testkit::unhex;

    use super::*;

    /// Every case of `reference/rest/fields-golden.php`.
    #[test]
    fn fields_are_kept_as_php_keeps_them() {
        let golden = include_str!("../tests/golden/fields.tsv");
        for line in golden.lines() {
            let mut fields = line.split('\t').map(unhex);
            let mut field = || fields.next().unwrap();
            let (data, wanted, kept) = (field(), field(), field());
            let params = Params {
                get: vec![(Key::String(b"_fields".to_vec()), decode(&wanted).unwrap())],
                ..Params::default()
            };
            let ours = filter_fields(json_decode(&data).unwrap(), &params);
            let case = String::from_utf8_lossy(&wanted).into_owned();
            assert_eq!(json_encode(&ours).unwrap(), kept, "{case}");
        }
        assert_eq!(golden.lines().count(), 17);
    }

    /// A dotted path is read [`MAX_DEPTH`] levels deep: a part below names
    /// nothing, as a key the data does not have, however long the path.
    #[test]
    fn deep_paths_are_read_to_their_bound() {
        let key = |name: &str| Key::String(name.as_bytes().to_vec());
        let mut data = Value::Int(1);
        for _ in 0..MAX_DEPTH + 6 {
            data = Value::Array(vec![(key("k"), data), (key("o"), Value::Int(2))]);
        }
        let kept = |path: String| {
            let params = Params {
                get: vec![(key("_fields"), Value::String(path.into_bytes()))],
                ..Params::default()
            };
            filter_fields(data.clone(), &params)
        };
        let under = |levels: usize, mut inner: Value| {
            for _ in 0..levels {
                inner = Value::Array(vec![(key("k"), inner)]);
            }
            inner
        };
        let path = |parts: usize| vec!["k"; parts].join(".");
        // The deepest level read is kept whole.
        let mut whole = Value::Int(1);
        for _ in 0..6 {
            whole = Value::Array(vec![(key("k"), whole), (key("o"), Value::Int(2))]);
        }
        assert_eq!(kept(path(MAX_DEPTH)), under(MAX_DEPTH, whole));
        // A part below it is a key not there.
        let none = under(MAX_DEPTH, Value::Array(Vec::new()));
        assert_eq!(kept(path(MAX_DEPTH + 1)), none);
        assert_eq!(kept(path(100_000)), none);
        // Beside what else is asked of the level above, it takes nothing.
        let beside = format!("{}.o,{}", path(MAX_DEPTH - 1), path(MAX_DEPTH + 1));
        let level = vec![
            (key("k"), Value::Array(Vec::new())),
            (key("o"), Value::Int(2)),
        ];
        assert_eq!(kept(beside), under(MAX_DEPTH - 1, Value::Array(level)));
    }

    /// A named property that is an array becomes a `stdClass`; one that is
    /// not, or an array not named, stays as it is.
    #[test]
    fn named_arrays_become_objects() {
        let list = || Value::Array(vec![(Key::Int(0), Value::Int(1))]);
        let key = |name: &str| Key::String(name.as_bytes().to_vec());
        let mut data = vec![
            (key("labels"), list()),
            (key("capabilities"), Value::Null),
            (key("other"), list()),
        ];
        as_objects(&mut data, &["labels", "capabilities"]);
        let object = Value::Object {
            class: b"stdClass".to_vec(),
            properties: vec![(Key::Int(0), Value::Int(1))],
        };
        assert_eq!(data[0].1, object);
        assert_eq!(data[1].1, Value::Null);
        assert_eq!(data[2].1, list());
    }
}
