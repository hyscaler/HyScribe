// SPDX-License-Identifier: AGPL-3.0-or-later

//! The `customize_changeset` post the Customizer's save writes (ADR 0037):
//! `WP_Customize_Manager::save_changeset_post()` and
//! `trash_changeset_post()`, and what a publish does around its settings.
//! The type has no ported kind of its own: its post is written as
//! `wp_insert_post()` writes it, for the one case the save ports.

use hyscribe_db::{PostFields, Write};
use hyscribe_phpser::{Value, wp_array_set};

use crate::options::{
    Autoload, Meta, add_metadata, delete_metadata, get_metadata, sanitize_update, update_metadata,
    update_option,
};
use crate::{Error, actions};

use super::{Context, Result, date, valid_text};

/// The type of a changeset.
const TYPE: &str = "customize_changeset";

/// `wp_insert_post()` of a new changeset `uuid` in `status`: its ID. Its
/// title is trimmed and filtered as a post's is; its content, the JSON of
/// the settings, is kept as it is, as the manager's
/// `preserve_insert_changeset_post_content` filter keeps it. A draft, a
/// pending changeset and an auto-draft have no GMT date, as any post that
/// is not published has none.
pub async fn insert(
    write: &mut Write<'_>,
    ctx: &Context,
    status: &str,
    (uuid, title, content): (&str, &[u8], &[u8]),
) -> Result<u64> {
    let dates = date::Dates::read(write, ctx.now).await?;
    let (local, gmt) = (dates.local_now(), dates.gmt_now());
    let gmt = if status == "publish" {
        gmt
    } else {
        super::ZERO_DATE.to_string()
    };
    let fields = PostFields {
        author: ctx.user,
        date: local.clone(),
        date_gmt: gmt.clone(),
        content: content.to_vec(),
        content_filtered: Vec::new(),
        title: filtered(ctx, title),
        excerpt: Vec::new(),
        status: status.into(),
        post_type: TYPE.into(),
        // The type supports neither comments nor trackbacks.
        comment_status: "closed".into(),
        ping_status: "closed".into(),
        password: Vec::new(),
        name: uuid.as_bytes().to_vec(),
        to_ping: Vec::new(),
        pinged: Vec::new(),
        modified: local,
        modified_gmt: gmt,
        parent: 0,
        menu_order: 0,
        mime_type: String::new(),
        guid: Vec::new(),
    };
    valid_text(&fields)?;
    super::fired::before_insert(write, &fields, None);
    let id = write.insert_post(&fields).await?;
    // A built-in type's link is a post's: pretty only once published.
    let guid = super::link::permalink(write, ctx, id, &fields).await?;
    write.set_post_guid(id, &guid).await?;
    Ok(id)
}

/// A title trimmed and filtered as a post's is, unless the user may post
/// unfiltered HTML.
fn filtered(ctx: &Context, title: &[u8]) -> Vec<u8> {
    let title = hyscribe_phpser::php_trim(title);
    if ctx.unfiltered_html {
        title.to_vec()
    } else {
        hyscribe_render::kses::wp_kses_data(title)
    }
}

/// The author, the status and the JSON content of the changeset `id`, its
/// row locked so that no other save publishes it meanwhile.
pub async fn stored(write: &mut Write<'_>, id: u64) -> Result<(u64, String, Vec<u8>)> {
    let post = write.post_for_update(id).await?;
    let post = post.ok_or(Error::Refused("invalid_post"))?;
    Ok((post.author, post.status, post.content))
}

/// Whether the changeset `id` has revisions, which a save deletes or a
/// publish turns into auto-drafts and which are not ported.
pub async fn has_autosaves(write: &mut Write<'_>, id: u64) -> Result<bool> {
    Ok(!write.revision_ids(id).await?.is_empty())
}

/// Whether another user holds the lock of the changeset `id`, as
/// `wp_check_post_lock()` finds it.
pub async fn locked_by_another(write: &mut Write<'_>, ctx: &Context, id: u64) -> Result<bool> {
    super::autosave::locked(write, ctx, id).await
}

/// `wp_update_post()` of the changeset `id` with `edit_date` set: the new
/// JSON content, the title when it is not empty, and the status when given.
/// Publishing dates it now; an auto-draft is dated now and floats, as it
/// does until it is published; a draft or pending changeset keeps its date.
pub async fn update(
    write: &mut Write<'_>,
    ctx: &Context,
    id: u64,
    status: Option<&str>,
    (title, content): (&[u8], &[u8]),
) -> Result<()> {
    let mut fields = super::existing(write, id).await?;
    let dates = date::Dates::read(write, ctx.now).await?;
    let (local, gmt) = (dates.local_now(), dates.gmt_now());
    if status == Some("publish") {
        fields.date = local.clone();
        fields.date_gmt = gmt.clone();
    } else if fields.status == "auto-draft" {
        fields.date = local.clone();
        fields.date_gmt = super::ZERO_DATE.to_string();
    }
    if let Some(status) = status {
        fields.status = status.into();
    }
    if super::truthy(title) {
        fields.title = filtered(ctx, title);
    }
    fields.content = content.to_vec();
    fields.modified = local;
    fields.modified_gmt = gmt;
    fields.guid = super::kept_guid(ctx, &fields.guid);
    valid_text(&fields)?;
    super::fired::before_update(write, id, &fields, fields.author);
    write.update_post(id, &fields).await?;
    Ok(())
}

/// `set_changeset_lock( $id )`: the current user's lock when the changeset
/// has none, else the time of theirs refreshed when it is theirs.
pub async fn set_lock(write: &mut Write<'_>, ctx: &Context, id: u64) -> Result<()> {
    let key = "_edit_lock";
    let held = get_metadata(write, Meta::Post, id, key).await?;
    let held = held.first().map(Value::to_php_string).unwrap_or_default();
    let free = !super::truthy(&held);
    let mine = held.split(|&b| b == b':').nth(1) == Some(ctx.user.to_string().as_bytes());
    if free || mine {
        let lock = Value::String(format!("{}:{}", ctx.now, ctx.user).into_bytes());
        update_metadata(write, Meta::Post, id, key, &lock, &Value::Null).await?;
    }
    Ok(())
}

/// `delete_post_meta( $id, '_edit_lock' )`.
pub async fn clear_lock(write: &mut Write<'_>, id: u64) -> Result<()> {
    let any = Value::String(Vec::new());
    delete_metadata(write, Meta::Post, id, "_edit_lock", &any, false).await?;
    Ok(())
}

/// `current_time( 'mysql', true )`.
pub async fn gmt_now(write: &mut Write<'_>, ctx: &Context) -> Result<String> {
    Ok(date::Dates::read(write, ctx.now).await?.gmt_now())
}

/// `WP_Customize_Manager::trash_changeset_post()` of the changeset `id`
/// whose status before trashing is `previous`: its status is kept in the
/// trash meta and the row set to `trash` directly, with no `__trashed`
/// suffix on its name.
pub async fn trash(write: &mut Write<'_>, ctx: &Context, id: u64, previous: &str) -> Result<()> {
    let status = Value::String(previous.as_bytes().to_vec());
    add_metadata(
        write,
        Meta::Post,
        id,
        "_wp_trash_meta_status",
        &status,
        false,
    )
    .await?;
    let time = Value::Int(ctx.now);
    add_metadata(write, Meta::Post, id, "_wp_trash_meta_time", &time, false).await?;
    write.set_post_status(id, "trash").await?;
    Ok(())
}

/// `_wp_keep_alive_customize_changeset_dependent_auto_drafts()` of the
/// changeset `id` just written: the posts `created` for its menus are dated
/// as an auto-draft of it is, become drafts with it, or go to the trash.
pub async fn keep_created(
    write: &mut Write<'_>,
    ctx: &Context,
    id: u64,
    created: &[u64],
) -> Result<()> {
    let changeset = super::existing(write, id).await?;
    for &id in created {
        let Some(mut post) = write.post(id).await? else {
            continue;
        };
        match (changeset.status.as_str(), post.status.as_str()) {
            // `get_post_status()` of a file's draft is no draft.
            ("trash", "draft") if post.post_type != "attachment" => {
                super::wp_trash_post(write, ctx, id).await?;
                continue;
            }
            ("publish" | "trash", _) => continue,
            ("auto-draft", "auto-draft") => post.date.clone_from(&changeset.date),
            (_, "auto-draft") => post.status = "draft".into(),
            _ => continue,
        }
        write.update_post(id, &post).await?;
        super::fired::clean_post_cache(write, id);
    }
    Ok(())
}

/// `insert_auto_draft_post()`: a post of `post_type` titled `title`, for the
/// changeset `uuid`, which names it once it is published.
pub async fn create_post(
    write: &mut Write<'_>,
    ctx: &Context,
    uuid: &str,
    (post_type, title): (&str, &[u8]),
) -> Result<u64> {
    let args = super::PostArgs {
        title: title.to_vec(),
        status: "auto-draft".into(),
        post_type: post_type.into(),
        ..super::PostArgs::default()
    };
    let id = super::wp_insert_post(write, ctx, args).await?;
    let name = hyscribe_render::formatting::sanitize_title(title);
    for (key, value) in [
        (DRAFT_NAME, name),
        ("_customize_changeset_uuid", uuid.as_bytes().to_vec()),
    ] {
        add_metadata(write, Meta::Post, id, key, &Value::String(value), false).await?;
    }
    Ok(id)
}

/// The meta that keeps a created post's slug until it is published.
const DRAFT_NAME: &str = "_customize_draft_post_name";

/// `save_nav_menus_created_posts()` of the one post `id`, a draft still.
pub async fn publish_created(write: &mut Write<'_>, ctx: &Context, id: u64) -> Result<()> {
    let post = super::existing(write, id).await?;
    // `get_post_status()` of a file's draft is no draft.
    if post.post_type == "attachment" {
        return Ok(());
    }
    let name = get_metadata(write, Meta::Post, id, DRAFT_NAME).await?;
    let name = name.first().map(Value::to_php_string);
    let name = name.filter(|name| super::truthy(name));
    super::wp_update_post(write, ctx, id, &|args| {
        args.status = "publish".into();
        if name.is_some() {
            args.name.clone_from(&name);
        }
    })
    .await?;
    let any = Value::String(Vec::new());
    delete_metadata(write, Meta::Post, id, DRAFT_NAME, &any, false).await?;
    Ok(())
}

/// What a changeset's publish does once its settings are saved:
/// `customize_save_after`, to whose callbacks core adds
/// `_delete_option_fresh_site()` at priority 0 unless an extension took it off.
pub async fn saved_after(write: &mut Write<'_>) -> Result<()> {
    let manager = || vec![Value::Null];
    actions::do_action_at(write, "customize_save_after", manager, 0, async |write| {
        if hyscribe_model::hooks::core_removed(
            "customize_save_after",
            "_delete_option_fresh_site",
            0,
        ) {
            return Ok(());
        }
        let zero = Value::String(b"0".to_vec());
        update_option(write, "fresh_site", &zero, Some(Autoload::Off)).await?;
        Ok::<(), Error>(())
    })
    .await
}

/// `update_option( $name, $value, $autoload )`, as
/// `WP_Customize_Setting::update()` of an option setting stores its value,
/// which `sanitize_option()` has seen; the settings error it adds is dropped,
/// as a request with no Settings screen does.
pub async fn store_option(
    write: &mut Write<'_>,
    name: &str,
    (value, autoload): (Value, Autoload),
) -> Result<()> {
    let value = sanitize_update(write, name, value).await?.value;
    update_option(write, name, &value, Some(autoload)).await?;
    Ok(())
}

/// `WP_Customize_Setting::multidimensional_replace( $root, $keys, $value )`:
/// a null changes nothing, no keys replace the root, and what stands on the
/// way and is no array becomes one.
pub fn replaced(root: Value, keys: &[String], value: Value) -> Value {
    if value == Value::Null {
        return root;
    }
    if keys.is_empty() {
        return value;
    }
    let mut root = match root {
        Value::Array(_) => root,
        _ => Value::Array(Vec::new()),
    };
    let keys: Vec<&str> = keys.iter().map(String::as_str).collect();
    wp_array_set(&mut root, &keys, value);
    root
}

/// `WP_Customize_Manager::dismiss_user_auto_draft_changesets()`: the auto
/// drafts of `user`, newest first, are marked dismissed so the Customizer
/// does not offer to restore them, but for the changeset `keep` just saved;
/// returns how many were dismissed.
pub async fn dismiss_auto_drafts(write: &mut Write<'_>, user: u64, keep: u64) -> Result<usize> {
    let key = "_customize_restore_dismissed";
    let mut offered = Vec::new();
    for id in write.status_post_ids(TYPE, "auto-draft").await? {
        if id == keep {
            continue;
        }
        let post = super::existing(write, id).await?;
        if post.author == user && get_metadata(write, Meta::Post, id, key).await?.is_empty() {
            offered.push((post.date, id));
        }
    }
    offered.sort_unstable_by(|a, b| b.cmp(a));
    let dismissed = offered.len();
    for (_, id) in offered {
        update_metadata(write, Meta::Post, id, key, &Value::Bool(true), &Value::Null).await?;
    }
    Ok(dismissed)
}

#[cfg(test)]
mod tests;
