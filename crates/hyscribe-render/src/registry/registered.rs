// SPDX-License-Identifier: AGPL-3.0-or-later

//! `WP_Block_Type_Registry` as the REST controllers and editors read it.

use std::borrow::Cow;
use std::sync::OnceLock;

use hyscribe_model::hooks::{self, ExtBlock};
use hyscribe_phpser::{Key, Value, json_decode};

use super::block_type;
use crate::ext_blocks::filtered_metadata;
use crate::pages::named;
use crate::supports::registered_type;

/// A list exported by `reference/rest/registered.php`.
pub fn core_registered(name: &str) -> &'static [(Key, Value)] {
    const CORE: &[u8] = include_bytes!("../../../../wordpress/wp-includes/rest-registered.json");
    static DATA: OnceLock<Value> = OnceLock::new();
    let data = DATA.get_or_init(|| json_decode(CORE).unwrap_or_default());
    let list = data.get_str(name).and_then(Value::as_array);
    list.unwrap_or_default()
}

/// A block in registration order. Only the editors and the types route
/// need its asset handles, so a preview can check permissions without them.
pub enum RegisteredBlock {
    /// Fields from the core registry.
    Core(&'static Value),
    /// A registration in the active request.
    Extension(ExtBlock),
}

/// All registered types, or just `only`. Core owns its names even if an
/// extension has tried to register the same name.
pub fn registered_blocks(only: Option<&[u8]>) -> impl Iterator<Item = RegisteredBlock> + '_ {
    let core = core_registered("block_types")
        .iter()
        .filter_map(move |(_, block)| {
            let entry = RegisteredBlock::Core(block);
            only.is_none_or(|name| entry.name() == name)
                .then_some(entry)
        });
    let own = only
        .is_none()
        .then(hooks::block_names)
        .into_iter()
        .flatten();
    let one = only.and_then(|name| std::str::from_utf8(name).ok());
    let find = |name: &str| hooks::block_type(name).filter(|_| block_type(name).is_none());
    let own = own.filter_map(move |name| find(&name));
    let single = one.into_iter().filter_map(find);
    core.chain(own.chain(single).map(RegisteredBlock::Extension))
}

impl RegisteredBlock {
    /// The registry key, before preparing the block's fields.
    pub fn name(&self) -> &[u8] {
        match self {
            Self::Core(block) => block
                .get_str("name")
                .and_then(Value::as_bytes)
                .unwrap_or_default(),
            Self::Extension(block) => block.name.as_bytes(),
        }
    }

    /// `WP_Block_Type::is_dynamic()`.
    pub fn is_dynamic(&self) -> bool {
        match self {
            Self::Core(block) => block.get_str("is_dynamic") == Some(&Value::Bool(true)),
            Self::Extension(block) => block.dynamic,
        }
    }

    /// `get_attributes()`, including the schemas added by block supports.
    pub fn attributes(self) -> Value {
        match self {
            Self::Core(block) => block.get_str("attributes").cloned().unwrap_or_default(),
            Self::Extension(block) => {
                let metadata = filtered_metadata(block.metadata);
                Value::Array(registered_type(&metadata).attributes)
            }
        }
    }

    /// The fields in `prepare_item_for_response()` order. Unset properties
    /// stay null until REST applies its defaults, so editors can omit them.
    pub fn fields(self) -> Cow<'static, Value> {
        match self {
            Self::Core(block) => Cow::Borrowed(block),
            Self::Extension(block) => Cow::Owned(fields(block)),
        }
    }
}

fn text(s: &str) -> Value {
    Value::String(s.as_bytes().to_vec())
}

fn handles(names: &[String]) -> Value {
    let names = names.iter().map(|s| text(s));
    Value::Array((0..).map(Key::Int).zip(names).collect())
}

fn first(names: &[String]) -> Value {
    names.first().map_or(Value::Null, |s| text(s))
}

fn fields(block: ExtBlock) -> Value {
    let name = &block.name;
    let metadata = filtered_metadata(block.metadata);
    let ty = registered_type(&metadata);
    let assets = hooks::block_assets(name).unwrap_or_default();
    let hooks = hooks::hook_positions(name, &metadata).map(|(anchor, pos)| (anchor, text(pos)));
    let get = |key| {
        metadata
            .get_str(key)
            .filter(|v| **v != Value::Null)
            .cloned()
    };
    let optional = |key| get(key).unwrap_or_default();
    let list = |key| get(key).unwrap_or_else(|| Value::Array(Vec::new()));
    let variations = get("variations").filter(|v| v.as_array().is_some());
    Value::Array(named(vec![
        ("attributes", Value::Array(ty.attributes)),
        ("is_dynamic", Value::Bool(block.dynamic)),
        ("api_version", get("apiVersion").unwrap_or(Value::Int(1))),
        ("name", text(name)),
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
        ("editor_script_handles", handles(&assets.editor_scripts)),
        ("script_handles", handles(&assets.scripts)),
        ("view_script_handles", handles(&assets.view_scripts)),
        ("view_script_module_ids", handles(&assets.modules)),
        ("editor_style_handles", handles(&assets.editor_styles)),
        ("style_handles", handles(&assets.styles)),
        ("view_style_handles", handles(&assets.view_styles)),
        (
            "variations",
            variations.unwrap_or_else(|| Value::Array(Vec::new())),
        ),
        ("block_hooks", Value::Array(named(hooks.collect()))),
        ("editor_script", first(&assets.editor_scripts)),
        ("script", first(&assets.scripts)),
        ("view_script", first(&assets.view_scripts)),
        ("editor_style", first(&assets.editor_styles)),
        ("style", first(&assets.styles)),
    ]))
}

#[cfg(test)]
mod tests;
