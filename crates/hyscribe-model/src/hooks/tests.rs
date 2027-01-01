// SPDX-License-Identifier: AGPL-3.0-or-later

use std::sync::Mutex;

use super::*;

/// Answers each filter with `answer`, and logs what it was handed.
struct Fixed {
    answer: Value,
    seen: Mutex<Vec<(String, Value, Vec<Value>)>>,
}

impl Dispatch for Fixed {
    fn attached(&self, hook: &str) -> bool {
        hook != "unattached"
    }

    fn filter(&self, hook: &str, value: Value, args: &[Value]) -> Value {
        self.seen
            .lock()
            .map(|mut seen| seen.push((hook.into(), value, args.to_vec())))
            .ok();
        self.answer.clone()
    }

    fn action(&self, hook: &str, args: &[Value]) {
        self.filter(hook, Value::Null, args);
    }
}

fn fixed(answer: Value) -> (Arc<Fixed>, Arc<dyn Dispatch>) {
    let fixed = Arc::new(Fixed {
        answer,
        seen: Mutex::new(Vec::new()),
    });
    let dispatch: Arc<dyn Dispatch> = fixed.clone();
    (fixed, dispatch)
}

fn seen(fixed: &Fixed) -> Vec<(String, Value, Vec<Value>)> {
    fixed
        .seen
        .lock()
        .map(|seen| seen.clone())
        .unwrap_or_default()
}

fn text(s: &str) -> Value {
    Value::String(s.as_bytes().to_vec())
}

fn texts(all: &[&str]) -> Value {
    Value::Array(
        all.iter()
            .zip(0..)
            .map(|(s, n)| (Key::Int(n), text(s)))
            .collect(),
    )
}

/// What a filter on `value` gives back with `answer` attached.
fn filtered<T: 'static>(value: T, answer: Value) -> T {
    let (_, dispatch) = fixed(answer);
    scoped(&dispatch, || apply_filters("hook", value, &[]))
}

#[test]
fn plain_calls_without_a_dispatcher() {
    assert_eq!(apply_filters("hook", 5_i64, &[]), 5);
    do_action("hook", &[&1_i64]);
    let (fixed, dispatch) = fixed(Value::Int(9));
    assert_eq!(
        scoped(&dispatch, || apply_filters("unattached", 5_i64, &[])),
        5
    );
    scoped(&dispatch, || do_action("unattached", &[]));
    assert_eq!(seen(&fixed), Vec::new());
    assert_eq!(dispatch.block_assets("core/paragraph"), None);
}

#[test]
fn values_read_back_as_their_type() {
    assert_eq!(filtered(text("a"), Value::Int(1)), Value::Int(1));
    assert!(filtered(false, Value::Bool(true)));
    assert!(!filtered(false, Value::Int(1)));
    assert_eq!(filtered(1_i64, Value::Int(-2)), -2);
    assert_eq!(filtered(1_i64, text("2")), 1);
    assert_eq!(filtered(1_i32, Value::Int(2)), 2);
    assert_eq!(filtered(1_i32, Value::Int(i64::MAX)), 1);
    assert_eq!(filtered(1_u64, Value::Int(2)), 2);
    assert_eq!(filtered(1_u64, Value::Int(-2)), 1);
    assert_eq!(filtered(1.5_f64, Value::Float(Float::from_f64(2.5))), 2.5);
    assert_eq!(filtered(1.5_f64, Value::Int(3)), 3.0);
    assert_eq!(filtered(1.5_f64, Value::Null), 1.5);
    assert_eq!(filtered(String::from("a"), text("b")), "b");
    assert_eq!(filtered(String::from("a"), Value::String(vec![0xff])), "a");
    assert_eq!(filtered(String::from("a"), Value::Null), "a");
    assert_eq!(
        filtered(b"a".to_vec(), Value::String(vec![0xff])),
        vec![0xff]
    );
    assert_eq!(filtered(b"a".to_vec(), Value::Int(1)), b"a");
    let names = vec![String::from("a")];
    assert_eq!(filtered(names.clone(), texts(&["b", "c"])), ["b", "c"]);
    assert_eq!(
        filtered(
            names.clone(),
            Value::Array(vec![(Key::Int(0), Value::Int(1))])
        ),
        names
    );
    let bad = Value::Array(vec![(Key::Int(0), Value::String(vec![0xff]))]);
    assert_eq!(filtered(names.clone(), bad.clone()), names);
    assert_eq!(filtered(names.clone(), text("b")), names);
    let raw = vec![b"a".to_vec()];
    assert_eq!(filtered(raw.clone(), bad), [vec![0xff]]);
    assert_eq!(filtered(raw.clone(), Value::Null), raw);
}

#[test]
fn what_does_not_read_back_does_not_cross() {
    let (fixed, dispatch) = fixed(Value::Int(9));
    let unread = scoped(&dispatch, || {
        (
            apply_filters("hook", 3_usize, &[]),
            apply_filters("hook", "static", &[]),
            apply_filters("hook", u64::MAX, &[]),
            apply_filters("hook", (1, 2), &[]),
            apply_filters("hook", 1_i64, &[&(1, 2)]),
        )
    });
    assert_eq!(unread, (3, "static", u64::MAX, (1, 2), 1));
    assert_eq!(seen(&fixed), Vec::new());
}

#[test]
fn arguments_cross_as_php_holds_them() {
    let (fixed, dispatch) = fixed(Value::Null);
    scoped(&dispatch, || {
        let args: [&dyn Any; 12] = [
            &text("v"),
            &true,
            &-1_i64,
            &2_i32,
            &3_u64,
            &4_usize,
            &0.5_f64,
            &String::from("s"),
            &b"b".to_vec(),
            &"st",
            &vec![String::from("x")],
            &vec![b"y".to_vec()],
        ];
        do_action("action", &args);
    });
    let expected = vec![
        text("v"),
        Value::Bool(true),
        Value::Int(-1),
        Value::Int(2),
        Value::Int(3),
        Value::Int(4),
        Value::Float(Float::from_f64(0.5)),
        text("s"),
        text("b"),
        text("st"),
        texts(&["x"]),
        texts(&["y"]),
    ];
    assert_eq!(
        seen(&fixed),
        [("action".to_string(), Value::Null, expected)]
    );
    scoped(&dispatch, || do_action("action", &[&u64::MAX]));
    scoped(&dispatch, || do_action("action", &[&usize::MAX]));
    assert_eq!(seen(&fixed).len(), 1);
}

#[test]
fn filters_hand_their_value_and_arguments() {
    let (fixed, dispatch) = fixed(Value::Int(7));
    let value = scoped(&dispatch, || {
        apply_filters("expires", 86_400_i64, &[&1_u64])
    });
    assert_eq!(value, 7);
    let expected = [(
        "expires".to_string(),
        Value::Int(86_400),
        vec![Value::Int(1)],
    )];
    assert_eq!(seen(&fixed), expected);
}

#[test]
fn scopes_nest_and_restore() {
    let (outer, outer_dispatch) = fixed(Value::Int(1));
    let (inner, inner_dispatch) = fixed(Value::Int(2));
    let values = scoped(&outer_dispatch, || {
        let inside = scoped(&inner_dispatch, || apply_filters("hook", 0_i64, &[]));
        (inside, apply_filters("hook", 0_i64, &[]))
    });
    assert_eq!(values, (2, 1));
    assert_eq!((seen(&outer).len(), seen(&inner).len()), (1, 1));
    let panicked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        scoped::<()>(&inner_dispatch, || {
            std::panic::resume_unwind(Box::new("in scope"))
        })
    }));
    assert!(panicked.is_err());
    assert_eq!(apply_filters("hook", 0_i64, &[]), 0);
}

#[test]
fn work_carried_to_another_thread_keeps_its_dispatcher() {
    let (fixed, dispatch) = fixed(Value::Int(3));
    let carried = scoped(&dispatch, || carry(|| apply_filters("hook", 0_i64, &[])));
    let plain = carry(|| apply_filters("hook", 0_i64, &[]));
    let threads = std::thread::spawn(move || (carried(), plain()));
    assert_eq!(threads.join().ok(), Some((3, 0)));
    assert_eq!(seen(&fixed).len(), 1);
}

#[test]
fn work_carried_with_a_value_keeps_its_dispatcher() {
    let (fixed, dispatch) = fixed(Value::Int(4));
    let given = |n: i64| apply_filters("hook", n, &[]);
    let carried = scoped(&dispatch, || carry_with(given));
    let plain = carry_with(given);
    let threads = std::thread::spawn(move || (carried(9), plain(8)));
    assert_eq!(threads.join().ok(), Some((4, 8)));
    assert_eq!(seen(&fixed).len(), 1);
}

/// Pending once, then ready with what the filter gave at each poll.
struct Twice(Vec<i64>);

impl Future for Twice {
    type Output = Vec<i64>;

    fn poll(mut self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<Vec<i64>> {
        self.0.push(apply_filters("hook", 0_i64, &[]));
        if self.0.len() < 2 {
            return Poll::Pending;
        }
        Poll::Ready(self.0.clone())
    }
}

#[test]
fn a_future_within_a_dispatcher_has_it_at_each_poll_only() {
    let (_, dispatch) = fixed(Value::Int(4));
    let mut cx = Context::from_waker(std::task::Waker::noop());
    let mut future = within(Some(dispatch), Twice(Vec::new()));
    assert_eq!(Pin::new(&mut future).poll(&mut cx), Poll::Pending);
    assert_eq!(apply_filters("hook", 0_i64, &[]), 0);
    let polled = Pin::new(&mut future).poll(&mut cx);
    assert_eq!(polled, Poll::Ready(vec![4, 4]));
    let mut plain = within(None, Twice(Vec::new()));
    assert_eq!(Pin::new(&mut plain).poll(&mut cx), Poll::Pending);
    let polled = Pin::new(&mut plain).poll(&mut cx);
    assert_eq!(polled, Poll::Ready(vec![0, 0]));
}

/// Prints an extension's callback at 10 and at 20, between core's.
struct Printing;

impl Dispatch for Printing {
    fn attached(&self, hook: &str) -> bool {
        hook != "unattached"
    }

    fn filter(&self, _: &str, value: Value, _: &[Value]) -> Value {
        value
    }

    fn action(&self, _: &str, _: &[Value]) {}

    fn printing(
        &self,
        _: &str,
        args: &[Value],
        core: &mut dyn FnMut(Option<i32>) -> Vec<u8>,
    ) -> Vec<u8> {
        let given = args.first().map(Value::to_php_string).unwrap_or_default();
        let mut printed = core(Some(10));
        printed.extend([&b"[ext10:"[..], &given, b"]"].concat());
        printed.extend(core(Some(20)));
        printed.extend_from_slice(b"[ext20]");
        printed.extend(core(None));
        printed
    }
}

/// Core's callbacks, out of order: `wp_head`'s priorities.
fn core_callbacks() -> Vec<Core<'static>> {
    let at = |priority: i32, printed: &'static str| -> Core<'static> {
        Core::at(priority, move || printed.as_bytes().to_vec())
    };
    vec![
        at(10, "c10a"),
        at(1, "c1"),
        at(10, "c10b"),
        at(20, "c20"),
        at(99, "c99"),
    ]
}

/// Core's callbacks added after the extensions' at 10 and 20, before one
/// added first at 10.
fn late_callbacks() -> Vec<Core<'static>> {
    vec![
        Core::late(10, || b"late10".to_vec()),
        Core::late(20, || b"late20".to_vec()),
        Core::at(10, || b"c10".to_vec()),
    ]
}

#[test]
fn late_core_callbacks_print_after_the_extensions_of_their_priority() {
    let dispatch: Arc<dyn Dispatch> = Arc::new(Printing);
    let printed = scoped(&dispatch, || {
        do_action_printing("wp_head", &[&"a"], late_callbacks())
    });
    assert_eq!(printed, b"c10[ext10:a]late10[ext20]late20");
    let printed = do_action_printing("wp_head", &[], late_callbacks());
    assert_eq!(printed, b"c10late10late20");
}

/// Core's filters on a list: each appends its name.
fn core_filters() -> Vec<CoreFilter<'static>> {
    let at = |priority: i32, name: &'static str| -> CoreFilter<'static> {
        let append = move |value: Value| {
            let mut text = value.to_php_string();
            text.extend_from_slice(name.as_bytes());
            Value::String(text)
        };
        (priority, Box::new(append))
    };
    vec![at(10, "c10a"), at(1, "c1"), at(10, "c10b"), at(99, "c99")]
}

/// Appends at 10 and at 20, between core's filters.
struct Appending;

impl Dispatch for Appending {
    fn attached(&self, hook: &str) -> bool {
        hook != "unattached"
    }

    fn filter(&self, _: &str, value: Value, _: &[Value]) -> Value {
        value
    }

    fn action(&self, _: &str, _: &[Value]) {}

    fn filtering(
        &self,
        _: &str,
        value: Value,
        _: &[Value],
        core: &mut dyn FnMut(Option<i32>, Value) -> Value,
    ) -> Value {
        let ext = |value: Value, name: &str| {
            Value::String([&value.to_php_string()[..], name.as_bytes()].concat())
        };
        let value = ext(core(Some(10), value), "[ext10]");
        let value = ext(core(Some(20), value), "[ext20]");
        core(None, value)
    }
}

#[test]
fn filters_run_core_among_the_extensions_by_priority() {
    let filtered = apply_filters_among("wp_robots", text(""), &[], core_filters());
    assert_eq!(filtered, text("c1c10ac10bc99"));
    let dispatch: Arc<dyn Dispatch> = Arc::new(Appending);
    let filtered = scoped(&dispatch, || {
        apply_filters_among("wp_robots", text(""), &[], core_filters())
    });
    assert_eq!(filtered, text("c1c10ac10b[ext10][ext20]c99"));
    let unattached = scoped(&dispatch, || {
        apply_filters_among("unattached", text(""), &[], core_filters())
    });
    assert_eq!(unattached, text("c1c10ac10bc99"));
    // A dispatcher that runs no core filters of its own: core's after.
    let (fixed, dispatch) = fixed(text("ext"));
    let filtered = scoped(&dispatch, || {
        apply_filters_among("document_title", text("t"), &[], core_filters())
    });
    assert_eq!(filtered, text("extc1c10ac10bc99"));
    let fired = ("document_title".to_string(), text("t"), Vec::new());
    assert_eq!(seen(&fixed), [fired]);
}

/// A filter read for its truthiness runs core's alone without an
/// extension, and takes an extension's answer of any type.
#[test]
fn untyped_filters_take_an_answer_of_any_type() {
    let core: Vec<CoreFilter<'static>> = vec![(10, Box::new(|_| Value::Bool(false)))];
    let filtered = apply_filters_among_untyped("unattached", Value::Bool(true), core);
    assert_eq!(filtered, Value::Bool(false));
    let (answering, dispatch) = fixed(Value::Int(1));
    let filtered = scoped(&dispatch, || {
        apply_filters_among_untyped("wp_kses_force_legacy_parser", Value::Bool(true), Vec::new())
    });
    assert_eq!(filtered, Value::Int(1));
    let fired = (
        "wp_kses_force_legacy_parser".into(),
        Value::Bool(true),
        Vec::new(),
    );
    assert_eq!(seen(&answering), [fired]);
}

#[test]
fn filters_among_core_keep_a_value_whose_answer_is_of_another_type() {
    let classes = texts(&["a"]);
    // An array answered for an array, with the arguments it is handed.
    let (answering, dispatch) = fixed(texts(&["b"]));
    let filtered = scoped(&dispatch, || {
        apply_filters_among("nav_menu_css_class", classes.clone(), &[&3_i64], Vec::new())
    });
    assert_eq!(filtered, texts(&["b"]));
    let fired = (
        "nav_menu_css_class".into(),
        classes.clone(),
        vec![Value::Int(3)],
    );
    assert_eq!(seen(&answering), [fired]);
    // Text for an array, before core's filter and after it.
    let core = || -> Vec<CoreFilter<'static>> {
        let add = |value: Value| {
            let mut all = value.as_array().unwrap_or_default().to_vec();
            all.push((Key::Int(1), text("c")));
            Value::Array(all)
        };
        vec![(10, Box::new(add))]
    };
    let added = texts(&["a", "c"]);
    let (_, dispatch) = fixed(text("b"));
    let filtered = scoped(&dispatch, || {
        apply_filters_among("nav_menu_css_class", classes.clone(), &[], core())
    });
    assert_eq!(filtered, added);
    let dispatch: Arc<dyn Dispatch> = Arc::new(Appending);
    let filtered = scoped(&dispatch, || {
        apply_filters_among("nav_menu_css_class", classes.clone(), &[], core())
    });
    assert_eq!(filtered, added);
    // An argument that does not cross runs core's alone.
    let filtered = scoped(&dispatch, || {
        apply_filters_among("document_title", text("t"), &[&1_u8], core_filters())
    });
    assert_eq!(filtered, text("tc1c10ac10bc99"));
    // Arguments made only for a hook an extension is on.
    let (answering, dispatch) = fixed(text("b"));
    let made = std::cell::Cell::new(0);
    let args = || {
        made.set(made.get() + 1);
        vec![Value::Int(7)]
    };
    let filtered = scoped(&dispatch, || {
        [
            apply_filters_among_with("unattached", text("a"), args, Vec::new()),
            apply_filters_among_with("render_block", text("a"), args, Vec::new()),
        ]
    });
    assert_eq!(filtered, [text("a"), text("b")]);
    assert_eq!(
        apply_filters_among_with("render_block", text("a"), args, Vec::new()),
        text("a")
    );
    assert_eq!(made.get(), 1);
    let fired = ("render_block".to_string(), text("a"), vec![Value::Int(7)]);
    assert_eq!(seen(&answering), [fired]);
}

#[test]
fn printing_actions_run_core_among_the_extensions_by_priority() {
    let printed = do_action_printing("wp_head", &[], core_callbacks());
    assert_eq!(printed, b"c1c10ac10bc20c99");
    let dispatch: Arc<dyn Dispatch> = Arc::new(Printing);
    let printed = scoped(&dispatch, || {
        do_action_printing("wp_head", &[&"a"], core_callbacks())
    });
    assert_eq!(printed, b"c1c10ac10b[ext10:a]c20[ext20]c99");
    // Unattached, or with an argument that does not cross: core's only.
    for printed in scoped(&dispatch, || {
        [
            do_action_printing("unattached", &[], core_callbacks()),
            do_action_printing("wp_head", &[&1_u8], core_callbacks()),
        ]
    }) {
        assert_eq!(printed, b"c1c10ac10bc20c99");
    }
    // A dispatcher that does not print runs the action, core's after.
    let (fixed, dispatch) = fixed(Value::Null);
    let printed = scoped(&dispatch, || {
        do_action_printing("wp_footer", &[&2_i64], core_callbacks())
    });
    assert_eq!(printed, b"c1c10ac10bc20c99");
    let fired = ("wp_footer".to_string(), Value::Null, vec![Value::Int(2)]);
    assert_eq!(seen(&fixed), [fired]);
}

/// Runs an extension's callbacks at 10 and at 20, logging into `seen`.
struct Acting(Arc<Mutex<Vec<String>>>);

impl Dispatch for Acting {
    fn attached(&self, hook: &str) -> bool {
        hook != "unattached"
    }

    fn filter(&self, _: &str, value: Value, _: &[Value]) -> Value {
        value
    }

    fn action(&self, _: &str, _: &[Value]) {}

    fn acting(&self, _: &str, args: &[Value], core: &mut dyn FnMut(Option<i32>)) {
        let given = args.first().map(Value::to_php_string).unwrap_or_default();
        let push = |entry: String| {
            if let Ok(mut seen) = self.0.lock() {
                seen.push(entry);
            }
        };
        core(Some(10));
        let given = String::from_utf8_lossy(&given);
        push(format!("[e10:{given}]"));
        core(Some(20));
        push("[e20]".into());
        core(None);
    }
}

/// Core's callbacks, out of order: each records its name in `seen`.
fn core_actions(seen: &Arc<Mutex<Vec<String>>>) -> Vec<CoreAction<'static>> {
    let at = |priority: i32, name: &'static str| -> CoreAction<'static> {
        let seen = seen.clone();
        (
            priority,
            Box::new(move || {
                if let Ok(mut seen) = seen.lock() {
                    seen.push(name.into());
                }
            }),
        )
    };
    vec![
        at(10, "c10a"),
        at(1, "c1"),
        at(10, "c10b"),
        at(20, "c20"),
        at(99, "c99"),
    ]
}

#[test]
fn actions_run_core_among_the_extensions_by_priority() {
    let take = |seen: &Arc<Mutex<Vec<String>>>| {
        seen.lock()
            .map(|mut seen| std::mem::take(&mut *seen))
            .unwrap_or_default()
    };
    let log = Arc::new(Mutex::new(Vec::new()));
    do_action_among("delete_post", &[], core_actions(&log));
    assert_eq!(take(&log), ["c1", "c10a", "c10b", "c20", "c99"]);
    let dispatch: Arc<dyn Dispatch> = Arc::new(Acting(log.clone()));
    scoped(&dispatch, || {
        do_action_among("delete_post", &[&"a"], core_actions(&log));
    });
    assert_eq!(
        take(&log),
        ["c1", "c10a", "c10b", "[e10:a]", "c20", "[e20]", "c99"]
    );
    // Unattached, or with an argument that does not cross: core's only.
    for (hook, args) in [
        ("unattached", Vec::<&dyn Any>::new()),
        ("delete_post", vec![&1_u8 as &dyn Any]),
    ] {
        scoped(&dispatch, || {
            do_action_among(hook, &args, core_actions(&log));
        });
        assert_eq!(take(&log), ["c1", "c10a", "c10b", "c20", "c99"]);
    }
    // A dispatcher without `acting` runs the action, core's after.
    let (fixed, dispatch) = fixed(Value::Null);
    let steps = core_actions(&log);
    scoped(&dispatch, || {
        do_action_among("delete_term", &[&2_i64], steps);
    });
    assert_eq!(take(&log), ["c1", "c10a", "c10b", "c20", "c99"]);
    let fired = ("delete_term".to_string(), Value::Null, vec![Value::Int(2)]);
    assert_eq!(seen(&fixed), [fired]);
}

/// An extension filtering at 9 (or answering what is not text, with `true`),
/// and a core callback it took off.
struct Filtering(bool);

impl Dispatch for Filtering {
    fn attached(&self, hook: &str) -> bool {
        hook != "unattached"
    }

    fn filter(&self, _: &str, value: Value, _: &[Value]) -> Value {
        value
    }

    fn action(&self, _: &str, _: &[Value]) {}

    fn filtering(
        &self,
        _: &str,
        value: Value,
        _: &[Value],
        core: &mut dyn FnMut(Option<i32>, Value) -> Value,
    ) -> Value {
        let value = core(Some(9), value);
        let mut text = value.to_php_string();
        text.extend_from_slice(b"[ext9]");
        if self.0 {
            return Value::Int(3);
        }
        core(None, Value::String(text))
    }

    fn core_removed(&self, _: &str, function: &str, priority: i32) -> bool {
        (function, priority) == ("wpautop", 10)
    }
}

/// An extension at 9 whose answer is not text.
struct NotText;

impl Dispatch for NotText {
    fn attached(&self, _: &str) -> bool {
        true
    }

    fn filter(&self, _: &str, value: Value, _: &[Value]) -> Value {
        value
    }

    fn action(&self, _: &str, _: &[Value]) {}

    fn filtering(
        &self,
        _: &str,
        value: Value,
        _: &[Value],
        core: &mut dyn FnMut(Option<i32>, Value) -> Value,
    ) -> Value {
        core(Some(9), value);
        core(None, Value::Int(3))
    }
}

/// Core's callbacks after an answer that is not text carry on with the
/// content as it was.
#[test]
fn core_s_content_callbacks_skip_an_answer_that_is_not_text() {
    let mut core = |upto: Option<i32>, mut value: Vec<u8>| {
        value.extend_from_slice(if upto.is_some() { b"[c9]" } else { b"[c20]" });
        value
    };
    let dispatch: Arc<dyn Dispatch> = Arc::new(NotText);
    let filtered = scoped(&dispatch, || {
        apply_filters_core("the_content", b"x".to_vec(), &mut core)
    });
    assert_eq!(filtered, b"x[c9][c20]");
}

#[test]
fn filters_with_core_callbacks_run_the_extensions_among_them() {
    let core = |upto: Option<i32>, mut value: Vec<u8>| {
        value.extend_from_slice(if upto.is_some() { b"[c9]" } else { b"[c20]" });
        value
    };
    let run = |hook: &str| apply_filters_core(hook, b"x".to_vec(), &mut { core });
    assert_eq!(run("the_content"), b"x[c20]");
    let dispatch: Arc<dyn Dispatch> = Arc::new(Filtering(false));
    assert_eq!(
        scoped(&dispatch, || run("the_content")),
        b"x[c9][ext9][c20]"
    );
    assert_eq!(scoped(&dispatch, || run("unattached")), b"x[c20]");
    // An answer that is not text leaves the value as it was.
    let dispatch: Arc<dyn Dispatch> = Arc::new(Filtering(true));
    assert_eq!(scoped(&dispatch, || run("the_content")), b"x");
    // The default: the filter, then core's.
    let (_, dispatch) = fixed(Value::String(b"y".to_vec()));
    assert_eq!(scoped(&dispatch, || run("the_content")), b"y[c20]");
    assert!(!core_removed("the_content", "wpautop", 10));
    let dispatch: Arc<dyn Dispatch> = Arc::new(Filtering(false));
    scoped(&dispatch, || {
        assert!(core_removed("the_content", "wpautop", 10));
        assert!(!core_removed("the_content", "wpautop", 11));
    });
    let (_, dispatch) = fixed(Value::Null);
    assert!(!scoped(&dispatch, || core_removed(
        "the_content",
        "wpautop",
        10
    )));
}

/// Without an extension that answers them, a page of personal data is no
/// one's and the policy guide gains nothing.
#[test]
fn personal_data_is_no_one_s_by_default() {
    let asked = || personal_data("list", "callback", [Value::Null, Value::Int(1)]);
    assert_eq!((asked(), policy_content()), (None, Vec::new()));
    let (_, dispatch) = fixed(Value::Null);
    let told = scoped(&dispatch, || (asked(), policy_content()));
    assert_eq!(told, (None, Vec::new()));
}

/// One extension's shortcode `ext`, answering its arguments.
struct Shortcodes;

impl Dispatch for Shortcodes {
    fn attached(&self, _: &str) -> bool {
        false
    }

    fn filter(&self, _: &str, value: Value, _: &[Value]) -> Value {
        value
    }

    fn action(&self, _: &str, _: &[Value]) {}

    fn shortcode_tags(&self) -> Vec<String> {
        vec!["ext".into()]
    }

    fn shortcode(&self, tag: &str, attr: Value, content: Value) -> Option<Value> {
        let args = [text(tag), attr, content];
        (tag == "ext").then(|| Value::Array((0..).map(Key::Int).zip(args).collect()))
    }
}

#[test]
fn shortcodes_reach_the_extension_that_added_them() {
    let ask = || (shortcode_tags(), shortcode("ext", text("a"), text("c")));
    assert_eq!(ask(), (Vec::new(), None));
    let (_, dispatch) = fixed(Value::Null);
    assert_eq!(scoped(&dispatch, ask), (Vec::new(), None));
    let dispatch: Arc<dyn Dispatch> = Arc::new(Shortcodes);
    let (tags, answer) = scoped(&dispatch, ask);
    assert_eq!(tags, ["ext"]);
    assert_eq!(answer, Some(texts(&["ext", "a", "c"])));
    assert_eq!(
        scoped(&dispatch, || shortcode("other", Value::Null, Value::Null)),
        None
    );
}

/// `has_action()` is true only while a dispatcher has a callback on the hook.
#[test]
fn has_action_follows_the_dispatcher() {
    assert!(!has_action("hook"));
    let (_, dispatch) = fixed(Value::Null);
    scoped(&dispatch, || {
        assert!(has_action("hook"));
        assert!(!has_action("unattached"));
    });
}

/// A dispatcher that does not run extensions' blocks answers nothing for
/// them.
#[test]
fn a_dispatcher_runs_no_blocks_by_default() {
    let bare = Fixed {
        answer: Value::Null,
        seen: Mutex::new(Vec::new()),
    };
    assert!(
        bare.render_block("ext/card", [Value::Null, Value::Null, Value::Null])
            .is_none()
    );
    assert!(bare.block_type("ext/card").is_none());
    assert!(bare.block_hooks().is_empty() && bare.block_pieces().is_empty());
    assert!(bare.widget_type("ext_widget").is_none());
    assert!(bare.widget_forms().is_empty() && bare.block_names().is_empty());
    assert!(bare.widget_form("w", "2", &Value::Null).is_none());
    assert!(
        bare.update_widget("w", [Value::Null, Value::Null])
            .is_none()
    );
    assert!(bare.post_types().is_empty() && bare.taxonomies().is_empty());
    assert!(bare.rewritten().is_empty());
    assert!(!bare.theme_supports("custom-logo"));
    assert!(
        bare.render_widget("ext_widget", [Value::Null, Value::Null])
            .is_none()
    );
}

/// The taxonomy of [`Blocks`].
fn kind() -> RegisteredTaxonomy {
    RegisteredTaxonomy {
        name: "ext_kind".into(),
        object_types: vec!["post".into()],
        args: Value::Int(2),
    }
}

/// An extension with one block type, one hooked block and a render
/// callback, and a filter that answers `null`.
struct Blocks;

impl Dispatch for Blocks {
    fn attached(&self, hook: &str) -> bool {
        hook.starts_with("maybe_")
    }

    fn filter(&self, hook: &str, _: Value, _: &[Value]) -> Value {
        if hook == "maybe_null" {
            Value::Null
        } else {
            Value::Int(7)
        }
    }

    fn action(&self, _: &str, _: &[Value]) {}

    fn block_type(&self, name: &str) -> Option<ExtBlock> {
        (name == "ext/card").then(|| ExtBlock {
            name: name.into(),
            metadata: Value::Null,
            dynamic: true,
            skips_inner: false,
        })
    }

    fn block_hooks(&self) -> Vec<(String, String, String)> {
        vec![("core/post-title".into(), "after".into(), "ext/card".into())]
    }

    fn render_block(&self, name: &str, args: [Value; 3]) -> Option<Value> {
        (name == "ext/card").then(|| args[1].clone())
    }

    fn block_pieces(&self) -> Vec<BlockPiece> {
        vec![BlockPiece::Html(b"piece".to_vec())]
    }

    fn post_types(&self) -> Vec<(String, Value)> {
        vec![("ext_ticket".into(), Value::Int(1))]
    }

    fn taxonomies(&self) -> Vec<RegisteredTaxonomy> {
        vec![kind()]
    }

    fn rewritten(&self) -> Vec<RewriteItem> {
        vec![RewriteItem::Rule(
            "a/?$".into(),
            "index.php?a=1".into(),
            true,
        )]
    }

    fn theme_supports(&self, feature: &str) -> bool {
        feature == "custom-logo"
    }

    fn widget_type(&self, id_base: &str) -> Option<ExtWidget> {
        (id_base == "ext_widget").then(|| ExtWidget {
            id_base: id_base.into(),
            name: "Ext".into(),
            class_name: "widget_ext".into(),
            description: "d".into(),
        })
    }

    fn render_widget(&self, id_base: &str, _: [Value; 2]) -> Option<Vec<u8>> {
        (id_base == "ext_widget").then(|| b"printed".to_vec())
    }

    fn widget_forms(&self) -> Vec<ExtWidget> {
        self.widget_type("ext_widget").into_iter().collect()
    }

    fn widget_form(&self, id_base: &str, number: &str, _: &Value) -> Option<Vec<u8>> {
        Some(format!("{id_base}-{number}").into_bytes())
    }

    fn update_widget(&self, _: &str, [new, _]: [Value; 2]) -> Option<Value> {
        Some(new)
    }

    fn block_names(&self) -> Vec<String> {
        vec!["ext/card".into()]
    }
}

#[test]
fn the_block_functions_ask_the_dispatcher_of_the_thread() {
    assert!(!has_dispatch() && !has_block_hooks() && !has_filter("maybe_null"));
    assert!(block_type("ext/card").is_none() && block_hooks().is_empty());
    assert!(block_pieces().is_empty());
    assert!(render_block("ext/card", [Value::Null, Value::Null, Value::Null]).is_none());
    assert!(widget_type("ext_widget").is_none());
    assert!(widget_forms().is_empty() && block_names().is_empty());
    assert!(widget_form("w", "2", &Value::Null).is_none());
    assert!(update_widget("w", [Value::Null, Value::Null]).is_none());
    assert!(post_types().is_empty() && taxonomies().is_empty());
    assert!(rewritten().is_empty() && !in_scope());
    assert!(!theme_supports("custom-logo"));
    assert!(render_widget("ext_widget", [Value::Null, Value::Null]).is_none());
    let dispatch: Arc<dyn Dispatch> = Arc::new(Blocks);
    scoped(&dispatch, || {
        assert!(in_scope());
        assert_eq!(
            rewritten(),
            [RewriteItem::Rule(
                "a/?$".into(),
                "index.php?a=1".into(),
                true
            )]
        );
        assert!(has_dispatch() && has_block_hooks() && has_filter("maybe_null"));
        assert!(!has_filter("other"));
        assert_eq!(
            block_type("ext/card").map(|b| b.name),
            Some("ext/card".into())
        );
        assert!(block_type("ext/other").is_none());
        assert_eq!(
            block_hooks(),
            [("core/post-title".into(), "after".into(), "ext/card".into())]
        );
        let args = [Value::Null, Value::Int(5), Value::Null];
        assert_eq!(render_block("ext/card", args.clone()), Some(Value::Int(5)));
        assert!(render_block("ext/other", args).is_none());
        assert_eq!(block_pieces(), [BlockPiece::Html(b"piece".to_vec())]);
        assert_eq!(
            widget_type("ext_widget").map(|w| w.class_name),
            Some("widget_ext".into())
        );
        assert!(widget_type("other").is_none());
        assert_eq!(widget_forms().len(), 1);
        assert_eq!(widget_form("w", "2", &Value::Null), Some(b"w-2".to_vec()));
        let kept = update_widget("w", [Value::Int(1), Value::Int(2)]);
        assert_eq!(kept, Some(Value::Int(1)));
        assert_eq!(block_names(), ["ext/card"]);
        assert_eq!(post_types(), [("ext_ticket".into(), Value::Int(1))]);
        assert_eq!(taxonomies(), [kind()]);
        assert!(theme_supports("custom-logo") && !theme_supports("custom-header"));
        let both = [Value::Null, Value::Null];
        assert_eq!(
            render_widget("ext_widget", both.clone()),
            Some(b"printed".to_vec())
        );
        assert!(render_widget("other", both).is_none());
        // An answer of `null` is taken, where `apply_filters` keeps the value.
        let answer = apply_filters_taking_any("maybe_null", Value::Int(1), Vec::new);
        assert_eq!(answer, Value::Null);
        let answer = apply_filters_taking_any("maybe_int", Value::Int(1), Vec::new);
        assert_eq!(answer, Value::Int(7));
    });
}

struct Odd;

/// A flag's filter counts an answer of any type by PHP's truth, and leaves
/// the flag as it was without an extension or for arguments that cannot
/// cross.
#[test]
fn a_flag_filter_counts_an_answer_by_php_truth() {
    for (answer, truth) in [
        (Value::Bool(true), true),
        (Value::Bool(false), false),
        (Value::Int(1), true),
        (Value::Int(0), false),
        (text("yes"), true),
        (text("0"), false),
        (text(""), false),
        (Value::Null, false),
        (texts(&[]), false),
        (texts(&["x"]), true),
    ] {
        let (answering, dispatch) = fixed(answer.clone());
        for flag in [true, false] {
            let got = scoped(&dispatch, || {
                apply_filters_truthy("post_password_required", flag, &[&1_i64])
            });
            assert_eq!(got, truth, "{answer:?} for {flag}");
        }
        assert_eq!(seen(&answering).len(), 2);
    }
    assert!(apply_filters_truthy("unattached", true, &[]));
    assert!(!apply_filters_truthy("unattached", false, &[]));
    let (answering, dispatch) = fixed(Value::Bool(false));
    let got = scoped(&dispatch, || {
        apply_filters_truthy("post_password_required", true, &[&Odd])
    });
    assert!(got && seen(&answering).is_empty());
}

/// The untyped filter with lazy arguments makes them only for an attached
/// hook, and takes an answer of any type.
#[test]
fn untyped_filters_make_their_arguments_when_attached() {
    let made = std::cell::Cell::new(0);
    let args = || {
        made.set(made.get() + 1);
        vec![Value::Int(7)]
    };
    let kept = apply_filters_among_untyped_with("unattached", Value::Bool(true), args, Vec::new());
    assert_eq!((kept, made.get()), (Value::Bool(true), 0));
    let (answering, dispatch) = fixed(Value::Int(1));
    let got = scoped(&dispatch, || {
        apply_filters_among_untyped_with(
            "wp_kses_force_legacy_parser",
            Value::Bool(false),
            args,
            Vec::new(),
        )
    });
    assert_eq!((got, made.get()), (Value::Int(1), 1));
    assert_eq!(seen(&answering)[0].2, [Value::Int(7)]);
}

/// Runs the callback `yes` and no other, and notes what it was handed.
struct Counting(Mutex<Vec<String>>);

impl Dispatch for Counting {
    fn attached(&self, _: &str) -> bool {
        false
    }

    fn filter(&self, _: &str, value: Value, _: &[Value]) -> Value {
        value
    }

    fn action(&self, _: &str, _: &[Value]) {}

    fn term_count(&self, taxonomy: &str, callback: &str, tt_ids: &[u64]) -> bool {
        if let Ok(mut told) = self.0.lock() {
            told.push(format!("{taxonomy} {callback} {tt_ids:?}"));
        }
        callback == "yes"
    }
}

#[test]
fn a_count_callback_runs_where_the_dispatcher_runs_it() {
    let counting = Arc::new(Counting(Mutex::new(Vec::new())));
    let dispatch: Arc<dyn Dispatch> = counting.clone();
    assert!(!term_count("ext_kind", "yes", &[1]));
    assert!(maybe(Some(&dispatch), || term_count(
        "ext_kind",
        "yes",
        &[4, 5]
    )));
    assert!(!maybe(Some(&dispatch), || term_count(
        "ext_kind",
        "no",
        &[6]
    )));
    let told = counting
        .0
        .lock()
        .map(|told| told.clone())
        .unwrap_or_default();
    assert_eq!(told, ["ext_kind yes [4, 5]", "ext_kind no [6]"]);
}

#[test]
fn a_dispatcher_with_no_count_callback_runs_none() {
    let (_, dispatch) = fixed(Value::Null);
    assert!(!dispatch.term_count("ext_kind", "yes", &[1]));
}

/// The option a save action names: the first argument of the actions that
/// pass it, the suffix of the ones named for it, none for any other hook.
#[test]
fn a_save_action_names_its_option() {
    let args = [text("blogname"), text("old")];
    for hook in [
        "add_option",
        "added_option",
        "update_option",
        "updated_option",
        "delete_option",
        "deleted_option",
    ] {
        assert_eq!(saved_option(hook, &args), Some(&b"blogname"[..]), "{hook}");
        assert_eq!(saved_option(hook, &[]), None, "{hook}");
        assert_eq!(saved_option(hook, &[Value::Int(1)]), None, "{hook}");
    }
    for (hook, name) in [
        ("add_option_theme", "theme"),
        ("update_option_theme", "theme"),
        ("delete_option_theme", "theme"),
    ] {
        assert_eq!(saved_option(hook, &args), Some(name.as_bytes()), "{hook}");
    }
    for hook in ["save_post", "option_blogname", "updated_option_x", ""] {
        assert_eq!(saved_option(hook, &args), None, "{hook}");
    }
}

#[test]
fn ordinary_callbacks_run_once_at_ten_when_an_action_is_split() {
    let (log, dispatch) = fixed(Value::Null);
    do_action_between("user_register", &[], (i32::MIN, i32::MAX));
    scoped(&dispatch, || {
        do_action_between("user_register", &[], (i32::MIN, 9));
        do_action_between("user_register", &[Value::Int(2)], (10, 10));
        do_action_between("user_register", &[], (11, i32::MAX));
        do_action_between("unattached", &[], (10, 10));
    });
    assert_eq!(
        seen(&log),
        [("user_register".into(), Value::Null, vec![Value::Int(2)])]
    );
}

/// Notes the actions it is told of that nobody hooks.
#[derive(Default)]
struct Told(Mutex<Vec<(String, Vec<Value>)>>);

impl Dispatch for Told {
    fn attached(&self, hook: &str) -> bool {
        hook == "hooked"
    }

    fn filter(&self, _: &str, value: Value, _: &[Value]) -> Value {
        value
    }

    fn action(&self, _: &str, _: &[Value]) {}

    fn counted(&self, hook: &str, args: &[Value]) {
        if let Ok(mut told) = self.0.lock() {
            told.push((hook.into(), args.to_vec()));
        }
    }
}

/// An action nobody hooks is counted with its arguments by every way of
/// firing it, one somebody hooks is not counted here.
#[test]
fn unhooked_actions_are_counted_by_every_way_of_firing_them() {
    let counting = Arc::new(Told::default());
    let dispatch: Arc<dyn Dispatch> = counting.clone();
    scoped(&dispatch, || {
        count_unattached("plain", || vec![Value::Int(1)]);
        count_unattached("hooked", || vec![Value::Int(2)]);
        do_action("plain", &[&5_i64]);
        do_action("hooked", &[&6_i64]);
        do_action_printing("plain", &[&7_i64], Vec::new());
        do_action_among("plain", &[&8_i64], Vec::new());
    });
    let told = counting.0.lock().unwrap().clone();
    let expected: Vec<(String, Vec<Value>)> = [1, 5, 7, 8]
        .into_iter()
        .map(|n| ("plain".to_string(), vec![Value::Int(n)]))
        .collect();
    assert_eq!(told, expected);
}

/// A theme's callback is run only by a dispatcher that has a theme: with
/// none, or one that does not, nothing answers.
#[test]
fn a_comment_list_callback_is_answered_only_by_a_dispatcher_with_a_theme() {
    let args = [Value::Int(1)];
    assert_eq!(theme_callback(1, "wp_list_comments", &args), None);
    let dispatcher: Arc<dyn Dispatch> = Arc::new(Counting(Mutex::new(Vec::new())));
    scoped(&dispatcher, || {
        assert_eq!(theme_callback(1, "wp_list_comments", &args), None);
    });
}

/// What an extension's `wp_die()` ended the request with is handed over by
/// a dispatcher that kept it, and is none without one or for any other.
#[test]
fn a_refusal_is_taken_from_a_dispatcher_that_kept_it() {
    struct Died;
    impl Dispatch for Died {
        fn attached(&self, _: &str) -> bool {
            true
        }
        fn filter(&self, _: &str, value: Value, _: &[Value]) -> Value {
            value
        }
        fn action(&self, _: &str, _: &[Value]) {}
        fn died(&self) -> Option<(String, String, u16)> {
            Some(("No.".into(), "Title".into(), 403))
        }
    }
    assert_eq!(died(), None);
    let plain: Arc<dyn Dispatch> = Arc::new(Counting(Mutex::new(Vec::new())));
    assert_eq!(scoped(&plain, died), None);
    let kept: Arc<dyn Dispatch> = Arc::new(Died);
    assert_eq!(
        scoped(&kept, died),
        Some(("No.".into(), "Title".into(), 403))
    );
}

/// What an extension's block enqueues and what a theme's callback answers
/// come from the dispatcher that has them, handed the name and arguments.
#[test]
fn a_block_s_assets_and_a_theme_s_callback_come_from_the_dispatcher() {
    struct Having;
    impl Dispatch for Having {
        fn attached(&self, _: &str) -> bool {
            true
        }
        fn filter(&self, _: &str, value: Value, _: &[Value]) -> Value {
            value
        }
        fn action(&self, _: &str, _: &[Value]) {}
        fn block_assets(&self, name: &str) -> Option<BlockAssets> {
            (name == "ext/block").then(|| BlockAssets {
                styles: vec!["ext-style".into()],
                ..BlockAssets::default()
            })
        }
        fn theme_callback(&self, number: u32, hook: &str, args: &[Value]) -> Option<Value> {
            (number == 3 && hook == "wp_list_comments").then_some(Value::Int(args.len() as i64))
        }
    }
    let having: Arc<dyn Dispatch> = Arc::new(Having);
    let args = [Value::Null, Value::Null];
    assert_eq!(block_assets("ext/block"), None);
    scoped(&having, || {
        let assets = block_assets("ext/block").unwrap();
        assert_eq!(assets.styles, ["ext-style"]);
        assert_eq!(block_assets("ext/other"), None);
        let answer = theme_callback(3, "wp_list_comments", &args);
        assert_eq!(answer, Some(Value::Int(2)));
        assert_eq!(theme_callback(4, "wp_list_comments", &args), None);
    });
}

/// Every revision is kept of a type that has them and none of another, and
/// the type's own filter is handed what the general one answers.
#[test]
fn the_revisions_filters_answer_how_many_are_kept() {
    let none = || Value::Null;
    assert_eq!(revisions_to_keep("post", true, |_, kept| kept), -1);
    assert_eq!(revisions_to_keep("post", false, |_, kept| kept), 0);
    assert!(revisions_enabled("post", true, none));
    assert!(!revisions_enabled("post", false, none));
    let (fixed, dispatch) = fixed(text("3"));
    assert!(scoped(&dispatch, || revisions_enabled("post", false, none)));
    let handed = |hook: &str, kept| (hook.to_string(), kept, vec![Value::Null]);
    assert_eq!(
        seen(&fixed),
        [
            handed("wp_revisions_to_keep", Value::Int(0)),
            handed("wp_post_revisions_to_keep", text("3")),
        ]
    );
}

/// Callbacks on every hook but `unattached`, none of which runs to its end.
#[derive(Default)]
struct Never(Mutex<Vec<String>>);

impl Dispatch for Never {
    fn attached(&self, hook: &str) -> bool {
        hook != "unattached"
    }

    fn filter(&self, hook: &str, value: Value, _: &[Value]) -> Value {
        self.uncrossed(hook, false);
        value
    }

    fn action(&self, hook: &str, _: &[Value]) {
        self.uncrossed(hook, false);
    }

    fn unrun(&self, hook: &str) -> u64 {
        let due = self.0.lock().unwrap();
        due.iter().filter(|due| *due == hook).count() as u64
    }

    fn uncrossed(&self, hook: &str, _: bool) {
        self.0.lock().unwrap().push(hook.into());
    }
}

/// A check has run when nothing is on its hook or every callback ran to its
/// end, also after one that did not; one the host does not fire never has.
#[test]
fn a_check_is_told_apart_from_one_that_did_not_run() {
    let filter = |hook: &str| checked(hook, || apply_filters(hook, 5_i64, &[]));
    assert_eq!(filter("hook"), (5, Ok(())));
    assert_eq!(unserved("hook"), Ok(()));
    let (_, ran) = fixed(Value::Int(9));
    let never: Arc<dyn Dispatch> = Arc::new(Never::default());
    scoped(&ran, || assert_eq!(filter("hook"), (9, Ok(()))));
    scoped(&never, || {
        assert_eq!(filter("hook"), (5, Err(Unrun)));
        assert_eq!(filter("unattached"), (5, Ok(())));
        assert_eq!(checked("hook", || 1), (1, Ok(())));
        assert_eq!(checked("other", || do_action("hook", &[])), ((), Ok(())));
        assert_eq!(checked("hook", || do_action("hook", &[])).1, Err(Unrun));
        assert_eq!(unserved("hook"), Err(Unrun));
        assert_eq!(unserved("unattached"), Ok(()));
    });
    assert_eq!(ran.unrun("hook"), 0);
    ran.uncrossed("hook", true);
}

/// A value or an argument that does not cross keeps the callbacks from
/// running, and leaves the value as it was.
#[test]
fn a_hook_that_does_not_cross_has_not_run() {
    struct Own;
    let never = Arc::new(Never::default());
    let dispatch: Arc<dyn Dispatch> = never.clone();
    scoped(&dispatch, || {
        assert_eq!(apply_filters("argument", 1_i64, &[&Own]), 1);
        apply_filters("value", Own, &[]);
        do_action("action", &[&Own]);
        do_action("unattached", &[&Own]);
        assert!(apply_filters_truthy("flag", true, &[&Own]));
    });
    let due = never.0.lock().unwrap().clone();
    assert_eq!(due, ["argument", "value", "action", "flag"]);
}

/// The settings of the extensions, and the default of a missing option.
struct Settings(Vec<(String, Value)>);

impl Dispatch for Settings {
    fn attached(&self, _: &str) -> bool {
        false
    }

    fn filter(&self, _: &str, value: Value, _: &[Value]) -> Value {
        value
    }

    fn action(&self, _: &str, _: &[Value]) {}

    fn settings(&self) -> Vec<(String, Value)> {
        self.0.clone()
    }
}

#[test]
fn a_missing_option_has_its_registered_default() {
    let args = |key: &str| Value::Array(vec![(Key::String(key.into()), text("blue"))]);
    let all = vec![
        ("plain".to_string(), args("label")),
        ("colour".to_string(), args("default")),
    ];
    let registered: Arc<dyn Dispatch> = Arc::new(Settings(all.clone()));
    let (_, none) = fixed(Value::Null);
    assert_eq!(scoped(&registered, settings), all);
    assert_eq!(scoped(&none, settings), []);
    assert_eq!(settings(), []);
    let default = |name: &str| scoped(&registered, || option_default(name));
    assert_eq!(default("colour"), text("blue"));
    assert_eq!(default("plain"), Value::Bool(false));
    assert_eq!(default("other"), Value::Bool(false));
}

/// An exporter's answer and the suggested privacy texts are the dispatcher's.
#[test]
fn personal_data_and_privacy_texts_are_the_extensions() {
    struct Private;
    impl Dispatch for Private {
        fn attached(&self, _: &str) -> bool {
            false
        }
        fn filter(&self, _: &str, value: Value, _: &[Value]) -> Value {
            value
        }
        fn action(&self, _: &str, _: &[Value]) {}
        fn personal_data(&self, list: &str, callback: &str, args: [Value; 2]) -> Option<Value> {
            let [address, _] = args;
            (list == "exporters" && callback == "orders").then_some(address)
        }
        fn policy_content(&self) -> Vec<(String, String)> {
            vec![("Shop".into(), "Orders are kept.".into())]
        }
    }
    let dispatch: Arc<dyn Dispatch> = Arc::new(Private);
    scoped(&dispatch, || {
        let asked =
            |list, callback| personal_data(list, callback, [text("a@b.test"), Value::Int(1)]);
        assert_eq!(asked("exporters", "orders"), Some(text("a@b.test")));
        assert_eq!(asked("erasers", "orders"), None);
        let shop = ("Shop".to_string(), "Orders are kept.".to_string());
        assert_eq!(policy_content(), [shop]);
    });
}

/// Without a word of its own a dispatcher decides a check of capabilities
/// where a callback listens; without a dispatcher nobody does.
#[test]
fn capabilities_are_decided_where_a_callback_listens() {
    struct Listening(&'static str);
    impl Dispatch for Listening {
        fn attached(&self, hook: &str) -> bool {
            hook == self.0
        }
        fn filter(&self, _: &str, value: Value, _: &[Value]) -> Value {
            value
        }
        fn action(&self, _: &str, _: &[Value]) {}
    }
    let decided = |hook| {
        let dispatch: Arc<dyn Dispatch> = Arc::new(Listening(hook));
        scoped(&dispatch, || decides_caps(&["ext_own".to_string()]))
    };
    assert!(decided("user_has_cap"));
    assert!(!decided("map_meta_cap"));
    assert!(!decides_caps(&["ext_own".to_string()]));
}

/// A halt is read once by the filter that runs the core callback, then gone.
#[test]
fn a_halt_is_read_once() {
    assert!(!halted());
    halt();
    assert!(halted());
    assert!(!halted());
}

/// `filter_user_num_posts()` fires `get_usernumposts` with the count as a
/// numeric string, the user ID, the sorted deduplicated post types and
/// `$public_only`, and reports `Err(Unrun)` when a callback fails to finish.
#[test]
fn filter_user_num_posts_sorts_types_and_reports_unrun() {
    use std::sync::Mutex;

    struct Capture {
        answer: Value,
        fail: bool,
        unrun: Mutex<u64>,
        seen: Mutex<Vec<(Value, Vec<Value>)>>,
    }
    impl Dispatch for Capture {
        fn attached(&self, hook: &str) -> bool {
            hook == "get_usernumposts"
        }

        fn filter(&self, _: &str, value: Value, args: &[Value]) -> Value {
            self.seen.lock().unwrap().push((value, args.to_vec()));
            if self.fail {
                *self.unrun.lock().unwrap() += 1;
            }
            self.answer.clone()
        }

        fn unrun(&self, _: &str) -> u64 {
            *self.unrun.lock().unwrap()
        }

        fn action(&self, _: &str, _: &[Value]) {}
    }
    let types = vec!["post".to_string(), "page".to_string(), "post".to_string()];
    assert_eq!(
        filter_user_num_posts(3, 7, &types, true),
        (text("3"), Ok(()))
    );
    let ok = Arc::new(Capture {
        answer: text("9"),
        fail: false,
        unrun: Mutex::new(0),
        seen: Mutex::default(),
    });
    let dispatch: Arc<dyn Dispatch> = ok.clone();
    assert_eq!(
        scoped(&dispatch, || filter_user_num_posts(3, 7, &types, true)),
        (text("9"), Ok(()))
    );
    let expected_types = Value::Array(vec![
        (Key::Int(0), text("page")),
        (Key::Int(1), text("post")),
    ]);
    assert_eq!(
        *ok.seen.lock().unwrap(),
        [(
            text("3"),
            vec![Value::Int(7), expected_types, Value::Bool(true)],
        )]
    );
    let broken: Arc<dyn Dispatch> = Arc::new(Capture {
        answer: text("3"),
        fail: true,
        unrun: Mutex::new(0),
        seen: Mutex::default(),
    });
    assert_eq!(
        scoped(&broken, || filter_user_num_posts(3, 7, &types, false)),
        (text("3"), Err(Unrun))
    );
}

/// `editable_roles` lists the roles a role may be given from: an answer
/// that drops one refuses it, a callback that did not run to its end refuses
/// all, and an answer that is no array allows none.
#[test]
fn the_editable_roles_filter_decides_which_roles_are_given() {
    let role =
        |name: &str, entries: Vec<(Key, Value)>| (Key::String(name.into()), Value::Array(entries));
    let named = Value::String(b"Editor".to_vec());
    let all = vec![
        role(
            "editor",
            vec![(Key::String(b"name".to_vec()), named.clone())],
        ),
        role("empty", Vec::new()),
        (
            Key::Int(7),
            Value::Array(vec![(Key::Int(0), Value::Int(1))]),
        ),
    ];
    let editable = |name: &str| editable_role(&all, name.as_bytes());
    assert_eq!(editable("editor"), Ok(true));
    assert_eq!(editable("empty"), Ok(false));
    assert_eq!(editable("7"), Ok(true));
    assert_eq!(editable("author"), Ok(false));
    let (fixed, dispatch) = fixed(Value::Array(vec![role(
        "author",
        vec![(Key::String(b"name".to_vec()), named)],
    )]));
    scoped(&dispatch, || {
        assert_eq!(editable("editor"), Ok(false));
        assert_eq!(editable("author"), Ok(true));
    });
    let handed = seen(&fixed);
    assert_eq!(handed[0].0, "editable_roles");
    assert_eq!(handed[0].1, Value::Array(all.clone()));
    assert!(handed[0].2.is_empty());
    let (_, dispatch) = self::fixed(Value::String(b"all".to_vec()));
    scoped(&dispatch, || assert_eq!(editable("editor"), Ok(false)));
    let never: Arc<dyn Dispatch> = Arc::new(Never::default());
    scoped(&never, || assert_eq!(editable("editor"), Err(Unrun)));
}

/// A transient's action names the transient by its first argument, or by
/// the hook's suffix.
#[test]
fn a_transient_action_names_its_transient() {
    let name = Value::String(b"feed".to_vec());
    let args = [name];
    for hook in [
        "set_transient",
        "deleted_transient",
        "set_site_transient",
        "deleted_site_transient",
    ] {
        assert_eq!(saved_transient(hook, &args), Some(&b"feed"[..]), "{hook}");
        assert_eq!(saved_transient(hook, &[]), None, "{hook}");
    }
    for hook in [
        "set_transient_feed",
        "delete_transient_feed",
        "set_site_transient_feed",
        "delete_site_transient_feed",
    ] {
        assert_eq!(saved_transient(hook, &[]), Some(&b"feed"[..]), "{hook}");
    }
    assert_eq!(saved_transient("save_post", &args), None);
}

/// `register_block_type_from_metadata()`: block.json's positions in snake
/// case, a hook on the block itself, an unknown position and a name that
/// is not text left out.
#[test]
fn block_hooks_follow_register_block_type_from_metadata() {
    let json = br#"{"blockHooks":{"a/before":"before","a/after":"after","a/first":"firstChild","a/last":"lastChild","a/self":"after","a/bad":"middle","a/num":3}}"#;
    let metadata = hyscribe_phpser::json_decode(json).unwrap();
    let all: Vec<_> = hook_positions("a/self", &metadata).collect();
    assert_eq!(
        all,
        [
            ("a/before", "before"),
            ("a/after", "after"),
            ("a/first", "first_child"),
            ("a/last", "last_child"),
        ]
    );
    let none = hyscribe_phpser::json_decode(b"{}").unwrap();
    assert_eq!(hook_positions("a/self", &none).count(), 0);
    let list = hyscribe_phpser::json_decode(br#"{"blockHooks":["before"]}"#).unwrap();
    assert_eq!(hook_positions("a/self", &list).count(), 0);
    let bytes = Value::Array(vec![(
        Key::String(b"a/\xff".to_vec()),
        Value::String(b"after".to_vec()),
    )]);
    let bytes = Value::Array(vec![(Key::String(b"blockHooks".to_vec()), bytes)]);
    assert_eq!(hook_positions("a/self", &bytes).count(), 0);
}

#[test]
fn a_split_boolean_filter_keeps_its_input_except_at_the_callback_priority() {
    let run = |range| filter_between("flood", true, &[Value::Int(3)], range);
    assert!(run((10, 10)));
    let (log, dispatch) = fixed(Value::Bool(false));
    scoped(&dispatch, || {
        assert!(run((i32::MIN, 9)));
        assert!(!run((10, 10)));
        assert!(run((11, i32::MAX)));
    });
    assert_eq!(
        seen(&log),
        [("flood".into(), Value::Bool(true), vec![Value::Int(3)])]
    );
    let (_, dispatch) = fixed(Value::Int(0));
    assert!(scoped(&dispatch, || run((10, 10))));
}
