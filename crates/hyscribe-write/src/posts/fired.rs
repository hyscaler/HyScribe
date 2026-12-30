// SPDX-License-Identifier: AGPL-3.0-or-later

//! The post actions extensions are given (`clean_post_cache`, `save_post`
//! and the rest), each with the post as `get_post()` gives it.

use hyscribe_db::{DbError, PostFields, Write};
use hyscribe_phpser::{Key, Value};

use super::Result;
use crate::actions::{do_action, fired};

/// `get_post( $id )` of a row, as an action's argument: `WP_Post`'s public
/// properties in their order, the numbers PHP casts as integers, the rest
/// as the database gives them.
pub fn wp_post(id: u64, row: &PostFields, comment_count: u64) -> Value {
    let text = |text: &[u8]| Value::String(text.to_vec());
    let properties = [
        ("ID", Value::Int(id.cast_signed())),
        ("post_author", text(row.author.to_string().as_bytes())),
        ("post_date", text(row.date.as_bytes())),
        ("post_date_gmt", text(row.date_gmt.as_bytes())),
        ("post_content", text(&row.content)),
        ("post_title", text(&row.title)),
        ("post_excerpt", text(&row.excerpt)),
        ("post_status", text(row.status.as_bytes())),
        ("comment_status", text(row.comment_status.as_bytes())),
        ("ping_status", text(row.ping_status.as_bytes())),
        ("post_password", text(&row.password)),
        ("post_name", text(&row.name)),
        ("to_ping", text(&row.to_ping)),
        ("pinged", text(&row.pinged)),
        ("post_modified", text(row.modified.as_bytes())),
        ("post_modified_gmt", text(row.modified_gmt.as_bytes())),
        ("post_content_filtered", text(&row.content_filtered)),
        ("post_parent", Value::Int(row.parent.cast_signed())),
        ("guid", text(&row.guid)),
        ("menu_order", Value::Int(row.menu_order)),
        ("post_type", text(row.post_type.as_bytes())),
        ("post_mime_type", text(row.mime_type.as_bytes())),
        ("comment_count", text(comment_count.to_string().as_bytes())),
        ("filter", text(b"raw")),
    ];
    let properties = properties.map(|(name, value)| (Key::String(name.into()), value));
    Value::Object {
        class: b"WP_Post".to_vec(),
        properties: properties.into(),
    }
}

/// `wp_insert_post()` hands the unslashed row to the action just before
/// writing it. The author copied from the old row is text. A new author
/// supplied by the caller is a number.
pub(super) fn before_update(write: &mut Write<'_>, id: u64, row: &PostFields, old_author: u64) {
    if fired("pre_post_update") {
        let author = if row.author == old_author {
            Value::String(row.author.to_string().into_bytes())
        } else {
            Value::Int(row.author.cast_signed())
        };
        let data = Value::Array(super::registered::columns(row, author));
        do_action(
            write,
            "pre_post_update",
            vec![Value::Int(id.cast_signed()), data],
        );
    }
}

pub(super) fn before_insert(write: &mut Write<'_>, row: &PostFields, import: Option<u64>) {
    if fired("pre_post_insert") {
        let author = Value::Int(row.author.cast_signed());
        let mut data = super::registered::columns(row, author);
        if let Some(id) = import {
            data.push((Key::String(b"ID".to_vec()), Value::Int(id.cast_signed())));
        }
        do_action(write, "pre_post_insert", vec![Value::Array(data)]);
    }
}

/// `get_post( $id )` of a post as it is now in the write.
pub(crate) async fn get_post(write: &mut Write<'_>, id: u64) -> Result<Value> {
    let row = super::existing(write, id).await?;
    let comments = write.post_comment_count(id).await?;
    Ok(wp_post(id, &row, comments))
}

/// `get_post()` of the post, read only when an extension is on one of `hooks`.
pub(super) async fn post_for(write: &mut Write<'_>, id: u64, hooks: &[&str]) -> Result<Value> {
    if hooks.iter().any(|hook| fired(hook)) {
        get_post(write, id).await
    } else {
        Ok(Value::Null)
    }
}

/// `do_action( $hook, $id, $post, ...$more )`.
pub(crate) fn post_action(
    write: &mut Write<'_>,
    hook: &str,
    (id, post): (u64, &Value),
    more: &[Value],
) {
    if fired(hook) {
        let mut args = vec![Value::Int(id.cast_signed()), post.clone()];
        args.extend_from_slice(more);
        do_action(write, hook, args);
    }
}

/// `get_post( $id )` where PHP's code calls it, while an extension is on
/// `clean_post_cache`: the row as it is now goes into the cache, unless
/// the post is there already.
pub(crate) async fn load(write: &mut Write<'_>, id: u64) -> std::result::Result<(), DbError> {
    if fired("clean_post_cache") {
        cache(write, id).await?;
    }
    Ok(())
}

/// Puts post `id` as it is now in the cache, unless it is there or missing.
async fn cache(write: &mut Write<'_>, id: u64) -> std::result::Result<(), DbError> {
    if id == 0 || write.cached_post(id).is_some() {
        return Ok(());
    }
    if let Some(row) = write.post(id).await? {
        let comments = write.post_comment_count(id).await?;
        write.cache_post(id, (row, comments));
    }
    Ok(())
}

/// `clean_post_cache( $id )` of a post `load` has just put in the cache: its
/// action given the post as the cache holds it, which then leaves the cache.
pub(crate) fn clean_post_cache(write: &mut Write<'_>, id: u64) {
    if let Some((row, comments)) = write.uncache_post(id) {
        let post = wp_post(id, &row, comments);
        do_action(
            write,
            "clean_post_cache",
            vec![Value::Int(id.cast_signed()), post],
        );
    }
}

/// The actions `wp_transition_post_status( $new, $old, $post )` fires:
/// `transition_post_status`, `{$old}_to_{$new}` and `{$new}_{$post_type}`.
pub(super) fn transition_hooks(new: &str, old: &str, post_type: &str) -> [String; 3] {
    [
        "transition_post_status".into(),
        format!("{old}_to_{new}"),
        format!("{new}_{post_type}"),
    ]
}

/// `wp_insert_post()`'s `$post` once the row is written, which its closing
/// actions are given: `get_post()` with the `page_template` it was given
/// set on it. Null without an extension on one of them.
pub(super) async fn saved_post(
    write: &mut Write<'_>,
    id: u64,
    ((new, old), post_type): ((&str, &str), &str),
    template: Option<Vec<u8>>,
) -> Result<Value> {
    let [moved, to, typed] = transition_hooks(new, old, post_type);
    let saves = format!("save_post_{post_type}");
    let edits = format!("edit_post_{post_type}");
    let hooks = [
        &moved,
        &to,
        &typed,
        &saves,
        &edits,
        "save_post",
        "wp_insert_post",
        "edit_post",
        "wp_after_insert_post",
    ];
    let mut post = post_for(write, id, &hooks).await?;
    if let (Value::Object { properties, .. }, Some(template)) = (&mut post, template) {
        properties.push((
            Key::String(b"page_template".to_vec()),
            Value::String(template),
        ));
    }
    Ok(post)
}

/// The type's edit action comes first, including on a comment recount.
pub(super) fn edited(write: &mut Write<'_>, id: u64, post: &Value, post_type: &str) {
    post_action(write, &format!("edit_post_{post_type}"), (id, post), &[]);
    post_action(write, "edit_post", (id, post), &[]);
}

/// `wp_insert_post()`'s closing actions: `save_post_{$post_type}`,
/// `save_post` and `wp_insert_post`.
pub(super) fn saved(
    write: &mut Write<'_>,
    (id, post): (u64, &Value),
    post_type: &str,
    update: bool,
) {
    let update = [Value::Bool(update)];
    for hook in [
        format!("save_post_{post_type}"),
        "save_post".into(),
        "wp_insert_post".into(),
    ] {
        post_action(write, &hook, (id, post), &update);
    }
}

/// `wp_after_insert_post( $post, $update, $post_before )`'s action.
pub(super) async fn after_insert(
    write: &mut Write<'_>,
    (id, post): (u64, &Value),
    update: bool,
    before: Option<&PostFields>,
) -> Result<()> {
    crate::rewrite::random_content_flush(write, id, before, None).await?;
    if !fired("wp_after_insert_post") {
        return Ok(());
    }
    let comments = write.post_comment_count(id).await?;
    let before = before.map_or(Value::Null, |before| wp_post(id, before, comments));
    post_action(
        write,
        "wp_after_insert_post",
        (id, post),
        &[Value::Bool(update), before],
    );
    Ok(())
}

/// The post `wp_update_comment_count_now()` reads before it stores a
/// count: none without an extension on an action the count fires, or for a
/// missing post. Comments are kept on posts, pages, attachments and the
/// extensions' types.
pub(crate) async fn counted_post(
    write: &mut Write<'_>,
    id: u64,
) -> std::result::Result<Option<(String, Value)>, DbError> {
    let typed = |kind: &str| fired(&format!("edit_post_{kind}"));
    if !fired("clean_post_cache")
        && !fired("edit_post")
        && !["post", "page", "attachment"].into_iter().any(typed)
        && !hyscribe_model::hooks::post_types()
            .iter()
            .any(|(kind, _)| typed(kind))
    {
        return Ok(None);
    }
    cache(write, id).await?;
    let cached = write.cached_post(id);
    Ok(cached.map(|(row, comments)| (row.post_type.clone(), wp_post(id, row, *comments))))
}

/// What `wp_update_comment_count_now()` fires once it stored the count:
/// `clean_post_cache`, then the typed and general edit actions with the post it read.
pub(crate) fn count_stored(write: &mut Write<'_>, id: u64, post: Option<(String, Value)>) {
    let Some((post_type, post)) = post else {
        return;
    };
    write.uncache_post(id);
    post_action(write, "clean_post_cache", (id, &post), &[]);
    edited(write, id, &post, &post_type);
}
