// SPDX-License-Identifier: AGPL-3.0-or-later

use std::sync::Arc;

use hyscribe_model::hooks::{Dispatch, ExtBlock, scoped};
use hyscribe_phpser::{Key, Value, json_decode};

use super::*;

/// Extensions with blocks hooked, and a `hooked_block_types` callback that
/// adds `late` to the types of `core/post-title` after it.
struct Hooked {
    hooks: Vec<(&'static str, &'static str, &'static str)>,
    single: Vec<&'static str>,
    /// Types whose `multiple` is `null`, which PHP's `isset()` reads as unset.
    null_multiple: Vec<&'static str>,
    adds: bool,
    suppresses: bool,
    /// `hooked_block_types` also answers what is no name and a type no
    /// extension hooked.
    odd: bool,
    /// What the `hooked_block_ext/weird` filter answers: 1 a block with its
    /// name alone, 2 one whose parts are no arrays.
    weird: u8,
    /// A `block_type_metadata` filter that turns `multiple` off.
    one_only: bool,
    /// `hooked_block_types` also answers `core/more`, a core block of one
    /// instance.
    core: bool,
}

impl Dispatch for Hooked {
    fn attached(&self, hook: &str) -> bool {
        match hook {
            "hooked_block_types" => self.adds || self.core,
            "hooked_block_ext/gone" => self.suppresses,
            "hooked_block_ext/weird" => self.weird > 0,
            "block_type_metadata" => self.one_only,
            _ => false,
        }
    }

    fn filter(&self, hook: &str, value: Value, args: &[Value]) -> Value {
        if hook == "hooked_block_types" {
            let anchor = args.get(1).and_then(Value::as_bytes);
            let position = args.first().and_then(Value::as_bytes);
            if (anchor, position) == (Some(&b"core/post-title"[..]), Some(&b"after"[..])) {
                let mut types = value.as_array().unwrap_or_default().to_vec();
                if self.core {
                    types.push((Key::Int(5), Value::String(b"core/more".to_vec())));
                    return Value::Array(types);
                }
                types.push((
                    Key::Int(types.len() as i64),
                    Value::String(b"ext/late".to_vec()),
                ));
                if self.odd {
                    types.push((Key::Int(8), Value::Int(7)));
                    types.push((Key::Int(9), Value::String(b"ext/unknown".to_vec())));
                }
                return Value::Array(types);
            }
        }
        let named = |name: &str| Key::String(name.as_bytes().to_vec());
        match (hook, self.weird) {
            ("block_type_metadata", _) => {
                let mut fields = value.as_array().unwrap_or_default().to_vec();
                fields.retain(|(k, _)| *k != named("supports"));
                let multiple = Value::Array(vec![(named("multiple"), Value::Bool(false))]);
                fields.push((named("supports"), multiple));
                Value::Array(fields)
            }
            ("hooked_block_ext/gone", _) => Value::Null,
            ("hooked_block_ext/weird", 1) => {
                Value::Array(vec![(named("blockName"), Value::String(b"ext/w".to_vec()))])
            }
            ("hooked_block_ext/weird", 3) => Value::Array(vec![
                (named("blockName"), Value::String(b"ext/w".to_vec())),
                (
                    named("attrs"),
                    Value::Array(vec![(named("a"), Value::Int(1))]),
                ),
                (
                    named("innerBlocks"),
                    Value::Array(vec![(
                        Key::Int(0),
                        Value::Array(vec![(named("blockName"), Value::String(b"ext/i".to_vec()))]),
                    )]),
                ),
                (
                    named("innerContent"),
                    Value::Array(vec![
                        (Key::Int(0), Value::String(b"<p>".to_vec())),
                        (Key::Int(1), Value::Null),
                    ]),
                ),
            ]),
            ("hooked_block_ext/weird", 4) => Value::Int(5),
            ("hooked_block_ext/weird", _) => Value::Array(vec![
                (named("blockName"), Value::Null),
                (named("attrs"), Value::String(b"x".to_vec())),
                (named("innerBlocks"), Value::String(b"y".to_vec())),
                (named("innerContent"), Value::String(b"z".to_vec())),
            ]),
            _ => value,
        }
    }

    fn action(&self, _hook: &str, _args: &[Value]) {}

    fn block_type(&self, name: &str) -> Option<ExtBlock> {
        let hooked = self.hooks.iter().any(|(_, _, hooked)| *hooked == name);
        let supports = if self.single.contains(&name) {
            r#"{"multiple":false}"#
        } else if self.null_multiple.contains(&name) {
            r#"{"multiple":null}"#
        } else {
            "{}"
        };
        let metadata =
            json_decode(format!(r#"{{"name":"{name}","supports":{supports}}}"#).as_bytes());
        hooked.then(|| ExtBlock {
            name: name.to_string(),
            metadata: metadata.unwrap_or(Value::Null),
            dynamic: true,
            skips_inner: false,
        })
    }

    fn block_hooks(&self) -> Vec<(String, String, String)> {
        let each = |(a, p, h): &(&str, &str, &str)| (a.to_string(), p.to_string(), h.to_string());
        self.hooks.iter().map(each).collect()
    }
}

fn hooked(hooks: Vec<(&'static str, &'static str, &'static str)>) -> Hooked {
    Hooked {
        hooks,
        single: Vec::new(),
        null_multiple: Vec::new(),
        adds: false,
        suppresses: false,
        odd: false,
        weird: 0,
        one_only: false,
        core: false,
    }
}

fn run(dispatch: Hooked, content: &str, callback: Callback) -> String {
    let dispatch: Arc<dyn Dispatch> = Arc::new(dispatch);
    let out = scoped(&dispatch, || {
        apply_block_hooks_to_content(content.as_bytes(), &Value::Null, callback, b"theme")
    });
    String::from_utf8(out).unwrap_or_default()
}

#[test]
fn nothing_hooked_leaves_the_content() {
    let content = "<!-- wp:template-part {\"slug\":\"header\"} /--><p>x</p>";
    assert_eq!(run(hooked(Vec::new()), content, Callback::Insert), content);
    assert!(!active());
}

#[test]
fn a_block_goes_before_and_after_its_anchor() {
    let dispatch = hooked(vec![
        ("core/post-title", "before", "ext/b"),
        ("core/post-title", "after", "ext/a"),
    ]);
    let out = run(dispatch, "<!-- wp:post-title /-->", Callback::Insert);
    assert_eq!(
        out,
        "<!-- wp:ext/b /--><!-- wp:post-title /--><!-- wp:ext/a /-->"
    );
}

#[test]
fn first_and_last_child_go_inside_the_anchor() {
    let dispatch = hooked(vec![
        ("core/group", "first_child", "ext/first"),
        ("core/group", "last_child", "ext/last"),
    ]);
    let content = "<!-- wp:group --><div><!-- wp:paragraph --><p>a</p><!-- /wp:paragraph --></div><!-- /wp:group -->";
    let out = run(dispatch, content, Callback::Insert);
    assert!(out.starts_with("<!-- wp:group --><div><!-- wp:ext/first /--><!-- wp:paragraph -->"));
    assert!(out.ends_with("<!-- /wp:paragraph --><!-- wp:ext/last /--></div><!-- /wp:group -->"));
}

#[test]
fn hooked_blocks_are_marked_ignored_on_the_anchor() {
    let dispatch = hooked(vec![("core/post-title", "after", "ext/a")]);
    let out = run(dispatch, "<!-- wp:post-title /-->", Callback::InsertAndSet);
    assert_eq!(
        out,
        "<!-- wp:post-title {\"metadata\":{\"ignoredHookedBlocks\":[\"ext/a\"]}} /--><!-- wp:ext/a /-->"
    );
}

#[test]
fn an_ignored_block_is_not_inserted_again() {
    let dispatch = hooked(vec![("core/post-title", "after", "ext/a")]);
    let content = "<!-- wp:post-title {\"metadata\":{\"ignoredHookedBlocks\":[\"ext/a\"]}} /-->";
    assert_eq!(run(dispatch, content, Callback::Insert), content);
}

#[test]
fn the_filter_adds_types_and_a_block_of_one_instance_goes_once() {
    let mut dispatch = hooked(vec![("core/post-title", "after", "ext/late")]);
    dispatch.adds = true;
    dispatch.single = vec!["ext/late"];
    let out = run(
        dispatch,
        "<!-- wp:post-title /--><!-- wp:post-title /-->",
        Callback::Insert,
    );
    // The filter answers the hooked type twice; it is placed the once.
    assert_eq!(out.matches("<!-- wp:ext/late /-->").count(), 1, "{out}");
}

#[test]
fn a_template_part_gets_the_theme() {
    let dispatch = hooked(vec![("core/post-title", "after", "ext/a")]);
    let out = run(
        dispatch,
        "<!-- wp:template-part {\"slug\":\"h\"} /-->",
        Callback::Insert,
    );
    assert_eq!(
        out,
        "<!-- wp:template-part {\"slug\":\"h\",\"theme\":\"theme\"} /-->"
    );
}

#[test]
fn a_post_is_hooked_in_a_wrapper_of_its_type() {
    let dispatch = hooked(vec![
        ("core/post-content", "first_child", "ext/f"),
        ("core/post-content", "after", "ext/outside"),
    ]);
    let dispatch: Arc<dyn Dispatch> = Arc::new(dispatch);
    let from = scoped(&dispatch, || {
        from_post_object(
            b"<!-- wp:paragraph --><p>a</p><!-- /wp:paragraph -->",
            ("post", None),
            &Value::Null,
            Callback::InsertAndSet,
            b"theme",
        )
    });
    // `after` the wrapper is left to the page, and the root keeps what it ignored.
    let text = String::from_utf8(from.content).unwrap_or_default();
    assert_eq!(
        text,
        "<!-- wp:ext/f /--><!-- wp:paragraph --><p>a</p><!-- /wp:paragraph -->"
    );
    assert_eq!(
        from.root_ignored
            .as_ref()
            .and_then(|l| l.as_array())
            .map(<[_]>::len),
        Some(1)
    );
}

#[test]
fn a_classic_post_is_wrapped_and_unwrapped() {
    let dispatch = hooked(vec![("core/post-content", "last_child", "ext/l")]);
    let dispatch: Arc<dyn Dispatch> = Arc::new(dispatch);
    let from = scoped(&dispatch, || {
        from_post_object(
            b"plain",
            ("post", None),
            &Value::Null,
            Callback::Insert,
            b"theme",
        )
    });
    assert_eq!(from.content, b"plain<!-- wp:ext/l /-->");
}

#[test]
fn a_save_keeps_what_was_ignored() {
    let dispatch = hooked(vec![("core/post-content", "last_child", "ext/l")]);
    let dispatch: Arc<dyn Dispatch> = Arc::new(dispatch);
    let saved = scoped(&dispatch, || {
        for_save(
            b"<!-- wp:paragraph --><p>a</p><!-- /wp:paragraph -->",
            ("post", None),
            &Value::Null,
            b"theme",
        )
    });
    assert_eq!(
        saved.content,
        b"<!-- wp:paragraph --><p>a</p><!-- /wp:paragraph -->"
    );
    assert_eq!(
        encode_ignored(&saved.ignored.unwrap_or(Value::Null)),
        br#"["ext\/l"]"#
    );
}

#[test]
fn a_template_part_is_wrapped_for_its_children() {
    let dispatch = hooked(vec![("core/template-part", "last_child", "ext/l")]);
    let dispatch: Arc<dyn Dispatch> = Arc::new(dispatch);
    let out = scoped(&dispatch, || {
        in_template_part(
            b"<!-- wp:paragraph --><p>x</p><!-- /wp:paragraph -->",
            None,
            &Value::Null,
            Callback::Insert,
            b"theme",
        )
    });
    assert_eq!(
        out,
        b"<!-- wp:paragraph --><p>x</p><!-- /wp:paragraph --><!-- wp:ext/l /-->"
    );
}

#[test]
fn a_save_adds_to_what_the_post_ignored() {
    let dispatch = hooked(vec![("core/post-content", "last_child", "ext/l")]);
    let dispatch: Arc<dyn Dispatch> = Arc::new(dispatch);
    let saved = scoped(&dispatch, || {
        for_save(
            b"<!-- wp:paragraph --><p>a</p><!-- /wp:paragraph -->",
            ("post", Some(br#"["ext\/old"]"#)),
            &Value::Null,
            b"theme",
        )
    });
    assert_eq!(
        encode_ignored(&saved.ignored.unwrap_or(Value::Null)),
        br#"["ext\/old","ext\/l"]"#
    );
}

#[test]
fn a_null_multiple_allows_several() {
    let mut dispatch = hooked(vec![("core/post-title", "after", "ext/late")]);
    dispatch.null_multiple = vec!["ext/late"];
    let out = run(
        dispatch,
        "<!-- wp:post-title /--><!-- wp:post-title /-->",
        Callback::Insert,
    );
    assert_eq!(out.matches("<!-- wp:ext/late /-->").count(), 2, "{out}");
}

#[test]
fn a_save_with_nothing_hooked_still_serializes() {
    // No extension: the algorithm still gives the theme to a template part
    // and writes the markup in its canonical form.
    let saved = for_save(
        br#"<!-- wp:template-part {"slug":"x"} /-->"#,
        ("post", None),
        &Value::Null,
        b"theme",
    );
    assert_eq!(
        saved.content,
        br#"<!-- wp:template-part {"slug":"x","theme":"theme"} /-->"#
    );
    assert!(saved.ignored.is_none());
}

#[test]
fn a_save_with_nothing_hooked_keeps_the_ignored_list() {
    let saved = for_save(
        b"<!-- wp:paragraph --><p>a</p><!-- /wp:paragraph -->",
        ("post", Some(br#"{"1":"ext\/a","3":"ext\/b"}"#)),
        &Value::Null,
        b"theme",
    );
    assert_eq!(
        saved.content,
        b"<!-- wp:paragraph --><p>a</p><!-- /wp:paragraph -->"
    );
    assert_eq!(
        encode_ignored(&saved.ignored.unwrap_or(Value::Null)),
        br#"["ext\/a","ext\/b"]"#
    );
}

#[test]
fn an_edit_read_with_nothing_hooked_serializes_too() {
    let from = from_post_object_always(
        br#"<!-- wp:template-part {"slug":"x"} /-->"#,
        ("post", Some(br#"["ext\/a"]"#)),
        &Value::Null,
        Callback::InsertAndSet,
        b"theme",
    );
    assert_eq!(
        from.content,
        br#"<!-- wp:template-part {"slug":"x","theme":"theme"} /-->"#
    );
    assert_eq!(
        encode_ignored(&from.root_ignored.unwrap_or(Value::Null)),
        br#"["ext\/a"]"#
    );
}

#[test]
fn several_blocks_hooked_in_one_place_keep_their_order() {
    let dispatch = hooked(vec![
        ("core/post-title", "after", "ext/a"),
        ("core/post-title", "after", "ext/b"),
    ]);
    let out = run(dispatch, "<!-- wp:post-title /-->", Callback::Insert);
    assert_eq!(
        out,
        "<!-- wp:post-title /--><!-- wp:ext/a /--><!-- wp:ext/b /-->"
    );
}

#[test]
fn a_block_a_filter_answers_oddly_is_taken_as_far_as_it_goes() {
    let mut dispatch = hooked(vec![("core/post-title", "after", "ext/weird")]);
    dispatch.weird = 1;
    let out = run(dispatch, "<!-- wp:post-title /-->", Callback::Insert);
    assert_eq!(out, "<!-- wp:post-title /--><!-- wp:ext/w /-->");
    let mut dispatch = hooked(vec![("core/post-title", "after", "ext/weird")]);
    dispatch.weird = 2;
    let out = run(dispatch, "<!-- wp:post-title /-->", Callback::Insert);
    assert!(out.starts_with("<!-- wp:post-title /-->"), "{out}");
}

#[test]
fn what_the_types_filter_answers_that_is_no_name_is_left_out() {
    let mut dispatch = hooked(vec![("core/post-title", "after", "ext/late")]);
    dispatch.adds = true;
    dispatch.odd = true;
    let out = run(dispatch, "<!-- wp:post-title /-->", Callback::Insert);
    assert!(out.contains("<!-- wp:ext/late /-->"), "{out}");
    assert!(out.contains("<!-- wp:ext/unknown /-->"), "{out}");
}

#[test]
fn a_block_a_filter_takes_out_is_not_inserted_or_ignored() {
    let mut dispatch = hooked(vec![("core/post-title", "after", "ext/gone")]);
    dispatch.suppresses = true;
    let out = run(dispatch, "<!-- wp:post-title /-->", Callback::Insert);
    assert_eq!(out, "<!-- wp:post-title /-->");
    let mut dispatch = hooked(vec![("core/post-title", "after", "ext/gone")]);
    dispatch.suppresses = true;
    let out = run(dispatch, "<!-- wp:post-title /-->", Callback::InsertAndSet);
    assert_eq!(
        out,
        r#"<!-- wp:post-title {"metadata":{"ignoredHookedBlocks":[]}} /-->"#
    );
}

#[test]
fn a_template_part_keeps_what_it_ignored() {
    let dispatch: Arc<dyn Dispatch> =
        Arc::new(hooked(vec![("core/template-part", "last_child", "ext/l")]));
    let ignored = json_decode(br#"["ext\/old"]"#);
    let out = scoped(&dispatch, || {
        in_template_part(
            b"<!-- wp:paragraph --><p>a</p><!-- /wp:paragraph -->",
            ignored.as_ref(),
            &Value::Null,
            Callback::InsertAndSet,
            b"theme",
        )
    });
    assert!(
        out.ends_with(b"<!-- wp:ext/l /-->"),
        "{}",
        String::from_utf8_lossy(&out)
    );
}

#[test]
fn a_post_is_left_as_it_is_while_nothing_is_hooked() {
    let from = from_post_object(
        b"<p>x</p>",
        ("post", None),
        &Value::Null,
        Callback::Insert,
        b"theme",
    );
    assert_eq!(from.content, b"<p>x</p>");
    assert!(from.root_ignored.is_none());
}

#[test]
fn a_block_a_filter_answers_whole_is_inserted_whole() {
    let mut dispatch = hooked(vec![("core/post-title", "after", "ext/weird")]);
    dispatch.weird = 3;
    let out = run(dispatch, "<!-- wp:post-title /-->", Callback::Insert);
    assert_eq!(
        out,
        r#"<!-- wp:post-title /--><!-- wp:ext/w {"a":1} --><p><!-- wp:ext/i /--><!-- /wp:ext/w -->"#
    );
}

#[test]
fn an_anchor_keeps_the_other_metadata_it_had() {
    let dispatch = hooked(vec![("core/post-title", "after", "ext/a")]);
    let content =
        r#"<!-- wp:post-title {"metadata":{"name":"T","ignoredHookedBlocks":["ext/old"]}} /-->"#;
    let out = run(dispatch, content, Callback::InsertAndSet);
    assert_eq!(
        out,
        r#"<!-- wp:post-title {"metadata":{"name":"T","ignoredHookedBlocks":["ext/old","ext/a"]}} /--><!-- wp:ext/a /-->"#
    );
}

#[test]
fn a_block_of_one_instance_is_left_out_where_the_content_has_it() {
    let mut dispatch = hooked(vec![
        ("core/post-title", "after", "ext/one"),
        ("core/post-title", "after", "ext/many"),
    ]);
    dispatch.single = vec!["ext/one"];
    // At the top level, and inside another block.
    for content in [
        "<!-- wp:post-title /--><!-- wp:ext/one /-->",
        "<!-- wp:post-title /--><!-- wp:group --><div><!-- wp:ext/one /--></div><!-- /wp:group -->",
    ] {
        let mut dispatch = hooked(vec![
            ("core/post-title", "after", "ext/one"),
            ("core/post-title", "after", "ext/many"),
        ]);
        dispatch.single = vec!["ext/one"];
        let out = run(dispatch, content, Callback::Insert);
        assert_eq!(out.matches("wp:ext/one /").count(), 1, "{out}");
        assert!(out.contains("<!-- wp:ext/many /-->"), "{out}");
    }
    let out = run(
        dispatch,
        "<!-- wp:post-title /--><!-- wp:post-title /-->",
        Callback::Insert,
    );
    assert_eq!(out.matches("wp:ext/many /").count(), 2, "{out}");
    assert_eq!(out.matches("wp:ext/one /").count(), 1, "{out}");
}

#[test]
fn only_a_template_part_without_a_theme_is_given_one() {
    let dispatch = hooked(vec![("core/post-title", "after", "ext/a")]);
    let content = r#"<!-- wp:template-part {"slug":"h","theme":"mine"} /--><!-- wp:paragraph --><p>x</p><!-- /wp:paragraph -->"#;
    assert_eq!(run(dispatch, content, Callback::Insert), content);
}

#[test]
fn first_and_last_child_go_by_the_first_and_last_of_several() {
    let dispatch = hooked(vec![
        ("core/group", "first_child", "ext/f"),
        ("core/group", "last_child", "ext/l"),
    ]);
    let p = "<!-- wp:paragraph --><p>x</p><!-- /wp:paragraph -->";
    let content = format!("<!-- wp:group --><div>{p}{p}{p}</div><!-- /wp:group -->");
    let out = run(dispatch, &content, Callback::Insert);
    assert_eq!(out.matches("wp:ext/f /").count(), 1, "{out}");
    assert_eq!(out.matches("wp:ext/l /").count(), 1, "{out}");
    assert!(
        out.contains("<!-- wp:ext/f /--><!-- wp:paragraph -->"),
        "{out}"
    );
    assert!(
        out.contains("<!-- /wp:paragraph --><!-- wp:ext/l /-->"),
        "{out}"
    );
}

#[test]
fn a_navigation_is_hooked_in_its_own_wrapper() {
    let dispatch: Arc<dyn Dispatch> = Arc::new(hooked(vec![
        ("core/navigation", "last_child", "ext/a"),
        ("core/post-content", "last_child", "ext/b"),
    ]));
    let from = |post_type: &str| {
        scoped(&dispatch, || {
            from_post_object(
                b"<!-- wp:paragraph --><p>x</p><!-- /wp:paragraph -->",
                (post_type, None),
                &Value::Null,
                Callback::InsertAndSet,
                b"theme",
            )
        })
    };
    let navigation = from("wp_navigation");
    let content = String::from_utf8(navigation.content).unwrap();
    assert!(
        content.contains("wp:ext/a /") && !content.contains("wp:ext/b /"),
        "{content}"
    );
    let post = String::from_utf8(from("post").content).unwrap();
    assert!(
        post.contains("wp:ext/b /") && !post.contains("wp:ext/a /"),
        "{post}"
    );
    // What the wrapper ignored is what the post's meta is given.
    let ignored = from("post").root_ignored.unwrap();
    assert_eq!(json_encode(&ignored).unwrap(), br#"["ext\/b"]"#);
}

#[test]
fn a_template_is_handed_to_hooks_whole() {
    let template = TemplateFields {
        theme: b"theme",
        slug: b"slug",
        kind: "wp_template",
        area: None,
        title: b"Title",
        description: b"About",
        status: "publish",
        source: "theme",
        content: b"<p>x</p>",
    };
    let context = template_context(&template);
    let field = |name: &str| context.get_str(name).cloned();
    let text = |value: &str| Some(Value::String(value.as_bytes().to_vec()));
    assert_eq!(field("id"), text("theme//slug"));
    assert_eq!(field("theme"), text("theme"));
    assert_eq!(field("slug"), text("slug"));
    assert_eq!(field("type"), text("wp_template"));
    assert_eq!(field("title"), text("Title"));
    assert_eq!(field("description"), text("About"));
    assert_eq!(field("status"), text("publish"));
    assert_eq!(field("source"), text("theme"));
    assert_eq!(field("content"), text("<p>x</p>"));
    assert!(field("area").is_none());
    let part = TemplateFields {
        kind: "wp_template_part",
        area: Some(b"header"),
        ..template
    };
    assert_eq!(
        template_context(&part).get_str("area"),
        text("header").as_ref()
    );
}

/// PHP's `array_unique()` keeps the keys of the first of each, so a repeat
/// before a new value leaves a gap and the list is an object in JSON.
#[test]
fn a_repeat_leaves_a_gap_in_the_ignored_list() {
    let dispatch = hooked(vec![("core/post-title", "after", "ext/a")]);
    let content =
        r#"<!-- wp:post-title {"metadata":{"ignoredHookedBlocks":["ext/a","ext/a","ext/b"]}} /-->"#;
    let out = run(dispatch, content, Callback::InsertAndSet);
    assert!(
        out.starts_with(r#"<!-- wp:post-title {"metadata":{"ignoredHookedBlocks":{"0":"ext/a","2":"ext/b"}}} /-->"#),
        "{out}"
    );
}

#[test]
fn a_save_keeps_the_gaps_of_the_merge() {
    let dispatch: Arc<dyn Dispatch> =
        Arc::new(hooked(vec![("core/post-content", "last_child", "ext/a")]));
    let save = |meta: Option<&[u8]>| {
        let saved = scoped(&dispatch, || {
            for_save(
                b"<!-- wp:paragraph --><p>x</p><!-- /wp:paragraph -->",
                ("post", meta),
                &Value::Null,
                b"theme",
            )
        });
        json_encode(&saved.ignored.unwrap()).unwrap()
    };
    assert_eq!(save(None), br#"["ext\/a"]"#);
    assert_eq!(
        save(Some(br#"["ext\/a","ext\/a","ext\/b"]"#)),
        br#"["ext\/a","ext\/b"]"#
    );
    assert_eq!(save(Some(br#"["ext\/b"]"#)), br#"["ext\/b","ext\/a"]"#);
    assert_eq!(
        save(Some(br#"["ext\/b","ext\/a","ext\/b"]"#)),
        br#"["ext\/b","ext\/a"]"#
    );
    // `array_merge()` numbers the values again before the merge, so a repeat
    // in the meta's own list is no gap in the end.
    assert_eq!(
        save(Some(br#"["ext\/a","ext\/a","ext\/c"]"#)),
        br#"["ext\/a","ext\/c"]"#
    );
}

#[test]
fn a_navigation_save_is_hooked_in_its_own_wrapper() {
    let dispatch: Arc<dyn Dispatch> = Arc::new(hooked(vec![
        ("core/navigation", "last_child", "ext/a"),
        ("core/post-content", "last_child", "ext/b"),
        ("core/block", "last_child", "ext/c"),
    ]));
    let save = |post_type: &str| {
        let saved = scoped(&dispatch, || {
            for_save(
                b"<!-- wp:paragraph --><p>x</p><!-- /wp:paragraph -->",
                (post_type, None),
                &Value::Null,
                b"theme",
            )
        });
        json_encode(&saved.ignored.unwrap()).unwrap()
    };
    assert_eq!(save("wp_navigation"), br#"["ext\/a"]"#);
    assert_eq!(save("wp_block"), br#"["ext\/c"]"#);
    assert_eq!(save("post"), br#"["ext\/b"]"#);
}

#[test]
fn content_with_no_block_markup_is_a_classic_block_to_the_hooks() {
    let dispatch: Arc<dyn Dispatch> = Arc::new(hooked(vec![("core/freeform", "after", "ext/a")]));
    let from = |content: &[u8]| {
        scoped(&dispatch, || {
            from_post_object(
                content,
                ("post", None),
                &Value::Null,
                Callback::Insert,
                b"theme",
            )
        })
    };
    let classic = String::from_utf8(from(b"<p>x</p>").content).unwrap();
    assert_eq!(classic, "<p>x</p><!-- wp:ext/a /-->");
    // Markup of blocks is not one.
    let blocks = from(b"<!-- wp:paragraph --><p>x</p><!-- /wp:paragraph -->");
    assert!(!String::from_utf8(blocks.content).unwrap().contains("ext/a"));
}

#[test]
fn a_classic_block_the_algorithm_changed_stays_as_it_came_out() {
    // Setting the ignored list changes the classic block's own markup, so the
    // content is not found in it to be put back.
    let dispatch: Arc<dyn Dispatch> = Arc::new(hooked(vec![("core/freeform", "after", "ext/a")]));
    let out = scoped(&dispatch, || {
        from_post_object(
            b"<p>x</p>",
            ("post", None),
            &Value::Null,
            Callback::Set,
            b"theme",
        )
    });
    let content = String::from_utf8(out.content).unwrap();
    assert!(content.contains("ignoredHookedBlocks"), "{content}");
}

#[test]
fn the_filtered_metadata_decides_whether_a_block_may_repeat() {
    let mut dispatch = hooked(vec![("core/post-title", "after", "ext/late")]);
    dispatch.one_only = true;
    let out = run(
        dispatch,
        "<!-- wp:post-title /--><!-- wp:post-title /-->",
        Callback::Insert,
    );
    assert_eq!(out.matches("<!-- wp:ext/late /-->").count(), 1, "{out}");
}

#[test]
fn a_metadata_that_is_no_array_is_left_as_it_is() {
    // PHP's nested assignment writes nothing into a scalar.
    let dispatch = hooked(vec![("core/post-title", "after", "ext/a")]);
    let content = r#"<!-- wp:post-title {"metadata":true} /-->"#;
    let out = run(dispatch, content, Callback::Set);
    assert_eq!(out, content);
}

#[test]
fn a_single_instance_block_is_placed_once_a_run() {
    // The closure PHP adds is made afresh for each run of the algorithm and
    // keeps its static list there alone (`reference/plugins/blocks-golden.sh`
    // has a blog home put the block in each of its posts).
    let dispatch: Arc<dyn Dispatch> = Arc::new(Hooked {
        single: vec!["ext/late"],
        ..hooked(vec![("core/post-title", "after", "ext/late")])
    });
    let hook = |content: &str| {
        let out = apply_block_hooks_to_content(
            content.as_bytes(),
            &Value::Null,
            Callback::Insert,
            b"theme",
        );
        String::from_utf8(out).unwrap_or_default()
    };
    let (first, second) = scoped(&dispatch, || {
        (
            hook("<!-- wp:post-title /--><!-- wp:post-title /-->"),
            hook("<!-- wp:post-title /-->"),
        )
    });
    assert_eq!(first.matches("wp:ext/late").count(), 1, "{first}");
    assert_eq!(second.matches("wp:ext/late").count(), 1, "{second}");
}

#[test]
fn a_core_block_of_one_instance_the_filter_adds_goes_once() {
    let mut dispatch = hooked(Vec::new());
    dispatch.core = true;
    let out = run(
        dispatch,
        "<!-- wp:post-title /--><!-- wp:post-title /-->",
        Callback::Insert,
    );
    assert_eq!(out.matches("<!-- wp:more /-->").count(), 1, "{out}");
}

#[test]
fn a_block_a_filter_answers_that_is_no_array_is_left_out() {
    let mut dispatch = hooked(vec![("core/post-title", "after", "ext/weird")]);
    dispatch.weird = 4;
    let out = run(dispatch, "<!-- wp:post-title /-->", Callback::Insert);
    assert_eq!(out, "<!-- wp:post-title /-->");
}
