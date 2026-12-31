// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;

/// Outside the loop every image is lazy; in it the first three are not,
/// and the first large one among them takes the high priority.
#[test]
fn counts_images_in_the_loop() {
    let outside = Loading::default();
    for _ in 0..4 {
        assert_eq!(outside.img(500, 500).loading, Some("lazy"));
    }
    let content = Loading {
        in_the_content: true,
        ..Loading::default()
    };
    assert_eq!(content.img(500, 500), Optimization::default());
    let looped = Loading {
        in_the_loop: true,
        ..Loading::default()
    };
    let small = looped.img(50, 50);
    assert_eq!(
        (small.loading, small.fetchpriority, small.decoding),
        (None, None, Some("async"))
    );
    assert_eq!(looped.img(250, 200).fetchpriority, Some("high"));
    assert_eq!(
        looped.img(250, 200),
        Optimization {
            decoding: Some("async"),
            ..Optimization::default()
        }
    );
    assert_eq!(looped.img(250, 200).loading, Some("lazy"));
    // Clones share the counts, as PHP's statics are per request.
    let fresh = Loading {
        in_the_loop: true,
        ..Loading::default()
    };
    let clone = fresh.clone();
    assert_eq!(clone.img(249, 200).fetchpriority, None);
    assert_eq!(fresh.img(250, 200).fetchpriority, Some("high"));
    assert_eq!(clone.img(50, 50).loading, None);
    assert_eq!(fresh.img(50, 50).loading, Some("lazy"));
}

/// In the viewport, a `fetchpriority` other than `high` or `auto` stays as
/// given and still counts.
#[test]
fn unknown_priorities_count() {
    let looped = Loading::in_the_loop(true);
    let given = Given {
        width: Some(500),
        height: Some(500),
        fetchpriority: Some(b"bogus"),
        ..Given::default()
    };
    let expected = Optimization {
        decoding: Some("async"),
        ..Optimization::default()
    };
    for _ in 0..3 {
        assert_eq!(looped.optimization(true, &given, Filter::Content), expected);
    }
    assert_eq!(
        looped.optimization(true, &given, Filter::Content).loading,
        Some("lazy")
    );
}

/// In the header context an element is in the viewport whatever the loop
/// says, and counts only when it reaches the priority size.
#[test]
fn the_header_is_in_the_viewport() {
    let header = Loading::default().in_area(b"header");
    assert!(!header.in_area(b"footer").in_header);
    let small = header.img(50, 50);
    assert_eq!((small.loading, small.fetchpriority), (None, None));
    let large = header.img(250, 200);
    assert_eq!((large.loading, large.fetchpriority), (None, Some("high")));
    // Only one high priority image, and the header does not use the loop's
    // count: the loop's first images are still in the viewport after it.
    assert_eq!(header.img(250, 200).fetchpriority, None);
    let looped = Loading {
        in_the_loop: true,
        in_header: false,
        ..header.clone()
    };
    assert_eq!(looped.img(50, 50).loading, None);
    // An element given fetchpriority auto is not counted.
    let auto = Given {
        width: Some(500),
        height: Some(500),
        fetchpriority: Some(b"auto"),
        ..Given::default()
    };
    let fresh = Loading::default().in_area(b"header");
    assert_eq!(fresh.optimization(true, &auto, Filter::None).loading, None);
}

/// Header images count toward the loop's first three only when they reach
/// the size of a priority image.
#[test]
fn only_large_header_images_are_counted() {
    for (size, counted) in [(100, false), (250, true)] {
        let header = Loading::default().in_area(b"header");
        for _ in 0..3 {
            header.img(size, 200);
        }
        let looped = Loading {
            in_the_loop: true,
            in_header: false,
            ..header.clone()
        };
        let loading = looped.img(50, 50).loading;
        assert_eq!(loading, counted.then_some("lazy"), "{size}");
    }
}

#[test]
fn optimization_builds_no_arguments_without_callbacks() {
    assert!(!optimization_filters());
    let given = Given {
        width: Some(50),
        height: Some(20),
        ..Given::default()
    };
    let loading = Loading::default();
    let attrs = loading.filtered(true, &given, Filter::None, &|| panic!());
    assert_eq!(attrs.get("loading"), Some(b"lazy".as_slice()));
    assert_eq!(attrs.get("decoding"), Some(b"async".as_slice()));
    assert!(!attrs.overridden());
}

#[test]
fn only_bounded_scalar_attributes_override_the_defaults() {
    let answer = |value: Value, count| {
        let mut entries = vec![(Key::Int(1), Value::Null); count];
        entries.push((Key::String(b"loading".to_vec()), value));
        Value::Array(entries)
    };
    let cases = [
        answer(Value::Array(vec![]), 0),
        answer(
            Value::Object {
                class: vec![],
                properties: vec![],
            },
            0,
        ),
        answer(Value::String(vec![b'x'; 1025]), 0),
        answer(Value::Bool(false), 64),
        Value::Bool(false),
    ];
    for value in cases {
        let (made, _) = hyscribe_testkit::hooks::recorded(&[(POST, value)], || {
            Loading::default().filtered(true, &Given::default(), Filter::None, &Value::default)
        });
        assert_eq!(made.decoding, Some("async"));
        assert!(!made.overridden());
    }
    let value = answer(Value::String(vec![b'x'; 1024]), 63);
    let made = Optimization::from_answer(value).unwrap();
    assert_eq!(made.get("loading").unwrap(), vec![b'x'; 1024]);
}

#[test]
fn an_empty_pre_filter_answer_leaves_the_first_priority_available() {
    let loading = Loading::in_the_loop(true);
    let given = Given {
        width: Some(500),
        height: Some(100),
        ..Given::default()
    };
    let (early, fired) = hyscribe_testkit::hooks::recorded(&[(PRE, Value::Array(vec![]))], || {
        loading.filtered(true, &given, Filter::Content, &Value::default)
    });
    assert_eq!(fired.len(), 1);
    assert!(early.overridden());
    assert_eq!(early.iter().count(), 0);
    assert_eq!(loading.img(500, 100).fetchpriority, Some("high"));
    for limit in [-1, 0] {
        let (first, _) = hyscribe_testkit::hooks::recorded(
            &[("wp_omit_loading_attr_threshold", Value::Int(limit))],
            || Loading::in_the_loop(true).img(500, 100),
        );
        assert_eq!(first.loading, Some("lazy"));
    }
}
