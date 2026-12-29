// SPDX-License-Identifier: AGPL-3.0-or-later

//! Login sessions in files (ADR 0011): `WP_User_Meta_Session_Tokens` over
//! one file per user, holding what the `session_tokens` user meta holds, in
//! PHP's serialization, keyed by the SHA-256 of each token.

use std::fs::{DirBuilder, OpenOptions};
use std::io::{self, Write};
#[cfg(unix)]
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::PathBuf;
use std::sync::Mutex;

use hyscribe_phpser::{Key, Value, bin2hex, decode, encode, hash_equals};
use sha2::{Digest, Sha256};

/// `wp_generate_password()`'s characters without special ones.
const TOKEN_CHARS: &[u8; 62] = b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";

/// What a session records besides its expiry: where and when it began.
pub struct Origin<'a> {
    /// `$_SERVER['REMOTE_ADDR']`, left out when empty.
    pub ip: &'a [u8],
    /// The user agent, left out when empty.
    pub ua: &'a [u8],
    /// `time()` at login.
    pub login: i64,
}

/// What a switched session records of the one it was started from (ADR
/// 0042): hashes only, so the file gives no way into either.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Switched {
    /// The person who switched.
    pub user: u64,
    /// Their login was a remembered one.
    pub remember: bool,
    /// The hash of their session's token.
    session: Vec<u8>,
    /// The hash of their password's hash.
    pass: Vec<u8>,
    /// The hash of the token that leads back.
    back: Vec<u8>,
}

impl Switched {
    fn read(kept: &Value) -> Option<Switched> {
        let bytes = |name| kept.get_str(name).and_then(Value::as_bytes);
        Some(Switched {
            user: u64::try_from(kept.get_str("user")?.to_int()).ok()?,
            remember: !kept.get_str("remember")?.is_empty(),
            session: bytes("session")?.to_vec(),
            pass: bytes("pass")?.to_vec(),
            back: bytes("back")?.to_vec(),
        })
    }

    fn value(&self) -> Value {
        let text = |text: &[u8]| Value::String(text.to_vec());
        let user = Value::Int(i64::try_from(self.user).unwrap_or(0));
        let fields = [
            ("user", user),
            ("remember", Value::Bool(self.remember)),
            ("session", text(&self.session)),
            ("pass", text(&self.pass)),
            ("back", text(&self.back)),
        ];
        let fields = fields.into_iter();
        Value::Array(
            fields
                .map(|(name, value)| (Key::String(name.into()), value))
                .collect(),
        )
    }
}

/// What a token's unexpired session is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Standing {
    /// One its user logged in to.
    Own,
    /// One another person switched to.
    Switched(Switched),
}

/// A person at their own session, as a switch and the return take them.
#[derive(Clone, Copy)]
pub struct Person<'a> {
    /// Their ID.
    pub user: u64,
    /// `user_pass`, their password's hash as stored.
    pub pass: &'a [u8],
}

/// A session started by a switch or a return.
pub struct Started {
    /// Its token.
    pub token: String,
    /// When it expires.
    pub expiration: i64,
}

/// The sessions of every user, in a folder of their own.
#[derive(Debug)]
pub struct Sessions {
    dir: PathBuf,
    /// One request changes a user's file at a time.
    lock: Mutex<()>,
}

/// The key a switched session keeps its [`Switched`] under.
const SWITCHED: &str = "switched";

/// A session's `expiration`.
fn expires(session: &Value) -> i64 {
    session.get_str("expiration").map_or(0, Value::to_int)
}

/// What `WP_Session_Tokens::create()` records of a session.
fn session(expiration: i64, origin: &Origin) -> Vec<(Key, Value)> {
    let mut session = vec![(Key::String(b"expiration".to_vec()), Value::Int(expiration))];
    for (name, value) in [("ip", origin.ip), ("ua", origin.ua)] {
        if !value.is_empty() {
            session.push((Key::String(name.into()), Value::String(value.to_vec())));
        }
    }
    session.push((Key::String(b"login".to_vec()), Value::Int(origin.login)));
    session
}

/// `WP_Session_Tokens::hash_token()`.
fn verifier(token: &[u8]) -> Vec<u8> {
    bin2hex(&Sha256::digest(token)).into_bytes()
}

/// `wp_generate_password( 43, false, false )`, from `fill`'s bytes.
fn new_token(fill: impl FnMut(&mut [u8]) -> io::Result<()>) -> io::Result<String> {
    generated(fill, 43, TOKEN_CHARS)
}

/// `length` characters of `chars`, each drawn evenly from `fill`'s bytes.
pub(crate) fn generated(
    mut fill: impl FnMut(&mut [u8]) -> io::Result<()>,
    length: usize,
    chars: &[u8],
) -> io::Result<String> {
    let mut out = String::with_capacity(length);
    let (mut bytes, mut read) = ([0; 64], Ok(()));
    // Below this, the bytes fall evenly on the characters.
    let even = 256 - 256 % chars.len();
    while read.is_ok() && out.len() < length {
        read = fill(&mut bytes);
        let drawn = bytes
            .iter()
            .filter(|&&b| usize::from(b) < even)
            .take(length - out.len());
        out.extend(drawn.filter_map(|&b| {
            chars
                .get(usize::from(b) % chars.len())
                .map(|&c| char::from(c))
        }));
    }
    read.map(|()| out)
}

impl Sessions {
    /// The sessions kept in `dir`, which is made `0700` when first written.
    pub fn new(dir: impl Into<PathBuf>) -> Sessions {
        Sessions {
            dir: dir.into(),
            lock: Mutex::new(()),
        }
    }

    fn file(&self, user: u64) -> PathBuf {
        self.dir.join(user.to_string())
    }

    /// `get_sessions()`: the user's unexpired sessions; none when the file
    /// is missing or unreadable.
    fn sessions(&self, user: u64, now: i64) -> Vec<(Key, Value)> {
        let data = std::fs::read(self.file(user)).unwrap_or_default();
        let Ok(Value::Array(sessions)) = decode(&data) else {
            return Vec::new();
        };
        sessions
            .into_iter()
            .filter(|(_, session)| {
                session
                    .get_str("expiration")
                    .is_some_and(|expiration| expiration.to_int() >= now)
            })
            .collect()
    }

    /// `update_sessions()`: the file rewritten whole, or removed when no
    /// session is left.
    fn save(&self, user: u64, sessions: Vec<(Key, Value)>) -> io::Result<()> {
        let path = self.file(user);
        if sessions.is_empty() {
            return match std::fs::remove_file(&path) {
                Err(err) if err.kind() != io::ErrorKind::NotFound => Err(err),
                _ => Ok(()),
            };
        }
        let temporary = self.dir.join(format!("{user}.new"));
        // Made new: whatever an interrupted write left, a link in
        // particular, is removed, never written through. If it cannot go,
        // making it fails.
        let _ = std::fs::remove_file(&temporary);
        // Mode 0700 and 0600; on Windows the folder's permissions.
        let mut folder = DirBuilder::new();
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            folder.mode(0o700);
            options.mode(0o600);
        }
        folder
            .recursive(true)
            .create(&self.dir)
            .and_then(|()| options.open(&temporary))
            .and_then(|mut file| {
                file.write_all(&encode(&Value::Array(sessions)))
                    .and_then(|()| file.sync_all())
            })
            .and_then(|()| std::fs::rename(&temporary, path))
    }

    /// `count( $sessions->get_all() )`: how many of `user`'s sessions are
    /// unexpired.
    pub fn count(&self, user: u64, now: i64) -> usize {
        self.sessions(user, now).len()
    }

    /// `user`'s unexpired sessions as WordPress keeps them: the hash of each
    /// token, and what the session records.
    pub fn all(&self, user: u64, now: i64) -> Vec<(Key, Value)> {
        self.sessions(user, now)
    }

    /// `WP_Session_Tokens::create()`: a new session for `user` until
    /// `expiration`, and its token.
    pub fn create(&self, user: u64, expiration: i64, origin: &Origin) -> io::Result<String> {
        let session = session(expiration, origin);
        new_token(crate::random_bytes).and_then(|token| {
            // Held even if poisoned: a panic leaves no file half written.
            let _held = self.lock.lock();
            self.add(user, &token, session, origin.login)
                .map(|()| token)
        })
    }

    /// `session` kept for `user` under `token`, the lock held.
    fn add(&self, user: u64, token: &str, session: Vec<(Key, Value)>, now: i64) -> io::Result<()> {
        let mut sessions = self.sessions(user, now);
        sessions.push((
            Key::String(verifier(token.as_bytes())),
            Value::Array(session),
        ));
        self.save(user, sessions)
    }

    /// `WP_Session_Tokens::verify()`: what the unexpired session the token
    /// names is, `None` for no such session or one whose record of a switch
    /// does not read.
    pub fn standing(&self, user: u64, token: &[u8], now: i64) -> Option<Standing> {
        let verifier = Key::String(verifier(token));
        let sessions = self.sessions(user, now);
        let (_, session) = sessions.iter().find(|(key, _)| *key == verifier)?;
        match session.get_str(SWITCHED) {
            None => Some(Standing::Own),
            Some(kept) => Switched::read(kept).map(Standing::Switched),
        }
    }

    /// Whether the session `switched` was started from still stands for
    /// `person`: theirs, unexpired, not ended, their password the same.
    pub fn stands(&self, switched: &Switched, person: Person, now: i64) -> bool {
        let session = Key::String(switched.session.clone());
        switched.user == person.user
            && hash_equals(&switched.pass, &verifier(person.pass))
            && self
                .sessions(person.user, now)
                .iter()
                .any(|(key, _)| *key == session)
    }

    /// A session of `target` for `person`, who is at their own session
    /// `token`: it expires at `expiration` or with theirs, whichever is
    /// first. The session and the token that leads back; `None` when theirs
    /// is over or was itself switched to.
    pub fn switch_to(
        &self,
        (person, token): (Person, &[u8]),
        (target, expiration): (u64, i64),
        remember: bool,
        origin: &Origin,
    ) -> io::Result<Option<(Started, String)>> {
        let own = verifier(token);
        let tokens = new_token(crate::random_bytes)
            .and_then(|token| new_token(crate::random_bytes).map(|back| (token, back)));
        tokens.and_then(|(token, back)| {
            let _held = self.lock.lock();
            let key = Key::String(own.clone());
            let theirs = self.sessions(person.user, origin.login);
            let theirs = theirs.iter().find(|(known, _)| *known == key);
            let own_login = theirs.filter(|(_, session)| session.get_str(SWITCHED).is_none());
            let Some((_, theirs)) = own_login else {
                return Ok(None);
            };
            let expiration = expiration.min(expires(theirs));
            let mut session = session(expiration, origin);
            let switched = Switched {
                user: person.user,
                remember,
                session: own,
                pass: verifier(person.pass),
                back: verifier(back.as_bytes()),
            };
            session.push((Key::String(SWITCHED.into()), switched.value()));
            let added = self.add(target, &token, session, origin.login);
            added.map(|()| Some((Started { token, expiration }, back)))
        })
    }

    /// The end of the session `token` of `target`, which `person` switched
    /// to, and their own session again under a new token, as long as it had
    /// left; `None`, with nothing changed, unless `back` leads there and
    /// their session still stands. Of two returns at once one finds the
    /// switched session gone.
    pub fn switch_back(
        &self,
        (target, token): (u64, &[u8]),
        (person, back): (Person, &[u8]),
        now: i64,
    ) -> io::Result<Option<Started>> {
        new_token(crate::random_bytes).and_then(|fresh| {
            let _held = self.lock.lock();
            let Some(Standing::Switched(switched)) = self.standing(target, token, now) else {
                return Ok(None);
            };
            let leads = hash_equals(&switched.back, &verifier(back));
            if !leads || !self.stands(&switched, person, now) {
                return Ok(None);
            }
            // The switched session first: a failure after it leaves no way back.
            self.end(target, &verifier(token), now)?;
            let mut sessions = self.sessions(person.user, now);
            let own = Key::String(switched.session);
            let mut expiration = now;
            for (key, session) in &mut sessions {
                if *key == own {
                    *key = Key::String(verifier(fresh.as_bytes()));
                    expiration = expires(session);
                }
            }
            let saved = self.save(person.user, sessions);
            saved.map(|()| {
                Some(Started {
                    token: fresh,
                    expiration,
                })
            })
        })
    }

    /// `WP_Session_Tokens::destroy()`: the token's session ends, and with a
    /// switched one the session it was started from, whose token its browser
    /// no longer has.
    pub fn destroy(&self, user: u64, token: &[u8], now: i64) -> io::Result<()> {
        let _held = self.lock.lock();
        let standing = self.standing(user, token, now);
        self.end(user, &verifier(token), now)?;
        match standing {
            Some(Standing::Switched(from)) => self.end(from.user, &from.session, now),
            _ => Ok(()),
        }
    }

    /// The session of `user` under the hash `verifier` ends, the lock held.
    fn end(&self, user: u64, verifier: &[u8], now: i64) -> io::Result<()> {
        let mut sessions = self.sessions(user, now);
        sessions.retain(|(key, _)| *key != Key::String(verifier.to_vec()));
        self.save(user, sessions)
    }

    /// `WP_Session_Tokens::destroy_others()`: every session but the
    /// token's ends; all of them when the token's has.
    pub fn destroy_others(&self, user: u64, token: &[u8], now: i64) -> io::Result<()> {
        let verifier = Key::String(verifier(token));
        let _held = self.lock.lock();
        let mut sessions = self.sessions(user, now);
        sessions.retain(|(key, _)| *key == verifier);
        self.save(user, sessions)
    }

    /// `WP_Session_Tokens::destroy_all()`: every session of `user` ends.
    pub fn destroy_all(&self, user: u64) -> io::Result<()> {
        let _held = self.lock.lock();
        self.save(user, Vec::new())
    }
}

#[cfg(test)]
mod tests;
