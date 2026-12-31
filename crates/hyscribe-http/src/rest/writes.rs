// SPDX-License-Identifier: AGPL-3.0-or-later

//! The REST API's writes (MVP 4.3, ADR 0013's amendment): a request whose
//! checks pass in `hyscribe-rest` gives a plan, written here in one action
//! of the writer (ADR 0012) with `hyscribe-write`'s ported functions, as
//! `saves::act()` writes hs-admin's; the answer is then made from the site
//! reloaded, as PHP prepares the post it has just written.

use std::sync::Arc;

use hyscribe_db::{DbError, Meta, Write};
use hyscribe_model::hooks::Dispatch;
use hyscribe_phpser::Value;
use hyscribe_phpser::{addslashes, wp_slash};
use hyscribe_render::date::Zone;
use hyscribe_rest::MetaWrite;
use hyscribe_rest::{
    Answer, CommentSave, MenuSave, Outcome, Pending, Plan, Preferences, Request, Save, Served,
    Setting, SettingsSave, TermSave, UserSave,
};
use hyscribe_write::Error;
use hyscribe_write::comments::{
    CommentEdit, Commenter, Moderation, NewComment, allow_and_insert_comment, delete_comment,
    insert_note, moderate, spam_comment, trash_comment, update_comment,
};
use hyscribe_write::menus::{MenuError, MenuItem, wp_update_nav_menu_item};
use hyscribe_write::options::{
    add_metadata, add_option, delete_metadata, delete_option, get_option, sanitize_update,
    update_metadata, update_option,
};
use hyscribe_write::posts::{
    AttachmentDeleted, Context, PostArgs, PostType, Removal, Revisioned,
    get_user_global_styles_post_id, stick_post, unstick_post, wp_after_insert_post,
    wp_create_post_autosave, wp_delete_attachment, wp_delete_post, wp_insert_post_quietly,
    wp_remove_registered_post, wp_trash_post, wp_unique_post_slug, wp_update_post_quietly,
};
use hyscribe_write::terms::{
    Deletion, Registered, Taxonomy, TaxonomyRef, TermArgs, TermError, TermList, TermRef,
    wp_delete_term, wp_insert_term, wp_set_object_terms, wp_set_post_terms, wp_update_term,
};
use hyscribe_write::users::{UserData, add_role, wp_delete_user, wp_insert_user, wp_update_user};
use tokio::runtime::Handle;

use axum::response::Response;

use super::{Rest, Routes, sent, widgets};
use crate::Site;
use crate::login::LoginReads;
use crate::mail::{Outbox, queue_changes};
use crate::outbound::insert_navigation;

/// The current user, their session's token, the time and the runtime.
pub(super) type Asker = (u64, Vec<u8>, i64, Handle);

/// The answer to a write whose checks passed: refused without a writer,
/// else `pending`'s plan written in one action and the answer made
/// from the site reloaded; 501 for what `hyscribe-write` does not port,
/// and the database error page for an error, the write rolled back.
pub(super) fn answer(
    site: &Arc<Site>,
    request: &Request,
    pending: Pending,
    (user, token, now, handle): Asker,
) -> Response {
    let Some(writer) = &site.writer else {
        return sent(read_only());
    };
    let outcome = made(site, writer, &pending.plan, now, &handle);
    finished(
        site,
        writer,
        request,
        pending,
        outcome,
        (user, token, now, handle),
    )
}

/// `plan` written with `writer` in one action, the mail it queues sent once
/// it commits.
fn made(
    site: &Site,
    writer: &hyscribe_db::Writer,
    plan: &Plan,
    now: i64,
    handle: &Handle,
) -> Result<Outcome, Error> {
    if let hyscribe_rest::Write::Widget(Some(widget)) = &plan.write {
        let allowed = widgets::allowed(site, plan.unfiltered_html, widget, (now, handle));
        return handle
            .block_on(async { widgets::act(writer.begin().await, widget, allowed).await });
    }
    let ctx = context(site, plan, now);
    let outbox = Outbox::new(Arc::clone(&site.mailer));
    let deleting = matches!(plan.write, hyscribe_rest::Write::DeleteAttachment(_));
    // The files PHP deletes with an attachment are the uploads folder's.
    let uploads = site.uploads.as_ref();
    if deleting && uploads.is_none() {
        return Err(Error::Unported("an attachment without an uploads folder"));
    }
    let own = own_types(site);
    let taxonomies = own_taxonomies(site);
    let acting = (&ctx, &own[..], &taxonomies[..]);
    let done = handle.block_on(async { act(writer.begin().await, plan, acting, &outbox).await })?;
    // Only once the rows are committed: a file never goes with a row that stays.
    let Outcome::Deleted(id, files) = done else {
        return Ok(done);
    };
    if let Some(uploads) = uploads {
        uploads.delete(&files);
    }
    Ok(Outcome::Written(id))
}

/// The answer to a write that came to `outcome`: made from the site
/// reloaded, 501 for what `hyscribe-write` does not port, and the database
/// error page for an error, the write rolled back. A batch's next write is
/// made with `writer` in its own action, one after the other.
pub(super) fn finished(
    site: &Arc<Site>,
    writer: &hyscribe_db::Writer,
    request: &Request,
    pending: Pending,
    outcome: Result<Outcome, Error>,
    (user, token, now, handle): Asker,
) -> Response {
    let (mut pending, mut outcome) = (pending, outcome);
    loop {
        let answered = match outcome {
            // What PHP refuses past the checks only as another write gets in.
            Err(Error::Unported(_) | Error::Refused(_)) => Ok(Answer::Served(Served::not_ported())),
            Err(err) => Err(err),
            Ok(outcome) => {
                let reloaded = handle.block_on(site.reloaded());
                let fresh = reloaded.as_ref().unwrap_or(site);
                let mut reads = LoginReads::new(fresh, handle.clone(), now);
                reads.reads.wait_until(fresh.deadline());
                reads.act_as(user, token.clone());
                // A batch goes on to the extensions' routes it has left.
                let plugins = Routes::of(site, &token, now, &handle);
                let mut rest = Rest::new(reads, fresh, user, plugins);
                let viewer = request.user(&rest);
                rest.reads.render_as(viewer);
                let answered = hyscribe_rest::written(&rest, request, pending, outcome);
                let Rest { reads, .. } = rest;
                reads.reads.finish().map(|()| answered).map_err(Error::Db)
            }
        };
        match answered {
            Ok(Answer::Write(next)) => {
                pending = *next;
                outcome = made(site, writer, &pending.plan, now, &handle);
            }
            // A core write's answer, never an extension's fatal error.
            Ok(answered) => return sent(answered.served().unwrap_or_else(Served::not_ported)),
            Err(err) => return crate::html(crate::database_error(site, &format!("{err:?}"))),
        }
    }
}

/// The posts' context of `plan` on `site` at `now`, its uploads on the
/// host of `siteurl` (`wp_upload_dir()`).
pub(super) fn context(site: &Site, plan: &Plan, now: i64) -> Context {
    Context {
        user: plan.user,
        can_publish: plan.can_publish,
        home: site.home.as_bytes().to_vec(),
        upload_host: hyscribe_render::link::host(site.raw_option("siteurl")),
        unfiltered_html: plan.unfiltered_html,
        is_admin: false,
        constants: site.constants,
        now,
    }
}

/// The post types the request's extensions registered, as their posts' writes
/// take them; one the writes do not take keeps why.
pub(crate) fn own_types(site: &Site) -> Vec<(String, Result<PostType, Error>)> {
    let running = site.running.as_ref();
    running.map_or_else(Vec::new, |running| types_of(&running.request))
}

/// [`own_types`] of `request`'s extensions.
pub(crate) fn types_of(request: &hyscribe_ext::Request) -> Vec<(String, Result<PostType, Error>)> {
    let types = request.own_types().into_iter();
    types
        .map(|own| {
            let post_type = taken(&own);
            (own.name, post_type)
        })
        .collect()
}

/// The taxonomies the request's extensions registered, as the writes of their
/// terms take them.
fn own_taxonomies(site: &Site) -> Vec<Registered> {
    let running = site.running.iter();
    let taxonomies = running.flat_map(|running| Dispatch::taxonomies(&*running.request));
    taxonomies.map(|own| Registered::of(&own)).collect()
}

/// A type an extension registered with the statuses core gives any post.
pub(crate) fn taken(own: &hyscribe_ext::OwnType) -> Result<PostType, Error> {
    crate::extensions::write_type(own).map(PostType::with_core_statuses)
}

/// The posts' context and the extensions' post types and taxonomies a write
/// acts with.
pub(super) type Acting<'a> = (
    &'a Context,
    &'a [(String, Result<PostType, Error>)],
    &'a [Registered],
);

/// The type `name` where an extension registered it.
fn own_type<'a>((_, own, _): Acting<'a>, name: &str) -> Result<Option<&'a PostType>, Error> {
    match own.iter().find(|(own, _)| own == name) {
        None => Ok(None),
        Some((_, Ok(own))) => Ok(Some(own)),
        Some((_, Err(_))) => Err(Error::Unported("a post type the writes do not take")),
    }
}

/// `wp_trash_post()` or `wp_delete_post()` of post `id`, whichever type it is
/// of: false for the post that is not there.
async fn removed(
    write: &mut Write<'_>,
    acting: Acting<'_>,
    (id, removal): (u64, Removal),
) -> Result<bool, Error> {
    let ctx = acting.0;
    let post = write.post(id).await?;
    let own = match &post {
        Some(post) => own_type(acting, &post.post_type)?,
        None => None,
    };
    let removed = match (own, removal) {
        (Some(own), removal) => wp_remove_registered_post(write, ctx, id, removal, own).await,
        (None, Removal::Trash) => wp_trash_post(write, ctx, id).await,
        (None, _) => wp_delete_post(write, ctx, id, true).await,
    };
    match removed {
        // `wp_trash_post()` is false where `wp_update_post()` refuses the post.
        Err(Error::Refused("empty_content")) => Ok(false),
        removed => removed,
    }
}

/// Shadow mode's refusal, `wp_die()`'s JSON as a REST request gets it.
pub(super) fn read_only() -> Served {
    let error = format!(
        r#"{{"code":"wp_die","message":"{}","data":{{"status":403}},"additional_errors":[]}}"#,
        hyscribe_admin::login::READ_ONLY
    );
    Served {
        status: 403,
        headers: vec![(
            "Content-Type".into(),
            "application/json; charset=UTF-8".into(),
        )],
        body: error.into_bytes(),
    }
}

/// Writes `plan` as one action in `write`, once begun: committed when it
/// is written, then the mails it queued in `outbox` sent; rolled back,
/// its mails dropped, when PHP refuses it or an error stops it.
pub(super) async fn act(
    write: Result<Write<'_>, DbError>,
    plan: &Plan,
    acting: Acting<'_>,
    outbox: &Outbox,
) -> Result<Outcome, Error> {
    let mut write = write?;
    let outcome = match written(&mut write, plan, acting, outbox).await {
        Ok(outcome @ (Outcome::Written(_) | Outcome::Cached(_) | Outcome::Deleted(..))) => {
            write.commit().await.map(|()| outcome).map_err(Into::into)
        }
        outcome => outcome,
    };
    match outcome {
        Ok(Outcome::Written(_) | Outcome::Cached(_) | Outcome::Deleted(..)) => {
            outbox.send().await;
        }
        _ => outbox.clear(),
    }
    outcome
}

/// Writes `plan` in `write`: what the write came to, or the error that
/// stopped it.
async fn written(
    write: &mut Write<'_>,
    plan: &Plan,
    acting: Acting<'_>,
    outbox: &Outbox,
) -> Result<Outcome, Error> {
    let ctx = acting.0;
    let done = |written: bool, id: u64| match written {
        true => Outcome::Written(id),
        false => Outcome::Refused("rest_cannot_delete"),
    };
    match &plan.write {
        hyscribe_rest::Write::Save(save) | hyscribe_rest::Write::Autosave(save) => {
            let own = own_type(acting, &save.post_type)?;
            let slug = slug(write, save, own).await?;
            match plan.write {
                hyscribe_rest::Write::Save(_) => {
                    saved(write, save, slug, (ctx, own, acting.2)).await
                }
                _ => autosaved(write, save, slug, (ctx, own)).await,
            }
        }
        hyscribe_rest::Write::MenuItem(save) => menu_item_saved(write, save, ctx).await,
        hyscribe_rest::Write::Trash(id) => {
            let trashed = removed(write, acting, (*id, Removal::Trash)).await?;
            Ok(done(trashed, *id))
        }
        hyscribe_rest::Write::Delete(id) => {
            let deleted = removed(write, acting, (*id, Removal::Delete(true))).await?;
            Ok(done(deleted, *id))
        }
        hyscribe_rest::Write::DeleteAttachment(id) => {
            let deleted = wp_delete_attachment(write, ctx, *id, true).await?;
            Ok(match deleted {
                Some(AttachmentDeleted::Deleted(files)) => Outcome::Deleted(*id, files),
                _ => Outcome::Refused("rest_cannot_delete"),
            })
        }
        // `rest::uploads` writes a file first, and `made()` a widget.
        hyscribe_rest::Write::Upload(_) | hyscribe_rest::Write::Widget(_) => {
            Err(Error::Unported("an upload's file"))
        }
        // Its file is edited and written first, by `rest::uploads`.
        hyscribe_rest::Write::Edit(_) => Err(Error::Unported("an image edit's file")),
        hyscribe_rest::Write::Term(save) => term_saved(write, save, acting).await,
        hyscribe_rest::Write::DeleteTerm(taxonomy, id) => {
            let deleted = wp_delete_term(write, taxonomy_of(taxonomy, acting)?, *id).await;
            Ok(done(term_kept(deleted)? == Ok(Deletion::Deleted), *id))
        }
        hyscribe_rest::Write::Settings(save) => settings_saved(write, save).await,
        hyscribe_rest::Write::Comment(save) => comment_saved(write, save, plan, ctx, outbox).await,
        hyscribe_rest::Write::TrashComment(id) => {
            let trashed = trash_comment(write, comments_context(ctx), *id).await?;
            Ok(done(trashed, *id))
        }
        hyscribe_rest::Write::DeleteComment(id) => {
            let deleted = delete_comment(write, comments_context(ctx), *id, true).await?;
            Ok(done(deleted, *id))
        }
        hyscribe_rest::Write::User(save) => user_saved(write, save, ctx, outbox).await,
        hyscribe_rest::Write::DeleteUser(id, reassign) => {
            Ok(match wp_delete_user(write, *id, *reassign, ctx).await? {
                Some(files) => Outcome::Deleted(*id, files),
                None => Outcome::Refused("rest_cannot_delete"),
            })
        }
        hyscribe_rest::Write::StylesPost(stylesheet) => {
            let stylesheet = stylesheet.as_deref().unwrap_or_default();
            let id = get_user_global_styles_post_id(write, ctx, stylesheet).await?;
            Ok(Outcome::Written(id))
        }
        hyscribe_rest::Write::NavigationFallback(post) => {
            let Some(post) = post else {
                return Ok(Outcome::Written(0));
            };
            let fields = [&post.title[..], &post.name, &post.content];
            Ok(Outcome::Written(
                insert_navigation(write, ctx, fields).await?,
            ))
        }
    }
}

/// A classic menu's item from `wp_update_nav_menu_item()` on, without its
/// after hooks, which the controller fires at the end with
/// `wp_after_insert_post()`; PHP's errors of the item and the menu are
/// answered.
async fn menu_item_saved(
    write: &mut Write<'_>,
    save: &MenuSave,
    ctx: &Context,
) -> Result<Outcome, Error> {
    let number = |number: i64| Value::Int(number);
    let item = MenuItem {
        db_id: number(save.id.cast_signed()),
        object_id: number(save.object_id),
        object: save.object.clone(),
        parent_id: number(save.parent),
        position: number(save.position),
        kind: save.kind.clone(),
        title: save.title.clone(),
        url: save.url.clone(),
        description: save.description.clone(),
        attr_title: save.attr_title.clone(),
        target: save.target.clone(),
        classes: save.classes.clone(),
        xfn: save.xfn.clone(),
        publish: save.publish,
        draft: !save.publish,
    };
    let before = match save.id {
        0 => None,
        id => write.post(id).await?,
    };
    let at = (save.menu, save.id.cast_signed());
    let failed = |code, message: &str| Ok(Outcome::Failed(code, message.into(), 400));
    match wp_update_nav_menu_item(write, ctx, at, &item).await {
        Ok(id) => {
            wp_after_insert_post(write, ctx, (id, before.as_ref()), None).await?;
            Ok(Outcome::Written(id))
        }
        Err(MenuError::NotAnItem) => failed(
            "update_nav_menu_item_failed",
            "The given object ID is not that of a menu item.",
        ),
        Err(MenuError::InvalidMenu) => failed("invalid_menu_id", "Invalid menu ID."),
        Err(MenuError::Write(Error::InvalidText(last_error))) => {
            Ok(Outcome::InvalidText(last_error))
        }
        Err(MenuError::Write(err)) => Err(err),
        Err(_) => Err(Error::Unported("an error of the menu's term")),
    }
}

/// A user's create or update from `wp_insert_user()` or `wp_update_user()`
/// on, its fields slashed, an update's notices to the user queued in
/// `outbox`, then each role added.
async fn user_saved(
    write: &mut Write<'_>,
    save: &UserSave,
    ctx: &Context,
    outbox: &Outbox,
) -> Result<Outcome, Error> {
    let slashed = |field: &Option<Vec<u8>>| field.as_deref().map(addslashes);
    let data = UserData {
        id: save.id,
        user_login: slashed(&save.login),
        user_pass: slashed(&save.pass),
        user_email: slashed(&save.email),
        display_name: slashed(&save.display_name),
        first_name: slashed(&save.first_name),
        last_name: slashed(&save.last_name),
        nickname: slashed(&save.nickname),
        user_nicename: slashed(&save.nicename),
        description: slashed(&save.description),
        user_url: slashed(&save.url),
        locale: slashed(&save.locale),
        role: save.roles.as_ref().map(|_| Vec::new()),
        ..UserData::default()
    };
    let saved = match save.id {
        0 => wp_insert_user(write, &data).await,
        _ => match wp_update_user(write, &data).await {
            Ok(updated) => {
                let home = String::from_utf8_lossy(&ctx.home);
                queue_changes(write, &home, &updated, outbox).await?;
                Ok(updated.id)
            }
            Err(err) => Err(err),
        },
    };
    let id = match saved {
        Ok(id) => id,
        Err(Error::Refused(code)) => return Ok(Outcome::Refused(code)),
        Err(err) => return Err(err),
    };
    for role in save.roles.iter().flatten() {
        add_role(write, id, role).await?;
    }
    if let Some(Preferences { key, value }) = &save.preferences {
        let any = Value::String(Vec::new());
        match value {
            Some(value) => {
                // `update_value()` slashes what `update_metadata()` unslashes.
                let value = wp_slash(value.clone());
                update_metadata(write, Meta::User, id, key, &value, &any).await?;
            }
            None => {
                delete_metadata(write, Meta::User, id, key, &any, false).await?;
            }
        }
    }
    Ok(Outcome::Written(id))
}

/// The comment functions' context: the request's time and `home_url()`.
fn comments_context(ctx: &Context) -> hyscribe_write::comments::Context<'_> {
    hyscribe_write::comments::Context {
        now: ctx.now,
        home: &ctx.home,
        empty_trash_days: ctx.constants.empty_trash_days,
    }
}

/// A comment's create from `wp_allow_comment()` on, or update from
/// `wp_update_comment()` on, then `handle_status_param()`.
async fn comment_saved(
    write: &mut Write<'_>,
    save: &CommentSave,
    plan: &Plan,
    ctx: &Context,
    outbox: &Outbox,
) -> Result<Outcome, Error> {
    let context = comments_context(ctx);
    let text = |field: &Option<Vec<u8>>| field.clone().unwrap_or_default();
    let id = if save.id == 0 {
        let now = hyscribe_render::date::format_unix("Y-m-d H:i:s", ctx.now, Zone::Utc);
        let (date, date_gmt) = match &save.date {
            Some((date, gmt)) => (Some(date.clone()), gmt.clone()),
            None => (None, now),
        };
        let comment = NewComment {
            post_id: save.post_id.unwrap_or_default(),
            parent: save.parent.unwrap_or_default(),
            user_id: save.user_id.unwrap_or_default(),
            author: text(&save.author),
            author_email: text(&save.author_email),
            author_url: text(&save.author_url),
            author_ip: save.author_ip.clone(),
            agent: text(&save.agent),
            content: text(&save.content),
            date,
            date_gmt: Some(date_gmt),
            ..NewComment::default()
        };
        let commenter = Commenter {
            moderate_comments: save.moderate_comments,
            manage_options: save.skip_flood,
            unfiltered_html: plan.unfiltered_html,
        };
        if save.note || save.reaction {
            insert_note(write, context, comment, plan.unfiltered_html, save.reaction).await?
        } else {
            match allow_and_insert_comment(write, context, comment, commenter).await? {
                Ok(id) => id,
                Err(refused) => {
                    use hyscribe_write::comments::Refused;
                    let code = refused.code();
                    return Ok(match refused {
                        Refused::DuplicateMessage(text) => Outcome::Failed(code, text, 409),
                        Refused::FloodMessage(text) => Outcome::Failed(code, text, 400),
                        _ => Outcome::Refused(code),
                    });
                }
            }
        }
    } else {
        let edit = CommentEdit {
            id: save.id,
            post_id: save.post_id,
            author: save.author.clone(),
            author_email: save.author_email.clone(),
            author_url: save.author_url.clone(),
            author_ip: Some(save.author_ip.clone()),
            date: save.date.as_ref().map(|(date, _)| date.clone()),
            content: save.content.clone(),
            agent: save.agent.clone(),
            parent: save.parent,
            user_id: save.user_id,
            ..CommentEdit::default()
        };
        if update_comment(write, context, &edit, save.kses)
            .await?
            .is_none()
        {
            return Ok(Outcome::Refused("rest_comment_failed_edit"));
        }
        save.id
    };
    if let Some(status) = &save.status {
        status_changed(write, ctx, id, status, outbox).await?;
    }
    for (key, value) in &save.meta {
        let any = Value::String(Vec::new());
        match value {
            Value::Null => {
                delete_metadata(write, Meta::Comment, id, key, &any, false).await?;
            }
            value => {
                let value = Value::String(addslashes(&value.to_php_string()));
                update_metadata(write, Meta::Comment, id, key, &value, &any).await?;
            }
        }
    }
    Ok(Outcome::Written(id))
}

/// `handle_status_param()`: the comment given `status`, unless it has it.
async fn status_changed(
    write: &mut Write<'_>,
    ctx: &Context,
    id: u64,
    status: &[u8],
    outbox: &Outbox,
) -> Result<(), DbError> {
    // `wp_get_comment_status()`; the comment was just written.
    let approved = write.comment(id).await?.unwrap_or_default().approved;
    let old: &[u8] = match approved.as_str() {
        "1" => b"approved",
        "0" => b"unapproved",
        other => other.as_bytes(),
    };
    if old == status {
        return Ok(());
    }
    let change = match status {
        b"approved" | b"approve" | b"1" => Moderation::Status("approve"),
        b"hold" | b"0" => Moderation::Status("hold"),
        b"spam" => {
            return spam_comment(write, comments_context(ctx), id)
                .await
                .map(drop);
        }
        b"trash" => {
            return trash_comment(write, comments_context(ctx), id)
                .await
                .map(drop);
        }
        b"unspam" => Moderation::Unspam,
        b"untrash" => Moderation::Untrash,
        _ => return Ok(()),
    };
    let notify = async |write: &mut Write<'_>, id| {
        crate::mail::queue_approval(write, ctx, id, &outbox.mailer).await
    };
    moderate(write, id, change, notify).await.map(drop)
}

/// The taxonomy named `name`, of those whose terms are written: core's, or
/// one an extension of the request registered.
fn taxonomy_of<'a>(name: &str, (_, _, own): Acting<'a>) -> Result<TaxonomyRef<'a>, Error> {
    match name {
        "category" => Ok(Taxonomy::Category.into()),
        "post_tag" => Ok(Taxonomy::PostTag.into()),
        _ => own
            .iter()
            .find(|own| own.name == name)
            .map(TaxonomyRef::Registered)
            .ok_or(Error::Unported("the terms of this taxonomy")),
    }
}

/// A term function's result: its database and unported errors stop the
/// write, the others are what PHP answers.
fn term_kept<T>(result: Result<T, TermError>) -> Result<Result<T, Outcome>, Error> {
    let refused = match result {
        Ok(value) => return Ok(Ok(value)),
        Err(TermError::EmptyName) => Outcome::Refused("empty_term_name"),
        Err(TermError::InvalidName) => Outcome::Refused("invalid_term_name"),
        Err(TermError::MissingParent) => Outcome::Refused("missing_parent"),
        Err(TermError::InvalidTerm) => Outcome::Refused("invalid_term"),
        Err(TermError::Exists(id)) => Outcome::Exists(id),
        Err(TermError::DuplicateSlug(slug)) => Outcome::Duplicate(slug),
        Err(err) => return Err(err.into()),
    };
    Ok(Err(refused))
}

/// `create_item()` or `update_item()` of a term from `wp_insert_term()` or
/// `wp_update_term()` on, its texts slashed as `wp_slash()` gives them.
async fn term_saved(
    write: &mut Write<'_>,
    save: &TermSave,
    acting: Acting<'_>,
) -> Result<Outcome, Error> {
    let slashed = |text: &Option<Vec<u8>>| text.as_deref().map(addslashes);
    let (name, slug, description) = (
        slashed(&save.name),
        slashed(&save.slug),
        slashed(&save.description),
    );
    let args = TermArgs {
        name: name.as_deref(),
        slug: slug.as_deref(),
        description: description.as_deref(),
        parent: save.parent.map(|parent| parent as i64),
        ..TermArgs::default()
    };
    let taxonomy = taxonomy_of(save.taxonomy, acting)?;
    let saved = match save.id {
        0 => wp_insert_term(write, taxonomy, args.name.unwrap_or_default(), &args).await,
        id => wp_update_term(write, taxonomy, id, &args).await,
    };
    Ok(match term_kept(saved)? {
        Ok(ids) => Outcome::Written(ids.term_id),
        Err(refused) => refused,
    })
}

/// The settings' update: each option sanitized and updated, or deleted;
/// the changed rows' values, as PHP's options cache keeps them.
async fn settings_saved(write: &mut Write<'_>, save: &SettingsSave) -> Result<Outcome, Error> {
    let mut cached = Vec::new();
    for Setting {
        option,
        value,
        default,
    } in &save.options
    {
        let Some(value) = value else {
            delete_option(write, option).await?;
            continue;
        };
        let missing = get_option(write, option).await? == Value::Bool(false);
        let given = value.clone();
        let sanitized = sanitize_update(write, option, value.clone()).await?;
        if sanitized.unchecked {
            continue;
        }
        let mut value = sanitized.value;
        // `sanitize_option()` falls back on `get_option()`, which reads the
        // default for an option not stored.
        if let Some(default) = default.as_ref().filter(|_| missing)
            && value == Value::Bool(false)
            && given != Value::Bool(false)
        {
            value = default.clone();
        }
        let changed = match default {
            Some(default) if missing && *default != value => {
                add_option(write, option, &value, None).await?
            }
            Some(_) if missing => false,
            _ => update_option(write, option, &value, None).await?,
        };
        if changed {
            cached.push((option.clone(), value));
        }
    }
    Ok(Outcome::Cached(cached))
}

/// The fields `save` gives, on `wp_insert_post()`'s arguments.
pub(crate) fn fields(save: &Save, slug: Option<&Vec<u8>>, args: &mut PostArgs) {
    let put = |field: &mut Vec<u8>, value: &Option<Vec<u8>>| {
        if let Some(value) = value {
            field.clone_from(value);
        }
    };
    put(&mut args.title, &save.title);
    put(&mut args.content, &save.content);
    put(&mut args.excerpt, &save.excerpt);
    put(&mut args.password, &save.password);
    let text = |field: &mut String, value: &Option<String>| {
        if let Some(value) = value {
            field.clone_from(value);
        }
    };
    text(&mut args.status, &save.status);
    text(&mut args.comment_status, &save.comment_status);
    text(&mut args.ping_status, &save.ping_status);
    if let Some((date, gmt)) = &save.date {
        args.date.clone_from(date);
        args.date_gmt.clone_from(gmt);
    }
    args.edit_date = save.edit_date;
    if let Some(slug) = slug {
        args.name = Some(slug.clone());
    }
    args.author = save.author.or(args.author);
    args.parent = save.parent.unwrap_or(args.parent);
    args.menu_order = save.menu_order.unwrap_or(args.menu_order);
    // Only flat taxonomies are given by name, which `Taxonomy` ports.
    let tax_input = save.tax_input.iter().filter_map(|(taxonomy, terms)| {
        Taxonomy::named(taxonomy).map(|taxonomy| (taxonomy, terms.clone()))
    });
    args.tax_input = tax_input.collect();
    args.meta_input.clone_from(&save.meta_input);
}

/// The slug `save` gives, made unique where the controller does.
async fn slug(
    write: &mut Write<'_>,
    save: &Save,
    own: Option<&PostType>,
) -> Result<Option<Vec<u8>>, Error> {
    let mut slug = save.slug.clone();
    if let (Some(parent), Some(name)) = (save.unique_slug, &slug) {
        let unique = wp_unique_post_slug(
            write,
            name.clone(),
            (save.id, "publish"),
            (&save.post_type, own),
            parent,
        );
        slug = Some(unique.await?);
    }
    Ok(slug)
}

/// `WP_REST_Meta_Fields::update_value()` of the `changes` to the meta an
/// extension registered, of the post `id`.
pub(crate) async fn registered_meta(
    write: &mut Write<'_>,
    id: u64,
    changes: &[(String, MetaWrite)],
) -> Result<(), Error> {
    let any = Value::String(Vec::new());
    for (key, change) in changes {
        match change {
            MetaWrite::Set(value) => {
                let value = wp_slash(value.clone());
                update_metadata(write, Meta::Post, id, key, &value, &Value::Null).await?;
            }
            MetaWrite::Delete => {
                delete_metadata(write, Meta::Post, id, key, &any, false).await?;
            }
            MetaWrite::Rows { remove, add } => {
                for value in remove {
                    let value = wp_slash(value.clone());
                    delete_metadata(write, Meta::Post, id, key, &value, false).await?;
                }
                for value in add {
                    let value = wp_slash(value.clone());
                    add_metadata(write, Meta::Post, id, key, &value, false).await?;
                }
            }
        }
    }
    Ok(())
}

/// The autosaves controller's `create_item()` from its write on.
async fn autosaved(
    write: &mut Write<'_>,
    save: &Save,
    slug: Option<Vec<u8>>,
    (ctx, own): (&Context, Option<&PostType>),
) -> Result<Outcome, Error> {
    let revisioned = Revisioned {
        title: save.title.clone(),
        content: save.content.clone(),
        excerpt: save.excerpt.clone(),
    };
    let change = |args: &mut PostArgs| fields(save, slug.as_ref(), args);
    match wp_create_post_autosave(write, ctx, save.id, &revisioned, &change, own).await {
        Ok(id) => Ok(Outcome::Written(id)),
        Err(Error::Refused("empty_content")) => Ok(Outcome::Refused("empty_content")),
        Err(Error::InvalidText(last_error)) => Ok(Outcome::InvalidText(last_error)),
        Err(err) => Err(err),
    }
}

/// `create_item()` or `update_item()` from `wp_insert_post()` on.
async fn saved(
    write: &mut Write<'_>,
    save: &Save,
    slug: Option<Vec<u8>>,
    (ctx, own, taxonomies): (&Context, Option<&PostType>, &[Registered]),
) -> Result<Outcome, Error> {
    // The controller fires the after hooks, which save the revision, at the end.
    let change = |args: &mut PostArgs| fields(save, slug.as_ref(), args);
    let saved = if save.id == 0 {
        let mut args = PostArgs {
            post_type: save.post_type.clone(),
            ..PostArgs::default()
        };
        change(&mut args);
        let inserted = wp_insert_post_quietly(write, ctx, args, own).await;
        inserted.map(|id| (id, None))
    } else {
        let updated = wp_update_post_quietly(write, ctx, save.id, &change, own).await;
        updated.map(|(id, before)| (id, Some(before)))
    };
    let (id, before) = match saved {
        Ok(saved) => saved,
        Err(Error::Refused("empty_content")) => return Ok(Outcome::Refused("empty_content")),
        Err(Error::InvalidText(last_error)) => return Ok(Outcome::InvalidText(last_error)),
        Err(err) => return Err(err),
    };
    // The templates' controller lets the insert fire its after hooks, and
    // fires them again at the end.
    if matches!(&*save.post_type, "wp_template" | "wp_template_part") {
        wp_after_insert_post(write, ctx, (id, before.as_ref()), own).await?;
    }
    match save.sticky {
        Some(true) => stick_post(write, id).await?,
        Some(false) => unstick_post(write, id).await?,
        None => {}
    }
    let any = Value::String(Vec::new());
    match save.thumbnail {
        Some(0) => {
            delete_metadata(write, Meta::Post, id, "_thumbnail_id", &any, false).await?;
        }
        Some(image) => {
            let image = Value::Int(image.cast_signed());
            update_metadata(write, Meta::Post, id, "_thumbnail_id", &image, &any).await?;
        }
        None => {}
    }
    if let Some(format) = &save.format {
        let format = TermList::Text(format);
        wp_set_post_terms(write, id, format, Taxonomy::PostFormat, false).await?;
    }
    if let Some(template) = &save.template {
        let template = Value::String(template.clone());
        update_metadata(write, Meta::Post, id, "_wp_page_template", &template, &any).await?;
    }
    for (taxonomy, ids) in [
        (Taxonomy::Category, &save.categories),
        (Taxonomy::PostTag, &save.tags),
        (Taxonomy::PatternCategory, &save.pattern_categories),
    ] {
        if let Some(ids) = ids {
            let terms: Vec<TermRef> = ids.iter().map(|&id| TermRef::Id(id)).collect();
            wp_set_object_terms(write, id, &terms, taxonomy, false).await?;
        }
    }
    for (taxonomy, ids) in &save.registered_terms {
        let terms: Vec<TermRef> = ids.iter().map(|&id| TermRef::Id(id)).collect();
        let registered = match own {
            Some(own) => own.taxonomy(taxonomy.as_bytes()),
            None => taxonomies.iter().find(|own| own.name == *taxonomy),
        };
        let taxonomy = match (registered, *taxonomy) {
            (Some(registered), _) => TaxonomyRef::Registered(registered),
            (None, "category") => TaxonomyRef::Core(Taxonomy::Category),
            (None, "post_tag") => TaxonomyRef::Core(Taxonomy::PostTag),
            (None, _) => return Err(Error::Unported("the terms of this taxonomy")),
        };
        wp_set_object_terms(write, id, &terms, taxonomy, false).await?;
    }
    registered_meta(write, id, &save.registered_meta).await?;
    for (key, value) in &save.meta {
        match value {
            Value::Null => {
                delete_metadata(write, Meta::Post, id, key, &any, false).await?;
            }
            value => {
                // `update_value()` slashes what `update_metadata()` unslashes.
                let value = Value::String(addslashes(&value.to_php_string()));
                update_metadata(write, Meta::Post, id, key, &value, &Value::Null).await?;
            }
        }
    }
    // An error of the meta is answered before what follows it.
    if save.meta_error.is_some() {
        return Ok(Outcome::Written(id));
    }
    if let Some(alt) = &save.alt_text {
        let alt = Value::String(alt.clone());
        update_metadata(
            write,
            Meta::Post,
            id,
            "_wp_attachment_image_alt",
            &alt,
            &any,
        )
        .await?;
    }
    wp_after_insert_post(write, ctx, (id, before.as_ref()), own).await?;
    Ok(Outcome::Written(id))
}
