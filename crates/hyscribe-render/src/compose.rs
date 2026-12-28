// SPDX-License-Identifier: AGPL-3.0-or-later

//! What an extension's block has the host render once its callback is done:
//! its inner blocks for each item of a list, as `new WP_Block( $parsed,
//! $context )` renders them in `render_block_core_post_template()`, and
//! `do_blocks()` of a text of its own. The callback never waits for a
//! block, so the two cannot call each other without end.

use hyscribe_model::hooks::BlockPiece;
use hyscribe_phpser::{Key, Value, absint, lookup};

use crate::attachment::post_status;
use crate::blocks::Block;
use crate::shortcodes::ShortcodeBounds;
use crate::template::Renderer;

/// How many blocks compose inside one another.
const MAX_NESTED: usize = 8;

/// The blocks, items and texts rendered for compositions in one rendering.
const MAX_BLOCKS: usize = 10_000;

/// The bytes compositions print in one rendering.
const MAX_BYTES: usize = 8 << 20;

/// The name of the block an item renders as: no block type has it, so no
/// block support applies to the item.
const ITEM: &str = "core/null";

/// What is left of the bounds of a rendering.
pub(crate) struct Composing {
    nested: usize,
    blocks: usize,
    bytes: usize,
}

impl Default for Composing {
    fn default() -> Composing {
        Composing {
            nested: 0,
            blocks: MAX_BLOCKS,
            bytes: MAX_BYTES,
        }
    }
}

impl Composing {
    /// Counts a block about to render: whether it may, as every block
    /// outside a composition does.
    pub(crate) fn block(&mut self) -> bool {
        if self.nested == 0 {
            return true;
        }
        let left = self.blocks.checked_sub(1);
        self.blocks = left.unwrap_or_default();
        left.is_some()
    }
}

/// `block` as each of its items renders: under a name no type is registered
/// with, so without block supports.
pub(crate) fn item_of(block: &Block) -> Block {
    Block {
        name: Some(ITEM.into()),
        ..block.clone()
    }
}

impl Renderer<'_> {
    /// `do_blocks( $content )` within `bounds` and those of a composition, or
    /// which of them it passed.
    pub(crate) fn do_blocks_within(
        &mut self,
        content: &[u8],
        bounds: ShortcodeBounds,
    ) -> Result<Vec<u8>, &'static str> {
        self.shortcode_bounds = Some(bounds);
        self.composing.nested += 1;
        let html = self.render_top_level(content);
        self.composing.nested -= 1;
        match self.shortcode_bounds.take() {
            _ if self.composing.blocks == 0 || html.len() > bounds.room => {
                Err("the blocks made too much")
            }
            Some(left) if left.late() => Err("the blocks ran past the call's time"),
            _ => Ok(html),
        }
    }

    /// The markup of `pieces` for `block`; past a bound the rest prints
    /// nothing.
    pub(crate) fn composed(&mut self, block: &Block, pieces: Vec<BlockPiece>) -> Vec<u8> {
        let mut out = Vec::new();
        if pieces.is_empty() || self.composing.nested == MAX_NESTED {
            return out;
        }
        let item = item_of(block);
        self.composing.nested += 1;
        for piece in pieces {
            // An item and a text count too, as they may hold no block.
            let counted = matches!(piece, BlockPiece::Html(_)) || self.composing.block();
            if !counted || self.composing.bytes == 0 || self.context.site.out_of_time() {
                break;
            }
            let html = match piece {
                BlockPiece::Html(html) => html,
                BlockPiece::Inner(context) => self.item(&item, context),
                BlockPiece::Blocks(text) => self.render_top_level(&text),
            };
            let Some(left) = self.composing.bytes.checked_sub(html.len()) else {
                self.composing.bytes = 0;
                break;
            };
            self.composing.bytes = left;
            out.extend(html);
        }
        self.composing.nested -= 1;
        out
    }

    /// `( new WP_Block( $item, $context ) )->render( array( 'dynamic' =>
    /// false ) )` with the post of `postId` as the global one: nothing for a
    /// post the visitor may not read.
    fn item(&mut self, item: &Block, context: Vec<(Key, Value)>) -> Vec<u8> {
        let post = lookup(&context, "postId").map(absint);
        if post.is_some_and(|id| !self.may_show(id)) {
            return Vec::new();
        }
        let provided = self.provided.len();
        let hidden = self.hidden.len();
        let missing = ["postId", "postType"];
        let missing = missing
            .into_iter()
            .filter(|n| lookup(&context, n).is_none());
        self.hidden.extend(missing);
        let named = context.into_iter().filter_map(|(name, value)| match name {
            Key::String(name) => Some((String::from_utf8_lossy(&name).into_owned(), value)),
            Key::Int(_) => None,
        });
        self.provided.extend(named);
        let root = self.root_from.replace(provided);
        let in_item = self.item_from.take();
        let outer = self.context.post_id;
        self.context.post_id = post.or(outer);
        let parent = (ITEM.to_string(), item.attrs.clone().unwrap_or_default());
        let parents = std::mem::replace(&mut self.block_parents, vec![parent.clone()]);
        let pre = std::mem::replace(&mut self.pre_parents, vec![parent]);
        let html =
            crate::global::publishing(self.global(), || self.dequeuing(|r| r.render_item(item)));
        self.pre_parents = pre;
        self.block_parents = parents;
        self.context.post_id = outer;
        self.item_from = in_item;
        self.root_from = root;
        self.provided.truncate(provided);
        self.hidden.truncate(hidden);
        html
    }

    /// `WP_Block::render( array( 'dynamic' => false ) )` of an item: it has no
    /// parent, so no `parentLayout` either.
    pub(crate) fn render_item(&mut self, item: &Block) -> Vec<u8> {
        let html = self.saved_markup(item);
        let layout = self.parent_layout.take();
        let html = self.output_filtered(item, html);
        self.parent_layout = layout;
        html
    }

    /// Whether the visitor may see the post `id`: it is published and of a
    /// type with pages, or theirs to read.
    pub(crate) fn may_show(&self, id: u64) -> bool {
        let site = self.context.site;
        let Some(post) = site.post(id) else {
            return false;
        };
        let name = post.post_type.as_str();
        let mut own = site.post_types().iter();
        let viewable = ["post", "page", "attachment"].contains(&name)
            || own.any(|kind| kind.name == name && kind.viewable());
        viewable && post_status(site, &post) == "publish" || site.can_read_post(id)
    }
}

#[cfg(test)]
mod tests;
