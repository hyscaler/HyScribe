// SPDX-License-Identifier: Apache-2.0 OR MIT

//! `admin-ajax.php`'s handlers (SDK 0.8): a callback on `wp_ajax_{$action}`
//! or `wp_ajax_nopriv_{$action}` answers with these, which end the request
//! as PHP's `die()` does once the callback returns; one that answers none
//! ends it with what it printed and `0`.

use alloc::format;

use crate::{SdkError, Value, context};

/// `wp_send_json( $response, $status_code )` of `json`, `$response` as
/// `wp_json_encode()` writes it.
pub fn wp_send_json(json: &str, status: Option<u16>) -> Result<(), SdkError> {
    let headers = [("Content-Type", "application/json; charset=UTF-8")];
    crate::rewrite::respond(status.unwrap_or(200), &headers, json.as_bytes())
}

/// `wp_send_json_success( $data, $status_code )`, `data` as JSON.
pub fn wp_send_json_success(data: Option<&str>, status: Option<u16>) -> Result<(), SdkError> {
    wp_send_json(&answered(true, data), status)
}

/// `wp_send_json_error( $data, $status_code )`, `data` as JSON.
pub fn wp_send_json_error(data: Option<&str>, status: Option<u16>) -> Result<(), SdkError> {
    wp_send_json(&answered(false, data), status)
}

fn answered(success: bool, data: Option<&str>) -> alloc::string::String {
    match data {
        Some(data) => format!("{{\"success\":{success},\"data\":{data}}}"),
        None => format!("{{\"success\":{success}}}"),
    }
}

/// HyScribe's `501` page "Not handled by HyScribe", for an Ajax action the
/// extension cannot serve; see [`crate::rewrite::not_handled`].
pub fn not_handled() -> Result<(), SdkError> {
    crate::rewrite::not_handled()
}

/// `wp_die( $message, '', $status )` in an Ajax request: the message alone.
pub fn wp_die(message: &str, status: u16) -> Result<(), SdkError> {
    let headers = [("Content-Type", "text/html; charset=UTF-8")];
    crate::rewrite::respond(status, &headers, message.as_bytes())
}

/// `check_ajax_referer( $action, $query_arg )`: 1 or 2 as
/// `wp_verify_nonce()` answers, from `$_REQUEST[ $query_arg ]`, else
/// `_ajax_nonce`, else `_wpnonce`; for a bad nonce none, the request
/// answered `-1` with 403 as PHP's `wp_die( -1, 403 )`.
pub fn check_ajax_referer(action: &str, query_arg: Option<&str>) -> Result<Option<u8>, SdkError> {
    let arg = query_arg.map_or(Value::Bool(false), Value::from);
    match context::get("check_ajax_referer", &[Value::from(action), arg])? {
        Value::Int(tick @ 1..=2) => Ok(u8::try_from(tick).ok()),
        _ => wp_die("-1", 403).map(|()| None),
    }
}
