// SPDX-License-Identifier: AGPL-3.0-or-later

//! The constants extensions may read: a constant's name, never a secret.

use crate::{SALT_KEYS, SECRET_KEYS};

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

/// Whether the constant `name` holds a secret no extension reads: the keys
/// and salts, the database's and the mail relay's settings, HyScribe's own
/// keys from the environment, and any name of a password, secret, token,
/// key or salt.
pub fn secret_constant(name: &str) -> bool {
    let words = [
        "PASSWORD",
        "PASSWD",
        "SECRET",
        "TOKEN",
        "PRIVATE",
        "CREDENTIAL",
    ];
    let ends = ["_KEY", "_KEYS", "_SALT"];
    let starts = ["DB_", "SMTP_", "HYSCRIBE_"];
    SALT_KEYS.contains(&name)
        || SECRET_KEYS.contains(&name)
        || words.iter().any(|word| name.contains(word))
        || ends.iter().any(|end| name.ends_with(end))
        || starts.iter().any(|start| name.starts_with(start))
}
