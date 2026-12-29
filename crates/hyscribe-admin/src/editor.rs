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
use hyscribe_kses::esc_html;
use hyscribe_model::{Post, hooks};
use hyscribe_phpser::Value;

use crate::admin_bar::BarSite;
use crate::media::attachment::{AttachmentArgs, AttachmentSite};
use crate::menu::{Look, Screen, admin_menu};
use crate::own_types::OwnType;
use crate::page::query_strings;
use crate::posts::{Answer, PostsSite};

/// The post an editor's page is of, once PHP's refusals pass.
#[derive(Debug, PartialEq)]
pub enum Target {
    /// `post-new.php`'s new post of a type.
    New(String),
    /// `post.php?action=edit`'s post.
    Edit(Box<Post>),
}

/// The editor a post opens in.
#[derive(Debug, PartialEq)]
pub enum Opens {
    /// The block editor, `edit-form-blocks.php`.
    Blocks(Target),
    /// The classic editor, `edit-form-advanced.php`.
    Classic(Target),
}

/// The arguments WordPress reads on every admin screen, or on this one, whose
/// answers `post-new.php` has none of here. It ignores every other.
const UNPORTED: [&str; 14] = [
    "_wp_http_referer",
    "_wp_original_http_referer",
    "action",
    "customize_changeset_uuid",
    "customize_theme",
    "default_password_nag",
    "import",
    "meta-box-loader",
    "noheader",
    "page",
    "post",
    "taxonomy",
    "wp_customize",
    "wp_scrape_key",
];

/// What `post-new.php` reads of its query.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct NewPostArgs {
    /// `post_type`, `post` when not given.
    pub post_type: String,
    /// `message`, a notice the classic editor shows.
    pub message: Option<String>,
    /// `revision`, the one its notice names.
    pub revision: Option<String>,
    /// `esc_html()` of `post_title`, `content` and `excerpt`.
    fields: [Vec<u8>; 3],
}

impl NewPostArgs {
    /// Those of `query`: `None` where it has a list or an argument of
    /// [`UNPORTED`].
    pub fn parse(query: &str) -> Option<NewPostArgs> {
        let mut args = NewPostArgs {
            post_type: "post".into(),
            ..NewPostArgs::default()
        };
        let [title, content, excerpt] = &mut args.fields;
        for (key, value) in query_strings(query)? {
            let field = match key.as_str() {
                "post_title" => &mut *title,
                "content" => &mut *content,
                "excerpt" => &mut *excerpt,
                "post_type" => {
                    args.post_type = value;
                    continue;
                }
                "message" => {
                    args.message = Some(value);
                    continue;
                }
                "revision" => {
                    args.revision = Some(value);
                    continue;
                }
                key if UNPORTED.contains(&key) => return None,
                _ => continue,
            };
            // `! empty()`: a lone 0 is no text.
            if value != "0" {
                *field = esc_html(value.as_bytes()).into_bytes();
            }
        }
        Some(args)
    }

    /// `get_default_post_to_edit()`'s `post`, whose row is stored without
    /// these.
    pub fn fill(&self, post: &mut Post) {
        [post.title, post.content, post.excerpt] = self.fields.clone();
    }
}

/// The editor's page `post-new.php` or `post.php` (`screen`) with `query`
/// asks for: `None` for a refusal or what is not ported.
pub fn target(site: &dyn AttachmentSite, screen: &str, query: &str) -> Option<Opens> {
    if screen == "post-new.php" {
        let args = NewPostArgs::parse(query)?;
        if post_new(site, &args).is_some() {
            return None;
        }
        let kind = args.post_type;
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
    // The block editor shows no notice of the `message` an action sends back.
    Some(Opens::Blocks(Target::Edit(Box::new(post))))
}

/// Whether `post.php` and `post-new.php` show the block editor for the post
/// `id` (none yet for a new one) of `kind`, or the classic one, as the type
/// and an extension's filters leave it. `None` for what is not ported: a
/// `replace_editor` true, which leaves the screen to the extension.
pub(crate) fn block_editor(site: &dyn PostsSite, kind: &str, id: u64) -> Option<bool> {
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
    Some(!by_post.is_empty())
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

/// `post-new.php` with `args`: the redirect of attachments to Add
/// New Media and PHP's refusals; `None` for the editor's page and core's
/// other post types.
pub fn post_new(site: &dyn PostsSite, args: &NewPostArgs) -> Option<Answer> {
    let post_type = args.post_type.clone();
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
