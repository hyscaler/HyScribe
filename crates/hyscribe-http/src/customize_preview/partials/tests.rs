// SPDX-License-Identifier: AGPL-3.0-or-later

//! What a partial keeps of its arguments, and how much one request asks.

use super::*;

fn args(json: &str) -> Value {
    json_decode(json.as_bytes()).unwrap()
}

fn json(value: &Value) -> String {
    String::from_utf8(json_encode_localized(value).unwrap()).unwrap()
}

/// `WP_Customize_Partial::__construct()`: a null argument is one not given,
/// one setting may be a text, and the primary setting is the first.
#[test]
fn a_partial_takes_its_arguments_as_php_does() {
    let of = |given: &str| Partial::new("p", &args(given), Render::Nothing);
    assert_eq!(
        json(&of("{}").exported()),
        r#"{"settings":["p"],"primarySetting":"p","selector":null,"type":"default","fallbackRefresh":true,"containerInclusive":false}"#
    );
    let nulls =
        r#"{"settings":null,"primary_setting":"","selector":null,"type":null,"capability":""}"#;
    assert_eq!(json(&of(nulls).exported()), json(&of("{}").exported()));
    assert_eq!(of(nulls).capability, None);
    let given = r#"{"settings":["a","b"],"primary_setting":"b","selector":".x","type":"t","capability":"c","fallback_refresh":0,"container_inclusive":1}"#;
    assert_eq!(
        json(&of(given).handed()),
        r#"{"id":"p","type":"t","selector":".x","settings":["a","b"],"primary_setting":"b","capability":"c","container_inclusive":true,"fallback_refresh":false}"#
    );
    assert!(json(&of("{}").handed()).contains(r#""capability":null"#));
    let none = of(r#"{"settings":[]}"#);
    assert!(json(&none.exported()).starts_with(r#"{"settings":[],"primarySetting":false,"#));
}

/// The JSON of a request is an array of at most so many partials and
/// containers, in at most so many bytes.
#[test]
fn a_request_asks_for_a_bounded_number_of_renders() {
    let of = |partials: usize, containers: usize| {
        let list = vec!["1"; containers].join(",");
        let partials =
            (0..partials).map(|at| format!("\"p{at}\":[{}]", if at == 0 { &list } else { "" }));
        let json = format!("{{{}}}", partials.collect::<Vec<_>>().join(","));
        asked(json.as_bytes()).map(|asked| asked.len())
    };
    assert_eq!(of(100, 200), Some(100));
    assert_eq!(of(101, 0), None);
    assert_eq!(of(1, 201), None);
    assert_eq!(asked(b"5"), None);
    assert_eq!(asked(b"{"), None);
    let padded = |bytes: usize| format!("{{{}}}", " ".repeat(bytes - 2));
    assert_eq!(asked(padded(MAX_JSON).as_bytes()), Some(Vec::new()));
    assert_eq!(asked(padded(MAX_JSON + 1).as_bytes()), None);
}

/// The fuzz target counts what a request asks for.
#[test]
fn a_request_s_partials_are_counted() {
    assert_eq!(asked_partials(br#"{"a":[1],"b":[],"c":[]}"#), 3);
    assert_eq!(asked_partials(b"5"), 0);
}

/// A menu's partial is named by the 32 hexadecimal digits of its arguments.
#[test]
fn a_menu_s_partial_is_named_by_its_hash() {
    let named = |hmac: &str| is_menu(&format!("nav_menu_instance[{hmac}]"));
    assert!(named(&"0f".repeat(16)));
    assert!(!named(&"0g".repeat(16)));
    assert!(!named(&"0F".repeat(16)));
    assert!(!named(&"0f".repeat(15)));
    assert!(!named(""));
    assert!(!is_menu(&"0f".repeat(16)));
}

/// `nav_menu_instance_args` is added by a core filter that stands after the
/// extensions' callbacks of priority 10, so they do not see it and later
/// ones see and may change it.
#[test]
fn nav_menu_instance_args_are_added_by_a_filter_of_their_own() {
    use std::sync::Mutex;

    use hyscribe_model::hooks::{Dispatch, scoped};

    struct At {
        priority: i32,
        seen: Mutex<Vec<(Vec<String>, Vec<Value>)>>,
        replace_menus: bool,
    }
    impl Dispatch for At {
        fn attached(&self, hook: &str) -> bool {
            hook == "customize_render_partials_response"
        }

        fn filter(&self, _: &str, mut value: Value, args: &[Value]) -> Value {
            self.seen
                .lock()
                .unwrap()
                .push((keys_of(&value), args.to_vec()));
            if self.replace_menus {
                wp_array_set(&mut value, &["nav_menu_instance_args"], text("changed"));
            } else {
                wp_array_set(&mut value, &["ext"], Value::Int(i64::from(self.priority)));
            }
            value
        }

        fn filtering(
            &self,
            hook: &str,
            value: Value,
            args: &[Value],
            core: &mut dyn FnMut(Option<i32>, Value) -> Value,
        ) -> Value {
            let value = core(Some(self.priority), value);
            let value = self.filter(hook, value, args);
            core(None, value)
        }

        fn action(&self, _: &str, _: &[Value]) {}
    }
    fn keys_of(value: &Value) -> Vec<String> {
        let array = value.as_array().unwrap_or_default();
        let keys = array.iter();
        keys.map(|(k, _)| String::from_utf8(k.to_php_string()).unwrap())
            .collect()
    }
    let base = || object(vec![("contents", Value::Array(Vec::new()))]);
    let partials = object(vec![("custom_header", Value::Array(Vec::new()))]);
    let plain = filter_response(base(), partials.clone(), Some(text("menus")));
    assert_eq!(keys_of(&plain), ["contents", "nav_menu_instance_args"]);
    let without = filter_response(base(), partials.clone(), None);
    assert_eq!(keys_of(&without), ["contents"]);
    for (priority, seen_keys, out_keys) in [
        (
            10,
            vec!["contents"],
            vec!["contents", "ext", "nav_menu_instance_args"],
        ),
        (
            11,
            vec!["contents", "nav_menu_instance_args"],
            vec!["contents", "nav_menu_instance_args", "ext"],
        ),
    ] {
        let hook = Arc::new(At {
            priority,
            seen: Mutex::default(),
            replace_menus: false,
        });
        let dispatch: Arc<dyn Dispatch> = hook.clone();
        let out = scoped(&dispatch, || {
            filter_response(base(), partials.clone(), Some(text("menus")))
        });
        assert_eq!(keys_of(&out), out_keys, "priority {priority}");
        let seen = hook.seen.lock().unwrap();
        assert_eq!(seen.len(), 1);
        assert_eq!(seen[0].0, seen_keys, "priority {priority}");
        assert_eq!(seen[0].1, [Value::Null, partials.clone()]);
    }
    let later: Arc<dyn Dispatch> = Arc::new(At {
        priority: 20,
        seen: Mutex::default(),
        replace_menus: true,
    });
    let out = scoped(&later, || {
        filter_response(base(), partials, Some(text("menus")))
    });
    assert_eq!(
        out.get_str("nav_menu_instance_args"),
        Some(&text("changed"))
    );
}
