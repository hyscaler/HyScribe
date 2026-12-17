// SPDX-License-Identifier: AGPL-3.0-or-later

//! Blocks an extension registered from a `block.json`: `WP_Block`'s context
//! (`usesContext` and `providesContext`), the `render_block_context` filter
//! and the render callback, which is handed the block as `$block`.

use std::rc::Rc;

use hyscribe_model::hooks::{self, ExtBlock};
use hyscribe_phpser::{Key, Value};

use crate::blocks::Block;
use crate::registry::BlockType;
use crate::template::Renderer;

/// The most the parsed block an extension's callback is handed may weigh,
/// its inner HTML counted; past it the callback gets no inner blocks.
const MAX_BLOCK_ARG: usize = 256 << 10;

/// An extension's block type, as the renderer holds it.
pub(crate) struct ExtType {
    pub(crate) name: String,
    pub(crate) block: BlockType,
    pub(crate) dynamic: bool,
}

fn context_value<'a>(context: &'a [(Key, Value)], name: &str) -> Option<&'a Value> {
    let name = key(name);
    context.iter().find(|(k, _)| *k == name).map(|(_, v)| v)
}

fn key(name: &str) -> Key {
    Key::String(name.as_bytes().to_vec())
}

fn text(bytes: &str) -> Value {
    Value::String(bytes.as_bytes().to_vec())
}

/// What a block weighs when it crosses: its HTML and its inner blocks'.
fn weight(block: &Block) -> usize {
    let own = block.inner_html.len() + block.inner_content.len() * 8 + 64;
    own + block.inner_blocks.iter().map(weight).sum::<usize>()
}

/// `block.json`'s metadata as `register_block_type_from_metadata()` leaves
/// it: after `block_type_metadata`, and the settings it makes of it after
/// `block_type_metadata_settings` (the attributes, supports and context of
/// the type), which a plugin such as WooCommerce changes for its blocks.
fn filtered_metadata(metadata: Value) -> Value {
    let metadata = if hooks::has_filter("block_type_metadata") {
        hooks::apply_filters_taking_any("block_type_metadata", metadata.clone(), Vec::new)
    } else {
        metadata
    };
    if !hooks::has_filter("block_type_metadata_settings") {
        return metadata;
    }
    let field = |name: &str, setting: &str| {
        metadata
            .get_str(name)
            .map(|value| (key(setting), value.clone()))
    };
    let settings: Vec<(Key, Value)> = [
        field("attributes", "attributes"),
        field("supports", "supports"),
        field("usesContext", "uses_context"),
        field("providesContext", "provides_context"),
    ]
    .into_iter()
    .flatten()
    .collect();
    let answer = hooks::apply_filters_taking_any(
        "block_type_metadata_settings",
        Value::Array(settings),
        || vec![metadata.clone()],
    );
    let Value::Array(settings) = answer else {
        return metadata;
    };
    let get = |name: &str| {
        settings
            .iter()
            .find(|(k, _)| *k == key(name))
            .map(|(_, v)| v.clone())
    };
    let mut fields = Vec::new();
    for (setting, name) in [
        ("attributes", "attributes"),
        ("supports", "supports"),
        ("uses_context", "usesContext"),
        ("provides_context", "providesContext"),
    ] {
        if let Some(value) = get(setting) {
            fields.push((key(name), value));
        }
    }
    Value::Array(fields)
}

impl Renderer<'_> {
    /// The block type an extension registered as `name`, found once for the
    /// render.
    fn ext_type(&mut self, name: &str) -> Option<Rc<ExtType>> {
        if !hooks::has_dispatch() {
            return None;
        }
        if let Some(found) = self.ext_types.get(name) {
            return found.clone();
        }
        let made = hooks::block_type(name).map(
            |ExtBlock {
                 name,
                 metadata,
                 dynamic,
             }| {
                let block = BlockType::from_metadata(&filtered_metadata(metadata));
                Rc::new(ExtType {
                    name,
                    block,
                    dynamic,
                })
            },
        );
        self.ext_types.insert(name.to_string(), made.clone());
        made
    }

    /// Whether an extension has a `render_block_context` callback, asked
    /// once for the render.
    pub(crate) fn context_filtered(&mut self) -> bool {
        *self
            .context_filter
            .get_or_insert_with(|| hooks::has_filter("render_block_context"))
    }

    /// The context blocks below this point can read, by name: the post, the
    /// query a `core/query` block provides, then what blocks of extensions
    /// provide.
    fn available_context(&self) -> Vec<(Key, Value)> {
        let mut available: Vec<(Key, Value)> = Vec::new();
        let mut put = |name: &str, value: Value| {
            let name = key(name);
            match available.iter_mut().find(|(k, _)| *k == name) {
                Some((_, old)) => *old = value,
                None => available.push((name, value)),
            }
        };
        if let Some(id) = self.context.post_id {
            put("postId", Value::Int(i64::try_from(id).unwrap_or_default()));
            if let Some(post) = self.context.site.post(id) {
                put("postType", text(&post.post_type));
            }
        }
        let (own, from) = match self.item_from {
            Some(from) => (None, from),
            None => (self.context.query.as_ref(), 0),
        };
        if let Some(query) = own {
            put("queryId", query.id.clone().unwrap_or(Value::Null));
            put("query", query.query.clone());
            if let Some(layout) = &query.display_layout {
                put("displayLayout", layout.clone());
            }
            put("enhancedPagination", Value::Bool(query.enhanced_pagination));
        }
        for (name, value) in self.provided.get(from..).unwrap_or_default() {
            put(name, value.clone());
        }
        available
    }

    /// `$block->context` of a block type: what it uses of the available
    /// context, in the order it names it.
    fn block_context(&self, uses: &[String]) -> Vec<(Key, Value)> {
        let available = self.available_context();
        let found = |name: &String| {
            let name = key(name);
            available.iter().find(|(k, _)| *k == name).cloned()
        };
        uses.iter().filter_map(found).collect()
    }

    /// `apply_filters( 'render_block_context', $context, $parsed_block,
    /// $parent_block )` of a block, its parent given by name.
    fn filter_context(&mut self, context: Vec<(Key, Value)>, block: &Block) -> Vec<(Key, Value)> {
        if !self.context_filtered() {
            return context;
        }
        let parent = match self.block_parents.last() {
            Some(name) => Value::Array(vec![(key("name"), text(name))]),
            None => Value::Null,
        };
        // A block that weighs too much crosses without its inner blocks.
        let parsed = if weight(block) > MAX_BLOCK_ARG {
            let attrs = block.attrs.clone();
            let bare = Block {
                inner_blocks: Vec::new(),
                inner_html: Vec::new(),
                inner_content: Vec::new(),
                name: block.name.clone(),
                attrs,
            };
            bare.to_php()
        } else {
            block.to_php()
        };
        let answer = hooks::apply_filters_taking_any(
            "render_block_context",
            Value::Array(context.clone()),
            || vec![parsed, parent],
        );
        match answer {
            Value::Array(changed) => changed,
            _ => context,
        }
    }

    /// `render_block()` of a block with an extension filtering
    /// `render_block_context`: the filter runs on the context the block
    /// uses, and what it answers is what the block and the blocks below it
    /// see.
    pub(crate) fn render_filtered(&mut self, block: &Block) -> Vec<u8> {
        let name = block.name.clone().unwrap_or_default();
        let uses = match self.ext_type(&name) {
            Some(ty) => ty.block.uses_context.clone(),
            None => crate::registry::block_type(&name)
                .map(|ty| ty.uses_context.clone())
                .unwrap_or_default(),
        };
        // The filter is handed all the context available to the block, and
        // what it answers is what the block and those below it have.
        let available = self.available_context();
        let answered = self.filter_context(available.clone(), block);
        let provided = self.provided.len();
        let outer = self.context.post_id;
        for (name, value) in &answered {
            let same = available.iter().any(|(k, v)| k == name && v == value);
            if let (Key::String(name), false) = (name, same) {
                self.provided
                    .push((String::from_utf8_lossy(name).into_owned(), value.clone()));
            }
        }
        if let Some(Value::Int(id)) = context_value(&answered, "postId") {
            self.context.post_id = u64::try_from(*id).ok().filter(|id| *id > 0).or(outer);
        }
        let context: Vec<(Key, Value)> = uses
            .iter()
            .filter_map(|name| {
                let name = key(name);
                answered.iter().find(|(k, _)| *k == name).cloned()
            })
            .collect();
        self.filtered = Some(context);
        self.block_parents.push(name);
        let html = self.render_block(block);
        self.block_parents.pop();
        self.filtered = None;
        self.context.post_id = outer;
        self.provided.truncate(provided);
        html
    }

    /// An extension's block rendered: its inner blocks rendered with the
    /// context it provides, then its render callback. `None` for a block no
    /// extension registered.
    pub(crate) fn extension_block(&mut self, block: &Block, name: &str) -> Option<Vec<u8>> {
        let ty = self.ext_type(name)?;
        let parsed = block.attrs.as_deref().unwrap_or_default();
        let attributes = Value::Array(ty.block.prepare(parsed));
        let context = match self.filtered.take() {
            Some(context) => context,
            None => self.block_context(&ty.block.uses_context),
        };
        let before = self.provided.len();
        for (name, attribute) in &ty.block.provides_context {
            if let Some(value) = attributes.get_str(attribute) {
                self.provided.push((name.clone(), value.clone()));
            }
        }
        let content = self.saved_markup(block);
        self.provided.truncate(before);
        if !ty.dynamic {
            return Some(content);
        }
        let heavy = weight(block) > MAX_BLOCK_ARG;
        let given = Block {
            inner_blocks: if heavy {
                Vec::new()
            } else {
                block.inner_blocks.clone()
            },
            ..block.clone()
        };
        let arg = Value::Array(vec![
            (key("name"), text(&ty.name)),
            (key("attributes"), attributes.clone()),
            (key("context"), Value::Array(context)),
            (key("parsed_block"), given.to_php()),
            (key("inner_html"), Value::String(block.inner_html.clone())),
        ]);
        let answer = hooks::render_block(&ty.name, [attributes, Value::String(content), arg]);
        Some(answer.map(|html| html.to_php_string()).unwrap_or_default())
    }
}
