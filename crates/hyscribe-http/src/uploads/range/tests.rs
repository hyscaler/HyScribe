// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;

#[test]
fn one_range_of_bytes_is_read_as_it_is_written() {
    for (header, range) in [
        ("bytes=0-99", Range::Part(0, 99)),
        ("bytes=10-", Range::Part(10, 999)),
        ("bytes=-100", Range::Part(900, 999)),
        ("bytes=990-5000", Range::Part(990, 999)),
        ("bytes=0-0", Range::Part(0, 0)),
        ("bytes=-5000", Range::Part(0, 999)),
        (" bytes= 5 - 6 ", Range::Part(5, 6)),
    ] {
        assert_eq!(parse(Some(header), 1000), range, "{header}");
    }
}

#[test]
fn a_range_past_the_end_cannot_be_given() {
    for header in [
        "bytes=1000-",
        "bytes=1000-1005",
        "bytes=-0",
        "bytes=2000-3000",
    ] {
        assert_eq!(parse(Some(header), 1000), Range::Unsatisfiable, "{header}");
    }
    assert_eq!(parse(Some("bytes=0-"), 0), Range::Unsatisfiable);
    assert_eq!(parse(Some("bytes=-5"), 0), Range::Unsatisfiable);
}

#[test]
fn what_is_not_one_range_of_bytes_gives_the_whole_object() {
    for header in [
        "",
        "bytes",
        "bytes=",
        "bytes=-",
        "bytes=5",
        "bytes=a-b",
        "bytes=5-3",
        "bytes=0-1,5-6",
        "bytes=+1-2",
        "bytes=-+5",
        "bytes=0x1-2",
        "items=0-5",
        "bytes=99999999999999999999-",
        "bytes=1-99999999999999999999",
    ] {
        assert_eq!(parse(Some(header), 1000), Range::Whole, "{header:?}");
    }
    assert_eq!(parse(None, 1000), Range::Whole);
}

#[test]
fn the_fuzz_entry_holds_for_every_kind_of_header() {
    let with = |size: u64, header: &str| [&size.to_be_bytes()[..], header.as_bytes()].concat();
    for (size, header) in [
        (1000, "bytes=0-99"),
        (1000, "bytes=-5"),
        (0, "bytes=0-"),
        (5, "x"),
    ] {
        fuzz(&with(size, header));
    }
    // Short input, and a header that is not text.
    fuzz(b"");
    fuzz(&[1, 2, 3]);
    fuzz(&[0, 0, 0, 0, 0, 0, 0, 9, 0xff, 0xfe]);
}
