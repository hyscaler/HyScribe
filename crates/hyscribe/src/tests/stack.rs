// SPDX-License-Identifier: AGPL-3.0-or-later

//! The threads extensions run on: requests, admin screens and REST routes
//! on a runtime's workers and blocking threads, commands on the first one.

use super::*;

const FRAME: usize = 64 << 10;

/// Uses `frames` of 64 KiB of the thread's stack, or aborts the process.
fn fill(frames: usize) -> usize {
    let frame = std::hint::black_box([1_u8; FRAME]);
    let below = if frames > 1 { fill(frames - 1) } else { 0 };
    below + usize::from(std::hint::black_box(&frame)[frames % FRAME])
}

#[test]
fn a_runtimes_threads_hold_nested_extensions() {
    // All but 2 MiB: an unoptimized frame is larger than its array.
    let frames = (THREAD_STACK - (2 << 20)) / (2 * FRAME);
    let runtime = runtime().unwrap();
    let filled = runtime.block_on(async move {
        let worker = tokio::spawn(async move { fill(frames) });
        let blocking = tokio::task::spawn_blocking(move || fill(frames));
        (worker.await.unwrap(), blocking.await.unwrap())
    });
    assert_eq!(filled, (frames, frames));
}
