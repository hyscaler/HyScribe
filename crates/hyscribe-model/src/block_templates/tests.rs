// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;

fn template(plugin: &str, slug: &str) -> RegisteredTemplate {
    RegisteredTemplate {
        plugin: plugin.into(),
        slug: slug.into(),
        ..RegisteredTemplate::default()
    }
}

/// The names PHP's registry takes and the error code of each it refuses.
#[test]
fn names_are_checked_as_php_checks_them() {
    assert_eq!(
        split("shop//single-product"),
        Ok(("shop", "single-product"))
    );
    assert_eq!(split("a_1//b-2_c"), Ok(("a_1", "b-2_c")));
    assert_eq!(split("Shop//single"), Err(Refused::Uppercase));
    assert_eq!(split("shop//Single"), Err(Refused::Uppercase));
    for name in [
        "single",
        "//single",
        "shop//",
        "shop/single",
        "shop//a//b",
        "shop//a.b",
        "sh op//a",
        "shop//é",
    ] {
        assert_eq!(split(name), Err(Refused::NoPrefix), "{name}");
    }
}

/// A name is registered once; a slug is found under any namespace, the
/// first registered first; unregistering takes only a registered name.
#[test]
fn templates_are_kept_by_name_in_order() {
    let mut templates = Vec::new();
    register(&mut templates, template("a", "one")).unwrap();
    register(&mut templates, template("b", "one")).unwrap();
    assert_eq!(templates[1].name(), "b//one");
    assert_eq!(
        register(&mut templates, template("a", "one")),
        Err(Refused::Registered)
    );
    assert_eq!(by_slug(&templates, b"one").unwrap().plugin, "a");
    assert_eq!(by_slug(&templates, b"two"), None);
    assert_eq!(
        unregister(&mut templates, "a//two"),
        Err(Refused::NotRegistered)
    );
    unregister(&mut templates, "a//one").unwrap();
    assert_eq!(by_slug(&templates, b"one").unwrap().plugin, "b");
}

/// At most 64 templates, each at most 256 KiB in all its texts.
#[test]
fn number_and_size_are_bounded() {
    let mut templates = Vec::new();
    for n in 0..MAX_TEMPLATES {
        register(&mut templates, template("a", &n.to_string())).unwrap();
    }
    assert_eq!(
        register(&mut templates, template("a", "x")),
        Err(Refused::Count)
    );
    let full = RegisteredTemplate {
        title: vec![b't'; 1],
        description: vec![b'd'; 1],
        content: vec![b'c'; MAX_SIZE - 3],
        post_types: vec!["p".into()],
        ..template("a", "full")
    };
    register(&mut Vec::new(), full.clone()).unwrap();
    let over = RegisteredTemplate {
        post_types: vec!["pp".into()],
        ..full
    };
    assert_eq!(register(&mut Vec::new(), over), Err(Refused::Size));
    // The post types count beside a long title, and the bound is 256 KiB.
    let titled = RegisteredTemplate {
        title: vec![b't'; 262_144],
        post_types: vec!["p".into()],
        ..template("a", "titled")
    };
    assert_eq!(register(&mut Vec::new(), titled), Err(Refused::Size));
    let exact = RegisteredTemplate {
        title: vec![b't'; 262_144],
        ..template("a", "exact")
    };
    register(&mut Vec::new(), exact).unwrap();
}

#[test]
fn each_refusal_says_why() {
    let all = [
        Refused::Uppercase,
        Refused::NoPrefix,
        Refused::Registered,
        Refused::NotRegistered,
        Refused::Count,
        Refused::Size,
        Refused::Area,
    ];
    let whys: std::collections::BTreeSet<_> = all.iter().map(|refused| refused.why()).collect();
    assert_eq!(whys.len(), all.len());
    assert!(Refused::NoPrefix.why().contains("namespace prefix"));
}

fn part(plugin: &str, slug: &str) -> RegisteredPart {
    RegisteredPart {
        plugin: plugin.into(),
        slug: slug.into(),
        area: "uncategorized".into(),
        ..RegisteredPart::default()
    }
}

/// A part has a known area, is registered once by name and found by its
/// theme, `namespace/namespace`, and slug.
#[test]
fn parts_are_kept_by_theme_and_slug() {
    let mut parts = Vec::new();
    register_part(&mut parts, part("shop", "mini-cart")).unwrap();
    register_part(&mut parts, part("other", "mini-cart")).unwrap();
    for area in AREAS {
        let mut one = part("shop", "area");
        one.area = area.into();
        register_part(&mut Vec::new(), one).unwrap();
    }
    let mut odd = part("shop", "odd");
    odd.area = "sidebar".into();
    assert_eq!(register_part(&mut parts, odd), Err(Refused::Area));
    assert_eq!(
        register_part(&mut parts, part("shop", "mini-cart")),
        Err(Refused::Registered)
    );
    assert_eq!(parts[0].name(), "shop//mini-cart");
    assert_eq!(parts[0].theme(), "shop/shop");
    assert_eq!(
        part_of(&parts, b"other/other", b"mini-cart")
            .unwrap()
            .plugin,
        "other"
    );
    assert_eq!(part_of(&parts, b"shop", b"mini-cart"), None);
    assert_eq!(part_of(&parts, b"shop/shop", b"cart"), None);
}

/// At most 64 parts of at most 256 KiB in title, description and content.
#[test]
fn parts_are_bounded() {
    let mut parts = Vec::new();
    for n in 0..MAX_TEMPLATES {
        register_part(&mut parts, part("a", &n.to_string())).unwrap();
    }
    assert_eq!(
        register_part(&mut parts, part("a", "x")),
        Err(Refused::Count)
    );
    let full = RegisteredPart {
        title: vec![b't'; 1],
        description: vec![b'd'; 1],
        content: vec![b'c'; MAX_SIZE - 2],
        ..part("a", "full")
    };
    register_part(&mut Vec::new(), full.clone()).unwrap();
    let over = RegisteredPart {
        content: vec![b'c'; MAX_SIZE - 1],
        ..full
    };
    assert_eq!(register_part(&mut Vec::new(), over), Err(Refused::Size));
}
