// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;

fn size(name: &str, width: u32, height: u32) -> AddedSize {
    AddedSize {
        name: name.into(),
        width,
        height,
        crop: Value::Bool(true),
    }
}

#[test]
fn a_size_of_the_same_name_replaces_the_first_in_its_place() {
    let mut sizes = Vec::new();
    add(&mut sizes, size("a", 1, 1)).unwrap();
    add(&mut sizes, size("b", 2, 2)).unwrap();
    add(&mut sizes, size("a", 3, 3)).unwrap();
    assert_eq!(sizes, [size("a", 3, 3), size("b", 2, 2)]);
    assert_eq!(find(&sizes, "b"), Some(&size("b", 2, 2)));
    assert_eq!(find(&sizes, "c"), None);
}

#[test]
fn names_sides_and_counts_are_bounded() {
    let mut sizes = Vec::new();
    assert_eq!(add(&mut sizes, size("", 1, 1)), Err(Refused::Name));
    let long = "n".repeat(MAX_NAME + 1);
    assert_eq!(add(&mut sizes, size(&long, 1, 1)), Err(Refused::Name));
    assert_eq!(
        add(&mut sizes, size("w", MAX_SIDE + 1, 1)),
        Err(Refused::Side)
    );
    assert_eq!(
        add(&mut sizes, size("h", 1, MAX_SIDE + 1)),
        Err(Refused::Side)
    );
    assert_eq!(add(&mut sizes, size("ok", MAX_SIDE, MAX_SIDE)), Ok(()));
    for n in 1..MAX_ADDED {
        add(&mut sizes, size(&format!("s{n}"), 1, 1)).unwrap();
    }
    assert_eq!(add(&mut sizes, size("one-more", 1, 1)), Err(Refused::Count));
    assert_eq!(add(&mut sizes, size("s1", 9, 9)), Ok(()));
    for refused in [Refused::Name, Refused::Side, Refused::Count] {
        assert!(!refused.why().is_empty());
    }
}
