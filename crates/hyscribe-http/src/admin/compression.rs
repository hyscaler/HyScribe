// SPDX-License-Identifier: AGPL-3.0-or-later

//! `wp_ajax_wp_compression_test()`: the admin footer's test of whether a
//! browser takes compressed scripts, which keeps its result in the option
//! `can_compress_scripts` once, so the footer stops printing the test.

use std::time::{Duration, UNIX_EPOCH};

use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::Response;
use hyscribe_admin::actions::{ActionSite, Asked};
use hyscribe_phpser::Value;

use super::{Admin, ajax_save, ajax_text};

/// The test's text, `$test_str`.
const TEST: &str = r#""wpCompressionTest Lorem ipsum dolor sit amet consectetuer mollis sapien urna ut a. Eu nonummy condimentum fringilla tempor pretium platea vel nibh netus Maecenas. Hac molestie amet justo quis pellentesque est ultrices interdum nibh Morbi. Cras mattis pretium Phasellus ante ipsum ipsum ut sociis Suspendisse Lorem. Ante et non molestie. Porta urna Vestibulum egestas id congue nibh eu risus gravida sit. Ac augue auctor Ut et non a elit massa id sodales. Elit eu Nulla at nibh adipiscing mattis lacus mauris at tempus. Netus nibh quis suscipit nec feugiat eget sed lorem et urna. Pellentesque lacus at ut massa consectetuer ligula ut auctor semper Pellentesque. Ut metus massa nibh quam Curabitur molestie nec mauris congue. Volutpat molestie elit justo facilisis neque ac risus Ut nascetur tristique. Vitae sit lorem tellus et quis Phasellus lacus tincidunt nunc Fusce. Pharetra wisi Suspendisse mus sagittis libero lacinia Integer consequat ac Phasellus. Et urna ac cursus tortor aliquam Aliquam amet tellus volutpat Vestibulum. Justo interdum condimentum In augue congue tellus sollicitudin Quisque quis nibh.""#;

/// The type the test's answers are sent as.
pub(super) const JAVASCRIPT: &str = "application/javascript; charset=UTF-8";

/// The answer to `$_GET['test']`: the text, plain for `1` and for `2`
/// compressed as the browser accepts it; `no` and `yes` keep the result
/// once `check_ajax_referer( 'update_can_compress_scripts' )` passes;
/// anything else is `wp_die( 0 )`. HyScribe does not compress its answers
/// itself, so the first branch, for a server that does, is not taken.
pub(super) fn test(admin: &Admin, asked: &Asked, headers: &HeaderMap) -> Response {
    let Some(test) = asked.get("test") else {
        return ajax_text(StatusCode::OK, super::HTML, b"0".to_vec());
    };
    match test.as_bytes() {
        Some(b"1") => sent(admin.reads.now, TEST.as_bytes().to_vec(), None),
        Some(b"2") => match compressed(headers) {
            Some((encoding, body)) => sent(admin.reads.now, body, Some(encoding)),
            None => ajax_text(StatusCode::OK, JAVASCRIPT, b"-1".to_vec()),
        },
        Some(b"no" | b"yes") => {
            let nonce = asked
                .request("_ajax_nonce")
                .or_else(|| asked.request("_wpnonce"))
                .map(Value::to_php_string);
            let action = "update_can_compress_scripts";
            if nonce.is_some_and(|nonce| ActionSite::verify_nonce(admin, &nonce, action)) {
                ajax_save(admin, asked)
            } else {
                ajax_text(StatusCode::FORBIDDEN, JAVASCRIPT, b"-1".to_vec())
            }
        }
        _ => ajax_text(StatusCode::OK, JAVASCRIPT, b"0".to_vec()),
    }
}

/// The text compressed as `$_SERVER['HTTP_ACCEPT_ENCODING']` asks, at
/// level 1: deflate when named, else gzip; none for neither.
fn compressed(headers: &HeaderMap) -> Option<(&'static str, Vec<u8>)> {
    let accepted: Vec<&[u8]> = headers
        .get_all(header::ACCEPT_ENCODING)
        .iter()
        .map(HeaderValue::as_bytes)
        .collect();
    let accepted = accepted.join(&b", "[..]).to_ascii_lowercase();
    let names = |name: &[u8]| accepted.windows(name.len()).any(|at| at == name);
    if names(b"deflate") {
        let body = miniz_oxide::deflate::compress_to_vec(TEST.as_bytes(), 1);
        Some(("deflate", body))
    } else if names(b"gzip") {
        Some(("gzip", crate::page_cache::gzip(TEST.as_bytes(), 1)))
    } else {
        None
    }
}

/// The text sent with the test's headers, which keep no copy.
fn sent(now: i64, body: Vec<u8>, encoding: Option<&str>) -> Response {
    let now = UNIX_EPOCH + Duration::from_secs(now.unsigned_abs());
    let mut response = ajax_text(StatusCode::OK, JAVASCRIPT, body);
    let headers = response.headers_mut();
    let mut set = |name, value: &str| {
        if let Ok(value) = HeaderValue::from_str(value) {
            headers.insert(name, value);
        }
    };
    set(
        header::CACHE_CONTROL,
        "no-cache, must-revalidate, max-age=0",
    );
    set(header::LAST_MODIFIED, &httpdate::fmt_http_date(now));
    if let Some(encoding) = encoding {
        set(header::CONTENT_ENCODING, encoding);
    }
    response
}

#[cfg(test)]
mod tests;
