// SPDX-License-Identifier: AGPL-3.0-or-later

//! The clocks a budget reads (ADR 0022's 2026-11-30 amendment): the time
//! the calling thread ran, which a busy machine does not stretch, and wall
//! time, which bounds a call whose thread is kept waiting.

use std::ops::AddAssign;
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::{self, ThreadId};
use std::time::{Duration, Instant};

/// Two measures of one span: the time the thread ran, and wall time.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd)]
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

    /// At least `more` past `used` on both clocks.
    pub(crate) fn allow(self, used: Times, more: Duration) -> Times {
        Times {
            ran: self.ran.max(used.ran.saturating_add(more)),
            wall: self.wall.max(used.wall.saturating_add(more)),
        }
    }
}

impl AddAssign for Times {
    fn add_assign(&mut self, more: Times) {
        self.ran += more.ran;
        self.wall += more.wall;
    }
}

/// What an extension's calls used in a request, those still running
/// included up to their last host call.
#[derive(Clone, Default)]
pub(crate) struct Spent(Arc<Mutex<Times>>);

impl Spent {
    pub(crate) fn so_far(&self) -> Times {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn add(&self, more: Times) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) += more;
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

/// Whether Rosetta runs this Intel build on Apple silicon, whose processor
/// then names itself `VirtualApple`.
#[cfg(all(target_os = "macos", target_arch = "x86_64"))]
pub(crate) static TRANSLATED: std::sync::LazyLock<bool> = std::sync::LazyLock::new(|| {
    let brand = (0x8000_0002..=0x8000_0004).map(std::arch::x86_64::__cpuid);
    let brand = brand.flat_map(|part| [part.eax, part.ebx, part.ecx, part.edx]);
    brand
        .flat_map(u32::to_le_bytes)
        .take(12)
        .eq(*b"VirtualApple")
});

impl Clock for Machine {
    fn wall(&self) -> Duration {
        self.0.elapsed()
    }

    /// The thread's CPU time, the kernel's work for it included.
    #[cfg(unix)]
    fn ran(&self) -> Duration {
        // Under Rosetta the clock reads 41.7 times too low, so that a call
        // that never ends counted as one kept waiting: wall time stands in.
        #[cfg(all(target_os = "macos", target_arch = "x86_64"))]
        if *TRANSLATED {
            return self.wall();
        }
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
    /// The part of `used` that `spent` holds.
    told: Times,
    spent: Spent,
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
            told: Times::default(),
            spent: Spent::default(),
        }
    }

    /// Adds what the calls use to `spent` from here on.
    pub(crate) fn adds_to(&mut self, spent: Spent) {
        self.spent = spent;
    }

    /// What `spent` holds: this call's time and that of the extension's others.
    pub(crate) fn spent(&self) -> Times {
        self.spent.so_far()
    }

    fn tell(&mut self) {
        self.spent.add(self.used.less(self.told));
        self.told = self.used;
    }

    /// A call begins, the guest running.
    pub(crate) fn begin(&mut self) {
        let now = self.clock.wall();
        (self.began, self.used, self.told) = (now, Times::default(), Times::default());
        self.resume(now);
    }

    /// The guest calls the host, whose time is not the call's.
    pub(crate) fn host_entered(&mut self) {
        self.pause(self.clock.wall());
        self.tell();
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
        self.tell();
        self.resume(now);
        (self.used, now.saturating_sub(self.began))
    }

    /// Wall time now, on the clock the call is measured by.
    pub(crate) fn wall(&self) -> Duration {
        self.clock.wall()
    }

    /// Wall time since entry, including waits inside the host.
    pub(crate) fn elapsed(&self) -> Duration {
        self.wall().saturating_sub(self.began)
    }

    /// Both clocks now.
    pub(crate) fn now(&self) -> Times {
        Times {
            ran: self.clock.ran(),
            wall: self.clock.wall(),
        }
    }

    /// Counts `spent`, the host's work for the guest, as time the call used.
    pub(crate) fn charge(&mut self, spent: Times) {
        self.used += spent;
        self.tell();
    }

    /// What the call used so far, read in a host call.
    pub(crate) fn used(&self) -> Times {
        self.used
    }

    /// The call ends: what it used.
    pub(crate) fn finish(&mut self) -> Times {
        self.pause(self.clock.wall());
        self.tell();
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
