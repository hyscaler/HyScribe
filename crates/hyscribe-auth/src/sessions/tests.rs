// SPDX-License-Identifier: AGPL-3.0-or-later

#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;

use super::*;

const NOW: i64 = 1_700_000_000;

fn origin() -> Origin<'static> {
    Origin {
        ip: b"203.0.113.9",
        ua: b"Agent/1.0",
        login: NOW,
    }
}

#[test]
fn a_session_lives_until_it_expires_or_ends() {
    let dir = tempfile::tempdir().unwrap();
    let sessions = Sessions::new(dir.path().join("sessions"));
    let token = sessions.create(1, NOW + 60, &origin()).unwrap();
    assert_eq!(token.len(), 43);
    assert!(token.bytes().all(|b| b.is_ascii_alphanumeric()));
    assert!(sessions.standing(1, token.as_bytes(), NOW + 60).is_some());
    assert!(sessions.standing(1, token.as_bytes(), NOW + 61).is_none());
    assert!(sessions.standing(2, token.as_bytes(), NOW).is_none());
    assert!(sessions.standing(1, b"other", NOW).is_none());
    let second = sessions.create(1, NOW + 120, &origin()).unwrap();
    assert_ne!(token, second);
    assert_eq!(sessions.all(1, NOW).len(), 2);
    assert_eq!(sessions.count(1, NOW), 2);
    assert_eq!(sessions.count(1, NOW + 61), 1);
    sessions.destroy(1, token.as_bytes(), NOW).unwrap();
    assert!(sessions.standing(1, token.as_bytes(), NOW).is_none());
    assert!(sessions.standing(1, second.as_bytes(), NOW).is_some());
    // The last session gone, so is the file; ending one again is no error.
    sessions.destroy(1, second.as_bytes(), NOW).unwrap();
    assert!(!dir.path().join("sessions/1").exists());
    sessions.destroy(1, second.as_bytes(), NOW).unwrap();
}

#[test]
fn others_or_all_sessions_end() {
    let dir = tempfile::tempdir().unwrap();
    let sessions = Sessions::new(dir.path().join("sessions"));
    let kept = sessions.create(1, NOW + 60, &origin()).unwrap();
    let ended = sessions.create(1, NOW + 60, &origin()).unwrap();
    let other = sessions.create(2, NOW + 60, &origin()).unwrap();
    sessions.destroy_others(1, kept.as_bytes(), NOW).unwrap();
    assert!(sessions.standing(1, kept.as_bytes(), NOW).is_some());
    assert!(sessions.standing(1, ended.as_bytes(), NOW).is_none());
    // A token with no session keeps none.
    sessions.destroy_others(1, ended.as_bytes(), NOW).unwrap();
    assert_eq!(sessions.count(1, NOW), 0);
    sessions.destroy_all(2).unwrap();
    assert!(sessions.standing(2, other.as_bytes(), NOW).is_none());
    assert!(!dir.path().join("sessions/2").exists());
}

#[test]
fn files_are_private_and_hold_what_session_tokens_holds() {
    let dir = tempfile::tempdir().unwrap();
    let sessions = Sessions::new(dir.path().join("sessions"));
    let token = sessions.create(7, NOW + 60, &origin()).unwrap();
    #[cfg(unix)]
    let mode =
        |path: &std::path::Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
    #[cfg(unix)]
    assert_eq!(mode(&dir.path().join("sessions")), 0o700);
    #[cfg(unix)]
    assert_eq!(mode(&dir.path().join("sessions/7")), 0o600);
    let file = std::fs::read(dir.path().join("sessions/7")).unwrap();
    let hash = bin2hex(&Sha256::digest(token.as_bytes()));
    let expected = format!(
        "a:1:{{s:64:\"{hash}\";a:4:{{s:10:\"expiration\";i:{};s:2:\"ip\";s:11:\"203.0.113.9\";s:2:\"ua\";s:9:\"Agent/1.0\";s:5:\"login\";i:{NOW};}}}}",
        NOW + 60
    );
    assert_eq!(String::from_utf8(file).unwrap(), expected);
    // Without an address or agent, neither is kept; expired sessions are
    // dropped when the file is written.
    let bare = Origin {
        ip: b"",
        ua: b"",
        login: NOW + 61,
    };
    let token = sessions.create(7, NOW + 120, &bare).unwrap();
    let file = std::fs::read(dir.path().join("sessions/7")).unwrap();
    let hash = bin2hex(&Sha256::digest(token.as_bytes()));
    let expected = format!(
        "a:1:{{s:64:\"{hash}\";a:2:{{s:10:\"expiration\";i:{};s:5:\"login\";i:{};}}}}",
        NOW + 120,
        NOW + 61
    );
    assert_eq!(String::from_utf8(file).unwrap(), expected);
}

#[test]
fn unreadable_files_hold_no_session() {
    let dir = tempfile::tempdir().unwrap();
    let sessions = Sessions::new(dir.path());
    std::fs::write(dir.path().join("3"), b"not serialized").unwrap();
    assert!(sessions.standing(3, b"x", NOW).is_none());
    std::fs::write(dir.path().join("3"), b"a:1:{s:1:\"x\";i:1;}").unwrap();
    assert!(sessions.standing(3, b"x", NOW).is_none());
    // A folder where the file should be cannot be written or removed.
    std::fs::create_dir(dir.path().join("4")).unwrap();
    assert!(sessions.destroy(4, b"x", NOW).is_err());
    std::fs::write(dir.path().join("4.new"), b"").unwrap();
    std::fs::remove_dir(dir.path().join("4")).unwrap();
    std::fs::create_dir(dir.path().join("5.new")).unwrap();
    assert!(sessions.create(5, NOW + 60, &origin()).is_err());
}

/// A `.new` file an interrupted write left, wider than 0600 or a link to
/// another file, is removed and made new: the file written is a regular
/// file of mode 0600 and the link's target is untouched.
#[cfg(unix)]
#[test]
fn a_leftover_new_file_is_made_new() {
    let dir = tempfile::tempdir().unwrap();
    let sessions = Sessions::new(dir.path());
    let mode = |path: &std::path::Path| {
        let metadata = std::fs::symlink_metadata(path).unwrap();
        (
            metadata.file_type().is_file(),
            metadata.permissions().mode() & 0o777,
        )
    };
    std::fs::write(dir.path().join("7.new"), b"left").unwrap();
    let wide = std::fs::Permissions::from_mode(0o644);
    std::fs::set_permissions(dir.path().join("7.new"), wide.clone()).unwrap();
    sessions.create(7, NOW + 60, &origin()).unwrap();
    assert_eq!(mode(&dir.path().join("7")), (true, 0o600));
    let target = dir.path().join("target");
    std::fs::write(&target, b"theirs").unwrap();
    std::fs::set_permissions(&target, wide).unwrap();
    std::os::unix::fs::symlink(&target, dir.path().join("8.new")).unwrap();
    sessions.create(8, NOW + 60, &origin()).unwrap();
    assert_eq!(mode(&dir.path().join("8")), (true, 0o600));
    assert_eq!(std::fs::read(&target).unwrap(), b"theirs");
    assert_eq!(mode(&target), (true, 0o644));
}

/// Bytes from 248 up are skipped, the rest fall on the characters by their
/// remainder, and a short read is topped up from another.
#[test]
fn tokens_take_bytes_below_248() {
    let mut reads = 0;
    let token = new_token(|bytes| {
        reads += 1;
        bytes.fill(255);
        if reads == 1 {
            bytes[..6].copy_from_slice(&[0, 61, 62, 247, 248, 123]);
        } else {
            bytes[..40].fill(1);
        }
        Ok(())
    })
    .unwrap();
    assert_eq!(reads, 2);
    assert_eq!(token, format!("a9a99{}", "b".repeat(38)));
    let failed = new_token(|_| Err(io::Error::other("no randomness")));
    assert!(failed.is_err());
}

const ORIGIN: Origin = Origin {
    ip: b"192.0.2.1",
    ua: b"Browser",
    login: 100,
};

const ANN: Person = Person {
    user: 1,
    pass: b"ann's hash",
};

/// Ann at her session until 1000, switched to user 2 until `until`.
fn switched(sessions: &Sessions, until: i64) -> (String, Started, String) {
    let own = sessions.create(1, 1000, &ORIGIN).unwrap();
    let at = (ANN, own.as_bytes());
    let started = sessions.switch_to(at, (2, until), true, &ORIGIN).unwrap();
    let (started, back) = started.unwrap();
    (own, started, back)
}

fn record(sessions: &Sessions, started: &Started) -> Switched {
    match sessions.standing(2, started.token.as_bytes(), 100) {
        Some(Standing::Switched(switched)) => switched,
        other => panic!("{other:?}"),
    }
}

/// A switched session records whose it is, never outlives their own session,
/// and keeps no token or password hash in its file.
#[test]
fn a_switched_session_knows_whose_it_is() {
    let dir = tempfile::tempdir().unwrap();
    let sessions = Sessions::new(dir.path());
    let (own, started, back) = switched(&sessions, 5000);
    assert_eq!(started.expiration, 1000);
    let kept = record(&sessions, &started);
    assert!(kept.user == 1 && kept.remember);
    assert_eq!(
        sessions.standing(1, own.as_bytes(), 100),
        Some(Standing::Own)
    );
    assert_eq!(sessions.standing(2, own.as_bytes(), 100), None);
    assert_eq!(sessions.standing(2, started.token.as_bytes(), 1001), None);
    let file = std::fs::read(dir.path().join("2")).unwrap();
    let file = String::from_utf8(file).unwrap();
    for secret in [&own, &started.token, &back, "ann's hash"] {
        assert!(!file.contains(secret), "{file}");
    }
    let (_, shorter, _) = switched(&sessions, 500);
    assert_eq!(shorter.expiration, 500);
}

/// A switch needs a session of one's own: not one that is over, ended, of
/// another user, or switched to.
#[test]
fn only_one_s_own_session_can_switch() {
    let dir = tempfile::tempdir().unwrap();
    let sessions = Sessions::new(dir.path());
    let (own, started, _) = switched(&sessions, 1000);
    let tried = |user, token: &str, now| {
        let person = Person { user, ..ANN };
        let origin = Origin {
            login: now,
            ..ORIGIN
        };
        let at = (person, token.as_bytes());
        sessions
            .switch_to(at, (3, 9000), false, &origin)
            .unwrap()
            .is_some()
    };
    assert!(!tried(2, &started.token, 100));
    assert!(!tried(1, "guess", 100) && !tried(4, &own, 100));
    assert!(!tried(1, &own, 1001));
    assert!(tried(1, &own, 100));
}

/// The original session stands while it is there, unexpired and its person's
/// password is the one it was.
#[test]
fn the_original_session_stands_until_it_is_over() {
    let dir = tempfile::tempdir().unwrap();
    let sessions = Sessions::new(dir.path());
    let (own, started, _) = switched(&sessions, 1000);
    let kept = record(&sessions, &started);
    assert!(sessions.stands(&kept, ANN, 100));
    assert!(!sessions.stands(&kept, ANN, 1001));
    let other = Person {
        pass: b"new hash",
        ..ANN
    };
    assert!(!sessions.stands(&kept, other, 100));
    assert!(!sessions.stands(&kept, Person { user: 2, ..ANN }, 100));
    let elsewhere = sessions.create(1, 1000, &ORIGIN).unwrap();
    sessions
        .destroy_others(1, elsewhere.as_bytes(), 100)
        .unwrap();
    assert!(!sessions.stands(&kept, ANN, 100));
    assert_eq!(sessions.standing(1, own.as_bytes(), 100), None);
}

/// The return ends the switched session and gives the original a new token,
/// once.
#[test]
fn a_return_works_once() {
    let dir = tempfile::tempdir().unwrap();
    let sessions = Sessions::new(dir.path());
    let (own, started, back) = switched(&sessions, 500);
    let other = sessions.create(1, 2000, &ORIGIN).unwrap();
    let returned = |token: &str, person, back: &str, now| {
        let at = (2, token.as_bytes());
        sessions
            .switch_back(at, (person, back.as_bytes()), now)
            .unwrap()
    };
    assert!(returned(&started.token, ANN, "guess", 100).is_none());
    assert!(returned("guess", ANN, &back, 100).is_none());
    assert!(returned(&other, ANN, &back, 100).is_none());
    let changed = Person {
        pass: b"new hash",
        ..ANN
    };
    assert!(returned(&started.token, changed, &back, 100).is_none());
    assert!(returned(&started.token, ANN, &back, 501).is_none());
    let fresh = returned(&started.token, ANN, &back, 100).unwrap();
    assert_eq!(fresh.expiration, 1000);
    assert!(returned(&started.token, ANN, &back, 100).is_none());
    let standing = |user, token: &str| sessions.standing(user, token.as_bytes(), 100);
    assert_eq!(standing(2, &started.token), None);
    assert_eq!(standing(1, &own), None);
    assert_eq!(standing(1, &fresh.token), Some(Standing::Own));
    assert_eq!(standing(1, &other), Some(Standing::Own));
}

/// Logging out while switched ends both sessions, and nobody else's.
#[test]
fn logging_out_while_switched_ends_both_sessions() {
    let dir = tempfile::tempdir().unwrap();
    let sessions = Sessions::new(dir.path());
    let (own, started, back) = switched(&sessions, 1000);
    let [ann, bo] = [1, 2].map(|user| (user, sessions.create(user, 1000, &ORIGIN).unwrap()));
    sessions.destroy(2, started.token.as_bytes(), 100).unwrap();
    assert_eq!(sessions.standing(2, started.token.as_bytes(), 100), None);
    assert_eq!(sessions.standing(1, own.as_bytes(), 100), None);
    for (user, token) in [ann, bo] {
        let standing = sessions.standing(user, token.as_bytes(), 100);
        assert_eq!(standing, Some(Standing::Own));
    }
    let at = (2, started.token.as_bytes());
    let returned = sessions.switch_back(at, (ANN, back.as_bytes()), 100);
    assert!(returned.unwrap().is_none());
}

/// A record of a switch that does not read lets nobody in: it is neither
/// one's own session nor a way back.
#[test]
fn a_damaged_record_is_no_session() {
    let whole = record_of(&[]);
    let Value::Array(fields) = &whole else {
        panic!("no record");
    };
    assert!(Switched::read(&whole).is_some());
    for (name, _) in fields {
        let Key::String(name) = name else {
            panic!("no name");
        };
        let name = std::str::from_utf8(name).unwrap();
        assert_eq!(Switched::read(&record_of(&[name])), None, "{name}");
    }
    let minus = Value::Array(vec![(Key::String(b"user".to_vec()), Value::Int(-1))]);
    assert_eq!(Switched::read(&minus), None);
    let dir = tempfile::tempdir().unwrap();
    let sessions = Sessions::new(dir.path());
    let mut damaged = session(1000, &ORIGIN);
    damaged.push((Key::String(SWITCHED.into()), Value::Bool(true)));
    sessions.add(2, "token", damaged, 100).unwrap();
    assert_eq!(sessions.standing(2, b"token", 100), None);
}

/// A switch's record without the fields `missing`.
fn record_of(missing: &[&str]) -> Value {
    let whole = Switched {
        user: 1,
        remember: false,
        session: b"s".to_vec(),
        pass: b"p".to_vec(),
        back: b"b".to_vec(),
    };
    let Value::Array(mut fields) = whole.value() else {
        panic!("no record");
    };
    fields.retain(|(key, _)| {
        !missing
            .iter()
            .any(|name| *key == Key::String((*name).into()))
    });
    Value::Array(fields)
}

/// What cannot be written is an error, and a return that fails half way
/// leaves the person logged out, never with both sessions.
#[test]
fn a_switch_that_cannot_be_kept_is_an_error() {
    let dir = tempfile::tempdir().unwrap();
    let sessions = Sessions::new(dir.path());
    let (own, started, back) = switched(&sessions, 1000);
    sessions.create(2, 1000, &ORIGIN).unwrap();
    let block = |user: &str| {
        let path = dir.path().join(format!("{user}.new"));
        std::fs::create_dir(&path).unwrap();
        path
    };
    let blocked = block("3");
    let at = (ANN, own.as_bytes());
    assert!(sessions.switch_to(at, (3, 1000), false, &ORIGIN).is_err());
    std::fs::remove_dir(blocked).unwrap();
    let token = started.token.as_bytes();
    let returned = || sessions.switch_back((2, token), (ANN, back.as_bytes()), 100);
    let blocked = block("2");
    assert!(returned().is_err() && sessions.destroy(2, token, 100).is_err());
    std::fs::remove_dir(blocked).unwrap();
    assert!(sessions.standing(2, token, 100).is_some());
    let blocked = block("1");
    assert!(returned().is_err());
    std::fs::remove_dir(blocked).unwrap();
    assert_eq!(sessions.standing(2, token, 100), None);
}
