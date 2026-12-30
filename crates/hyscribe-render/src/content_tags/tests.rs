// SPDX-License-Identifier: AGPL-3.0-or-later

use hyscribe_testkit::unhex;
use sha2::{Digest, Sha256};

use super::*;
use crate::fixture::ThemeTestData;

/// Every case of `reference/content-tags/golden.sh`, by hash: the
/// fixture's content is not ours to commit.
#[test]
fn matches_php() {
    let site = ThemeTestData {
        home: b"http://127.0.0.1:8081".to_vec(),
    };
    let golden = include_str!("../../tests/golden/content-tags.tsv");
    let mut failures = Vec::new();
    for line in golden.lines() {
        let fields: Vec<&str> = line.split('\t').collect();
        let loading = Loading::in_the_loop(fields[1] == "1");
        // A post ID, or our own content in hex.
        let content = match fields[0].parse::<u64>() {
            Ok(id) => site.post(id).unwrap().content,
            Err(_) => unhex(fields[0]),
        };
        let ours = wp_filter_content_tags(&site, &loading, &content);
        let hash: String = Sha256::digest(&ours)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        if hash != fields[2] {
            // Only names and hashes: the fixture's content must not reach logs; `RAW=1`
            // on the golden script shows PHP's HTML locally.
            failures.push(format!("{} loop {}: ours {hash}", fields[0], fields[1]));
        }
    }
    assert!(
        failures.is_empty(),
        "{} differ:\n{}",
        failures.len(),
        failures[..failures.len().min(2)].join("\n")
    );
    assert_eq!(golden.lines().count(), 66);
}

#[test]
fn edge_cases() {
    use crate::fixture::{attachment, meta, site};
    let mut site = site(vec![]);
    site.posts = (40..=42)
        .map(|id| attachment(id, "image/jpeg", ""))
        .collect();
    site.meta = vec![
        (
            40,
            "_wp_attachment_metadata",
            meta(r#"{"file":"2020/z.jpg","width":10,"height":20}"#),
        ),
        (
            41,
            "_wp_attachment_metadata",
            meta(
                r#"{"file":"2020/e-e1234567890123.jpg","width":100,"height":50,"sizes":{"m":{"file":"e-e1234567890123-50x25.jpg","width":50,"height":25}}}"#,
            ),
        ),
        (
            42,
            "_wp_attachment_metadata",
            meta(
                r#"{"file":"t.jpg","width":100,"height":50,"sizes":{"m":{"file":"t-50x25.jpg","width":50,"height":25}}}"#,
            ),
        ),
    ];
    let filtered = |content: &str| {
        String::from_utf8(wp_filter_content_tags(
            &site,
            &Loading::default(),
            content.as_bytes(),
        ))
        .unwrap()
    };
    let u = "http://s.test/wp-content/uploads";
    // No sizes and another file: no dimensions.
    assert_eq!(
        filtered(&format!(
            r#"<img src="{u}/2020/other.jpg" class="wp-image-40">"#
        )),
        format!(r#"<img decoding="async" src="{u}/2020/other.jpg" class="wp-image-40">"#)
    );
    // A style width that is not in pixels leaves the size alone.
    assert_eq!(
        filtered(&format!(
            r#"<img src="{u}/2020/z.jpg" class="wp-image-40" style="width: auto;">"#
        )),
        format!(
            r#"<img loading="lazy" decoding="async" width="10" height="20" src="{u}/2020/z.jpg" class="wp-image-40" style="width: auto;">"#
        )
    );
    // Edited since it was inserted: no srcset.
    assert_eq!(
        filtered(&format!(
            r#"<img src="{u}/2020/e.jpg" class="wp-image-41" width="100" height="50">"#
        )),
        format!(
            r#"<img loading="lazy" decoding="async" src="{u}/2020/e.jpg" class="wp-image-41" width="100" height="50">"#
        )
    );
    // A tab after the name: none of the replacements find `<img `.
    let tab = format!("<img\tsrc=\"{u}/t.jpg\" class=\"wp-image-42\" width=\"100\" height=\"50\">");
    assert_eq!(filtered(&tab), tab);
    // A vertical tab ends the name for the regular expression, not for HTML.
    let vertical = "<img\x0bsrc=\"a.jpg\" width=\"1\" height=\"1\">";
    assert_eq!(filtered(vertical), vertical);
}

/// A width or height PHP's patterns do not read, empty or with a unit,
/// leaves an image out of the content's media count; quotes may differ.
#[test]
fn unread_sizes_do_not_count() {
    let site = crate::fixture::site(vec![]);
    let big = r#"<img src="b.jpg" width="300" height="300">"#;
    let filtered = |first: &str| {
        // Distinct tags: each is filtered once however often it repeats.
        let content = [1, 2, 3]
            .map(|n| first.replace("a.jpg", &format!("a{n}.jpg")))
            .concat()
            + big;
        let ours = wp_filter_content_tags(&site, &Loading::in_the_loop(true), content.as_bytes());
        String::from_utf8(ours).unwrap()
    };
    for unread in [
        r#"<img src="a.jpg" width="" height="">"#,
        r#"<img src="a.jpg" width="12px" height="12px">"#,
    ] {
        assert!(filtered(unread).ends_with(r#"<img fetchpriority="high" decoding="async" src="b.jpg" width="300" height="300">"#), "{unread}");
    }
    let mixed = filtered(r#"<img src="a.jpg" width="12' height='12">"#);
    assert!(
        mixed.ends_with(
            r#"<img loading="lazy" decoding="async" src="b.jpg" width="300" height="300">"#
        ),
        "{mixed}"
    );
}

/// Sizes PHP sets aside: a zero dimension, an empty source, a style
/// width found after one it cannot read, and a given width of 0.
#[test]
fn sizes_set_aside() {
    use crate::fixture::{attachment, meta, site};
    let mut site = site(vec![]);
    site.posts = (43..=46)
        .map(|id| attachment(id, "image/jpeg", ""))
        .collect();
    site.meta = vec![
        (
            43,
            "_wp_attachment_metadata",
            meta(r#"{"file":"2020/w.jpg","width":0,"height":20}"#),
        ),
        (
            44,
            "_wp_attachment_metadata",
            meta(
                r#"{"file":"y.jpg","width":10,"height":10,"sizes":{"e":{"file":"","width":5,"height":5}}}"#,
            ),
        ),
        (
            45,
            "_wp_attachment_metadata",
            meta(
                r#"{"file":"2020/s.jpg","width":100,"height":50,"sizes":{"m":{"file":"s-50x25.jpg","width":50,"height":25}}}"#,
            ),
        ),
        (
            46,
            "_wp_attachment_metadata",
            meta(r#"{"file":"2020/z.jpg","width":10,"height":20}"#),
        ),
    ];
    let filtered = |content: &str| {
        String::from_utf8(wp_filter_content_tags(
            &site,
            &Loading::default(),
            content.as_bytes(),
        ))
        .unwrap()
    };
    let u = "http://s.test/wp-content/uploads";
    assert_eq!(
        filtered(&format!(
            r#"<img src="{u}/2020/w.jpg" class="wp-image-43">"#
        )),
        format!(r#"<img decoding="async" src="{u}/2020/w.jpg" class="wp-image-43">"#)
    );
    let empty = r#"<img src="" class="wp-image-44" width="5" height="5">"#;
    assert_eq!(
        filtered(empty),
        format!(
            r#"<img loading="lazy" decoding="async"{}"#,
            empty.trim_start_matches("<img")
        )
    );
    assert_eq!(
        filtered(&format!(
            r#"<img src="{u}/2020/z.jpg" class="wp-image-46" style="width:px;" style="width: 5px;">"#
        )),
        format!(
            r#"<img loading="lazy" decoding="async" width="5" height="10" src="{u}/2020/z.jpg" class="wp-image-46" style="width:px;" style="width: 5px;">"#
        )
    );
    assert_eq!(
        filtered(&format!(
            r#"<img src="{u}/2020/s.jpg" class="wp-image-45" width="0" height="5">"#
        )),
        format!(
            r#"<img loading="lazy" decoding="async" src="{u}/2020/s.jpg" class="wp-image-45" width="0" height="5" srcset="{u}/2020/s.jpg 100w, {u}/2020/s-50x25.jpg 50w" sizes="auto, (max-width: 100px) 100vw, 100px" />"#
        )
    );
}

/// The `sizes` that `wp_calculate_image_sizes` answers is the one added
/// where the image has none, with no `sizes` for an answer that is no
/// string and none at all for an empty one; `wp_img_tag_add_auto_sizes`
/// can keep a lazy image from sizing itself.
#[test]
fn the_sizes_filters_change_the_tag() {
    use crate::fixture::{attachment, meta, site};
    let mut site = site(vec![]);
    site.posts = vec![attachment(45, "image/jpeg", "")];
    let stored = r#"{"file":"2020/s.jpg","width":100,"height":50,"sizes":{"m":{"file":"s-50x25.jpg","width":50,"height":25}}}"#;
    site.meta = vec![(45, "_wp_attachment_metadata", meta(stored))];
    let u = "http://s.test/wp-content/uploads";
    let srcset = format!(r#" srcset="{u}/2020/s.jpg 100w, {u}/2020/s-50x25.jpg 50w""#);
    let tag = |extra: &str| {
        format!(r#"<img src="{u}/2020/s.jpg" class="wp-image-45" width="100" height="50"{extra}>"#)
    };
    let filtered = |content: &str, answers: &[(&str, Value)]| {
        let (html, fired) = hyscribe_testkit::hooks::recorded(answers, || {
            wp_filter_content_tags(&site, &Loading::default(), content.as_bytes())
        });
        (String::from_utf8(html).unwrap(), fired)
    };
    let lazy = r#"<img loading="lazy" decoding="async" "#;
    let text = |text: &str| Value::String(text.as_bytes().to_vec());
    let (html, fired) = filtered(&tag(""), &[("wp_calculate_image_sizes", text("9vw"))]);
    let wanted = format!(
        r#"{lazy}src="{u}/2020/s.jpg" class="wp-image-45" width="100" height="50"{srcset} sizes="auto, 9vw" />"#
    );
    assert_eq!(html, wanted);
    let asked = fired
        .iter()
        .find(|f| f.0 == "wp_calculate_image_sizes")
        .unwrap();
    assert_eq!(asked.2[3], Value::Int(45));
    // A tag with a `sizes` is not asked for one.
    let (_, fired) = filtered(&tag(r#" sizes="1vw""#), &[]);
    assert!(fired.iter().all(|f| f.0 != "wp_calculate_image_sizes"));
    let (html, _) = filtered(&tag(""), &[("wp_calculate_image_sizes", Value::Int(7))]);
    assert!(html.contains(&format!("{srcset} />")), "{html}");
    for none in [Value::Bool(false), text(""), text("0")] {
        let (html, _) = filtered(&tag(""), &[("wp_calculate_image_sizes", none)]);
        assert!(!html.contains("srcset"), "{html}");
    }
    let off = [("wp_img_tag_add_auto_sizes", Value::Bool(false))];
    let (html, _) = filtered(&tag(""), &off);
    assert!(
        html.ends_with(r#" sizes="(max-width: 100px) 100vw, 100px" />"#),
        "{html}"
    );
}

#[test]
fn filters_on_its_own() {
    let site = crate::fixture::site(vec![]);
    let image = br#"<img src="a.jpg" width="9" height="9">"#;
    assert_eq!(
        filter(&site, image, false),
        br#"<img loading="lazy" decoding="async" src="a.jpg" width="9" height="9">"#
    );
    assert_eq!(
        filter(&site, image, true),
        br#"<img decoding="async" src="a.jpg" width="9" height="9">"#
    );
    // Without both sizes there is no loading attribute.
    assert_eq!(
        filter(&site, br#"<img src="a.jpg" width="9">"#, false),
        br#"<img decoding="async" src="a.jpg" width="9">"#
    );
}

/// Given priorities and mixed quotes, seen through the next image.
#[test]
fn given_priorities() {
    let site = crate::fixture::site(vec![]);
    let big = r#"<img src="b.jpg" width="300" height="300">"#;
    let last = |first: &str, copies: usize| {
        let content: String = (1..=copies)
            .map(|n| first.replace("a.jpg", &format!("a{n}.jpg")))
            .collect::<String>()
            + big;
        let ours = wp_filter_content_tags(&site, &Loading::in_the_loop(true), content.as_bytes());
        let ours = String::from_utf8(ours).unwrap();
        ours.rsplit("<img")
            .next()
            .map(|s| format!("<img{s}"))
            .unwrap()
    };
    let high =
        r#"<img fetchpriority="high" decoding="async" src="b.jpg" width="300" height="300">"#;
    let plain = r#"<img decoding="async" src="b.jpg" width="300" height="300">"#;
    // Low priority images do not count.
    assert_eq!(
        last(
            r#"<img src="a.jpg" width="300" height="300" fetchpriority="low">"#,
            3
        ),
        high
    );
    // A lazy high priority image leaves the flag.
    assert_eq!(
        last(
            r#"<img src="a.jpg" width="300" height="300" fetchpriority="high" loading="lazy">"#,
            1
        ),
        high
    );
    // One in the viewport takes it.
    assert_eq!(
        last(
            r#"<img src="a.jpg" width="300" height="300" fetchpriority="high">"#,
            1
        ),
        plain
    );
    assert_eq!(
        filter(&site, br#"<img src="a.jpg" width="9" height='9'>"#, false),
        br#"<img decoding="async" src="a.jpg" width="9" height='9'>"#
    );
}

/// Negative stored sizes give no `srcset`; a null `file` is not set.
#[test]
fn negative_and_null_metadata() {
    use crate::fixture::{attachment, meta, site};
    let mut site = site(vec![]);
    site.posts = vec![
        attachment(60, "image/jpeg", ""),
        attachment(61, "image/jpeg", ""),
    ];
    site.meta = vec![
        (
            60,
            "_wp_attachment_metadata",
            meta(
                r#"{"file":"a.jpg","width":-300,"height":-150,"sizes":{"s":{"file":"a-150x75.jpg","width":150,"height":75},"m":{"file":"a-200x100.jpg","width":200,"height":100}}}"#,
            ),
        ),
        (
            61,
            "_wp_attachment_metadata",
            meta(r#"{"file":null,"width":640,"height":480}"#),
        ),
    ];
    let filtered = |content: &str| {
        String::from_utf8(wp_filter_content_tags(
            &site,
            &Loading::default(),
            content.as_bytes(),
        ))
        .unwrap()
    };
    let u = "http://s.test/wp-content/uploads";
    assert_eq!(
        filtered(&format!(r#"<img src="{u}/a.jpg" class="wp-image-60">"#)),
        format!(
            r#"<img decoding="async" width="-300" height="-150" src="{u}/a.jpg" class="wp-image-60">"#
        )
    );
    assert_eq!(
        filtered(r#"<img src="x.jpg" class="wp-image-61">"#),
        r#"<img decoding="async" src="x.jpg" class="wp-image-61">"#
    );
}

/// Tags that never close, and `<` that opens none of them, are each looked
/// at once.
#[test]
fn tags_are_found_in_linear_time() {
    let site = ThemeTestData { home: Vec::new() };
    for open in ["<", "<img ", "<iframe\t"] {
        let content = open.repeat(400_000).into_bytes();
        assert_eq!(filter(&site, &content, false), content);
    }
}

fn text(s: &str) -> Value {
    Value::String(s.as_bytes().to_vec())
}

#[test]
fn filters_see_each_distinct_image_after_auto_sizes_and_gate_iframes_first() {
    use hyscribe_testkit::hooks::recorded;
    let site = crate::fixture::site(vec![]);
    let img = r#"<img class="wp-image-8" src="a?1" width="2" height="3" sizes="2px">"#;
    let frame = r#"<iframe width="1" height="2" src="b">"#;
    let input = format!("{img}{frame}{img}");
    let run = || filter(&site, input.as_bytes(), false);
    let (html, fired) = recorded(&[("wp_content_img_tag", text("ok"))], run);
    assert_eq!(
        html,
        br#"ok<iframe loading="lazy" width="1" height="2" src="b">ok"#
    );
    let lazy = "wp_lazy_loading_enabled";
    let pre = "pre_wp_get_loading_optimization_attributes";
    let post = "wp_get_loading_optimization_attributes";
    let names: Vec<_> = fired.iter().map(|call| call.0.as_str()).collect();
    assert_eq!(
        names,
        [
            lazy,
            pre,
            lazy,
            post,
            lazy,
            "wp_img_tag_add_auto_sizes",
            "wp_content_img_tag",
            pre,
            lazy,
            post
        ]
    );
    let context = text("the_content");
    for (at, tag) in [(0, "iframe"), (2, "img"), (4, "img"), (8, "iframe")] {
        assert_eq!(fired[at].1, Value::Bool(true));
        assert_eq!(fired[at].2, [text(tag), context.clone()]);
    }
    let attrs = |json: &str| hyscribe_phpser::json_decode(json.as_bytes()).unwrap();
    let image = attrs(
        r#"{"src":"a?1","width":2,"height":3,"loading":null,"fetchpriority":null,"decoding":null}"#,
    );
    assert_eq!(fired[1].1, Value::Bool(false));
    assert_eq!(fired[1].2, [text("img"), image, context.clone()]);
    assert_eq!(fired[3].2, fired[1].2);
    assert_eq!(
        fired[3].1,
        attrs(r#"{"decoding":"async","loading":"lazy"}"#)
    );
    assert_eq!(fired[6].2, [context.clone(), Value::Int(8)]);
    assert_eq!(
        fired[6].1,
        text(
            r#"<img loading="lazy" decoding="async" class="wp-image-8" src="a?1" width="2" height="3" sizes="auto, 2px">"#
        )
    );
    let sizes = attrs(r#"{"width":100,"height":100,"loading":null}"#);
    assert_eq!(fired[7].2, [text("iframe"), sizes, context]);
    assert_eq!(fired[9].1, attrs(r#"{"loading":"lazy"}"#));
    let (html, fired) = recorded(&[(lazy, Value::Int(0))], run);
    assert_eq!(
        html,
        input.replace("<img", r#"<img decoding="async""#).as_bytes()
    );
    assert_eq!(fired.iter().filter(|call| call.0 == pre).count(), 1);
    let (_, fired) = recorded(&[], || filter(&site, b"none", false));
    assert_eq!(fired.len(), 1);
    assert_eq!(fired[0].0, lazy);
}

#[test]
fn short_circuits_skip_counts_and_post_filters_and_attributes_are_escaped() {
    use hyscribe_testkit::hooks::recorded;
    let site = crate::fixture::site(vec![]);
    let img = br#"<img src="a" width="500" height="500">"#;
    let loading = Loading::in_the_loop(true);
    let run = || wp_filter_content_tags(&site, &loading, img);
    let dirty = hyscribe_phpser::json_decode(
        br#"{"loading":"a\"b","decoding":"<&","fetchpriority":"x>y","onclick":"x"}"#,
    )
    .unwrap();
    let pre = "pre_wp_get_loading_optimization_attributes";
    let post = "wp_get_loading_optimization_attributes";
    let (html, fired) = recorded(&[(pre, dirty.clone())], run);
    assert_eq!(html, br#"<img fetchpriority="x&gt;y" loading="a&quot;b" decoding="&lt;&amp;" src="a" width="500" height="500">"#);
    assert!(!fired.iter().any(|call| call.0 == post));
    let (overridden, counted) = recorded(&[(post, dirty.clone())], run);
    assert_eq!(overridden, html);
    assert!(
        counted
            .iter()
            .any(|call| call.0 == "wp_min_priority_img_pixels")
    );
    assert!(
        counted
            .iter()
            .any(|call| call.0 == "wp_omit_loading_attr_threshold")
    );
    let (_, fired) = recorded(&[], run);
    assert!(
        !fired
            .iter()
            .any(|call| call.0 == "wp_min_priority_img_pixels")
    );
    let (html, _) = recorded(
        &[
            (pre, dirty),
            ("wp_lazy_loading_enabled", Value::Bool(false)),
        ],
        run,
    );
    assert_eq!(
        html,
        br#"<img fetchpriority="x&gt;y" decoding="&lt;&amp;" src="a" width="500" height="500">"#
    );
    let frame = br#"<iframe src="f" width="2" height="3">"#;
    let run = || filter(&site, frame, false);
    for (answer, expected) in [("eager", "eager"), ("invalid", "lazy")] {
        let attr = Value::Array(vec![(
            hyscribe_phpser::Key::String(b"loading".to_vec()),
            text(answer),
        )]);
        let (html, _) = recorded(&[(pre, attr)], run);
        assert!(
            String::from_utf8(html)
                .unwrap()
                .contains(&format!("loading=\"{expected}\""))
        );
    }
}

#[test]
fn the_omit_threshold_is_shared_and_priority_counts_only_images() {
    let site = crate::fixture::site(vec![]);
    let loading = Loading::in_the_loop(true);
    let omit = "wp_omit_loading_attr_threshold";
    let pixels = "wp_min_priority_img_pixels";
    let answers = [(omit, Value::Int(2)), (pixels, Value::Int(6))];
    let (html, fired) = hyscribe_testkit::hooks::recorded(&answers, || {
        let first = br#"<iframe src="f" width="9" height="9"><img src="a" width="2" height="3">"#;
        let mut html = wp_filter_content_tags(&site, &loading, first);
        let last = br#"<img src="b" width="2" height="3">"#;
        html.extend(wp_filter_content_tags(&site, &loading.clone(), last));
        html
    });
    assert_eq!(html, br#"<iframe src="f" width="9" height="9"><img fetchpriority="high" decoding="async" src="a" width="2" height="3"><img loading="lazy" decoding="async" src="b" width="2" height="3">"#);
    let thresholds: Vec<_> = fired
        .into_iter()
        .filter(|call| call.0 == omit || call.0 == pixels)
        .collect();
    assert_eq!(
        thresholds,
        [
            (omit.into(), Value::Int(3), vec![]),
            (pixels.into(), Value::Int(50_000), vec![]),
        ]
    );
}

#[test]
fn even_ineligible_images_have_a_source_and_a_context_for_the_filters() {
    let site = crate::fixture::site(vec![]);
    let input = br#"<img ><img x><img SRC='single'><img src=bare><img src="x" decoding="sync">"#;
    for (context, name) in [
        (Filter::WidgetText, "widget_text_content"),
        (Filter::WidgetBlock, "widget_block_content"),
        (Filter::Part(b"footer"), "template_part_footer"),
        (Filter::Other("the_excerpt"), "the_excerpt"),
        (Filter::Template, "template"),
    ] {
        let (html, calls) = hyscribe_testkit::hooks::recorded(&[], || {
            filter_content_tags(&site, &Loading::default(), input, context)
        });
        assert_eq!(html, input);
        let posts: Vec<_> = calls.iter().filter(|call| call.0 == POST).collect();
        let sources: Vec<_> = posts
            .iter()
            .map(|call| call.2[1].get_str("src").unwrap().clone())
            .collect();
        assert_eq!(
            sources,
            [Value::Null, text("single"), text("bare>"), text("x")]
        );
        assert_eq!(posts[3].2[2], text(name));
        if context == Filter::Template {
            assert_eq!(posts[3].1, Value::Array(vec![]));
        } else {
            assert_eq!(posts[3].1, attributes([("decoding", text("sync"))]));
        }
        let images: Vec<_> = calls.iter().filter(|call| call.0 == IMAGE).collect();
        assert_eq!(images.len(), 4);
        assert_eq!(images[0].2, [text(name), Value::Int(0)]);
    }
}

#[test]
fn image_answers_are_bounded_even_when_one_tag_is_repeated() {
    let site = crate::fixture::site(vec![]);
    let tag = b"<img x>";
    let replace = |size, copies| {
        let answer = Value::String(vec![b'x'; size]);
        hyscribe_testkit::hooks::recorded(&[(IMAGE, answer)], || {
            filter(&site, &tag.repeat(copies), false)
        })
        .0
    };
    assert_eq!(replace(65_536, 1), vec![b'x'; 65_536]);
    assert_eq!(replace(tag.len(), 2), vec![b'x'; tag.len() * 2]);
    assert_eq!(replace(65_537, 1), tag);
    assert_eq!(replace(65_536, 129), tag.repeat(129));
    let boundary = tag.len() + 32_768;
    assert_eq!(replace(boundary, 256).len(), boundary * 256);
    assert_eq!(replace(boundary + 1, 256), tag.repeat(256));
    let (extension, _) = crate::recorder::Recorder::answering(&[IMAGE], "!");
    let html = hyscribe_model::hooks::scoped(&extension, || {
        template_tags(&site, &Loading::default(), tag.to_vec())
    });
    assert_eq!(html, b"<img x>!");
}

#[test]
fn each_image_filter_alone_limits_growth_across_all_copies() {
    let site = crate::fixture::site(vec![]);
    let tag = br#"<img src="a">"#;
    let decoding = attributes([("decoding", Value::String(vec![b'"'; 1024]))]);
    for (hook, answer, copies) in [
        (IMAGE, Value::String(vec![b'x'; 65_536]), 129),
        (PRE, decoding.clone(), 1400),
        (POST, decoding, 1400),
    ] {
        let extension = hyscribe_testkit::hooks::unrun(&[hook], Some(answer));
        let input = tag.repeat(copies);
        hyscribe_model::hooks::scoped(&extension, || {
            let single = filter(&site, tag, false);
            assert!(single.len() * copies > input.len() + 8_388_608, "{hook}");
            assert!(filter(&site, &input, false) == input, "{hook}");
        });
    }
}

#[test]
fn existing_loading_and_priority_survive_both_filters() {
    let site = crate::fixture::site(vec![]);
    for priority in ["high", "auto", "low"] {
        let tag = format!(
            r#"<img src="a" width="1" height="2" decoding="sync" loading="lazy" fetchpriority="{priority}">"#
        );
        let (html, calls) =
            hyscribe_testkit::hooks::recorded(&[], || filter(&site, tag.as_bytes(), true));
        assert_eq!(html, tag.as_bytes());
        let post = calls.iter().find(|call| call.0 == POST).unwrap();
        let mut attr = vec![
            ("decoding", text("sync")),
            ("fetchpriority", text(priority)),
        ];
        if priority != "low" {
            attr.push(("loading", text("lazy")));
        }
        let expected: Vec<_> = attr
            .into_iter()
            .map(|(key, value)| (Key::String(key.as_bytes().to_vec()), value))
            .collect();
        assert_eq!(post.1, Value::Array(expected));
        let lazy = calls.iter().filter(|call| call.0 == LAZY).count();
        assert_eq!(lazy, if priority == "low" { 2 } else { 3 });
    }
}
