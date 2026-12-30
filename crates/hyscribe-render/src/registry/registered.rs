// SPDX-License-Identifier: AGPL-3.0-or-later

//! The block types extensions register with `register_block_type()`, as
//! `WP_Block_Type_Registry` holds them after core's: what the block types
//! route, the block renderer and the editors read.

use hyscribe_model::hooks::{self, ExtBlock};
use hyscribe_phpser::{Key, Value};

use super::block_type;
use crate::ext_blocks::filtered_metadata;
use crate::supports::registered_type;

/// A block type of an extension.
pub struct ExtensionBlock {
    /// `namespace/name`.
    pub name: String,
    /// Whether it has a render callback.
    pub dynamic: bool,
    /// `get_attributes()`: the schemas of its `block.json` and those block
    /// supports add.
    pub attributes: Vec<(Key, Value)>,
    fields: Value,
}

impl ExtensionBlock {
    /// The fields of `prepare_item_for_response()` in its order, a property
    /// not set left `null` for the route's defaults to fill. No handle of a
    /// script or style: the host does not register those of a `block.json`.
    pub fn fields(&self) -> &Value {
        &self.fields
    }
}

/// The extensions' block types in the order they were registered. A name in
/// core's namespace is never an extension's, and a disabled extension has
/// none.
pub fn extension_blocks() -> impl Iterator<Item = ExtensionBlock> {
    let names = hooks::block_names();
    names.into_iter().filter_map(|name| extension_block(&name))
}

/// The block type an extension registered as `name`.
pub fn extension_block(name: &str) -> Option<ExtensionBlock> {
    if name.starts_with("core/") || block_type(name).is_some() {
        return None;
    }
    hooks::block_type(name).map(prepared)
}

fn text(s: &str) -> Value {
    Value::String(s.as_bytes().to_vec())
}

fn prepared(block: ExtBlock) -> ExtensionBlock {
    let name = block.name;
    let metadata = filtered_metadata(block.metadata);
    let ty = registered_type(&metadata);
    let hooked = hooks::hook_positions(&name, &metadata)
        .map(|(anchor, position)| (Key::String(anchor.as_bytes().to_vec()), text(position)));
    let get = |key| {
        metadata
            .get_str(key)
            .filter(|v| **v != Value::Null)
            .cloned()
    };
    let optional = |key| get(key).unwrap_or_default();
    let list = |key| get(key).unwrap_or_else(|| Value::Array(Vec::new()));
    let none = || Value::Array(Vec::new());
    let variations = get("variations").filter(|v| v.as_array().is_some());
    let fields = vec![
        ("attributes", Value::Array(ty.attributes.clone())),
        ("is_dynamic", Value::Bool(block.dynamic)),
        ("api_version", get("apiVersion").unwrap_or(Value::Int(1))),
        ("name", text(&name)),
        ("title", get("title").unwrap_or_else(|| text(""))),
        (
            "description",
            get("description").unwrap_or_else(|| text("")),
        ),
        ("icon", optional("icon")),
        ("category", optional("category")),
        ("keywords", list("keywords")),
        ("parent", optional("parent")),
        ("ancestor", optional("ancestor")),
        ("allowed_blocks", optional("allowedBlocks")),
        ("provides_context", optional("providesContext")),
        ("uses_context", list("usesContext")),
        ("selectors", list("selectors")),
        ("supports", ty.supports),
        ("styles", list("styles")),
        // The metadata's textdomain is for translation only.
        ("textdomain", Value::Null),
        ("example", optional("example")),
        ("editor_script_handles", none()),
        ("script_handles", none()),
        ("view_script_handles", none()),
        ("view_script_module_ids", none()),
        ("editor_style_handles", none()),
        ("style_handles", none()),
        ("view_style_handles", none()),
        ("variations", variations.unwrap_or_else(none)),
        ("block_hooks", Value::Array(hooked.collect())),
        ("editor_script", Value::Null),
        ("script", Value::Null),
        ("view_script", Value::Null),
        ("editor_style", Value::Null),
        ("style", Value::Null),
    ];
    let fields = fields
        .into_iter()
        .map(|(key, value)| (Key::String(key.as_bytes().to_vec()), value));
    ExtensionBlock {
        name,
        dynamic: block.dynamic,
        attributes: ty.attributes,
        fields: Value::Array(fields.collect()),
    }
}

#[cfg(test)]
mod tests;
