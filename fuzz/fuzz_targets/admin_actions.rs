// SPDX-License-Identifier: AGPL-3.0-or-later

//! The admin's action checks read hostile queries, form bodies and
//! referers, as `parse_str()` gives them, without panicking.

#![no_main]

use hyscribe_admin::actions::{ActionSite, Asked, action, admin, admin_ajax};
use hyscribe_auth::caps::{CapPost, CapabilityData};
use hyscribe_phpser::{Key, Value, parse_str};
use libfuzzer_sys::fuzz_target;

/// A site whose user may do anything, and whose nonces starting with `1`
/// verify.
struct Open;

impl CapabilityData for Open {
    fn option(&self, _: &str) -> Option<Vec<u8>> {
        None
    }
    fn user_meta(&self, _: u64, _: &str) -> Option<Vec<u8>> {
        None
    }
    fn user_exists(&self, _: u64) -> bool {
        true
    }
    fn post(&self, id: u64) -> Option<CapPost> {
        Some(CapPost {
            id,
            author: 1,
            status: "trash".into(),
            post_type: if id % 4 == 2 { "ext_item" } else { "post" }.into(),
            parent: 0,
        })
    }
    fn post_meta(&self, _: u64, _: &str) -> Option<Vec<u8>> {
        None
    }
    fn comment_post(&self, _: u64) -> Option<u64> {
        Some(1)
    }
    fn term_taxonomy(&self, _: u64) -> Option<String> {
        Some("post_tag".into())
    }
    fn constant(&self, _: &str) -> bool {
        false
    }
}

impl ActionSite for Open {
    fn current_user_can(&self, _: &str, _: &[Value]) -> bool {
        true
    }
    fn verify_nonce(&self, nonce: &[u8], _: &str) -> bool {
        nonce.first() == Some(&b'1')
    }
    fn validate_redirect(&self, location: &[u8]) -> Vec<u8> {
        location.to_vec()
    }
    fn comment_approved(&self, _: u64) -> Option<Vec<u8>> {
        Some(b"1".to_vec())
    }
    fn user_roles(&self) -> Option<Vec<u8>> {
        None
    }
    fn lock_holder(&self, post: u64) -> Option<String> {
        (post % 2 == 1).then(|| "<b>editor</b>".into())
    }
    fn user_option(&self, _: &str) -> Option<Vec<u8>> {
        None
    }
    fn classic_widgets_screen(&self) -> bool {
        true
    }
    fn stylesheet(&self) -> String {
        "twentytwentyfive".into()
    }
    fn changeset(&self, uuid: &str) -> Option<(u64, String)> {
        // One changeset in each status the actions tell apart.
        let status = ["draft", "publish", "trash"];
        let at = uuid.bytes().next().map_or(0, usize::from) % status.len();
        uuid.contains('-').then(|| (811 + at as u64, status[at].into()))
    }
    fn adopted_changeset(&self) -> Option<String> {
        // The changeset the Customizer adopts where none is named.
        Some("0-0".into())
    }
    fn registered_settings(&self) -> Vec<(String, String)> {
        vec![("hello_settings".into(), "hello_greeting".into())]
    }
    fn registered_types(&self) -> Vec<hyscribe_admin::own_types::OwnType> {
        // One type of an extension, of the classic editor.
        let args = Value::Array(vec![(Key::String(b"public".to_vec()), Value::Bool(true))]);
        vec![hyscribe_admin::own_types::OwnType::registered("ext_item", &args, Vec::new())]
    }
    fn autosave(&self, id: u64) -> bool {
        id % 3 == 1
    }
}

const SCREENS: [&str; 12] = [
    "edit",
    "post",
    "edit-tags",
    "edit-comments",
    "users",
    "user-new",
    "profile",
    "user-edit",
    "options",
    "options-permalink",
    "themes",
    "widgets",
];

fuzz_target!(|data: &[u8]| {
    let mut parts = data.split(|&b| b == 0);
    let mut next = || parts.next().unwrap_or_default();
    let (screen, query, body, referer) = (next(), next(), next(), next());
    let fields = |text: &[u8]| match parse_str(text) {
        Value::Array(fields) => fields,
        _ => Vec::new(),
    };
    let (get, post) = (fields(query), fields(body));
    let asked = Asked {
        get: &get,
        post: &post,
        referer: Some(referer),
        uri: query,
        home: "http://example.test",
        user: 1,
        now: 1_700_000_000,
        ip: b"127.0.0.1",
        agent: b"",
        form: None,
    };
    let screen = SCREENS[usize::from(screen.first().copied().unwrap_or(0)) % SCREENS.len()];
    let _ = admin(&Open, screen, &asked, !body.is_empty());
    let _ = action(screen, &asked);
    let _ = admin_ajax(Some(&Open), &asked);
    let _ = admin_ajax(None, &asked);
});
