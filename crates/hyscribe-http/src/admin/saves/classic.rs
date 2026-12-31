// SPDX-License-Identifier: AGPL-3.0-or-later

//! What `post.php` writes for the classic editor, beside `edit_post()`: its
//! custom fields, the preview, the lock taken over, the autosave of the
//! heartbeat and the links of its attachments.

use std::collections::HashMap;

use hyscribe_admin::actions::{Asked, ajax_response, wp_ajax};
use hyscribe_admin::classic::meta_row;
use hyscribe_admin::posts::Answer;
use hyscribe_auth::caps::is_protected_meta;
use hyscribe_db::{Meta, PostFields, Write};
use hyscribe_kses::{esc_url_raw, str_replace};
use hyscribe_phpser::{Key, Value, addslashes, lookup, php_trim, stripslashes, wp_slash};
use hyscribe_render::date::{Zone, format_unix};
use hyscribe_render::kses::{wp_filter_post_meta_footnotes, wp_kses_post};
use hyscribe_write::Error;
use hyscribe_write::caps::Caps;
use hyscribe_write::options::{
    self, add_metadata, delete_metadata_by_mid, unslash, update_metadata_by_mid,
};
use hyscribe_write::posts::{
    Context, PostArgs, Revisioned, wp_create_editor_autosave, wp_update_post,
};
use hyscribe_write::wp_timezone;

use super::posts::{
    Data, Edit, Saved, Typed, context, edit_post, existing, load_caps, locked, registered,
    sent_as_text, translate, update_post_meta,
};
use super::{Acting, Admin, Ajax, Saving, Stop, core_type, id_of, read, text};

/// The post formats' fields of old, addresses then texts, which no form of
/// core's sends and `edit_post()` still keeps.
const FORMAT_URLS: [&str; 3] = [
    "_format_url",
    "_format_link_url",
    "_format_quote_source_url",
];
const FORMAT_TEXTS: [&str; 6] = [
    "_format_quote",
    "_format_quote_source_name",
    "_format_image",
    "_format_gallery",
    "_format_audio_embed",
    "_format_video_embed",
];

/// `edit_post()`'s changes of the fields of [`FORMAT_URLS`] and
/// [`FORMAT_TEXTS`], as `ctx`'s user may write them.
pub(super) async fn change_format_fields(
    write: &mut Write<'_>,
    (ctx, id): (&Context, u64),
    data: &Data,
) -> Result<(), Error> {
    let raw = ctx.unfiltered_html;
    for name in FORMAT_URLS.iter().chain(&FORMAT_TEXTS) {
        let url = FORMAT_URLS.contains(name);
        let value = match data.get(name) {
            None => continue,
            Some(Value::Array(_)) if url || !raw => {
                return Err(Error::Unported("an array for a post format's field"));
            }
            Some(sent) if url => Value::String(esc_url_raw(&sent.to_php_string())),
            Some(sent) if raw => sent.clone(),
            Some(sent) => Value::String(wp_kses_post(&sent.to_php_string(), &ctx.upload_host)),
        };
        update_post_meta(write, id, name, wp_slash(value)).await?;
    }
    Ok(())
}

/// Whether the user has `cap` on the entry `key` of the post `id`'s meta,
/// which no one has on a protected one.
fn may(caps: &Caps, cap: &str, id: u64, key: &[u8]) -> bool {
    let args = [Value::Int(id.cast_signed()), Value::String(key.to_vec())];
    !is_protected_meta(key) && caps.can(cap, &args)
}

/// `sanitize_meta()` of the value `given` of the entry `key`, not slashed:
/// the footnotes of a user without `unfiltered_html` are filtered.
fn sanitized(
    (caps, site): (&Caps, &dyn Acting),
    key: &[u8],
    given: &Value,
) -> Result<Value, Error> {
    if key != b"footnotes" || caps.can("unfiltered_html", &[]) {
        return Ok(given.clone());
    }
    let host = hyscribe_render::link::host(site.admin_url("").as_bytes());
    let filtered = match given {
        Value::Array(_) => None,
        given => wp_filter_post_meta_footnotes(&given.to_php_string(), &host),
    };
    let filtered = filtered.map(Value::String);
    filtered.ok_or(Error::Unported("footnotes that are no text"))
}

/// The key of the post `id`'s entry `row`, if that is one the user has
/// `cap` on.
async fn entry(
    write: &mut Write<'_>,
    (caps, id): (&Caps, u64),
    (cap, row): (&str, &Key),
) -> Result<Option<u64>, Error> {
    let Key::Int(row) = row else {
        return Ok(None);
    };
    let row = u64::try_from(*row).unwrap_or_default();
    let found = write.meta_row(Meta::Post, row).await?;
    let own = found.is_some_and(|(post, key, _)| post == id && may(caps, cap, id, &key));
    Ok(own.then_some(row))
}

/// `edit_post()`'s changes and deletions of custom fields, `$_POST['meta']`
/// and `$_POST['deletemeta']`.
pub(super) async fn change_fields(
    write: &mut Write<'_>,
    (caps, id, site): (&Caps, u64, &dyn Acting),
    data: &Data,
) -> Result<(), Error> {
    if let Some(Value::Array(rows)) = data.get("meta") {
        for (row, sent) in rows {
            let key = sent.get_str("key").and_then(Value::as_bytes);
            let (Some(key), Some(value)) = (key, sent.get_str("value")) else {
                return Err(Error::Unported("a custom field that is not text"));
            };
            if let Some(row) = entry(write, (caps, id), ("edit_post_meta", row)).await?
                && may(caps, "edit_post_meta", id, key)
            {
                let value = sanitized((caps, site), key, value)?;
                update_metadata_by_mid(write, Meta::Post, row, &text(key), value).await?;
            }
        }
    }
    if let Some(Value::Array(rows)) = data.get("deletemeta") {
        for (row, _) in rows {
            if let Some(row) = entry(write, (caps, id), ("delete_post_meta", row)).await? {
                delete_metadata_by_mid(write, Meta::Post, row).await?;
            }
        }
    }
    Ok(())
}

/// `add_meta( $id )`: the ID of the custom field `$_POST` adds, if any.
pub(super) async fn add_field(
    write: &mut Write<'_>,
    (caps, id, site): (&Caps, u64, &dyn Acting),
    post: &[(Key, Value)],
) -> Result<Option<u64>, Error> {
    let field = |name| {
        let sent = lookup(post, name).map(Value::to_php_string);
        php_trim(&addslashes(&sent.unwrap_or_default())).to_vec()
    };
    let (selected, typed) = (field("metakeyselect"), field("metakeyinput"));
    let filled = |key: &[u8]| !Value::String(key.to_vec()).is_empty();
    let slashed = if filled(&typed) { typed } else { selected };
    let key = stripslashes(&slashed);
    if !filled(&key) || key == b"#NONE#" || !may(caps, "add_post_meta", id, &key) {
        return Ok(None);
    }
    let value = match lookup(post, "metavalue") {
        Some(sent @ Value::Array(_)) => wp_slash(sent.clone()),
        _ => Value::String(field("metavalue")),
    };
    let value = wp_slash(sanitized((caps, site), &key, &unslash(&value))?);
    let key = text(&slashed);
    Ok(add_metadata(write, Meta::Post, id, &key, &value, false).await?)
}

/// A custom field `wp_ajax_add_meta()` saved.
#[derive(Debug, PartialEq)]
pub(in crate::admin) struct Field {
    id: u64,
    post: u64,
    key: Vec<u8>,
    value: Vec<u8>,
    /// It was there before.
    changed: bool,
}

impl Field {
    /// The answer: the field's row, empty for a value the box does not list.
    pub(super) fn sent(&self, admin: &Admin) -> String {
        let row = meta_row(admin, (self.id, &self.key, &self.value)).unwrap_or_default();
        let row = format!("<response_data><![CDATA[{row}]]></response_data>");
        let post = self.post.to_string();
        let position = if self.changed { "0" } else { "1" };
        let object = ("meta", self.id, position);
        let mut response = ajax_response("add-meta", object, &row, &[("postid", post.as_bytes())]);
        if self.changed {
            let old = format!(" old_id='{}' position=", self.id);
            response = response.replacen(" position=", &old, 1);
        }
        wp_ajax(&[response])
    }
}

/// `wp_ajax_add_meta()`: a custom field added to a post, an auto-draft made
/// a draft first, or one changed.
pub(super) fn ajax_add_field<'a>(
    write: &'a mut Write<'_>,
    asked: &'a Asked<'a>,
    site: &'a dyn Acting,
) -> Saving<'a, Ajax> {
    Box::pin(async move {
        let said = |text: &str| Ajax::Text(text.into());
        let sent = ["metakeyselect", "metakeyinput"].map(|name| asked.post(name));
        if sent
            .iter()
            .any(|sent| matches!(sent, Some(Value::Array(_))))
        {
            return Err(Error::Unported("an array as a custom field's name").into());
        }
        let [selected, typed] = sent;
        if selected.is_none() && typed.is_none() {
            return Ok(changed_field(write, (asked, site)).await?);
        }
        let none = selected.and_then(Value::as_bytes) == Some(b"#NONE#");
        if none && typed.is_none_or(Value::is_empty) {
            return Ok(said("1"));
        }
        let id = id_of(asked.post("post_id"));
        let post = existing(write, id).await?;
        let caps = load_caps(write, (asked, site), Some(id)).await?;
        if post.status == "auto-draft" {
            editable(site, &post)?;
            let date = |format| format_unix(format, asked.now, Zone::Utc);
            let title = format!("Draft created on {} at {}", date("F j, Y"), date("g:i a"));
            let mut data = Data(Vec::new());
            data.set("post_status", Value::String(b"draft".to_vec()));
            data.set("post_title", Value::String(title.into_bytes()));
            data.close();
            let edit = Edit {
                data,
                autosave: false,
            };
            let edited = edit_post(write, (asked, site), (&post, id), edit).await;
            let died = |message: Option<_>| message.map(said).map(Stop::Died);
            let stop = edited.map_or_else(|err| Some(Stop::from(err)), died);
            stop.map_or(Ok(()), Err)?;
        }
        let Some(row) = add_field(write, (&caps, id, site), asked.post).await? else {
            return Ok(said("Please provide a custom field value."));
        };
        let (post, key, stored) = write.meta_row(Meta::Post, row).await?.unwrap_or_default();
        let value = options::stored(&stored.unwrap_or_default()).to_php_string();
        Ok(Ajax::Field(Field {
            id: row,
            post,
            key,
            value,
            changed: false,
        }))
    })
}

/// The custom field `$_POST['meta']` names, with the key and the value sent.
async fn changed_field(
    write: &mut Write<'_>,
    (asked, site): (&Asked<'_>, &dyn Acting),
) -> Result<Ajax, Error> {
    let said = |text: &str| Ajax::Text(text.into());
    let first = asked.post("meta").and_then(Value::as_array);
    let first = first.and_then(|rows| rows.first());
    let field = |name| first.and_then(|(_, sent)| sent.get_str(name));
    let key = field("key").and_then(Value::as_bytes);
    let (Some((Key::Int(row), _)), Some(key), Some(value)) = (first, key, field("value")) else {
        return Err(Error::Unported("a custom field that is not text"));
    };
    if php_trim(key).is_empty() {
        return Ok(said("Please provide a custom field name."));
    }
    let row = u64::try_from(*row).unwrap_or_default();
    let Some((post, old, stored)) = write.meta_row(Meta::Post, row).await? else {
        return Ok(said("0"));
    };
    let caps = load_caps(write, (asked, site), Some(post)).await?;
    if [old.as_slice(), key]
        .iter()
        .any(|key| !may(&caps, "edit_post_meta", post, key))
    {
        return Ok(said("-1"));
    }
    if old != key || stored.as_deref() != value.as_bytes() {
        let value = sanitized((&caps, site), key, value)?;
        update_metadata_by_mid(write, Meta::Post, row, &text(key), value).await?;
    }
    Ok(Ajax::Field(Field {
        id: row,
        post,
        key: key.to_vec(),
        value: value.to_php_string(),
        changed: true,
    }))
}

/// `wp_ajax_delete_meta()`: a custom field deleted, if it is still there.
pub(super) fn ajax_delete_field<'a>(
    write: &'a mut Write<'_>,
    asked: &'a Asked<'a>,
    site: &'a dyn Acting,
) -> Saving<'a, Ajax> {
    Box::pin(async move {
        let row = id_of(asked.post("id"));
        if let Some((post, key, _)) = write.meta_row(Meta::Post, row).await? {
            let caps = load_caps(write, (asked, site), Some(post)).await?;
            if !may(&caps, "delete_post_meta", post, &key) {
                return Ok(Ajax::Text("-1".into()));
            }
            delete_metadata_by_mid(write, Meta::Post, row).await?;
        }
        Ok(Ajax::Text("1".into()))
    })
}

/// Where `needle` first is in `text` from `at` on.
fn find(text: &[u8], needle: &[u8], at: usize) -> Option<usize> {
    let rest = text.get(at..)?;
    let found = rest.windows(needle.len()).position(|part| part == needle);
    found.map(|found| at + found)
}

/// The digits `text` starts with, as a number: 0 for none.
fn leading_id(text: &[u8]) -> u64 {
    let digits = text.iter().take_while(|b| b.is_ascii_digit()).count();
    let digits = text.get(..digits).unwrap_or_default();
    String::from_utf8_lossy(digits).parse().unwrap_or_default()
}

/// The `href` of a link's `attributes` with a plain attachment link, its
/// quote and the attachment's ID.
fn plain_href(attributes: &[u8]) -> Option<(&[u8], u8, u64)> {
    const QUERY: &[u8] = b"?attachment_id=";
    let mut at = 0;
    while let Some(start) = find(attributes, b"href=", at) {
        at = start + 5;
        let (&quote, value) = attributes.get(at..).and_then(<[u8]>::split_first)?;
        // An address without one is passed over before its end is looked for.
        if !b"\"'".contains(&quote) {
            continue;
        }
        let end = value.iter().position(|b| b"\"'".contains(b))?;
        let url = value.get(..end).unwrap_or_default();
        let id = url.windows(QUERY.len()).rposition(|part| part == QUERY);
        let id = id.map_or(0, |id| {
            leading_id(url.get(id + QUERY.len()..).unwrap_or_default())
        });
        if value.get(end) == Some(&quote) && id != 0 {
            let href = attributes.get(start..at + end + 2);
            return href.map(|href| (href, quote, id));
        }
    }
    None
}

/// The attachment a link's `rel` attribute names with `wp-att-<id>`.
fn rel_id(attributes: &[u8]) -> u64 {
    let mut at = 0;
    while let Some(start) = find(attributes, b"rel=", at) {
        at = start + 5;
        if !attributes
            .get(start + 4)
            .is_some_and(|b| b"\"'".contains(b))
        {
            continue;
        }
        let value = attributes.get(at..).unwrap_or_default();
        let end = value.iter().position(|b| b"\"'".contains(b));
        let value = value.get(..end.unwrap_or(value.len())).unwrap_or_default();
        let named = value.windows(7).rposition(|part| part == b"wp-att-");
        if let Some(named) = named {
            return leading_id(value.get(named + 7..).unwrap_or_default());
        }
    }
    0
}

/// `_fix_attachment_links()` of the content: `content` with the permalink,
/// as `link` answers it, in each link to an attachment of the site at `home`
/// by its ID; none where there is no such link.
pub fn attachment_links(
    content: &[u8],
    home: &str,
    link: &dyn Fn(u64) -> Vec<u8>,
) -> Option<Vec<u8>> {
    let home = home
        .find("://")
        .and_then(|at| home.get(at..))
        .unwrap_or(home);
    let mut addresses = HashMap::new();
    let mut fixed = HashMap::new();
    let mut anchors = Vec::new();
    let mut at = 0;
    while let Some(start) = find(content, b"<a ", at) {
        at = start + 3;
        let Some(open) = find(content, b">", at) else {
            break;
        };
        let Some(end) = find(content, b"</a>", open + 2) else {
            break;
        };
        let attributes = content.get(at..open).unwrap_or_default();
        let anchor = content.get(start..end + 4).unwrap_or_default();
        at = end + 4;
        anchors.push((start, at));
        if fixed.contains_key(anchor) {
            continue;
        }
        let Some((href, quote, id)) = plain_href(attributes) else {
            continue;
        };
        if rel_id(attributes) != id || find(href, home.as_bytes(), 0).is_none() {
            continue;
        }
        let address = addresses.entry(id).or_insert_with(|| link(id));
        let new = [b"href=", &[quote][..], address, &[quote]].concat();
        fixed.insert(anchor, str_replace(anchor, href, &new));
    }
    if fixed.is_empty() {
        return None;
    }
    // One pass over the content, whose links may be as many as it holds.
    let mut changed = Vec::with_capacity(content.len());
    let mut done = 0;
    for (start, end) in anchors {
        let anchor = content.get(start..end).unwrap_or_default();
        // A link left open ends with the whole link inside it.
        let inner = anchor.windows(3).rposition(|part| part == b"<a ");
        let mut starts = [start, start + inner.unwrap_or_default()].into_iter();
        let found = starts.find_map(|from| {
            let new = content.get(from..end).and_then(|link| fixed.get(link));
            new.map(|new| (from, new))
        });
        if let Some((from, new)) = found {
            changed.extend_from_slice(content.get(done..from).unwrap_or_default());
            changed.extend_from_slice(new);
            done = end;
        }
    }
    changed.extend_from_slice(content.get(done..).unwrap_or_default());
    Some(changed)
}

/// Whether the user is the author of the draft `post` and no one else holds
/// it, so that a preview or an autosave writes the post itself.
async fn own_draft(
    write: &mut Write<'_>,
    asked: &Asked<'_>,
    (post, id): (&PostFields, u64),
) -> Result<bool, Error> {
    let draft = ["draft", "auto-draft"].contains(&post.status.as_str());
    Ok(draft
        && post.author == asked.user
        && locked(write, id, asked.user, asked.now).await?.is_none())
}

/// `wp_create_post_autosave( $data )` of the classic editor: the autosave
/// written, none where it was no different from the post, or the message of
/// what `_wp_translate_postdata()` refused.
async fn autosaved(
    write: &mut Write<'_>,
    (asked, site): (&Asked<'_>, &dyn Acting),
    (caps, post, id): (&Caps, &PostFields, u64),
    data: Data,
) -> Result<Result<Option<u64>, &'static str>, Error> {
    let kind = registered(site, &post.post_type)?;
    let saved = Saved {
        caps,
        post,
        id,
        kind: kind.as_ref(),
        zone: wp_timezone(write).await?,
        now: asked.now,
    };
    let data = match translate(&saved, data, asked.user)? {
        Ok(data) => data,
        Err(message) => return Ok(Err(message)),
    };
    let fields = Revisioned {
        title: data.text("post_title"),
        content: data.text("post_content"),
        excerpt: data.text("post_excerpt"),
    };
    let ctx = context(asked, site, (caps, &post.post_type));
    wp_create_editor_autosave(write, &ctx, id, &fields)
        .await
        .map(Ok)
}

/// `post.php?action=preview`: `post_preview()`, the user's own draft saved
/// or an autosave made of any other post, then its preview.
pub(super) fn preview<'a>(
    write: &'a mut Write<'_>,
    asked: &'a Asked<'a>,
    site: &'a dyn Acting,
) -> Saving<'a> {
    Box::pin(async move {
        let mut data = Data(asked.post.to_vec());
        let id = id_of(data.get("post_ID"));
        let post = existing(write, id).await?;
        editable(site, &post)?;
        sent_as_text(&data)?;
        let caps = load_caps(write, (asked, site), Some(id)).await?;
        let refused = "Sorry, you are not allowed to edit this post.";
        if !caps.can("edit_post", &[Value::Int(id.cast_signed())]) {
            return Err(Stop::Died(Answer::Died(refused)));
        }
        let mut args = Vec::new();
        if own_draft(write, asked, (&post, id)).await? {
            data.close();
            let edit = Edit {
                data,
                autosave: false,
            };
            if let Some(message) = edit_post(write, (asked, site), (&post, id), edit).await? {
                return Err(Stop::Died(Answer::Died(message)));
            }
        } else {
            let saved = autosaved(write, (asked, site), (&caps, &post, id), data.clone());
            match saved.await? {
                Err(message) => return Err(Stop::Died(Answer::Died(message))),
                Ok(None) => {}
                Ok(Some(_)) => {
                    let nonce = read(|| site.create_nonce(&format!("post_preview_{id}")));
                    args.push(("preview_id", id.to_string()));
                    args.push(("preview_nonce", nonce));
                    if let Some(format) = data.get("post_format") {
                        let format = match format.is_empty() {
                            true => "standard".to_string(),
                            false => hyscribe_kses::sanitize_key(&format.to_php_string()),
                        };
                        args.push(("post_format", format));
                    }
                    if let Some(image) = data.get("_thumbnail_id").map(Value::to_int) {
                        let image = if image <= 0 { -1 } else { image };
                        args.push(("_thumbnail_id", image.to_string()));
                    }
                }
            }
        }
        let to = read(|| site.preview_url(id, &args));
        // A type visitors do not view has no preview, and PHP sends an empty page.
        Ok(to.map_or(Answer::Page(String::new()), Answer::Redirect))
    })
}

/// Refuses as not ported a post of a type but posts, pages and those the
/// extensions registered with a screen of their own.
pub(super) fn editable(site: &dyn Acting, post: &PostFields) -> Result<(), Error> {
    if core_type(&post.post_type) {
        return Ok(());
    }
    let own = read(|| site.registered_types());
    let shown =
        |kind: &hyscribe_admin::own_types::OwnType| kind.show_ui && kind.name == post.post_type;
    match own.iter().any(shown) {
        true => Ok(()),
        false => Err(Error::Unported("editing a post of another type")),
    }
}

/// `post.php?action=edit&get-post-lock=1`: the lock taken over, then the
/// editor.
pub(super) fn take_lock<'a>(
    write: &'a mut Write<'_>,
    asked: &'a Asked<'a>,
    site: &'a dyn Acting,
) -> Saving<'a> {
    Box::pin(async move {
        let id = id_of(asked.get("post"));
        existing(write, id).await?;
        let lock = format!("{}:{}", asked.now, asked.user);
        update_post_meta(write, id, "_edit_lock", Value::String(lock.into_bytes())).await?;
        let edit = site.admin_url(&format!("post.php?post={id}&action=edit"));
        Ok(Answer::Redirect(edit))
    })
}

/// `heartbeat_autosave()` of `$data['wp_autosave']`: whether it was saved,
/// and the message for the editor, or the message it dies with.
pub(super) async fn heartbeat_autosave(
    write: &mut Write<'_>,
    (asked, site): (&Asked<'_>, &dyn Acting),
    sent: &Value,
) -> Result<Result<(bool, String), &'static str>, Error> {
    let Value::Array(entries) = sent else {
        return Err(Error::Unported("an autosave that is not an array"));
    };
    let mut data = Data(entries.clone());
    let id = id_of(data.get("post_id"));
    data.set("post_ID", Value::Int(id.cast_signed()));
    let nonce = data.text("_wpnonce").unwrap_or_default();
    if !read(|| site.verify_nonce(&nonce, &format!("update-post_{id}"))) {
        return Ok(Ok((false, "Error while saving.".into())));
    }
    let post = existing(write, id).await?;
    let caps = load_caps(write, (asked, site), Some(id)).await?;
    if !caps.can("edit_post", &[Value::Int(id.cast_signed())]) {
        let refused = "Sorry, you are not allowed to edit this item.";
        return Ok(Ok((false, refused.into())));
    }
    editable(site, &post)?;
    sent_as_text(&data)?;
    if post.status == "auto-draft" {
        data.set("post_status", Value::String(b"draft".to_vec()));
    }
    let page = data.get("post_type").and_then(Value::as_bytes) == Some(b"page");
    let listed = data.get("catslist").filter(|ids| !page && !ids.is_empty());
    if let Some(Value::String(listed)) = listed {
        let ids = listed.split(|&b| b == b',');
        let ids = (0_i64..)
            .zip(ids)
            .map(|(at, id)| (Key::Int(at), Value::String(id.to_vec())));
        let ids = Value::Array(ids.collect());
        data.set("post_category", ids);
    }
    if own_draft(write, asked, (&post, id)).await? {
        data.close();
        let edit = Edit {
            data,
            autosave: true,
        };
        if let Some(message) = edit_post(write, (asked, site), (&post, id), edit).await? {
            return Ok(Err(message));
        }
    } else {
        match autosaved(write, (asked, site), (&caps, &post, id), data).await? {
            Err(message) => return Ok(Ok((false, message.into()))),
            Ok(None) => return Ok(Ok((false, "Error while saving.".into()))),
            Ok(Some(_)) => {}
        }
    }
    let zone = wp_timezone(write).await?;
    let time = hyscribe_render::date::format_unix("g:i:s a", asked.now, zone);
    Ok(Ok((true, format!("Draft saved at {time}."))))
}

/// The change of [`attachment_links`] on the post `id` of the type `kind`,
/// once it is saved: under pretty permalinks, where the post is
/// published, scheduled or private.
pub(super) async fn fix_attachment_links(
    write: &mut Write<'_>,
    (asked, site): (&Asked<'_>, &dyn Acting),
    (ctx, kind): (&hyscribe_write::posts::Context, Typed<'_>),
    id: u64,
) -> Result<(), Error> {
    let post = existing(write, id).await?;
    let structure = write.option_value("permalink_structure").await?;
    let pretty = structure.is_some_and(|value| !Value::String(value).is_empty());
    if !pretty || !["publish", "future", "private"].contains(&post.status.as_str()) {
        return Ok(());
    }
    let link = |id| read(|| site.attachment_page(id));
    if let Some(content) = attachment_links(&post.content, asked.home, &link) {
        let change = |args: &mut PostArgs| args.content.clone_from(&content);
        if let Typed::Core("attachment") = kind {
            wp_update_post(write, ctx, id, &change).await?;
        } else {
            let prepared = kind.updated(write, (ctx, id), &change).await?;
            hyscribe_write::posts::wp_insert_registered_post(write, ctx, prepared, &[]).await?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
