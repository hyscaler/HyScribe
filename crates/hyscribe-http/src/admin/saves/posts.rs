// SPDX-License-Identifier: AGPL-3.0-or-later

//! The posts and pages lists' writes: `post.php`'s trash, restore and
//! delete, `edit.php`'s bulk actions with Empty Trash and Bulk Edit, and
//! Quick Edit, `admin-ajax.php`'s `inline-save`.

use hyscribe_admin::actions::{Asked, action};
use hyscribe_admin::own_taxonomies::TaxonomyScreen;
use hyscribe_admin::posts::Answer;
use hyscribe_admin::revisions::RevisionArgs;
use hyscribe_auth::caps::taxonomy_cap;
use hyscribe_config::Constants;
use hyscribe_db::{DbError, Meta, PostFields, Write};
use hyscribe_phpser::{
    Key, Value, absint, add_query_arg, addslashes, lookup, remove_query_arg, wp_slash,
};
use hyscribe_render::date::{Zone, format_unix, stored_unix};
use hyscribe_write::actions::{apply_filters, fired};
use hyscribe_write::caps::Caps;
use hyscribe_write::options::update_metadata;
pub(super) use hyscribe_write::posts::lock_holder as locked;
use hyscribe_write::posts::{
    Context, PostArgs, PostType, Prepared, Removal, set_post_format, stick_post, unstick_post,
    upgrade_revisions, wp_autosave_registered_post, wp_checkdate, wp_delete_post,
    wp_insert_registered_post, wp_remove_registered_post, wp_restore_post_revision, wp_trash_post,
    wp_unique_post_slug, wp_untrash_post, wp_update_core_post_data, wp_update_post,
    wp_update_post_data,
};
use hyscribe_write::terms::{Registered, Taxonomy, TermList, TermRef, wp_set_post_terms};
use hyscribe_write::{Error, wp_timezone};

use super::terms::taken;
use super::{Acting, Ajax, Saving, Stop, classic, id_of, read, referer, text};

/// The fields read as text, where PHP fails on an array.
const TEXTS: [&str; 26] = [
    "post_title",
    "post_name",
    "post_date",
    "post_date_gmt",
    "post_content",
    "post_content_filtered",
    "post_excerpt",
    "post_status",
    "_status",
    "comment_status",
    "ping_status",
    "post_password",
    "to_ping",
    "pinged",
    "page_template",
    "aa",
    "mm",
    "jj",
    "hh",
    "mn",
    "ss",
    "content",
    "excerpt",
    "trackback_url",
    "metakeyselect",
    "metakeyinput",
];

/// Refuses as not ported an array for a field of [`TEXTS`].
pub(super) fn sent_as_text(fields: &Data) -> Result<(), Error> {
    let array = |name: &&str| matches!(fields.get(name), Some(Value::Array(_)));
    match TEXTS.iter().any(array) {
        true => Err(Error::Unported("an array for a field that is text")),
        false => Ok(()),
    }
}

/// The statuses `get_post_status_object()` finds.
const STATUSES: [&str; 12] = [
    "publish",
    "future",
    "draft",
    "pending",
    "private",
    "trash",
    "auto-draft",
    "inherit",
    "request-pending",
    "request-confirmed",
    "request-failed",
    "request-completed",
];

/// `add_query_arg()`'s arguments.
type QueryArgs<'a> = [(&'a [u8], Option<&'a [u8]>)];

/// `str_contains( $url, $file )`, for hs-admin's path of `file` too.
pub(super) fn mentions(url: &[u8], file: &str) -> bool {
    let has = |part: &[u8]| url.windows(part.len()).any(|window| window == part);
    let path = format!("/hs-admin/{}", file.trim_end_matches(".php"));
    let at = url
        .windows(path.len())
        .position(|window| window == path.as_bytes());
    let ends = at.map(|at| url.get(at + path.len()));
    has(file.as_bytes()) || matches!(ends, Some(None | Some(b'?' | b'#')))
}

/// `current_user_can( 'unfiltered_html' )` of `user` in the action, which
/// `kses_init()` asks.
pub(super) async fn unfiltered_html(
    write: &mut Write<'_>,
    user: u64,
    constants: Constants,
) -> Result<bool, DbError> {
    let caps = Caps::load(write, user, None, constants).await?;
    Ok(caps.can("unfiltered_html", &[]))
}

/// The action's context for posts of `post_type`.
pub(super) fn context(
    asked: &Asked,
    site: &dyn Acting,
    (caps, post_type): (&Caps, &str),
) -> Context {
    Context {
        can_publish: caps.can_type("publish_posts", post_type),
        unfiltered_html: caps.can("unfiltered_html", &[]),
        ..super::dashboard::context(
            asked.user,
            asked.home,
            &site.admin_url(""),
            site.constants(),
        )
    }
}

/// The post the request names, which its checks found.
pub(super) async fn existing(write: &mut Write<'_>, id: u64) -> Result<PostFields, Error> {
    let post = write.post(id).await?;
    post.ok_or(Error::Unported("a post gone since its checks"))
}

/// The post type `name` where an extension registered it, as the writes
/// take it from core's own screens.
pub(super) fn registered(site: &dyn Acting, name: &str) -> Result<Option<PostType>, Error> {
    let own = site.registered_post_types();
    let own = own.iter().find(|own| own.name == name);
    let kind = own.map(crate::extensions::write_type).transpose()?;
    Ok(kind.map(PostType::with_core_statuses))
}

/// What `current_user_can()` reads in the action, and the post `post` if
/// there is one.
pub(super) async fn load_caps(
    write: &mut Write<'_>,
    (asked, site): (&Asked<'_>, &dyn Acting),
    post: Option<u64>,
) -> Result<Caps, DbError> {
    Caps::load(write, asked.user, post, site.constants()).await
}

/// `wp_trash_post()`, `wp_untrash_post()` or `wp_delete_post()` of post
/// `id`, whichever type it is of: false for the post that is not there, or
/// that `wp_update_post()` refuses, as one with no title and no content.
/// An attachment whose deletion reaches `wp_delete_attachment()` deletes
/// its files once the rows are committed.
async fn remove(
    write: &mut Write<'_>,
    (ctx, site): (&Context, &dyn Acting),
    (id, removal): (u64, Removal),
) -> Result<bool, Error> {
    let Some(post) = write.post(id).await? else {
        return Ok(false);
    };
    let no_trash = ctx.constants.empty_trash_days == 0;
    let removed = match (registered(site, &post.post_type)?, removal) {
        (Some(kind), removal) => wp_remove_registered_post(write, ctx, id, removal, &kind).await,
        (None, Removal::Trash) if post.post_type == "attachment" && no_trash => {
            super::media::delete_attachment(write, (ctx, site), id, true).await
        }
        (None, Removal::Delete(force)) if post.post_type == "attachment" => {
            super::media::delete_attachment(write, (ctx, site), id, force).await
        }
        (None, Removal::Trash) => wp_trash_post(write, ctx, id).await,
        (None, Removal::Untrash) => wp_untrash_post(write, ctx, id, false).await,
        (None, Removal::UntrashPrevious) => wp_untrash_post(write, ctx, id, true).await,
        (None, Removal::Delete(force)) => wp_delete_post(write, ctx, id, force).await,
    };
    match removed {
        Err(Error::Refused(_)) => Ok(false),
        removed => removed,
    }
}

/// `post.php`'s action on the post the request names.
async fn post_php(
    write: &mut Write<'_>,
    (asked, site): (&Asked<'_>, &dyn Acting),
    action: &str,
) -> Result<Answer, Stop> {
    let id = lookup(asked.get, "post").or_else(|| lookup(asked.post, "post_ID"));
    let id = id_of(id);
    let post = existing(write, id).await?;
    let attachment = post.post_type == "attachment";
    let sendback = match referer(asked) {
        Some(referer) if !mentions(&referer, "post.php") && !mentions(&referer, "post-new.php") => {
            remove_query_arg(&[b"trashed", b"untrashed", b"deleted", b"ids"], &referer)
        }
        _ if attachment => site.admin_url("upload.php").into_bytes(),
        _ => add_query_arg(
            &[(b"post_type", Some(post.post_type.as_bytes()))],
            site.admin_url("edit.php").as_bytes(),
        ),
    };
    let caps = load_caps(write, (asked, site), None).await?;
    let ctx = context(asked, site, (&caps, &post.post_type));
    let id_text = id.to_string();
    let ids = (b"ids".as_slice(), Some(id_text.as_bytes()));
    let acting = (&ctx, site);
    let (done, failed, args): (bool, _, &QueryArgs) = match action {
        "trash" => (
            remove(write, acting, (id, Removal::Trash)).await?,
            "Error in moving the item to Trash.",
            &[(b"trashed", Some(b"1")), ids],
        ),
        "untrash" => (
            remove(write, acting, (id, Removal::Untrash)).await?,
            "Error in restoring the item from Trash.",
            &[(b"untrashed", Some(b"1")), ids],
        ),
        // An attachment goes to the trash with `MEDIA_TRASH`.
        _ if attachment => (
            super::media::delete_attachment(write, (&ctx, site), id, !ctx.constants.media_trash)
                .await?,
            "Error in deleting the attachment.",
            &[(b"deleted", Some(b"1"))],
        ),
        _ => (
            remove(write, acting, (id, Removal::Delete(true))).await?,
            "Error in deleting the item.",
            &[(b"deleted", Some(b"1"))],
        ),
    };
    if !done {
        return Err(Stop::Died(Answer::Died(failed)));
    }
    Ok(Answer::Redirect(text(&add_query_arg(args, &sendback))))
}

/// `revision.php?action=restore`: `wp_restore_post_revision()`, then the
/// post's edit screen with its notice.
pub(super) fn restore<'a>(
    write: &'a mut Write<'_>,
    asked: &'a Asked<'a>,
    site: &'a dyn Acting,
) -> Saving<'a> {
    Box::pin(async move {
        let args = RevisionArgs::read(&|name| asked.request(name).cloned());
        let id = args.map_or(0, |args| args.revision);
        let revision = existing(write, id).await?;
        let post = existing(write, revision.parent).await?;
        let own = registered(site, &post.post_type)?;
        if own.is_none() && !["post", "page"].contains(&post.post_type.as_str()) {
            return Err(Error::Unported("revisions of another type").into());
        }
        let caps = Caps::load(write, asked.user, None, site.constants()).await?;
        let ctx = context(asked, site, (&caps, &post.post_type));
        wp_restore_post_revision(write, &ctx, id, own.as_ref()).await?;
        let edit = site.admin_url(&format!("post.php?post={}&action=edit", revision.parent));
        let id = id.to_string();
        let args: &QueryArgs = &[(b"message", Some(b"5")), (b"revision", Some(id.as_bytes()))];
        Ok(Answer::Redirect(text(&add_query_arg(
            args,
            edit.as_bytes(),
        ))))
    })
}

/// `post.php?action=trash`.
pub(super) fn trash<'a>(
    write: &'a mut Write<'_>,
    asked: &'a Asked<'a>,
    site: &'a dyn Acting,
) -> Saving<'a> {
    Box::pin(post_php(write, (asked, site), "trash"))
}

/// `post.php?action=untrash`.
pub(super) fn untrash<'a>(
    write: &'a mut Write<'_>,
    asked: &'a Asked<'a>,
    site: &'a dyn Acting,
) -> Saving<'a> {
    Box::pin(post_php(write, (asked, site), "untrash"))
}

/// `post.php?action=delete`, and its Delete button.
pub(super) fn delete<'a>(
    write: &'a mut Write<'_>,
    asked: &'a Asked<'a>,
    site: &'a dyn Acting,
) -> Saving<'a> {
    Box::pin(post_php(write, (asked, site), "delete"))
}

/// `edit.php`'s IDs of the request: Empty Trash's, `ids` or `post`.
async fn bulk_ids(
    write: &mut Write<'_>,
    asked: &Asked<'_>,
    (doaction, post_type): (&[u8], &str),
) -> Result<Vec<Value>, Stop> {
    if doaction == b"delete_all" {
        let status = asked.request("post_status").map(Value::to_php_string);
        let mut status = text(&status.unwrap_or_default());
        status.retain(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
        if !STATUSES.contains(&status.as_str()) {
            return Ok(Vec::new());
        }
        let ids = write.status_post_ids(post_type, &status).await?;
        return Ok(ids
            .into_iter()
            .map(|id| Value::String(id.to_string().into_bytes()))
            .collect());
    }
    // The media list's IDs, and PHP's fatal errors: `explode()` and
    // `array_map()` of what is not a string, or an array.
    let ids = match (
        asked.request("media"),
        asked.request("ids"),
        asked.request("post"),
    ) {
        (None, Some(Value::String(ids)), _) => ids
            .split(|&b| b == b',')
            .map(|id| Value::String(id.to_vec()))
            .collect(),
        (None, None, Some(Value::Array(posts))) => posts
            .iter()
            .map(|(_, id)| Value::Int(id.to_int()))
            .collect(),
        (None, None, None) => Vec::new(),
        (None, None, Some(post)) if post.is_empty() => Vec::new(),
        _ => return Err(Error::Unported("IDs PHP cannot read").into()),
    };
    Ok(ids)
}

/// `add_query_arg()` of each of `names` with its count.
fn with_counts(names: &[&[u8]], counts: impl IntoIterator<Item = usize>, url: &[u8]) -> Vec<u8> {
    let counts: Vec<String> = counts.into_iter().map(|count| count.to_string()).collect();
    let args: Vec<(&[u8], Option<&[u8]>)> = names
        .iter()
        .zip(&counts)
        .map(|(name, count)| (*name, Some(count.as_bytes())))
        .collect();
    add_query_arg(&args, url)
}

/// `edit.php`'s trash, restore or delete of `ids` as `doaction`, each post
/// in turn: `sendback` with what was done.
async fn bulk_write(
    write: &mut Write<'_>,
    (asked, site): (&Asked<'_>, &dyn Acting),
    (ctx, doaction): (&Context, &[u8]),
    ids: &[Value],
    sendback: &[u8],
) -> Result<Vec<u8>, Stop> {
    let (denied, failed, done): (&str, &str, &[u8]) = match doaction {
        b"trash" => (
            "Sorry, you are not allowed to move this item to the Trash.",
            "Error in moving the item to Trash.",
            b"trashed",
        ),
        b"untrash" => (
            "Sorry, you are not allowed to restore this item from the Trash.",
            "Error in restoring the item from Trash.",
            b"untrashed",
        ),
        _ => (
            "Sorry, you are not allowed to delete this item.",
            "Error in deleting the item.",
            b"deleted",
        ),
    };
    let undo = lookup(asked.get, "doaction").and_then(Value::as_bytes) == Some(b"undo");
    let (mut count, mut skipped) = (0, 0);
    for id in ids {
        let post = id.is_numeric().then(|| u64::try_from(id.to_int()).ok());
        let caps = load_caps(write, (asked, site), post.flatten()).await?;
        if !caps.can("delete_post", std::slice::from_ref(id)) {
            return Err(Stop::Died(Answer::Died(denied)));
        }
        // Past its capability, the post is there.
        let id = u64::try_from(id.to_int()).unwrap_or_default();
        let written = match doaction {
            b"trash" if locked(write, id, asked.user, ctx.now).await?.is_some() => {
                skipped += 1;
                continue;
            }
            b"trash" => remove(write, (ctx, site), (id, Removal::Trash)).await?,
            b"untrash" if undo => {
                remove(write, (ctx, site), (id, Removal::UntrashPrevious)).await?
            }
            b"untrash" => remove(write, (ctx, site), (id, Removal::Untrash)).await?,
            _ => remove(write, (ctx, site), (id, Removal::Delete(false))).await?,
        };
        if !written {
            return Err(Stop::Died(Answer::Died(failed)));
        }
        count += 1;
    }
    if doaction != b"trash" {
        return Ok(with_counts(&[done], [count], sendback));
    }
    let listed: Vec<Vec<u8>> = ids.iter().map(Value::to_php_string).collect();
    let (trashed, listed, locked) = (count.to_string(), listed.join(&b','), skipped.to_string());
    let args: [(&[u8], Option<&[u8]>); 3] = [
        (b"trashed", Some(trashed.as_bytes())),
        (b"ids", Some(&listed)),
        (b"locked", Some(locked.as_bytes())),
    ];
    Ok(add_query_arg(&args, sendback))
}

/// `edit.php`'s bulk actions, Empty Trash and Bulk Edit.
pub(super) fn bulk<'a>(
    write: &'a mut Write<'_>,
    asked: &'a Asked<'a>,
    site: &'a dyn Acting,
) -> Saving<'a> {
    Box::pin(async move {
        let post_type = match asked.request("post_type").map(Value::to_php_string) {
            None => "post".to_string(),
            Some(name) => text(&name),
        };
        let post_type = post_type.as_str();
        // A list of posts, pages or a type an extension registered with a screen.
        let listed = ["post", "page"].contains(&post_type)
            || site
                .registered_types()
                .iter()
                .any(|own| own.show_ui && own.name == post_type);
        if !listed {
            return Err(Error::Unported("a list of another post type").into());
        }
        // Back-compat for viewing comments of an entry.
        for name in ["p", "attachment_id", "page_id"] {
            if let Some(id) = asked.request(name).filter(|id| !id.is_empty()) {
                let path = format!("edit-comments.php?p={}", absint(id));
                return Ok(Answer::Redirect(site.admin_url(&path)));
            }
        }
        // `remove_query_arg()` of no referer acts on the request's URI.
        let base = referer(asked).unwrap_or_else(|| addslashes(asked.uri));
        let notices: [&[u8]; 5] = [b"trashed", b"untrashed", b"deleted", b"locked", b"ids"];
        let paged = asked.request("paged").map_or(0, absint).max(1).to_string();
        let mut sendback = remove_query_arg(&notices, &base);
        sendback = add_query_arg(&[(b"paged", Some(paged.as_bytes()))], &sendback);
        if mentions(&sendback, "post.php") {
            let new = match post_type {
                "post" => "post-new.php".to_string(),
                _ => format!("post-new.php?post_type={post_type}"),
            };
            sendback = site.admin_url(&new).into_bytes();
        }
        let doaction = action("edit", asked);
        let ids = bulk_ids(write, asked, (&doaction, post_type)).await?;
        if ids.is_empty() {
            return Ok(Answer::Redirect(text(&sendback)));
        }
        let caps = load_caps(write, (asked, site), None).await?;
        match &doaction[..] {
            b"edit" if asked.request("bulk_edit").is_some() => {
                let done = bulk_edit_posts(write, (asked, site), (&caps, post_type)).await?;
                let names: [&[u8]; 3] = [b"updated", b"skipped", b"locked"];
                sendback = with_counts(&names, done, &sendback);
            }
            b"trash" | b"untrash" | b"delete" | b"delete_all" => {
                let ctx = context(asked, site, (&caps, post_type));
                let acting = (&ctx, &doaction[..]);
                sendback = bulk_write(write, (asked, site), acting, &ids, &sendback).await?;
            }
            _ => {}
        }
        let kept: [&[u8]; 10] = [
            b"action",
            b"action2",
            b"tags_input",
            b"post_author",
            b"comment_status",
            b"ping_status",
            b"_status",
            b"post",
            b"bulk_edit",
            b"post_view",
        ];
        Ok(Answer::Redirect(text(&remove_query_arg(&kept, &sendback))))
    })
}

/// A request's fields as `edit_post()` and `bulk_edit_posts()` change them;
/// a field set to null is not set.
#[derive(Clone)]
pub(super) struct Data(pub(super) Vec<(Key, Value)>);

impl Data {
    /// `$data[ $name ]` when `isset()`.
    pub(super) fn get(&self, name: &str) -> Option<&Value> {
        lookup(&self.0, name).filter(|value| **value != Value::Null)
    }

    /// `! empty( $data[ $name ] )`.
    pub(super) fn filled(&self, name: &str) -> bool {
        self.get(name).is_some_and(|value| !value.is_empty())
    }

    /// `$data[ $name ]` as a string, if set: one of [`TEXTS`], which
    /// [`sent_as_text`] keeps from being an array.
    pub(super) fn text(&self, name: &str) -> Option<Vec<u8>> {
        self.get(name).map(Value::to_php_string)
    }

    /// `isset( $data[ $name ] ) && '' !== $data[ $name ]`: a button pressed.
    fn pressed(&self, name: &str) -> bool {
        self.get(name)
            .is_some_and(|value| value.as_bytes() != Some(b""))
    }

    /// The comments and pings not sent as open, closed.
    pub(super) fn close(&mut self) {
        for name in ["comment_status", "ping_status"] {
            if self.get(name).is_none() {
                self.set(name, Value::String(b"closed".to_vec()));
            }
        }
    }

    pub(super) fn set(&mut self, name: &str, value: Value) {
        let key = Key::from_php_string(name.as_bytes().to_vec());
        super::put(&mut self.0, key, value);
    }

    fn unset(&mut self, name: &str) {
        let key = Key::from_php_string(name.as_bytes().to_vec());
        self.0.retain(|(found, _)| *found != key);
    }
}

/// The given status as a key, but `inherit`, which is left out.
fn inherited(data: &mut Data) {
    if data.filled("post_status") {
        let status = hyscribe_kses::sanitize_key(&data.text("post_status").unwrap_or_default());
        match status.as_str() {
            "inherit" => data.unset("post_status"),
            _ => data.set("post_status", Value::String(status.into_bytes())),
        }
    }
}

/// What `_wp_translate_postdata()` and `edit_post()` read beside the data.
pub(super) struct Saved<'a> {
    pub(super) caps: &'a Caps,
    pub(super) post: &'a PostFields,
    pub(super) id: u64,
    /// Its type, where an extension registered it.
    pub(super) kind: Option<&'a PostType>,
    pub(super) zone: Zone,
    pub(super) now: i64,
}

/// What `edit_post()` saves.
pub(super) struct Edit {
    pub(super) data: Data,
    /// `DOING_AUTOSAVE`: no revision is made.
    pub(super) autosave: bool,
}

/// Whether `data` leaves the post under its `current` parent, or under one
/// the user may read, which PHP does not check: the lists name the parent.
async fn parent_allowed(
    write: &mut Write<'_>,
    (user, constants): (u64, Constants),
    current: u64,
    data: &Data,
) -> Result<bool, Error> {
    let parent = data.get("post_parent").map_or(0, Value::to_int);
    // A negative parent is saved as none.
    let parent = u64::try_from(parent).unwrap_or_default();
    if parent == 0 || parent == current {
        return Ok(true);
    }
    let found = write.post(parent).await?;
    // An attachment's status, which reading it goes by, may be its parent's.
    let cap = match found {
        Some(found) if found.post_type == "attachment" => "edit_post",
        _ => "read_post",
    };
    let caps = Caps::load(write, user, Some(parent), constants).await?;
    Ok(caps.can(cap, &[Value::Int(parent.cast_signed())]))
}

/// The date's parts, `aa` to `ss`: integers as PHP reads them, or none;
/// a part that is not a whole number is not ported.
fn units(data: &Data) -> Result<[Option<i64>; 6], Error> {
    let parts = ["aa", "mm", "jj", "hh", "mn", "ss"].map(|name| data.text(name));
    let whole = |part: &Vec<u8>| {
        let trimmed = String::from_utf8_lossy(part).trim().to_string();
        let digits = trimmed.strip_prefix(['-', '+']).unwrap_or(&trimmed);
        !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())
    };
    if !parts.iter().flatten().all(whole) {
        return Err(Error::Unported("a date part that is not a whole number"));
    }
    Ok(parts.map(|part| part.map(|part| Value::String(part).to_int())))
}

/// The statuses a list's save never gives a post: PHP saves them as asked
/// (`auto-draft` as a draft). `inherit`, an attachment's own, is dropped by
/// `edit_post()` before this, as in PHP.
const INTERNAL: [&str; 5] = [
    "auto-draft",
    "request-pending",
    "request-confirmed",
    "request-failed",
    "request-completed",
];

/// Why the post `id` may not be given the status `key`, a deliberate
/// difference from PHP (docs/COMPATIBILITY.md): the Trash needs
/// `delete_post`, and an internal status is never given; none when it may.
pub(super) fn status_refusal(caps: &Caps, id: u64, key: &str) -> Option<&'static str> {
    if INTERNAL.contains(&key) {
        return Some("Invalid post status.");
    }
    let deletes = || caps.can("delete_post", &[Value::Int(id.cast_signed())]);
    let refused = "Sorry, you are not allowed to move this item to the Trash.";
    (key == "trash" && !deletes()).then_some(refused)
}

/// `_wp_translate_postdata( true, $data )`: the data, or its error message.
pub(super) fn translate(
    saved: &Saved,
    mut data: Data,
    user: u64,
) -> Result<Result<Data, &'static str>, Error> {
    let (caps, post) = (saved.caps, saved.post);
    let page = post.post_type == "page";
    data.set(
        "ID",
        Value::Int(i64::try_from(saved.id).unwrap_or_default()),
    );
    for (from, to) in [("content", "post_content"), ("excerpt", "post_excerpt")] {
        if let Some(value) = data.get(from).cloned() {
            data.set(to, value);
        }
    }
    if let Some(parent) = data.get("parent_id").map(Value::to_int) {
        data.set("post_parent", Value::Int(parent));
    }
    if let Some(urls) = data.get("trackback_url").cloned() {
        data.set("to_ping", urls);
    }
    let me = i64::try_from(user).unwrap_or_default();
    data.set("user_ID", Value::Int(me));
    let given = |name| data.get(name).filter(|author| !author.is_empty());
    let author = match given("post_author_override").or_else(|| given("post_author")) {
        Some(author) => author.to_int(),
        None => me,
    };
    data.set("post_author", Value::Int(author));
    if author != me && !caps.can_type("edit_others_posts", &post.post_type) {
        return Ok(Err(if page {
            "Sorry, you are not allowed to edit pages as this user."
        } else {
            "Sorry, you are not allowed to edit posts as this user."
        }));
    }
    let mut status = data.text("post_status");
    if data.filled("post_status") {
        let key = hyscribe_kses::sanitize_key(&status.take().unwrap_or_default());
        if let Some(refused) = status_refusal(caps, saved.id, &key) {
            return Ok(Err(refused));
        }
        let key = if key == "auto-draft" {
            "draft".into()
        } else {
            key
        };
        let own = saved.kind.is_some_and(|kind| kind.serves(&key));
        let known = own || STATUSES.contains(&key.as_str());
        status = known.then(|| key.into_bytes());
    }
    for (button, given) in [
        ("saveasdraft", "draft"),
        ("saveasprivate", "private"),
        ("publish", "publish"),
        ("advanced", "draft"),
        ("pending", "pending"),
    ] {
        let kept = button == "publish" && status.as_deref() == Some(b"private");
        if data.pressed(button) && !kept {
            status = Some(given.as_bytes().to_vec());
        }
    }
    let previous = post.status.as_bytes();
    let publishes = caps.can_type("publish_posts", &post.post_type);
    if status.as_deref() == Some(b"private") && !publishes {
        status = Some(previous.to_vec());
    }
    // The callers checked `edit_post` already.
    let published = |status: &[u8]| status == b"publish" || status == b"future";
    if status.as_deref().is_some_and(published) && !publishes && !published(previous) {
        status = Some(b"pending".to_vec());
    }
    let status = status.unwrap_or_else(|| match previous {
        b"auto-draft" => b"draft".to_vec(),
        previous => previous.to_vec(),
    });
    data.set("post_status", Value::String(status));
    if data.get("post_password").is_some() && !publishes {
        data.unset("post_password");
    }
    // The callers set `comment_status` and `ping_status` already.
    for name in ["aa", "mm", "jj", "hh", "mn"] {
        let hidden = data
            .get(&format!("hidden_{name}"))
            .filter(|value| !value.is_empty());
        if hidden.is_some_and(|hidden| Some(hidden) != data.get(name)) {
            data.set("edit_date", Value::String(b"1".to_vec()));
            break;
        }
    }
    if data.filled("edit_date") {
        let gm = |format: &str| {
            Value::String(format_unix(format, saved.now, Zone::Utc).into_bytes()).to_int()
        };
        let positive = |value: Option<i64>, default: &str| {
            value.filter(|&v| v > 0).unwrap_or_else(|| gm(default))
        };
        let wrapped = |value: Option<i64>, limit: i64| {
            value.map_or(0, |v| if v > limit { v - limit - 1 } else { v })
        };
        let [year, month, day, hour, minute, second] = units(&data)?;
        let year = positive(year, "Y");
        let month = positive(month, "n");
        let day = positive(day.map(|day| day.min(31)), "j");
        let (hour, minute, second) = (wrapped(hour, 23), wrapped(minute, 59), wrapped(second, 59));
        let date = format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02}");
        let calendar = |value: i64| u32::try_from(value).unwrap_or_default();
        if !wp_checkdate(calendar(month), calendar(day), calendar(year)) {
            return Ok(Err("Invalid date."));
        }
        if post.date == date {
            data.set("edit_date", Value::Bool(false));
            data.unset("post_date");
            data.unset("post_date_gmt");
        } else {
            let gmt = format_unix("Y-m-d H:i:s", stored_unix(&date, saved.zone), Zone::Utc);
            data.set("edit_date", Value::Bool(true));
            data.set("post_date", Value::String(date.into_bytes()));
            data.set("post_date_gmt", Value::String(gmt.into_bytes()));
        }
    }
    if data.get("post_category").is_some() && !caps.can("edit_posts", &[]) {
        data.unset("post_category");
    }
    Ok(Ok(data))
}

/// A post's type as the writes take it.
#[derive(Clone, Copy)]
pub(super) enum Typed<'a> {
    /// A post or a page, by its name.
    Core(&'a str),
    /// A type an extension registered.
    Own(&'a PostType),
}

impl Typed<'_> {
    /// `wp_update_post()` of the post `id` as `change` has it, past its
    /// `wp_insert_post_data` filter and before it is stored.
    pub(super) async fn updated(
        self,
        write: &mut Write<'_>,
        (ctx, id): (&Context, u64),
        change: &dyn Fn(&mut PostArgs),
    ) -> Result<Prepared, Error> {
        let mut prepared = match self {
            Typed::Core(name) => wp_update_core_post_data(write, ctx, (id, name), change).await?,
            Typed::Own(kind) => wp_update_post_data(write, ctx, id, change, kind).await?,
        };
        prepared.filter(write);
        Ok(prepared)
    }
}

/// What the classic editor's types are given beside an attachment: the terms
/// in `tax_input` of an extension's taxonomies, IDs of a hierarchical one,
/// else the names as sent, then the featured image.
type Given<'a> = (Typed<'a>, Vec<(Registered, Value)>, Option<u64>);

/// `wp_update_post( $data )` of the translated data, with its terms of
/// `tax_input` (category IDs and tag IDs or names, slashed).
async fn update(
    write: &mut Write<'_>,
    (ctx, id): (&Context, u64),
    Edit { data, autosave }: &Edit,
    (terms, given): (&[(Taxonomy, Vec<Value>)], Option<Given<'_>>),
    listed: Option<Vec<Vec<u8>>>,
) -> Result<(), Error> {
    let field = |name| data.text(name);
    let int = |name: &str| data.get(name).map(Value::to_int);
    let (title, name, date, date_gmt) = (
        field("post_title"),
        field("post_name"),
        field("post_date"),
        field("post_date_gmt"),
    );
    let (content, filtered, excerpt, status) = (
        field("post_content"),
        field("post_content_filtered"),
        field("post_excerpt"),
        field("post_status"),
    );
    let (comments, pings, password, to_ping, pinged, template) = (
        field("comment_status"),
        field("ping_status"),
        field("post_password"),
        field("to_ping"),
        field("pinged"),
        field("page_template"),
    );
    let category = match data.get("post_category") {
        Some(Value::Array(ids)) => Some(
            ids.iter()
                .filter_map(|(_, id)| u64::try_from(id.to_int()).ok())
                .collect::<Vec<u64>>(),
        ),
        _ => None,
    };
    // `_wp_translate_postdata()` set the author.
    let author = data.get("post_author").map_or(0, Value::to_int);
    let (parent, order) = (int("post_parent"), int("menu_order"));
    let edit_date = data.filled("edit_date");
    let tags = data.get("tags_input").cloned().map(wp_slash);
    let lossy = |value: &Option<Vec<u8>>| value.as_deref().map(text);
    let (date, date_gmt, status, comments, pings) = (
        lossy(&date),
        lossy(&date_gmt),
        lossy(&status),
        lossy(&comments),
        lossy(&pings),
    );
    let change = |args: &mut PostArgs| {
        let keep = |to: &mut Vec<u8>, value: &Option<Vec<u8>>| {
            if let Some(value) = value {
                to.clone_from(value);
            }
        };
        keep(&mut args.title, &title);
        keep(&mut args.content, &content);
        keep(&mut args.content_filtered, &filtered);
        keep(&mut args.excerpt, &excerpt);
        keep(&mut args.password, &password);
        keep(&mut args.to_ping, &to_ping);
        keep(&mut args.pinged, &pinged);
        keep(&mut args.page_template, &template);
        args.listed_templates.clone_from(&listed);
        let keep_text = |to: &mut String, value: &Option<String>| {
            if let Some(value) = value {
                to.clone_from(value);
            }
        };
        keep_text(&mut args.date, &date);
        keep_text(&mut args.date_gmt, &date_gmt);
        keep_text(&mut args.status, &status);
        keep_text(&mut args.comment_status, &comments);
        keep_text(&mut args.ping_status, &pings);
        if let Some(name) = &name {
            args.name = Some(name.clone());
        }
        args.author = Some(u64::try_from(author).unwrap_or_default());
        if let Some(parent) = parent {
            args.parent = u64::try_from(parent).unwrap_or_default();
        }
        if let Some(order) = order {
            args.menu_order = order;
        }
        if category.is_some() {
            args.category.clone_from(&category);
        }
        args.edit_date = edit_date;
        args.tags_input.clone_from(&tags);
    };
    match given {
        Some((kind, registered_terms, thumbnail)) => {
            let change = |args: &mut PostArgs| {
                change(args);
                args.registered_terms.clone_from(&registered_terms);
                args.thumbnail = thumbnail;
            };
            let prepared = kind.updated(write, (ctx, id), &change).await?;
            if *autosave {
                wp_autosave_registered_post(write, ctx, prepared).await?;
            } else {
                wp_insert_registered_post(write, ctx, prepared, &[]).await?;
            }
        }
        None => {
            wp_update_post(write, ctx, id, &change).await?;
        }
    }
    for (taxonomy, values) in terms {
        // A term ID as text is read as the ID, as `term_exists()` reads it.
        let texts: Vec<Vec<u8>> = values
            .iter()
            .filter(|value| !value.is_empty())
            .map(Value::to_php_string)
            .collect();
        let refs: Vec<TermRef> = texts.iter().map(|text| TermRef::Text(text)).collect();
        let set = wp_set_post_terms(write, id, TermList::List(&refs), *taxonomy, false).await;
        set.map_err(Error::from)?;
    }
    Ok(())
}

/// `update_post_meta( $id, $key, $value )` of a value with no slashes.
pub(in crate::admin) async fn update_post_meta(
    write: &mut Write<'_>,
    id: u64,
    key: &str,
    value: Value,
) -> Result<(), Error> {
    let any = Value::String(Vec::new());
    update_metadata(write, Meta::Post, id, key, &value, &any).await?;
    Ok(())
}

/// `edit_post( $data )`: its message when it dies.
pub(super) async fn edit_post(
    write: &mut Write<'_>,
    (asked, site): (&Asked<'_>, &dyn Acting),
    (post, id): (&PostFields, u64),
    Edit { mut data, autosave }: Edit,
) -> Result<Option<&'static str>, Error> {
    let own_type = registered(site, &post.post_type)?;
    let caps = load_caps(write, (asked, site), Some(id)).await?;
    data.unset("filter");
    data.set(
        "post_type",
        Value::String(post.post_type.clone().into_bytes()),
    );
    inherited(&mut data);
    if post.post_type != "attachment" {
        let ctx = context(asked, site, (&caps, &post.post_type));
        upgrade_revisions(write, &ctx, (id, own_type.as_ref())).await?;
    }
    let visibility = data.text("visibility").unwrap_or_default();
    if visibility == b"private" {
        data.set("post_status", Value::String(b"private".to_vec()));
    }
    if visibility == b"private" || visibility == b"public" {
        data.set("post_password", Value::String(Vec::new()));
    }
    if visibility == b"private" || visibility == b"password" {
        data.unset("sticky");
    }
    let saved = Saved {
        caps: &caps,
        post,
        id,
        kind: own_type.as_ref(),
        zone: wp_timezone(write).await?,
        now: crate::now(),
    };
    let data = match translate(&saved, data, asked.user)? {
        Ok(data) => data,
        Err(message) => return Ok(Some(message)),
    };
    let acting = (asked.user, site.constants());
    if !parent_allowed(write, acting, post.parent, &data).await? {
        return Ok(Some("Invalid post parent ID."));
    }
    if let Some(format) = data.get("post_format") {
        set_post_format(write, id, &format.to_php_string()).await?;
    }
    let ctx = context(asked, site, (&caps, &post.post_type));
    classic::change_format_fields(write, (&ctx, id), &data).await?;
    classic::change_fields(write, (&caps, id, site), &data).await?;
    let mut terms = Vec::new();
    let mut own_terms = Vec::new();
    if let Some(Value::Array(taxonomies)) = data.get("tax_input") {
        for (taxonomy, given) in taxonomies {
            let name = taxonomy.to_php_string();
            let taxonomy = match &name[..] {
                b"category" => Taxonomy::Category,
                b"post_tag" => Taxonomy::PostTag,
                _ => {
                    let screens = site.registered_taxonomies();
                    let screen = screens.iter().find(|own| own.name.as_bytes() == name);
                    let (own, assign) = match screen {
                        Some(screen) => (taken(screen), screen.assign_terms.clone()),
                        // `get_taxonomy()` finds none of a name no one registered.
                        None => match core_taxonomy(&name, &post.post_type) {
                            Some(core) => core,
                            None => continue,
                        },
                    };
                    if caps.can(&assign, &[]) {
                        // PHP's `array_map()` of a text is a fatal error.
                        if own.hierarchical && !matches!(given, Value::Array(_)) {
                            return Err(Error::Unported("a text for the terms of a taxonomy"));
                        }
                        let sent = sent_terms(own.hierarchical, given);
                        own_terms.push((own, sent));
                    }
                    continue;
                }
            };
            let values = match (taxonomy, given) {
                (Taxonomy::Category, Value::Array(ids)) => {
                    ids.iter().map(|(_, id)| Value::Int(id.to_int())).collect()
                }
                (Taxonomy::PostTag, Value::String(names)) => tag_names(names),
                _ => return Err(Error::Unported("terms PHP cannot read")),
            };
            terms.push((taxonomy, values));
        }
    }
    let mut data = data;
    // PHP asks no capability for the tags of `tags_input`.
    if !caps.can("edit_posts", &[]) {
        terms.clear();
        data.unset("tags_input");
    }
    if post.post_type == "attachment" {
        super::media::edit_fields(write, (id, post), &data).await?;
    }
    classic::add_field(write, (&caps, id, site), asked.post).await?;
    let me = i64::try_from(asked.user).unwrap_or_default();
    update_post_meta(write, id, "_edit_last", Value::Int(me)).await?;
    let listed = site.page_template_slugs(&post.post_type);
    let image = data.get("_thumbnail_id").map(Value::to_int);
    let attachment = post.post_type == "attachment";
    let image = image.filter(|_| !attachment);
    let image = image.and_then(|image| read(|| site.thumbnail(&post.post_type, image)));
    let kind = own_type
        .as_ref()
        .map_or(Typed::Core(&post.post_type), Typed::Own);
    let given = (!attachment).then_some((kind, own_terms, image));
    let edit = Edit { data, autosave };
    match update(write, (&ctx, id), &edit, (&terms, given), listed).await {
        // What `wp_update_post()` refuses is left undone, and the rest goes on.
        Err(Error::Refused(_)) => {}
        updated => updated?,
    }
    let data = edit.data;
    if attachment {
        super::media::edit_done(write, (asked, site), (&ctx, kind), id, &data).await?;
    } else {
        classic::fix_attachment_links(write, (asked, site), (&ctx, kind), id).await?;
    }
    let lock = format!("{}:{}", ctx.now, asked.user);
    update_post_meta(write, id, "_edit_lock", Value::String(lock.into_bytes())).await?;
    let stickies = caps.can_type("edit_others_posts", &post.post_type)
        && caps.can_type("publish_posts", &post.post_type);
    if stickies {
        if data.filled("sticky") {
            stick_post(write, id).await?;
        } else {
            unstick_post(write, id).await?;
        }
    }
    Ok(None)
}

/// `wp_ajax_inline_save()`: the row of the saved post is the answer, which
/// hs-admin reads once the action is committed.
pub(super) fn inline_save<'a>(
    write: &'a mut Write<'_>,
    asked: &'a Asked<'a>,
    site: &'a dyn Acting,
) -> Saving<'a, Ajax> {
    Box::pin(async move {
        let mut data = Data(asked.post.to_vec());
        sent_as_text(&data)?;
        let id = id_of(data.get("post_ID"));
        let screen = data.get("screen").and_then(Value::as_bytes);
        let post = existing(write, id).await?;
        let kind = registered(site, &post.post_type)?;
        let own = kind.is_some();
        let own_list = format!("edit-{}", post.post_type);
        let listed = matches!(screen, Some(b"edit-post" | b"edit-page"))
            || (own && screen == Some(own_list.as_bytes()));
        if !listed {
            return Err(Error::Unported("a list of another post type").into());
        }
        if !own && !["post", "page"].contains(&post.post_type.as_str()) {
            return Err(Error::Unported("a post type other than post and page").into());
        }
        data.set("content", Value::String(post.content.clone()));
        data.set("excerpt", Value::String(post.excerpt.clone()));
        if let Some(parent) = data.get("post_parent").cloned() {
            data.set("parent_id", parent);
        }
        if data.get("keep_private").and_then(Value::as_bytes) == Some(b"private") {
            data.set("visibility", Value::String(b"private".to_vec()));
            data.set("post_status", Value::String(b"private".to_vec()));
        } else if let Some(status) = data.get("_status").cloned() {
            data.set("post_status", status);
        }
        for name in ["comment_status", "ping_status"] {
            if !data.filled(name) {
                data.set(name, Value::String(b"closed".to_vec()));
            }
        }
        // Taxonomies Quick Edit does not show are left out.
        if let Some(Value::Array(mut taxonomies)) = data.get("tax_input").cloned() {
            let shown = [
                &b"category"[..],
                b"post_tag",
                b"link_category",
                b"wp_pattern_category",
            ];
            let registered = site.registered_taxonomies();
            let hook = "quick_edit_show_taxonomy";
            taxonomies.retain(|(key, _)| {
                let name = key.to_php_string();
                let own = registered.iter().find(|own| own.name.as_bytes() == name);
                let default = shown.contains(&&name[..]) || own.is_some_and(|own| own.quick_edit);
                if !fired(hook) {
                    return default;
                }
                let value = match &name[..] {
                    b"nav_menu" | b"post_format" | b"wp_theme" | b"wp_template_part_area" => {
                        Value::Bool(false)
                    }
                    _ if default || own.is_some() => Value::Bool(default),
                    _ => Value::Null,
                };
                let args = vec![
                    Value::String(name),
                    Value::String(post.post_type.as_bytes().to_vec()),
                ];
                !apply_filters(write, hook, value, args).is_empty()
            });
            data.set("tax_input", Value::Array(taxonomies));
        }
        // wp_unique_post_slug() of a draft's slug, as if it were published.
        if data.filled("post_name") && ["draft", "pending"].contains(&post.status.as_str()) {
            let name = data.text("post_name").unwrap_or_default();
            let unique = (id, "publish");
            let name = wp_unique_post_slug(
                write,
                name,
                unique,
                (&post.post_type, kind.as_ref()),
                post.parent,
            )
            .await?;
            data.set("post_name", Value::String(name));
        }
        let edit = Edit {
            data,
            autosave: false,
        };
        match edit_post(write, (asked, site), (&post, id), edit).await? {
            Some(message) => Err(Stop::Died(Ajax::Text(message.into()))),
            None => Ok(Ajax::PostRow(id)),
        }
    })
}

/// The fields the attachment edit screen sends, which `edit_post()` reads or
/// leaves: any other field is not ported.
const ATTACHMENT_SENT: [&str; 30] = [
    "_thumbnail_id",
    "_wpnonce",
    "_wp_http_referer",
    "_wp_original_http_referer",
    "user_ID",
    "action",
    "originalaction",
    "original_post_status",
    "referredby",
    "post_ID",
    "post_type",
    "post_author",
    "post_author_override",
    "post_title",
    "content",
    "excerpt",
    "comment_status",
    "ping_status",
    "post_name",
    "_wp_attachment_image_alt",
    "attachments",
    "meta-box-order-nonce",
    "closedpostboxesnonce",
    "samplepermalinknonce",
    "add_comment_nonce",
    "_ajax_fetch_list_nonce",
    "advanced_view",
    "attachment_url",
    "original_publish",
    "save",
];

/// The attachment edit screen's fields read as text, where PHP fails on an array.
const ATTACHMENT_TEXTS: [&str; 9] = [
    "post_title",
    "content",
    "excerpt",
    "comment_status",
    "ping_status",
    "post_name",
    "post_author",
    "post_author_override",
    "_wp_attachment_image_alt",
];

/// `get_post_status( $attachment )`.
async fn attachment_status(write: &mut Write<'_>, id: u64) -> Result<String, Error> {
    let post = existing(write, id).await?;
    // `wp_insert_post()` leaves an attachment `inherit`, `private`, `trash` or `auto-draft`.
    if post.status != "inherit" {
        return Ok(post.status);
    }
    let parent = match post.parent {
        0 => None,
        parent => write.post(parent).await?,
    };
    match parent {
        None => Ok("publish".into()),
        Some(parent) if parent.post_type == "attachment" => {
            Err(Error::Unported("an attachment inside an attachment"))
        }
        Some(parent) if parent.status == "trash" => {
            let kept = write
                .meta_value(Meta::Post, post.parent, "_wp_trash_meta_status")
                .await?;
            let kept = kept.filter(|status| !Value::String(status.clone()).is_empty());
            Ok(kept.map_or_else(|| "publish".into(), |status| text(&status)))
        }
        Some(parent) => Ok(parent.status),
    }
}

/// `post.php?action=editpost`: an attachment as its edit screen sends it, or
/// a post as the classic editor or the block editor's meta boxes (the request
/// of `meta-box-loader`) do: `edit_post()`,
/// then `redirect_post()` back to the screen.
pub(super) fn editpost<'a>(
    write: &'a mut Write<'_>,
    asked: &'a Asked<'a>,
    site: &'a dyn Acting,
) -> Saving<'a> {
    Box::pin(async move {
        let mut data = Data(asked.post.to_vec());
        let id = id_of(data.get("post_ID"));
        let post = existing(write, id).await?;
        match post.post_type.as_str() {
            "attachment" => {
                let sent = |name: &Key| {
                    let name = name.to_php_string();
                    name.starts_with(b"id3_")
                        || ATTACHMENT_SENT.iter().any(|sent| sent.as_bytes() == name)
                };
                let array = |name: &&str| matches!(data.get(name), Some(Value::Array(_)));
                if !data.0.iter().all(|(name, _)| sent(name)) || ATTACHMENT_TEXTS.iter().any(array)
                {
                    return Err(Error::Unported(
                        "a field the attachment edit screen does not send",
                    )
                    .into());
                }
            }
            _ => {
                classic::editable(site, &post)?;
                sent_as_text(&data)?;
            }
        }
        let caps = Caps::load(write, asked.user, Some(id), site.constants()).await?;
        if !caps.can("edit_post", &[Value::Int(id.cast_signed())]) {
            let message = if post.post_type == "page" {
                "Sorry, you are not allowed to edit this page."
            } else {
                "Sorry, you are not allowed to edit this post."
            };
            return Err(Stop::Died(Answer::Died(message)));
        }
        data.close();
        let edit = Edit {
            data,
            autosave: false,
        };
        if let Some(message) = edit_post(write, (asked, site), (&post, id), edit).await? {
            return Err(Stop::Died(Answer::Died(message)));
        }
        redirect_post(write, (asked, site), (&post, id)).await
    })
}

/// `redirect_post( $id )`: [`saved_location`], or where the
/// `redirect_post_location` callbacks send the user within the site, which
/// PHP lets lead anywhere.
async fn redirect_post(
    write: &mut Write<'_>,
    (asked, site): (&Asked<'_>, &dyn Acting),
    (post, id): (&PostFields, u64),
) -> Result<Answer, Stop> {
    let to = saved_location(write, (asked, site), (post, id)).await?;
    if !fired("redirect_post_location") {
        return Ok(Answer::Redirect(to));
    }
    let given = Value::String(to.clone().into_bytes());
    let args = vec![Value::Int(id.cast_signed())];
    let asked = apply_filters(write, "redirect_post_location", given, args);
    Ok(Answer::Redirect(site.on_site(&asked.to_php_string(), &to)))
}

/// The edit screen with the notice of what the form did, by the status the
/// post has.
async fn saved_location(
    write: &mut Write<'_>,
    (asked, site): (&Asked<'_>, &dyn Acting),
    (post, id): (&PostFields, u64),
) -> Result<String, Stop> {
    let publish = asked.post("publish").is_some();
    let edit = site.admin_url(&format!("post.php?post={id}&action=edit"));
    let to = |message: &str, url: &[u8]| {
        let args: &QueryArgs = &[(b"message", Some(message.as_bytes()))];
        text(&add_query_arg(args, url))
    };
    let filled = |name| asked.post(name).is_some_and(|value| !value.is_empty());
    if publish || asked.post("save").is_some() {
        let status = match post.post_type.as_str() {
            "attachment" => attachment_status(write, id).await?,
            _ => existing(write, id).await?.status,
        };
        let message = match status.as_str() {
            "pending" => "8",
            "future" => "9",
            "draft" => "10",
            _ if publish => "6",
            _ => "1",
        };
        return Ok(to(message, edit.as_bytes()));
    }
    let message = match (filled("addmeta"), filled("deletemeta")) {
        (true, _) => "2",
        (_, true) => "3",
        _ => return Ok(to("4", edit.as_bytes())),
    };
    // Without a referer the location is relative to the request, as PHP's.
    let url = to(message, &referer(asked).unwrap_or_default());
    let url = url.split('#').next().unwrap_or_default();
    Ok(format!("{url}#postcustom"))
}

/// `$_REQUEST`: `$_GET`'s fields, `$_POST`'s over them.
fn request(asked: &Asked) -> Data {
    let mut data = Data(asked.get.to_vec());
    for (key, value) in asked.post {
        data.set(
            &String::from_utf8_lossy(&key.to_php_string()),
            value.clone(),
        );
    }
    data
}

/// `explode( ',', trim( $names, " \n\t\r\0\x0B," ) )`, slashed.
fn tag_names(names: &[u8]) -> Vec<Value> {
    let trimmed = |b: &u8| b" \n\t\r\0\x0B,".contains(b);
    let start = names
        .iter()
        .position(|b| !trimmed(b))
        .unwrap_or(names.len());
    let end = names
        .iter()
        .rposition(|b| !trimmed(b))
        .map_or(start, |end| end + 1);
    let names = names.get(start..end).unwrap_or_default();
    names
        .split(|&b| b == b',')
        .map(|name| Value::String(addslashes(name)))
        .collect()
}

/// The terms sent of an extension's taxonomy as `wp_insert_post()` sets them:
/// the IDs of a hierarchical one, the names of a flat one, slashed.
fn sent_terms(hierarchical: bool, given: &Value) -> Value {
    let Value::Array(list) = given else {
        return Value::String(addslashes(&given.to_php_string()));
    };
    let terms = list.iter().map(|(key, term)| {
        let term = match hierarchical {
            true => Value::Int(term.to_int()),
            false => wp_slash(term.clone()),
        };
        (key.clone(), term)
    });
    Value::Array(terms.filter(|(_, term)| !term.is_empty()).collect())
}

/// The core taxonomy `name` that is neither the categories nor the tags, as
/// its terms' writes take it, and the capability that assigns them. None of
/// one not registered for `post_type`, whose terms PHP sets too for whoever may
/// write a draft.
fn core_taxonomy(name: &[u8], post_type: &str) -> Option<(Registered, String)> {
    let name = String::from_utf8_lossy(name);
    let core = Registered::core(&name)?;
    let registered = core.object_types.iter().any(|of| of == post_type);
    let assign = taxonomy_cap(&name, "assign_terms").filter(|_| registered)?;
    Some((core, assign))
}

/// `array_map( 'absint', $terms )` of a hierarchical taxonomy's.
fn term_ids(terms: &Value) -> Vec<Value> {
    let ids = terms.as_array().unwrap_or_default().iter();
    ids.map(|(_, id)| Value::Int(id.to_int().abs())).collect()
}

/// The terms Bulk Edit saves on post `id` of `post_type`: of each taxonomy an
/// extension registered for it with a Quick Edit field those it has, then the
/// ones `added`, and of any other those `sent`, where the user may assign them.
async fn bulk_own_terms(
    write: &mut Write<'_>,
    (id, caps, post_type): (u64, &Caps, &str),
    screens: &[TaxonomyScreen],
    added: &[(&str, Vec<Value>)],
    sent: &[(Key, Value)],
) -> Result<Vec<(Registered, Value)>, Error> {
    let mut own_terms = Vec::new();
    let assigned = |screen: &&TaxonomyScreen| caps.can(&screen.assign_terms, &[]);
    for screen in screens.iter().filter(assigned) {
        let linked = screen.object_types.iter().any(|name| name == post_type);
        if !linked || !screen.quick_edit {
            if let Some(sent) = lookup(sent, &screen.name).filter(|terms| !terms.is_empty()) {
                own_terms.push((taken(screen), sent_terms(screen.hierarchical, sent)));
            }
            continue;
        }
        let mut terms = Vec::new();
        for (term, _) in write.object_terms(id, &screen.name).await? {
            if screen.hierarchical {
                terms.push(Value::Int(term.cast_signed()));
            } else {
                let row = write.term_in(&screen.name, term).await?;
                terms.extend(row.map(|row| Value::String(row.name)));
            }
        }
        let new = added.iter().filter(|(name, _)| *name == screen.name);
        terms.extend(new.flat_map(|(_, new)| new.iter().cloned()));
        // `array_filter()`: neither an empty name nor the form's 0.
        let kept = terms.into_iter().filter(|term| !term.is_empty());
        let list = (0..).zip(kept).map(|(at, term)| (Key::Int(at), term));
        own_terms.push((taken(screen), Value::Array(list.collect())));
    }
    Ok(own_terms)
}

/// `bulk_edit_posts( $_REQUEST )`: how many posts were updated, skipped and
/// locked.
async fn bulk_edit_posts(
    write: &mut Write<'_>,
    (asked, site): (&Asked<'_>, &dyn Acting),
    (list_caps, list_type): (&Caps, &str),
) -> Result<[usize; 3], Error> {
    let mut shared = request(asked);
    sent_as_text(&shared)?;
    if shared.get("_thumbnail_id").is_some() {
        return Err(Error::Unported("a featured image for several posts"));
    }
    // A `-1`, No Change, is unset with the other fields below.
    let status = shared.get("_status").cloned();
    shared.set("post_status", status.unwrap_or(Value::Null));
    shared.unset("_status");
    inherited(&mut shared);
    // `edit.php` read the IDs as an array already.
    let ids = shared
        .get("post")
        .and_then(Value::as_array)
        .unwrap_or_default();
    let ids: Vec<i64> = ids.iter().map(|(_, id)| id.to_int()).collect();
    for name in [
        "post_author",
        "post_status",
        "post_password",
        "post_parent",
        "page_template",
        "comment_status",
        "ping_status",
        "keep_private",
        "tax_input",
        "post_category",
        "sticky",
        "post_format",
    ] {
        if shared
            .get(name)
            .and_then(Value::as_bytes)
            .is_some_and(|value| value == b"" || value == b"-1")
        {
            shared.unset(name);
        }
    }
    let new_cats: Option<Vec<i64>> = match shared.get("post_category") {
        // A request's array is never empty.
        Some(Value::Array(ids)) => Some(ids.iter().map(|(_, id)| id.to_int().abs()).collect()),
        Some(_) => {
            shared.unset("post_category");
            None
        }
        None => None,
    };
    let (mut new_tags, mut new_categories) = (Vec::new(), Vec::new());
    let (screens, types) = (site.registered_taxonomies(), site.registered_post_types());
    let mut new_own: Vec<(&str, Vec<Value>)> = Vec::new();
    if let Some(Value::Array(taxonomies)) = shared.get("tax_input") {
        for (taxonomy, terms) in taxonomies.iter().filter(|(_, terms)| !terms.is_empty()) {
            match (&taxonomy.to_php_string()[..], terms) {
                (b"category", ids @ Value::Array(_)) => new_categories = term_ids(ids),
                (b"post_tag", Value::String(names)) => new_tags = tag_names(names),
                (b"post_format", Value::String(_)) => {}
                (name, terms) => {
                    let own = screens.iter().find(|own| own.name.as_bytes() == name);
                    // Core's other taxonomies are not registered for these posts.
                    let known = taxonomy_cap(&text(name), "assign_terms").is_some();
                    let other = Registered::core(&text(name)).is_some();
                    let other = other && terms.as_bytes().is_some();
                    if own.is_none() && (!known || other) {
                        continue;
                    }
                    let new = match (own, terms) {
                        (Some(own), Value::Array(_)) if own.hierarchical => term_ids(terms),
                        (Some(own), Value::String(names)) if !own.hierarchical => tag_names(names),
                        _ => return Err(Error::Unported("terms PHP cannot read")),
                    };
                    new_own.extend(own.map(|own| (own.name.as_str(), new)));
                }
            }
        }
    }
    // The page chosen as the parent and its ancestors, up to 50 deep as
    // `bulk_edit_posts()` walks them, are not moved under it.
    let mut children = Vec::new();
    let mut parent = shared.get("post_parent").map_or(0, Value::to_int);
    // No post has ID 0, so no parent ends the walk at once.
    while children.len() < 50 && !children.contains(&parent) {
        children.push(parent);
        let page = write
            .post(u64::try_from(parent).unwrap_or_default())
            .await?;
        match page.filter(|page| page.post_type == "page") {
            Some(page) => parent = i64::try_from(page.parent).unwrap_or_default(),
            None => break,
        }
    }
    let (mut updated, mut skipped, mut locked_count) = (0, 0, 0);
    let (now, zone) = (crate::now(), wp_timezone(write).await?);
    for &signed in &ids {
        let id = u64::try_from(signed).unwrap_or_default();
        let post = write.post(id).await?;
        let own_type = match &post {
            Some(post) => registered(site, &post.post_type)?,
            None => None,
        };
        if post.as_ref().is_some_and(|post| {
            own_type.is_none() && !["post", "page"].contains(&post.post_type.as_str())
        }) {
            return Err(Error::Unported("a post type other than post and page"));
        }
        let caps = load_caps(write, (asked, site), Some(id)).await?;
        let editable = caps.can("edit_post", &[Value::Int(signed)]);
        let Some(post) = post.filter(|_| editable && !children.contains(&signed)) else {
            skipped += 1;
            continue;
        };
        if locked(write, id, asked.user, now).await?.is_some() {
            locked_count += 1;
            continue;
        }
        let sent = shared.get("tax_input").and_then(Value::as_array);
        let sent = sent.unwrap_or_default();
        let of = (id, &caps, post.post_type.as_str());
        let own_terms = bulk_own_terms(write, of, &screens, &new_own, sent).await?;
        let mut data = shared.clone();
        let mut terms = Vec::new();
        let own_args = types.iter().find(|own| own.name == post.post_type);
        let has = |taxonomy: &[u8]| {
            own_args.map_or(post.post_type == "post", |own| {
                hyscribe_render::types::names_taxonomy(&own.args, taxonomy)
            })
        };
        let (categorised, tagged) = (has(b"category"), has(b"post_tag"));
        let foreign = [(categorised, &new_categories), (tagged, &new_tags)];
        if foreign.iter().any(|(has, new)| !has && !new.is_empty()) {
            return Err(Error::Unported("terms of another type's taxonomy"));
        }
        if categorised || tagged {
            let assign = caps.can("edit_posts", &[]);
            let ids = |terms: Vec<(u64, u64)>| -> Vec<Value> {
                let ids = terms.into_iter().map(|(term, _)| term);
                ids.map(|term| Value::Int(i64::try_from(term).unwrap_or_default()))
                    .collect()
            };
            let cats = ids(write.object_terms(id, "category").await?);
            // Tags are kept by name, which `wp_set_post_terms()` reads back.
            let mut tags = Vec::new();
            for (term, _) in write.object_terms(id, "post_tag").await? {
                let row = write.term_in("post_tag", term).await?;
                tags.extend(row.map(|row| Value::String(row.name)));
            }
            tags.extend(new_tags.iter().filter(|_| assign).cloned());
            match &new_cats {
                Some(new_cats) => {
                    let indeterminate: Vec<i64> = match data.get("indeterminate_post_category") {
                        Some(Value::Array(ids)) => ids.iter().map(|(_, id)| id.to_int()).collect(),
                        _ => Vec::new(),
                    };
                    let kept = cats
                        .iter()
                        .map(Value::to_int)
                        .filter(|cat| indeterminate.contains(cat));
                    let chosen = new_cats
                        .iter()
                        .copied()
                        .filter(|cat| !indeterminate.contains(cat));
                    let mut unique: Vec<i64> = Vec::new();
                    for cat in kept.chain(chosen) {
                        if !unique.contains(&cat) {
                            unique.push(cat);
                        }
                    }
                    let unique = (0..)
                        .zip(unique)
                        .map(|(n, cat)| (Key::Int(n), Value::Int(cat)));
                    data.set("post_category", Value::Array(unique.collect()));
                }
                None => {
                    let added = new_categories.iter().filter(|_| assign).cloned();
                    terms.push((Taxonomy::Category, cats.into_iter().chain(added).collect()));
                }
            }
            if tagged {
                terms.push((Taxonomy::PostTag, tags));
            }
        }
        data.set("post_ID", Value::Int(signed));
        for (name, kept) in [
            ("comment_status", &post.comment_status),
            ("ping_status", &post.ping_status),
        ] {
            if data.get(name).is_none() {
                data.set(name, Value::String(kept.clone().into_bytes()));
            }
        }
        if data.get("post_author").is_none() {
            let author = i64::try_from(post.author).unwrap_or_default();
            data.set("post_author", Value::Int(author));
        }
        let saved = Saved {
            caps: &caps,
            post: &post,
            id,
            kind: own_type.as_ref(),
            zone,
            now,
        };
        let Ok(mut data) = translate(&saved, data, asked.user)? else {
            skipped += 1;
            continue;
        };
        let acting = (asked.user, site.constants());
        if !parent_allowed(write, acting, post.parent, &data).await? {
            skipped += 1;
            continue;
        }
        if let Some(format) = shared.get("post_format") {
            set_post_format(write, id, &format.to_php_string()).await?;
        }
        let publishing = data.get("post_status").and_then(Value::as_bytes) == Some(b"publish");
        if ["future", "draft"].contains(&post.status.as_str()) && publishing {
            let local = format_unix("Y-m-d H:i:s", now, zone);
            data.set("post_date", Value::String(local.into_bytes()));
            data.set("post_date_gmt", Value::String(Vec::new()));
        }
        let ctx = context(asked, site, (&caps, &post.post_type));
        let listed = site.page_template_slugs(&post.post_type);
        let kind = own_type
            .as_ref()
            .map_or(Typed::Core(&post.post_type), Typed::Own);
        let own = Some((kind, own_terms, None));
        if !caps.can("edit_posts", &[]) {
            data.unset("tags_input");
        }
        let edit = Edit {
            data,
            autosave: false,
        };
        update(write, (&ctx, id), &edit, (&terms, own), listed)
            .await
            .map_err(|err| match err {
                Error::Refused(_) => Error::Unported("a save PHP leaves undone"),
                err => err,
            })?;
        let me = i64::try_from(asked.user).unwrap_or_default();
        update_post_meta(write, id, "_edit_last", Value::Int(me)).await?;
        updated += 1;
        let sticky = edit.data.get("sticky");
        if sticky.is_some() && list_caps.can_type("edit_others_posts", list_type) {
            if sticky.and_then(Value::as_bytes) == Some(b"sticky") {
                stick_post(write, id).await?;
            } else {
                unstick_post(write, id).await?;
            }
        }
    }
    Ok([updated, skipped, locked_count])
}

#[cfg(test)]
pub(crate) mod tests;
