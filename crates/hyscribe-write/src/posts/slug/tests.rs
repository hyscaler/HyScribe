// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;

#[test]
fn page_numbers_are_reserved() {
    assert!(paged(b"page2"));
    assert!(paged(b"2"));
    assert!(!paged(b"page"));
    assert!(!paged(b"p2"));
    assert!(!paged(b"2a"));
}

/// A sample permalink's name is the first free of itself and its numbered
/// ones, never a feed's, nor a page number in a hierarchy.
#[test]
fn a_sample_s_name_is_the_first_free() {
    let sample = |slug: &str, nested, taken: &[&str]| {
        let taken = |name: &[u8]| taken.iter().any(|taken| taken.as_bytes() == name);
        String::from_utf8(unique_sample(slug.into(), nested, &taken)).unwrap()
    };
    assert_eq!(sample("one", false, &["two"]), "one");
    assert_eq!(sample("one", false, &["one"]), "one-2");
    assert_eq!(sample("one", false, &["one", "one-2"]), "one-3");
    assert_eq!(sample("feed", false, &[]), "feed-2");
    assert_eq!(sample("embed", false, &[]), "embed-2");
    assert_eq!(sample("page2", false, &[]), "page2");
    assert_eq!(sample("page2", true, &[]), "page2-2");
    assert_eq!(sample("one", true, &[]), "one");
    assert_eq!(sample("0", false, &["0"]), "0");
    let long = "a".repeat(200);
    assert_eq!(sample(&long, false, &[&long]), "a".repeat(198) + "-2");
}
