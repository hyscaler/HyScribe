// SPDX-License-Identifier: AGPL-3.0-or-later

//! `wp_mail()`'s headers string: never a panic, a stray CR or a NUL
//! refuses it, and nothing it keeps holds a CR, LF or NUL, so no value can
//! start a header of its own. An extension's `List-Unsubscribe` holds at most
//! four bracketed https or mailto addresses of printable ASCII, and only an
//! extension's message has one.

#![no_main]

use hyscribe_mail::{breaks_line, parse_headers};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Some(headers) = parse_headers(data, true) else {
        // A CR ends a line only before an LF, so the last line keeps its own.
        let lines: Vec<&[u8]> = data.split(|&b| b == b'\n').collect();
        let stray = lines.iter().enumerate().any(|(at, line)| {
            let line = match at + 1 < lines.len() {
                true => line.strip_suffix(b"\r").unwrap_or(line),
                false => line,
            };
            line.iter().any(|&b| b == b'\r' || b == 0)
        });
        assert!(stray);
        return;
    };
    let kept = [
        &headers.from_name,
        &headers.from_email,
        &headers.content_type,
        &headers.charset,
    ];
    for value in kept
        .into_iter()
        .flatten()
        .chain(&headers.reply_to)
        .chain(&headers.dropped)
    {
        assert!(!breaks_line(value));
    }
    if let Some(unsubscribe) = &headers.unsubscribe {
        let list = &unsubscribe.addresses;
        let addresses: Vec<&str> = list.split(", ").collect();
        assert!(addresses.len() <= 4);
        let mut https = 0;
        for address in addresses {
            let bare = address
                .strip_prefix('<')
                .and_then(|a| a.strip_suffix('>'))
                .unwrap();
            assert!(bare.len() <= 900);
            assert!(
                bare.bytes()
                    .all(|b| b.is_ascii_graphic() && !b"<>\"\\".contains(&b))
            );
            let bare = bare.to_ascii_lowercase();
            assert!(bare.starts_with("https://") || bare.starts_with("mailto:"));
            assert!(
                !["%0a", "%0d", "%00"]
                    .iter()
                    .any(|hidden| bare.contains(hidden))
            );
            https += usize::from(bare.starts_with("https://"));
        }
        assert!(!unsubscribe.one_click || https == 1);
        // What is kept reads back as itself.
        let again = parse_headers(format!("List-Unsubscribe: {list}").as_bytes(), true).unwrap();
        assert_eq!(again.unsubscribe.unwrap().addresses, *list);
    }
    let site = parse_headers(data, false).unwrap();
    assert!(site.unsubscribe.is_none());
});
