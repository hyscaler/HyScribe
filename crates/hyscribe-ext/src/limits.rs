// SPDX-License-Identifier: AGPL-3.0-or-later

//! The bounds an extension runs in (ADR 0022): the defaults, or what its
//! manifest's `[limits]` asks for, never past the host's fixed ceiling.

use std::time::Duration;

use crate::clock::Times;

/// The time a call runs, the time an extension runs in one request, an
/// instance's linear memory, and the rows and bytes a database statement
/// answers (ADR 0025). Made only by [`Limits::default`] or [`Limits::asked`], so
/// no extension runs past the ceiling.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    pub(crate) call_ms: u64,
    pub(crate) request_ms: u64,
    pub(crate) memory_mib: u64,
    pub(crate) db_rows: u64,
    pub(crate) db_mib: u64,
}

/// What an extension gets unless its manifest asks for more.
pub const DEFAULT: Limits = Limits {
    call_ms: 50,
    request_ms: 250,
    memory_mib: 16,
    db_rows: 10_000,
    db_mib: 8,
};

/// The most a manifest may ask for: a constant of the host, not a setting.
pub(crate) const CEILING: Limits = Limits {
    call_ms: 500,
    request_ms: 2_000,
    memory_mib: 64,
    db_rows: 100_000,
    db_mib: 32,
};

/// What a cron event of an extension granted `[hooks] background` may run
/// for, a call or the whole event: a constant of the host, never raised by
/// `[limits]`, and the time WooCommerce's Action Scheduler gives a batch.
pub(crate) const BACKGROUND: Duration = Duration::from_secs(30);

/// The wall time that ends a background event whose own time was not
/// counted: twice [`BACKGROUND`].
pub(crate) const BACKGROUND_WALL: Duration = Duration::from_secs(60);

/// Wall time bounds a budget at this many times it, so a call a busy
/// machine keeps waiting ends too: a constant of the host, not a setting.
pub(crate) const BACKSTOP: u32 = 10;

/// What a guest takes in and parses in a default call's 50 ms, with half of
/// them to spare on the machines measured.
const READ: u64 = 8 << 20;

/// A budget of `ran` with its wall time ceiling.
pub(crate) fn bounded(ran: Duration) -> Times {
    Times {
        ran,
        wall: ran * BACKSTOP,
    }
}

impl Default for Limits {
    fn default() -> Self {
        DEFAULT
    }
}

impl Limits {
    /// The manifest's `[limits]` entries: each an integer from its default
    /// to its ceiling, one left out keeping its default. Anything else
    /// refuses the package, with the reason; nothing is clamped.
    pub fn asked(entries: &[(&str, i64)]) -> Result<Limits, String> {
        entries
            .iter()
            .try_fold(DEFAULT, |mut limits, &(key, value)| {
                let (field, low, high) = match key {
                    "call_ms" => (&mut limits.call_ms, DEFAULT.call_ms, CEILING.call_ms),
                    "request_ms" => (
                        &mut limits.request_ms,
                        DEFAULT.request_ms,
                        CEILING.request_ms,
                    ),
                    "memory_mib" => (
                        &mut limits.memory_mib,
                        DEFAULT.memory_mib,
                        CEILING.memory_mib,
                    ),
                    "db_rows" => (&mut limits.db_rows, DEFAULT.db_rows, CEILING.db_rows),
                    "db_mib" => (&mut limits.db_mib, DEFAULT.db_mib, CEILING.db_mib),
                    _ => return Err(format!("[limits] has no key {key}")),
                };
                match u64::try_from(value) {
                    Ok(value) if (low..=high).contains(&value) => {
                        *field = value;
                        Ok(limits)
                    }
                    _ => Err(format!("[limits] {key} must be from {low} to {high}")),
                }
            })
    }

    /// The time one call into an extension may run (`call_ms`).
    pub fn call(&self) -> Duration {
        Duration::from_millis(self.call_ms)
    }

    /// The time all of an extension's calls in one request may run (`request_ms`).
    pub fn request(&self) -> Duration {
        Duration::from_millis(self.request_ms)
    }

    /// The WebAssembly linear memory an instance may grow to (`memory_mib`), in bytes.
    pub fn memory(&self) -> usize {
        usize::try_from(self.memory_mib << 20).unwrap_or(usize::MAX)
    }

    /// What one value the host hands over may take of the guest: half its
    /// memory, and no more than it reads in a call's time.
    pub(crate) fn room(&self) -> usize {
        let time = self.call_ms * READ / DEFAULT.call_ms;
        usize::try_from(time).map_or(usize::MAX, |time| time.min(self.memory() / 2))
    }

    /// The rows a database statement may answer (`db_rows`).
    pub fn db_rows(&self) -> usize {
        usize::try_from(self.db_rows).unwrap_or(usize::MAX)
    }

    /// The bytes of a database statement's values (`db_mib`).
    pub fn db_bytes(&self) -> usize {
        usize::try_from(self.db_mib << 20).unwrap_or(usize::MAX)
    }
}

#[cfg(test)]
mod tests;
