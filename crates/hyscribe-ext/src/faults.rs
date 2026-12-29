// SPDX-License-Identifier: AGPL-3.0-or-later

//! The fault record, `hyscribe/plugins/<slug>/faults.txt` (ADR 0022): the
//! last three counted faults and, when they came within ten minutes,
//! when the extension was disabled. Never in the database; a record that
//! does not read counts as disabled. Faults in the requests of those who
//! may not manage plugins disable nothing and are kept apart, in
//! `visitor-faults.txt`.

use std::fmt::Write as _;
use std::fs::{self, OpenOptions};
use std::io::{ErrorKind, Read, Write as _};
#[cfg(unix)]
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

/// The record's file name in the extension's folder.
pub const FILE: &str = "faults.txt";

/// The file a new record is written to before it is renamed over the old.
const NEW: &str = ".faults.txt.new";

/// The name of the faults of visitors' requests, beside it: a version
/// without them never reads it.
pub const VISITORS: &str = "visitor-faults.txt";

/// Its new contents until they take its place.
const NEW_VISITORS: &str = ".visitor-faults.txt.new";

/// The seconds between two writes of it, and two lines of the log about
/// it: visitors decide how often an extension faults in their requests.
pub(crate) const QUIET: u64 = 60;

/// Faults within [`WINDOW`] seconds that disable an extension.
pub const DISABLING: usize = 3;

/// Ten minutes, in seconds.
pub const WINDOW: u64 = 600;

/// The most of a file read, in bytes: a record of 4 lines is far less.
const MAX_BYTES: u64 = 4 << 10;

/// A hook name's largest size, in bytes.
const MAX_HOOK: usize = 255;

/// The kind of a counted fault.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// The guest's own trap: `unreachable`, a panic, a bad memory access.
    Trap,
    /// A call ran past its budget or the extension's for the request.
    Timeout,
    /// The instance asked for more memory than its limit.
    Memory,
}

impl Kind {
    /// Its name in the records.
    pub fn name(self) -> &'static str {
        match self {
            Kind::Trap => "trap",
            Kind::Timeout => "timeout",
            Kind::Memory => "memory",
        }
    }

    fn named(name: &str) -> Option<Kind> {
        match name {
            "trap" => Some(Kind::Trap),
            "timeout" => Some(Kind::Timeout),
            "memory" => Some(Kind::Memory),
            _ => None,
        }
    }
}

/// One counted fault: when, which kind, on which hook.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Counted {
    /// When the fault happened, in Unix seconds.
    pub at: u64,
    /// Its kind.
    pub kind: Kind,
    /// The WordPress hook name whose extension callback faulted.
    pub hook: String,
}

/// The record: the last faults, oldest first, and when it was disabled.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Record {
    faults: Vec<Counted>,
    disabled: Option<u64>,
}

impl Record {
    /// Reads a record as [`Record::text`] writes it; `None` for anything
    /// else, which the host takes as disabled.
    pub fn parse(bytes: &[u8]) -> Option<Record> {
        let text = std::str::from_utf8(bytes).ok()?.strip_suffix('\n')?;
        let mut record = Record::default();
        for line in text.split('\n') {
            let mut fields = line.split(' ');
            match (fields.next(), record.disabled) {
                (Some("fault"), None) => {
                    let at = seconds(fields.next()?)?;
                    let (kind, hook) = kind_and_hook(&mut fields)?;
                    let earlier = record.faults.last().map_or(0, |last| last.at);
                    (at >= earlier && record.faults.len() < DISABLING).then_some(())?;
                    record.faults.push(Counted { at, kind, hook });
                }
                (Some("disabled"), None) => record.disabled = Some(seconds(fields.next()?)?),
                _ => return None,
            }
            fields.next().is_none().then_some(())?;
        }
        let disabling = record.disabling();
        (!record.faults.is_empty() && disabling == record.disabled).then_some(record)
    }

    /// The record as its file holds it.
    pub fn text(&self) -> String {
        let mut text = String::new();
        for fault in &self.faults {
            let _ = writeln!(
                text,
                "fault {} {} {}",
                fault.at,
                fault.kind.name(),
                fault.hook
            );
        }
        if let Some(at) = self.disabled {
            let _ = writeln!(text, "disabled {at}");
        }
        text
    }

    /// Counts a fault, keeping the last three; true when it disables the
    /// extension. A clock that went back counts it at the last fault's time.
    pub fn count(&mut self, mut fault: Counted) -> bool {
        fault.at = self
            .faults
            .last()
            .map_or(fault.at, |last| last.at.max(fault.at));
        self.faults.push(fault);
        if self.faults.len() > DISABLING {
            self.faults.remove(0);
        }
        self.disabled = self.disabling();
        self.disabled.is_some()
    }

    /// When it was disabled, if it is.
    pub fn disabled(&self) -> Option<u64> {
        self.disabled
    }

    /// The faults it keeps, oldest first.
    pub fn faults(&self) -> &[Counted] {
        &self.faults
    }

    /// The time of the third fault, when it came within the window of the first.
    fn disabling(&self) -> Option<u64> {
        match self.faults.as_slice() {
            [first, _, third] if third.at - first.at <= WINDOW => Some(third.at),
            _ => None,
        }
    }
}

/// An integer of at most 20 digits, as the files the host keeps write one.
pub fn seconds(field: &str) -> Option<u64> {
    let digits =
        !field.is_empty() && field.len() <= 20 && field.bytes().all(|b| b.is_ascii_digit());
    digits.then(|| field.parse().ok()).flatten()
}

/// Printable ASCII without a space, at most 255 bytes.
fn hook_name(hook: &str) -> bool {
    !hook.is_empty() && hook.len() <= MAX_HOOK && hook.bytes().all(|b| b.is_ascii_graphic())
}

/// The kind and the hook of a line.
fn kind_and_hook<'a>(fields: &mut impl Iterator<Item = &'a str>) -> Option<(Kind, String)> {
    let kind = Kind::named(fields.next()?)?;
    let hook = fields.next().filter(|hook| hook_name(hook))?;
    Some((kind, hook.to_string()))
}

/// The faults in the requests of those who may not manage plugins: how
/// many, to the last write, and the last of them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Visitors {
    /// How many.
    pub count: u64,
    /// The last.
    pub last: Counted,
}

impl Visitors {
    /// Reads `visitors <count> <unix seconds> <kind> <hook>`, as strictly
    /// as [`Record::parse`].
    pub fn parse(bytes: &[u8]) -> Option<Visitors> {
        let line = std::str::from_utf8(bytes).ok()?.strip_suffix('\n')?;
        let (count, rest) = line.strip_prefix("visitors ")?.split_once(' ')?;
        let count = seconds(count).filter(|count| *count > 0)?;
        let mut fields = rest.split(' ');
        let at = fields.next().and_then(seconds)?;
        let (kind, hook) = kind_and_hook(&mut fields)?;
        let last = Counted { at, kind, hook };
        fields.next().is_none().then_some(Visitors { count, last })
    }

    /// The line [`Visitors::parse`] reads.
    pub fn text(&self) -> String {
        let Counted { at, kind, hook } = &self.last;
        format!("visitors {} {at} {} {hook}\n", self.count, kind.name())
    }
}

/// The faults of visitors' requests as the extension's lock holds them.
#[derive(Clone, Debug, Default)]
pub(crate) struct Tally {
    visitors: Option<Visitors>,
    /// When they were last written.
    written: Option<u64>,
    /// When the log was last told of a fault that does not count.
    told: Option<u64>,
}

impl Tally {
    /// What `folder` holds of them.
    pub(crate) fn read(folder: &Path) -> Tally {
        let visitors = visitors(folder);
        let written = visitors.as_ref().map(|visitors| visitors.last.at);
        Tally {
            visitors,
            written,
            told: None,
        }
    }

    /// Whether the log is told of a fault at `at` that does not count, once
    /// in [`QUIET`] seconds.
    pub(crate) fn tell(&mut self, at: u64) -> bool {
        let due = self.told.is_none_or(|told| told.abs_diff(at) >= QUIET);
        if due {
            self.told = Some(at);
        }
        due
    }

    /// Counts `last`; what to write, once in [`QUIET`] seconds.
    pub(crate) fn count(&mut self, last: Counted) -> Option<Visitors> {
        let at = last.at;
        let before = self.visitors.as_ref().map_or(0, |visitors| visitors.count);
        let count = before.saturating_add(1);
        let visitors = self.visitors.insert(Visitors { count, last });
        let due = self
            .written
            .is_none_or(|written| written.abs_diff(at) >= QUIET);
        due.then(|| {
            self.written = Some(at);
            visitors.clone()
        })
    }
}

/// The faults of visitors' requests `folder` holds: none for no file, or
/// one that does not read, as they decide nothing.
pub fn visitors(folder: &Path) -> Option<Visitors> {
    Visitors::parse(&contents(folder, VISITORS).ok()?)
}

/// Writes `visitors` as [`write`] writes a record.
pub(crate) fn write_visitors(folder: &Path, visitors: &Visitors) -> std::io::Result<()> {
    replace(folder, (VISITORS, NEW_VISITORS), &visitors.text())
}

/// At most [`MAX_BYTES`] of the file `name` of `folder`.
fn contents(folder: &Path, name: &str) -> std::io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    let file = fs::File::open(folder.join(name))?;
    file.take(MAX_BYTES).read_to_end(&mut bytes)?;
    Ok(bytes)
}

/// The record in `folder`: empty when there is no file, `None` when there
/// is one that does not read (or cannot be read), which counts as disabled.
pub fn read(folder: &Path) -> Option<Record> {
    match contents(folder, FILE) {
        Ok(bytes) => Record::parse(&bytes),
        Err(e) if e.kind() == ErrorKind::NotFound => Some(Record::default()),
        Err(_) => None,
    }
}

/// Writes `record` whole: a new file with mode `0600` in the same folder,
/// flushed and renamed over the old one, so a crash leaves one or the
/// other. The caller holds the extension's lock.
pub fn write(folder: &Path, record: &Record) -> std::io::Result<()> {
    replace(folder, (FILE, NEW), &record.text())
}

/// Writes `text` as the file `name`, through `new` beside it.
fn replace(folder: &Path, (name, new): (&str, &str), text: &str) -> std::io::Result<()> {
    let new = folder.join(new);
    // Made new: whatever an interrupted write left, a link in particular,
    // is removed, never written through. If it cannot go, making it fails.
    let _ = fs::remove_file(&new);
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    options.mode(0o600);
    let written = options.open(&new).and_then(|mut file| {
        let written = file.write_all(text.as_bytes());
        written.and_then(|()| file.sync_all())
    });
    written.and_then(|()| fs::rename(&new, folder.join(name)))
}

/// Re-enabling from the Plugins screen: the record is deleted, with the
/// faults of visitors' requests.
pub fn clear(folder: &Path) -> std::io::Result<()> {
    let gone = |name| match fs::remove_file(folder.join(name)) {
        Err(e) if e.kind() != ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    };
    gone(VISITORS).and_then(|()| gone(FILE))
}

#[cfg(test)]
mod tests;
