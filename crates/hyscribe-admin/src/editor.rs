// SPDX-License-Identifier: AGPL-3.0-or-later

//! `post-new.php` and `post.php?action=edit` for posts, pages and the
//! types extensions register: the refusals `admin.php` and the screens
//! make, the editor each opens, and the pieces of the block editor's page
//! (`edit-form-blocks.php`) that need no REST response. The page itself
//! waits on its preloads.

pub(crate) mod assets;
pub mod blocks;
pub(crate) mod boxes;
pub mod form;
pub mod page;
pub mod settings;
pub mod variations;

use hyscribe_auth::caps::post_type_exists;
use hyscribe_model::hooks;
use hyscribe_phpser::Value;

use crate::admin_bar::BarSite;
use crate::media::attachment::{AttachmentArgs, AttachmentSite};
use crate::menu::{Look, Screen, admin_menu};
use crate::own_types::OwnType;
use crate::page::query_strings;
use crate::posts::{Answer, PostsSite, lock_holder};

/// The post an editor's page is of, once PHP's refusals pass.
#[derive(Debug, PartialEq)]
pub enum Target {
    /// `post-new.php`'s new post of a type.
    New(String),
    /// `post.php?action=edit`'s post.
    Edit(Box<hyscribe_model::Post>),
}

/// The editor a post opens in.
#[derive(Debug, PartialEq)]
pub enum Opens {
    /// The block editor, `edit-form-blocks.php`.
    Blocks(Target),
    /// The classic editor, `edit-form-advanced.php`.
    Classic(Target),
}

/// The arguments the Classic Editor plugin adds to its links, which core
/// reads nothing of.
pub(crate) const CLASSIC_EDITOR: [&str; 2] = ["classic-editor", "classic-editor__forget"];

/// The editor's page `post-new.php` or `post.php` (`screen`) with `query`
/// asks for: `None` for a refusal or what is not ported.
pub fn target(site: &dyn AttachmentSite, screen: &str, query: &str) -> Option<Opens> {
    if screen == "post-new.php" {
        if post_new(site, query).is_some() {
            return None;
        }
        // `post_new()` passes other arguments unchecked, as not ported.
        let mut kind = "post".to_string();
        for (key, value) in query_strings(query)? {
            match key.as_str() {
                "post_type" => kind = value,
                _ if CLASSIC_EDITOR.contains(&key.as_str()) => {}
                _ => return None,
            }
        }
        return Some(match block_editor(site, &kind, 0)? {
            true => Opens::Blocks(Target::New(kind)),
            false => Opens::Classic(Target::New(kind)),
        });
    }
    let args = AttachmentArgs::parse(query, None)?;
    let id = Value::String(args.post.into_bytes()).to_int();
    let post = u64::try_from(id).ok().and_then(|id| site.post(id))?;
    if !site.can_post("edit_post", &post) || post.status == "trash" {
        return None;
    }
    if !block_editor(site, &post.post_type, post.id)? {
        return Some(Opens::Classic(Target::Edit(Box::new(post))));
    }
    // Not ported: the notices the block editor takes no arguments for, and
    // PHP's locked dialog while another user's lock is fresh.
    let plain = args.message.is_none() && args.revision.is_none();
    (plain && lock_holder(site, &post).is_none())
        .then(|| Opens::Blocks(Target::Edit(Box::new(post))))
}

/// Whether `post.php` and `post-new.php` show the block editor for the post
/// `id` (none yet for a new one) of `kind`, or the classic one, as the type
/// and an extension's filters leave it. `None` for what is not ported: a
/// `replace_editor` true, which leaves the screen to the extension, and the
/// block editor of a type without REST items or `editor`, or whose new posts
/// start with a `template`.
fn block_editor(site: &dyn PostsSite, kind: &str, id: u64) -> Option<bool> {
    let own = site.own_types();
    let own: Option<&OwnType> = own.iter().find(|own| own.name == kind && own.show_ui);
    if own.is_none() && !["post", "page"].contains(&kind) || replaced(id) {
        return None;
    }
    let supported = own.is_none_or(OwnType::block_editor);
    let by_type = if supported {
        by_post_type(kind)
    } else {
        Value::Bool(false)
    };
    let post = Value::Int(i64::try_from(id).unwrap_or_default());
    let by_post =
        hooks::apply_filters_taking_any("use_block_editor_for_post", by_type, || vec![post]);
    if by_post.is_empty() {
        return Some(false);
    }
    (supported && own.is_none_or(|own| !own.template)).then_some(true)
}

/// Whether an extension's `replace_editor` filter takes the editor of the
/// post `id`, which leaves `use_block_editor_for_post()` unasked.
pub fn replaced(id: u64) -> bool {
    let post = Value::Int(i64::try_from(id).unwrap_or_default());
    let taken =
        hooks::apply_filters_taking_any("replace_editor", Value::Bool(false), || vec![post]);
    taken == Value::Bool(true)
}

/// `use_block_editor_for_post_type()` of a type that supports it: the filter's
/// answer, true when no extension changes it.
fn by_post_type(kind: &str) -> Value {
    let kind = Value::String(kind.as_bytes().to_vec());
    hooks::apply_filters_taking_any("use_block_editor_for_post_type", Value::Bool(true), || {
        vec![kind]
    })
}

/// Whether the block editor is a post type's editor, as the Quick Draft
/// form asks before it wraps its content in a paragraph block.
pub fn use_block_editor_for_post_type(kind: &str) -> bool {
    !by_post_type(kind).is_empty()
}

/// `post-new.php` with the query `query`: the redirect of attachments to Add
/// New Media and PHP's refusals; `None` for the editor's page, core's other
/// post types and arguments not ported.
pub fn post_new(site: &dyn PostsSite, query: &str) -> Option<Answer> {
    let mut post_type = "post".to_string();
    for (key, value) in query_strings(query)? {
        match key.as_str() {
            "post_type" => post_type = value,
            _ if CLASSIC_EDITOR.contains(&key.as_str()) => {}
            _ => return None,
        }
    }
    let own = site.own_types();
    let own = own.iter().find(|own| own.name == post_type);
    let ported = ["post", "page", "attachment"].contains(&post_type.as_str()) || own.is_some();
    if !ported && post_type_exists(&post_type) {
        return None;
    }
    // `admin.php` checks access before the screen runs, with the type when
    // it exists.
    let screen = Screen {
        pagenow: "post-new.php",
        typenow: if ported { &post_type } else { "" },
        taxonomy: "",
        parent_file: None,
        submenu_file: None,
        plugin_page: None,
    };
    // The theme changes the Appearance menu only, not this screen's access.
    if admin_menu(site, &screen, Look::Block, "").is_none() {
        return Some(Answer::from_page(None));
    }
    let cap = match (own, post_type.as_str()) {
        (Some(own), _) if own.show_ui => own.cap("create_posts"),
        (None, "post") => "edit_posts".into(),
        (None, "page") => "edit_pages".into(),
        (None, "attachment") => {
            let to = BarSite::admin_url(site, "media-new.php");
            return Some(Answer::Redirect(to));
        }
        _ => return Some(Answer::Died("Invalid post type.")),
    };
    if !site.can(&cap) {
        return Some(Answer::Denied(
            "<h1>You need a higher level of permission.</h1><p>Sorry, you are not allowed to create posts as this user.</p>",
        ));
    }
    None
}

#[cfg(test)]
pub(crate) mod pieces_tests;
#[cfg(test)]
mod tests;
