// SPDX-License-Identifier: AGPL-3.0-or-later

//! The registries the block and site editors read: the block types, the
//! block patterns and their categories, the theme's global styles, and the
//! themes. What core and the theme register is exported by
//! `reference/rest/registered.php`; the active theme's data is its
//! `Theme::registered`.

mod block_types;
pub(crate) mod global_styles;
pub(crate) mod patterns;
pub(crate) mod themes;

use hyscribe_render::registry::{core_registered as core, registered_blocks};

use crate::Endpoint;

/// The endpoints of the route `regex`, if ported here.
pub(crate) fn endpoints(regex: &str) -> Option<Vec<Endpoint>> {
    block_types::endpoints(regex)
        .or_else(|| global_styles::endpoints(regex))
        .or_else(|| patterns::endpoints(regex))
        .or_else(|| themes::endpoints(regex))
}

/// Whether the registered block has a render callback.
pub(crate) fn is_dynamic(name: &str) -> bool {
    registered_blocks(Some(name.as_bytes())).any(|block| block.is_dynamic())
}

#[cfg(test)]
mod tests;
