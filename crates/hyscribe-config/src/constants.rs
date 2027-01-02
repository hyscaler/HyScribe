// SPDX-License-Identifier: AGPL-3.0-or-later

//! The constants extensions may read: a constant's name, never a secret.

use std::collections::{BTreeMap, HashMap};

use crate::SALT_KEYS;

/// Whether `name` reads as a PHP constant's: an uppercase letter or `_`
/// first, then uppercase letters, digits and `_`, at most 255.
pub fn constant_name(name: &str) -> bool {
    let mut bytes = name.bytes();
    let first = bytes
        .next()
        .is_some_and(|b| b.is_ascii_uppercase() || b == b'_');
    first
        && name.len() <= 255
        && bytes.all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
}

/// The settings HyScribe reads itself that can hold a secret, or the address
/// of a service (the database, the object cache, the object store, mail, the
/// registry), or name an account: no extension reads a constant of their
/// names. Each documented setting is here or in [`PLAIN_SETTINGS`].
pub const REFUSED_SETTINGS: &[&str] = &[
    "AUTHOR_ARCHIVES",
    "BIND_HOST",
    "DATABASE_URL",
    "EXTENSION_REGISTRY",
    "EXTENSION_TRUSTED_KEYS",
    "INSTALL_ADMIN_EMAIL",
    "INSTALL_ADMIN_PASSWORD",
    "INSTALL_ADMIN_USER",
    "MAIL_FROM",
    "OBJECT_CACHE",
    "OBJECT_CACHE_SIZE",
    "OBJECT_CACHE_TTL",
    "PORT",
    "S3_UPLOADS_BUCKET",
    "S3_UPLOADS_BUCKET_URL",
    "S3_UPLOADS_KEY",
    "S3_UPLOADS_REGION",
    "STORAGE",
    "STORAGE_ACCESS_KEY_ID",
    "STORAGE_ACL",
    "STORAGE_ALLOW_PRIVATE_ENDPOINT",
    "STORAGE_BUCKET",
    "STORAGE_CACHE_CONTROL",
    "STORAGE_CONDITIONAL_PUT",
    "STORAGE_CREDENTIALS",
    "STORAGE_ENDPOINT",
    "STORAGE_PATH_STYLE",
    "STORAGE_PREFIX",
    "STORAGE_PUBLIC_URL",
    "STORAGE_REGION",
    "STORAGE_SECRET_ACCESS_KEY",
    "STORAGE_SESSION_TOKEN",
    "TRUSTED_PROXIES",
    "USER_SWITCHING",
];

/// The settings HyScribe reads itself that hold no secret and no address of
/// a service, which an extension may read as constants. Anything else a
/// setting reads must be decided: here, or in [`REFUSED_SETTINGS`].
pub const PLAIN_SETTINGS: &[&str] = &[
    "ALLOW_UNFILTERED_UPLOADS",
    "ALTERNATE_WP_CRON",
    "BEHIND_PROXY",
    "CDN_CACHE_TTL",
    "DISABLE_WP_CRON",
    "DISALLOW_UNFILTERED_HTML",
    "EMBED_ALLOWED_HOSTS",
    "EMPTY_TRASH_DAYS",
    "EXTENSION_BROWSER_INSTALL",
    "EXTENSION_UPDATE_CHECK",
    "HTTP_OUTBOUND",
    "IMAGE_MAX_AREA",
    "IMAGE_MAX_BYTES",
    "IMAGE_MAX_HEIGHT",
    "IMAGE_MAX_MEMORY",
    "IMAGE_MAX_WIDTH",
    "INSTALL_SITE_PUBLIC",
    "INSTALL_SITE_TITLE",
    "LOGIN_LIMIT_ACCOUNT",
    "LOGIN_LIMIT_ADDRESS",
    "LOGIN_LIMIT_WINDOW",
    "MEDIA_TRASH",
    "MODE",
    "MULTISITE",
    "PAGE_CACHE",
    "PAGE_CACHE_MAX_SIZE",
    "PAGE_CACHE_TTL",
    "REGISTRATION_LIMIT_ADDRESS",
    "REQUEST_TIME_LIMIT",
    "REST_PUBLIC_USERS",
    "RSS_ALLOWED_HOSTS",
    "UPLOAD_MAX_SIZE",
    "UPLOADS_DIR",
    "WP_HOME",
    "WP_SITEURL",
];

/// Whether the constant `name` is one no extension reads: a setting HyScribe
/// reads for a secret or a service, the keys and salts, and any name of a
/// password, secret, token, key, salt, credential, authentication, database,
/// access key or DSN.
pub fn secret_constant(name: &str) -> bool {
    let words = [
        "PASS",
        "SECRET",
        "TOKEN",
        "PRIVATE",
        "CREDENTIAL",
        "AUTH",
        "DATABASE",
        "DSN",
        "ACCESS_KEY",
    ];
    let ends = ["_KEY", "_KEYS", "_SALT"];
    let starts = ["DB_", "SMTP_", "HYSCRIBE_"];
    SALT_KEYS.contains(&name)
        || REFUSED_SETTINGS.contains(&name)
        || words.iter().any(|word| name.contains(word))
        || ends.iter().any(|end| name.ends_with(end))
        || starts.iter().any(|start| name.starts_with(start))
}

/// Whether `value` carries a login: a URL with user info, as
/// `scheme://user:password@host/`, or a DSN of `user:password@host`. Such a
/// value is never given to an extension, whatever its name. The user info is
/// everything before the last `@`, a password holding `/`, `?` or `#`
/// included, so a value that holds an `@` after a scheme is one too.
pub fn secret_value(value: &str) -> bool {
    let rest = value.split_once("://").map_or(value, |(_, rest)| rest);
    match rest.rsplit_once('@') {
        Some((user, _)) => rest.len() != value.len() || user.contains(':'),
        None => false,
    }
}

/// The constants extensions may read of `file`, the keys and values of the
/// site's `.env` (never the process's environment, which holds the platform's
/// own variables): names PHP could define, no secret by name or by value.
/// An empty value is a constant defined as `''`, as `define()` does.
pub fn extension_constants(file: &HashMap<String, String>) -> BTreeMap<String, String> {
    file.iter()
        .filter(|(name, value)| {
            constant_name(name) && !secret_constant(name) && !secret_value(value)
        })
        .map(|(name, value)| (name.clone(), value.clone()))
        .collect()
}
