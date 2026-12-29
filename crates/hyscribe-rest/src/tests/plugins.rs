// SPDX-License-Identifier: AGPL-3.0-or-later

//! The extensions' REST routes (ADR 0022): `extension.tsv`, the answers of
//! the plugin the test extension stands in for, replayed over a stand-in of
//! the test extension's routes written here, for a visitor and each role
//! (its queries, `get_post()` and `wp_mail()` answer from the site, which
//! `hyscribe-http` replays); then what the oracle cannot show: two
//! extensions on one route, answers of every shape, the headers an
//! extension may not set, and what is not ported.

use super::*;

/// The test extension's callbacks, by number, as its routes name them.
const ECHO: u32 = 20;
const OPEN: u32 = 21;
const EDITOR: u32 = 45;
const CLOSED: u32 = 46;
const DENIED: u32 = 47;
const FAIL: u32 = 48;
const UPPER: u32 = 49;
const VALID: u32 = 50;
const MADE: u32 = 51;
const QUERIED: u32 = 52;
const GOT_POST: u32 = 53;
const MAILED: u32 = 54;
const FORM: u32 = 77;
const CONTEXT: u32 = 92;
const USER_META: u32 = 93;
const BASICS: u32 = 97;
const TRAP: u32 = 1;
const NOTHING: u32 = 98;
const GONE: u32 = 99;
/// A callback that does not run to its end.
const UNRUN: u32 = 96;
const BATCH_ECHO: u32 = 120;
const BATCH_COUNT: u32 = 121;

/// An endpoint of `namespace`'s route `route`.
fn route(
    (namespace, route): (&str, &str),
    methods: &[&str],
    (permission, callback): (u32, u32),
    args: &str,
) -> PluginRoute {
    PluginRoute {
        place: (0, 0),
        namespace: namespace.into(),
        route: route.into(),
        methods: methods.iter().map(|method| (*method).to_string()).collect(),
        permission,
        callback,
        args: hyscribe_phpser::json_decode(args.as_bytes()).unwrap(),
        headers: Vec::new(),
        nonce: None,
        allow_batch: false,
        schema: None,
    }
}

/// The routes the test extension registers, in its order.
fn registered() -> Vec<PluginRoute> {
    let ext = |path: &str| ("ext/v1", format!("/ext/v1{path}"));
    let at = |path: &str| ext(path);
    let id = r#"{"id":{"type":"integer"}}"#;
    let items = r#"{"count":{"type":"integer","minimum":1,"maximum":10,"default":3},"kind":{"type":"string","enum":["a","b"]},"flag":{"type":"boolean"}}"#;
    let need = format!(
        r#"{{"name":{{"type":"string","required":true}},"title":{{"type":"string","sanitize_callback":{UPPER}}},"code":{{"validate_callback":{VALID}}}}}"#
    );
    let each = [
        (
            at("/items"),
            &["GET", "POST"][..],
            (OPEN, ECHO),
            items.to_string(),
        ),
        (at("/items/(?P<id>\\d+)"), &["GET"], (OPEN, ECHO), id.into()),
        (
            at("/items/(?P<id>\\d+)"),
            &["DELETE"],
            (EDITOR, ECHO),
            id.into(),
        ),
        (at("/need"), &["POST"], (OPEN, ECHO), need),
        (at("/closed"), &["GET"], (CLOSED, ECHO), "{}".into()),
        (at("/denied"), &["GET"], (DENIED, ECHO), "{}".into()),
        (at("/fail"), &["GET"], (OPEN, FAIL), "{}".into()),
        (
            at("/made"),
            &["POST"],
            (OPEN, MADE),
            r#"{"value":{"type":"string"}}"#.into(),
        ),
        (at("/trap"), &["GET", "POST"], (OPEN, TRAP), "{}".into()),
        (
            at("/query/(?P<case>[a-z-]+)"),
            &["GET"],
            (OPEN, QUERIED),
            "{}".into(),
        ),
        (
            at("/post/(?P<id>\\d+)"),
            &["GET"],
            (OPEN, GOT_POST),
            "{}".into(),
        ),
        (at("/mail"), &["POST"], (OPEN, MAILED), "{}".into()),
        (at("/form"), &["POST"], (OPEN, FORM), "{}".into()),
        (at("/context"), &["GET"], (OPEN, CONTEXT), "{}".into()),
        (
            at("/basics/(?P<part>[a-z]+)"),
            &["GET", "POST"],
            (OPEN, BASICS),
            "{}".into(),
        ),
        (
            at("/user-meta/(?P<id>\\d+)"),
            &["GET"],
            (OPEN, USER_META),
            "{}".into(),
        ),
        (at("/nothing"), &["GET"], (OPEN, NOTHING), "{}".into()),
        (at("/gone"), &["GET"], (OPEN, GONE), "{}".into()),
    ];
    let routes = each
        .into_iter()
        .map(|((namespace, path), methods, callbacks, args)| {
            route((namespace, &path), methods, callbacks, &args)
        });
    routes.collect()
}

fn error(code: &str, message: &str, status: i64) -> Value {
    let data = object([("status", Value::Int(status))]);
    object([
        ("code", text(code)),
        ("message", text(message)),
        ("data", data),
    ])
}

/// A stand-in of an extension: its routes and what each callback answers,
/// over the request and as the user.
struct Guest(Vec<PluginRoute>, fn(u32, &[Value], u64) -> Option<Value>);

impl Plugins for Guest {
    fn routes(&self) -> Vec<PluginRoute> {
        self.0.clone()
    }
    fn call(
        &self,
        _: &PluginRoute,
        callback: u32,
        args: &[Value],
        user: u64,
        endpoint_nonce: Option<bool>,
    ) -> Result<Option<Value>, Unrun> {
        CALLBACKS.with_borrow_mut(|calls| calls.push((callback, endpoint_nonce)));
        if callback == UNRUN {
            return Err(Unrun);
        }
        Ok((self.1)(callback, args, user))
    }
    fn cors(&self, _: &str, core: &[&str]) -> Vec<String> {
        core.iter().map(|name| (*name).to_string()).collect()
    }
}

thread_local! {
    static CALLBACKS: std::cell::RefCell<Vec<(u32, Option<bool>)>> = const { std::cell::RefCell::new(Vec::new()) };
    /// The option `ext` as the batch's count route keeps it.
    static COUNT: std::cell::Cell<i64> = const { std::cell::Cell::new(0) };
    /// The `params` the last echo of a batch's request saw.
    static SEEN: std::cell::RefCell<Option<Value>> = const { std::cell::RefCell::new(None) };
}

/// An endpoint of `ext-batch/v1` allowing batching or not.
fn batch_route(path: &str, methods: &[&str], callbacks: (u32, u32), allow: bool) -> PluginRoute {
    let count = r#"{"name":{"type":"string"},"count":{"type":"integer","minimum":1,"maximum":10,"default":3}}"#;
    let args = if path == "/items" { count } else { "{}" };
    let mut route = route(
        ("ext-batch/v1", &format!("/ext-batch/v1{path}")),
        methods,
        callbacks,
        args,
    );
    route.allow_batch = allow;
    route
}

/// The routes of the test extension's namespace `ext-batch/v1`.
fn batch_registered() -> Vec<PluginRoute> {
    vec![
        batch_route("/items", &["POST"], (OPEN, BATCH_ECHO), true),
        batch_route(
            "/items/(?P<id>\\d+)",
            &["DELETE"],
            (EDITOR, BATCH_ECHO),
            true,
        ),
        batch_route("/closed", &["GET", "POST"], (CLOSED, BATCH_ECHO), true),
        batch_route("/count", &["POST"], (EDITOR, BATCH_COUNT), true),
        batch_route("/plain", &["POST"], (OPEN, BATCH_ECHO), false),
    ]
}

fn batch_guest() -> &'static Guest {
    static GUEST: std::sync::OnceLock<Guest> = std::sync::OnceLock::new();
    GUEST.get_or_init(|| Guest(batch_registered(), test_extension))
}

/// What the test extension's callbacks answer.
fn test_extension(callback: u32, args: &[Value], user: u64) -> Option<Value> {
    let first = args.first().cloned().unwrap_or_default();
    Some(match callback {
        ECHO => object([("got", first)]),
        OPEN => Value::Bool(true),
        // The fixture's subscriber is the one role without `edit_posts`.
        EDITOR => Value::Bool(user != 0 && user != 704),
        NOTHING => Value::Null,
        GONE => object([
            ("status", Value::Int(204)),
            ("data", object([("kept", text("data"))])),
        ]),
        CLOSED => Value::Bool(false),
        DENIED => error("ext_denied", "Not for you.", 403),
        FAIL => error("ext_failed", "It failed.", 409),
        UPPER => text(first.to_php_string().to_ascii_uppercase()),
        VALID => match first.to_php_string().as_slice() {
            b"ok" => Value::Bool(true),
            b"no" => Value::Bool(false),
            _ => error("ext_code", "The code is not ok.", 400),
        },
        BATCH_ECHO => {
            SEEN.with(|seen| *seen.borrow_mut() = first.get_path(&["params"]).cloned());
            let name = first.get_path(&["params", "name"]);
            let nonce = first.get_path(&["headers", "nonce"]);
            let kind = first.get_path(&["content_type"]);
            let text_of = |value: Option<&Value>| match value {
                Some(Value::String(text)) => text.clone(),
                _ => Vec::new(),
            };
            object([
                ("name", text(text_of(name))),
                ("nonce", text(text_of(nonce))),
                ("content_type", text(text_of(kind))),
            ])
        }
        BATCH_COUNT => {
            let count = COUNT.get() + 1;
            COUNT.set(count);
            object([("count", Value::Int(count))])
        }
        MADE => {
            let saved = first.get_path(&["params", "value"]).cloned();
            let headers = object([
                ("Location", text("http://example.test/made")),
                ("X-WP-Total", text("2")),
            ]);
            let data = object([("saved", saved.unwrap_or_default())]);
            object([
                ("status", Value::Int(201)),
                ("headers", headers),
                ("data", data),
            ])
        }
        _ => return None,
    })
}

fn guest() -> &'static Guest {
    static GUEST: std::sync::OnceLock<Guest> = std::sync::OnceLock::new();
    GUEST.get_or_init(|| Guest(registered(), test_extension))
}

/// The default install with `plugins` active.
fn with(plugins: &'static dyn Plugins, pretty: bool) -> Oracle {
    Oracle {
        plugins: Some(plugins),
        ..Oracle::over(content::default_install(), pretty)
    }
}

/// Every answer of `extension.tsv` is PHP's, the fatal error's page aside,
/// which `hyscribe-http` adds to the status and headers given here; the
/// forms, whose multipart bodies and superglobals `hyscribe-http` reads,
/// are replayed there.
#[test]
fn the_test_extension_s_routes_answer_as_php() {
    let cases = rest_cases(include_str!("../../tests/golden/extension.tsv"));
    assert_eq!(cases.len(), 6 * 94 + 29);
    let mut fatal = 0;
    let site_s = [
        "/ext/v1/query/",
        "/ext/v1/post/",
        "/ext/v1/mail",
        "/ext/v1/form",
        "/ext/v1/context",
        "/ext/v1/basics/",
        "/wp-admin/admin-ajax.php",
        "/ext/v1/user-meta/",
    ];
    for case in &cases {
        if case.flag("multipart") || site_s.iter().any(|route| case.target.contains(route)) {
            continue;
        }
        let served = serve_with(&with(guest(), case.flag("pretty")), case);
        let what = format!(
            "{} {} {} {}",
            case.who, case.method, case.target, case.flags
        );
        assert_eq!(served.status, case.status, "{what}");
        let mut php = case.headers.clone();
        php.sort();
        let mut ours = rest_headers(&served.headers);
        if served.status == 500 {
            // The error page's own type, which is the embedder's.
            let page = |header: &String| !header.starts_with("content-type");
            php.retain(page);
            ours.retain(page);
            assert!(served.body.is_empty(), "{what}");
            fatal += 1;
        } else {
            let (ours, php) = (
                String::from_utf8_lossy(&served.body),
                String::from_utf8_lossy(&case.body),
            );
            // A namespace index lists the routes served only.
            let listed = super::listed_like(&case.body, &served.body);
            assert!(ours == php || listed, "{what}");
        }
        assert_eq!(ours, php, "{what}");
    }
    assert_eq!(fatal, 6 * 2);
}

/// `who`'s `method` of `target` with the JSON `body`, over `site`.
fn asked(site: &Oracle, (who, method): (&str, &str), target: &str, body: &str) -> Served {
    let case = RestCase {
        who: who.into(),
        method: method.into(),
        target: target.into(),
        flags: if body.is_empty() {
            String::new()
        } else {
            "json".into()
        },
        status: 0,
        headers: Vec::new(),
        body: Vec::new(),
        sent: body.as_bytes().to_vec(),
    };
    serve_with(site, &case)
}

fn body(served: &Served) -> String {
    String::from_utf8_lossy(&served.body).into_owned()
}

fn allow(served: &Served) -> Option<&str> {
    let found = served.headers.iter().find(|(name, _)| name == "Allow");
    found.map(|(_, value)| value.as_str())
}

/// Two extensions on one route: the later one's endpoints are added to
/// the earlier's, as `register_rest_route()` without `$override` adds
/// them, so the earlier answers a method both serve; the route's
/// namespace is the later one's, and each namespace's index lists it.
#[test]
fn a_route_registered_twice_keeps_both_endpoints() {
    static BOTH: std::sync::OnceLock<Guest> = std::sync::OnceLock::new();
    let both = BOTH.get_or_init(|| {
        let first = route(("one/v1", "/one/v1/x"), &["GET"], (OPEN, ECHO), "{}");
        let second = route(("one", "/one/v1/x"), &["GET", "POST"], (OPEN, FAIL), "{}");
        Guest(vec![first, second], test_extension)
    });
    let site = with(both, false);
    let got = asked(&site, ("visitor", "GET"), "/?rest_route=/one/v1/x", "");
    assert!(body(&got).starts_with("{\"got\":"), "{}", body(&got));
    assert_eq!(allow(&got), Some("GET, POST"));
    let posted = asked(&site, ("visitor", "POST"), "/?rest_route=/one/v1/x", "");
    assert_eq!(posted.status, 409);
    let described = asked(&site, ("visitor", "OPTIONS"), "/?rest_route=/one/v1/x", "");
    assert!(
        body(&described)
            .starts_with("{\"namespace\":\"one\",\"methods\":[\"GET\",\"GET\",\"POST\"]")
    );
    for namespace in ["one", "one/v1"] {
        let index = asked(
            &site,
            ("visitor", "GET"),
            &format!("/?rest_route=/{namespace}"),
            "",
        );
        assert!(
            body(&index).contains("\\/one\\/v1\\/x\":"),
            "{}",
            body(&index)
        );
    }
    // The path starts both namespaces: the route is tried once.
    let index = asked(&site, ("visitor", "GET"), "/?rest_route=/one/v1/nope", "");
    assert_eq!(index.status, 404);
}

/// An extension's route never takes a path from core's: a namespace that
/// starts a core path is tried after core's routes, and only for its own.
#[test]
fn core_routes_come_first() {
    static WP: std::sync::OnceLock<Guest> = std::sync::OnceLock::new();
    let wp = WP.get_or_init(|| {
        let any = route(("wp", "/wp/(?P<rest>.*)"), &["GET"], (OPEN, ECHO), "{}");
        let dotted = route(
            ("e.t/v1", "/e.t/v1/x"),
            &["GET", "POST"],
            (OPEN, ECHO),
            "{}",
        );
        Guest(vec![any, dotted], test_extension)
    });
    let site = with(wp, false);
    let types = asked(
        &site,
        ("visitor", "GET"),
        "/?rest_route=/wp/v2/types/post",
        "",
    );
    assert!(body(&types).contains("\"slug\":\"post\""));
    let other = asked(&site, ("visitor", "GET"), "/?rest_route=/wp/v2/nope", "");
    assert!(
        body(&other).contains("\\/wp\\/v2\\/nope"),
        "{}",
        body(&other)
    );
    // A path no namespace starts tries every route, as a regex.
    let regex = asked(&site, ("visitor", "GET"), "/?rest_route=/eXt/v1/x", "");
    assert!(body(&regex).contains("\\/eXt\\/v1\\/x"), "{}", body(&regex));
    // HEAD is served by GET.
    let head = asked(&site, ("visitor", "HEAD"), "/?rest_route=/e.t/v1/x", "");
    assert_eq!((head.status, head.body.len()), (200, 0));
    // A core namespace starts the path, and no namespace of an extension.
    let none = asked(
        &site,
        ("visitor", "GET"),
        "/?rest_route=/oembed/1.0/nope",
        "",
    );
    assert_eq!(none.status, 404);
    // A batch of a route that does not allow batching says so, in its slot.
    let batch = r#"{"requests":[{"path":"/e.t/v1/x"}]}"#;
    let refused = asked(
        &site,
        ("administrator", "POST"),
        "/?rest_route=/batch/v1",
        batch,
    );
    assert_eq!(refused.status, 207);
    assert!(
        body(&refused).contains("rest_batch_not_allowed"),
        "{}",
        body(&refused)
    );
}

/// What one callback answers, every other the test extension's.
fn answering(answer: fn(u32, &[Value], u64) -> Option<Value>, args: &str) -> Oracle {
    let route = route(("x/v1", "/x/v1/y"), &["GET", "POST"], (OPEN, ECHO), args);
    with(Box::leak(Box::new(Guest(vec![route], answer))), false)
}

fn get(site: &Oracle, target: &str) -> Served {
    asked(site, ("visitor", "GET"), target, "")
}

/// A response's status and headers: those an extension may set, under
/// `header()`'s names, values that are strings or integers; a status HTTP
/// cannot send, or headers not an object, is a fatal error.
#[test]
fn an_answer_s_status_and_headers_are_checked() {
    let site = answering(
        |callback, _, _| {
            let headers = object([
                ("x-own header", text("a")),
                ("set-cookie", text("x=1")),
                ("content-type", text("text/html")),
                ("x-accel-redirect", text("/etc/passwd")),
                ("x-wp-nonce", text("n")),
                ("access-control-allow-origin", text("*")),
                ("strict-transport-security", text("max-age=1")),
                ("cache-control", Value::Int(7)),
                ("etag", Value::Bool(true)),
            ]);
            match callback {
                OPEN => Some(Value::Bool(true)),
                _ => Some(object([("headers", headers), ("data", Value::Int(1))])),
            }
        },
        "{}",
    );
    let served = get(&site, "/?rest_route=/x/v1/y");
    assert_eq!((served.status, body(&served)), (200, "1".to_string()));
    let names: Vec<&str> = served
        .headers
        .iter()
        .map(|(name, _)| name.as_str())
        .collect();
    assert!(
        names.contains(&"X-Own-Header") && names.contains(&"Cache-Control"),
        "{names:?}"
    );
    for refused in [
        "Set-Cookie",
        "X-Accel-Redirect",
        "X-Wp-Nonce",
        "Etag",
        "Strict-Transport-Security",
    ] {
        assert!(!names.contains(&refused), "{refused}");
    }
    let kind = served
        .headers
        .iter()
        .find(|(name, _)| name == "Content-Type");
    assert_eq!(kind.unwrap().1, "application/json; charset=UTF-8");
    let origin = served
        .headers
        .iter()
        .find(|(name, _)| name == "Access-Control-Allow-Origin");
    assert_eq!(origin, None);
    for answer in [
        object([("status", Value::Int(99)), ("data", Value::Null)]),
        object([("status", text("200")), ("data", Value::Null)]),
        object([("headers", text("x")), ("data", Value::Null)]),
    ] {
        static ANSWER: std::sync::Mutex<Value> = std::sync::Mutex::new(Value::Null);
        *ANSWER.lock().unwrap() = answer;
        let site = answering(
            |callback, _, _| match callback {
                OPEN => Some(Value::Bool(true)),
                _ => Some(ANSWER.lock().unwrap().clone()),
            },
            "{}",
        );
        let served = get(&site, "/?rest_route=/x/v1/y");
        assert_eq!((served.status, served.body.len()), (500, 0));
    }
}

/// Answers that are not a response or an error are data, sent 200; an
/// error without data is sent 500; a permission callback answering anything
/// but `true` refuses.
#[test]
fn answers_of_every_shape() {
    static ANSWER: std::sync::Mutex<(Value, Value)> =
        std::sync::Mutex::new((Value::Null, Value::Null));
    let site = answering(
        |callback, _, _| {
            let (permission, answer) = ANSWER.lock().unwrap().clone();
            Some(if callback == OPEN { permission } else { answer })
        },
        "{}",
    );
    let shapes = [
        (Value::Bool(true), Value::Int(5), 200, "5"),
        (Value::Bool(true), text("s"), 200, "\"s\""),
        (
            Value::Bool(true),
            object([("data", Value::Int(1)), ("x", Value::Null)]),
            200,
            "{\"data\":1,\"x\":null}",
        ),
        (
            Value::Bool(true),
            object([("code", text("c")), ("message", text("m"))]),
            500,
            "{\"code\":\"c\",\"message\":\"m\",\"data\":null}",
        ),
        (
            Value::Bool(true),
            object([("code", text("")), ("message", text("m"))]),
            200,
            "{\"code\":\"\",\"message\":\"m\"}",
        ),
        (
            Value::Bool(true),
            object([("code", text("c")), ("message", Value::Int(1))]),
            200,
            "{\"code\":\"c\",\"message\":1}",
        ),
        (
            Value::Bool(true),
            object([
                ("code", text("c")),
                ("message", text("m")),
                ("x", Value::Null),
            ]),
            200,
            "{\"code\":\"c\",\"message\":\"m\",\"x\":null}",
        ),
        (Value::Int(1), Value::Null, 401, "rest_forbidden"),
        (error("no", "No.", 418), Value::Null, 418, "\"code\":\"no\""),
        (error("no", "No.", 999), Value::Null, 500, "\"code\":\"no\""),
    ];
    for (permission, answer, status, said) in shapes {
        *ANSWER.lock().unwrap() = (permission, answer);
        let served = get(&site, "/?rest_route=/x/v1/y");
        assert_eq!(served.status, status, "{said}");
        assert!(body(&served).contains(said), "{said} {}", body(&served));
    }
}

/// A callback that does not answer, at any step, is a fatal error.
#[test]
fn a_callback_that_does_not_answer_is_fatal() {
    static SILENT: std::sync::Mutex<u32> = std::sync::Mutex::new(0);
    let args =
        format!(r#"{{"a":{{"validate_callback":{VALID}}},"b":{{"sanitize_callback":{UPPER}}}}}"#);
    let site = answering(
        |callback, args, user| {
            if callback == *SILENT.lock().unwrap() {
                return None;
            }
            test_extension(callback, args, user)
        },
        &args,
    );
    for silent in [VALID, UPPER, OPEN, ECHO] {
        *SILENT.lock().unwrap() = silent;
        let served = get(&site, "/?rest_route=/x/v1/y&a=ok&b=x");
        assert_eq!(served.status, 500, "{silent}");
    }
    // The permission callback once more, for the `Allow` header.
    static CALLS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let site = answering(
        |callback, _, _| {
            let calls = CALLS.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            match callback {
                OPEN if calls > 1 => None,
                OPEN => Some(Value::Bool(true)),
                _ => Some(Value::Null),
            }
        },
        "{}",
    );
    assert_eq!(get(&site, "/?rest_route=/x/v1/y").status, 500);
}

/// The arguments' checks: an extension's errors join the schema's, a
/// `sanitize_callback` of `false` keeps a typed value as given, and what
/// the schema port or the crossing does not take is answered 501.
#[test]
fn arguments_are_checked_as_php_checks_them() {
    let args = format!(
        r#"{{"a":{{"validate_callback":{VALID}}},"b":{{"type":"integer","sanitize_callback":false}},"c":{{"sanitize_callback":{VALID}}},"d":{{"type":"string","pattern":"\\d"}},"e":{{"type":"integer"}}}}"#
    );
    let site = answering(test_extension, &args);
    let served = get(&site, "/?rest_route=/x/v1/y&a=no&b=x&c=bad&e=z");
    let said = body(&served);
    assert_eq!(served.status, 400, "{said}");
    assert!(
        said.contains("\"params\":{\"a\":\"Invalid parameter.\"}"),
        "{said}"
    );
    let served = get(&site, "/?rest_route=/x/v1/y&b=x&c=bad&e=z");
    let said = body(&served);
    assert!(said.contains("Invalid parameter(s): c, e"), "{said}");
    assert!(
        said.contains("\"details\":{\"c\":{\"code\":\"ext_code\""),
        "{said}"
    );
    let served = get(&site, "/?rest_route=/x/v1/y&b=x");
    assert!(body(&served).contains("\"b\":\"x\""), "{}", body(&served));
    for target in ["/?rest_route=/x/v1/y&d=y", "/?rest_route=/x/v1/y&b=%ff"] {
        assert_eq!(get(&site, target).status, 501, "{target}");
    }
    let options = asked(
        &site,
        ("visitor", "OPTIONS"),
        "/?rest_route=/x/v1/y&b=%ff",
        "",
    );
    assert_eq!(options.status, 501);
}

/// A JSON body PHP refuses, on a route and on an index; a multipart form,
/// which PHP alone reads; an index's namespace argument.
#[test]
fn bodies_and_indexes() {
    let site = with(guest(), false);
    let request = |route: &[u8], content_type: &'static [u8], body: &'static [u8]| {
        let request = Request {
            method: "POST",
            route,
            uri: b"/",
            get: &[],
            post: &[],
            cookie_user: 0,
            origin: None,
            nonce: None,
            own_nonce: None,
            remote_addr: b"",
            postpass: None,
            user_agent: None,
            method_override: Some(b"GET"),
            content_type: Some(content_type),
            body,
            host: None,
            now: 0,
            client: None,
        };
        serve(&site, &request)
    };
    // A body that is not UTF-8 cannot cross.
    assert_eq!(
        request(b"/ext/v1/items", b"text/plain", b"\xff").status,
        501
    );
    let refused = request(b"/ext/v1", b"application/json", b"{");
    assert!(
        body(&refused).contains("rest_invalid_json"),
        "{}",
        body(&refused)
    );
    let multipart = |route| request(route, b"multipart/form-data; boundary=x", b"--x--");
    assert_eq!(multipart(b"/ext/v1").status, 501);
    assert_eq!(multipart(b"/ext/v1/items").status, 501);
    assert_eq!(get(&site, "/?rest_route=/ext/v1&namespace[]=x").status, 501);
    let nope = get(&site, "/?rest_route=/ext/v1&namespace=nope");
    assert!(
        body(&nope).contains("rest_invalid_namespace"),
        "{}",
        body(&nope)
    );
    let odd = get(&site, "/?rest_route=/ext/v1&namespace=%ff");
    assert!(
        body(&odd).contains("rest_invalid_namespace"),
        "{}",
        body(&odd)
    );
}

/// `get_data_for_route()` links only a route without variables: none with
/// a named group, or a `{`.
#[test]
fn only_routes_without_variables_are_linked() {
    for (route, variable) in [
        ("/a/(?P<id>\\d+)", true),
        ("/a/(?P<id>", false),
        ("/a/(?P<>x)", false),
        ("/a/(?P<id\n>x)", false),
        ("/a/(?P<id>x\n)", false),
        ("/a/(?Px)", false),
        ("/a/b{2}", true),
        ("/a/b", false),
    ] {
        assert_eq!(
            super::super::plugins::variable(route),
            variable,
            "{route:?}"
        );
    }
}

/// A route registered again from another namespace is that namespace's
/// for matching, as `get_routes( $namespace )` filters by the namespace
/// last given: a path its first namespace starts no longer reaches it,
/// though that namespace's index still lists it.
#[test]
fn a_route_moved_to_another_namespace_is_matched_there() {
    static MOVED: std::sync::OnceLock<Guest> = std::sync::OnceLock::new();
    let moved = MOVED.get_or_init(|| {
        let first = route(("a/v1", "/a/v1/x"), &["GET"], (OPEN, ECHO), "{}");
        let second = route(("b", "/a/v1/x"), &["GET"], (OPEN, ECHO), "{}");
        Guest(vec![first, second], test_extension)
    });
    let site = with(moved, false);
    assert_eq!(get(&site, "/?rest_route=/a/v1/x").status, 404);
    let index = get(&site, "/?rest_route=/a/v1");
    assert!(
        body(&index).contains("\\/a\\/v1\\/x\":"),
        "{}",
        body(&index)
    );
}

/// A route whose regex the engine does not parse matches nothing, and a
/// sanitized value that cannot cross back is not ported.
#[test]
fn what_cannot_be_matched_or_crossed() {
    static ODD: std::sync::OnceLock<Guest> = std::sync::OnceLock::new();
    let odd = ODD.get_or_init(|| {
        let args = format!(r#"{{"a":{{"sanitize_callback":{UPPER}}}}}"#);
        let lookahead = route(("bad(", "/bad(/y"), &["GET"], (OPEN, ECHO), "{}");
        let sanitized = route(("x/v1", "/x/v1/y"), &["GET"], (OPEN, ECHO), &args);
        let answer: fn(u32, &[Value], u64) -> Option<Value> = |callback, args, user| match callback
        {
            UPPER => Some(Value::String(vec![0xff])),
            _ => test_extension(callback, args, user),
        };
        Guest(vec![lookahead, sanitized], answer)
    });
    let site = with(odd, false);
    assert_eq!(get(&site, "/?rest_route=/bad(/y").status, 404);
    assert_eq!(get(&site, "/?rest_route=/x/v1/y&a=b").status, 501);
}

/// `OPTIONS` gives the permission callbacks the route's URL parameters, as
/// `rest_handle_options_request()` sets them.
#[test]
fn options_give_the_url_parameters() {
    static ID: std::sync::OnceLock<Guest> = std::sync::OnceLock::new();
    let id = ID.get_or_init(|| {
        let item = route(("i/v1", "/i/v1/(?P<id>\\d+)"), &["GET"], (OPEN, ECHO), "{}");
        let answer: fn(u32, &[Value], u64) -> Option<Value> = |_, args, _| {
            let id = args
                .first()
                .and_then(|asked| asked.get_path(&["params", "id"]));
            Some(Value::Bool(id == Some(&text("5"))))
        };
        Guest(vec![item], answer)
    });
    let site = with(id, false);
    let described = asked(&site, ("visitor", "OPTIONS"), "/?rest_route=/i/v1/5", "");
    assert_eq!(allow(&described), Some("GET"));
}

/// The root index lists an extension's namespaces and routes after core's,
/// once each: a namespace or route core has is not listed twice.
#[test]
fn the_index_lists_the_extension_s_routes() {
    static GUEST: std::sync::OnceLock<Guest> = std::sync::OnceLock::new();
    let guest = GUEST.get_or_init(|| {
        let own = route(("one/v1", "/one/v1/x"), &["GET"], (OPEN, ECHO), "{}");
        let core = route(("wp/v2", "/wp/v2/mine"), &["GET"], (OPEN, ECHO), "{}");
        let again = route(("wp/v2", "/wp/v2/mine"), &["POST"], (OPEN, ECHO), "{}");
        Guest(vec![own, core, again], test_extension)
    });
    let site = with(guest, false);
    let index = asked(&site, ("visitor", "GET"), "/?rest_route=/", "");
    let data = hyscribe_phpser::json_decode(&index.body).unwrap();
    let names = |field: &str| -> Vec<String> {
        let list = data.get_str(field).and_then(Value::as_array).unwrap();
        let key = |(key, value): &(Key, Value)| match field {
            "routes" => String::from_utf8_lossy(&key.to_php_string()).into_owned(),
            _ => String::from_utf8_lossy(&value.to_php_string()).into_owned(),
        };
        list.iter().map(key).collect()
    };
    let namespaces = names("namespaces");
    assert_eq!(namespaces.len(), 6);
    assert_eq!(namespaces.last().map(String::as_str), Some("one/v1"));
    let routes = names("routes");
    for expected in ["/one/v1", "/one/v1/x", "/wp/v2/mine"] {
        assert_eq!(routes.iter().filter(|r| *r == expected).count(), 1);
    }
    let at = |wanted: &str| routes.iter().position(|r| r == wanted);
    assert!(at("/one/v1/x") < at("/wp/v2/mine"));
}

const WHOAMI: u32 = 120;

/// The test extension's store routes, under its `[rest] own_nonce`.
fn store_routes() -> Vec<PluginRoute> {
    let at = |path: &str| ("ext/store", format!("/ext/store{path}"));
    let each: [(&str, &[&str]); 3] = [
        ("/whoami", &["GET", "POST"]),
        ("/tokens", &["GET"]),
        ("/nonce", &["GET"]),
    ];
    each.into_iter()
        .map(|(path, methods)| {
            let (namespace, full) = at(path);
            PluginRoute {
                nonce: Some("ext_store".into()),
                ..route((namespace, &full), methods, (OPEN, WHOAMI), "{}")
            }
        })
        .collect()
}

/// Who the store's routes answer for.
fn whoami(callback: u32, _: &[Value], user: u64) -> Option<Value> {
    Some(match callback {
        OPEN => Value::Bool(true),
        WHOAMI => object([("user", Value::Int(i64::try_from(user).unwrap()))]),
        _ => return None,
    })
}

fn store() -> Oracle {
    with(Box::leak(Box::new(Guest(store_routes(), whoami))), false)
}

/// `own-nonce.tsv`'s users and headers: the store's own nonce keeps the
/// logged in user where core's would, a request with neither is a
/// visitor's, and its namespace index is core's; what its routes answer
/// besides is `hyscribe-http`'s to replay.
#[test]
fn the_store_s_own_nonce_keeps_the_user_as_php() {
    let cases = rest_cases(include_str!("../../tests/golden/own-nonce.tsv"));
    assert_eq!(cases.len(), 6 * 11);
    let site = store();
    for case in &cases {
        let served = serve_with(&site, case);
        let what = format!(
            "{} {} {} {}",
            case.who, case.method, case.target, case.flags
        );
        assert_eq!(served.status, case.status, "{what}");
        let mut php = case.headers.clone();
        php.sort();
        assert_eq!(rest_headers(&served.headers), php, "{what}");
        let php = hyscribe_phpser::json_decode(&case.body).unwrap();
        let ours = hyscribe_phpser::json_decode(&served.body).unwrap();
        match php.get_path(&["user"]) {
            Some(user) => {
                let user = user.to_php_string();
                assert_eq!(
                    ours.get_path(&["user"]).unwrap().to_php_string(),
                    user,
                    "{what}"
                );
            }
            None => {
                let listed = super::listed_like(&case.body, &served.body);
                assert!(served.body == case.body || listed, "{what}");
            }
        }
    }
}

/// A logged in request on the store's route: a bad core nonce beside a
/// good own one keeps the user, with no refusal, as PHP's filter skips
/// core's check there; neither good is a visitor's, never a refusal; a
/// core route an extension registers again under its own nonce keeps
/// core's check, and so does a namespace index.
#[test]
fn an_own_nonce_takes_the_place_of_core_s_check() {
    let site = store();
    let ask = |route: &'static [u8], nonce: Option<&'static [u8]>, own: Option<&'static [u8]>| {
        let request = Request {
            method: "GET",
            route,
            uri: b"/",
            get: &[],
            post: &[],
            cookie_user: 701,
            origin: None,
            nonce,
            own_nonce: own,
            remote_addr: b"",
            postpass: None,
            user_agent: None,
            method_override: None,
            content_type: None,
            body: b"",
            host: None,
            now: 0,
            client: None,
        };
        (request.user(&site), serve(&site, &request))
    };
    let mine = b"/ext/store/whoami";
    let handlers = || {
        let calls = CALLBACKS.take();
        assert!(calls.contains(&(OPEN, None)));
        calls
            .into_iter()
            .filter_map(|(callback, checked)| checked.map(|checked| (callback, checked)))
            .collect::<Vec<_>>()
    };
    let (user, served) = ask(mine, Some(b"bad"), Some(b"%ownnonce%"));
    assert_eq!(handlers(), [(WHOAMI, true)]);
    assert_eq!(
        (user, served.status, body(&served)),
        (701, 200, r#"{"user":701}"#.into())
    );
    let (user, served) = ask(mine, Some(b"bad"), Some(b"bad"));
    assert_eq!(handlers(), [(WHOAMI, false)]);
    assert_eq!(
        (user, served.status, body(&served)),
        (0, 200, r#"{"user":0}"#.into())
    );
    let (user, _) = ask(mine, Some(b"%nonce%"), Some(b"bad"));
    assert_eq!(handlers(), [(WHOAMI, true)]);
    assert_eq!(user, 701);
    let (user, _) = ask(mine, None, None);
    assert_eq!(handlers(), [(WHOAMI, false)]);
    assert_eq!(user, 0);
    // Core's nonce counts there from its header only: in the address or the
    // form it neither keeps the user nor hides a good header.
    for (parameter, header, kept) in [
        (&b"%nonce%"[..], None, 0),
        (b"bad", Some(&b"%nonce%"[..]), 701),
    ] {
        let name = hyscribe_phpser::Key::String(b"_wpnonce".to_vec());
        let sent = [(name, Value::String(parameter.to_vec()))];
        for (get, post) in [(&sent[..], &[][..]), (&[][..], &sent[..])] {
            let request = Request {
                method: "GET",
                route: mine,
                uri: b"/",
                get,
                post,
                cookie_user: 701,
                origin: None,
                nonce: header,
                own_nonce: None,
                remote_addr: b"",
                postpass: None,
                user_agent: None,
                method_override: None,
                content_type: None,
                body: b"",
                host: None,
                now: 0,
                client: None,
            };
            assert_eq!(request.user(&site), kept);
        }
    }
    // Core's index and an extension's namespace index stay core's.
    let (user, served) = ask(b"/ext/store", Some(b"bad"), Some(b"%ownnonce%"));
    assert_eq!((user, served.status), (701, 403));
    let core = route(("wp/v2", "/wp/v2/types"), &["GET"], (OPEN, WHOAMI), "{}");
    let core = PluginRoute {
        nonce: Some("ext_store".into()),
        ..core
    };
    let site = with(Box::leak(Box::new(Guest(vec![core], whoami))), false);
    let request = Request {
        method: "GET",
        route: b"/wp/v2/types",
        uri: b"/",
        get: &[],
        post: &[],
        cookie_user: 701,
        origin: None,
        nonce: None,
        own_nonce: Some(b"%ownnonce%"),
        remote_addr: b"",
        postpass: None,
        user_agent: None,
        method_override: None,
        content_type: None,
        body: b"",
        host: None,
        now: 0,
        client: None,
    };
    assert_eq!(request.user(&site), 0);
    // A `_method` that is no string is not ported, whatever its nonces.
    let get = [(
        hyscribe_phpser::Key::String(b"_method".to_vec()),
        Value::Array(Vec::new()),
    )];
    let request = Request {
        route: b"/ext/store/whoami",
        get: &get,
        ..request
    };
    let site = store();
    assert_eq!(request.user(&site), 0);
    assert_eq!(serve(&site, &request).status, 501);
}

/// Every batch of `batch-extension.tsv` that writes nothing of core's is
/// answered as PHP answers it, for a visitor and each role, the count route
/// answered once a request, in order; core's writes are replayed by
/// `hyscribe-http`.
#[test]
fn batches_of_the_extension_s_routes_answer_as_php() {
    let cases = rest_cases(include_str!("../../tests/golden/batch-extension.tsv"));
    assert_eq!(cases.len(), 6 * 20);
    let mut served_cases = 0;
    for case in &cases {
        if String::from_utf8_lossy(&case.sent).contains("/wp/v2/posts") {
            continue;
        }
        COUNT.set(0);
        let served = serve_with(&with(batch_guest(), false), case);
        let what = format!("{} {}", case.who, String::from_utf8_lossy(&case.sent));
        assert_eq!(served.status, case.status, "{what}");
        let mut php = case.headers.clone();
        php.sort();
        assert_eq!(rest_headers(&served.headers), php, "{what}");
        assert_eq!(body(&served), String::from_utf8_lossy(&case.body), "{what}");
        served_cases += 1;
    }
    assert_eq!(served_cases, 6 * 18);
}

/// The URL's parameters and the batch request's body reach the callback.
#[test]
fn a_batched_request_reaches_the_extension_with_its_url_parameters() {
    let site = with(batch_guest(), false);
    let batch = r#"{"requests":[{"method":"DELETE","path":"/ext-batch/v1/items/7"}]}"#;
    let sent = asked(
        &site,
        ("administrator", "POST"),
        "/?rest_route=/batch/v1",
        batch,
    );
    assert_eq!(sent.status, 207, "{}", body(&sent));
    let seen = SEEN.with(|seen| seen.borrow().clone()).unwrap();
    assert_eq!(
        seen.get_path(&["id"]).map(Value::to_php_string),
        Some(b"7".to_vec())
    );
}

/// A batched request whose callback does not answer is a fatal error of the
/// whole batch, as it is for a request of its own.
#[test]
fn a_batched_callback_that_does_not_answer_is_fatal() {
    let silent = Guest(batch_registered(), |callback, args, user| {
        if callback == BATCH_ECHO {
            return None;
        }
        test_extension(callback, args, user)
    });
    let site = with(Box::leak(Box::new(silent)), false);
    let batch = r#"{"requests":[{"path":"/ext-batch/v1/items"}]}"#;
    let sent = asked(
        &site,
        ("administrator", "POST"),
        "/?rest_route=/batch/v1",
        batch,
    );
    assert_eq!((sent.status, sent.body.len()), (500, 0));
}

/// A batch's own headers reach a route of an extension only when the batch
/// is JSON, which a page of another origin cannot send; a form's are left
/// out, and a header's name is lower case, its values joined by commas, the
/// last of one name kept.
#[test]
fn a_batch_s_headers_reach_the_extension_only_over_json() {
    let site = with(batch_guest(), false);
    let headers = r#""headers":{"Nonce":["a","b"],"Content-Type":"text/x"}"#;
    let json = format!(r#"{{"requests":[{{"path":"/ext-batch/v1/items",{headers}}}]}}"#);
    let sent = asked(&site, ("visitor", "POST"), "/?rest_route=/batch/v1", &json);
    assert!(
        body(&sent).contains(r#""nonce":"a,b","content_type":"text\/x""#),
        "{}",
        body(&sent)
    );
    let form = "requests[0][path]=/ext-batch/v1/items&requests[0][headers][Nonce]=zz";
    let case = RestCase {
        who: "visitor".into(),
        method: "POST".into(),
        target: "/?rest_route=/batch/v1".into(),
        flags: "form".into(),
        status: 0,
        headers: Vec::new(),
        body: Vec::new(),
        sent: form.as_bytes().to_vec(),
    };
    let dropped = serve_with(&site, &case);
    assert!(
        body(&dropped).contains(r#""nonce":"","content_type":"""#),
        "{}",
        body(&dropped)
    );
    let sent = [
        (Key::String(b"X_Other".to_vec()), text("1")),
        (Key::String(b"x-other".to_vec()), text("2")),
        (Key::String(b"X-Number".to_vec()), Value::Int(3)),
        (
            Key::String(b"X-List".to_vec()),
            Value::Array(vec![
                (Key::Int(0), text("a")),
                (Key::Int(1), Value::Int(3)),
                (Key::Int(2), text("b")),
            ]),
        ),
    ];
    let named = crate::plugins::named_headers(&sent);
    assert_eq!(
        named,
        vec![
            ("x-other".to_string(), b"2".to_vec()),
            ("x-list".to_string(), b"a,b".to_vec()),
        ]
    );
}

/// Past the 256 routes an extension once held: 600 routes in three
/// namespaces, each served, its namespace's index listing them in their
/// order, and a core path still core's.
#[test]
fn many_routes_are_each_served() {
    static MANY: std::sync::OnceLock<Guest> = std::sync::OnceLock::new();
    let many = MANY.get_or_init(|| {
        let each = (0..600).map(|n| {
            let namespace = format!("many/v{}", n / 200 + 1);
            let path = format!("/{namespace}/r{n}");
            route((&namespace, &path), &["GET"], (OPEN, ECHO), "{}")
        });
        Guest(each.collect(), test_extension)
    });
    let site = with(many, false);
    for n in [0, 256, 299, 599] {
        let target = format!("/?rest_route=/many/v{}/r{n}", n / 200 + 1);
        let got = asked(&site, ("visitor", "GET"), &target, "");
        assert!(body(&got).starts_with("{\"got\":"), "{n}");
    }
    let index = asked(&site, ("visitor", "GET"), "/?rest_route=/many/v2", "");
    let index = body(&index);
    // Each route once as a key.
    assert_eq!(index.matches("\"\\/many\\/v2\\/r").count(), 200);
    assert!(index.find("r200\"").unwrap() < index.find("r399\"").unwrap());
    let core = asked(
        &site,
        ("visitor", "GET"),
        "/?rest_route=/wp/v2/types/post",
        "",
    );
    assert!(
        body(&core).starts_with("{\"description\":"),
        "{}",
        body(&core)
    );
}

/// The callback no extension of [`linking`] answers.
const SILENT: u32 = 900;

/// An extension whose `/l/v1/links` answers with `links`, beside the routes
/// they name.
fn linking(links: &str) -> Oracle {
    static LINKS: std::sync::Mutex<Value> = std::sync::Mutex::new(Value::Null);
    static ROUTES: std::sync::OnceLock<Guest> = std::sync::OnceLock::new();
    *LINKS.lock().unwrap() = hyscribe_phpser::json_decode(links.as_bytes()).unwrap();
    let guest = ROUTES.get_or_init(|| {
        let at = |path: &str, permission, args: &str| {
            let path = format!("/l/v1{path}");
            route(("l/v1", &path), &["GET"], (permission, ECHO), args)
        };
        let checked = format!(
            r#"{{"n":{{"type":"integer"}},"c":{{"validate_callback":{VALID}}},"s":{{"sanitize_callback":{UPPER}}}}}"#
        );
        let silent = format!(r#"{{"c":{{"validate_callback":{SILENT}}},"s":{{"sanitize_callback":{SILENT}}}}}"#);
        let routes = vec![
            route(("l/v1", "/l/v1/links"), &["GET"], (OPEN, FAIL), "{}"),
            at("/checked", OPEN, &checked),
            at("/closed", CLOSED, "{}"),
            at("/item/(?P<n>[a-z0-9]+)", OPEN, r#"{"n":{"type":"integer"}}"#),
            at("/default", OPEN, r#"{"n":{"type":"integer","default":"x"}}"#),
            at("/silent", OPEN, &silent),
            at("/mute", SILENT, "{}"),
            at("/list", OPEN, r#"{"per_page":{"type":"integer","maximum":7}}"#),
        ];
        Guest(routes, |callback, args, user| match callback {
            SILENT => None,
            FAIL => {
                let links = LINKS.lock().unwrap().clone();
                Some(object([("data", object([("a", Value::Int(1))])), ("links", links)]))
            }
            UPPER if args.first() == Some(&text("odd")) => Some(Value::String(vec![0xff])),
            _ => test_extension(callback, args, user),
        })
    });
    with(guest, false)
}

/// A `self` link gets the methods its route allows the user, unless it says
/// them itself; one that names no route, a route that allows nothing or
/// parameters it refuses gets none. Links not of `add_links()`'s shape and
/// a target that does not answer are fatal errors.
#[test]
fn links_are_checked_and_hinted() {
    let _one = LINKING.lock().unwrap();
    let hinted = |href: &str| {
        let links = format!(r#"{{"self":{{"href":"http://a.test/{href}"}}}}"#);
        get(&linking(&links), "/?rest_route=/l/v1/links")
    };
    for (href, wanted) in [
        ("?rest_route=/l/v1/checked&n=1&c=ok&s=x", true),
        ("?rest_route=/l/v1/checked&n=x", false),
        ("?rest_route=/l/v1/checked&c=no", false),
        ("?rest_route=/l/v1/closed", false),
        ("?rest_route=/l/v1/none", false),
        ("?rest_route=/l/v1/item/5", true),
        ("?rest_route=/l/v1/item/abc", false),
        ("?rest_route=/l/v1/default", false),
        ("?rest_route=/wp/v2/types&context=bad", false),
        ("?rest_route=/l/v1", true),
        ("?rest_route=/wp/v2/types", true),
        ("page?x=1", false),
    ] {
        let served = hinted(href);
        assert_eq!(served.status, 200, "{href}");
        let hints = body(&served).contains(r#""targetHints":{"allow":["GET"]}"#);
        assert_eq!(hints, wanted, "{href} {}", body(&served));
    }
    // Text that cannot cross, as given and as sanitized.
    for query in ["n=%FF", "s=odd"] {
        let href = format!("?rest_route=/l/v1/checked&{query}");
        assert_eq!(hinted(&href).status, 501, "{query}");
    }
    for silent in ["silent&c=a", "silent&s=a", "mute"] {
        let href = format!("?rest_route=/l/v1/{silent}");
        assert_eq!(hinted(&href).status, 500, "{silent}");
    }
    let given = r#"{"self":[{"href":"http://a.test/?rest_route=/l/v1/list","targetHints":{"allow":["PUT"]}},
        {"href":"http://a.test/?rest_route=/l/v1/list","targetHints":{"allow":null}}],
        "next":{"href":"http://a.test/?rest_route=/l/v1/list","title":"b"}}"#;
    let served = body(&get(&linking(given), "/?rest_route=/l/v1/links"));
    let link = r#"http:\/\/a.test\/?rest_route=\/l\/v1\/list"#;
    let wanted = format!(
        r#"{{"a":1,"_links":{{"self":[{{"targetHints":{{"allow":["PUT"]}},"href":"{link}"}},"#
    );
    assert!(served.starts_with(&wanted), "{served}");
    let next = format!(r#""next":[{{"title":"b","href":"{link}"}}]"#);
    assert!(served.contains(&next), "{served}");
    for odd in [
        "5",
        r#"{"self":{"title":"a"}}"#,
        r#"{"self":5}"#,
        r#"{"self":[{"href":null}]}"#,
    ] {
        let served = get(&linking(odd), "/?rest_route=/l/v1/links");
        assert_eq!(served.status, 500, "{odd}");
    }
}

static LINKING: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// `_embed` asks a collection of an extension for its largest page, and any
/// other route for none; an embedded request has no body or content type.
#[test]
fn links_are_embedded_at_their_largest_page() {
    let _one = LINKING.lock().unwrap();
    for (route, wanted) in [
        (
            "/l/v1/list",
            r#""params":{"context":"embed","per_page":7},"content_type":null,"body":null"#,
        ),
        ("/l/v1/checked", r#""params":{"context":"embed"},"#),
        ("/l/v1", r#""namespace":"l\/v1""#),
        ("/l/v1/none", r#""code":"rest_no_route""#),
    ] {
        let links =
            format!(r#"{{"up":{{"embeddable":true,"href":"http://a.test/?rest_route={route}"}}}}"#);
        let served = body(&get(&linking(&links), "/?rest_route=/l/v1/links&_embed=1"));
        let embedded = served.split_once(r#""_embedded":{"up":["#).unwrap().1;
        assert!(embedded.contains(wanted), "{route} {served}");
    }
}

/// A route's schema is the last one given on it, shown to `OPTIONS` and to
/// an index in the `help` context alone.
#[test]
fn a_route_s_schema_is_shown_for_help() {
    static TWICE: std::sync::OnceLock<Guest> = std::sync::OnceLock::new();
    let twice = TWICE.get_or_init(|| {
        let schemas = [Some(r#"{"title":"a"}"#), Some(r#"{"title":"b"}"#), None];
        let each = schemas.map(|schema| PluginRoute {
            schema: schema.map(std::sync::Arc::from),
            ..route(("s/v1", "/s/v1/x"), &["GET"], (OPEN, ECHO), "{}")
        });
        Guest(each.into(), test_extension)
    });
    let site = with(twice, false);
    let schema = r#""schema":{"title":"b"}"#;
    let described = asked(&site, ("visitor", "OPTIONS"), "/?rest_route=/s/v1/x", "");
    assert!(body(&described).contains(schema), "{}", body(&described));
    for target in ["/?rest_route=/s/v1", "/?rest_route=/"] {
        assert!(!body(&get(&site, target)).contains(schema), "{target}");
        let help = get(&site, &format!("{target}&context=help"));
        assert!(body(&help).contains(schema), "{target}");
    }
}

/// A client's key acts as its user without a nonce, as far as its
/// permissions go; one refused is answered with its error before any route.
#[test]
fn a_client_s_key_answers_as_its_user() {
    let site = with(guest(), false);
    let request = |method: &str, client: &Client| {
        let request = Request {
            method,
            route: b"/ext/v1/items/5",
            uri: b"/",
            get: &[],
            post: &[],
            cookie_user: 0,
            origin: None,
            nonce: Some(b"none of the user's"),
            own_nonce: None,
            remote_addr: b"",
            postpass: None,
            user_agent: None,
            method_override: None,
            content_type: None,
            body: b"",
            host: None,
            now: 0,
            client: Some(client),
        };
        let served = serve(&site, &request);
        (served.status, body(&served))
    };
    let said = |code: &str, message: &str| {
        format!(r#"{{"code":"{code}","message":"{message}","data":{{"status":401}}}}"#)
    };
    let key = Client::Key(1, b"read".to_vec());
    assert_eq!(request("GET", &key).0, 200);
    assert!(CALLBACKS.take().contains(&(ECHO, Some(false))));
    let code = "woocommerce_rest_authentication_error";
    let denied = said(
        code,
        "The API key provided does not have write permissions.",
    );
    assert_eq!(request("DELETE", &key), (401, denied));
    // The route's `DELETE` is for editors.
    let writer = Client::Key(1, b"write".to_vec());
    assert_eq!(request("DELETE", &writer).0, 200);
    let refused = Client::Refused("code", "message".into());
    assert_eq!(request("GET", &refused), (401, said("code", "message")));
}

/// Under a namespace of `[rest] own_nonce`, whose answers hold what the
/// visitor's cookies name, only the site's own origins are given
/// credentials: `WC StoreApi\Authentication::send_cors_headers()`. A
/// preflight allows any origin and an answer the one its extension names,
/// both without credentials; core's and other extensions' routes reflect
/// any origin as core does.
#[test]
fn an_own_nonce_s_namespace_gives_no_other_origin_credentials() {
    let allows = |callback: u32, _: &[Value], _: u64| {
        let headers = object([("access-control-allow-origin", text("https://shop.example"))]);
        Some(match callback {
            OPEN => Value::Bool(true),
            WHOAMI => object([("data", Value::Int(1))]),
            _ => object([("data", Value::Int(1)), ("headers", headers)]),
        })
    };
    let naming = |namespace, path, nonce: Option<&str>| PluginRoute {
        nonce: nonce.map(String::from),
        ..route((namespace, path), &["GET"], (OPEN, WHOAMI + 1), "{}")
    };
    let mut routes = store_routes();
    routes.push(naming("ext/store", "/ext/store/named", Some("ext_store")));
    routes.push(naming("ext/storefront", "/ext/storefront/named", None));
    let site = with(Box::leak(Box::new(Guest(routes, allows))), false);
    let asked = |method: &'static str, route: &'static [u8], origin: Option<&'static [u8]>| {
        let request = Request {
            method,
            route,
            uri: b"/",
            get: &[],
            post: &[],
            cookie_user: 0,
            origin,
            nonce: None,
            own_nonce: None,
            remote_addr: b"",
            postpass: None,
            user_agent: None,
            method_override: None,
            content_type: None,
            body: b"",
            host: None,
            now: 0,
            client: None,
        };
        let served = serve(&site, &request);
        let sent = |name: &str| {
            let mut headers = served.headers.iter();
            let found = headers.find(|(known, _)| known.eq_ignore_ascii_case(name));
            found.map(|(_, value)| value.clone())
        };
        assert_eq!(sent("Vary").as_deref(), Some("Origin"));
        (
            sent("Access-Control-Allow-Origin"),
            sent("Access-Control-Allow-Credentials"),
            sent("Access-Control-Allow-Methods").is_some(),
        )
    };
    let evil = "https://evil.example";
    let to = |origin: &str, credentials: bool| {
        let credentials = credentials.then(|| "true".to_string());
        (Some(origin.to_string()), credentials, true)
    };
    let mine = b"/ext/store/whoami";
    for (method, route, origin, expected) in [
        ("GET", &mine[..], evil, (None, None, true)),
        ("GET", mine, "null", (None, None, true)),
        ("GET", b"/EXT/Store/whoami", evil, (None, None, true)),
        ("GET", b"/ext/store", evil, (None, None, true)),
        ("GET", b"/ext/store/nowhere", evil, (None, None, true)),
        // Only the scheme and the host, as `get_allowed_http_origins()`.
        (
            "GET",
            mine,
            "https://127.0.0.1.evil.example",
            (None, None, true),
        ),
        (
            "GET",
            mine,
            "http://127.0.0.1",
            to("http://127.0.0.1", true),
        ),
        (
            "GET",
            mine,
            "https://127.0.0.1",
            to("https://127.0.0.1", true),
        ),
        ("OPTIONS", mine, evil, to(evil, false)),
        ("OPTIONS", mine, "null", to("null", false)),
        (
            "GET",
            b"/ext/store/named",
            evil,
            to("https://shop.example", false),
        ),
        (
            "GET",
            b"/ext/store/named",
            "http://127.0.0.1",
            to("http://127.0.0.1", true),
        ),
        ("GET", b"/ext/storefront/named", evil, to(evil, true)),
        ("GET", b"/wp/v2/types", evil, to(evil, true)),
        ("GET", b"/", evil, to(evil, true)),
    ] {
        let what = format!("{method} {} {origin}", String::from_utf8_lossy(route));
        assert_eq!(
            asked(method, route, Some(origin.as_bytes())),
            expected,
            "{what}"
        );
    }
    assert_eq!(asked("GET", mine, None), (None, None, false));
}

/// A permission callback that does not run to its end refuses the request, in
/// a batch too, and its method is left out of `Allow`; a route's callback that
/// does not is a fatal error, as one that does not answer is.
#[test]
fn a_permission_callback_that_does_not_run_refuses() {
    let callbacks = [(UNRUN, ECHO), (OPEN, UNRUN), (OPEN, NOTHING)];
    let routes = callbacks.map(|both| route(("x/v1", "/x/v1/y"), &["GET", "POST"], both, "{}"));
    let sites = routes.map(|route| {
        let guest = Guest(vec![route], test_extension);
        with(Box::leak(Box::new(guest)), false)
    });
    for (who, status) in [("visitor", 401), ("administrator", 403)] {
        let refused = asked(&sites[0], (who, "POST"), "/?rest_route=/x/v1/y", "");
        assert_eq!(refused.status, status, "{who}");
        assert!(
            body(&refused).contains("\"rest_forbidden\""),
            "{}",
            body(&refused)
        );
        assert_eq!(allow(&refused), None);
    }
    let statuses = [1, 2].map(|site| get(&sites[site], "/?rest_route=/x/v1/y").status);
    assert_eq!(statuses, [500, 200]);
    let route = batch_route("/items", &["POST"], (UNRUN, BATCH_COUNT), true);
    let batched = Guest(vec![route], test_extension);
    let site = with(Box::leak(Box::new(batched)), false);
    let batch = r#"{"requests":[{"path":"/ext-batch/v1/items"}]}"#;
    let before = COUNT.get();
    let sent = asked(
        &site,
        ("administrator", "POST"),
        "/?rest_route=/batch/v1",
        batch,
    );
    assert_eq!(sent.status, 207);
    assert!(body(&sent).contains("rest_forbidden"), "{}", body(&sent));
    assert_eq!(COUNT.get(), before);
}

#[test]
fn the_rest_nonce_reaches_only_the_admitted_endpoint() {
    let site = with(guest(), false);
    let served = asked(
        &site,
        ("administrator", "POST"),
        "/?rest_route=/ext/v1/need",
        r#"{"name":"a","title":"b","code":"ok"}"#,
    );
    assert_eq!(served.status, 200);
    let calls = CALLBACKS.take();
    for callback in [OPEN, VALID, UPPER] {
        assert!(calls.contains(&(callback, None)), "{calls:?}");
    }
    assert!(calls.contains(&(ECHO, Some(true))), "{calls:?}");
    let batch = asked(
        &with(batch_guest(), false),
        ("administrator", "POST"),
        "/?rest_route=/batch/v1",
        r#"{"requests":[{"method":"POST","path":"/ext-batch/v1/items"}]}"#,
    );
    assert_eq!(batch.status, 207);
    let calls = CALLBACKS.take();
    assert!(calls.contains(&(BATCH_ECHO, None)), "{calls:?}");
    assert!(calls.iter().all(|(_, checked)| checked.is_none()));
}
