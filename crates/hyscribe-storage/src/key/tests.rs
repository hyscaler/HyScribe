// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;

/// A path of ten names, too long a key.
fn deep() -> String {
    vec!["a".repeat(100); 10].join("/")
}

fn prefix() -> Prefix {
    Prefix::new("uploads").unwrap()
}

#[test]
fn a_prefix_is_names_with_no_slash_at_the_ends() {
    for good in ["uploads", "site/uploads", "a-b_c.d", "é/ü"] {
        assert_eq!(Prefix::new(good).unwrap().as_str(), good);
    }
    for bad in [
        "", "/uploads", "uploads/", "a//b", ".hidden", "a/..", "a\\b", "a\nb", "a\0b",
    ] {
        assert_eq!(Prefix::new(bad), None, "{bad:?}");
    }
    assert_eq!(Prefix::new(&"a".repeat(MAX_NAME + 1)), None);
    assert_eq!(Prefix::new(&["a"; 300].join("/")), None);
}

#[test]
fn a_key_is_the_prefix_and_a_checked_path() {
    let key = Key::new(&prefix(), "2026/12/a b+c.jpg").unwrap();
    assert_eq!(key.as_str(), "uploads/2026/12/a b+c.jpg");
    assert_eq!(
        Key::new(&prefix(), "a.jpg").unwrap().as_str(),
        "uploads/a.jpg"
    );
    for bad in [
        "",
        "/a.jpg",
        "a.jpg/",
        "a//b.jpg",
        "../a.jpg",
        "2026/../a.jpg",
        "./a.jpg",
        ".hidden",
        "2026/.hidden.jpg",
        "a\\b.jpg",
        "a\0.jpg",
        "a\nb.jpg",
        "\u{7f}.jpg",
    ] {
        assert_eq!(Key::new(&prefix(), bad), None, "{bad:?}");
    }
    assert_eq!(Key::new(&prefix(), &"a".repeat(MAX_NAME + 1)), None);
    assert_eq!(Key::new(&prefix(), &deep()), None);
}

#[test]
fn a_folder_lists_by_a_prefix_ending_in_a_slash() {
    assert_eq!(
        Key::folder(&prefix(), "/2026/12").as_deref(),
        Some("uploads/2026/12/")
    );
    assert_eq!(
        Key::folder(&prefix(), "2026/12/").as_deref(),
        Some("uploads/2026/12/")
    );
    assert_eq!(Key::folder(&prefix(), "").as_deref(), Some("uploads/"));
    assert_eq!(Key::folder(&prefix(), "/").as_deref(), Some("uploads/"));
    for bad in ["../x", "a//b", ".h", "a\\b"] {
        assert_eq!(Key::folder(&prefix(), bad), None, "{bad:?}");
    }
    assert_eq!(Key::folder(&prefix(), &deep()), None);
}

#[test]
fn the_probe_is_a_key_under_any_prefix() {
    let long = Prefix::new(&format!("{}/{}", "a".repeat(200), "b".repeat(249))).unwrap();
    assert_eq!(long.as_str().len(), 450);
    let key = Key::probe(&long, u64::MAX);
    assert!(key.as_str().len() < MAX_KEY);
    assert_eq!(Some(key.clone()), Key::new(&long, &probe_name(u64::MAX)));
    assert_eq!(
        Key::probe(&prefix(), 7).as_str(),
        "uploads/hyscribe-storage-check-7.txt"
    );
}
