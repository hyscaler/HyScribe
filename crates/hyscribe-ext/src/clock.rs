// SPDX-License-Identifier: AGPL-3.0-or-later

//! The clocks a budget reads (ADR 0022's 2026-11-30 amendment): the time
//! the calling thread ran, which a busy machine does not stretch, and wall
//! time, which bounds a call whose thread is kept waiting.

use std::ops::AddAssign;
use std::sync::Arc;
use std::thread::{self, ThreadId};
use std::time::{Duration, Instant};

/// Two measures of one span: the time the thread ran, and wall time.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Times {
    pub(crate) ran: Duration,
    pub(crate) wall: Duration,
}

impl Times {
    /// What is left of each after `spent`, never less than nothing.
    pub(crate) fn less(self, spent: Times) -> Times {
        Times {
            ran: self.ran.saturating_sub(spent.ran),
            wall: self.wall.saturating_sub(spent.wall),
        }
    }

    /// The smaller of each.
    pub(crate) fn min(self, other: Times) -> Times {
        Times {
            ran: self.ran.min(other.ran),
            wall: self.wall.min(other.wall),
        }
    }
}

impl AddAssign for Times {
    fn add_assign(&mut self, more: Times) {
        self.ran += more.ran;
        self.wall += more.wall;
    }
}

/// Both clocks, each from a fixed start.
pub(crate) trait Clock: Send + Sync {
    /// Wall time: cheap to read.
    fn wall(&self) -> Duration;
    /// The time the calling thread ran: a system call.
    fn ran(&self) -> Duration;
}

/// The machine's clocks.
struct Machine(Instant);

impl Clock for Machine {
    fn wall(&self) -> Duration {
        self.0.elapsed()
    }

    /// The thread's CPU time, the kernel's work for it included.
    #[cfg(unix)]
    fn ran(&self) -> Duration {
        let at = rustix::time::clock_gettime(rustix::time::ClockId::ThreadCPUTime);
        let seconds = Duration::from_secs(u64::try_from(at.tv_sec).unwrap_or_default());
        seconds + Duration::from_nanos(u64::try_from(at.tv_nsec).unwrap_or_default())
    }

    /// Windows counts a thread's time in scheduler ticks of about 16 ms, too
    /// coarse for a 50 ms budget: wall time stands in, as before the amendment.
    #[cfg(not(unix))]
    fn ran(&self) -> Duration {
        self.wall()
    }
}

pub(crate) fn machine() -> Arc<dyn Clock> {
    Arc::new(Machine(Instant::now()))
}

/// A span no longer than this is counted as run in full, and a reading no
/// older serves again: the CPU clock costs a system call, more than most calls.
pub(crate) const FINE: Duration = Duration::from_micros(50);

/// What the guest's own spans of a call used, counted as the call runs.
/// Never less than the thread ran in them, and at most [`FINE`] more a span.
pub(crate) struct Meter {
    clock: Arc<dyn Clock>,
    /// Wall time when the call began.
    began: Duration,
    /// Wall time when the guest last took over from the host.
    resumed: Duration,
    /// The last reading of the CPU clock: its thread, the wall time, the reading.
    read: (ThreadId, Duration, Duration),
    used: Times,
}

impl Meter {
    pub(crate) fn new(clock: &Arc<dyn Clock>) -> Meter {
        let now = clock.wall();
        Meter {
            clock: clock.clone(),
            began: now,
            resumed: now,
            read: (thread::current().id(), now, clock.ran()),
            used: Times::default(),
        }
    }

    /// A call begins, the guest running.
    pub(crate) fn begin(&mut self) {
        let now = self.clock.wall();
        (self.began, self.used) = (now, Times::default());
        self.resume(now);
    }

    /// The guest calls the host, whose time is not the call's.
    pub(crate) fn host_entered(&mut self) {
        self.pause(self.clock.wall());
    }

    /// The host answers, the guest running again.
    pub(crate) fn host_left(&mut self) {
        self.resume(self.clock.wall());
    }

    /// What the call used so far, and the wall time since it began with
    /// its host calls. Read while the guest runs.
    pub(crate) fn check(&mut self) -> (Times, Duration) {
        let now = self.clock.wall();
        self.pause(now);
        self.resume(now);
        (self.used, now.saturating_sub(self.began))
    }

    /// Wall time now, on the clock the call is measured by.
    pub(crate) fn wall(&self) -> Duration {
        self.clock.wall()
    }

    /// Counts `spent`, the database's time on a statement of the guest's
    /// (ADR 0025), as time the call used.
    pub(crate) fn charge(&mut self, spent: Duration) {
        self.used += Times {
            ran: spent,
            wall: spent,
        };
    }

    /// What the call used so far, read in a host call.
    pub(crate) fn used(&self) -> Times {
        self.used
    }

    /// The call ends: what it used.
    pub(crate) fn finish(&mut self) -> Times {
        self.pause(self.clock.wall());
        self.used
    }

    /// The guest runs from `now`. Its span is measured from a reading of
    /// this thread's CPU clock, the last one while it is fresh.
    fn resume(&mut self, now: Duration) {
        let (of, at, _) = self.read;
        let thread = thread::current().id();
        if of != thread || now.saturating_sub(at) > FINE {
            self.read = (thread, now, self.clock.ran());
        }
        self.resumed = now;
    }

    /// The guest's span ends at `now`: a fine one is counted as run in
    /// full, a longer one as the thread ran since the last reading.
    fn pause(&mut self, now: Duration) {
        let wall = now.saturating_sub(self.resumed);
        let mut ran = wall;
        if wall > FINE {
            let (thread, _, before) = self.read;
            let reading = self.clock.ran();
            ran = reading.saturating_sub(before).min(wall);
            self.read = (thread, now, reading);
        }
        self.used += Times { ran, wall };
    }
}

#[cfg(test)]
mod tests;
