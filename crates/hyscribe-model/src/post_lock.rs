// SPDX-License-Identifier: AGPL-3.0-or-later

//! The two fields of _edit_lock as wp_check_post_lock() reads them.

use hyscribe_phpser::{Value, is_empty_string};

/// The time stays a string until PHP compares it with the cutoff.
pub struct PostLock<'a> {
    time: &'a [u8],
    /// Only an absent second field falls back to _edit_last.
    pub holder: Option<u64>,
}

impl<'a> PostLock<'a> {
    /// An empty lock has no holder, even with a last editor.
    pub fn read(lock: &'a [u8]) -> Option<Self> {
        if is_empty_string(lock) {
            return None;
        }
        let mut parts = lock.split(|&b| b == b':');
        Some(Self {
            time: parts.next().unwrap_or_default(),
            holder: parts.next().map(user_id),
        })
    }

    /// PHP 8 compares a numeric string as a number, any other string
    /// against the decimal spelling of the integer.
    pub fn fresh(&self, now: i64, window: i64) -> bool {
        if is_empty_string(self.time) {
            return false;
        }
        let cutoff = now.saturating_sub(window);
        let time = Value::String(self.time.to_vec());
        if time.is_numeric() {
            time.to_float() > cutoff as f64
        } else {
            self.time > cutoff.to_string().as_bytes()
        }
    }
}

/// The integer cast of the holder or last editor. Negative IDs have no user.
pub fn user_id(field: &[u8]) -> u64 {
    u64::try_from(Value::String(field.to_vec()).to_int()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lock_expires_at_the_cutoff() {
        let fresh = |s: &[u8]| PostLock::read(s).unwrap().fresh(110, 10);
        assert!(!fresh(b"99:1"));
        assert!(!fresh(b"100:1"));
        assert!(fresh(b"100.1:1"));
        assert!(fresh(b"9x:1"));
        assert!(!fresh(b"099x:1"));
        assert!(!PostLock::read(b"0:9").unwrap().fresh(10, 11));
        assert!(PostLock::read(b"1:9").unwrap().fresh(10, i64::MAX));
        assert_eq!(PostLock::read(b"1:-1").unwrap().holder, Some(0));
        assert_eq!(PostLock::read(b"1:").unwrap().holder, Some(0));
        assert_eq!(PostLock::read(b"1").unwrap().holder, None);
        assert_eq!(PostLock::read(b"1:02:3").unwrap().holder, Some(2));
        assert!(PostLock::read(b"").is_none());
        assert!(PostLock::read(b"0").is_none());
    }
}
