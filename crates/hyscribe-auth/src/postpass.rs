// SPDX-License-Identifier: AGPL-3.0-or-later

//! The password of a protected post, as the visitor's `wp-postpass_` cookie
//! holds it: phpass's portable hash of what was typed, 2^13 rounds of MD5.
//! Nothing stores it against the post; the check is `post_password_required()`.

use std::io;

use hyscribe_phpser::is_empty_string;

use super::{PHPASS_ALPHABET, crypt_private, encode, hash_equals, random_bytes};

/// The only hash `post_password_required()` takes: portable, at cost 13.
const PREFIX: &[u8] = b"$P$B";
/// The length of a portable phpass hash.
const HASH_LEN: usize = 34;
/// Rounds of the cost `PasswordHash( 8, true )` gives (`8 + 5` as a digit).
const ROUNDS: usize = 13;
/// What phpass keeps of a password it cannot hash, and `wp_unslash()`ed
/// passwords over this length are.
const MAX_PASSWORD: usize = 4096;

/// `PasswordHash( 8, true )->HashPassword( $password )` with the six salt
/// bytes drawn: `$P$B`, eight salt characters and the digest, 34 bytes, or
/// `*` for a password over 4096 bytes.
pub fn hash_post_password_with(password: &[u8], salt: [u8; 6]) -> Vec<u8> {
    if password.len() > MAX_PASSWORD {
        return b"*".to_vec();
    }
    let mut setting = PREFIX.to_vec();
    setting.extend(encode(&salt, PHPASS_ALPHABET, true).bytes());
    crypt_private(password, &setting, ROUNDS)
}

/// [`hash_post_password_with`] over a random salt, or `*`, which matches
/// nothing, when the system's random source fails.
pub fn hash_post_password(password: &[u8]) -> Vec<u8> {
    let mut salt = [0; 6];
    hash_drawn(password, random_bytes(&mut salt).map(|()| salt))
}

pub(crate) fn hash_drawn(password: &[u8], salt: io::Result<[u8; 6]>) -> Vec<u8> {
    salt.map_or_else(
        |_| b"*".to_vec(),
        |salt| hash_post_password_with(password, salt),
    )
}

/// Whether `cookie`, the value of the `wp-postpass_` cookie, is the hash of
/// `password`: false for anything but a 34 byte portable hash at cost 13,
/// so the work of one check is fixed whatever the request sent.
pub fn cookie_matches(password: &[u8], cookie: &[u8]) -> bool {
    let Some(setting) = cookie.get(..12).filter(|_| cookie.len() == HASH_LEN) else {
        return false;
    };
    if !setting.starts_with(PREFIX) || password.len() > MAX_PASSWORD {
        return false;
    }
    hash_equals(&crypt_private(password, setting, ROUNDS), cookie)
}

/// `post_password_required()` before its filter, for a post whose password
/// is `post_password`: a password, unless the cookie is the hash of it.
pub fn post_password_required(post_password: &[u8], cookie: Option<&[u8]>) -> bool {
    if is_empty_string(post_password) {
        return false;
    }
    cookie.is_none_or(|cookie| !cookie_matches(post_password, cookie))
}

/// How many different passwords one request's cookie is checked against.
pub const MAX_CHECKS: usize = 32;

/// The checks of one request's cookie: each distinct password is hashed
/// once, and past [`MAX_CHECKS`] of them none opens, so a list of posts
/// with a password each is no way to make the server hash for long.
#[derive(Default)]
pub struct Checks(Vec<(Vec<u8>, bool)>);

impl Checks {
    /// [`post_password_required`], remembering the answer.
    pub fn required(&mut self, post_password: &[u8], cookie: Option<&[u8]>) -> bool {
        if is_empty_string(post_password) {
            return false;
        }
        let Some(cookie) = cookie else {
            return true;
        };
        if let Some((_, matched)) = self.0.iter().find(|(known, _)| known == post_password) {
            return !matched;
        }
        if self.0.len() >= MAX_CHECKS {
            return true;
        }
        let matched = cookie_matches(post_password, cookie);
        self.0.push((post_password.to_vec(), matched));
        !matched
    }
}
