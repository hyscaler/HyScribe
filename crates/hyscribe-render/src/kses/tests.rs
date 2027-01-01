// SPDX-License-Identifier: AGPL-3.0-or-later

use hyscribe_testkit::unhex;

use super::*;

/// The admin's list keeps a settings form and styles, and drops script.
#[test]
fn admin_markup_keeps_forms_and_drops_script() {
    let form = br#"<form method="post" action="options.php"><select name="s"><optgroup label="g"><option value="1" selected>One</option></optgroup></select><input type="checkbox" name="c" value="1" checked onclick="x()"></form>"#;
    let kept = String::from_utf8(wp_kses_admin(form)).unwrap();
    assert_eq!(
        kept,
        r#"<form action="options.php" method="post"><select name="s"><optgroup label="g"><option selected value="1">One</option></optgroup></select><input checked name="c" type="checkbox" value="1"></form>"#
    );
    let styled = br#"<style media="screen">.a{color:red}</style><link rel="stylesheet" href="https://e.test/a.css"><link rel="modulepreload" href="https://e.test/a.js">"#;
    let kept = String::from_utf8(wp_kses_admin(styled)).unwrap();
    assert_eq!(
        kept,
        r#"<style media="screen">.a{color:red}</style><link href="https://e.test/a.css" rel="stylesheet"><link href="https://e.test/a.js">"#
    );
    // The HTML API mode drops a refused script with its text, and writes
    // the attributes it keeps again in the order of their names.
    let script = br#"<p onmouseover="x()">a</p><script>alert(1)</script><a href="javascript:alert(1)">b</a>"#;
    let kept = String::from_utf8(wp_kses_admin(script)).unwrap();
    assert_eq!(kept, r#"<p>a</p><a href="alert(1)">b</a>"#);
    // The post list alone would break the form.
    assert!(
        !String::from_utf8(wp_kses_post(form, b""))
            .unwrap()
            .contains("<input")
    );
}

/// Every case of `reference/kses-post/golden.sh`. Its `serialize` lines
/// are the block parser's: WordPress 7.2 rewrote that parser over
/// `WP_Block_Processor`, and until its port lands the few lines it changed
/// are counted, not failed.
#[test]
fn matches_php() {
    let golden = include_str!("../../tests/golden/kses-post.tsv");
    let mut host = Vec::new();
    let mut failures = Vec::new();
    let mut parser_gap = 0;
    for line in golden.lines() {
        let fields: Vec<_> = line.split('\t').collect();
        let input = unhex(fields.get(1).unwrap());
        let (kind, ours) = match fields[0] {
            "host" => {
                host = input;
                continue;
            }
            "kses" => ("kses", wp_kses_post(&input, &host)),
            _ => ("serialize", serialize_blocks(&parse_blocks(&input))),
        };
        let php = unhex(fields[2]);
        if ours != php && kind == "serialize" {
            parser_gap += 1;
        } else if ours != php {
            failures.push(format!(
                "{kind} {:?}\n  php:  {:?}\n  ours: {:?}",
                String::from_utf8_lossy(&input),
                String::from_utf8_lossy(&php),
                String::from_utf8_lossy(&ours)
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "{} differ:\n{}",
        failures.len(),
        failures[..failures.len().min(8)].join("\n")
    );
    assert!(parser_gap <= 11, "{parser_gap}");
    assert!(golden.lines().count() > 6000);
}

#[test]
fn refiltering_stops_at_the_depth_limit() {
    let mut kses = Kses {
        allowed: &POST,
        upload_host: b"",
        budget: budget(0),
    };
    assert_eq!(
        kses.refilter(b"x", true, MAX_DEPTH - 1),
        Some(b"x".to_vec())
    );
    assert_eq!(kses.refilter(b"x", true, MAX_DEPTH), None);
    // The comment inside is one level deeper, past the limit.
    let comment = b"<!-- x -->";
    assert_eq!(
        kses.refilter(comment, true, MAX_DEPTH - 1),
        Some(Vec::new())
    );
}

#[test]
fn an_exhausted_budget_drops_the_token() {
    assert_eq!(budget(10), 4256);
    // Each pass costs the content's length and one.
    for (token, budget) in [(&b"<!-- x -->"[..], 0), (b"</ x>", 0), (b"</ >", 1)] {
        let mut kses = Kses {
            allowed: &POST,
            upload_host: b"",
            budget,
        };
        assert_eq!(kses.kses(token, true, 0), b"", "{token:?}");
    }
}

#[test]
fn limits_no_core_list_uses() {
    let allowed = AllowedHtml::from_json(
        br#"{"p":{"title":{"maxlen":5},"lang":{"REQUIRED":true,"Required":true},"cite":{"value_callback":"other"}},"1":true}"#,
    );
    // PHP would keep the short title; unported limits fail closed.
    assert_eq!(
        wp_kses(
            br#"<p title="x" lang="en" cite="http://h/a.pdf">a</p><1 x="y">"#,
            &allowed,
            b"h"
        ),
        br#"<p lang="en">a</p>&lt;1 x="y"&gt;"#
    );
    let nothing = AllowedHtml::from_json(b"null");
    assert_eq!(wp_kses(b"<p>x</p>", &nothing, b""), b"x");
}

/// HTTP requests render on 2 MiB worker stacks.
#[test]
fn the_deepest_blocks_fit_a_worker_stack() {
    let depth = crate::blocks::MAX_BLOCK_DEPTH;
    let document = [
        br#"<!-- wp:group {"a":{"b":"\u003ci\u003e"}} -->"#.repeat(depth),
        b"<!-- /wp:group -->".repeat(depth),
    ]
    .concat();
    let clean = std::thread::Builder::new()
        .stack_size(2 << 20)
        .spawn(move || wp_kses_post(&document, b""))
        .unwrap()
        .join()
        .unwrap();
    assert!(clean.starts_with(br#"<!-- wp:group {"a":{"b":"\u003ci\u003e"}} -->"#));
}

/// Block attributes nested in arrays, inside strings of block attributes
/// nested in arrays, nine levels down: one nesting budget across both
/// keeps them on a 2 MiB worker stack, and what lies past it is dropped.
/// The second fills most of the budget over seven levels and decodes a
/// deep document below them. The third is the worst case: eight levels of
/// an object and 63 arrays put a string at depth 8 and nesting 512, the
/// last the limits keep, and its delimiter decodes a document 511 deep
/// (510 arrays in an object, all `json_decode()` takes) on top of them.
/// The fourth fits both limits and is kept.
#[test]
fn arrays_nested_in_nested_delimiters_fit_a_worker_stack() {
    // Each level's arrays, the innermost level first.
    let nested = |arrays: &[usize]| {
        let mut text = "x".to_owned();
        for &depth in arrays {
            let json = text
                .replace('\\', "\\\\")
                .replace('"', "\\\"")
                .replace('-', "\\u002d")
                .replace('<', "\\u003c");
            text = format!(
                "<!-- wp:a {{\"a\":{}\"{json}\"{}}} /-->",
                "[".repeat(depth),
                "]".repeat(depth)
            );
        }
        text.into_bytes()
    };
    let documents = [
        (nested(&[500; 9]), false),
        (nested(&[500, 62, 62, 62, 62, 62, 62, 62]), false),
        (nested(&[510, 63, 63, 63, 63, 63, 63, 63, 63]), false),
        (nested(&[60; MAX_DEPTH]), true),
    ];
    for ((document, kept), legacy) in documents.iter().flat_map(|d| [(d, false), (d, true)]) {
        let (document, kept) = (document.clone(), *kept || legacy);
        let clean = std::thread::Builder::new()
            .stack_size(2 << 20)
            .spawn(move || {
                let dispatch: std::sync::Arc<dyn hyscribe_model::hooks::Dispatch> =
                    std::sync::Arc::new(LegacyParser {
                        at: 20,
                        answer: Value::Bool(legacy),
                        removes_core: false,
                    });
                hyscribe_model::hooks::scoped(&dispatch, || wp_kses_post(&document, b""))
            })
            .unwrap()
            .join()
            .unwrap();
        assert!(clean.starts_with(b"<!-- wp:a {\"a\":[[["), "{legacy}");
        // The legacy parser reads no delimiters in attribute strings, as
        // `wp_pre_kses_block_attributes()` takes itself off meanwhile.
        assert_eq!(clean.contains(&b'x'), kept, "{legacy}");
    }
}

/// Block attributes with many keys filter in linear time, each key found
/// through an index. A key the filter changes moves to the end, as PHP
/// unsets it and sets the filtered one, so here every key but the first
/// moves, in order.
#[test]
fn many_attribute_keys_filter_in_linear_time() {
    let keys = |suffix: &str| {
        (0..20_000)
            .map(|n| format!(r#""k{n}{suffix}":{n}"#))
            .collect::<Vec<_>>()
            .join(",")
    };
    let document = format!(r#"<!-- wp:x {{"a":1,{}}} /-->"#, keys(r"\u0026"));
    let clean = String::from_utf8(wp_kses_post(document.as_bytes(), b"")).unwrap();
    let expected = format!(r#"<!-- wp:x {{"a":1,{}}} /-->"#, keys(r"\u0026amp;"));
    assert!(
        clean == expected,
        "{}",
        clean.get(..200).unwrap_or_default()
    );
}

/// `wp_kses_data()` keeps `$allowedtags` only, with their attributes; a
/// script's text goes with it.
#[test]
fn data_keeps_the_allowed_tags() {
    assert_eq!(
        wp_kses_data(
            b"<b>x</b><script>y</script><a href=\"https://h.test/\" onclick=\"z\">l</a><p>p</p>"
        ),
        b"<b>x</b><a href=\"https://h.test/\">l</a>p"
    );
}

/// A biography keeps links' `rel` and `target` too, as the write oracle's
/// `user-insert-every-field` records.
#[test]
fn user_descriptions_keep_link_relations() {
    assert_eq!(
        wp_kses_user_description(
            b"<a href=\"https://example.test\" rel=\"me\" target=\"_blank\" onclick=\"x()\">Me</a> \
              & <b>bold</b> <script>x</script>"
        ),
        b"<a href=\"https://example.test\" rel=\"me\" target=\"_blank\">Me</a> &amp; <b>bold</b> "
    );
    assert_eq!(
        wp_kses_data(b"<a rel=\"me\" target=\"_blank\">l</a>"),
        b"<a>l</a>"
    );
}

/// What PHP saved for comments' content in the write oracle's
/// `new-comment-unfiltered` and `new-comment-anonymous` (no kses) and
/// `new-comment-by-admin` (kses, then `wp_rel_ugc()`).
#[test]
fn comments_get_ugc_links() {
    let home = b"http://127.0.0.1:8081";
    for (content, saved) in [
        (
            "<a href=\"https://example.test\" class=\"x\" rel=\"me\">out</a> \
             <A HREF='http://127.0.0.1:8081/about'>in</A> <a\nhref=\"https://split.test\">split</a>",
            "<a href=\"https://example.test\" class=\"x\" rel=\"me nofollow ugc\">out</a> \
             <a HREF='http://127.0.0.1:8081/about' rel=\"ugc\">in</A> \
             <a\nhref=\"https://split.test\">split</a>",
        ),
        (
            "<a download rel=\"me  me\" href=\"/about\">x</a> \
             <a href=\"mailto:x@example.test\">m</a>",
            "<a download href=\"/about\" rel=\"me  nofollow ugc\">x</a> \
             <a href=\"mailto:x@example.test\" rel=\"nofollow ugc\">m</a>",
        ),
    ] {
        let filtered = wp_rel_ugc(content.as_bytes(), home);
        assert_eq!(String::from_utf8(filtered).unwrap(), saved);
    }
    // `|<a (.+?)>|i` matches no newline and needs a byte and a `>`.
    for kept in ["<a \nhref=x>", "<a >", "<a x", "<a x\n>", "<a <a x\n>"] {
        assert_eq!(wp_rel_ugc(kept.as_bytes(), home), kept.as_bytes());
    }
    // Unclosed links stay linear.
    let started = std::time::Instant::now();
    for unit in [&b"<a x"[..], b"<a x\n", b"<a <a "] {
        wp_rel_ugc(&unit.repeat(500_000), home);
    }
    assert!(started.elapsed().as_secs() < 20, "{:?}", started.elapsed());
    // `wp_is_internal_link()` wants a protocol.
    let relative = wp_rel_ugc(b"<a href=\"//127.0.0.1:8081/x\">", home);
    let expected = b"<a href=\"//127.0.0.1:8081/x\" rel=\"nofollow ugc\">";
    assert_eq!(relative, expected);
    let content = "<a href=\"https://example.test\" class=\"x\" rel=\"me\">out</a> \
        <A HREF='http://127.0.0.1:8081/about'>in</A> <a\nhref=\"https://split.test\">split</a> \
        <span class=\"wp-note-mention user-2\">@me</span> <script>alert(1)</script> <b>bold";
    let saved = "<a href=\"https://example.test\" rel=\"nofollow ugc\">out</a> \
        <a href=\"http://127.0.0.1:8081/about\" rel=\"ugc\">in</a> \
        <a href=\"https://split.test\" rel=\"nofollow ugc\">split</a> \
        <span class=\"wp-note-mention user-2\">@me</span>  <b>bold";
    let filtered = wp_rel_ugc(&wp_kses_comment(content.as_bytes()), home);
    assert_eq!(String::from_utf8(filtered).unwrap(), saved);
}

/// A plugin's headers keep emphasis and code, and links but in its name.
#[test]
fn plugin_headers_keep_what_php_keeps() {
    let header = b"<a href=\"https://x.test/\" class=\"c\">A</a> <em>B</em> <script>c</script>'s";
    assert_eq!(
        wp_kses_plugin_data(header, true),
        b"<a href=\"https://x.test/\">A</a> <em>B</em> 's"
    );
    assert_eq!(wp_kses_plugin_data(header, false), b"A <em>B</em> 's");
}

/// `wp_kses()` of a list given as JSON keeps what the list names.
#[test]
fn a_json_list_names_what_is_kept() {
    let kept = wp_kses_json(
        b"<a href=\"x\" onclick=\"y\">t</a><b>u</b>",
        br#"{"a":{"href":true}}"#,
        b"",
    );
    assert_eq!(kept, b"<a href=\"x\">t</a>u");
}

/// An extension on `wp_kses_force_legacy_parser`: its answer at its
/// priority, and whether it took core's `__return_false` off.
pub(super) struct LegacyParser {
    pub(super) at: i32,
    pub(super) answer: Value,
    pub(super) removes_core: bool,
}

impl hyscribe_model::hooks::Dispatch for LegacyParser {
    fn attached(&self, hook: &str) -> bool {
        hook == "wp_kses_force_legacy_parser"
    }

    fn filter(&self, _: &str, value: Value, _: &[Value]) -> Value {
        value
    }

    fn action(&self, _: &str, _: &[Value]) {}

    fn filtering(
        &self,
        _: &str,
        value: Value,
        args: &[Value],
        core: &mut dyn FnMut(Option<i32>, Value) -> Value,
    ) -> Value {
        assert!(args.is_empty());
        let value = core(Some(self.at), value);
        // Core's `__return_false` runs first at its priority, unless taken off.
        let core_ran = self.at >= 10 && !self.removes_core;
        assert_eq!(value, Value::Bool(!core_ran));
        core(None, self.answer.clone())
    }

    fn core_removed(&self, hook: &str, function: &str, priority: i32) -> bool {
        self.removes_core
            && (hook, function, priority) == ("wp_kses_force_legacy_parser", "__return_false", 10)
    }
}

/// WordPress 7.2 runs the HTML API sanitizer, which drops a script's text
/// with it, unless `wp_kses_force_legacy_parser` ends true: an extension
/// answering after core's `__return_false`, or one that took it off.
#[test]
fn the_filter_picks_the_parser() {
    let input = b"<p>a<script>alert(1)</script>&amp</p>";
    let sanitized = b"<p>a&amp;</p>";
    let legacy = b"<p>aalert(1)&amp;amp</p>";
    let run = |at: i32, answer: Value, removes_core: bool| {
        let dispatch: std::sync::Arc<dyn hyscribe_model::hooks::Dispatch> =
            std::sync::Arc::new(LegacyParser {
                at,
                answer,
                removes_core,
            });
        hyscribe_model::hooks::scoped(&dispatch, || wp_kses_post(input, b""))
    };
    assert_eq!(wp_kses_post(input, b""), sanitized);
    assert_eq!(run(20, Value::Bool(true), false), legacy);
    assert_eq!(run(5, Value::Bool(true), false), sanitized);
    assert_eq!(run(20, Value::Bool(false), true), sanitized);
    assert_eq!(run(5, Value::Bool(true), true), legacy);
    // `if ( ! apply_filters( ... ) )`: PHP's truthiness, whatever the type.
    for truthy in [
        Value::Int(1),
        Value::String(b"no".to_vec()),
        Value::Float(hyscribe_phpser::Float::from_f64(0.5)),
    ] {
        assert_eq!(run(20, truthy.clone(), false), legacy, "{truthy:?}");
    }
    for falsy in [
        Value::Int(0),
        Value::String(b"0".to_vec()),
        Value::Null,
        Value::Array(Vec::new()),
    ] {
        assert_eq!(run(20, falsy.clone(), false), sanitized, "{falsy:?}");
    }
}

/// `wp_kses_allowed_html()` of each context, the filter's answers, and the
/// `form` core gives `post` when a filter allows `input` or `select`.
#[test]
fn allowed_html_follows_the_context_and_the_filter() {
    let named = |context: &str| wp_kses_allowed_html(&Value::String(context.as_bytes().to_vec()));
    let tags = |value: &Value| match value {
        Value::Array(entries) => entries.len(),
        _ => usize::MAX,
    };
    assert_eq!(tags(&named("data")), 14);
    assert_eq!(named(""), named("data"));
    assert_eq!(named("anything"), named("data"));
    assert_eq!(tags(&named("strip")), 0);
    assert_eq!(tags(&named("entities")), hyscribe_kses::ENTITY_NAMES.len());
    assert!(tags(&named("post")) > 50);
    assert_eq!(wp_kses_allowed_html(&Value::Bool(true)), named("post"));
    assert_eq!(wp_kses_allowed_html(&Value::Int(0)), named("data"));
    // A user's description lets a link carry `rel` and `target`.
    for context in [
        "user_description",
        "pre_term_description",
        "pre_user_description",
    ] {
        let Value::Array(entries) = named(context) else {
            panic!("{context}");
        };
        let link = entries.iter().find(|(key, _)| key.to_php_string() == b"a");
        let Some((_, Value::Array(link))) = link else {
            panic!("{context}");
        };
        let link: Vec<_> = link.iter().map(|(key, _)| key.to_php_string()).collect();
        assert_eq!(
            link,
            [&b"href"[..], b"title", b"rel", b"target"],
            "{context}"
        );
    }
    // An array is the list itself, and each answer goes through the filter.
    let explicit = Value::Array(vec![(Key::String("b".into()), Value::Array(Vec::new()))]);
    let (answered, fired) =
        hyscribe_testkit::hooks::recorded(&[], || wp_kses_allowed_html(&explicit));
    assert_eq!(answered, explicit);
    assert_eq!(fired.len(), 1);
    assert_eq!(fired[0].0, "wp_kses_allowed_html");
    // A filter that allows `input` without `form` gets core's `form` too.
    let with_input = Value::Array(vec![(
        Key::String("input".into()),
        Value::Array(Vec::new()),
    )]);
    let (answered, fired) =
        hyscribe_testkit::hooks::recorded(&[("wp_kses_allowed_html", with_input.clone())], || {
            named("post")
        });
    // The second pass starts from core's list with `form` added.
    assert_eq!((answered, fired.len()), (with_input.clone(), 2));
    let Value::Array(second) = &fired[1].1 else {
        panic!("{:?}", fired[1]);
    };
    assert!(tags(&fired[1].1) > 50);
    assert_eq!(
        second.last().map(|(key, _)| key.to_php_string()),
        Some(b"form".to_vec())
    );
    // A filter that already has `form`, or neither, is left as it is.
    let (answered, fired) =
        hyscribe_testkit::hooks::recorded(&[("wp_kses_allowed_html", with_input)], || {
            named("data")
        });
    assert_eq!(tags(&answered), 1);
    assert_eq!(fired.len(), 1);
    let form = Value::Array(vec![
        (Key::String("input".into()), Value::Array(Vec::new())),
        (Key::String("form".into()), Value::Array(Vec::new())),
    ]);
    let (answered, fired) =
        hyscribe_testkit::hooks::recorded(&[("wp_kses_allowed_html", form.clone())], || {
            named("post")
        });
    assert_eq!((answered, fired.len()), (form, 1));
}

/// An answer that is an error refuses with its messages as `wp_kses_data()`
/// leaves them, in order; any other answer refuses with none.
#[test]
fn a_refusal_s_messages_are_cleaned_in_order() {
    let answer = hyscribe_model::form_errors::wp_error(&[
        ("a", "<b>No</b><script>x</script>"),
        ("b", "Two"),
    ]);
    assert_eq!(refusal_messages(&answer), ["<b>No</b>", "Two"]);
    assert!(refusal_messages(&Value::Null).is_empty());
    assert!(refusal_messages(&Value::String(b"No".to_vec())).is_empty());
}

/// The footnotes `reference/writes/actions-posts.php` stores unfiltered, as PHP
/// filters them, and those it leaves nothing of or stops at.
#[test]
fn footnotes_are_filtered_as_php_filters_them() {
    let filtered = |notes: &[u8]| {
        let filtered = wp_filter_post_meta_footnotes(notes, b"127.0.0.1:8081");
        filtered.map(|notes| String::from_utf8(notes).unwrap())
    };
    let notes = br#"[{"id":"AB 12!","content":"Bad <script>x()</script><em>ok</em> caf\u00e9 / <a href=\"https://x.test/\" onclick=\"y()\">l</a> back\\slash"},{"id":"e","content":""},{"content":"no id"},{"id":7,"content":5},{"id":true,"content":1.5},{"id":["x"],"content":true},"text",{"id":"last","content":"Kept","more":1}]"#;
    let kept = r#"[{"id":"ab12","content":"Bad <em>ok<\/em> caf\u00e9 \/ <a href=\"https:\/\/x.test\/\">l<\/a> back\\slash"},{"id":"7","content":"5"},{"id":"1","content":"1.5"},{"id":"","content":"1"},{"id":"last","content":"Kept"}]"#;
    assert_eq!(filtered(notes).as_deref(), Some(kept));
    assert_eq!(filtered(b"[]").as_deref(), Some("[]"));
    for none in [&b""[..], b"5", b"[{\"id\":\"a\",\"content\":\"<b>Cut"] {
        assert_eq!(filtered(none).as_deref(), Some(""));
    }
    assert_eq!(filtered(br#"[{"id":"a","content":["b"]}]"#), None);
}

/// A list is parsed once while it is held; another list, or the same list
/// changed by one byte, is its own and sanitizes as itself.
#[test]
fn kept_lists_are_found_by_their_whole_text() {
    let lists = AllowedLists::default();
    let a: &[u8] = br#"{"a":{"href":true}}"#;
    let b: &[u8] = br#"{"b":{}}"#;
    let c: &[u8] = br#"{"a":{"href":true},"b":{}}"#;
    let html = b"<a href=\"x\" id=\"y\">t</a><b>u</b>";
    let first = lists.get(a);
    assert!(std::sync::Arc::ptr_eq(&first, &lists.get(a)));
    assert_eq!(
        wp_kses_json_kept(html, a, b"", &lists),
        b"<a href=\"x\">t</a>u"
    );
    assert_eq!(wp_kses_json_kept(html, b, b"", &lists), b"t<b>u</b>");
    assert_eq!(
        wp_kses_json_kept(html, c, b"", &lists),
        b"<a href=\"x\">t</a><b>u</b>"
    );
    assert_eq!(
        wp_kses_json_kept(html, a, b"", &lists),
        b"<a href=\"x\">t</a>u"
    );
    assert!(std::sync::Arc::ptr_eq(&first, &lists.get(a)));
}

/// Four lists are held, the oldest goes first, and a list over 64 KiB is
/// never held.
#[test]
fn kept_lists_are_bounded() {
    let lists = AllowedLists::default();
    let json = |n: usize| format!("{{\"t{n}\":{{}}}}").into_bytes();
    let first = lists.get(&json(0));
    for n in 1..4 {
        lists.get(&json(n));
    }
    assert!(std::sync::Arc::ptr_eq(&first, &lists.get(&json(0))));
    lists.get(&json(4));
    assert!(!std::sync::Arc::ptr_eq(&first, &lists.get(&json(0))));
    let sized = |length: usize| {
        let mut list = b"{\"a\":{},\"pad\":\"".to_vec();
        list.resize(length - 2, b'x');
        list.extend_from_slice(b"\"}");
        list
    };
    let (fits, over) = (sized(65_536), sized(65_537));
    let kept = lists.get(&fits);
    assert!(std::sync::Arc::ptr_eq(&kept, &lists.get(&fits)));
    let once = lists.get(&over);
    assert!(!std::sync::Arc::ptr_eq(&once, &lists.get(&over)));
}

/// A request that panicked while it held the lists leaves them usable.
#[test]
fn kept_lists_survive_a_panic_while_held() {
    let lists = AllowedLists::default();
    let json = br#"{"a":{}}"#;
    let first = lists.get(json);
    std::thread::scope(|scope| {
        let poisoner = scope.spawn(|| {
            let _held = lists.0.lock().unwrap();
            std::panic::resume_unwind(Box::new("poisoned"));
        });
        assert!(poisoner.join().is_err());
    });
    assert!(lists.0.is_poisoned());
    assert!(std::sync::Arc::ptr_eq(&first, &lists.get(json)));
}
