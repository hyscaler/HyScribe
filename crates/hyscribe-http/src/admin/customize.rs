// SPDX-License-Identifier: AGPL-3.0-or-later

//! The Customizer's screen (`customize.php`, ADR 0037): who is let in and
//! which arguments end the request before the page is built.

use axum::http::StatusCode;
use axum::response::Response;
use hyscribe_admin::menu::MenuUser;
use hyscribe_phpser::{Value, parse_str};

use super::{Admin, denied, died, not_ported};

/// `wp_die()`'s message for a user without `customize`.
const REFUSED: &str = "<h1>You need a higher level of permission.</h1><p>Sorry, you are not allowed to customize this site.</p>";

/// The screen's answer: a refusal for a user who cannot customize, then for
/// a `changeset_uuid` that is none, else the page, which is not built yet.
pub(super) fn customize(admin: &Admin, query: &str) -> Response {
    if !admin.can("customize") {
        return denied(admin, REFUSED);
    }
    if let Some(uuid) = parse_str(query.as_bytes()).get_str("changeset_uuid") {
        let key = match uuid {
            Value::String(bytes) => hyscribe_kses::sanitize_key(bytes),
            _ => String::new(),
        };
        if !is_uuid(&key) {
            return died(
                admin,
                StatusCode::INTERNAL_SERVER_ERROR,
                "Invalid changeset UUID",
            );
        }
    }
    not_ported()
}

/// `wp_is_uuid( $uuid )`: 8, 4, 4, 4 and 12 hexadecimal digits joined by `-`.
fn is_uuid(text: &str) -> bool {
    let groups: Vec<&str> = text.split('-').collect();
    groups.len() == 5
        && groups
            .iter()
            .zip([8, 4, 4, 4, 12])
            .all(|(group, len)| group.len() == len && group.bytes().all(|b| b.is_ascii_hexdigit()))
}
