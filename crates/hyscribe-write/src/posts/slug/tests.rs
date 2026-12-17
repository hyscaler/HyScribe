// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;

#[test]
fn page_numbers_are_reserved() {
    assert!(paged(b"page2"));
    assert!(paged(b"2"));
    assert!(!paged(b"page"));
    assert!(!paged(b"p2"));
    assert!(!paged(b"2a"));
}
