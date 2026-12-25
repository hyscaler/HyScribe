// SPDX-License-Identifier: AGPL-3.0-or-later

//! The statements of WooCommerce's REST API keys (`WC_REST_Authentication`)
//! on the keys table of an extension that owns it and is granted
//! `[rest] api_keys`: the host reads a key and writes its nonces and last
//! access, as PHP does.

use super::Write;
use crate::{DbError, db_error};

/// A key's row as `get_user_data_by_consumer_key()` reads it, with whether
/// its user exists.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ApiKey {
    /// `key_id`.
    pub key_id: u64,
    /// `user_id`.
    pub user_id: u64,
    /// `permissions`: `read`, `write` or `read_write`.
    pub permissions: Vec<u8>,
    /// `consumer_secret`.
    pub consumer_secret: Vec<u8>,
    /// `nonces`, serialized.
    pub nonces: Vec<u8>,
    /// The user of `user_id` exists.
    pub user_exists: bool,
}

impl Write<'_> {
    /// The key whose `consumer_key` is `hash` (`wc_api_hash()` of the key
    /// given), locked until the action ends, so of two requests with one
    /// nonce the second finds it used.
    pub async fn api_key(&mut self, hash: &str) -> Result<Option<ApiKey>, DbError> {
        let query = self.sql(
            "SELECT CAST(k.key_id AS CHAR) AS key_id, CAST(k.user_id AS CHAR) AS user_id, \
             k.permissions, k.consumer_secret, k.nonces, u.ID \
             FROM {prefix}woocommerce_api_keys k LEFT JOIN {prefix}users u ON u.ID = k.user_id \
             WHERE k.consumer_key = ? LIMIT 1 FOR UPDATE",
        );
        self.held = true;
        let row = self.optional(query.bind(hash)).await?;
        Ok(row.map(|row| ApiKey {
            key_id: super::text(&row, "key_id").parse().unwrap_or_default(),
            user_id: super::text(&row, "user_id").parse().unwrap_or_default(),
            permissions: super::bytes(&row, "permissions"),
            consumer_secret: super::bytes(&row, "consumer_secret"),
            nonces: super::bytes(&row, "nonces"),
            user_exists: !super::bytes(&row, "ID").is_empty(),
        }))
    }

    /// Sets the key's `nonces` (`check_oauth_timestamp_and_nonce()`).
    pub async fn api_key_nonces(&mut self, key_id: u64, nonces: &[u8]) -> Result<(), DbError> {
        let query = self.sql("UPDATE {prefix}woocommerce_api_keys SET nonces = ? WHERE key_id = ?");
        let query = query.bind(nonces).bind(key_id);
        self.held = true;
        self.statement(async |conn| query.execute(conn).await.map(drop).map_err(db_error))
            .await
    }

    /// Sets the key's `last_access` to `date`, `current_time( 'mysql' )`
    /// (`update_last_access()`).
    pub async fn api_key_access(&mut self, key_id: u64, date: &str) -> Result<(), DbError> {
        let query =
            self.sql("UPDATE {prefix}woocommerce_api_keys SET last_access = ? WHERE key_id = ?");
        let query = query.bind(date).bind(key_id);
        self.held = true;
        self.statement(async |conn| query.execute(conn).await.map(drop).map_err(db_error))
            .await
    }
}
