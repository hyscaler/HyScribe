// SPDX-License-Identifier: AGPL-3.0-or-later

//! The global `$post` and `in_the_loop()` as a block template, a feed or a
//! REST request's rendering has them while an extension's callback runs:
//! what its `context` calls answer (SDK 0.6).

use std::cell::Cell;

/// `get_the_ID()`'s post, none for `false`, `in_the_loop()` and whether
/// the `the_content` filter is running.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Global {
    /// The global post.
    pub post: Option<u64>,
    /// `in_the_loop()`.
    pub in_the_loop: bool,
    /// `doing_filter( 'the_content' )`.
    pub in_the_content: bool,
}

thread_local! {
    /// What is published, and whether a rendering publishes nothing.
    static GLOBAL: Cell<(Option<Global>, bool)> = const { Cell::new((None, false)) };
}

/// The global post and loop a rendering on this thread published, if any.
pub fn global() -> Option<Global> {
    GLOBAL.with(|global| global.get().0)
}

/// Puts the outer state back, also when the rendering panics.
struct Restore((Option<Global>, bool));

impl Drop for Restore {
    fn drop(&mut self) {
        GLOBAL.with(|cell| cell.set(self.0));
    }
}

/// Runs `run` with `global` published, unless [`kept`] runs it.
pub fn publishing<R>(global: Global, run: impl FnOnce() -> R) -> R {
    let outer = GLOBAL.with(Cell::get);
    if outer.1 {
        return run();
    }
    let _restore = Restore(outer);
    GLOBAL.with(|cell| cell.set((Some(global), false)));
    run()
}

/// Runs `run` with `post` the global one outside the loop, as the REST API
/// and the admin's screens set it for the post they show.
pub fn with_post<R>(post: u64, run: impl FnOnce() -> R) -> R {
    let global = Global {
        post: Some(post),
        ..Global::default()
    };
    publishing(global, run)
}

/// Runs `run` with what is published kept, as an extension's own
/// `apply_filters( 'the_content' )` leaves PHP's global post.
pub fn kept<R>(run: impl FnOnce() -> R) -> R {
    let outer = GLOBAL.with(Cell::get);
    let _restore = Restore(outer);
    GLOBAL.with(|cell| cell.set((outer.0, true)));
    run()
}

#[cfg(test)]
mod tests;
