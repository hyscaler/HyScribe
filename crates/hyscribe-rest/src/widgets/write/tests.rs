// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;

/// `wp_parse_widget_id()`: a number follows a class and a hyphen, in digits.
#[test]
fn a_widget_id_is_a_class_and_a_number() {
    for (id, base, number) in [
        ("text-2", "text", Some(2)),
        ("recent-posts-12", "recent-posts", Some(12)),
        ("text", "text", None),
        ("-2", "-2", None),
        ("text-+2", "text-+2", None),
        ("text-x", "text-x", None),
    ] {
        assert_eq!(parsed(id.as_bytes()), (base.to_string(), number), "{id}");
    }
}
