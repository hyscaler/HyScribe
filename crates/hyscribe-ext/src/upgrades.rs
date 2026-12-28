// SPDX-License-Identifier: AGPL-3.0-or-later

//! The last failed `upgrade` of an extension (ADR 0025),
//! `hyscribe/plugins/<slug>/upgrade-failed.txt`: the Plugins screen says
//! why it failed, and the next attempt waits. One that does not read counts
//! as none, so the upgrade is tried and writes it anew.

use std::io::ErrorKind;
use std::path::Path;

use crate::faults::seconds;
use crate::installed::{read_at_most, replace};
use crate::manifest;

/// The record's file name in the extension's folder.
pub const FILE: &str = "upgrade-failed.txt";

/// The longest reason kept, in characters.
pub const MAX_REASON: usize = 1000;

/// The most of a file read, in bytes: a record is less.
const MAX_BYTES: u64 = 8 << 10;

/// The wait after the first failure, doubled at each one after it, and the
/// longest, in seconds.
const WAIT: u64 = 300;
const LONGEST: u64 = 24 * 60 * 60;

/// A failed `upgrade`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failed {
    /// The version whose `upgrade` failed.
    pub version: String,
    /// How many times in a row.
    pub times: u64,
    /// When it last did, in Unix seconds.
    pub at: u64,
    /// Why, on one line.
    pub reason: String,
}

/// `why` on one line, within [`MAX_REASON`] characters.
pub fn reason(why: &str) -> String {
    let kept = why.chars().take(MAX_REASON);
    kept.map(|c| if c.is_control() { ' ' } else { c }).collect()
}

impl Failed {
    /// The failure at `at` of the `upgrade` to `version`, after `before`.
    pub(crate) fn after(before: Option<&Failed>, version: &str, why: &str, at: u64) -> Failed {
        let same = before.filter(|before| before.version == version);
        Failed {
            version: version.into(),
            times: same.map_or(1, |before| before.times.saturating_add(1)),
            at,
            reason: reason(why),
        }
    }

    /// Reads `failed <version> <times> <unix seconds> <reason>`, as
    /// [`Failed::text`] writes it.
    pub fn parse(bytes: &[u8]) -> Option<Failed> {
        let line = std::str::from_utf8(bytes).ok()?.strip_suffix('\n')?;
        let mut fields = line.strip_prefix("failed ")?.splitn(4, ' ');
        let version = fields.next().filter(|version| manifest::version(version))?;
        let times = seconds(fields.next()?).filter(|times| *times > 0)?;
        let at = seconds(fields.next()?)?;
        let why = fields.next()?;
        (reason(why) == why).then(|| Failed {
            version: version.into(),
            times,
            at,
            reason: why.into(),
        })
    }

    /// The line [`Failed::parse`] reads.
    pub fn text(&self) -> String {
        let Failed {
            version,
            times,
            at,
            reason,
        } = self;
        format!("failed {version} {times} {at} {reason}\n")
    }

    /// The seconds the next attempt waits.
    fn wait(&self) -> u64 {
        let doubled = self.times.saturating_sub(1).min(16);
        (WAIT << doubled).min(LONGEST)
    }

    /// When the next attempt is due.
    pub fn due(&self) -> u64 {
        self.at.saturating_add(self.wait())
    }

    /// Whether the next attempt still waits at `now`; a clock that went back
    /// past the failure keeps nothing waiting.
    pub(crate) fn waits(&self, now: u64) -> bool {
        (self.at..self.due()).contains(&now)
    }
}

/// The failure `folder` holds.
pub(crate) fn read(folder: &Path) -> Option<Failed> {
    Failed::parse(&read_at_most(&folder.join(FILE), MAX_BYTES).ok()?)
}

/// Writes `failed` whole and renamed into place.
pub(crate) fn write(folder: &Path, failed: &Failed) -> std::io::Result<()> {
    replace(&folder.join(FILE), failed.text().as_bytes())
}

/// Takes the record away, so that the next request tries again.
pub(crate) fn clear(folder: &Path) -> std::io::Result<()> {
    match std::fs::remove_file(folder.join(FILE)) {
        Err(e) if e.kind() != ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests;
