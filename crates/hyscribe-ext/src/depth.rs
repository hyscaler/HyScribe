// SPDX-License-Identifier: AGPL-3.0-or-later

//! How deep extensions' calls nest on a thread. Each instance has a Wasm
//! stack limit of its own, all of them taken from the one thread's stack,
//! whose overflow aborts the process.

use std::cell::Cell;

use crate::Fault;
use crate::host::STACK;

/// The most calls inside one another on a thread, over all extensions.
pub(crate) const DEPTH: usize = 8;

/// What the host may take between two calls: rendering the deepest content
/// fits 2 MiB, with 1 MiB to spare.
const BETWEEN: usize = 3 << 20;

/// The stack a thread that runs extensions needs.
pub const THREAD_STACK: usize = (DEPTH + 1) * (STACK + BETWEEN);

thread_local! {
    static RUNNING: Cell<usize> = const { Cell::new(0) };
}

/// A call running on this thread, until dropped.
pub(crate) struct Entered;

/// Counts a call on this thread, refused past [`DEPTH`].
pub(crate) fn enter() -> Result<Entered, Fault> {
    let running = RUNNING.get();
    if running >= DEPTH {
        let why = format!("extensions call one another more than {DEPTH} deep");
        return Err(Fault::Refused(why));
    }
    RUNNING.set(running + 1);
    Ok(Entered)
}

impl Drop for Entered {
    fn drop(&mut self) {
        RUNNING.set(RUNNING.get() - 1);
    }
}
