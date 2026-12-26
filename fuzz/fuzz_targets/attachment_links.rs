// SPDX-License-Identifier: AGPL-3.0-or-later

//! The links to attachments of a post's content are fixed without panicking,
//! whatever the bytes: only a link by an attachment's ID is, and one that
//! already has the permalink is left as it is.

#![no_main]

use hyscribe_http::fuzzing::attachment_links;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let link = |id: u64| {
        assert!(id > 0);
        b"http://example.org/picture/".to_vec()
    };
    let home = "http://example.org";
    let plain = data.windows(15).any(|part| part == b"?attachment_id=");
    let fixed = attachment_links(data, home, &link);
    assert!(plain || fixed.is_none());
    // A link that could be fixed, before whatever the content holds.
    let start = b"<a href=\"http://example.org/?attachment_id=7\" rel=\"wp-att-7\">it</a>";
    let fixed = attachment_links(&[&start[..], data].concat(), home, &link).unwrap_or_default();
    assert!(fixed.starts_with(b"<a href=\"http://example.org/picture/\" rel=\"wp-att-7\">it</a>"));
});
