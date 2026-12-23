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
    assert!(sessions.verify(1, token.as_bytes(), NOW + 60));
    assert!(!sessions.verify(1, token.as_bytes(), NOW + 61));
    assert!(!sessions.verify(2, token.as_bytes(), NOW));
    assert!(!sessions.verify(1, b"other", NOW));
    let second = sessions.create(1, NOW + 120, &origin()).unwrap();
    assert_ne!(token, second);
    assert_eq!(sessions.all(1, NOW).len(), 2);
    assert_eq!(sessions.count(1, NOW), 2);
    assert_eq!(sessions.count(1, NOW + 61), 1);
    sessions.destroy(1, token.as_bytes(), NOW).unwrap();
    assert!(!sessions.verify(1, token.as_bytes(), NOW));
    assert!(sessions.verify(1, second.as_bytes(), NOW));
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
    assert!(sessions.verify(1, kept.as_bytes(), NOW));
    assert!(!sessions.verify(1, ended.as_bytes(), NOW));
    // A token with no session keeps none.
    sessions.destroy_others(1, ended.as_bytes(), NOW).unwrap();
    assert_eq!(sessions.count(1, NOW), 0);
    sessions.destroy_all(2).unwrap();
    assert!(!sessions.verify(2, other.as_bytes(), NOW));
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
    assert!(!sessions.verify(3, b"x", NOW));
    std::fs::write(dir.path().join("3"), b"a:1:{s:1:\"x\";i:1;}").unwrap();
    assert!(!sessions.verify(3, b"x", NOW));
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
