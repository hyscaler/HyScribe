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
    ];
    let whys: std::collections::BTreeSet<_> = all.iter().map(|refused| refused.why()).collect();
    assert_eq!(whys.len(), all.len());
    assert!(Refused::NoPrefix.why().contains("namespace prefix"));
}
