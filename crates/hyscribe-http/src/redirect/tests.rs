// SPDX-License-Identifier: AGPL-3.0-or-later

use hyscribe_testkit::unhex;

use super::*;

/// Every case of `reference/redirect/golden.sh`, on the oracle's host.
#[test]
fn redirects_are_checked_as_php_checks_them() {
    let golden = include_str!("../../tests/golden/redirect.tsv");
    let mut failures = Vec::new();
    for line in golden.lines() {
        let fields: Vec<Vec<u8>> = line.split('\t').map(unhex).collect();
        let (location, sanitized, validated) = (&fields[0], &fields[1], &fields[2]);
        let ours = (
            wp_sanitize_redirect(location),
            wp_validate_redirect(location, b"127.0.0.1", b"FALLBACK", ""),
        );
        if ours != (sanitized.clone(), validated.clone()) {
            failures.push(format!(
                "{:?}: php {:?} {:?}, ours {:?} {:?}",
                String::from_utf8_lossy(location),
                String::from_utf8_lossy(sanitized),
                String::from_utf8_lossy(validated),
                String::from_utf8_lossy(&ours.0),
                String::from_utf8_lossy(&ours.1)
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "{} differ:\n{}",
        failures.len(),
        failures.join("\n")
    );
    assert_eq!(golden.lines().count(), 1575);
}

/// A home URL's host is compared as given and lowercased.
#[test]
fn the_home_host_matches_in_either_case() {
    for location in ["http://Example.TEST/x", "http://example.test/x"] {
        assert_eq!(
            wp_validate_redirect(location.as_bytes(), b"Example.TEST", b"F", ""),
            location.as_bytes()
        );
    }
    assert_eq!(
        wp_validate_redirect(b"http://EXAMPLE.test/x", b"Example.TEST", b"F", ""),
        b"F"
    );
}

/// A relative location goes after the folder of the request, as PHP's
/// `dirname( REQUEST_URI )` puts it, and after the root without one.
#[test]
fn a_relative_location_follows_the_folder_of_the_request() {
    for (folder, expected) in [
        ("", "/x/y?a=1"),
        ("/", "/x/y?a=1"),
        ("/blog", "/blog/x/y?a=1"),
        ("/a/b/", "/a/b/x/y?a=1"),
    ] {
        let got = wp_validate_redirect(b"x/y?a=1", b"h", b"F", folder);
        assert_eq!(got, expected.as_bytes(), "{folder}");
    }
    // An absolute path is not moved.
    assert_eq!(wp_validate_redirect(b"/x", b"h", b"F", "/blog"), b"/x");
}

/// A safe redirect keeps a location on the home host, falls back from
/// another host and strips what a header may not carry.
#[tokio::test(flavor = "multi_thread")]
async fn a_safe_redirect_is_validated_and_sanitised() {
    let site = crate::tests::oracle_site().await;
    let home = site.home.clone();
    let safe = |location: &[u8]| wp_safe_redirect(&site, location, "FALLBACK");
    let own = format!("{home}/a?b=1");
    assert_eq!(safe(own.as_bytes()), own);
    assert_eq!(safe(b"http://evil.example/a"), "FALLBACK");
    assert_eq!(safe(b"/a\r\nb"), "/ab");
}
