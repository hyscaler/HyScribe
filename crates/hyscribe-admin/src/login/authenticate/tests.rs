// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;
use crate::tests::Oracle;

const PASSWORD: &[u8] = b"reference-only-password";

fn names(filters: &Authenticate) -> Vec<(&'static str, i32)> {
    filters.0.iter().map(|f| (f.name, f.priority)).collect()
}

/// The codes of a failure, or the user who logged in.
fn outcome(result: Result<Account, Vec<Notice>>) -> Result<(u64, Vec<u8>), Vec<&'static str>> {
    result
        .map(|user| (user.id, user.login))
        .map_err(|errors| errors.iter().map(|e| e.code).collect())
}

/// `wp_signon()`'s chain: core's callbacks at their priorities, and a
/// site's added after those of its priority or lower.
#[test]
fn the_chain_runs_by_priority_then_as_added() {
    let oracle = Oracle::default();
    let mut filters = core(&oracle, &Session::None, false);
    let core_names = [
        ("wp_authenticate_username_password", 20),
        ("wp_authenticate_email_password", 20),
        ("wp_authenticate_cookie", 30),
        ("wp_authenticate_spam_check", 99),
    ];
    assert_eq!(names(&filters), core_names);
    for (name, priority) in [("late", 20), ("first", 10), ("between", 25), ("last", 99)] {
        filters.add(name, priority, Box::new(|user, _, _| user));
    }
    assert_eq!(
        names(&filters),
        [
            ("first", 10),
            core_names[0],
            core_names[1],
            ("late", 20),
            ("between", 25),
            core_names[2],
            core_names[3],
            ("last", 99),
        ]
    );
}

/// A callback that decides first is not overridden by core's.
#[test]
fn an_earlier_callback_s_user_stands() {
    let oracle = Oracle::default();
    let session = Session::Expired;
    let mut filters = core(&oracle, &session, false);
    let user = |_, _: &[u8], _: &[u8]| {
        Authenticated::User(Account {
            id: 9,
            login: b"nine".to_vec(),
        })
    };
    filters.add("two_factor", 10, Box::new(user));
    for (name, password) in [("admin", &b"wrong"[..]), ("", b"")] {
        let result = wp_authenticate(&oracle, &filters, name.as_bytes(), password);
        assert_eq!(outcome(result), Ok((9, b"nine".to_vec())), "{name}");
    }
    assert!(oracle.fired.borrow().is_empty());
}

/// A replaced callback runs in its place; a name not in the chain replaces
/// nothing, and no callback deciding fails the login.
#[test]
fn a_callback_is_replaced_in_place() {
    let oracle = Oracle::default();
    let mut filters = core(&oracle, &Session::None, false);
    let pass = || -> Callback { Box::new(|user, _, _| user) };
    assert!(!filters.replace("limit_login_attempts", pass()));
    assert!(filters.replace("wp_authenticate_username_password", pass()));
    assert_eq!(names(&filters)[0].0, "wp_authenticate_username_password");
    // Only the email callback is left to log in.
    let by_name = wp_authenticate(&oracle, &filters, b"admin", PASSWORD);
    assert_eq!(outcome(by_name), Err(vec!["authentication_failed"]));
    let email = b"admin@default-install.test";
    let by_email = wp_authenticate(&oracle, &filters, email, PASSWORD);
    assert_eq!(outcome(by_email), Ok((1, b"admin".to_vec())));
    let no_password = wp_authenticate(&oracle, &filters, email, b"");
    assert_eq!(outcome(no_password), Err(vec!["empty_password"]));
    // Its own blank fields' errors.
    let Err(errors) = wp_authenticate(&oracle, &filters, b"", b"") else {
        panic!("blank fields logged in");
    };
    let texts: Vec<&str> = errors.iter().map(|e| e.text.as_str()).collect();
    assert_eq!(
        texts,
        [
            "<strong>Error:</strong> The email field is empty.",
            "<strong>Error:</strong> The password field is empty."
        ]
    );
    assert_eq!(
        *oracle.fired.borrow(),
        ["wp_login_failed admin [\"authentication_failed\"]"]
    );
}

/// `wp_login_failed` fires with the sanitized name and the error, except
/// for a blank field.
#[test]
fn a_failure_fires_wp_login_failed() {
    let oracle = Oracle::default();
    let expired = Session::Expired;
    let cases: [(&Session, &[u8], &[u8]); 6] = [
        (&Session::None, b"admin", b"wrong"),
        (&Session::None, b" no<b>body ", b"x"),
        (&Session::None, b"nobody@x.test", b"x"),
        (&Session::None, b"admin", b" "),
        (&Session::None, b"", b"x"),
        (&expired, b"", b""),
    ];
    for (session, name, password) in cases {
        let filters = core(&oracle, session, false);
        assert!(wp_authenticate(&oracle, &filters, name, password).is_err());
    }
    assert_eq!(
        *oracle.fired.borrow(),
        [
            "wp_login_failed admin [\"incorrect_password\"]",
            "wp_login_failed nobody [\"invalid_username\"]",
            "wp_login_failed nobody@x.test [\"invalid_email\"]",
            "wp_login_failed  [\"expired_session\"]",
        ]
    );
}

/// `WP_Error::get_error_code()` and `get_error_message()` of the blank
/// fields' errors, as `wp_authenticate_username_password()` words them.
#[test]
fn a_notice_tells_its_code_and_message() {
    let oracle = Oracle::default();
    let filters = core(&oracle, &Session::None, false);
    let Err(errors) = wp_authenticate(&oracle, &filters, b"", b"") else {
        panic!("blank fields logged in");
    };
    let told: Vec<(&str, &str)> = errors.iter().map(Notice::error).collect();
    assert_eq!(
        told,
        [
            (
                "empty_username",
                "<strong>Error:</strong> The username field is empty."
            ),
            (
                "empty_password",
                "<strong>Error:</strong> The password field is empty."
            ),
        ]
    );
}

type Answerer = Box<dyn Fn(&Value) -> Value + Send + Sync>;

fn boxed(callback: impl Fn(&Value) -> Value + Send + Sync + 'static) -> Answerer {
    Box::new(callback)
}

/// Extensions' callbacks on `authenticate` at their priorities, answering
/// what each is given and keeping what it saw.
struct Hooked {
    callbacks: Vec<(i32, Answerer)>,
    seen: std::sync::Mutex<Seen>,
}

impl hyscribe_model::hooks::Dispatch for Hooked {
    fn attached(&self, hook: &str) -> bool {
        hook == "authenticate"
    }

    fn filter(&self, _: &str, value: Value, _: &[Value]) -> Value {
        value
    }

    fn action(&self, _: &str, _: &[Value]) {}

    fn filtering(
        &self,
        _: &str,
        mut value: Value,
        args: &[Value],
        core: &mut dyn FnMut(Option<i32>, Value) -> Value,
    ) -> Value {
        for (priority, callback) in &self.callbacks {
            value = core(Some(*priority), value);
            self.seen
                .lock()
                .unwrap()
                .push((*priority, value.clone(), args.to_vec()));
            value = callback(&value);
        }
        core(None, value)
    }
}

/// The user who signed in, or the codes of the errors.
type Outcome = Result<(u64, Vec<u8>), Vec<&'static str>>;

/// What a callback was handed: its priority, `$user` and the arguments.
type Seen = Vec<(i32, Value, Vec<Value>)>;

/// `wp_authenticate()` with `callbacks` among core's: the outcome, the
/// hooks fired and what the callbacks were handed.
fn hooked(
    callbacks: Vec<(i32, Answerer)>,
    (name, password): (&[u8], &[u8]),
) -> (Outcome, Vec<String>, Seen) {
    let oracle = Oracle::default();
    let filters = core(&oracle, &Session::None, false);
    let dispatch = std::sync::Arc::new(Hooked {
        callbacks,
        seen: std::sync::Mutex::new(Vec::new()),
    });
    let shared: std::sync::Arc<dyn hyscribe_model::hooks::Dispatch> = dispatch.clone();
    let result = hyscribe_model::hooks::scoped(&shared, || {
        wp_authenticate(&oracle, &filters, name, password)
    });
    let seen = dispatch.seen.lock().unwrap().clone();
    (outcome(result), oracle.fired.borrow().clone(), seen)
}

fn refuses(message: &'static str) -> Answerer {
    boxed(move |_| wp_error(&[("ext", message)]))
}

/// An extension's refusal ends a sign in core accepted, counts for no one,
/// and fires nothing: no failure for the address and no trust.
#[test]
fn an_extension_s_refusal_ends_an_accepted_sign_in() {
    let (outcome, fired, _) = hooked(vec![(30, refuses("No."))], (b"admin", PASSWORD));
    assert_eq!(outcome, Err(vec!["extension_check"]));
    assert!(fired.is_empty(), "{fired:?}");
}

/// The refusal is what shows whatever core decided, so a right password
/// looks like a wrong one and an unknown user; core's failure counts as
/// before.
#[test]
fn a_refusal_shows_the_same_whatever_core_decided() {
    for priority in [10, 30, 100] {
        let (outcome, fired, _) = hooked(vec![(priority, refuses("No."))], (b"admin", b"wrong"));
        assert_eq!(outcome, Err(vec!["extension_check"]), "{priority}");
        assert_eq!(fired, ["wp_login_failed admin [\"incorrect_password\"]"]);
    }
    let (outcome, fired, _) = hooked(vec![(30, refuses("No."))], (b"nobody", b"wrong"));
    assert_eq!(outcome, Err(vec!["extension_check"]));
    assert_eq!(fired, ["wp_login_failed nobody [\"invalid_username\"]"]);
    let (right, fired, _) = hooked(vec![(30, refuses("No."))], (b"admin", PASSWORD));
    assert_eq!(right, Err(vec!["extension_check"]));
    assert!(fired.is_empty());
}

/// A refusal at `wp_authenticate_user` ends a sign in before the password is
/// checked: the same for a right and a wrong one, counted for no one, the
/// hook handed no password. Any other answer changes nothing.
#[test]
fn a_user_is_held_before_its_password_is_checked() {
    let run = |answers: &[(&str, Value)], (name, password): (&[u8], &[u8])| {
        let oracle = Oracle::default();
        let filters = core(&oracle, &Session::None, false);
        let ask = || outcome(wp_authenticate(&oracle, &filters, name, password));
        let (outcome, hooks) = hyscribe_testkit::hooks::recorded(answers, ask);
        (outcome, oracle.fired.borrow().clone(), hooks)
    };
    let name = Value::String(b"admin".to_vec());
    let user = wp_user(1, Some(b"admin"));
    let refuses = [("wp_authenticate_user", wp_error(&[("ext", "Held.")]))];
    let held = Value::String(Vec::new());
    for password in [PASSWORD, b"wrong"] {
        let (outcome, counted, hooks) = run(&refuses, (b"admin", password));
        assert_eq!(outcome, Err(vec!["extension_check"]));
        assert!(counted.is_empty(), "{counted:?}");
        let asked = hooks
            .iter()
            .find(|(hook, ..)| hook == "wp_authenticate_user");
        assert_eq!(asked.unwrap().1, user);
        assert_eq!(asked.unwrap().2, std::slice::from_ref(&held));
        let (hook, _, told) = hooks.last().unwrap();
        assert_eq!(hook, "wp_login_failed");
        let shown = wp_error(&[("extension_check", "Held.")]);
        assert_eq!(told, &[name.clone(), shown]);
    }
    for answer in [Value::Null, Value::Bool(false), wp_user(2, Some(b"other"))] {
        let answers = [("wp_authenticate_user", answer)];
        let (outcome, ..) = run(&answers, (b"admin", PASSWORD));
        assert_eq!(outcome, Ok((1, b"admin".to_vec())));
        let (outcome, ..) = run(&answers, (b"admin", b"wrong"));
        assert_eq!(outcome, Err(vec!["incorrect_password"]));
    }
    // A blank field is no failure, and no user is looked up for it.
    let (_, _, hooks) = run(&refuses, (b"admin", b""));
    assert!(hooks.is_empty(), "{hooks:?}");
}

/// `wp_login_failed` is told an extension's refusal of a user core let in,
/// which counts for no one.
#[test]
fn a_refused_sign_in_fires_wp_login_failed_for_extensions() {
    let answers = [("authenticate", wp_error(&[("ext", "No.")]))];
    let oracle = Oracle::default();
    let filters = core(&oracle, &Session::None, false);
    let (_, hooks) = hyscribe_testkit::hooks::recorded(&answers, || {
        outcome(wp_authenticate(&oracle, &filters, b"admin", PASSWORD))
    });
    let failed = hooks.iter().filter(|(hook, ..)| hook == "wp_login_failed");
    let shown = wp_error(&[("extension_check", "No.")]);
    let told: Vec<_> = failed.map(|(_, _, args)| args[1].clone()).collect();
    assert_eq!(told, [shown]);
    assert!(oracle.fired.borrow().is_empty());
}

/// A user, a user ID or anything but an error never signs anyone in or
/// replaces core's outcome.
#[test]
fn an_extension_cannot_sign_anyone_in() {
    let answers: [Value; 6] = [
        wp_user(1, Some(b"admin")),
        Value::Int(1),
        Value::Bool(true),
        Value::String(b"admin".to_vec()),
        Value::Array(Vec::new()),
        Value::Null,
    ];
    for answer in answers {
        for priority in [10, 30, 100] {
            let given = answer.clone();
            let callbacks: Vec<(i32, Answerer)> = vec![(priority, boxed(move |_| given.clone()))];
            let (outcome, fired, _) = hooked(callbacks, (b"admin", b"wrong"));
            assert_eq!(outcome, Err(vec!["incorrect_password"]), "{answer:?}");
            assert_eq!(fired.len(), 1);
            let callbacks: Vec<(i32, Answerer)> = {
                let given = answer.clone();
                vec![(priority, boxed(move |_| given.clone()))]
            };
            let (outcome, _, _) = hooked(callbacks, (b"admin", PASSWORD));
            assert_eq!(outcome, Ok((1, b"admin".to_vec())), "{answer:?}");
        }
    }
}

/// What a callback is handed: the username and an empty password, never
/// the password, and the decision core has reached at its priority.
#[test]
fn an_extension_is_handed_no_password_and_core_s_decision() {
    let keep = |_: &Value| Value::Null;
    let (_, _, seen) = hooked(
        vec![(10, boxed(keep)), (30, boxed(keep))],
        (b"admin", PASSWORD),
    );
    let name = Value::String(b"admin".to_vec());
    let empty = Value::String(Vec::new());
    assert_eq!(seen.len(), 2);
    assert_eq!(seen[0].1, Value::Null);
    assert_eq!(seen[1].1, wp_user(1, Some(b"admin")));
    for (_, _, args) in &seen {
        assert_eq!(args, &[name.clone(), empty.clone()]);
    }
    let (_, _, seen) = hooked(vec![(30, boxed(keep))], (b"admin", b"wrong"));
    assert_eq!(refusal_text(&seen[0].1), ["incorrect_password"]);
    assert!(!format!("{seen:?}").contains("reference-only-password"));
}

/// The error codes in an answer, as an extension sees them.
fn refusal_text(value: &Value) -> Vec<String> {
    let Value::Array(entries) = value else {
        return Vec::new();
    };
    let Some((_, Value::Array(codes))) = entries.first() else {
        return Vec::new();
    };
    codes
        .iter()
        .map(|(key, _)| match key {
            hyscribe_phpser::Key::String(code) => String::from_utf8_lossy(code).into_owned(),
            hyscribe_phpser::Key::Int(_) => String::new(),
        })
        .collect()
}

/// A blank field is core's refusal alone: no extension is asked.
#[test]
fn no_extension_is_asked_for_a_blank_field() {
    for (name, password) in [(&b""[..], &b"x"[..]), (b"admin", b""), (b"", b"")] {
        let (outcome, _, seen) = hooked(vec![(30, refuses("No."))], (name, password));
        assert!(seen.is_empty());
        let codes = outcome.unwrap_err();
        assert!(codes.iter().all(|c| c.starts_with("empty_")), "{codes:?}");
    }
}

/// An extension's message passes `wp_kses_data()` and is cut to a few.
#[test]
fn an_extension_s_messages_are_filtered_and_bounded() {
    let dirty = refuses("<script>alert(1)</script><b onclick=\"x\">Bad</b> check");
    let oracle = Oracle::default();
    let filters = core(&oracle, &Session::None, false);
    let dispatch = std::sync::Arc::new(Hooked {
        callbacks: vec![(30, dirty)],
        seen: std::sync::Mutex::new(Vec::new()),
    });
    let shared: std::sync::Arc<dyn hyscribe_model::hooks::Dispatch> = dispatch;
    let result = hyscribe_model::hooks::scoped(&shared, || {
        wp_authenticate(&oracle, &filters, b"admin", PASSWORD)
    });
    let Err(errors) = result else {
        panic!("signed in");
    };
    assert_eq!(errors.len(), 1);
    assert!(!errors[0].text.contains("<script"), "{}", errors[0].text);
    assert!(!errors[0].text.contains("onclick"), "{}", errors[0].text);
    assert!(errors[0].text.contains("Bad"));
    let many: Vec<(&str, &str)> = (0..20).map(|_| ("c", "m")).collect();
    let flood = boxed(move |_| wp_error(&many));
    let dispatch: std::sync::Arc<dyn hyscribe_model::hooks::Dispatch> =
        std::sync::Arc::new(Hooked {
            callbacks: vec![(30, flood)],
            seen: std::sync::Mutex::new(Vec::new()),
        });
    let Err(errors) = hyscribe_model::hooks::scoped(&dispatch, || {
        wp_authenticate(&oracle, &filters, b"admin", PASSWORD)
    }) else {
        panic!("signed in");
    };
    assert_eq!(errors.len(), hyscribe_model::form_errors::MOST_MESSAGES);
}

/// An extension may refuse where no core callback decided.
#[test]
fn an_extension_refuses_where_core_decided_nothing() {
    let oracle = Oracle::default();
    let mut filters = core(&oracle, &Session::None, false);
    let pass = || -> Callback { Box::new(|user, _, _| user) };
    filters.replace("wp_authenticate_username_password", pass());
    let dispatch: std::sync::Arc<dyn hyscribe_model::hooks::Dispatch> =
        std::sync::Arc::new(Hooked {
            callbacks: vec![(30, refuses("No."))],
            seen: std::sync::Mutex::new(Vec::new()),
        });
    let result = hyscribe_model::hooks::scoped(&dispatch, || {
        wp_authenticate(&oracle, &filters, b"admin", PASSWORD)
    });
    assert_eq!(outcome(result), Err(vec!["extension_check"]));
    assert_eq!(
        *oracle.fired.borrow(),
        ["wp_login_failed admin [\"extension_check\"]"]
    );
}
