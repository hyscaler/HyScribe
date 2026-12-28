// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;

const FIRST: Global = Global {
    post: Some(1),
    in_the_loop: true,
    in_the_content: false,
};
const SECOND: Global = Global {
    post: Some(2),
    in_the_loop: false,
    in_the_content: true,
};

/// A rendering publishes its global post while it runs, an inner one
/// over it, and the outer comes back after each.
#[test]
fn publishing_nests_and_restores() {
    assert_eq!(global(), None);
    let seen = publishing(FIRST, || {
        let inner = publishing(SECOND, global);
        (global(), inner)
    });
    assert_eq!(seen, (Some(FIRST), Some(SECOND)));
    assert_eq!(global(), None);
}

/// A post shown outside a rendering is the global one, not in the loop.
#[test]
fn a_shown_post_is_the_global_one() {
    let shown = Global {
        post: Some(3),
        ..Global::default()
    };
    assert_eq!(with_post(3, global), Some(shown));
}

/// Inside [`kept`] a rendering publishes nothing, and what was published
/// stays; after it, renderings publish again.
#[test]
fn kept_keeps_the_outer_global() {
    let seen = publishing(FIRST, || kept(|| publishing(SECOND, global)));
    assert_eq!(seen, Some(FIRST));
    assert_eq!(kept(|| publishing(SECOND, global)), None);
    assert_eq!(publishing(SECOND, global), Some(SECOND));
}

/// A panicking rendering leaves nothing published on its thread.
#[test]
fn a_panic_restores() {
    let caught = std::panic::catch_unwind(|| publishing(FIRST, || kept(|| panic!("render"))));
    assert!(caught.is_err());
    assert_eq!(global(), None);
    assert_eq!(publishing(SECOND, global), Some(SECOND));
}
