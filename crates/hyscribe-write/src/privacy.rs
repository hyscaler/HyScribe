// SPDX-License-Identifier: AGPL-3.0-or-later

//! Personal data requests (`wp-includes/user.php` and
//! `wp-admin/includes/privacy-tools.php`): a request's confirmation, which
//! `wp-login.php?action=confirmaction` fires, and what an export and an
//! erasure write.

use std::net::Ipv6Addr;

use hyscribe_db::{Meta, Write};
use hyscribe_model::hooks::do_action;
use hyscribe_model::{PostQuery, StatusFilter};
use hyscribe_phpser::{Key, Value, array_merge, wp_basename};
use hyscribe_render::formatting::{is_email, sanitize_email};

use crate::Error;
use crate::options::{delete_metadata, get_metadata, update_metadata};
use crate::posts::{Context, wp_update_post};

/// `wp_create_user_request()` for the two Tools forms. A confirmed
/// request is still incomplete, but an expired one only blocks the form
/// until the list's cleanup changes its status.
pub async fn create_user_request(
    write: &mut Write<'_>,
    ctx: &Context,
    email: &[u8],
    action: &[u8],
    pending: bool,
) -> Result<u64, Error> {
    let email = sanitize_email(email);
    let action = hyscribe_kses::sanitize_key(action);
    if !is_email(&email) {
        return Err(Error::Refused("Invalid email address."));
    }
    if !matches!(
        action.as_str(),
        "export_personal_data" | "remove_personal_data"
    ) {
        return Err(Error::Refused("Invalid action name."));
    }
    let author = write.user_id_by_email(&email).await?.unwrap_or_default();
    let query = PostQuery {
        post_types: vec!["user_request".into()],
        names: vec![action.clone()],
        title: Some(String::from_utf8_lossy(&email).into_owned()),
        statuses: ["request-pending", "request-confirmed"]
            .into_iter()
            .map(|status| StatusFilter {
                status: status.into(),
                author: None,
                post_type: None,
            })
            .collect(),
        ..PostQuery::default()
    };
    if write.count_query_posts(&query).await? != 0 {
        return Err(Error::Refused(
            "An incomplete personal data request for this email address already exists.",
        ));
    }
    let args = crate::posts::PostArgs {
        author: Some(author),
        name: Some(action.into_bytes()),
        title: email,
        content: b"[]".to_vec(),
        status: if pending {
            "request-pending"
        } else {
            "request-confirmed"
        }
        .into(),
        post_type: "user_request".into(),
        ..crate::posts::PostArgs::default()
    };
    crate::posts::wp_insert_post(write, ctx, args).await
}

/// `wp_generate_user_request_key()`. Only the mail takes the clear key.
pub async fn generate_user_request_key(
    write: &mut Write<'_>,
    ctx: &Context,
    id: u64,
) -> Result<String, Error> {
    request_key(write, ctx, id, || {
        hyscribe_auth::generate_password(20, false)
    })
    .await
}

/// [`generate_user_request_key`] with the key drawn by `fresh`.
async fn request_key(
    write: &mut Write<'_>,
    ctx: &Context,
    id: u64,
    fresh: fn() -> std::io::Result<String>,
) -> Result<String, Error> {
    let key = fresh().map_err(Error::Random)?;
    let pending = |args: &mut crate::posts::PostArgs| {
        args.status = "request-pending".into();
        args.password = hyscribe_auth::wp_fast_hash(key.as_bytes()).into_bytes();
    };
    wp_update_post(write, ctx, id, &pending).await?;
    Ok(key)
}

/// A confirmed request the site's admin is to be told of.
#[derive(Debug, PartialEq, Eq)]
pub struct Confirmed {
    /// The request's `email` (its `post_title`).
    pub email: Vec<u8>,
    /// The request's `action_name` (its `post_name`).
    pub action_name: Vec<u8>,
}

/// `do_action( 'user_request_action_confirmed', $request_id )` for the
/// `(int)` of the link's `request_id`: `_wp_privacy_account_request_confirmed()`
/// marks a pending or failed request confirmed, at `ctx.now`; then
/// `_wp_privacy_send_request_confirmation_notification()` finds the
/// request to tell the admin of, when it is confirmed and they have not been
/// told (see [`admin_notified`], which the caller runs once the mail is sent).
/// A negative ID finds its request through `absint()`, but `wp_update_post()`
/// finds no post for it: the meta is written, the status is not changed.
pub async fn user_request_action_confirmed(
    write: &mut Write<'_>,
    ctx: &Context,
    request_id: i64,
) -> Result<Option<Confirmed>, Error> {
    do_action("user_request_action_confirmed", &[&request_id]);
    let id = request_id.unsigned_abs();
    let Some(request) = write.post(id).await? else {
        return Ok(None);
    };
    if request.post_type != "user_request" {
        return Ok(None);
    }
    let mut status = request.status;
    if status == "request-pending" || status == "request-failed" {
        let at = Value::Int(ctx.now);
        let none = Value::Null;
        let key = "_wp_user_request_confirmed_timestamp";
        update_metadata(write, Meta::Post, id, key, &at, &none).await?;
        if request_id.is_positive() {
            let confirm =
                |args: &mut crate::posts::PostArgs| args.status = "request-confirmed".into();
            wp_update_post(write, ctx, id, &confirm).await?;
            status = "request-confirmed".into();
        }
    }
    if status != "request-confirmed" {
        return Ok(None);
    }
    let notified = get_metadata(write, Meta::Post, id, "_wp_admin_notified").await?;
    if notified.first().is_some_and(|value| !value.is_empty()) {
        return Ok(None);
    }
    Ok(Some(Confirmed {
        email: request.title,
        action_name: request.name,
    }))
}

/// `update_post_meta( $request_id, '_wp_admin_notified', true )`, once the
/// admin's mail is sent.
pub async fn admin_notified(write: &mut Write<'_>, id: u64) -> Result<(), Error> {
    let (yes, none) = (Value::Bool(true), Value::Null);
    update_metadata(write, Meta::Post, id, "_wp_admin_notified", &yes, &none).await?;
    Ok(())
}

/// The first `key` meta of the request `id`, null for none.
async fn meta(write: &mut Write<'_>, id: u64, key: &str) -> Result<Value, Error> {
    let values = get_metadata(write, Meta::Post, id, key).await?;
    Ok(values.into_iter().next().unwrap_or_default())
}

/// `update_post_meta( $request_id, $key, $value )`.
async fn set(write: &mut Write<'_>, id: u64, key: &str, value: &Value) -> Result<(), Error> {
    update_metadata(write, Meta::Post, id, key, value, &Value::Null).await?;
    Ok(())
}

/// `delete_post_meta( $request_id, $key )`.
async fn unset(write: &mut Write<'_>, id: u64, key: &str) -> Result<(), Error> {
    delete_metadata(write, Meta::Post, id, key, &Value::Null, false).await?;
    Ok(())
}

/// `wp_privacy_process_personal_data_export_page()`'s `_export_data_raw`
/// of the request `id`: `data` put after what the pages before gave, or
/// alone on the `first` page. Kept for the next page, or on the `last` one
/// deleted and given back.
pub async fn add_export_page(
    write: &mut Write<'_>,
    id: u64,
    (first, last): (bool, bool),
    data: Vec<(Key, Value)>,
) -> Result<Option<Value>, Error> {
    const RAW: &str = "_export_data_raw";
    let held = match first {
        true => Value::Null,
        false => meta(write, id, RAW).await?,
    };
    let held = held.as_array().unwrap_or_default().to_vec();
    let data = Value::Array(array_merge(held, data));
    if !last {
        set(write, id, RAW, &data).await?;
        return Ok(None);
    }
    unset(write, id, RAW).await?;
    Ok(Some(data))
}

/// Whether `name` is an export file's as WordPress names it, ending in the
/// 32 random characters that keep it from being guessed. A stored name
/// that is not is never written to: the file would be found by its name.
fn export_name(name: &[u8]) -> bool {
    let middle = name
        .strip_prefix(b"wp-personal-data-file-")
        .and_then(|rest| rest.strip_suffix(b".zip"));
    middle.is_some_and(|middle| {
        let key = middle.last_chunk::<32>();
        key.is_some_and(|key| key.iter().all(u8::is_ascii_alphanumeric))
            && middle
                .iter()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
    })
}

/// The name of the export file of the request `id`, kept in its meta: the
/// one an earlier export had, as links to it were sent, one of the path
/// WordPress kept before 5.5, or `fresh`.
pub async fn export_file_name(
    write: &mut Write<'_>,
    id: u64,
    fresh: fn() -> std::io::Result<String>,
) -> Result<String, Error> {
    let stored = meta(write, id, "_export_file_name").await?.to_php_string();
    if export_name(&stored) {
        return Ok(String::from_utf8_lossy(&stored).into_owned());
    }
    let path = meta(write, id, "_export_file_path").await?.to_php_string();
    let earlier = wp_basename(&path);
    let name = match export_name(&earlier) {
        true => String::from_utf8_lossy(&earlier).into_owned(),
        false => fresh().map_err(Error::Random)?,
    };
    let value = Value::String(name.clone().into_bytes());
    set(write, id, "_export_file_name", &value).await?;
    if !path.is_empty() {
        unset(write, id, "_export_file_url").await?;
        unset(write, id, "_export_file_path").await?;
    }
    Ok(name)
}

/// `_wp_privacy_completed_request()` of the request `id`, at `ctx.now`.
pub async fn completed_request(write: &mut Write<'_>, ctx: &Context, id: u64) -> Result<(), Error> {
    let at = Value::Int(ctx.now);
    set(write, id, "_wp_user_request_completed_timestamp", &at).await?;
    let complete = |args: &mut crate::posts::PostArgs| args.status = "request-completed".into();
    wp_update_post(write, ctx, id, &complete).await?;
    Ok(())
}

/// Whether the person of the erased request `id` was already told, as
/// `_wp_privacy_send_erasure_fulfillment_notification()` asks.
pub async fn was_user_notified(write: &mut Write<'_>, id: u64) -> Result<bool, Error> {
    Ok(!meta(write, id, "_wp_user_notified").await?.is_empty())
}

/// `update_post_meta( $request_id, '_wp_user_notified', true )`, once the
/// person's mail is sent.
pub async fn user_notified(write: &mut Write<'_>, id: u64) -> Result<(), Error> {
    set(write, id, "_wp_user_notified", &Value::Bool(true)).await
}

/// `wp_comments_personal_data_eraser()`'s writes: who wrote each of
/// `comments`, an ID and its IP address, taken out of it. How many were
/// changed.
pub async fn erase_comments(
    write: &mut Write<'_>,
    comments: &[(u64, Vec<u8>)],
) -> Result<u64, Error> {
    let mut changed = 0;
    for (id, ip) in comments {
        let ip = wp_privacy_anonymize_ip(ip);
        changed += write.anonymize_comment(*id, "Anonymous", &ip).await?;
    }
    Ok(changed)
}

/// `wp_privacy_anonymize_ip()`: the network of the address, the last
/// number of an IPv4 address and the last half of an IPv6 one zero. Where
/// PHP stops with an error, for an IPv6 address `inet_pton()` does not
/// read, no address.
pub fn wp_privacy_anonymize_ip(ip: &[u8]) -> Vec<u8> {
    const NONE: &[u8] = b"0.0.0.0";
    const NONE_V6: &[u8] = b"::";
    let count = |wanted: u8| ip.iter().filter(|b| **b == wanted).count();
    let (v6, v4) = (count(b':') > 1, count(b'.') == 3);
    if v4 {
        let (prefix, ip): (&[u8], _) = match v6 {
            true => (b"::ffff:", without_v6(ip)),
            false => (b"", ip.to_vec()),
        };
        let last = ip.iter().rposition(|b| *b == b'.').unwrap_or_default();
        let network = ip.get(..last).unwrap_or_default();
        return [prefix, network, b".0"].concat();
    }
    if !v6 {
        return NONE.to_vec();
    }
    let find = |wanted: u8| ip.iter().position(|b| *b == wanted);
    let address = match (find(b'['), find(b']')) {
        (Some(left), Some(right)) => ip.get(left + 1..right),
        (None, None) => Some(ip),
        _ => None,
    };
    // PHP cuts the scope where it was before the brackets went.
    let scope = find(b'%').unwrap_or(ip.len());
    let address = address.map(|address| address.get(..scope).unwrap_or(address));
    let address = address.and_then(|address| std::str::from_utf8(address).ok());
    let parsed = address.and_then(|address| address.parse::<Ipv6Addr>().ok());
    parsed.map_or(NONE_V6.to_vec(), |address| {
        let network = address.to_bits() >> 64 << 64;
        Ipv6Addr::from_bits(network).to_string().into_bytes()
    })
}

/// `preg_replace( '/^\[?[0-9a-f:]*:/i', '', $ip )`, and no `]`.
fn without_v6(ip: &[u8]) -> Vec<u8> {
    let inner = ip.strip_prefix(b"[").unwrap_or(ip);
    let part = |b: &u8| b.is_ascii_hexdigit() || *b == b':';
    let run = inner.iter().take_while(|b| part(b)).count();
    let run = inner.get(..run).unwrap_or_default();
    let after = run.iter().rposition(|b| *b == b':').map_or(0, |at| at + 1);
    let rest = match after {
        0 => ip,
        after => inner.get(after..).unwrap_or_default(),
    };
    rest.iter().copied().filter(|b| *b != b']').collect()
}

#[cfg(test)]
mod tests;
