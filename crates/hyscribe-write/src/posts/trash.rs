// SPDX-License-Identifier: AGPL-3.0-or-later

//! `wp_trash_post()`, `wp_untrash_post()` and `wp_delete_post()`, with the
//! comments, meta, terms and options that go with a post.

use hyscribe_config::Constants;
use hyscribe_db::Write;
use hyscribe_phpser::{Key, Value, unserialize};

use crate::options::{
    Meta, add_metadata, delete_metadata, delete_object_meta, delete_option, get_metadata,
    update_option,
};

use super::{Context, Error, Kind, PostType, Result, fired, hooks, site, update};
use crate::terms::{Registered, Taxonomy, TermRef, wp_remove_object_terms};
use crate::{actions, cron};

const TRASH_STATUS: &str = "_wp_trash_meta_status";
const TRASH_TIME: &str = "_wp_trash_meta_time";
const COMMENTS_STATUS: &str = "_wp_trash_meta_comments_status";

/// `delete_post_meta( $id, $key )`.
async fn delete_post_meta(write: &mut Write<'_>, id: u64, key: &str) -> Result<()> {
    let any = Value::String(Vec::new());
    delete_metadata(write, Meta::Post, id, key, &any, false).await?;
    Ok(())
}

/// The `sticky_posts` option's IDs, `intval()`ed and each once, if an array.
async fn stickies(write: &mut Write<'_>) -> Result<Option<Vec<i64>>> {
    let stored = write
        .option_value("sticky_posts")
        .await?
        .unwrap_or_default();
    let Some(Value::Array(stickies)) = unserialize(&stored) else {
        return Ok(None);
    };
    let mut ids: Vec<i64> = Vec::new();
    for (_, sticky) in stickies {
        let sticky = sticky.to_int();
        if !ids.contains(&sticky) {
            ids.push(sticky);
        }
    }
    Ok(Some(ids))
}

/// Stores `ids` as the `sticky_posts` option.
async fn set_stickies(write: &mut Write<'_>, ids: Vec<i64>, hook: &str, id: i64) -> Result<()> {
    let list = ids
        .into_iter()
        .zip(0..)
        .map(|(sticky, n)| (Key::Int(n), Value::Int(sticky)))
        .collect();
    if update_option(write, "sticky_posts", &Value::Array(list), None).await? {
        actions::do_action(write, hook, vec![Value::Int(id)]);
    }
    Ok(())
}

/// `stick_post( $id )`.
pub async fn stick_post(write: &mut Write<'_>, id: u64) -> Result<()> {
    let mut ids = stickies(write).await?.unwrap_or_default();
    let id = i64::try_from(id).unwrap_or(i64::MAX);
    if ids.contains(&id) {
        return Ok(());
    }
    ids.push(id);
    set_stickies(write, ids, "post_stuck", id).await
}

/// `unstick_post( $id )`.
pub async fn unstick_post(write: &mut Write<'_>, id: u64) -> Result<()> {
    let Some(mut ids) = stickies(write).await? else {
        return Ok(());
    };
    let Some(at) = ids
        .iter()
        .position(|&sticky| u64::try_from(sticky) == Ok(id))
    else {
        return Ok(());
    };
    let removed = ids.remove(at);
    set_stickies(write, ids, "post_unstuck", removed).await
}

/// `_reset_front_page_settings_for_post( $id )`.
async fn reset_front_page(write: &mut Write<'_>, id: u64, kind: Kind) -> Result<()> {
    if kind == Kind::Page {
        if site::option_int(write, "page_on_front").await? == id {
            let posts = Value::String(b"posts".to_vec());
            update_option(write, "show_on_front", &posts, None).await?;
            update_option(write, "page_on_front", &Value::Int(0), None).await?;
        }
        if site::option_int(write, "page_for_posts").await? == id {
            update_option(write, "page_for_posts", &Value::Int(0), None).await?;
        }
    }
    unstick_post(write, id).await
}

/// `wp_delete_comment( $id, true )` for each of the post's comments.
async fn delete_comments(write: &mut Write<'_>, ctx: &Context, id: u64) -> Result<()> {
    let comments = crate::comments::Context {
        now: ctx.now,
        home: &ctx.home,
        empty_trash_days: ctx.constants.empty_trash_days,
    };
    // wp_defer_comment_counting(): the post is counted once, after.
    let mut recount = false;
    for comment in write.post_comment_ids(id).await? {
        recount |= crate::comments::delete_comment_deferred(write, comments, comment).await?;
    }
    if recount {
        crate::comments::update_comment_count(write, id).await?;
    }
    Ok(())
}

/// `wp_trash_post( $id )`: whether the post went to the trash, or with
/// `EMPTY_TRASH_DAYS` at 0 was deleted.
pub async fn wp_trash_post(write: &mut Write<'_>, ctx: &Context, id: u64) -> Result<bool> {
    trash(write, ctx, id, None).await
}

/// [`wp_trash_post`] of a post of a type `registered` describes where an
/// extension registered it.
pub(super) async fn trash(
    write: &mut Write<'_>,
    ctx: &Context,
    id: u64,
    registered: Option<&PostType>,
) -> Result<bool> {
    if ctx.constants.empty_trash_days == 0 {
        return Box::pin(delete(write, ctx, (id, true), registered)).await;
    }
    fired::load(write, id).await?;
    let Some(post) = write.post(id).await? else {
        return Ok(false);
    };
    if post.status == "trash" {
        return Ok(false);
    }
    let previous = Value::String(post.status.clone().into_bytes());
    if actions::fired("pre_trash_post") {
        let count = write.post_comment_count(id).await?;
        let args = vec![fired::wp_post(id, &post, count), previous.clone()];
        let check = actions::apply_filters(write, "pre_trash_post", Value::Null, args);
        if check != Value::Null {
            return Ok(!check.is_empty());
        }
    }
    status_action(write, "wp_trash_post", id, &previous);
    let kind = Kind::of_registered(&post.post_type, registered)?;
    reset_front_page(write, id, kind).await?;
    add_metadata(write, Meta::Post, id, TRASH_STATUS, &previous, false).await?;
    let time = Value::Int(ctx.now);
    add_metadata(write, Meta::Post, id, TRASH_TIME, &time, false).await?;
    let to_trash = |args: &mut super::PostArgs| args.status = "trash".into();
    update(write, ctx, id, &to_trash, registered).await?;
    comment_action(write, "trash_post_comments", id);
    let comments = write.post_comments(id).await?;
    if !comments.is_empty() {
        let statuses = comments
            .into_iter()
            .map(|(comment, approved)| {
                let comment = i64::try_from(comment).unwrap_or(i64::MAX);
                (Key::Int(comment), Value::String(approved.into_bytes()))
            })
            .collect();
        let statuses = Value::Array(statuses);
        add_metadata(write, Meta::Post, id, COMMENTS_STATUS, &statuses, false).await?;
        write.trash_post_comments(id).await?;
        if actions::fired("trashed_post_comments") {
            let args = vec![Value::Int(id.cast_signed()), statuses];
            actions::do_action(write, "trashed_post_comments", args);
        }
    }
    status_action(write, "trashed_post", id, &previous);
    Ok(true)
}

fn comment_action(write: &mut Write<'_>, hook: &str, id: u64) {
    if actions::fired(hook) {
        actions::do_action(write, hook, vec![Value::Int(id.cast_signed())]);
    }
}

/// `do_action( $hook, $post_id, $previous_status )`.
fn status_action(write: &mut Write<'_>, hook: &str, id: u64, previous: &Value) {
    let args = vec![Value::Int(id.cast_signed()), previous.clone()];
    actions::do_action(write, hook, args);
}

/// The filter that may stop a post's restoring.
const PRE_UNTRASH: &str = "pre_untrash_post";

/// The filter of the status a post is restored with.
const UNTRASH_STATUS: &str = "wp_untrash_post_status";

/// The statuses core's posts are restored with where an extension answers.
const RESTORED: [&str; 5] = ["draft", "pending", "private", "publish", "future"];

/// The status post `id` is restored with, `status` unless `previous` asks
/// for the one it was `trashed` from, as [`UNTRASH_STATUS`] leaves it where
/// its answer is `served`.
fn untrash_status(
    write: &mut Write<'_>,
    (id, status): (u64, &str),
    (previous, trashed): (bool, &[u8]),
    served: impl Fn(&str) -> bool,
) -> String {
    let undone = Value::String(trashed.to_vec());
    let kept = match previous {
        true => String::from_utf8_lossy(trashed).into_owned(),
        false => status.to_string(),
    };
    if !actions::fired(UNTRASH_STATUS) {
        return kept;
    }
    let args = vec![Value::Int(id.cast_signed()), undone.clone()];
    // The screen adds its callback as it runs, so after an extension's of 10.
    let core = previous.then_some((11, undone));
    let given = Value::String(status.as_bytes().to_vec());
    let answer = actions::apply_filters_around(write, UNTRASH_STATUS, given, args, core);
    let answer = String::from_utf8_lossy(&answer.to_php_string()).into_owned();
    if served(&answer) { answer } else { kept }
}

/// `wp_untrash_post( $id )`: whether the post left the trash, as a draft,
/// or with the status it was trashed from when `previous`, as the
/// trashed notice's Undo asks (`wp_untrash_post_set_previous_status()`).
pub async fn wp_untrash_post(
    write: &mut Write<'_>,
    ctx: &Context,
    id: u64,
    previous: bool,
) -> Result<bool> {
    untrash(write, ctx, (id, previous), None).await
}

/// `wp_untrash_post( $id )` of a page, to a draft: false for no such page;
/// a post of another type is refused, as an extension's write of one is.
pub async fn wp_untrash_page(write: &mut Write<'_>, ctx: &Context, id: u64) -> Result<bool> {
    match write.post(id).await? {
        None => Ok(false),
        Some(post) if post.post_type != "page" => Err(Error::Refused("invalid_post_type")),
        Some(_) => untrash(write, ctx, (id, false), None).await,
    }
}

/// [`wp_untrash_post`] of a post of a type `registered` describes where an
/// extension registered it.
pub(super) async fn untrash(
    write: &mut Write<'_>,
    ctx: &Context,
    (id, previous): (u64, bool),
    registered: Option<&PostType>,
) -> Result<bool> {
    fired::load(write, id).await?;
    let Some(post) = write.post(id).await? else {
        return Ok(false);
    };
    if post.status != "trash" {
        return Ok(false);
    }
    let stored = get_metadata(write, Meta::Post, id, TRASH_STATUS).await?;
    let stored = stored.first().map(Value::to_php_string).unwrap_or_default();
    let trashed_from = Value::String(stored.clone());
    if actions::fired(PRE_UNTRASH) {
        let asked = vec![fired::get_post(write, id).await?, trashed_from.clone()];
        let check = actions::apply_filters(write, PRE_UNTRASH, Value::Null, asked);
        if check != Value::Null {
            return Ok(!check.is_empty());
        }
    }
    status_action(write, "untrash_post", id, &trashed_from);
    let attachment = post.post_type == "attachment";
    let served = |status: &str| match registered {
        Some(own) => own.serves(status),
        None => RESTORED.contains(&status) || attachment && status == "inherit",
    };
    let status = if attachment { "inherit" } else { "draft" };
    let status = untrash_status(write, (id, status), (previous, &stored), served);
    delete_post_meta(write, id, TRASH_STATUS).await?;
    delete_post_meta(write, id, TRASH_TIME).await?;
    let restored = |args: &mut super::PostArgs| args.status.clone_from(&status);
    update(write, ctx, id, &restored, registered).await?;
    // wp_untrash_post_comments().
    let stored = get_metadata(write, Meta::Post, id, COMMENTS_STATUS).await?;
    let statuses = stored.into_iter().next().unwrap_or_default();
    if statuses.is_empty() {
        status_action(write, "untrashed_post", id, &trashed_from);
        return Ok(true);
    }
    comment_action(write, "untrash_post_comments", id);
    // Meta is writable by an extension: only a comment of this post that
    // its trash left post-trashed comes back.
    let trashed: Vec<u64> = write
        .post_comments(id)
        .await?
        .into_iter()
        .filter(|(_, approved)| approved == "post-trashed")
        .map(|(comment, _)| comment)
        .collect();
    let mut groups: Vec<(Vec<u8>, Vec<u64>)> = Vec::new();
    for (comment, status) in statuses.as_array().unwrap_or_default() {
        let comment = Value::String(comment.to_php_string()).to_int();
        let comment = u64::try_from(comment).unwrap_or(0);
        if !trashed.contains(&comment) {
            continue;
        }
        let status = match status.to_php_string() {
            status if status == b"post-trashed" => b"0".to_vec(),
            status => status,
        };
        match groups.iter_mut().find(|(group, _)| *group == status) {
            Some((_, comments)) => comments.push(comment),
            None => groups.push((status, vec![comment])),
        }
    }
    for (status, comments) in groups {
        let status = String::from_utf8_lossy(&status).into_owned();
        write.set_comments_status(&comments, &status).await?;
    }
    delete_post_meta(write, id, COMMENTS_STATUS).await?;
    comment_action(write, "untrashed_post_comments", id);
    status_action(write, "untrashed_post", id, &trashed_from);
    Ok(true)
}

/// `_wp_delete_post_menu_item( $id )`, on `delete_post`.
async fn delete_menu_items(write: &mut Write<'_>, ctx: &Context, id: u64) -> Result<()> {
    for item in write.linked_menu_items(id, None).await? {
        Box::pin(delete(write, ctx, (item, true), None)).await?;
    }
    Ok(())
}

/// `_wp_delete_tax_menu_item( $id, $tt_id, $taxonomy )`, on `delete_term`.
pub(crate) async fn delete_term_menu_items(
    write: &mut Write<'_>,
    id: u64,
    taxonomy: &str,
) -> Result<()> {
    // What a menu item's deletion writes does not depend on who asks.
    let ctx = Context {
        user: 0,
        can_publish: false,
        home: Vec::new(),
        upload_host: Vec::new(),
        unfiltered_html: false,
        is_admin: false,
        constants: Constants::default(),
        now: crate::now(),
    };
    for item in write.linked_menu_items(id, Some(taxonomy)).await? {
        Box::pin(delete(write, &ctx, (item, true), None)).await?;
    }
    Ok(())
}

/// `wp_delete_object_term_relationships()` for posts and links.
pub(crate) async fn delete_relationships(
    write: &mut Write<'_>,
    id: u64,
    own: &[Registered],
) -> Result<()> {
    for taxonomy in own {
        let terms = write.object_terms(id, &taxonomy.name).await?;
        let terms: Vec<TermRef<'_>> = terms.iter().map(|&(id, _)| TermRef::Id(id)).collect();
        wp_remove_object_terms(write, id, &terms, taxonomy).await?;
    }
    Ok(())
}

/// `wp_delete_post( $id, true )` of one post of `kind`, its revisions
/// deleted where PHP's `wp_delete_post_revision()` deletes them, and the
/// terms of the taxonomies an extension registered for its type.
pub(super) async fn delete_one(
    write: &mut Write<'_>,
    ctx: &Context,
    (id, kind): (u64, Kind),
    own: &[Registered],
) -> Result<()> {
    let post = super::existing(write, id).await?;
    let hooks = [
        "before_delete_post",
        "delete_post",
        "deleted_post",
        "clean_post_cache",
    ];
    let value = match hooks.iter().any(|hook| actions::fired(hook)) {
        true => fired::wp_post(id, &post, write.post_comment_count(id).await?),
        false => Value::Null,
    };
    fired::post_action(write, "before_delete_post", (id, &value), &[]);
    reset_front_page(write, id, kind).await?;
    if kind == Kind::Page && site::option_int(write, "wp_page_for_privacy_policy").await? == id {
        update_option(write, "wp_page_for_privacy_policy", &Value::Int(0), None).await?;
    }
    delete_post_meta(write, id, TRASH_STATUS).await?;
    delete_post_meta(write, id, TRASH_TIME).await?;
    site::delete_object_terms(write, id, kind.taxonomies()).await?;
    delete_relationships(write, id, own).await?;
    // The children as they were read before they move up, for their actions.
    let mut children = Vec::new();
    if kind.hierarchical() && actions::fired("clean_post_cache") {
        for child in write.child_ids(id, &post.post_type).await? {
            children.push((child, fired::get_post(write, child).await?));
        }
    }
    if kind.hierarchical() {
        write
            .reparent_posts(id, &post.post_type, post.parent)
            .await?;
    }
    for revision in write.child_ids(id, "revision").await? {
        Box::pin(delete_one(write, ctx, (revision, Kind::Revision), &[])).await?;
    }
    write.reparent_posts(id, "attachment", post.parent).await?;
    delete_comments(write, ctx, id).await?;
    delete_object_meta(write, Meta::Post, id).await?;
    actions::do_action_at(
        write,
        "delete_post",
        || vec![Value::Int(id.cast_signed()), value.clone()],
        10,
        async |write| {
            delete_menu_items(write, ctx, id).await?;
            // block_core_calendar_update_has_published_post_on_delete().
            if post.status == "publish" && kind == Kind::Post {
                hooks::update_has_published_posts(write).await?;
            }
            Ok(())
        },
    )
    .await?;
    write.delete_post(id).await?;
    fired::post_action(write, "deleted_post", (id, &value), &[]);
    write.uncache_post(id);
    fired::post_action(write, "clean_post_cache", (id, &value), &[]);
    for (child, value) in children {
        write.uncache_post(child);
        fired::post_action(write, "clean_post_cache", (child, &value), &[]);
    }
    let future = cron::args(Some(id));
    cron::wp_clear_scheduled_hook(write, "publish_future_post", &future).await?;
    crate::rewrite::random_content_flush(write, id, None, Some(&post)).await?;
    Ok(())
}

/// `wp_delete_post( $id, $force )`: whether the post was deleted, or
/// trashed when not forced.
pub async fn wp_delete_post(
    write: &mut Write<'_>,
    ctx: &Context,
    id: u64,
    force: bool,
) -> Result<bool> {
    delete(write, ctx, (id, force), None).await
}

/// [`wp_delete_post`] of a post of a type `registered` describes where an
/// extension registered it.
pub(crate) async fn delete(
    write: &mut Write<'_>,
    ctx: &Context,
    post: (u64, bool),
    registered: Option<&PostType>,
) -> Result<bool> {
    let types: &[PostType] = registered.map_or(&[], std::slice::from_ref);
    delete_from(write, ctx, post, types).await
}

/// Resolve the current row's type when a deletion can span several types.
pub(crate) async fn delete_from(
    write: &mut Write<'_>,
    ctx: &Context,
    (id, force): (u64, bool),
    types: &[PostType],
) -> Result<bool> {
    let Some(post) = write.post(id).await? else {
        return Ok(false);
    };
    let registered = types.iter().find(|own| own.name() == post.post_type);
    let kind = Kind::of_registered(&post.post_type, registered)?;
    // An attachment's files go with it: see `wp_delete_attachment()`.
    if kind == Kind::Attachment {
        return Err(Error::Unported("an attachment through wp_delete_post()"));
    }
    let to_trash = !force && ctx.constants.empty_trash_days != 0;
    if to_trash && matches!(kind, Kind::Post | Kind::Page) && post.status != "trash" {
        return Box::pin(trash(write, ctx, id, None)).await;
    }
    let own = super::own_taxonomies(registered, &post.post_type);
    delete_one(write, ctx, (id, kind), &own).await?;
    Ok(true)
}

/// What `wp_delete_attachment()` did.
#[derive(Debug, PartialEq, Eq)]
pub enum AttachmentDeleted {
    /// It went to the trash (`MEDIA_TRASH`).
    Trashed,
    /// Its rows were deleted. The files `wp_delete_attachment_files()`
    /// deletes once they are, each with the folder it must be within, as
    /// paths under the uploads folder.
    Deleted(Vec<(Vec<u8>, Vec<u8>)>),
}

impl AttachmentDeleted {
    /// The files to delete once the rows are: none for a trashed attachment.
    pub fn files(self) -> Vec<(Vec<u8>, Vec<u8>)> {
        match self {
            AttachmentDeleted::Trashed => Vec::new(),
            AttachmentDeleted::Deleted(files) => files,
        }
    }
}

/// `dirname()` of a relative path: `.` for a bare name.
fn dirname(path: &[u8]) -> Vec<u8> {
    match path.iter().rposition(|&b| b == b'/') {
        Some(at) => path.get(..at).unwrap_or_default().to_vec(),
        None if path.is_empty() => Vec::new(),
        None => b".".to_vec(),
    }
}

/// `path_join( $base, $path )` of a relative `path`.
fn path_join(base: &[u8], path: &[u8]) -> Vec<u8> {
    let base = base.strip_suffix(b"/").unwrap_or(base);
    [base, b"/", path].concat()
}

/// The files of an attachment at `file` with metadata `meta` and backup
/// sizes `backups`, as `wp_delete_attachment_files()` deletes them.
fn attachment_files(file: &[u8], meta: &Value, backups: &Value) -> Result<Vec<(Vec<u8>, Vec<u8>)>> {
    // A file stored by its absolute path, or WordPress 2.6's `thumb`.
    if file.first() == Some(&b'/') || meta.get_str("thumb").is_some_and(|t| !t.is_empty()) {
        return Err(Error::Unported("an attachment's file by its absolute path"));
    }
    let name = hyscribe_phpser::wp_basename(file);
    let folder = dirname(file);
    let beside =
        |other: &Value| hyscribe_render::template::replace(file, &name, &other.to_php_string());
    let mut files = Vec::new();
    let sizes = meta.get_str("sizes").and_then(Value::as_array);
    for (_, size) in sizes.unwrap_or_default() {
        let sized = size.get_str("file").cloned().unwrap_or_default();
        files.push((beside(&sized), folder.clone()));
    }
    for key in [
        "original_image",
        "source_image",
        "animated_video",
        "animated_video_poster",
    ] {
        // Only `original_image` is taken when it is not a string.
        let other = meta.get_str(key).filter(|other| {
            !other.is_empty() && (key == "original_image" || other.as_bytes().is_some())
        });
        files.extend(other.map(|other| (beside(other), folder.clone())));
    }
    if let Some(backups) = backups.as_array() {
        let stored = meta.get_str("file").map(Value::to_php_string);
        let folder = dirname(&stored.unwrap_or_default());
        for (_, backup) in backups {
            let backup = backup.get_str("file").map(Value::to_php_string);
            let backup = path_join(&folder, &backup.unwrap_or_default());
            files.push((backup, folder.clone()));
        }
    }
    files.push((file.to_vec(), Vec::new()));
    Ok(files)
}

/// Whether `esc_url_raw()` leaves `url` as it is: every byte is one it
/// keeps whatever the URL's parts are.
fn plain_url(url: &[u8]) -> bool {
    url.iter()
        .all(|b| b.is_ascii_alphanumeric() || b"-._~:/".contains(b))
}

/// What `_delete_attachment_theme_mod( $id )` does on `delete_attachment`
/// for the active theme: the logo, the header image and the background
/// image that are the attachment's go from the theme's mods, and the Site
/// Logo option goes with the logo, or with the last mod of a theme that
/// supports a custom logo (`_delete_site_logo_on_remove_theme_mods()`). The attachment's URL is
/// `wp_get_attachment_url()`'s, from its `file` and `guid`.
async fn delete_attachment_theme_mod(
    write: &mut Write<'_>,
    id: u64,
    (file, guid): (&[u8], &[u8]),
) -> Result<()> {
    let stylesheet = write.option_value("stylesheet").await?.unwrap_or_default();
    let stylesheet = crate::themes::text(&stylesheet);
    // The theme's name only tells a mods option kept under it, which is
    // not ported, and a site that has none names the stylesheet.
    let Some(mut mods) = crate::themes::theme_mods_lookup(write, &stylesheet, &stylesheet).await?
    else {
        return Err(Error::Unported("theme mods that are not an array"));
    };
    let mod_of = |mods: &[(Key, Value)], name: &str| {
        let wanted = crate::themes::key(name);
        let found = mods.iter().find(|(known, _)| *known == wanted);
        found.map(|(_, value)| value.clone())
    };
    // `_override_custom_logo_theme_mod()`: a stored Site Logo answers for
    // the theme's own logo.
    let logo = match write.option_value("site_logo").await? {
        Some(site_logo) => Some(Value::String(site_logo)),
        None => mod_of(&mods, "custom_logo"),
    };
    let logo = logo.is_some_and(|logo| logo.to_int() == id.cast_signed());
    let mut images = Vec::new();
    for name in ["header_image", "background_image"] {
        let image = mod_of(&mods, name).filter(|image| !image.is_empty());
        match image {
            // `get_header_image()` picks one of the images at random.
            Some(Value::String(url)) if url.starts_with(b"random-") => {
                return Err(Error::Unported("a random header image"));
            }
            Some(Value::String(url)) if plain_url(&url) => images.push((name, url)),
            Some(_) => return Err(Error::Unported("a header or background image's URL")),
            None => {}
        }
    }
    let mut removed: Vec<&str> = Vec::new();
    if logo {
        removed.extend(["custom_logo", "header_text"]);
    }
    if !images.is_empty() {
        let base = upload_baseurl(write).await?;
        // An attachment with no file and no GUID has no URL, which no image is.
        let url = hyscribe_render::attachment::file_url(file, || guid.to_vec(), &base);
        let url = url.unwrap_or_default();
        if !plain_url(&url) {
            return Err(Error::Unported("an attachment URL esc_url_raw() changes"));
        }
        for (name, image) in &images {
            if *image == url {
                removed.push(name);
                if *name == "header_image" {
                    removed.push("header_image_data");
                }
            }
        }
    }
    let before = mods.len();
    mods.retain(|(known, _)| {
        !removed
            .iter()
            .any(|name| *known == crate::themes::key(name))
    });
    if mods.len() != before {
        crate::themes::write_theme_mods(write, (&stylesheet, &stylesheet), &mods).await?;
    }
    let last = mods.is_empty() && before != 0;
    if logo || last && hyscribe_model::hooks::theme_supports("custom-logo") {
        delete_option(write, "site_logo").await?;
    }
    Ok(())
}

/// `wp_get_upload_dir()['baseurl']` from the site's options.
async fn upload_baseurl(write: &mut Write<'_>) -> Result<Vec<u8>> {
    let mut values = Vec::new();
    for name in ["upload_url_path", "siteurl", "upload_path"] {
        let value = crate::options::get_option(write, name).await?;
        values.push((name, value.to_php_string()));
    }
    let option = |name: &str| {
        let found = values.iter().find(|(known, _)| *known == name);
        found.map(|(_, value)| value.clone()).unwrap_or_default()
    };
    Ok(hyscribe_render::attachment::upload_baseurl(&option))
}

/// `wp_delete_attachment( $id, $force )`: what it did, or `None` where PHP
/// returns false, for a post that is missing or not an attachment.
pub async fn wp_delete_attachment(
    write: &mut Write<'_>,
    ctx: &Context,
    id: u64,
    force: bool,
) -> Result<Option<AttachmentDeleted>> {
    let post = write.post(id).await?;
    let Some(post) = post.filter(|post| post.post_type == "attachment") else {
        return Ok(None);
    };
    let trash = ctx.constants.empty_trash_days != 0 && ctx.constants.media_trash;
    if !force && trash && post.status != "trash" {
        let trashed = wp_trash_post(write, ctx, id).await?;
        return Ok(trashed.then_some(AttachmentDeleted::Trashed));
    }
    delete_post_meta(write, id, TRASH_STATUS).await?;
    delete_post_meta(write, id, TRASH_TIME).await?;
    let mut single = Vec::new();
    for key in [
        "_wp_attachment_metadata",
        "_wp_attachment_backup_sizes",
        "_wp_attached_file",
    ] {
        let values = get_metadata(write, Meta::Post, id, key).await?;
        single.push(values.into_iter().next().unwrap_or_default());
    }
    let mut single = single.into_iter();
    let (meta, backups) = (single.next(), single.next());
    let file = single.next().unwrap_or_default().to_php_string();
    let (meta, backups) = (meta.unwrap_or_default(), backups.unwrap_or_default());
    let files = attachment_files(&file, &meta, &backups)?;
    let hooks = [
        "delete_attachment",
        "delete_post",
        "deleted_post",
        "clean_post_cache",
    ];
    let value = match hooks.iter().any(|hook| actions::fired(hook)) {
        true => fired::wp_post(id, &post, write.post_comment_count(id).await?),
        false => Value::Null,
    };
    let args = || vec![Value::Int(id.cast_signed()), value.clone()];
    let named = Value::String(id.to_string().into_bytes());
    // _delete_attachment_theme_mod(), _wp_delete_edit_root_attachment_id().
    let core = async |write: &mut Write<'_>| {
        delete_attachment_theme_mod(write, id, (&file, &post.guid)).await?;
        let root = "_wp_attachment_edit_root_id";
        delete_metadata(write, Meta::Post, 0, root, &named, true).await?;
        Ok(())
    };
    actions::do_action_at(write, "delete_attachment", args, 10, core).await?;
    site::delete_object_terms(write, id, &[Taxonomy::Category, Taxonomy::PostTag]).await?;
    delete_relationships(write, id, &Registered::linked("attachment")).await?;
    delete_metadata(write, Meta::Post, 0, "_thumbnail_id", &named, true).await?;
    delete_comments(write, ctx, id).await?;
    delete_object_meta(write, Meta::Post, id).await?;
    let core = async |write: &mut Write<'_>| delete_menu_items(write, ctx, id).await;
    actions::do_action_at(write, "delete_post", args, 10, core).await?;
    write.delete_post(id).await?;
    fired::post_action(write, "deleted_post", (id, &value), &[]);
    write.uncache_post(id);
    fired::post_action(write, "clean_post_cache", (id, &value), &[]);
    Ok(Some(AttachmentDeleted::Deleted(files)))
}

#[cfg(test)]
mod tests;
