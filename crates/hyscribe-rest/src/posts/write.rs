// SPDX-License-Identifier: AGPL-3.0-or-later

//! The posts controller's writes (MVP 4.3) for posts, pages, navigation
//! menus, synced patterns and the types extensions register: `create_item()`, `update_item()` and
//! `delete_item()`. A request whose checks pass gives the [`Plan`]
//! `hyscribe-http` writes in one action, then its answer is made from the
//! site as the write left it, as PHP prepares the post it has just written.
//! What is not ported answers 501 before anything is written: `meta` that PHP
//! refuses once the post is written,
//! pattern categories, a template that is a list, and content whose answer
//! would be 501.

use hyscribe_model::Post;
use hyscribe_phpser::{Key, Value, is_empty_string, lookup};
use hyscribe_render::attachment::{image_downsize, is_image, metadata};
use hyscribe_render::date::{Zone, format_unix, stored_unix};
use hyscribe_render::link::item_route;
use hyscribe_render::rest::Rendering;

use super::menu_write::{self, MenuSave};
use super::meta::MetaWrite;
use super::{Kind, get_post, is_sticky, prepare, render_request, set};
use crate::hooks::pre_insert;
use crate::request::{Arg, Invalid, Params};
use crate::response::{Response, RestError, object, text};
use crate::templates::Template;
use crate::{Context, schema};

/// What a create or update saves: `wp_insert_post()`'s fields where the
/// request gives them, and what the controller does after it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Save {
    /// The post to update, 0 to create one.
    pub id: u64,
    /// `post_type`.
    pub post_type: String,
    /// `post_title`.
    pub title: Option<Vec<u8>>,
    /// `post_content`.
    pub content: Option<Vec<u8>>,
    /// `post_excerpt`.
    pub excerpt: Option<Vec<u8>>,
    /// `post_status`.
    pub status: Option<String>,
    /// `post_date` and `post_date_gmt`, both empty to reset them.
    pub date: Option<(String, String)>,
    /// `edit_date`.
    pub edit_date: bool,
    /// `post_name`.
    pub slug: Option<Vec<u8>>,
    /// The parent `wp_unique_post_slug()` makes the slug unique under, as
    /// if published, where the controller does.
    pub unique_slug: Option<u64>,
    /// `post_author`.
    pub author: Option<u64>,
    /// `post_password`.
    pub password: Option<Vec<u8>>,
    /// `post_parent`.
    pub parent: Option<u64>,
    /// `menu_order`.
    pub menu_order: Option<i64>,
    /// `comment_status`.
    pub comment_status: Option<String>,
    /// `ping_status`.
    pub ping_status: Option<String>,
    /// After the save: `stick_post()` or `unstick_post()`.
    pub sticky: Option<bool>,
    /// After the save: `set_post_thumbnail()` of this image, or for 0
    /// `delete_post_thumbnail()`.
    pub thumbnail: Option<u64>,
    /// After the save: `set_post_format()`, the format's term slug, empty
    /// for none.
    pub format: Option<Vec<u8>>,
    /// After the save: `update_post_meta( $id, '_wp_page_template', $template )`.
    pub template: Option<Vec<u8>>,
    /// After the save: `wp_set_object_terms()` of these categories' IDs.
    pub categories: Option<Vec<u64>>,
    /// After the save: `wp_set_object_terms()` of these tags' IDs.
    pub tags: Option<Vec<u64>>,
    /// After the save: `wp_set_object_terms()` of these pattern categories' IDs.
    pub pattern_categories: Option<Vec<u64>>,
    /// After the save: `wp_set_object_terms()` of these terms' IDs in the
    /// taxonomies an extension registered, by name.
    pub registered_terms: Vec<(&'static str, Vec<u64>)>,
    /// After the terms: the meta `WP_REST_Meta_Fields::update_value()`
    /// updates, each key with its value.
    pub meta: Vec<(&'static str, Value)>,
    /// Before `meta`, what is written of the meta an extension registered.
    pub registered_meta: Vec<(String, MetaWrite)>,
    /// The error PHP answers once the post is written, for a meta refused.
    pub meta_error: Option<Response>,
    /// `tax_input`: a flat taxonomy's terms, by name, for
    /// `wp_set_post_terms()`.
    pub tax_input: Vec<(&'static str, Vec<u8>)>,
    /// `meta_input`, which `wp_insert_post()` updates.
    pub meta_input: Vec<(&'static str, Value)>,
    /// After the terms and meta, of an attachment: `update_post_meta( $id,
    /// '_wp_attachment_image_alt', $alt_text )`.
    pub alt_text: Option<Vec<u8>>,
}

/// What an upload to the media collection saves besides its file: the
/// attachment's fields the request gives.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Upload {
    /// `post_title`.
    pub title: Option<Vec<u8>>,
    /// `post_excerpt`, from `caption`.
    pub caption: Option<Vec<u8>>,
    /// `post_content`, from `description`.
    pub description: Option<Vec<u8>>,
    /// `_wp_attachment_image_alt`, from `alt_text`.
    pub alt_text: Option<Vec<u8>>,
    /// `post_parent`, from `post`.
    pub post: u64,
    /// The other fields `prepare_item_for_database()` takes, the meta an
    /// extension registered and the error PHP answers once they are written.
    pub save: Save,
    /// `featured_media`, and whether `set_post_thumbnail()` keeps it.
    pub featured_media: Option<(u64, bool)>,
    /// What `prepare_item_for_database()` refuses, which PHP answers only
    /// once the file is written and read.
    pub refused: Option<Outcome>,
    /// A `url` to sideload was given, which is not fetched.
    pub url: bool,
}

impl Upload {
    /// `handle_featured_media()` of the new attachment of type `mime`: the
    /// image to set, if any, or the error answered with the attachment kept.
    /// Audio and video alone support one.
    pub fn featured(&self, mime: &str) -> Result<Option<u64>, Response> {
        let refused = |code, message: &str| Err(invalid(code, message).into_response());
        let Some((image, shown)) = self.featured_media else {
            return Ok(None);
        };
        if !["audio/", "video/"]
            .iter()
            .any(|kind| mime.starts_with(kind))
        {
            let message = format!(
                "This site does not support post thumbnails on attachments with MIME type {mime}."
            );
            return refused("rest_no_featured_media", &message);
        }
        match image {
            0 => Ok(None),
            image if shown => Ok(Some(image)),
            _ => refused("rest_invalid_featured_media", "Invalid featured media ID."),
        }
    }
}

/// One modifier of `edit_media_item()`, in the order it applies.
#[derive(Clone, Debug, PartialEq)]
pub enum Modifier {
    /// `flip`, with each direction as the request gives it.
    Flip {
        /// `args.flip.horizontal`.
        horizontal: bool,
        /// `args.flip.vertical`.
        vertical: bool,
    },
    /// `rotate`: the degrees clockwise.
    Rotate {
        /// `args.angle`.
        angle: f64,
    },
    /// `crop`: the box's edges, each a percentage of the image.
    Crop {
        /// `args.left`.
        left: f64,
        /// `args.top`.
        top: f64,
        /// `args.width`.
        width: f64,
        /// `args.height`.
        height: f64,
    },
}

/// What `POST /wp/v2/media/<id>/edit` asks for: the attachment, its
/// modifiers in order, the attachment's fields the request gives, and what
/// the edit reads of the attachment it is made from.
#[derive(Clone, Debug, PartialEq)]
pub struct Edit {
    /// The attachment's id.
    pub id: u64,
    /// The modifiers, in the order the request gives them.
    pub modifiers: Vec<Modifier>,
    /// `post_title`, from `title`.
    pub title: Option<Vec<u8>>,
    /// `post_excerpt`, from `caption`.
    pub caption: Option<Vec<u8>>,
    /// `post_content`, from `description`.
    pub description: Option<Vec<u8>>,
    /// `_wp_attachment_image_alt`, from `alt_text`.
    pub alt_text: Option<Vec<u8>>,
    /// `post_parent`, from `post`.
    pub post: Option<i64>,
    /// `wp_get_original_image_path()` within the uploads folder.
    pub file: String,
    /// The attachment's post, whose title, caption and description the new
    /// one takes where the request gives none.
    pub original: Post,
    /// The attachment's `_wp_attachment_image_alt`.
    pub alt: Vec<u8>,
    /// The attachment's `_wp_attachment_metadata`.
    pub meta: Value,
    /// `wp_get_edit_root_attachment_id()` of the attachment, 0 for none.
    pub root: u64,
}

/// What a write does.
#[derive(Clone, Debug, PartialEq)]
pub enum Write {
    /// `wp_insert_post()` for id 0, else `wp_update_post()`.
    Save(Box<Save>),
    /// Uploads a file to the media collection.
    Upload(Box<Upload>),
    /// The edit `POST /wp/v2/media/<id>/edit` asks for, its file written
    /// first, by `hyscribe-http`.
    Edit(Box<Edit>),
    /// `wp_update_nav_menu_item()` of a classic menu's item, then
    /// `wp_after_insert_post()`.
    MenuItem(Box<MenuSave>),
    /// `wp_trash_post( $id )`.
    Trash(u64),
    /// `wp_delete_post( $id, true )`.
    Delete(u64),
    /// `wp_delete_post( $id, true )` of an attachment, which is
    /// `wp_delete_attachment( $id, true )`: its files go once it commits.
    DeleteAttachment(u64),
    /// `wp_insert_term()` for id 0, else `wp_update_term()`.
    Term(Box<crate::terms::write::TermSave>),
    /// `wp_delete_term( $id, $taxonomy )`.
    DeleteTerm(&'static str, u64),
    /// `wp_insert_comment()` for id 0, else `wp_update_comment()`.
    Comment(Box<crate::comments::write::CommentSave>),
    /// `wp_trash_comment( $id )`.
    TrashComment(u64),
    /// `wp_delete_comment( $id, true )`.
    DeleteComment(u64),
    /// `wp_insert_user()` for id 0, else `wp_update_user()`.
    User(Box<crate::users::write::UserSave>),
    /// `wp_delete_user( $id, $reassign )`.
    DeleteUser(u64, Option<u64>),
    /// `update_option()` of each setting's option, `delete_option()` for
    /// none.
    Settings(Box<crate::settings::SettingsSave>),
    /// `WP_REST_Autosaves_Controller::create_item()`'s autosave of the post
    /// the save names, with the fields it gives.
    Autosave(Box<Save>),
    /// `WP_Theme_JSON_Resolver::get_user_global_styles_post_id()`'s
    /// creation of the global styles post of the theme with this
    /// stylesheet, `None` where the read has one to link and writes nothing.
    StylesPost(Option<String>),
    /// `WP_Navigation_Fallback::get_fallback()`'s `wp_insert_post()` of the
    /// menu it makes, `None` where the read finds one.
    NavigationFallback(Option<Box<hyscribe_render::Classic>>),
    /// The widgets' and sidebars' writes, `None` for a request that changes
    /// nothing.
    Widget(Option<Box<crate::widgets::write::WidgetWrite>>),
}

/// A write whose checks passed.
#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    /// The ID of the user the write runs as (`get_current_user_id()`).
    pub user: u64,
    /// Whether the user may publish the post (`wp_insert_post()`'s check
    /// of a pending post's slug).
    pub can_publish: bool,
    /// `current_user_can( 'unfiltered_html' )`, which leaves the post's
    /// fields unfiltered.
    pub unfiltered_html: bool,
    /// What to write.
    pub write: Write,
    /// A deleted item's answer, prepared before it is deleted.
    pub(crate) previous: Value,
    /// A deleted post, which the post type's hooks are given.
    deleted: Option<Post>,
    /// A template as it was found before its write, which a trash answers.
    pub(crate) template: Option<Box<Template>>,
}

impl Plan {
    /// The plan of `write` for the current user, `previous` its answer.
    pub(crate) fn new(context: &Context, write: Write, previous: Value) -> Plan {
        Plan {
            user: context.user,
            can_publish: false,
            unfiltered_html: context.can("unfiltered_html"),
            write,
            previous,
            deleted: None,
            template: None,
        }
    }

    /// A delete's answer: `deleted`, and the item as it was.
    pub(crate) fn deleted(self) -> Response {
        let deleted = object([("deleted", Value::Bool(true)), ("previous", self.previous)]);
        Response::new(deleted, 200)
    }

    /// Whether the plan writes nothing: an update giving no setting, or a
    /// read with no post to create.
    pub(crate) fn writes_nothing(&self) -> bool {
        matches!(&self.write, Write::Settings(save) if save.options.is_empty())
            || matches!(&self.write, Write::MenuItem(save) if save.refused.is_some())
            || matches!(
                self.write,
                Write::StylesPost(None) | Write::NavigationFallback(None) | Write::Widget(None)
            )
    }
}

/// What a write came to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// The post written: saved, trashed or deleted.
    Written(u64),
    /// What PHP refuses without writing, by its error code:
    /// `wp_insert_post()`'s `empty_content` (its `invalid_date` needs a day
    /// the validated dates never have), or
    /// `rest_cannot_delete` where trashing or deleting did nothing.
    Refused(&'static str),
    /// An attachment deleted, with the files, as paths under the uploads
    /// folder and the folder each must be within, to delete once the rows
    /// are committed: `hyscribe-http` does, and answers `Written`.
    Deleted(u64, Vec<(Vec<u8>, Vec<u8>)>),
    /// An upload's refusal: its code, message and status.
    Failed(&'static str, String, u16),
    /// `wp_insert_term()`'s `term_exists`, with the term that has the name.
    Exists(u64),
    /// `wp_update_term()`'s `duplicate_term_slug`, with the slug.
    Duplicate(Vec<u8>),
    /// The settings written, with each option whose row changed and its
    /// value as PHP's options cache holds it for the rest of the request.
    Cached(Vec<(String, Value)>),
    /// A save `wpdb` refused for text that is not valid UTF-8, with its
    /// `$last_error`.
    InvalidText(String),
}

/// Makes a write's answer once it is written.
pub(crate) type Finish = fn(&Context, &mut Params, Plan, Outcome) -> Result<Response, RestError>;

/// A ported write endpoint: the arguments it does not port, its argument
/// checks for the request, its plan and its answer.
#[derive(Clone)]
pub(crate) struct Writing {
    pub(crate) unported: fn(&Params) -> bool,
    pub(crate) args: fn(&Context, &Params, Vec<Arg>) -> Vec<Arg>,
    pub(crate) plan: fn(&Context, &Params) -> Result<Plan, RestError>,
    pub(crate) finish: Finish,
}

impl Writing {
    /// A write without arguments of its own to leave out or check.
    pub(crate) fn plain(
        plan: fn(&Context, &Params) -> Result<Plan, RestError>,
        finish: Finish,
    ) -> Writing {
        Writing {
            unported: |_| false,
            args: |_, _, args| args,
            plan,
            finish,
        }
    }
}

/// The ported write of the route `regex`'s endpoint `index`, if any.
pub(crate) fn writing(regex: &str, index: usize) -> Option<Writing> {
    let kind = Kind::of(regex).ok()?;
    let collection = format!("/wp/v2/{}", kind.base());
    let item = format!("{collection}/(?P<id>[\\d]+)");
    let save = Writing {
        // `check_template()` takes a list as an array key, which PHP refuses.
        unported: |params| {
            params
                .get("template")
                .is_some_and(|t| t.as_array().is_some_and(|t| !t.is_empty()))
        },
        args: status_args,
        plan: plan_save,
        finish,
    };
    // The media collection's create uploads.
    if regex == "/wp/v2/media" && index == 1 {
        return Some(Writing {
            unported: |_| false,
            args: |_, _, args| args,
            plan: plan_upload,
            finish,
        });
    }
    // The edit route plans its modifiers, which are applied to the file first.
    if regex == "/wp/v2/media/(?P<id>[\\d]+)/edit" {
        return Some(Writing::plain(plan_edit, finish));
    }
    // The menu items' saves are the Menus screen's, with arguments of their own.
    let menu = kind == Kind::MenuItem;
    if !(kind.writes() || menu) || regex != collection && regex != item {
        return None;
    }
    // Only writes ask: the second endpoint saves, an item's third deletes.
    Some(match index {
        1 if menu => Writing::plain(menu_write::plan, finish),
        1 => save,
        _ => Writing::plain(plan_delete, finish),
    })
}

/// `create_item()` of the media collection up to its upload: the parent
/// checked, and the fields `prepare_item_for_database()` takes.
fn plan_upload(context: &Context, params: &Params) -> Result<Plan, RestError> {
    // The terms of a taxonomy an extension gives attachments are not ported.
    let taxonomies = context.catalog().rest_taxonomies("attachment");
    if taxonomies.iter().any(|(_, base)| set(params, base)) {
        return Err(RestError::not_ported());
    }
    let post = checked_parent(context, params)?;
    // A `url` (7.2) names a file to sideload, which is not fetched.
    let url = params.get("url").is_some_and(|url| !url.is_empty());
    if url {
        let upload = Upload {
            url,
            ..Upload::default()
        };
        return Ok(Plan::new(
            context,
            Write::Upload(Box::new(upload)),
            Value::Null,
        ));
    }
    let (save, refused) = upload_fields(context, params);
    let featured_media = params.get("featured_media").map(|image| {
        let image = image.to_int().unsigned_abs();
        let shown = image_downsize(context.site.reads(), image, "thumbnail").is_some();
        (image, shown)
    });
    let upload = Upload {
        title: raw(params, "title")?,
        caption: raw(params, "caption")?,
        description: raw(params, "description")?,
        alt_text: params.get("alt_text").map(Value::to_php_string),
        post,
        save,
        featured_media,
        refused,
        ..Upload::default()
    };
    let upload = pre_insert(context, "attachment", upload, params)?;
    let write = Write::Upload(Box::new(upload));
    Ok(Plan::new(context, write, Value::Null))
}

/// The fields of an upload `prepare_item_for_database()` takes besides its
/// texts and parent, with the meta extensions registered for attachments, and
/// what it refuses.
fn upload_fields(context: &Context, params: &Params) -> (Save, Option<Outcome>) {
    let mut save = Save::default();
    let mut refused = None;
    if let Some(asked) = params.get("status").map(Value::to_php_string) {
        let asked = String::from_utf8_lossy(&asked).into_owned();
        match status(context, Kind::Attachment, asked) {
            Ok(asked) => save.status = Some(asked),
            Err(error) => refused = Some(error),
        }
    }
    dates(context, params, None, &mut save);
    save.slug = params.get("slug").map(Value::to_php_string);
    match author(context, params, 0) {
        Ok(author) => save.author = author,
        Err(error) => refused = refused.or(Some(error)),
    }
    save.comment_status = open_status(params, "comment_status");
    save.ping_status = open_status(params, "ping_status");
    // `wp_insert_post()` keeps no other status than private of an attachment.
    let private = save.status.as_deref() == Some("private");
    let written = Save {
        status: Some(if private { "private" } else { "inherit" }.into()),
        ..save.clone()
    };
    let of = (Kind::Attachment, None, &written);
    (save.registered_meta, save.meta_error) = super::meta::registered(context, params, of);
    let refused = refused.map(|error| {
        let status = error.clone().into_response().status;
        Outcome::Failed(error.code, error.message, status)
    });
    (save, refused)
}

/// `post_author` of a request that gives one: the user's own, the `current`
/// one or a member's.
fn author(context: &Context, params: &Params, current: u64) -> Result<Option<u64>, RestError> {
    if !set(params, "author") {
        return Ok(None);
    }
    let given = params.get("author").map_or(0, Value::to_int);
    let author = u64::try_from(given)
        .ok()
        .filter(|author| [context.user, current].contains(author) || context.is_member(given));
    let invalid = || invalid("rest_invalid_author", "Invalid author ID.");
    author.ok_or_else(invalid).map(Some)
}

/// `comment_status` or `ping_status`, where given and not empty.
fn open_status(params: &Params, name: &str) -> Option<String> {
    let given = params.get(name).filter(|status| !status.is_empty());
    given.map(|status| String::from_utf8_lossy(&status.to_php_string()).into_owned())
}

/// Refuses a `post` that moves an attachment from its `current` parent to a
/// post the user may not edit. PHP checks it when the attachment is made only.
fn may_attach(context: &Context, params: &Params, current: u64) -> Result<(), RestError> {
    let post = params.get("post").map_or(0, Value::to_int);
    let post = u64::try_from(post).unwrap_or_default();
    if post == 0 || post == current || context.can_for("edit_post", post) {
        return Ok(());
    }
    let message = "Sorry, you are not allowed to attach files to this post.";
    Err(context.forbidden("rest_cannot_edit", message))
}

/// An attachment's `post`, its parent: neither a revision nor an attachment.
fn checked_parent(context: &Context, params: &Params) -> Result<u64, RestError> {
    let post = params
        .get("post")
        .and_then(|post| u64::try_from(post.to_int()).ok())
        .unwrap_or_default();
    let parent = (post != 0).then(|| context.site.post(post)).flatten();
    if parent.is_some_and(|parent| ["revision", "attachment"].contains(&parent.post_type.as_str()))
    {
        return Err(invalid("rest_invalid_param", "Invalid parent type."));
    }
    Ok(post)
}

/// `edit_media_item()` up to its edit: the file found from the metadata
/// and checked against `src`, the type the editor takes, and the modifiers
/// in the order they apply. The file is edited and the attachment written
/// in `hyscribe-http`.
fn plan_edit(context: &Context, params: &Params) -> Result<Plan, RestError> {
    let id = u64::try_from(params.get("id").map_or(0, Value::to_int)).unwrap_or_default();
    let meta = metadata(context.site.reads(), id).filter(|meta| !meta.is_empty());
    let src = params
        .get("src")
        .map_or_else(Vec::new, Value::to_php_string);
    let file = original_image_path(context, id)?;
    let found = meta.zip(file).filter(|(meta, _)| src_matches(&src, meta));
    let Some((meta, file)) = found else {
        return Err(RestError::status(
            "rest_unknown_attachment",
            "Unable to get meta information for file.",
            404,
        ));
    };
    let post = context.site.post(id).unwrap_or_default();
    let edited = [
        "image/jpeg",
        "image/png",
        "image/gif",
        "image/webp",
        "image/avif",
        "image/heic",
    ];
    if !edited.contains(&post.mime_type.as_str()) {
        return Err(RestError::status(
            "rest_cannot_edit_file_type",
            "This type of file cannot be edited.",
            400,
        ));
    }
    may_attach(context, params, post.parent)?;
    let modifiers = match params.get("modifiers") {
        // The `modifiers` param takes precedence over the older format.
        Some(given) => {
            too_many(given)?;
            new_modifiers(given)
        }
        None => {
            let older = older_modifiers(params);
            if older.is_empty() {
                return Err(RestError::status(
                    "rest_image_not_edited",
                    "The image was not edited. Edit the image before applying the changes.",
                    400,
                ));
            }
            older
        }
    };
    let alt = context.site.post_meta(id, "_wp_attachment_image_alt");
    let edit = Edit {
        id,
        modifiers,
        title: raw(params, "title")?,
        caption: raw(params, "caption")?,
        description: raw(params, "description")?,
        alt_text: params.get("alt_text").map(Value::to_php_string),
        post: params.get("post").map(Value::to_int),
        file,
        original: post,
        alt: alt.unwrap_or_default(),
        meta,
        root: crate::media::edit_root(context, id),
    };
    let edit = pre_insert(context, "attachment", edit, params)?;
    Ok(Plan::new(context, Write::Edit(Box::new(edit)), Value::Null))
}

/// An edit with more modifiers than the image pool is asked to work, which
/// PHP stops at its execution time: refused as a `maxItems` is, before the
/// file is read.
fn too_many(given: &Value) -> Result<(), RestError> {
    let max = hyscribe_image::modifiers::MAX_MODIFIERS;
    if given.as_array().unwrap_or_default().len() <= max {
        return Ok(());
    }
    let mut invalid = Invalid::default();
    let message = format!("modifiers must contain at most {max} items.");
    invalid.refuse(
        "modifiers",
        (text("rest_too_many_items"), text(message)),
        Value::Null,
    );
    invalid.check()
}

/// The `modifiers` param as [`Modifier`]s, in the order given. Entries
/// whose `type` is not one of the editor's three kinds are ignored, as
/// PHP's `switch` ignores them (the schema's `oneOf` refuses them first).
pub(crate) fn new_modifiers(given: &Value) -> Vec<Modifier> {
    let number = |args: &Value, name: &str| args.get_str(name).map_or(0.0, Value::to_float);
    let mut modifiers = Vec::new();
    for (_, entry) in given.as_array().unwrap_or_default() {
        let kind = entry.get_str("type").map(Value::to_php_string);
        let args = entry.get_str("args").unwrap_or(&Value::Null);
        let modifier = match kind.as_deref() {
            Some(b"flip") => {
                let on = |name| args.get_path(&["flip", name]) == Some(&Value::Bool(true));
                Modifier::Flip {
                    horizontal: on("horizontal"),
                    vertical: on("vertical"),
                }
            }
            Some(b"rotate") => Modifier::Rotate {
                angle: number(args, "angle"),
            },
            Some(b"crop") => Modifier::Crop {
                left: number(args, "left"),
                top: number(args, "top"),
                width: number(args, "width"),
                height: number(args, "height"),
            },
            _ => continue,
        };
        modifiers.push(modifier);
    }
    modifiers
}

/// The older format's modifiers, in PHP's order: the `flip` pair, the
/// `rotation`, and the `x`, `y`, `width` and `height` crop. `flip` is not
/// validated and its flags are cast with `(bool)`, so what PHP's `empty()`
/// takes as empty is off and any other value, a string `"false"` too, is on.
fn older_modifiers(params: &Params) -> Vec<Modifier> {
    let mut modifiers = Vec::new();
    let flag = |name| params.get("flip").and_then(|flip| flip.get_str(name));
    let given = |name| flag(name).is_some_and(|flag| !matches!(flag, Value::Null));
    if given("horizontal") || given("vertical") {
        let on = |name| flag(name).is_some_and(|flag| !flag.is_empty());
        modifiers.push(Modifier::Flip {
            horizontal: on("horizontal"),
            vertical: on("vertical"),
        });
    }
    let rotation = params.get("rotation").filter(|angle| !angle.is_empty());
    if let Some(angle) = rotation {
        modifiers.push(Modifier::Rotate {
            angle: angle.to_float(),
        });
    }
    let number = |name| params.get(name).map(Value::to_float);
    if let (Some(left), Some(top), Some(width), Some(height)) =
        (number("x"), number("y"), number("width"), number("height"))
    {
        modifiers.push(Modifier::Crop {
            left,
            top,
            width,
            height,
        });
    }
    modifiers
}

/// `wp_get_original_image_path()` within the uploads folder: the
/// metadata's `original_image` beside the attached file where it names
/// one, else the attached file. `None` for an attachment that is not an
/// image or has no file; 501 for a path that leaves the uploads folder.
pub(crate) fn original_image_path(context: &Context, id: u64) -> Result<Option<String>, RestError> {
    let attached = context.site.post_meta(id, "_wp_attached_file");
    let attached = attached.unwrap_or_default();
    let post = context.site.post(id).unwrap_or_default();
    if attached.is_empty() || !is_image(&attached, &post.mime_type) {
        return Ok(None);
    }
    let attached = String::from_utf8_lossy(&attached).into_owned();
    let meta = metadata(context.site.reads(), id);
    let original = meta
        .as_ref()
        .and_then(|meta| meta.get_str("original_image"))
        .filter(|name| !name.is_empty());
    let Some(original) = original else {
        return Ok(Some(attached));
    };
    let name = String::from_utf8_lossy(&original.to_php_string()).into_owned();
    crate::media::original_path(&attached, &name)
        .map(Some)
        .ok_or_else(RestError::not_ported)
}

/// `wp_image_file_matches_image_meta()`: the metadata's file, or its
/// original image, or one of its sizes, is the end of the location, whose
/// query arguments are left off.
pub(crate) fn src_matches(src: &[u8], meta: &Value) -> bool {
    let file = meta.get_str("file").map(Value::to_php_string);
    let Some(file) = file.filter(|file| file.len() > 4) else {
        return false;
    };
    let file = String::from_utf8_lossy(&file).into_owned();
    let src = src.split(|byte| *byte == b'?').next().unwrap_or(src);
    if src.ends_with(file.as_bytes()) {
        return true;
    }
    let dirname = file.rsplit_once('/').map_or("", |(folder, _)| folder);
    let prefix = if dirname.is_empty() {
        String::new()
    } else {
        format!("{dirname}/")
    };
    let ends = |name: Option<&Value>| {
        name.filter(|name| !name.is_empty()).is_some_and(|name| {
            let path = format!("{prefix}{}", String::from_utf8_lossy(&name.to_php_string()));
            src.ends_with(path.as_bytes())
        })
    };
    if ends(meta.get_str("original_image")) {
        return true;
    }
    let sizes = meta.get_str("sizes").unwrap_or(&Value::Null);
    for (_, size) in sizes.as_array().unwrap_or_default() {
        if ends(size.get_str("file")) {
            return true;
        }
    }
    false
}

/// `check_status()`: the post's own status is valid whatever the schema
/// says.
pub(crate) fn status_args(context: &Context, params: &Params, mut args: Vec<Arg>) -> Vec<Arg> {
    let post = set(params, "id")
        .then(|| get_post(context, params, Kind::of(params.route).ok()?).ok())
        .flatten();
    let own = post.is_some_and(|post| params.get("status") == Some(&text(post.status)));
    if own {
        args.iter_mut()
            .filter(|arg| arg.name == "status")
            .for_each(|arg| arg.validate = false);
    }
    args
}

/// Whether the type's schema has the field `name`, without which
/// `prepare_item_for_database()` and the callbacks leave it alone.
fn field(kind: Kind, name: &str) -> bool {
    super::args::save(kind).iter().any(|arg| arg.name == name)
}

/// `WP_Error( $code, $message, array( 'status' => 400 ) )`.
pub(crate) fn invalid(code: &'static str, message: &str) -> RestError {
    RestError::status(code, message, 400)
}

/// The text of `title`, `content` or `excerpt`: a string, or an array's
/// `raw`, for `title` only when not empty. A `raw` that is not a string
/// is not ported.
fn raw(params: &Params, name: &str) -> Result<Option<Vec<u8>>, RestError> {
    let raw = match params.get(name) {
        Some(Value::String(text)) => return Ok(Some(text.clone())),
        Some(Value::Array(parts)) => lookup(parts, "raw"),
        _ => None,
    };
    match raw {
        Some(raw) if name == "title" && raw.is_empty() => Ok(None),
        Some(Value::String(raw)) => Ok(Some(raw.clone())),
        Some(Value::Null) | None => Ok(None),
        Some(_) => Err(RestError::not_ported()),
    }
}

/// `rest_get_date_with_gmt( $date, $is_utc )`: the local and UTC dates.
pub(crate) fn date_with_gmt(date: &[u8], utc: bool, zone: Zone) -> (String, String) {
    const MYSQL: &str = "Y-m-d H:i:s";
    let sign = |b: &u8| matches!(b, b'+' | b'-');
    let digits = |digits: &[&u8]| digits.iter().all(|b| b.is_ascii_digit());
    // Validated as a date and time, which parses.
    let unix = schema::parse_date(date).unwrap_or_default();
    // `#(Z|[+-]\d{2}(:\d{2})?)$#`, of a date sanitized of new lines.
    let tail = |n: usize| date.get(date.len().saturating_sub(n)..).unwrap_or_default();
    let zoned = date.ends_with(b"Z")
        || matches!(tail(3), [s, a, b] if sign(s) && digits(&[a, b]))
        || matches!(tail(6), [s, a, b, b':', c, d] if sign(s) && digits(&[a, b, c, d]));
    if !utc && !zoned {
        let local = format_unix(MYSQL, unix, Zone::Utc);
        let gmt = format_unix(MYSQL, stored_unix(&local, zone), Zone::Utc);
        (local, gmt)
    } else {
        (
            format_unix(MYSQL, unix, zone),
            format_unix(MYSQL, unix, Zone::Utc),
        )
    }
}

/// `handle_status_param()` of a validated status.
fn status(context: &Context, kind: Kind, status: String) -> Result<String, RestError> {
    let message = match status.as_str() {
        "private" => "Sorry, you are not allowed to create private posts in this post type.",
        "publish" | "future" => "Sorry, you are not allowed to publish posts in this post type.",
        _ => return Ok(status),
    };
    if context.can(&kind.cap("publish_posts")) {
        return Ok(status);
    }
    Err(context.forbidden("rest_cannot_publish", message))
}

/// `create_item()` and `update_item()` up to their writes, with
/// `prepare_item_for_database()`.
fn plan_save(context: &Context, params: &Params) -> Result<Plan, RestError> {
    planned_save(context, params, |save| Write::Save(Box::new(save)))
}

/// [`plan_save`], its save written as `write` says.
pub(crate) fn planned_save(
    context: &Context,
    params: &Params,
    write: fn(Save) -> Write,
) -> Result<Plan, RestError> {
    let kind = Kind::of(params.route)?;
    let existing = match params.get("id") {
        Some(_) => Some(get_post(context, params, kind)?),
        None => None,
    };
    let id = existing.as_ref().map_or(0, |post| post.id);
    let current_parent = existing.as_ref().map_or(0, |post| post.parent);
    if kind == Kind::Attachment {
        may_attach(context, params, current_parent)?;
        checked_parent(context, params)?;
    }
    let given = |name| match field(kind, name) {
        true => raw(params, name),
        false => Ok(None),
    };
    // An attachment's description and caption are its content and excerpt.
    let (content, excerpt) = match kind {
        Kind::Attachment => (given("description")?, given("caption")?),
        _ => (given("content")?, given("excerpt")?),
    };
    let mut save = Save {
        id,
        post_type: kind.name().into(),
        title: given("title")?,
        content,
        excerpt,
        ..Save::default()
    };
    let can_publish = if id == 0 {
        context.can(&kind.cap("publish_posts"))
    } else {
        context.can_for("publish_post", id)
    };
    let current = existing.as_ref().map(|post| post.status.as_str());
    if let Some(asked) = params.get("status") {
        let asked = String::from_utf8_lossy(&asked.to_php_string()).into_owned();
        if current != Some(asked.as_str()) {
            save.status = Some(status(context, kind, asked)?);
        }
    }
    dates(context, params, existing.as_ref(), &mut save);
    save.slug = params.get("slug").map(Value::to_php_string);
    if field(kind, "author") {
        let current = existing.as_ref().map_or(0, |post| post.author);
        save.author = author(context, params, current)?;
    }
    protection(context, params, (kind, id), &mut save)?;
    if kind == Kind::Attachment {
        if let Some(post) = params.get("post").map(Value::to_int) {
            // `wp_insert_post()` keeps no negative parent: it is none.
            save.parent = Some(u64::try_from(post).unwrap_or_default());
        }
        save.alt_text = params.get("alt_text").map(Value::to_php_string);
    }
    let parent = params.get("parent").filter(|_| field(kind, "parent"));
    if let Some(parent) = parent.map(Value::to_int) {
        let found = u64::try_from(parent).ok().filter(|&parent| {
            // A new parent the user may not read is answered as a missing one.
            let kept = parent == current_parent;
            parent == 0
                || context.site.post(parent).is_some()
                    && (kept || context.can_for("read_post", parent))
        });
        let message = "Invalid post parent ID.";
        save.parent = Some(found.ok_or_else(|| invalid("rest_post_invalid_id", message))?);
    }
    let order = params
        .get("menu_order")
        .filter(|_| field(kind, "menu_order"));
    save.menu_order = order.map(Value::to_int);
    let status_of = |name| {
        field(kind, name)
            .then(|| open_status(params, name))
            .flatten()
    };
    save.comment_status = status_of("comment_status");
    save.ping_status = status_of("ping_status");
    let hooked = !matches!(kind, Kind::Attachment | Kind::Own(_));
    if let (Some(post), Some(content), true) = (&existing, &save.content, hooked) {
        // `update_ignored_hooked_blocks_postmeta()`: its algorithm runs with
        // no block hooked as well, and is handed the stored post with this
        // update merged over it.
        let ignored = context.site.post_meta(post.id, "_wp_ignored_hooked_blocks");
        let theme = context.site.theme().slug().as_bytes();
        let merged = merged_post(post, &save);
        let saved = hyscribe_render::block_hooks::for_save(
            content,
            (kind.name(), ignored.as_deref()),
            &hyscribe_render::post::wp_post(&merged),
            theme,
        );
        if let Some(list) = &saved.ignored {
            // `meta_input` is slashed, as `wp_update_post()` takes it.
            let json = hyscribe_render::block_hooks::encode_ignored(list);
            let slashed = hyscribe_phpser::wp_slash(Value::String(json));
            save.meta_input.push(("_wp_ignored_hooked_blocks", slashed));
        }
        save.content = Some(saved.content);
    }
    let slugged = current.map_or(save.status.as_deref(), |current| {
        Some(save.status.as_deref().unwrap_or(current))
    });
    let slug = save
        .slug
        .as_deref()
        .is_some_and(|slug| !is_empty_string(slug));
    if slug && matches!(slugged, Some("draft" | "pending")) {
        save.unique_slug = Some(save.parent.unwrap_or_default());
    }
    after_save(context, params, kind, &mut save)?;
    let of = (kind, existing.as_ref(), &save);
    let (writes, error) = super::meta::registered(context, params, of);
    (save.registered_meta, save.meta_error) = (writes, error);
    let save = pre_insert(context, kind.name(), save, params)?;
    let unfiltered_html = context.can("unfiltered_html");
    // What the answer of an attachment reads of its file is not ported in
    // every case: found out before anything is written.
    if let (Kind::Attachment, Some(post)) = (kind, &existing) {
        let mut edit = params.clone();
        edit.set("context", text("edit"));
        prepared(context, &edit, kind, post)?;
    }
    Ok(Plan {
        user: context.user,
        can_publish,
        unfiltered_html,
        write: write(save),
        previous: Value::Null,
        deleted: None,
        template: None,
    })
}

/// The stored post with what `save` sets over it, as
/// `update_ignored_hooked_blocks_postmeta()` merges the prepared post with
/// `get_post()`.
fn merged_post(post: &Post, save: &Save) -> Post {
    let mut merged = post.clone();
    let set = |field: &mut Vec<u8>, value: &Option<Vec<u8>>| {
        if let Some(value) = value {
            field.clone_from(value);
        }
    };
    set(&mut merged.title, &save.title);
    set(&mut merged.content, &save.content);
    set(&mut merged.excerpt, &save.excerpt);
    set(&mut merged.name, &save.slug);
    set(&mut merged.password, &save.password);
    if let Some(status) = &save.status {
        merged.status.clone_from(status);
    }
    if let Some((date, gmt)) = &save.date {
        merged.date.clone_from(date);
        merged.date_gmt.clone_from(gmt);
    }
    if let Some(author) = save.author {
        merged.author = author;
    }
    if let Some(parent) = save.parent {
        merged.parent = parent;
    }
    if let Some(order) = save.menu_order {
        merged.menu_order = order;
    }
    if let Some(status) = &save.comment_status {
        merged.comment_status.clone_from(status);
    }
    if let Some(status) = &save.ping_status {
        merged.ping_status.clone_from(status);
    }
    merged
}

/// The dates of `prepare_item_for_database()`: `date`, else `date_gmt`,
/// where it changes the post's; either sent as null resets both.
fn dates(context: &Context, params: &Params, existing: Option<&Post>, save: &mut Save) {
    let zone = context.zone();
    let given = |name| params.get(name).filter(|date| !date.is_empty());
    let changed = match (given("date"), given("date_gmt")) {
        (Some(date), _) => Some(date_with_gmt(&date.to_php_string(), false, zone))
            .filter(|(local, _)| existing.is_none_or(|post| post.date != *local)),
        (None, Some(date)) => Some(date_with_gmt(&date.to_php_string(), true, zone))
            .filter(|(_, gmt)| existing.is_none_or(|post| post.date_gmt != *gmt)),
        (None, None) => None,
    };
    if let Some(date) = changed {
        save.date = Some(date);
        save.edit_date = true;
    }
    let null = |name| params.has(name) && params.get(name).is_none();
    if null("date_gmt") || null("date") {
        save.date = Some((String::new(), String::new()));
    }
}

/// The password and stickiness checks of `prepare_item_for_database()`.
/// A post that asks for its password, as `post_password_required()` says
/// of the request's cookie, is refused as sticky.
fn protection(
    context: &Context,
    params: &Params,
    (kind, id): (Kind, u64),
    save: &mut Save,
) -> Result<(), RestError> {
    let sticky = kind == Kind::Post && set(params, "sticky");
    let password = params.get("password").filter(|_| field(kind, "password"));
    if let Some(password) = password.map(Value::to_php_string) {
        if !password.is_empty() && sticky {
            let message = "A post can not be sticky and have a password.";
            return Err(invalid("rest_invalid_field", message));
        }
        if !password.is_empty() && id != 0 && is_sticky(context, id) {
            let message = "A sticky post can not be password protected.";
            return Err(invalid("rest_invalid_field", message));
        }
        save.password = Some(password);
    }
    if sticky && id != 0 {
        let post = context.site.post(id);
        if post.is_some_and(|post| context.post_password_required(&post, false)) {
            let message = "A password protected post can not be set to sticky.";
            return Err(invalid("rest_invalid_field", message));
        }
    }
    Ok(())
}

/// What `create_item()` and `update_item()` do once the post is saved:
/// stickiness (a create always), the featured image, the template and the
/// terms.
fn after_save(
    context: &Context,
    params: &Params,
    kind: Kind,
    save: &mut Save,
) -> Result<(), RestError> {
    let ids = |name, taxonomy| {
        let ids = params.get(name)?.as_array().unwrap_or_default();
        // The terms check refused 0, which no user may assign; the
        // write skips a missing term and one set already.
        let mut seen = std::collections::HashSet::new();
        let ids = ids.iter();
        Some(
            ids.filter_map(|(_, id)| u64::try_from(id.to_int()).ok())
                .filter(|&id| seen.insert(id) && context.site.reads().term(id, taxonomy).is_some())
                .collect(),
        )
    };
    if kind == Kind::Post {
        let sticky = params.get("sticky").map(|sticky| !sticky.is_empty());
        save.sticky = sticky.or((save.id == 0).then_some(false));
        save.categories = ids("categories", "category");
        save.tags = ids("tags", "post_tag");
    }
    if kind == Kind::Block {
        save.pattern_categories = ids("wp_pattern_category", "wp_pattern_category");
    }
    let given = kind.own_taxonomies().iter();
    let given = given.filter_map(|(taxonomy, base)| Some((*taxonomy, ids(base, taxonomy)?)));
    save.registered_terms = given.collect();
    save.meta = super::meta::updates(context, params, kind)?;
    // `set_post_thumbnail()` keeps an image `wp_get_attachment_image()`
    // shows and deletes the meta for any other post, as
    // `delete_post_thumbnail()` does for none.
    // An attachment's schema has no featured image: its is validated and
    // left alone.
    let media = params
        .get("featured_media")
        .filter(|_| field(kind, "featured_media") && kind != Kind::Attachment);
    if let Some(media) = media.map(|media| media.to_int().unsigned_abs()) {
        let shown = image_downsize(context.site.reads(), media, "thumbnail").is_some();
        save.thumbnail = match context.site.post(media) {
            Some(_) if shown => Some(media),
            Some(_) => Some(0),
            None => (media == 0).then_some(0),
        };
    }
    if field(kind, "format") {
        // Validated as one of `get_post_format_slugs()`, so never empty.
        save.format = params
            .get("format")
            .map(|format| match format.to_php_string() {
                standard if standard == b"standard" => Vec::new(),
                format => [&b"post-format-"[..], &format].concat(),
            });
    }
    save.template = params.get("template").map(Value::to_php_string);
    Ok(())
}

/// `check_template()`: no template, the post's own, or one of
/// `get_page_templates()` for the post's type.
pub(crate) fn check_template(
    context: &Context,
    params: &Params,
    template: &Value,
) -> Result<(), RestError> {
    if template.is_empty() {
        return Ok(());
    }
    let post = params
        .get("id")
        .filter(|id| !id.is_empty())
        .and_then(|id| u64::try_from(id.to_int()).ok())
        .and_then(|id| context.site.post(id));
    if let Some(post) = &post {
        // `get_page_template_slug()`.
        let current = context.site.post_meta(post.id, "_wp_page_template");
        let current = current.filter(|current| !is_empty_string(current) && current != b"default");
        if *template == text(current.unwrap_or_default()) {
            return Ok(());
        }
    }
    let post_type = match &post {
        Some(post) => post.post_type.clone(),
        None => Kind::of(params.route)?.name().to_string(),
    };
    let allowed = crate::templates::post_templates(context, post_type.as_bytes())?;
    let args: [&dyn std::any::Any; 2] = [&post, &post_type];
    let allowed = crate::hooks::apply_filters("theme_templates", allowed, &args);
    let hook = format!("theme_{post_type}_templates");
    let allowed = crate::hooks::apply_filters(&hook, allowed, &args);
    if allowed.contains(&template.to_php_string()) {
        return Ok(());
    }
    let names: Vec<_> = allowed
        .iter()
        .map(|slug| String::from_utf8_lossy(slug))
        .collect();
    Err(RestError {
        code: "rest_invalid_param",
        message: format!("template is not one of {}.", names.join(", ")),
        data: Value::Null,
    })
}

/// `content` and `title` as `sanitize_post()` stores them: the title
/// trimmed, and both filtered by kses unless the user may post unfiltered
/// HTML.
pub(crate) fn as_stored(
    context: &Context,
    unfiltered_html: bool,
    content: Vec<u8>,
    title: &[u8],
) -> (Vec<u8>, Vec<u8>) {
    let title = hyscribe_phpser::php_trim(title);
    if unfiltered_html {
        return (content, title.to_vec());
    }
    let site = context.option("siteurl").unwrap_or_default();
    let host = hyscribe_render::link::host(&site);
    (
        hyscribe_render::kses::wp_kses_post(&content, &host),
        hyscribe_render::kses::wp_kses_data(title),
    )
}

/// `delete_item()` up to its write: `force` deletes, else the post goes
/// to the trash, which keeps it for `EMPTY_TRASH_DAYS` unless that is 0.
fn plan_delete(context: &Context, params: &Params) -> Result<Plan, RestError> {
    let kind = Kind::of(params.route)?;
    // The permission check found the post.
    let post = get_post(context, params, kind).unwrap_or_default();
    let force = params.get("force").is_some_and(|force| !force.is_empty());
    // The menu items' controller has no Trash of its own.
    if kind == Kind::MenuItem && !force {
        let message = "Menu items do not support trashing. Set 'force=true' to delete.";
        return Err(RestError::status("rest_trash_not_supported", message, 501));
    }
    let media = kind == Kind::Attachment;
    let trashes = if media {
        context.site.uses_media_trash()
    } else {
        context.site.uses_trash()
    };
    let (write, previous) = if force {
        let mut edit = params.clone();
        // The menu items' `delete_item()` prepares what it deletes as asked,
        // in the `view` context unless the request names one.
        match kind {
            Kind::MenuItem if edit.has("context") => {}
            Kind::MenuItem => edit.set("context", text("view")),
            _ => edit.set("context", text("edit")),
        }
        let write = if media {
            Write::DeleteAttachment(post.id)
        } else {
            Write::Delete(post.id)
        };
        (
            write,
            Some((post.clone(), prepared(context, &edit, kind, &post)?.data)),
        )
    } else if !trashes {
        let message = "The post does not support trashing. Set 'force=true' to delete.";
        return Err(RestError::status("rest_trash_not_supported", message, 501));
    } else if post.status == "trash" {
        let message = "The post has already been deleted.";
        return Err(RestError::status("rest_already_trashed", message, 410));
    } else {
        (Write::Trash(post.id), None)
    };
    let (deleted, previous) = previous.unzip();
    Ok(Plan {
        user: context.user,
        can_publish: false,
        unfiltered_html: false,
        write,
        previous: previous.unwrap_or_default(),
        deleted,
        template: None,
    })
}

/// `prepare_item_for_response()` of `post`.
fn prepared(
    context: &Context,
    params: &Params,
    kind: Kind,
    post: &Post,
) -> Result<Response, RestError> {
    let request = render_request(context);
    let mut rendering = Rendering::new(context.site.theme(), context.site.reads(), &request);
    prepare::post(context, params, kind, post, &mut rendering)
}

/// The answer once written: the post as saved or trashed, in the `edit`
/// context, a new one with `201` and its `Location`; a deleted post's
/// answer as it was; or PHP's error where it refused. The type's REST
/// actions fire as the write leaves the post, before its answer.
fn finish(
    context: &Context,
    params: &mut Params,
    plan: Plan,
    outcome: Outcome,
) -> Result<Response, RestError> {
    // What `prepare_item_for_database()` refused, answered as it is.
    if let Write::MenuItem(save) = &plan.write
        && let Some(refused) = &save.refused
    {
        return Ok(refused.clone());
    }
    let id = match outcome {
        Outcome::Written(id) => id,
        Outcome::Refused("empty_content") => {
            let message = "Content, title, and excerpt are empty.";
            return Err(invalid("empty_content", message));
        }
        Outcome::Failed(code, message, status) => {
            return Err(RestError::status(code, &message, status));
        }
        // `WP_Error::add_data()` keeps wpdb's error as additional data.
        Outcome::InvalidText(last_error) => {
            let inserting = match &plan.write {
                Write::Save(save) => save.id == 0,
                Write::MenuItem(save) => save.id == 0,
                _ => false,
            };
            let (code, message, status): (_, _, u16) = match &plan.write {
                _ if inserting => (
                    "db_insert_error",
                    "Could not insert post into the database.",
                    500,
                ),
                // The attachments controller answers 400 for an insert.
                Write::Upload(_) | Write::Edit(_) => (
                    "db_insert_error",
                    "Could not insert attachment into the database.",
                    400,
                ),
                _ => (
                    "db_update_error",
                    "Could not update post in the database.",
                    500,
                ),
            };
            let data = object([
                ("code", text(code)),
                ("message", text(message)),
                ("data", object([("status", Value::Int(i64::from(status)))])),
                (
                    "additional_data",
                    Value::Array(vec![(Key::Int(0), text(last_error))]),
                ),
            ]);
            return Ok(Response::new(data, status));
        }
        _ => {
            let message = "The post cannot be deleted.";
            return Err(RestError::status("rest_cannot_delete", message, 500));
        }
    };
    let kind = Kind::of(params.route)?;
    let action = |name: &str, args: &[&dyn std::any::Any]| {
        crate::hooks::do_action(&format!("{name}_{}", kind.name()), args);
    };
    if let (Write::Delete(_) | Write::DeleteAttachment(_), Some(post)) =
        (&plan.write, plan.deleted.clone())
    {
        let response = plan.deleted();
        action("rest_delete", &[&post, &response, params]);
        return Ok(response);
    }
    // An edit answers in the request's own context, `view` unless it names one,
    // an upload and a save in `edit`.
    match plan.write {
        Write::Edit(_) if params.has("context") => {}
        Write::Edit(_) => params.set("context", text("view")),
        _ => params.set("context", text("edit")),
    }
    let post = context.site.post(id).unwrap_or_default();
    let created = match &plan.write {
        Write::Save(save) => save.id == 0,
        Write::MenuItem(save) => save.id == 0,
        Write::Upload(_) | Write::Edit(_) => true,
        _ => false,
    };
    if let Write::MenuItem(_) = &plan.write {
        action("rest_insert", &[&post, params, &created]);
        action("rest_after_insert", &[&post, params, &created]);
    }
    let saved = match &plan.write {
        Write::Upload(upload) => Some(&upload.save),
        Write::Save(save) => Some(&**save),
        _ => None,
    };
    // `rest_insert_attachment` fires at the upload's insert, in PHP before its sizes.
    if let Some(save) = saved {
        action("rest_insert", &[&post, params, &created]);
        if let Some(error) = &save.meta_error {
            return Ok(error.clone());
        }
        action("rest_after_insert", &[&post, params, &created]);
    }
    let location = context.rest_url(&item_route(&kind.items_route(), id));
    // Its content was found ported before the write.
    let request = render_request(context);
    let mut rendering = Rendering::new(context.site.theme(), context.site.reads(), &request);
    if let (Write::Save(_), Kind::Attachment) = (&plan.write, kind) {
        // The attachments' `update_item()` prepares its answer after its
        // parent's has: the players and galleries in it are counted on. An
        // error of the first is the second's too.
        let _ = prepare::post(context, params, kind, &post, &mut rendering);
    }
    prepare::post(context, params, kind, &post, &mut rendering).map(|mut response| {
        if created {
            response.status = 201;
            response.header("Location", &location);
        }
        if let Write::Trash(_) = plan.write {
            action("rest_delete", &[&post, &response, params]);
        }
        response
    })
}

#[cfg(test)]
mod tests;
