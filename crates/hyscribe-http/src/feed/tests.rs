// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;

#[test]
fn last_modified_without_posts_is_now() {
    assert_eq!(last_modified(None, 0), "Thu, 01 Jan 1970 00:00:00 GMT");
    assert_eq!(
        last_modified(Some("2026-10-27 08:08:15"), 0),
        "Tue, 27 Oct 2026 08:08:15 GMT"
    );
}

#[test]
fn a_feed_that_fails_is_the_server_error_page() {
    let failed = Rendered {
        status: StatusCode::INTERNAL_SERVER_ERROR,
        document: "<body></body>".into(),
    };
    let cache = [
        (header::LAST_MODIFIED, String::new()),
        (header::ETAG, String::new()),
    ];
    let response = response(
        Err(failed),
        StatusCode::OK,
        "application/rss+xml; charset=UTF-8".into(),
        cache,
    );
    assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(
        response.headers()[header::CONTENT_TYPE],
        "text/html; charset=UTF-8"
    );
}

#[test]
fn http_dates_accept_rfc1123_rfc850_asctime_zones_and_offsets() {
    let want = date::strtotime("2026-10-27 08:08:15").unwrap();
    for text in [
        "Tue, 27 Oct 2026 08:08:15 GMT",
        "tue, 27 oct 2026 08:08:15 gmt",
        "Tue, 27 Oct 2026 08:08:15 UTC",
        "TUE, 27 OCT 2026 08:08:15 utc",
        "Tuesday, 27 Oct 2026 08:08:15 +0000",
        "tuesday 27 Oct 2026 08:08:15 -0000",
        "Tue, 27 Oct 2026 10:08:15 +0200",
        "Tue, 27 Oct 2026 03:08:15 -0500",
        "Tue, 27 Oct 2026 13:38:15 +05:30",
        "Tue, 27 Oct 2026 02:38:15 -05:30",
        "27 Oct 2026 08:08:15 GMT",
        "27 oct 2026 08:08:15 UTC",
        "27 Oct 2026 08:08:15 +0000",
        "Tuesday, 27-Oct-26 08:08:15 GMT",
        "tuesday, 27-oct-26 08:08:15 utc",
        "Tue, 27-Oct-2026 08:08:15 +0000",
        "Tue Oct 27 08:08:15 2026",
        "tue oct 27 08:08:15 2026",
    ] {
        assert_eq!(http_date(text), Some(want), "{text}");
    }
    // Single-digit day in asctime with double space, and exact 64-byte bound.
    let single_day = date::strtotime("2026-10-07 08:08:15").unwrap();
    assert_eq!(http_date("Wed Oct  7 08:08:15 2026"), Some(single_day));
    let padded = format!("{}Tue, 27 Oct 2026 08:08:15 GMT", " ".repeat(35));
    assert_eq!(padded.len(), MAX_HTTP_DATE);
    assert_eq!(http_date(&padded), Some(want));
    assert_eq!(http_date(&format!(" {padded}")), None);

    // RFC 850 two-digit year pivot at 70 (69 -> 2069, 70 -> 1970).
    assert_eq!(
        http_date("Sun, 06-Nov-69 08:49:37 GMT"),
        date::strtotime("2069-11-06 08:49:37")
    );
    assert_eq!(
        http_date("Fri, 06-Nov-70 08:49:37 GMT"),
        date::strtotime("1970-11-06 08:49:37")
    );
    // Boundary numeric offsets (`+2359`, `+1230`, `-0059`).
    assert_eq!(http_date("Tue, 27 Oct 2026 20:38:15 +1230"), Some(want));
    assert!(http_date("Tue, 27 Oct 2026 08:08:15 +2359").is_some());
    assert!(http_date("Tue, 27 Oct 2026 08:08:15 -0059").is_some());

    // Malformed dates, invalid weekdays, invalid zones and extra tokens.
    for bad in [
        "",
        "Tue, 27 Oct 2026 08:08:15 GMT extra",
        "Foo, 27 Oct 2026 08:08:15 GMT",
        "Su, 27 Oct 2026 08:08:15 GMT",
        "Sund, 27 Oct 2026 08:08:15 GMT",
        "Foo Oct 27 08:08:15 2026",
        "Foo, 27-Oct-26 08:08:15 GMT",
        "Tue, 27 Oct 2026 08:08:15 EST",
        "Tue, 27 Oct 2026 08:08:15 +2400",
        "Tue, 27 Oct 2026 08:08:15 +0060",
        "Tue, 27 Oct 2026 08:08:15 +a000",
        "Tue, 27 Oct 2026 08:08:15 +0a00",
        "Tue, 27 Oct 2026 08:08:15 +00a0",
        "Tue, 27 Oct 2026 08:08:15 +000a",
        "Tue, 27 Oct 2026 08:08:15 +000",
        "Tue, 27 Oct 2026 08:08 GMT",
        "Tue, 27 Foo 2026 08:08:15 GMT",
        "Tuesday, 27Oct26 08:08:15 GMT",
        "Tuesday, 27-Oct26 08:08:15 GMT",
        "Tuesday, 27-Oct-206 08:08:15 GMT",
        "Tuesday, 27-Oct-ab 08:08:15 GMT",
        "Tuesday, 27-Oct-2a 08:08:15 GMT",
        "Tuesday, 27-Oct-a2 08:08:15 GMT",
    ] {
        assert_eq!(http_date(bad), None, "{bad}");
    }
}

#[test]
fn not_modified_reads_utc_offsets_and_bounded_dates() {
    let last = "Tue, 27 Oct 2026 08:08:15 GMT";
    let etag = "\"abc\"";
    let check = |ims: &str| {
        let mut headers = HeaderMap::new();
        headers.insert(header::IF_MODIFIED_SINCE, ims.parse().unwrap());
        not_modified(&headers, last, etag)
    };
    assert!(check("Tue, 27 Oct 2026 08:08:15 UTC"));
    assert!(check("tue, 27 oct 2026 08:08:15 gmt"));
    assert!(check("Tue, 27 Oct 2026 08:08:15 +0000"));
    assert!(check("Tue, 27 Oct 2026 10:08:15 +0200"));
    assert!(check("Tuesday, 27-Oct-26 08:08:15 UTC"));
    assert!(check("Tue Oct 27 08:08:15 2026"));
    assert!(!check("Tue, 27 Oct 2026 08:08:14 +0000"));
    assert!(!check("Tue, 27 Oct 2026 10:08:14 +0200"));
    let overlong = format!("Tue,{}27 Oct 2026 08:08:15 GMT", " ".repeat(40));
    assert!(!check(&overlong));
}
