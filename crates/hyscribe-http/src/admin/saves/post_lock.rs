// SPDX-License-Identifier: AGPL-3.0-or-later

//! `admin-ajax.php`'s `wp-remove-post-lock`: `wp_ajax_wp_remove_post_lock()`
//! past its checks, leaving on the post a lock that runs out in five seconds.

use hyscribe_admin::actions::Asked;
use hyscribe_db::{Meta, Write};
use hyscribe_model::hooks::apply_filters;
use hyscribe_phpser::{Value, absint};
use hyscribe_write::options::update_metadata;

use super::{Acting, Ajax, Saving};

/// How long a lock holds, in seconds, unless `wp_check_post_lock_window`
/// says otherwise.
const WINDOW: i64 = 150;

/// `wp_ajax_wp_remove_post_lock()`, past its checks: the lock sent split on
/// the colon into its time and holder; `0` when that holder is not the
/// current user. Else the post's lock drops to five seconds short of the
/// window's end, written only while the row still holds the lock sent,
/// and the answer is `1`.
pub(super) fn remove_post_lock<'a>(
    write: &'a mut Write<'_>,
    asked: &'a Asked<'a>,
    _site: &'a dyn Acting,
) -> Saving<'a, Ajax> {
    Box::pin(async move {
        let id = asked.post("post_ID").map_or(0, Value::to_int);
        let id = u64::try_from(id).unwrap_or_default();
        let sent = asked
            .post("active_post_lock")
            .map_or_else(Vec::new, Value::to_php_string);
        // `array_map( 'absint', explode( ':', $lock ) )`
        let parts: Vec<u64> = sent
            .split(|&b| b == b':')
            .map(|part| absint(&Value::String(part.to_vec())))
            .collect();
        if parts.get(1).copied().unwrap_or_default() != asked.user {
            return Ok(Ajax::Text("0".into()));
        }
        // `time() - $window + 5`: the lock runs out in five seconds, unless
        // the editor was only reloaded and takes it again.
        let window = apply_filters("wp_check_post_lock_window", WINDOW, &[]);
        let new = format!("{}:{}", asked.now - window + 5, asked.user);
        let previous: Vec<String> = parts.iter().map(u64::to_string).collect();
        let previous = Value::String(previous.join(":").into_bytes());
        update_metadata(
            write,
            Meta::Post,
            id,
            "_edit_lock",
            &Value::String(new.into_bytes()),
            &previous,
        )
        .await?;
        Ok(Ajax::Text("1".into()))
    })
}

#[cfg(test)]
mod tests;
