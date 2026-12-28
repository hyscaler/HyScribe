// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;

/// A preview of the most bytes is answered, one byte more is refused.
#[test]
fn a_preview_is_bounded() {
    let answered = |size: usize| previewed(vec![b'a'; size]).map(|_| ());
    assert_eq!(MOST_PREVIEW, 8 * 1024 * 1024);
    assert!(answered(MOST_PREVIEW).is_ok());
    let refused = answered(MOST_PREVIEW + 1).unwrap_err();
    assert_eq!(refused.code, "rest_widget_preview_large");
}
