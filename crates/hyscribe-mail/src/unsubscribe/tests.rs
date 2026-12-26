// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;

const POST: Option<&[u8]> = Some(b"List-Unsubscribe=One-Click");

/// What is kept of a `List-Unsubscribe` header alone.
fn kept(list: &str) -> Option<String> {
    let (kept, dropped) = read(Some(list.as_bytes()), None);
    assert_eq!(kept.is_none(), dropped == ["List-Unsubscribe"], "{list}");
    kept.map(|kept| kept.addresses)
}

#[test]
fn https_and_mailto_addresses_are_kept() {
    for list in [
        "<https://example.test>",
        "<HTTPS://a-1.example.test:8443/u/~x?t=a%2Bb%20c&l=[1]#top>",
        "<https://example.test?u=1>",
        "<https://example.test#u>",
        "<https://example.test/u?ids=1,2>",
        "<mailto:leave@example.test>",
        "<MailTo:a+b@example.test,c@example.test?subject=leave%20me>",
        "<https://a.test>, <https://b.test>, <mailto:c@d.test>, <mailto:e@f.test>",
    ] {
        assert_eq!(kept(list).as_deref(), Some(list));
    }
    // Written again with one comma and one space between the addresses.
    assert_eq!(
        kept("<https://a.test>\t , \t<mailto:b@c.test>").as_deref(),
        Some("<https://a.test>, <mailto:b@c.test>")
    );
    assert_eq!(
        kept("<https://a.test>,<https://b.test>").as_deref(),
        Some("<https://a.test>, <https://b.test>")
    );
}

#[test]
fn anything_else_is_dropped() {
    for list in [
        "",
        "https://example.test/u",
        "<https://example.test/u",
        "<>",
        "<example.test>",
        // Text, a comment or an empty place beside the addresses.
        "Leave: <https://example.test>",
        "<https://example.test> (leave)",
        "<https://example.test>,",
        "<https://example.test>,, <https://b.test>",
        "<https://example.test> <https://b.test>",
        "<https://a.test>, nothing",
        // Other schemes, plain http among them.
        "<http://example.test/u>",
        "<javascript:alert(1)>",
        "<ftp://example.test/u>",
        "<https://a.test>, <http://b.test>",
        // Without a host, or with a login.
        "<https:>",
        "<https:example.test>",
        "<https:///u>",
        "<https://:443/>",
        "<https://-a.test/>",
        "<https://a_b.test/>",
        "<https://a.test:80a/>",
        "<https://me@example.test/>",
        "<https://me:pw@example.test/>",
        "<https://[::1]/>",
        // Without a mailbox.
        "<mailto:>",
        "<mailto:nobody>",
        "<mailto:@example.test>",
        "<mailto:leave@>",
        "<mailto:?to=leave@example.test>",
        // Characters no address holds as they are.
        "<https://example.test/a b>",
        "<https://example.test/\t>",
        "<https://example.test/<b>",
        "<https://example.test/\"b\">",
        "<https://example.test/\\>",
        "<https://example.test/{b}>",
        "<https://example.test/\x7f>",
        "<https://example.test/caf\u{e9}>",
        "<https://example.test/\r\nBcc: v@example.test>",
        // Escapes that are none, or that hide a control character.
        "<https://example.test/%>",
        "<https://example.test/%2>",
        "<https://example.test/%zz>",
        "<https://example.test/%20%\u{e9}>",
        "<https://example.test/%20 >",
        "<mailto:a@b.test?subject=x%0D%0ABcc:c@d.test>",
        "<mailto:a@b.test?subject=x%0a>",
        "<https://example.test/%00>",
        "<https://example.test/%1F>",
        "<https://example.test/%7F>",
        // One address too many.
        "<https://a.test>, <https://b.test>, <https://c.test>, <https://d.test>, <https://e.test>",
    ] {
        assert_eq!(kept(list), None, "{list}");
    }
    let (kept, dropped) = read(Some(b"<https://example.test/\xff>"), None);
    assert_eq!((kept, dropped), (None, vec!["List-Unsubscribe"]));
}

#[test]
fn an_address_is_at_most_as_long_as_a_line_takes() {
    let address = |length: usize| {
        let start = "https://example.test/";
        format!("<{start}{}>", "a".repeat(length - start.len()))
    };
    assert_eq!(kept(&address(900)), Some(address(900)));
    assert_eq!(kept(&address(901)), None);
    let line = format!("List-Unsubscribe: {}, ", address(900));
    assert!(line.len() <= 998);
}

#[test]
fn one_click_needs_its_value_and_one_https_address() {
    let https = b"<https://example.test/u>, <mailto:leave@example.test>";
    let read = |list: Option<&[u8]>, post| {
        let (kept, dropped) = read(list, post);
        (kept.map(|kept| kept.one_click), dropped)
    };
    let post_dropped = || vec!["List-Unsubscribe-Post"];
    assert_eq!(read(Some(https), POST), (Some(true), vec![]));
    assert_eq!(read(Some(https), None), (Some(false), vec![]));
    for post in [
        &b"List-Unsubscribe=one-click"[..],
        b"List-Unsubscribe=One-Click; a=b",
        b"One-Click",
        b"",
    ] {
        assert_eq!(read(Some(https), Some(post)), (Some(false), post_dropped()));
    }
    let mailto = b"<mailto:leave@example.test>";
    assert_eq!(read(Some(mailto), POST), (Some(false), post_dropped()));
    let two = b"<https://a.test>, <https://b.test>";
    assert_eq!(read(Some(two), POST), (Some(false), post_dropped()));
    assert_eq!(read(None, POST), (None, post_dropped()));
    assert_eq!(
        read(Some(b"<http://a.test>"), POST),
        (None, vec!["List-Unsubscribe", "List-Unsubscribe-Post"])
    );
    assert_eq!(read(None, None), (None, vec![]));
}
