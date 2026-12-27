// SPDX-License-Identifier: AGPL-3.0-or-later

//! What a default install hooks to saving a post: `wp_transition_post_status()`
//! and its actions, `post_updated`'s old slugs and dates, the revision
//! `wp_save_post_revision()` makes, and the checks on the post's parent.

use hyscribe_db::{PostFields, Write};
use hyscribe_model::hooks::revisions_to_keep;
use hyscribe_phpser::Value;
use hyscribe_render::kses::wp_filter_post_meta_footnotes;

use crate::options::{
    Autoload, Meta, add_metadata, delete_metadata, delete_option, get_metadata, update_option,
};

use super::{Context, Error, Kind, PostArgs, PostType, Result, date, fired, link, truthy};
use crate::terms::{Registered, TaxonomyRef, count_on_transition};
use crate::{actions, cron};

/// The ID `wp_get_post_parent_id()` gives, 0 for none.
async fn parent_of(write: &mut Write<'_>, id: u64, link: (u64, u64)) -> Result<u64> {
    if id == link.0 {
        return Ok(link.1);
    }
    Ok(write.post(id).await?.map_or(0, |post| post.parent))
}

/// `wp_find_hierarchy_loop_tortoise_hare()` from `start`, with `link` as
/// the first's parent: a member of a loop, and the loop's members.
async fn tortoise_hare(
    write: &mut Write<'_>,
    start: u64,
    link: (u64, u64),
) -> Result<Option<(u64, Vec<u64>)>> {
    let (mut tortoise, mut hare) = (start, start);
    let mut members = Vec::new();
    // The tortoise trails the hare, so the hare reaches the top first.
    loop {
        let evanescent = parent_of(write, hare, link).await?;
        if evanescent == 0 {
            return Ok(None);
        }
        hare = parent_of(write, evanescent, link).await?;
        if hare == 0 {
            return Ok(None);
        }
        members.extend([tortoise, evanescent, hare]);
        if tortoise == evanescent || tortoise == hare {
            return Ok(Some((tortoise, members)));
        }
        tortoise = parent_of(write, tortoise, link).await?;
    }
}

/// The `wp_insert_post_parent` filter, `wp_check_post_hierarchy_for_loops()`:
/// no parent for a post that would be its own ancestor.
pub(super) async fn parent_without_loop(
    write: &mut Write<'_>,
    parent: u64,
    id: u64,
) -> Result<u64> {
    if parent == 0 || id == 0 {
        return Ok(parent);
    }
    if parent == id {
        return Ok(0);
    }
    let Some((member, _)) = tortoise_hare(write, id, (id, parent)).await? else {
        return Ok(parent);
    };
    let members = tortoise_hare(write, member, (id, parent)).await?;
    if members.is_some_and(|(_, members)| members.contains(&id)) {
        return Ok(0);
    }
    // PHP breaks a loop the post is not in by updating its members.
    Err(Error::Unported("a parent already in a loop"))
}

/// `block_core_calendar_update_has_published_posts()`.
pub(super) async fn update_has_published_posts(write: &mut Write<'_>) -> Result<()> {
    let has = Value::Bool(write.published_post_exists().await?);
    update_option(write, "wp_calendar_block_has_published_posts", &has, None).await?;
    Ok(())
}

/// `"1"`, the value of the flags `_publish_post_hook()` adds.
fn one() -> Value {
    Value::String(b"1".to_vec())
}

/// `_delete_option_fresh_site()` on `hook` (`publish_post` or
/// `publish_page`), unless an extension took it off there.
async fn fresh_site_is_used(write: &mut Write<'_>, hook: &str) -> Result<()> {
    if hyscribe_model::hooks::core_removed(hook, "_delete_option_fresh_site", 0) {
        return Ok(());
    }
    let zero = Value::String(b"0".to_vec());
    update_option(write, "fresh_site", &zero, Some(Autoload::Off)).await?;
    Ok(())
}

pub(super) use hyscribe_phpser::wp_slash as slash;

/// `_publish_post_hook( $id )`.
async fn publish_post(
    write: &mut Write<'_>,
    ctx: &Context,
    id: u64,
    post: &PostFields,
) -> Result<()> {
    if truthy(
        &write
            .option_value("default_pingback_flag")
            .await?
            .unwrap_or_default(),
    ) {
        add_metadata(write, Meta::Post, id, "_pingme", &one(), true).await?;
    }
    add_metadata(write, Meta::Post, id, "_encloseme", &one(), true).await?;
    if !super::sanitize_trackback_urls(&post.to_ping).is_empty() {
        add_metadata(write, Meta::Post, id, "_trackbackme", &one(), false).await?;
    }
    let none = Value::Array(Vec::new());
    if cron::wp_next_scheduled(write, "do_pings", &none)
        .await?
        .is_none()
    {
        cron::wp_schedule_single_event(write, (ctx.now, ctx.now), "do_pings", &none).await?;
    }
    Ok(())
}

/// Core's `transition_post_status` callback at priority 5:
/// `_transition_post_status()`.
async fn transition_early(
    write: &mut Write<'_>,
    ctx: &Context,
    id: u64,
    post: &PostFields,
    (new, old): (&str, &str),
) -> Result<()> {
    if old != "publish" && new == "publish" && post.guid.is_empty() {
        let guid = link::permalink(write, ctx, id, post).await?;
        write.set_post_guid(id, &guid).await?;
    }
    let future = cron::args(Some(id));
    cron::wp_clear_scheduled_hook(write, "publish_future_post", &future).await?;
    Ok(())
}

/// Core's `transition_post_status` callbacks at priority 10: term counts,
/// `_wp_auto_add_pages_to_menu()` and the calendar option.
async fn transition_core(
    write: &mut Write<'_>,
    ctx: &Context,
    kind: Kind,
    (id, post): (u64, &PostFields),
    (new, old): (&str, &str),
    own: &[Registered],
) -> Result<()> {
    // _update_term_count_on_transition_post_status().
    if new != old {
        let core = kind.taxonomies().iter().copied().map(TaxonomyRef::Core);
        for taxonomy in core.chain(own.iter().map(TaxonomyRef::Registered)) {
            count_on_transition(write, (new, old), id, taxonomy).await?;
        }
    }
    // _wp_auto_add_pages_to_menu().
    if kind == Kind::Page && new == "publish" && old != "publish" && post.parent == 0 {
        Box::pin(crate::menus::auto_add_page(write, ctx, id)).await?;
    }
    if (new == "publish") != (old == "publish") && kind == Kind::Post {
        update_has_published_posts(write).await?;
    }
    Ok(())
}

/// `wp_transition_post_status( $new, $old, $post )` and what a default
/// install hooks to it.
pub(super) async fn transition(
    write: &mut Write<'_>,
    ctx: &Context,
    kind: Kind,
    (new, old): (&str, &str),
    (id, value): (u64, &Value),
    own: &[Registered],
) -> Result<()> {
    let post = super::existing(write, id).await?;
    let [moved, to, typed] = fired::transition_hooks(new, old, &post.post_type);
    let text = |text: &str| Value::String(text.as_bytes().to_vec());
    actions::do_action_around(
        write,
        &moved,
        || vec![text(new), text(old), value.clone()],
        (5, async |w| {
            transition_early(w, ctx, id, &post, (new, old)).await
        }),
        (10, async |w| {
            transition_core(w, ctx, kind, (id, &post), (new, old), own).await
        }),
    )
    .await?;
    actions::do_action(write, &to, vec![value.clone()]);
    let id_value = Value::Int(id.cast_signed());
    // `_delete_option_fresh_site()` at 0, `_publish_post_hook()` or
    // `_future_post_hook()` at 5.
    let published = new == "publish" && matches!(kind, Kind::Post | Kind::Page);
    actions::do_action_around(
        write,
        &typed,
        || vec![id_value, value.clone(), text(old)],
        (0, async |w| match published {
            true => fresh_site_is_used(w, &typed).await,
            false => Ok(()),
        }),
        (5, async |w| match (new, kind) {
            ("publish", Kind::Post) => publish_post(w, ctx, id, &post).await,
            ("future", _) => future_post(w, ctx, id, &post).await,
            _ => Ok(()),
        }),
    )
    .await
}

/// `_future_post_hook()`.
async fn future_post(
    write: &mut Write<'_>,
    ctx: &Context,
    id: u64,
    post: &PostFields,
) -> Result<()> {
    let future = cron::args(Some(id));
    cron::wp_clear_scheduled_hook(write, "publish_future_post", &future).await?;
    let at = date::Dates::read(write, ctx.now).await?.unix(&post.date);
    cron::wp_schedule_single_event(write, (ctx.now, at), "publish_future_post", &future).await
}

/// The day `gmdate( 'Y-m-d', strtotime( $date ) )` gives of a stored date.
fn day(date: &str) -> String {
    match date.get(..10) {
        Some("0000-00-00") => "-0001-11-30".into(),
        day => day.unwrap_or_default().into(),
    }
}

/// `wp_check_for_changed_slugs()` or `wp_check_for_changed_dates()`: keeps
/// `old` under `key` and forgets `new` there.
async fn remember_old(
    write: &mut Write<'_>,
    id: u64,
    key: &str,
    (old, new): (&[u8], &[u8]),
) -> Result<()> {
    let kept = get_metadata(write, Meta::Post, id, key).await?;
    let (old, new) = (Value::String(old.to_vec()), Value::String(new.to_vec()));
    if !old.is_empty() && !kept.contains(&old) {
        add_metadata(write, Meta::Post, id, key, &old, false).await?;
    }
    if kept.contains(&new) {
        delete_metadata(write, Meta::Post, id, key, &new, false).await?;
    }
    Ok(())
}

/// The `post_updated` action's old slugs and dates.
pub(super) async fn post_updated(
    write: &mut Write<'_>,
    kind: Kind,
    id: u64,
    before: &PostFields,
) -> Result<()> {
    let after = super::existing(write, id).await?;
    let inherited = kind == Kind::Attachment && after.status == "inherit";
    if after.status != "publish" && !inherited || kind.hierarchical() {
        return Ok(());
    }
    if after.name != before.name {
        remember_old(write, id, "_wp_old_slug", (&before.name, &after.name)).await?;
    }
    let (old, new) = (day(&before.date), day(&after.date));
    if old != new {
        remember_old(write, id, "_wp_old_date", (old.as_bytes(), new.as_bytes())).await?;
    }
    Ok(())
}

/// `_wp_get_post_revision_version()` of the revision `name`.
fn revision_version(name: &[u8]) -> u64 {
    let name = String::from_utf8_lossy(name);
    let (version, digits) = marked(&name, "-v").unwrap_or_default();
    let version = version.parse().unwrap_or(u64::MAX);
    if digits { version } else { 0 }
}

/// What follows `<post>-autosave` or `<post>-revision`, and `after` it, in
/// the revision `name`, and whether that is digits only.
fn marked<'a>(name: &'a str, after: &str) -> Option<(&'a str, bool)> {
    let (post, rest) = name.split_once('-')?;
    let kind = rest
        .strip_prefix("autosave")
        .or(rest.strip_prefix("revision"));
    let rest = kind?.strip_prefix(after)?;
    let digits = |text: &str| !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
    digits(post).then_some((rest, digits(rest)))
}

/// `edit_post()`'s `_wp_upgrade_revisions_of_post( $id )`, where the oldest
/// revision is from before WordPress 3.6: each gets its version and the
/// author of the one before it, and the post its own revision.
pub async fn upgrade_revisions(
    write: &mut Write<'_>,
    ctx: &Context,
    (id, own): (u64, Option<&PostType>),
) -> Result<()> {
    let kind = match own {
        Some(own) => Kind::Registered(own.traits),
        None => Kind::Post,
    };
    if matches!(kind, Kind::Registered(traits) if !traits.revisions) {
        return Ok(());
    }
    let mut revisions = Vec::new();
    for revision in write.revision_ids(id).await? {
        revisions.push((revision, super::existing(write, revision).await?));
    }
    let old = |row: &PostFields| revision_version(&row.name) == 0;
    if !revisions.last().is_some_and(|(_, row)| old(row)) {
        return Ok(());
    }
    // A lock PHP left holds the upgrade back for an hour.
    let lock = format!("revision-upgrade-{id}");
    if let Some(held) = write.option_value(&lock).await? {
        let since = Value::String(held).to_int();
        if since == 0 || since > ctx.now - 3600 {
            return Ok(());
        }
        delete_option(write, &lock).await?;
    }
    let before = revisions.iter().skip(1).map(Some).chain([None]);
    for ((revision, row), before) in revisions.iter().zip(before) {
        if !old(row) {
            continue;
        }
        let mut row = row.clone();
        let name = String::from_utf8_lossy(&row.name).into_owned();
        let numbered = |c: char| c.is_ascii_digit() || c == '-';
        if let Some((rest, _)) = marked(&name, "")
            && rest.chars().all(numbered)
        {
            let kept = name.len() - rest.len();
            row.name.truncate(kept);
            row.name.extend_from_slice(b"-v1");
        }
        if let Some((_, before)) = before.filter(|(_, before)| old(before)) {
            row.author = before.author;
        }
        write.update_post(*revision, &row).await?;
    }
    if revisions.iter().all(|(_, row)| old(row)) {
        save_revision(write, ctx, kind, id).await?;
    }
    Ok(())
}

/// `wp_save_post_revision( $id )`: a revision of the post unless its last
/// one has the same title, content, excerpt and footnotes.
pub(super) async fn save_revision(
    write: &mut Write<'_>,
    ctx: &Context,
    kind: Kind,
    id: u64,
) -> Result<()> {
    let post = super::existing(write, id).await?;
    let unsupported = match kind {
        Kind::Revision | Kind::UserRequest | Kind::MenuItem => true,
        Kind::Registered(traits) => !traits.revisions,
        _ => false,
    };
    if unsupported || post.status == "auto-draft" {
        return Ok(());
    }
    let own = format!("wp_{}_revisions_to_keep", post.post_type);
    let object = fired::post_for(write, id, &["wp_revisions_to_keep", &own]).await?;
    let keep = revisions_to_keep(&post.post_type, true, |hook, kept| {
        match actions::fired(hook) {
            true => actions::apply_filters(write, hook, kept, vec![object.clone()]),
            false => kept,
        }
    });
    if keep == 0 {
        return Ok(());
    }
    let footnotes = get_metadata(write, Meta::Post, id, "footnotes").await?;
    let marker = format!("{id}-revision").into_bytes();
    for revision in write.revision_ids(id).await? {
        let latest = super::existing(write, revision).await?;
        if !latest.name.windows(marker.len()).any(|w| w == marker) {
            continue;
        }
        let fields = [
            (&post.title, &latest.title),
            (&post.content, &latest.content),
            (&post.excerpt, &latest.excerpt),
        ];
        let changed = fields.iter().any(|(now, then)| {
            hyscribe_render::formatting::normalize_whitespace(now)
                != hyscribe_render::formatting::normalize_whitespace(then)
        });
        if !changed && get_metadata(write, Meta::Post, revision, "footnotes").await? == footnotes {
            return Ok(());
        }
        break;
    }
    let args = PostArgs {
        title: post.title,
        content: post.content,
        excerpt: post.excerpt,
        parent: id,
        status: "inherit".into(),
        post_type: "revision".into(),
        name: Some(format!("{id}-revision-v1").into_bytes()),
        date: post.modified,
        date_gmt: post.modified_gmt,
        ..PostArgs::default()
    };
    let (revision, ..) = super::insert(write, ctx, args, None).await?;
    // wp_save_revisioned_meta_fields().
    copy_footnotes(write, ctx, footnotes, revision).await?;
    let Ok(keep) = usize::try_from(keep) else {
        return Ok(());
    };
    // The oldest go, but an autosave, which is counted.
    let revisions = write.revision_ids(id).await?;
    for &revision in revisions.iter().skip(keep).rev() {
        let old = super::existing(write, revision).await?;
        if !old.name.windows(8).any(|w| w == b"autosave") {
            super::trash::delete_one(write, ctx, (revision, Kind::Revision), &[]).await?;
        }
    }
    Ok(())
}

/// `_wp_copy_post_meta()` of a post's or a revision's `footnotes` to `post`,
/// with its `wp_slash()`: `add_metadata()` sanitizes them again, so
/// `_wp_filter_post_meta_footnotes()` filters each copy of a user without
/// `unfiltered_html`. An array is no JSON text, which PHP stops at.
pub(super) async fn copy_footnotes(
    write: &mut Write<'_>,
    ctx: &Context,
    footnotes: Vec<Value>,
    post: u64,
) -> Result<()> {
    for value in footnotes {
        let value = if ctx.unfiltered_html {
            Some(value)
        } else if value.as_array().is_some() {
            None
        } else {
            let filtered = wp_filter_post_meta_footnotes(&value.to_php_string(), &ctx.upload_host);
            filtered.map(Value::String)
        };
        let value = value.ok_or(Error::Unported("footnotes that are no text"))?;
        add_metadata(write, Meta::Post, post, "footnotes", &slash(value), false).await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests;
