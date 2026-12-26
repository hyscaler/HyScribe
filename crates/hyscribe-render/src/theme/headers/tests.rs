// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;

/// `get_file_data()`: the first line naming the header, after `<?php` or
/// comment marks, without regard to case, up to a comment's close, and
/// nothing for a missing, empty or `0` value.
#[test]
fn headers_are_read_as_get_file_data_reads_them() {
    let css = b"/*\r Theme Name: Kite */\n\t* version: 1.0 ?> rest\n  <?PHP Author: Ann\n@#Tags: a\x0c*/\nDescription:\nTemplate:0\nRequires PHP: 0\nText Domain: \x0b\x00 x \t\n";
    let read = |name| String::from_utf8(file_data(css, name)).unwrap();
    assert_eq!(read("Theme Name"), "Kite");
    assert_eq!(read("Version"), "1.0");
    assert_eq!(read("Author"), "Ann");
    assert_eq!(read("Tags"), "a");
    assert_eq!(read("Description"), "");
    assert_eq!(read("Template"), "");
    // ` 0` is a value PHP takes as true.
    assert_eq!(read("Requires PHP"), "0");
    assert_eq!(read("Text Domain"), "x");
    assert_eq!(read("Author URI"), "");
    // A key that is longer than the line, or not followed by a colon.
    assert_eq!(file_data(b"Theme", "Theme Name"), b"");
    assert_eq!(file_data(b"Theme Name x", "Theme Name"), b"");
    assert_eq!(file_data(b"<?ph", "Theme Name"), b"");
    assert_eq!(file_data(b"Theme Name:  */", "Theme Name"), b"");
    // Only the first 8 KiB are read.
    let mut long = vec![b' '; HEADER_BYTES];
    long.extend_from_slice(b"\nVersion: 2");
    assert_eq!(file_data(&long, "Version"), b"");
    let mut near = vec![b' '; 8 * 1024 - 16];
    near.extend_from_slice(b"\nVersion: 2");
    assert_eq!(file_data(&near, "Version"), b"2");
}
