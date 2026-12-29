// SPDX-License-Identifier: AGPL-3.0-or-later

//! `set_current_screen()` as `admin.php` calls it: what `WP_Screen::get()`
//! makes of the request, before the `load-` action.

use hyscribe_auth::caps::{post_type_exists, taxonomy_cap};
use hyscribe_phpser::Value;

use crate::actions::Asked;
use crate::posts::PostsSite;

/// `$current_screen`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CurrentScreen {
    /// `id`: `edit-post`, `dashboard`.
    pub id: String,
    /// `base`: `edit`, `dashboard`.
    pub base: String,
    /// `action`: `add` on the screens that add, else empty.
    pub action: &'static str,
    /// `post_type`, empty for none.
    pub post_type: String,
    /// `taxonomy`, empty for none.
    pub taxonomy: String,
    /// `is_block_editor`.
    pub is_block_editor: bool,
}

/// The core types of the editors served whose editor is the block editor.
const BLOCK_EDITOR_TYPES: [&str; 2] = ["post", "page"];

fn use_block_editor(site: &dyn PostsSite, kind: &str) -> bool {
    let own = site.own_types();
    let own = own.iter().find(|own| own.name == kind);
    let supported = own.map_or(BLOCK_EDITOR_TYPES.contains(&kind), |own| own.block_editor());
    supported && crate::editor::use_block_editor_for_post_type(kind)
}

/// `$_REQUEST[ $name ]`, empty where `known` does not have it, as PHP's
/// `false` for a type or taxonomy that does not exist.
fn requested(asked: &Asked, name: &str, known: &dyn Fn(&str) -> bool) -> Option<String> {
    let value = asked.request(name)?;
    let value = value.as_bytes().map(String::from_utf8_lossy);
    let value = value.filter(|name| known(name));
    Some(value.map(String::from).unwrap_or_default())
}

/// The screen of the admin request whose `$hook_suffix` is `hook`: a file's
/// name, or the hook of an extension's page.
pub fn current_screen(site: &dyn PostsSite, hook: &str, asked: &Asked) -> CurrentScreen {
    let name = hook.strip_suffix(".php").unwrap_or(hook);
    let (base, action) = match name {
        "post-new" | "link-add" | "media-new" | "user-new" => {
            (name.strip_suffix("-new").unwrap_or("link"), "add")
        }
        "index" => ("dashboard", ""),
        name => (name, ""),
    };
    let mut kind = requested(asked, "post_type", &|name| {
        post_type_exists(name) || site.own_types().iter().any(|own| own.name == name)
    });
    let mut taxonomy = requested(asked, "taxonomy", &|name| {
        let own = || site.own_taxonomies().iter().any(|own| own.name == name);
        taxonomy_cap(name, "manage_terms").is_some() || own()
    });
    let mut is_block_editor = false;
    let id = match base {
        "post" => {
            let post = asked.get("post").or_else(|| asked.post("post_ID"));
            let post = post.map_or(0, Value::to_int);
            let found = u64::try_from(post).ok().filter(|post| *post != 0);
            let found = found.and_then(|post| site.post(post));
            // PHP tells the type of any post; here one that is not the user's
            // to edit is no post.
            if let Some(post) = found.filter(|post| site.can_post("edit_post", post)) {
                is_block_editor =
                    crate::editor::block_editor(site, &post.post_type, post.id).unwrap_or_default();
                kind = Some(post.post_type);
            }
            let kind = kind.get_or_insert_with(|| "post".into());
            if post == 0 {
                is_block_editor = use_block_editor(site, kind);
            }
            kind.clone()
        }
        "edit" => format!("edit-{}", kind.get_or_insert_with(|| "post".into())),
        "edit-tags" | "term" => {
            kind.get_or_insert_with(|| "post".into());
            format!("edit-{}", taxonomy.get_or_insert_with(|| "post_tag".into()))
        }
        "upload" => {
            kind = Some("attachment".into());
            base.into()
        }
        _ => base.into(),
    };
    CurrentScreen {
        id,
        base: base.into(),
        action,
        post_type: kind.unwrap_or_default(),
        taxonomy: taxonomy.unwrap_or_default(),
        is_block_editor,
    }
}

#[cfg(test)]
mod tests;
