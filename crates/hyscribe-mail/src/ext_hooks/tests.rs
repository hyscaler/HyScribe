// SPDX-License-Identifier: AGPL-3.0-or-later

use std::sync::{Arc, Mutex, PoisonError};

use hyscribe_model::hooks::{Dispatch, scoped};
use hyscribe_testkit::hooks::recorded;

use super::*;

fn text(s: &str) -> Value {
    Value::String(s.as_bytes().to_vec())
}

fn entry(name: &str, value: Value) -> (Key, Value) {
    (Key::String(name.as_bytes().to_vec()), value)
}

fn mail() -> Mail {
    Mail {
        to: b"a@example.test,Bee <b@example.test>".to_vec(),
        subject: b"Hello".to_vec(),
        message: b"Hi there".to_vec(),
        headers: b"Cc: c@example.test\nReply-To: r@example.test".to_vec(),
    }
}

/// `atts()` of [`mail`] with the entries of `changes` replaced.
fn atts_with(changes: &[(&str, Value)]) -> Value {
    let Value::Array(mut entries) = atts(&mail()) else {
        unreachable!()
    };
    for (name, value) in changes {
        let key = Key::String(name.as_bytes().to_vec());
        if let Some(slot) = entries.iter_mut().find(|(k, _)| *k == key) {
            slot.1 = value.clone();
        } else {
            entries.push((key, value.clone()));
        }
    }
    Value::Array(entries)
}

#[test]
fn the_sender_s_filters_reach_the_extensions() {
    let answers = [
        ("wp_mail_from", text("from@example.test")),
        ("wp_mail_from_name", text("Shop")),
        ("wp_mail_content_type", text("text/html")),
        ("wp_mail_charset", text("ISO-8859-1")),
    ];
    let (got, fired) = recorded(&answers, || {
        [
            ExtHooks.wp_mail_from(b"wordpress@localhost".to_vec()),
            ExtHooks.wp_mail_from_name(b"WordPress".to_vec()),
            ExtHooks.wp_mail_content_type(b"text/plain".to_vec()),
            ExtHooks.wp_mail_charset(b"UTF-8".to_vec()),
        ]
    });
    let answered: [&[u8]; 4] = [b"from@example.test", b"Shop", b"text/html", b"ISO-8859-1"];
    assert_eq!(got, answered);
    let names: Vec<_> = fired
        .iter()
        .map(|(hook, value, args)| (hook.as_str(), value.clone(), args.len()))
        .collect();
    let expected = [
        ("wp_mail_from", text("wordpress@localhost"), 0),
        ("wp_mail_from_name", text("WordPress"), 0),
        ("wp_mail_content_type", text("text/plain"), 0),
        ("wp_mail_charset", text("UTF-8"), 0),
    ];
    assert_eq!(names, expected);
}

#[test]
fn the_wp_mail_filter_is_handed_wordpress_s_array() {
    let (got, fired) = recorded(&[], || ExtHooks.wp_mail(mail()));
    assert_eq!(got, mail());
    let wanted = Value::Array(vec![
        entry("to", text("a@example.test,Bee <b@example.test>")),
        entry("subject", text("Hello")),
        entry("message", text("Hi there")),
        entry(
            "headers",
            text("Cc: c@example.test\nReply-To: r@example.test"),
        ),
        entry("attachments", Value::Array(Vec::new())),
        entry("embeds", Value::Array(Vec::new())),
    ]);
    // Core's own callback of the filter asks for the message's type.
    let asked = (
        "wp_mail_content_type".to_string(),
        text("text/plain"),
        Vec::new(),
    );
    assert_eq!(fired, [("wp_mail".to_string(), wanted, Vec::new()), asked]);
    // Without an extension on it nothing is built.
    assert_eq!(ExtHooks.wp_mail(mail()), mail());
}

#[test]
fn core_asks_for_the_type_of_the_message_as_it_stands() {
    let kind = |changes: &[(&str, Value)]| content_type(&atts_with(changes));
    assert_eq!(kind(&[]), Some(b"text/plain".to_vec()));
    let headers = |text_: &str| kind(&[("headers", text(text_))]);
    let html = Some(b"text/html".to_vec());
    assert_eq!(
        headers("X: y\r\ncontent-TYPE : text/html; charset=UTF-8"),
        html
    );
    assert_eq!(
        headers("no colon\nContent-Type: text/html\nContent-Type: text/x"),
        html
    );
    assert_eq!(headers("Cc: a@example.test"), Some(b"text/plain".to_vec()));
    let lines = Value::Array(vec![
        (Key::Int(0), text("Content-Type: text/html")),
        (Key::Int(1), Value::Int(1)),
    ]);
    assert_eq!(kind(&[("headers", lines)]), html);
    assert_eq!(
        kind(&[("headers", Value::Int(1))]),
        Some(b"text/plain".to_vec())
    );
    // Without a message there is nothing to ask for.
    assert_eq!(kind(&[("message", Value::Null)]), None);
    let (_, fired) = recorded(&[], || {
        ExtHooks.wp_mail(Mail {
            headers: b"Content-Type: text/html".to_vec(),
            ..mail()
        })
    });
    let types: Vec<_> = fired
        .iter()
        .filter(|(hook, ..)| hook == "wp_mail_content_type")
        .collect();
    assert_eq!(types.len(), 1);
    assert_eq!(types[0].1, text("text/html"));
}

#[test]
fn the_headers_wp_mail_keeps_are_the_ones_it_does_not_read() {
    let kept = |headers: &[u8]| others(headers);
    assert_eq!(kept(b""), Value::Array(Vec::new()));
    assert_eq!(
        kept(b"Cc: a\nBCC: b\nReply-To: c\nFrom: d\nContent-Type: e"),
        Value::Array(Vec::new())
    );
    let wanted = Value::Array(vec![
        entry("X-One", text("2")),
        (Key::Int(7), text("seven")),
        entry("X-Two", text("a: b")),
    ]);
    assert_eq!(
        kept(b"X-One: 1\r\n7: seven\nno colon\n X-Two : a: b \nX-One:2"),
        wanted
    );
    // `trim()` takes a NUL off a name, as it does in PHP.
    assert_eq!(
        kept(b"X-Bad\0: 1"),
        Value::Array(vec![entry("X-Bad", text("1"))])
    );
}

#[test]
fn the_wp_mail_answer_is_read_back_as_wp_mail_reads_it() {
    let list = |items: &[&str]| {
        Value::Array(
            items
                .iter()
                .zip(0..)
                .map(|(item, n)| (Key::Int(n), text(item)))
                .collect(),
        )
    };
    let answer = |changes: &[(&str, Value)]| {
        recorded(&[("wp_mail", atts_with(changes))], || {
            ExtHooks.wp_mail(mail())
        })
        .0
    };
    let edited = answer(&[
        ("to", list(&["x@example.test", "Y <y@example.test>"])),
        ("subject", text("Edited")),
        ("message", text("Body")),
        (
            "headers",
            list(&["Cc: c@example.test", "Bcc: d@example.test"]),
        ),
        ("attachments", list(&["/etc/passwd"])),
    ]);
    let wanted = Mail {
        to: b"x@example.test,Y <y@example.test>".to_vec(),
        subject: b"Edited".to_vec(),
        message: b"Body".to_vec(),
        headers: b"Cc: c@example.test\nBcc: d@example.test".to_vec(),
    };
    assert_eq!(edited, wanted);
    // A key that is not set, or null, keeps its value.
    let kept = answer(&[("subject", Value::Null)]);
    assert_eq!(kept, mail());
    let mut partial = atts_with(&[]);
    if let Value::Array(entries) = &mut partial {
        entries.retain(|(key, _)| *key != Key::String(b"headers".to_vec()));
    }
    let (got, _) = recorded(&[("wp_mail", partial)], || ExtHooks.wp_mail(mail()));
    assert_eq!(got, mail());
    // An answer of another shape leaves the message as it was.
    for answer in [
        Value::Bool(false),
        Value::Null,
        text("not an array"),
        atts_with(&[("subject", Value::Int(3))]),
        atts_with(&[("subject", list(&["a"]))]),
        atts_with(&[("message", Value::Array(Vec::new()))]),
        atts_with(&[("to", Value::Int(3))]),
        atts_with(&[("to", Value::Array(vec![(Key::Int(0), Value::Int(1))]))]),
        atts_with(&[("headers", Value::Bool(true))]),
    ] {
        let (got, _) = recorded(&[("wp_mail", answer.clone())], || ExtHooks.wp_mail(mail()));
        assert_eq!(got, mail(), "{answer:?}");
    }
    // A message past the size an answer may hold is refused whole.
    let huge = Value::String(vec![b'x'; MAX_ANSWER]);
    let (got, _) = recorded(&[("wp_mail", atts_with(&[("message", huge)]))], || {
        ExtHooks.wp_mail(mail())
    });
    assert_eq!(got, mail());
    let fits = Value::String(vec![b'x'; MAX_ANSWER - 200]);
    let (got, _) = recorded(&[("wp_mail", atts_with(&[("message", fits)]))], || {
        ExtHooks.wp_mail(Mail::default())
    });
    assert_eq!(got.message.len(), MAX_ANSWER - 200);
}

#[test]
fn pre_wp_mail_ends_the_call_with_any_answer_but_null() {
    let asked =
        |answer: Value| recorded(&[("pre_wp_mail", answer)], || ExtHooks.pre_wp_mail(&mail()));
    let (got, fired) = asked(Value::Bool(false));
    assert_eq!(got, Some(false));
    assert_eq!(
        fired,
        [("pre_wp_mail".to_string(), Value::Null, vec![atts(&mail())])]
    );
    assert_eq!(asked(Value::Bool(true)).0, Some(true));
    // The call returns what the filter gave: truthy or not to the caller.
    assert_eq!(asked(text("yes")).0, Some(true));
    assert_eq!(asked(Value::Int(0)).0, Some(false));
    assert_eq!(asked(text("0")).0, Some(false));
    assert_eq!(asked(Value::Array(Vec::new())).0, Some(false));
    assert_eq!(asked(Value::Null).0, None);
    assert_eq!(ExtHooks.pre_wp_mail(&mail()), None);
}

#[test]
fn pre_wp_mail_is_handed_the_array_the_filter_gave() {
    let to = Value::Array(vec![
        (Key::Int(0), text("a@example.test")),
        (Key::Int(1), text("b@example.test")),
    ]);
    let given = atts_with(&[("to", to), ("attachments", text("kept as it was"))]);
    let (_, fired) = recorded(&[("wp_mail", given.clone())], || {
        let filtered = ExtHooks.wp_mail(mail());
        // A message that is not the one filtered is handed as it stands.
        let other = Mail {
            subject: b"Other".to_vec(),
            ..filtered.clone()
        };
        ExtHooks.pre_wp_mail(&other);
        ExtHooks.wp_mail(mail());
        ExtHooks.pre_wp_mail(&filtered);
    });
    let pre: Vec<&Vec<Value>> = fired
        .iter()
        .filter(|f| f.0 == "pre_wp_mail")
        .map(|f| &f.2)
        .collect();
    assert_eq!(pre.len(), 2);
    assert_ne!(pre[0][0], given);
    assert_eq!(pre[1][0], given);
    // Taken once: a later message is not handed an earlier one's array.
    let (_, fired) = recorded(&[], || {
        ExtHooks.pre_wp_mail(&mail());
        ExtHooks.pre_wp_mail(&mail());
    });
    assert!(fired.iter().all(|f| f.2[0] == atts(&mail())));
}

/// Answers nothing, with the hooks of `names` attached, and keeps the filters
/// it was asked.
struct Attached(&'static [&'static str], Mutex<Vec<String>>);

impl Dispatch for Attached {
    fn attached(&self, hook: &str) -> bool {
        self.0.contains(&hook)
    }

    fn filter(&self, hook: &str, value: Value, _: &[Value]) -> Value {
        self.1
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(hook.into());
        value
    }

    fn action(&self, _: &str, _: &[Value]) {}
}

#[test]
fn wp_mail_asks_the_extensions_only_where_one_listens_to_it_or_to_the_type() {
    let asked = |names: &'static [&'static str]| {
        let dispatch = Arc::new(Attached(names, Mutex::default()));
        let shared: Arc<dyn Dispatch> = dispatch.clone();
        let got = scoped(&shared, || ExtHooks.wp_mail(mail()));
        assert_eq!(got, mail());
        let asked = dispatch.1.lock().unwrap_or_else(PoisonError::into_inner);
        asked.clone()
    };
    assert_eq!(asked(&[]), Vec::<String>::new());
    assert_eq!(asked(&["wp_mail"]), ["wp_mail"]);
    assert_eq!(asked(&["wp_mail_content_type"]), ["wp_mail_content_type"]);
}

#[test]
fn an_answer_that_names_only_some_keys_changes_those() {
    let sparse = Value::Array(vec![entry("subject", text("Edited"))]);
    let (got, _) = recorded(&[("wp_mail", sparse)], || ExtHooks.wp_mail(mail()));
    assert_eq!(
        got,
        Mail {
            subject: b"Edited".to_vec(),
            ..mail()
        }
    );
}

/// Counts what no extension listens to, which `did_action()` still reads.
#[derive(Default)]
struct Counting(Mutex<Vec<(String, Vec<Value>)>>);

impl Dispatch for Counting {
    fn attached(&self, _: &str) -> bool {
        false
    }

    fn filter(&self, _: &str, value: Value, _: &[Value]) -> Value {
        value
    }

    fn action(&self, _: &str, _: &[Value]) {}

    fn counted(&self, hook: &str, args: &[Value]) {
        let mut counted = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        counted.push((hook.into(), args.to_vec()));
    }
}

#[test]
fn the_actions_are_handed_the_mail_data_and_the_error() {
    let ((), fired) = recorded(&[], || {
        ExtHooks.wp_mail_succeeded(&mail());
        ExtHooks.wp_mail_failed(&mail(), "why");
    });
    let to = Value::Array(vec![
        (Key::Int(0), text("a@example.test")),
        (Key::Int(1), text("Bee <b@example.test>")),
    ]);
    let none = || Value::Array(Vec::new());
    let data = || {
        vec![
            entry("to", to.clone()),
            entry("subject", text("Hello")),
            entry("message", text("Hi there")),
            entry("headers", none()),
            entry("attachments", none()),
            entry("embeds", none()),
        ]
    };
    let mut failed = data();
    failed.push(entry("phpmailer_exception_code", Value::Int(2)));
    let code = || Key::String(b"wp_mail_failed".to_vec());
    let error = Value::Object {
        class: b"WP_Error".to_vec(),
        properties: vec![
            entry(
                "errors",
                Value::Array(vec![(
                    code(),
                    Value::Array(vec![(Key::Int(0), text("why"))]),
                )]),
            ),
            entry(
                "error_data",
                Value::Array(vec![(code(), Value::Array(failed))]),
            ),
            entry("\0WP_Error\0additional_data", none()),
        ],
    };
    let expected = [
        (
            "wp_mail_succeeded".to_string(),
            Value::Null,
            vec![Value::Array(data())],
        ),
        ("wp_mail_failed".to_string(), Value::Null, vec![error]),
    ];
    assert_eq!(fired, expected);
    // With no callback the actions are only counted.
    let counting = Arc::new(Counting::default());
    let dispatch: Arc<dyn Dispatch> = counting.clone();
    scoped(&dispatch, || {
        ExtHooks.wp_mail_succeeded(&mail());
        ExtHooks.wp_mail_failed(&mail(), "why");
    });
    let counted = counting.0.lock().unwrap();
    let names: Vec<&str> = counted.iter().map(|(hook, _)| hook.as_str()).collect();
    assert_eq!(names, ["wp_mail_succeeded", "wp_mail_failed"]);
    assert!(counted.iter().all(|(_, args)| args.len() == 1));
}

/// A dispatcher that says whether a mail hook's callbacks are running when
/// they are called.
struct Watching(Mutex<Vec<bool>>);

impl Dispatch for Watching {
    fn attached(&self, _: &str) -> bool {
        true
    }

    fn filter(&self, _: &str, value: Value, _: &[Value]) -> Value {
        self.0.lock().unwrap().push(inside());
        value
    }

    fn action(&self, hook: &str, args: &[Value]) {
        self.filter(hook, Value::Null, args);
    }
}

#[test]
fn a_callback_runs_with_the_thread_marked_as_inside_a_mail_hook() {
    let watching = Arc::new(Watching(Mutex::new(Vec::new())));
    let dispatch: Arc<dyn Dispatch> = watching.clone();
    assert!(!inside());
    scoped(&dispatch, || {
        ExtHooks.wp_mail(mail());
        ExtHooks.pre_wp_mail(&mail());
        ExtHooks.wp_mail_from(Vec::new());
        ExtHooks.wp_mail_from_name(Vec::new());
        ExtHooks.wp_mail_content_type(Vec::new());
        ExtHooks.wp_mail_charset(Vec::new());
        ExtHooks.wp_mail_succeeded(&mail());
        ExtHooks.wp_mail_failed(&mail(), "why");
    });
    // Core's own call of `wp_mail_content_type` is one of the nine.
    assert_eq!(*watching.0.lock().unwrap(), [true; 9]);
    assert!(!inside());
    // The mark is put back to what it was, also inside another hook.
    let outer = Entered::new();
    let inner = Entered::new();
    drop(inner);
    assert!(inside());
    drop(outer);
    assert!(!inside());
}

#[test]
fn only_the_kinds_without_a_key_or_link_open_their_text_to_the_extensions() {
    for kind in OPEN {
        assert!(ExtHooks.opens(kind), "{kind}");
    }
    for kind in [
        "retrieve_password",
        "wp_new_user_notification",
        "send_confirmation_on_profile_email",
        "update_option_new_admin_email",
        "wp_privacy_send_personal_data_export_email",
        "user_request",
        "",
    ] {
        assert!(!ExtHooks.opens(kind), "{kind}");
    }
}
