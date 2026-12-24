// SPDX-License-Identifier: AGPL-3.0-or-later

//! The `customize_changeset` post the Customizer's save writes (ADR 0037):
//! `WP_Customize_Manager::save_changeset_post()` and
//! `trash_changeset_post()`, and what a publish does around its settings.
//! The type has no ported kind of its own: its post is written as
//! `wp_insert_post()` writes it, for the one case the save ports.

use hyscribe_db::{PostFields, Write};
use hyscribe_phpser::Value;

use crate::options::{
    Autoload, Meta, add_metadata, get_metadata, sanitize_option, update_metadata, update_option,
};
use crate::{Error, actions};

use super::{Context, Result, date, valid_text};

/// The type of a changeset.
const TYPE: &str = "customize_changeset";

/// `wp_insert_post()` of a new changeset `uuid` that is published at once:
/// its ID. Its title is trimmed and filtered as a post's is; its content, the
/// JSON of the settings, is kept as it is, as the manager's
/// `preserve_insert_changeset_post_content` filter keeps it.
pub async fn insert_published(
    write: &mut Write<'_>,
    ctx: &Context,
    (uuid, title, content): (&str, &[u8], &[u8]),
) -> Result<u64> {
    let dates = date::Dates::read(write, ctx.now).await?;
    let title = hyscribe_phpser::php_trim(title);
    let title = if ctx.unfiltered_html {
        title.to_vec()
    } else {
        hyscribe_render::kses::wp_kses_data(title)
    };
    let (local, gmt) = (dates.local_now(), dates.gmt_now());
    let fields = PostFields {
        author: ctx.user,
        date: local.clone(),
        date_gmt: gmt.clone(),
        content: content.to_vec(),
        content_filtered: Vec::new(),
        title,
        excerpt: Vec::new(),
        status: "publish".into(),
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
    let id = write.insert_post(&fields).await?;
    let guid = [&ctx.home[..], b"/?p=", id.to_string().as_bytes()].concat();
    write.set_post_guid(id, &guid).await?;
    Ok(id)
}

/// `current_time( 'mysql', true )`.
pub async fn gmt_now(write: &mut Write<'_>, ctx: &Context) -> Result<String> {
    Ok(date::Dates::read(write, ctx.now).await?.gmt_now())
}

/// `WP_Customize_Manager::trash_changeset_post()` of the published
/// changeset `id`: its status is kept in the trash meta and the row set to
/// `trash` directly, with no `__trashed` suffix on its name.
pub async fn trash(write: &mut Write<'_>, ctx: &Context, id: u64) -> Result<()> {
    let status = Value::String(b"publish".to_vec());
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

/// `update_option( $name, $value, true )`, as `WP_Customize_Setting::update()`
/// of an option setting stores its value, which `sanitize_option()` has seen;
/// the settings error it adds is dropped, as a request with no Settings
/// screen does.
pub async fn store_option(write: &mut Write<'_>, name: &str, value: Value) -> Result<()> {
    let value = sanitize_option(write, name, value).await?.value;
    update_option(write, name, &value, Some(Autoload::On)).await?;
    Ok(())
}

/// `WP_Customize_Manager::dismiss_user_auto_draft_changesets()`: the auto
/// drafts of `user`, newest first, are marked dismissed so the Customizer
/// does not offer to restore them.
pub async fn dismiss_auto_drafts(write: &mut Write<'_>, user: u64) -> Result<()> {
    let key = "_customize_restore_dismissed";
    let mut offered = Vec::new();
    for id in write.status_post_ids(TYPE, "auto-draft").await? {
        let post = super::existing(write, id).await?;
        if post.author == user && get_metadata(write, Meta::Post, id, key).await?.is_empty() {
            offered.push((post.date, id));
        }
    }
    offered.sort_unstable_by(|a, b| b.cmp(a));
    for (_, id) in offered {
        update_metadata(write, Meta::Post, id, key, &Value::Bool(true), &Value::Null).await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests;
