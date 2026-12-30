// SPDX-License-Identifier: AGPL-3.0-or-later

//! Blocks an extension registered from a `block.json`: `WP_Block`'s context
//! (`usesContext` and `providesContext`), the `render_block_context` filter
//! and the render callback, which is handed the block as `$block`.

use std::rc::Rc;

use hyscribe_model::hooks::{self, BlockAssets, ExtBlock};
use hyscribe_phpser::{Key, Value};

use crate::block_hooks::from_php;
use crate::blocks::Block;
use crate::core_blocks::{QueryContext, prepared};
use crate::query_vars::QUERY_VARS;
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
    /// `skip_inner_blocks`: its callback is handed no rendered inner blocks.
    pub(crate) skips_inner: bool,
    /// What it enqueues when it renders.
    pub(crate) assets: BlockAssets,
}

/// A registered block type, core's or an extension's.
pub(crate) enum AnyType {
    Core(&'static BlockType),
    Own(Rc<ExtType>),
}

impl std::ops::Deref for AnyType {
    type Target = BlockType;

    fn deref(&self) -> &BlockType {
        match self {
            AnyType::Core(ty) => ty,
            AnyType::Own(ty) => &ty.block,
        }
    }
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

/// Whether a block weighs more than a block may when it crosses.
fn heavy(block: &Block) -> bool {
    weight(block) > MAX_BLOCK_ARG
}

/// A block as it crosses to an extension: without its inner blocks where
/// it weighs too much.
fn crossing(block: &Block) -> Block {
    Block {
        inner_blocks: if heavy(block) {
            Vec::new()
        } else {
            block.inner_blocks.clone()
        },
        ..block.clone()
    }
}

/// A block as a parent is handed to a filter: its name and attributes,
/// the attributes left out where the block weighs more than a block may.
pub(crate) fn parent_entry(block: &Block) -> (String, Vec<(Key, Value)>) {
    let attributes = block
        .attrs
        .clone()
        .filter(|_| !heavy(block))
        .unwrap_or_default();
    (block.name.clone().unwrap_or_default(), attributes)
}

/// `$block` as it crosses: a `WP_Block`'s name, attributes, context, parsed
/// block and inner HTML.
fn wp_block(name: &str, attributes: Value, context: Vec<(Key, Value)>, block: &Block) -> Value {
    Value::Array(vec![
        (key("name"), text(name)),
        (key("attributes"), attributes),
        (key("context"), Value::Array(context)),
        (key("parsed_block"), crossing(block).to_php()),
        (key("inner_html"), Value::String(block.inner_html.clone())),
    ])
}

/// `$parent_block`: the entry's name and attributes, `null` for a root block.
fn parent_value(parent: Option<&(String, Vec<(Key, Value)>)>) -> Value {
    match parent {
        Some((name, attributes)) => Value::Array(vec![
            (key("name"), text(name)),
            (key("attributes"), Value::Array(attributes.clone())),
        ]),
        None => Value::Null,
    }
}

/// `block.json`'s metadata as `register_block_type_from_metadata()` leaves
/// it: after `block_type_metadata`, and the settings it makes of it after
/// `block_type_metadata_settings` (the attributes, supports and context of
/// the type), which a plugin such as WooCommerce changes for its blocks.
pub(crate) fn filtered_metadata(metadata: Value) -> Value {
    let metadata = if hooks::has_filter("block_type_metadata") {
        hooks::apply_filters_taking_any("block_type_metadata", metadata.clone(), Vec::new)
    } else {
        metadata
    };
    if !hooks::has_filter("block_type_metadata_settings") {
        return metadata;
    }
    let fields = [
        ("apiVersion", "api_version"),
        ("name", "name"),
        ("title", "title"),
        ("category", "category"),
        ("parent", "parent"),
        ("ancestor", "ancestor"),
        ("icon", "icon"),
        ("description", "description"),
        ("keywords", "keywords"),
        ("attributes", "attributes"),
        ("providesContext", "provides_context"),
        ("usesContext", "uses_context"),
        ("selectors", "selectors"),
        ("supports", "supports"),
        ("styles", "styles"),
        ("variations", "variations"),
        ("example", "example"),
        ("allowedBlocks", "allowed_blocks"),
        ("blockHooks", "block_hooks"),
    ];
    // The settings hold the positions as registered, `first_child` of
    // block.json's `firstChild`.
    let name = metadata.get_str("name").and_then(Value::as_bytes);
    let name = String::from_utf8_lossy(name.unwrap_or_default());
    let settings = fields.iter().filter_map(|(field, setting)| {
        let value = metadata.get_str(field)?;
        let value = if *setting == "block_hooks" {
            let positions = hooks::hook_positions(&name, &metadata);
            Value::Array(positions.map(|(at, how)| (key(at), text(how))).collect())
        } else {
            value.clone()
        };
        Some((key(setting), value))
    });
    let answer = hooks::apply_filters_taking_any(
        "block_type_metadata_settings",
        Value::Array(settings.collect()),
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
    let answer = fields.into_iter().filter_map(|(name, setting)| {
        let mut value = get(setting)?;
        if let ("blockHooks", Value::Array(positions)) = (name, &mut value) {
            for (_, position) in positions {
                match position.as_bytes() {
                    Some(b"first_child") => *position = text("firstChild"),
                    Some(b"last_child") => *position = text("lastChild"),
                    _ => {}
                }
            }
        }
        Some((key(name), value))
    });
    Value::Array(answer.collect())
}

impl Renderer<'_> {
    /// `pre_render_block`: what an extension answers other than `null`
    /// renders the block in place of it and its inner blocks.
    pub(crate) fn pre_rendered(&self, block: &Block) -> Option<Vec<u8>> {
        let parent = parent_value(self.pre_parents.last());
        let parsed = || vec![crossing(block).to_php(), parent];
        match hooks::apply_filters_taking_any("pre_render_block", Value::Null, parsed) {
            Value::Null => None,
            answer => Some(answer.to_php_string()),
        }
    }

    /// The block type an extension registered as `name`, found once for the
    /// render.
    pub(crate) fn ext_type(&mut self, name: &str) -> Option<Rc<ExtType>> {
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
                 skips_inner,
             }| {
                let block = crate::supports::registered_type(&filtered_metadata(metadata));
                let assets = hooks::block_assets(&name).unwrap_or_default();
                Rc::new(ExtType {
                    name,
                    block,
                    dynamic,
                    skips_inner,
                    assets,
                })
            },
        );
        self.ext_types.insert(name.to_string(), made.clone());
        made
    }

    /// The type a block is registered as.
    pub(crate) fn type_of(&mut self, block: &Block) -> Option<AnyType> {
        let name = block.name.as_deref()?;
        match crate::registry::block_type(name) {
            Some(ty) => Some(AnyType::Core(ty)),
            None => self.ext_type(name).map(AnyType::Own),
        }
    }

    /// What an extension's block type enqueues once it has rendered, as
    /// `WP_Block::render()` does it.
    pub(crate) fn enqueue_ext_assets(&mut self, name: &str) {
        let Some(ty) = self.ext_type(name) else {
            return;
        };
        for handle in ty.assets.scripts.iter().chain(&ty.assets.view_scripts) {
            self.assets.enqueue_ext_script(handle);
        }
        for id in &ty.assets.modules {
            self.assets.enqueue_module(id);
        }
        for handle in ty.assets.styles.iter().chain(&ty.assets.view_styles) {
            self.enqueue_style(handle);
        }
    }

    /// Whether an extension has a `render_block_context` callback, asked
    /// once for the render.
    pub(crate) fn context_filtered(&mut self) -> bool {
        *self
            .context_filter
            .get_or_insert_with(|| hooks::has_filter("render_block_context"))
    }

    /// The entries of `provided` the blocks here have: from the item or the
    /// root block they are in.
    fn in_reach(&self) -> &[(String, Value)] {
        let from = self.item_from.max(self.root_from).unwrap_or_default();
        self.provided.get(from..).unwrap_or_default()
    }

    /// `$name` of the context the blocks around provide, the nearest's.
    fn provided_value(&self, name: &str) -> Option<&Value> {
        let mut near = self.in_reach().iter().rev();
        near.find(|(given, _)| given == name).map(|(_, v)| v)
    }

    /// Adds what a block of type `ty` provides its inner blocks.
    pub(crate) fn provide(&mut self, ty: &BlockType, attributes: &Value) {
        for (name, attribute) in &ty.provides_context {
            if let Some(value) = attributes.get_str(attribute) {
                self.provided.push((name.clone(), value.clone()));
            }
        }
    }

    /// Reads the query the context gives `block`, one of the query loop's:
    /// `core/query`'s or that of an extension's block.
    pub(crate) fn read_query(&mut self, block: &Block) {
        let set = |name| self.provided_value(name).filter(|v| **v != Value::Null);
        let mut query = QueryContext {
            id: set("queryId").cloned(),
            query: set("query").cloned().unwrap_or(Value::Null),
            display_layout: set("displayLayout").cloned(),
            enhanced_pagination: set("enhancedPagination").is_some_and(|v| !v.is_empty()),
            block: None,
        };
        if hooks::has_filter(QUERY_VARS) {
            query.block = Some(self.block_arg(block));
        }
        self.context.query = Some(query);
    }

    /// The `$block` a filter is handed for a block of core.
    fn block_arg(&mut self, block: &Block) -> Value {
        let name = block.name.clone().unwrap_or_default();
        let context = match &self.filtered {
            Some(context) => context.clone(),
            None => {
                let uses = self.uses_of(block);
                self.own_context(&uses)
            }
        };
        let attributes = prepared(&name, block.attrs.as_deref().unwrap_or_default());
        wp_block(&name, attributes, context, block)
    }

    /// `$block->context` of a block no filter answered for.
    fn own_context(&self, uses: &[String]) -> Vec<(Key, Value)> {
        let mut context = self.block_context(uses);
        if self.in_item() {
            self.with_post(&mut context);
        }
        context
    }

    /// The context blocks below this point can read, by name: the post, then
    /// what the blocks around provide.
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
            if !self.hidden.contains(&"postId") {
                put("postId", Value::Int(i64::try_from(id).unwrap_or_default()));
            }
            let post = self.context.site.post(id);
            if let (Some(post), false) = (post, self.hidden.contains(&"postType")) {
                put("postType", text(&post.post_type));
            }
        }
        for (name, value) in self.in_reach() {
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
    /// $parent_block )` of a block, its parent given by its name and
    /// attributes.
    fn filter_context(&mut self, context: Vec<(Key, Value)>, block: &Block) -> Vec<(Key, Value)> {
        let parent = parent_value(self.block_parents.last());
        let parsed = crossing(block).to_php();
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

    /// The `uses_context` of a block's type.
    fn uses_of(&mut self, block: &Block) -> Vec<String> {
        let ty = self.type_of(block);
        ty.map(|ty| ty.uses_context.clone()).unwrap_or_default()
    }

    /// Whether a block is rendered in an item of a post template, whose
    /// filter of `render_block_context` sets `postType` and `postId` of each
    /// block's context while the item renders.
    fn in_item(&self) -> bool {
        self.item_from.is_some()
    }

    /// What `render_block_context` is handed for `block`, as `WP_Block` has
    /// it: a root block's default context, `postId` and `postType`; an inner
    /// block's own `$context`, the keys it uses of what its ancestors
    /// provide, but for a child of a post template's item, which core gives
    /// the post's type and ID besides.
    fn filter_input(&self, uses: &[String]) -> Vec<(Key, Value)> {
        if self.block_parents.is_empty() {
            return self.available_context();
        }
        let mut input = self.block_context(uses);
        if self.in_item() {
            self.with_post(&mut input);
        }
        input
    }

    /// `postType` and `postId` of the item's post, as the post template's
    /// filter sets them, `postType` first.
    fn with_post(&self, context: &mut Vec<(Key, Value)>) {
        let id = self.context.post_id.unwrap_or_default();
        let post_type = self.context.site.post(id).map(|post| text(&post.post_type));
        let id = Value::Int(i64::try_from(id).unwrap_or_default());
        for (name, value) in [("postType", post_type), ("postId", Some(id))] {
            let Some(value) = value else {
                continue;
            };
            match context.iter_mut().find(|(k, _)| *k == key(name)) {
                Some((_, old)) => *old = value,
                None => context.push((key(name), value)),
            }
        }
    }

    /// `render_block()` of a block with an extension filtering
    /// `render_block_context`. A root block is handed `postId` and
    /// `postType`, an inner block its own context; the answer is the
    /// block's context, and what the blocks below it have available, with
    /// the keys the block uses restored where the filter took them out.
    pub(crate) fn render_filtered(&mut self, block: &Block) -> Vec<u8> {
        let uses = self.uses_of(block);
        let root = self.block_parents.is_empty();
        let input = self.filter_input(&uses);
        let answered = self.filter_context(input, block);
        // What the ancestors provide, which a root block has none of; the
        // blocks of a post template's item start from nothing.
        let parent = if root {
            Vec::new()
        } else {
            self.available_context()
        };
        let provided = self.provided.len();
        let outer = self.context.post_id;
        let hidden = self.hidden.len();
        if root {
            // A root block's answer is all the blocks below it have.
            for name in ["postId", "postType"] {
                if context_value(&answered, name).is_none() {
                    self.hidden.push(name);
                }
            }
        }
        for (name, value) in &answered {
            if let Key::String(name) = name {
                self.provided
                    .push((String::from_utf8_lossy(name).into_owned(), value.clone()));
            }
        }
        if let Some(Value::Int(id)) = context_value(&answered, "postId") {
            // Another post only as far as the visitor may read it.
            let id = u64::try_from(*id).ok();
            self.context.post_id = id.filter(|id| self.may_show(*id)).or(outer);
        }
        let mut context: Vec<(Key, Value)> = if root { Vec::new() } else { answered.clone() };
        // `refresh_context_dependents()`: what the block uses, of what its
        // ancestors provide as the answer overrides it.
        for used in &uses {
            let found = context_value(&answered, used).or_else(|| context_value(&parent, used));
            if let Some(value) = found.cloned() {
                match context.iter_mut().find(|(k, _)| *k == key(used)) {
                    Some((_, old)) => *old = value,
                    None => context.push((key(used), value)),
                }
            }
        }
        self.filtered = Some(context);
        // The attributes go to the filters of the block's children unless the
        // block weighs more than a block may when it crosses.
        self.block_parents.push(parent_entry(block));
        let html = self.render_block(block);
        self.block_parents.pop();
        self.filtered = None;
        self.context.post_id = outer;
        self.provided.truncate(provided);
        self.hidden.truncate(hidden);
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
            None => self.own_context(&ty.block.uses_context),
        };
        let skipped = ty.dynamic && ty.skips_inner;
        let content = if skipped {
            Vec::new()
        } else {
            let before = self.provided.len();
            self.provide(&ty.block, &attributes);
            let content = self.saved_markup(block);
            self.provided.truncate(before);
            content
        };
        if !ty.dynamic {
            return Some(content);
        }
        let arg = wp_block(&ty.name, attributes.clone(), context, block);
        let args = [attributes, Value::String(content), arg];
        let answer =
            crate::supports::rendering((&ty.name, &ty.block), parsed, self.own_styles(), || {
                hooks::render_block(&ty.name, args)
            });
        // What the callback asked to have rendered comes before its answer.
        let mut html = self.composed(block, hooks::block_pieces());
        html.extend(answer.map(|html| html.to_php_string()).unwrap_or_default());
        Some(html)
    }

    /// `render_block_data` with an extension filtering it, core's callbacks
    /// at priority 10: the block it leaves, none for the block as it was. An
    /// inner block keeps its name, as its `WP_Block` keeps its type.
    pub(crate) fn filter_data(&mut self, block: &Block) -> Option<Block> {
        let given = crossing(block).to_php();
        let parent = self.pre_parents.last();
        let inner = parent.is_some();
        let args = vec![given.clone(), parent_value(parent)];
        let block_of = |value: &Value| {
            from_php(value).map(|mut changed| {
                if inner {
                    changed.name.clone_from(&block.name);
                }
                // The callbacks were not handed the inner blocks of a heavy one.
                if heavy(block) {
                    changed.inner_blocks.clone_from(&block.inner_blocks);
                }
                changed
            })
        };
        let core = |value: Value| {
            let changed = (value != given).then(|| block_of(&value)).flatten();
            match self.core_data(changed.as_ref().unwrap_or(block)) {
                Some(changed) => crossing(&changed).to_php(),
                None => value,
            }
        };
        let answer = hooks::apply_filters_among_with(
            "render_block_data",
            given.clone(),
            || args,
            vec![(10, Box::new(core))],
        );
        (answer != given).then(|| block_of(&answer)).flatten()
    }
}

#[cfg(test)]
mod tests;
