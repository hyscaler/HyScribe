// SPDX-License-Identifier: AGPL-3.0-or-later

//! The Block Hooks algorithm: `apply_block_hooks_to_content()` and the
//! callbacks that `get_hooked_blocks()`, the `hooked_block_types` filter and
//! the `hooked_block` filters feed. Blocks that extensions hook through
//! `block_hooks` in their `block.json` are inserted next to their anchors, and
//! `ignoredHookedBlocks` in the anchor's metadata keeps what was ignored.
//!
//! With no block hooked and no `hooked_block_types` callback the content
//! is left as it is.

use std::collections::HashSet;

use hyscribe_model::hooks::{self, apply_filters_among_with};
use hyscribe_phpser::{Key, Value, is_empty_string, json_decode, json_encode, lookup};

use crate::blocks::{Block, delimited, parse_blocks, serialize_blocks};
use crate::registry::block_type;

/// The function that makes the markup for the blocks hooked to an anchor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Callback {
    /// `insert_hooked_blocks`.
    Insert,
    /// `insert_hooked_blocks_and_set_ignored_hooked_blocks_metadata`.
    InsertAndSet,
    /// `set_ignored_hooked_blocks_metadata`.
    Set,
}

/// The hooked blocks, by anchor and relative position.
type Hooked = Vec<((String, String), Vec<String>)>;

fn key(name: &str) -> Key {
    Key::String(name.as_bytes().to_vec())
}

fn text(name: &str) -> Value {
    Value::String(name.as_bytes().to_vec())
}

fn strings(list: &[String]) -> Value {
    let items = list.iter().zip(0..);
    Value::Array(items.map(|(s, n)| (Key::Int(n), text(s))).collect())
}

/// `get_hooked_blocks()`.
fn get_hooked_blocks() -> Hooked {
    let mut hooked: Hooked = Vec::new();
    for (anchor, position, block) in hooks::block_hooks() {
        let place = (anchor, position);
        match hooked.iter_mut().find(|(at, _)| *at == place) {
            Some((_, blocks)) => blocks.push(block),
            None => hooked.push((place, vec![block])),
        }
    }
    hooked
}

/// Whether the algorithm changes anything: a block is hooked or an
/// extension filters `hooked_block_types`.
pub fn active() -> bool {
    hooks::has_dispatch() && (hooks::has_block_hooks() || hooks::has_filter("hooked_block_types"))
}

/// `$attrs['metadata']['ignoredHookedBlocks']`.
fn ignored_list(attrs: &[(Key, Value)]) -> Option<&Value> {
    lookup(attrs, "metadata")?.get_str("ignoredHookedBlocks")
}

/// The ignored blocks of a parsed wrapper block, when it has any.
fn root_ignored(root: Option<Block>) -> Option<Value> {
    let attrs = root.and_then(|block| block.attrs);
    let list = attrs.as_deref().and_then(ignored_list);
    list.filter(|list| !list.is_empty()).cloned()
}

/// `$attrs[ $name ] = $value`, an array made of what is not one.
fn put(attrs: &mut Option<Vec<(Key, Value)>>, name: &str, value: Value) {
    let attrs = attrs.get_or_insert_with(Vec::new);
    match attrs.iter_mut().find(|(k, _)| *k == key(name)) {
        Some((_, old)) => *old = value,
        None => attrs.push((key(name), value)),
    }
}

/// `$block['attrs']['metadata']['ignoredHookedBlocks'] = $list`.
fn set_ignored(block: &mut Block, list: Value) {
    let attrs = block.attrs.get_or_insert_with(Vec::new);
    // PHP's nested assignment writes nothing into a scalar.
    let mut metadata = match lookup(attrs, "metadata") {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(fields)) => fields.to_vec(),
        Some(_) => return,
    };
    match metadata
        .iter_mut()
        .find(|(k, _)| *k == key("ignoredHookedBlocks"))
    {
        Some((_, old)) => *old = list,
        None => metadata.push((key("ignoredHookedBlocks"), list)),
    }
    put(&mut block.attrs, "metadata", Value::Array(metadata));
}

/// The names `ignoredHookedBlocks` holds.
fn ignored(block: &Block) -> Option<Vec<Vec<u8>>> {
    let list = block.attrs.as_deref().and_then(ignored_list)?;
    let names = list.as_array().unwrap_or_default().iter();
    Some(
        names
            .filter_map(|(_, item)| item.as_bytes().map(<[u8]>::to_vec))
            .collect(),
    )
}

/// A parsed block as PHP's array holds it, back as a block; none for a
/// value that is not one.
pub(crate) fn from_php(value: &Value) -> Option<Block> {
    let fields = value.as_array()?;
    let name = match lookup(fields, "blockName") {
        Some(Value::String(name)) => Some(String::from_utf8_lossy(name).into_owned()),
        _ => None,
    };
    let list = |name: &str| lookup(fields, name).and_then(Value::as_array);
    let attrs = Some(list("attrs").unwrap_or_default().to_vec());
    let blocks = list("innerBlocks").unwrap_or_default().iter();
    let inner_blocks = blocks.filter_map(|(_, b)| from_php(b)).collect();
    let inner_html = lookup(fields, "innerHTML")
        .and_then(Value::as_bytes)
        .unwrap_or_default()
        .to_vec();
    let chunks = list("innerContent").unwrap_or_default().iter();
    let inner_content = chunks
        .map(|(_, chunk)| chunk.as_bytes().map(<[u8]>::to_vec))
        .collect();
    Some(Block {
        name,
        attrs,
        inner_blocks,
        inner_html,
        inner_content,
    })
}

/// What a block type supports: `block_has_support( $type, 'multiple', true )`.
fn allows_multiple(name: &str) -> bool {
    let supports = match hooks::block_type(name) {
        Some(ext) => crate::ext_blocks::filtered_metadata(ext.metadata)
            .get_str("supports")
            .cloned(),
        None => block_type(name).map(|t| t.supports.clone()),
    };
    match supports.as_ref().and_then(|s| s.get_str("multiple")) {
        None | Some(Value::Null | Value::Bool(true) | Value::Array(_)) => true,
        Some(_) => false,
    }
}

/// `has_block( $name, $content )` over parsed blocks.
fn has_block(blocks: &[Block], name: &str) -> bool {
    blocks
        .iter()
        .any(|b| b.name.as_deref() == Some(name) || has_block(&b.inner_blocks, name))
}

/// What one run of the algorithm needs.
struct Run<'a> {
    hooked: Hooked,
    context: &'a Value,
    callback: Callback,
    stylesheet: &'a [u8],
    /// `block_allows_multiple_instances`, as names are met.
    multiple: Vec<(String, bool)>,
    /// `$single_instance_blocks_present_in_content`: a static of the closure
    /// PHP makes for each run of the algorithm, so it lasts the one run.
    placed: HashSet<String>,
    parsed: Vec<Block>,
    /// The temporary block the content is wrapped in, which nothing is
    /// hooked before or after.
    wrapper: Option<&'a str>,
}

impl Run<'_> {
    /// The hooked block types of `anchor` at `position`, as the
    /// `hooked_block_types` filter leaves them, with the closure that
    /// suppresses a block of a single instance at `PHP_INT_MAX`.
    fn types(&mut self, anchor: &Block, position: &str) -> Vec<String> {
        let name = anchor.name.clone();
        let place = (name.clone().unwrap_or_default(), position.to_string());
        let types = self
            .hooked
            .iter()
            .find(|(at, _)| *at == place)
            .map(|(_, blocks)| blocks.clone())
            .unwrap_or_default();
        let context = self.context;
        let args = || {
            let anchor = name.as_deref().map_or(Value::Null, text);
            vec![text(position), anchor, context.clone()]
        };
        let answer =
            apply_filters_among_with("hooked_block_types", strings(&types), args, Vec::new());
        let answered = answer.as_array().unwrap_or_default();
        let mut out = Vec::new();
        let wrapped = self.wrapper.is_some_and(|w| name.as_deref() == Some(w))
            && matches!(position, "before" | "after");
        if wrapped {
            return out;
        }
        for (_, item) in answered {
            let Some(item) = item.as_bytes() else {
                continue;
            };
            let name = String::from_utf8_lossy(item).into_owned();
            if self.suppressed(&name) {
                continue;
            }
            out.push(name);
        }
        out
    }

    /// The closure `apply_block_hooks_to_content()` adds to
    /// `hooked_block_types` last: a type with `multiple` off is left out
    /// where the content has it, or an earlier anchor of the run was given it.
    fn suppressed(&mut self, name: &str) -> bool {
        let known = self
            .multiple
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, m)| *m);
        let multiple = known.unwrap_or_else(|| {
            let multiple = allows_multiple(name);
            self.multiple.push((name.to_string(), multiple));
            multiple
        });
        if multiple {
            return false;
        }
        if self.placed.contains(name) || has_block(&self.parsed, name) {
            return true;
        }
        self.placed.insert(name.to_string());
        false
    }

    /// The parsed block `hooked_block` and `hooked_block_{$type}` filter,
    /// none when one answers `null`.
    fn hooked_block(
        &self,
        hooked: &str,
        position: &str,
        anchor: &Block,
        html: bool,
    ) -> Option<Value> {
        let mut fields = vec![
            (key("blockName"), text(hooked)),
            (key("attrs"), Value::Array(Vec::new())),
            (key("innerBlocks"), Value::Array(Vec::new())),
        ];
        if html {
            fields.push((key("innerHTML"), text("")));
        }
        fields.push((key("innerContent"), Value::Array(Vec::new())));
        let mut block = Value::Array(fields);
        for hook in ["hooked_block".to_string(), format!("hooked_block_{hooked}")] {
            let args = || {
                vec![
                    text(hooked),
                    text(position),
                    anchor.to_php(),
                    self.context.clone(),
                ]
            };
            block = hooks::apply_filters_taking_any(&hook, block, args);
        }
        (block != Value::Null).then_some(block)
    }

    /// `insert_hooked_blocks()`.
    fn insert(&mut self, anchor: &Block, position: &str) -> Vec<u8> {
        let mut markup = Vec::new();
        for hooked in self.types(anchor, position) {
            let Some(parsed) = self.hooked_block(&hooked, position, anchor, true) else {
                continue;
            };
            let skipped =
                ignored(anchor).is_some_and(|list| list.contains(&hooked.clone().into_bytes()));
            if let (false, Some(block)) = (skipped, from_php(&parsed)) {
                markup.extend(serialize_blocks(&[block]));
            }
        }
        markup
    }

    /// `set_ignored_hooked_blocks_metadata()`.
    fn set(&mut self, anchor: &mut Block, position: &str) -> Vec<u8> {
        let mut types = self.types(anchor, position);
        if types.is_empty() {
            return Vec::new();
        }
        types.retain(|hooked| self.hooked_block(hooked, position, anchor, false).is_some());
        let before = ignored(anchor).unwrap_or_default();
        let before: Vec<Value> = before.into_iter().map(Value::String).collect();
        let added: Vec<Value> = types
            .into_iter()
            .map(|name| Value::String(name.into_bytes()))
            .collect();
        let unique = unique_merge(before.iter(), added.iter());
        set_ignored(anchor, unique);
        Vec::new()
    }

    fn call(&mut self, anchor: &mut Block, position: &str) -> Vec<u8> {
        match self.callback {
            Callback::Insert => self.insert(anchor, position),
            Callback::InsertAndSet => {
                let mut markup = self.insert(anchor, position);
                markup.extend(self.set(anchor, position));
                markup
            }
            Callback::Set => self.set(anchor, position),
        }
    }

    /// `make_before_block_visitor()`.
    fn before(&mut self, block: &mut Block, parent: Option<&mut Block>, prev: bool) -> Vec<u8> {
        if block.name.as_deref() == Some("core/template-part")
            && block
                .attrs
                .as_deref()
                .and_then(|a| lookup(a, "theme"))
                .is_none_or(|t| *t == Value::Null)
        {
            put(
                &mut block.attrs,
                "theme",
                Value::String(self.stylesheet.to_vec()),
            );
        }
        let mut markup = Vec::new();
        if let (Some(parent), false) = (parent, prev) {
            markup.extend(self.call(parent, "first_child"));
        }
        markup.extend(self.call(block, "before"));
        markup
    }

    /// `make_after_block_visitor()`.
    fn after(&mut self, block: &mut Block, parent: Option<&mut Block>, next: bool) -> Vec<u8> {
        let mut markup = self.call(block, "after");
        if let (Some(parent), false) = (parent, next) {
            markup.extend(self.call(parent, "last_child"));
        }
        markup
    }

    /// `traverse_and_serialize_block()`.
    fn traverse(&mut self, mut block: Block) -> Vec<u8> {
        let mut content = Vec::new();
        let chunks = block.inner_content.clone();
        let count = block.inner_blocks.len();
        let mut inner_blocks = block.inner_blocks.clone().into_iter().enumerate();
        for chunk in chunks {
            let part = match chunk {
                Some(html) => html,
                None => inner_blocks
                    .next()
                    .map(|(index, mut inner)| {
                        let before = self.before(&mut inner, Some(&mut block), index > 0);
                        let after = self.after(&mut inner, Some(&mut block), index + 1 < count);
                        [before, self.traverse(inner), after].concat()
                    })
                    .unwrap_or_default(),
            };
            content.extend(part);
        }
        let attrs = block.attrs.as_deref().unwrap_or_default();
        delimited(block.name.as_deref(), attrs, &content)
    }

    /// `traverse_and_serialize_blocks()`.
    fn traverse_all(&mut self, blocks: Vec<Block>) -> Vec<u8> {
        let mut result = Vec::new();
        // Top level blocks have no parent, which is what the neighbours
        // flags are for.
        for mut block in blocks {
            let before = self.before(&mut block, None, true);
            let after = self.after(&mut block, None, true);
            result.extend(before);
            result.extend(self.traverse(block));
            result.extend(after);
        }
        result
    }
}

/// `apply_block_hooks_to_content( $content, $context, $callback )`, for a
/// `context` as the filters are handed it: the content as it is when
/// nothing is hooked.
pub fn apply_block_hooks_to_content(
    content: &[u8],
    context: &Value,
    callback: Callback,
    stylesheet: &[u8],
) -> Vec<u8> {
    apply(content, (context, callback, stylesheet), None, false)
}

/// [`apply_block_hooks_to_content`], the places before and after `wrapper`
/// hooking nothing. `always` parses and serializes the content with no
/// block hooked too, as a save and the REST API's answers do: the markup
/// then comes out in its canonical form, with the theme in each template
/// part.
fn apply(
    content: &[u8],
    (context, callback, stylesheet): (&Value, Callback, &[u8]),
    wrapper: Option<&str>,
    always: bool,
) -> Vec<u8> {
    if !always && !active() {
        return content.to_vec();
    }
    let parsed = parse_blocks(content);
    let mut hooked = get_hooked_blocks();
    let mut multiple = Vec::new();
    // A type with `multiple` off that the content has is no longer hooked.
    for (_, blocks) in &mut hooked {
        blocks.retain(|name| {
            let allowed = allows_multiple(name);
            multiple.push((name.clone(), allowed));
            allowed || !has_block(&parsed, name)
        });
    }
    hooked.retain(|(_, blocks)| !blocks.is_empty());
    let mut run = Run {
        hooked,
        context,
        callback,
        stylesheet,
        multiple,
        placed: HashSet::new(),
        parsed: parsed.clone(),
        wrapper,
    };
    run.traverse_all(parsed)
}

/// `remove_serialized_parent_block()`.
pub fn remove_parent(serialized: &[u8]) -> Vec<u8> {
    let start = find(serialized, b"-->").map_or(0, |at| at + 3);
    let end = serialized
        .windows(4)
        .rposition(|w| w == b"<!--")
        .unwrap_or(0);
    serialized.get(start..end).unwrap_or_default().to_vec()
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

/// A template part's content, as `_build_block_template_result_from_file()`
/// has it: wrapped in a `core/template-part` block that holds what was
/// ignored, hooked, and unwrapped.
pub fn in_template_part(
    content: &[u8],
    ignored: Option<&Value>,
    context: &Value,
    callback: Callback,
    stylesheet: &[u8],
) -> Vec<u8> {
    if !active() {
        return content.to_vec();
    }
    let attrs = ignored
        .map(|list| {
            let metadata = vec![(key("ignoredHookedBlocks"), list.clone())];
            vec![(key("metadata"), Value::Array(metadata))]
        })
        .unwrap_or_default();
    let wrapped = delimited(Some("core/template-part"), &attrs, content);
    remove_parent(&apply_block_hooks_to_content(
        &wrapped, context, callback, stylesheet,
    ))
}

/// What `apply_block_hooks_to_content_from_post_object()` leaves.
pub struct FromPost {
    /// The content with hooked blocks inserted.
    pub content: Vec<u8>,
    /// `ignoredHookedBlocks` of the temporary wrapper block, when there is
    /// any: what `_wp_ignored_hooked_blocks` holds for the post.
    pub root_ignored: Option<Value>,
}

/// `apply_block_hooks_to_content_from_post_object()`: the content of a
/// post of `post_type`, whose meta `_wp_ignored_hooked_blocks` is
/// `ignored_meta`, in a wrapper block of its type with the hooks into its
/// first and last child places.
pub fn from_post_object(
    content: &[u8],
    post: (&str, Option<&[u8]>),
    context: &Value,
    callback: Callback,
    stylesheet: &[u8],
) -> FromPost {
    if !active() {
        return FromPost {
            content: content.to_vec(),
            root_ignored: None,
        };
    }
    from_post_object_always(content, post, context, callback, stylesheet)
}

/// [`from_post_object`] as the REST API's edit context runs it, which
/// serializes the content again with no block hooked as well.
pub fn from_post_object_always(
    content: &[u8],
    (post_type, ignored_meta): (&str, Option<&[u8]>),
    context: &Value,
    callback: Callback,
    stylesheet: &[u8],
) -> FromPost {
    // Content with no block markup is wrapped in a classic block.
    let freeform = !content.windows(8).any(|w| w == b"<!-- wp:");
    let classic = freeform.then(|| delimited(Some("core/freeform"), &[], content));
    let inner = classic.as_deref().unwrap_or(content);
    let attrs = wrapper_attrs(ignored_meta);
    let wrapper = match post_type {
        "wp_navigation" => "core/navigation",
        "wp_block" => "core/block",
        _ => "core/post-content",
    };
    let wrapped = delimited(Some(wrapper), &attrs, inner);
    let hooked = apply(
        &wrapped,
        (context, callback, stylesheet),
        Some(wrapper),
        true,
    );
    let root = parse_blocks(&hooked).into_iter().next();
    let root_ignored = root_ignored(root);
    let mut out = remove_parent(&hooked);
    if let Some(classic) = classic {
        out = replace_first(&out, &classic, content);
    }
    FromPost {
        content: out,
        root_ignored,
    }
}

fn replace_first(subject: &[u8], search: &[u8], with: &[u8]) -> Vec<u8> {
    let Some(at) = find(subject, search) else {
        return subject.to_vec();
    };
    let head = subject.get(..at).unwrap_or_default();
    let tail = subject.get(at + search.len()..).unwrap_or_default();
    [head, with, tail].concat()
}

/// `json_encode()` of the ignored blocks, as the post meta holds them (and
/// `wp_json_encode()` of them in a REST response).
pub fn encode_ignored(list: &Value) -> Vec<u8> {
    json_encode(list).unwrap_or_default()
}

/// What a `WP_Block_Template` a hook is handed holds of a template.
pub struct TemplateFields<'a> {
    /// The stylesheet the template belongs to.
    pub theme: &'a [u8],
    /// The template's slug.
    pub slug: &'a [u8],
    /// `wp_template` or `wp_template_part`.
    pub kind: &'a str,
    /// A template part's area.
    pub area: Option<&'a [u8]>,
    /// The template's title.
    pub title: &'a [u8],
    /// The template's description.
    pub description: &'a [u8],
    /// The post status, `publish` for a file.
    pub status: &'a str,
    /// `theme` for a file, `custom` for a post.
    pub source: &'a str,
    /// The content as it is before any block is hooked.
    pub content: &'a [u8],
}

/// The `WP_Block_Template` a hook is handed.
pub fn template_context(template: &TemplateFields) -> Value {
    Value::Array(template_entries(template))
}

/// The properties of [`template_context`].
pub(crate) fn template_entries(template: &TemplateFields) -> Vec<(Key, Value)> {
    let text = |bytes: &[u8]| Value::String(bytes.to_vec());
    let id = [template.theme, b"//", template.slug].concat();
    let mut fields = vec![
        (key("id"), text(&id)),
        (key("theme"), text(template.theme)),
        (key("content"), text(template.content)),
        (key("slug"), text(template.slug)),
        (key("source"), text(template.source.as_bytes())),
        (key("type"), text(template.kind.as_bytes())),
        (key("description"), text(template.description)),
        (key("title"), text(template.title)),
        (key("status"), text(template.status.as_bytes())),
    ];
    if let Some(area) = template.area {
        fields.push((key("area"), text(area)));
    }
    fields
}

/// `array_unique( array_merge( $first, $second ) )`: the values of both in
/// order, numbered again by `array_merge()`, and each kept at the place it
/// first has, so that a repeat leaves a gap in the keys.
fn unique_merge<'a>(
    first: impl Iterator<Item = &'a Value>,
    second: impl Iterator<Item = &'a Value>,
) -> Value {
    let mut seen: Vec<&Value> = Vec::new();
    let mut unique = Vec::new();
    for (n, item) in first.chain(second).enumerate() {
        if !seen.contains(&item) {
            seen.push(item);
            unique.push((Key::Int(i64::try_from(n).unwrap_or_default()), item.clone()));
        }
    }
    Value::Array(unique)
}

/// The list a post's meta `_wp_ignored_hooked_blocks` holds: none for a
/// meta that is empty or not JSON.
pub fn ignored_meta(meta: Option<&[u8]>) -> Option<Value> {
    meta.filter(|meta| !is_empty_string(meta))
        .and_then(json_decode)
}

/// The attributes of the temporary wrapper block, which carry the ignored
/// blocks the post's meta holds.
fn wrapper_attrs(meta: Option<&[u8]>) -> Vec<(Key, Value)> {
    match ignored_meta(meta) {
        Some(list) => vec![(
            key("metadata"),
            Value::Array(vec![(key("ignoredHookedBlocks"), list)]),
        )],
        None => Vec::new(),
    }
}

/// What `update_ignored_hooked_blocks_postmeta()` makes of a post.
pub struct Saved {
    /// The content to store, the temporary wrapper block taken off.
    pub content: Vec<u8>,
    /// `ignoredHookedBlocks` of the wrapper after the algorithm, which the
    /// post's meta `_wp_ignored_hooked_blocks` takes (merged with what it
    /// holds): none when empty.
    pub ignored: Option<Value>,
}

/// `update_ignored_hooked_blocks_postmeta()` of a post of `post_type` that
/// is saved with `content`, `existing` its meta `_wp_ignored_hooked_blocks`:
/// the wrapper is made, and unmade, with no hook active too.
pub fn for_save(
    content: &[u8],
    (post_type, existing): (&str, Option<&[u8]>),
    context: &Value,
    stylesheet: &[u8],
) -> Saved {
    let wrapper = match post_type {
        "wp_navigation" => "core/navigation",
        "wp_block" => "core/block",
        _ => "core/post-content",
    };
    let attrs = wrapper_attrs(existing);
    let markup = delimited(Some(wrapper), &attrs, content);
    let serialized = apply(&markup, (context, Callback::Set, stylesheet), None, true);
    let root = parse_blocks(&serialized).into_iter().next();
    // `array_unique( array_merge( $ignored, $existing ) )` of the wrapper's
    // list and the post's meta: the keys of the first of each kept.
    let ignored = root_ignored(root).map(|list| {
        match ignored_meta(existing).as_ref().and_then(Value::as_array) {
            Some(before) => {
                let first = list.as_array().unwrap_or_default().iter();
                unique_merge(first.map(|(_, v)| v), before.iter().map(|(_, v)| v))
            }
            None => list,
        }
    });
    Saved {
        content: remove_parent(&serialized),
        ignored,
    }
}

#[cfg(test)]
mod tests;
