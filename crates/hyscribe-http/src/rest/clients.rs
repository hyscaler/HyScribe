// SPDX-License-Identifier: AGPL-3.0-or-later

//! The API clients of WooCommerce's REST API (`WC_REST_Authentication`)
//! for an extension granted `[rest] api_keys` and the keys table: a request
//! with no logged in user to one of WooCommerce's namespaces gives a key,
//! which the host checks against the table, writing the key's nonces and
//! last access as PHP does. No extension says who the user is.

use hyscribe_auth::api_keys::{self, Asked, Row, Verdict};
use hyscribe_db::{ApiKey, Write};
use hyscribe_render::date::format_unix;
use hyscribe_rest::Client;
use tokio::runtime::Handle;

use crate::Site;

/// What a request gives of itself to the keys' checks.
pub(super) struct Given<'a, 'b> {
    pub(super) request: &'a hyscribe_rest::Request<'b>,
    /// The path of the request's URI, as sent.
    pub(super) path: &'a [u8],
    /// The `Authorization` header.
    pub(super) authorization: Option<&'a [u8]>,
}

/// The client of a request to one of WooCommerce's namespaces without a
/// logged in user, past its JSONP check: none when no extension is granted
/// the keys or no key is given (`authentication_fallback()`).
pub(super) fn client(site: &Site, given: &Given<'_, '_>, handle: &Handle) -> Option<Client> {
    let request = given.request;
    let resolved = api_keys::trim_slashes(request.route);
    let uri_route = api_keys::uri_route(given.path, request.get, &site.home);
    let granted = site
        .running
        .as_ref()
        .is_some_and(|running| running.request.api_keys());
    let applies = granted
        && request.cookie_user == 0
        && hyscribe_rest::checks_authentication(request)
        && api_keys::applies(&uri_route, resolved);
    let writer = site.writer.as_ref().filter(|_| applies)?;
    // A write that does not begin finds no key.
    let began = handle.block_on(writer.begin()).into_iter();
    began
        .flat_map(|mut write| {
            let client = checked(site, given, handle, &mut write, (&uri_route, resolved));
            let _ = handle.block_on(write.commit());
            client
        })
        .next()
}

/// The keys' checks of a request in the action `write`, with the routes
/// its URI names and it resolved to, and their writes.
fn checked(
    site: &Site,
    given: &Given<'_, '_>,
    handle: &Handle,
    write: &mut Write<'_>,
    (uri_route, resolved): (&[u8], &[u8]),
) -> Option<Client> {
    let request = given.request;
    let asked = Asked {
        https: crate::login::is_ssl(site),
        method: request.method,
        path: given.path,
        home: &site.home,
        get: request.get,
        post: request.post,
        authorization: given.authorization,
        now: request.now,
    };
    let mut lookup = |key: &[u8]| {
        let key = hyscribe_render::formatting::sanitize_text_field(key);
        let found = handle.block_on(write.api_key(&api_keys::wc_api_hash(&key)));
        found.ok().flatten().map(|key| {
            let row = Row {
                consumer_secret: key.consumer_secret.clone(),
                nonces: key.nonces.clone(),
            };
            (row, key)
        })
    };
    let (key, nonces) = match api_keys::authenticate(&asked, &mut lookup) {
        Verdict::Absent => return None,
        Verdict::Refused(code, message) => return Some(Client::Refused(code, message)),
        Verdict::Key(key, nonces) => (key, nonces),
    };
    if let Some(nonces) = nonces {
        let _ = handle.block_on(write.api_key_nonces(key.key_id, &nonces));
    }
    let in_scope = api_keys::in_scope(uri_route, resolved);
    let allowed = in_scope
        && hyscribe_rest::served_method(request)
            .is_some_and(|method| hyscribe_rest::key_denied(&key.permissions, &method).is_none());
    if allowed && api_keys::records_access(given.path, &site.home, request.route) {
        handle.block_on(last_access(write, key.key_id, request.now));
    }
    Some(keyed(in_scope, key))
}

/// What a checked key comes to: its user, 0 for one that does not exist,
/// unless the route is out of its reach (`reject_out_of_scope_route()`).
fn keyed(in_scope: bool, key: ApiKey) -> Client {
    let user = if key.user_exists { key.user_id } else { 0 };
    match in_scope {
        true => Client::Key(user, key.permissions),
        false => Client::Refused(api_keys::ERROR, api_keys::OUT_OF_SCOPE.into()),
    }
}

/// `update_last_access()`: the key's last access at `now`, the site's time.
async fn last_access(write: &mut Write<'_>, key_id: u64, now: i64) {
    if let Ok(zone) = hyscribe_write::wp_timezone(write).await {
        let date = format_unix("Y-m-d H:i:s", now, zone);
        let _ = write.api_key_access(key_id, &date).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A key reaches its user, none for one that does not exist, and is
    /// refused out of its reach.
    #[test]
    fn keys_come_to_their_user() {
        let key = ApiKey {
            user_id: 7,
            permissions: b"read".to_vec(),
            user_exists: true,
            ..ApiKey::default()
        };
        assert_eq!(keyed(true, key.clone()), Client::Key(7, b"read".to_vec()));
        let gone = ApiKey {
            user_exists: false,
            ..key.clone()
        };
        assert_eq!(keyed(true, gone), Client::Key(0, b"read".to_vec()));
        let refused = Client::Refused(api_keys::ERROR, api_keys::OUT_OF_SCOPE.into());
        assert_eq!(keyed(false, key), refused);
    }

    /// The access date is written where the site's zone is read, and a
    /// statement that fails leaves it unwritten.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_failed_statement_ends_the_access_update() {
        let fixture = hyscribe_testkit::fixture_database();
        let writer = hyscribe_db::Writer::open(&fixture, hyscribe_config::Mode::Primary)
            .await
            .unwrap()
            .unwrap();
        for budget in 0..3 {
            let mut write = writer.begin().await.unwrap();
            write.fail_after(budget);
            last_access(&mut write, 1, 0).await;
            assert!(write.failure().is_err(), "{budget}");
        }
    }
}
