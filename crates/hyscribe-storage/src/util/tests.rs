// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;

#[test]
fn hex_is_lower_case_and_padded() {
    assert_eq!(hex(&[0, 1, 0xab, 0xff]), "0001abff");
    assert_eq!(hex(&[]), "");
}

#[test]
fn encoding_keeps_the_unreserved_and_the_slash_when_asked() {
    let text = "a b/c$d~e-f.g_h+é";
    assert_eq!(encode(text, true), "a%20b/c%24d~e-f.g_h%2B%C3%A9");
    assert_eq!(encode(text, false), "a%20b%2Fc%24d~e-f.g_h%2B%C3%A9");
    assert_eq!(encode("", true), "");
}

#[test]
fn dates_are_those_of_the_calendar() {
    assert_eq!(amz_date(0), "19700101T000000Z");
    assert_eq!(amz_date(1_369_353_600), "20130524T000000Z");
    assert_eq!(amz_date(1_440_938_160), "20150830T123600Z");
    // A leap day, the end of a year and a date before 1970.
    assert_eq!(amz_date(1_709_210_096), "20240229T123456Z");
    assert_eq!(amz_date(1_767_225_599), "20251231T235959Z");
    assert_eq!(amz_date(-1), "19691231T235959Z");
    assert_eq!(amz_date(-86_400 * 365), "19690101T000000Z");
}

#[test]
fn base64_round_trips_and_refuses_what_is_not_base64() {
    for (plain, coded) in [
        ("", ""),
        ("f", "Zg=="),
        ("fo", "Zm8="),
        ("foo", "Zm9v"),
        ("foob", "Zm9vYg=="),
        ("fooba", "Zm9vYmE="),
        ("foobar", "Zm9vYmFy"),
    ] {
        assert_eq!(base64(plain.as_bytes()), coded);
        assert_eq!(unbase64(coded), Some(plain.as_bytes().to_vec()), "{coded}");
    }
    let all: Vec<u8> = (0..=255).collect();
    assert_eq!(unbase64(&base64(&all)), Some(all));
    for bad in [
        "Zg=", "Zg", "Z===", "Zm9v=", "Zm=v", "Zm9!", "Zm9 ", "====", "=Zg=",
    ] {
        assert_eq!(unbase64(bad), None, "{bad}");
    }
}

#[test]
fn credential_dates_are_read_as_the_calendar_gives_them() {
    assert_eq!(iso_unix("1970-01-01T00:00:00Z"), Some(0));
    assert_eq!(iso_unix("2026-12-14T07:30:00Z"), Some(1_797_233_400));
    assert_eq!(iso_unix("2026-12-14T07:30:00.123Z"), Some(1_797_233_400));
    assert_eq!(iso_unix("2024-02-29T23:59:59Z"), Some(1_709_251_199));
    assert_eq!(iso_unix("1969-12-31T23:59:59Z"), Some(-1));
    for bad in [
        "",
        "2026-12-14T07:30:00",
        "2026-12-14 07:30:00Z",
        "2026-13-14T07:30:00Z",
        "2026-02-30T07:30:00Z",
        "2023-02-29T00:00:00Z",
        "2026-12-14T24:30:00Z",
        "2026-12-14T07:60:00Z",
        "26-12-14T07:30:00Z",
        "2026-12-14T07:30Z",
        "2026-12-14T07:30:00:01Z",
        "2026-12-14-01T07:30:00Z",
        "2026-12-0aT07:30:00Z",
        "2026-12-14T07:30:+1Z",
        "2026-00-14T07:30:00Z",
        "2026T07:30:00Z",
        "2026-12T07:30:00Z",
        "2026-12-14T07Z",
        "2026-12-14TZ",
    ] {
        assert_eq!(iso_unix(bad), None, "{bad}");
    }
    for unix in [0, 951_782_400, 1_797_233_400, 4_102_444_799] {
        let date = amz_date(unix);
        let part = |from: usize, to: usize| date.get(from..to).unwrap();
        let iso = format!(
            "{}-{}-{}T{}:{}:{}Z",
            part(0, 4),
            part(4, 6),
            part(6, 8),
            part(9, 11),
            part(11, 13),
            part(13, 15)
        );
        assert_eq!(iso_unix(&iso), Some(unix));
    }
}

#[test]
fn every_day_of_twelve_hundred_years_is_one_date() {
    let mut last = civil(-146_097);
    for day in -146_096..292_194 {
        let (year, month, of_month) = civil(day);
        assert!((1..=12).contains(&month) && (1..=31).contains(&of_month));
        assert_eq!(days(year, month, of_month), day);
        let next = (last.0, last.1, last.2 + 1);
        assert!((year, month, of_month) == next || of_month == 1, "{day}");
        last = (year, month, of_month);
    }
    assert_eq!(civil(0), (1970, 1, 1));
    assert_eq!(civil(11_016), (2000, 2, 29));
    assert_eq!(civil(-719_468), (0, 3, 1));
}

#[test]
fn a_leap_second_is_read_and_a_second_past_it_is_not() {
    assert_eq!(iso_unix("2016-12-31T23:59:60Z"), Some(1_483_228_800));
    assert_eq!(iso_unix("2016-12-31T23:59:61Z"), None);
}
