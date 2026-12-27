// SPDX-License-Identifier: AGPL-3.0-or-later

//! The REST routes extensions register (ADR 0022's 2026-11-27 amendment),
//! served as `WP_REST_Server` serves a plugin's `register_rest_route()`:
//! matched after core's routes, their arguments checked and sanitized, the
//! permission callback before the callback, then the `Allow` header and
//! `_fields`; and their namespaces' indexes. An extension that does not
//! answer is a fatal error, as a PHP callback's would be.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use hyscribe_model::hooks::Unrun;
use hyscribe_phpser::JsonError;
use hyscribe_phpser::{Key, Pattern, Value, json_encode};

use crate::is_json_media_type;
use crate::request::{Invalid, Params, content_type, missing, refused};
use crate::response::{Response, RestError, list, object, text};
use crate::schema::{Refusal, sanitize_value_from_schema, validate_value_from_schema};
use crate::{Context, Halt, Plugins, fields, index, invalid_json, routes};

/// A REST route an extension registered: one endpoint of its route.
#[derive(Clone, Debug, PartialEq)]
pub struct PluginRoute {
    /// Its extension's place and its own, as the site knows them.
    pub place: (usize, usize),
    /// `$route_namespace`.
    pub namespace: String,
    /// `/{namespace}/{route}`, a regex matched as `@^route$@i`.
    pub route: String,
    /// `methods`, upper case.
    pub methods: Vec<String>,
    /// `permission_callback`, by number.
    pub permission: u32,
    /// `callback`, by number.
    pub callback: u32,
    /// `args`: each argument's schema by its name, a `validate_callback`
    /// or `sanitize_callback` by number.
    pub args: Value,
    /// The headers its extension's manifest lets it send beside those every
    /// extension may ([`settable`]).
    pub headers: Vec<String>,
    /// The action of its extension's own nonce, where its manifest's `[rest]
    /// own_nonce` names its namespace: on it, the logged in user is kept
    /// (SDK 0.9).
    pub nonce: Option<String>,
    /// `allow_batch` of `array( 'v1' => true )`: `/batch/v1` serves it.
    pub allow_batch: bool,
    /// The route option `schema`, the JSON object its callable answers.
    pub schema: Option<Arc<str>>,
}

/// A route as `WP_REST_Server` keeps it: the endpoints of every
/// registration of it, as `$override` false adds them, its namespace the
/// last one's and its schema the last one given.
struct Group<'a> {
    route: &'a str,
    namespace: &'a str,
    endpoints: Vec<&'a PluginRoute>,
    schema: Option<&'a str>,
}

/// What a path is matched against, in the order registered: a
/// namespace's index before its first route.
enum Entry<'a> {
    Index(&'a str),
    Route(Group<'a>),
}

impl Entry<'_> {
    fn route(&self) -> String {
        match self {
            Entry::Index(namespace) => format!("/{namespace}"),
            Entry::Route(group) => group.route.to_string(),
        }
    }

    /// Whether `namespace` registered it.
    fn of(&self, namespace: &str) -> bool {
        match self {
            Entry::Index(known) => *known == namespace,
            Entry::Route(group) => group.endpoints.iter().any(|e| e.namespace == namespace),
        }
    }

    /// Whether `get_routes( $namespace )` keeps it: a route's namespace is
    /// its last registration's.
    fn kept_in(&self, namespace: &str) -> bool {
        match self {
            Entry::Index(known) => *known == namespace,
            Entry::Route(group) => group.namespace == namespace,
        }
    }
}

fn entries(routes: &[PluginRoute]) -> Vec<Entry<'_>> {
    let mut entries: Vec<Entry> = Vec::new();
    let mut indexed: HashSet<&str> = HashSet::new();
    // Each route's entry, by its regex.
    let mut groups: HashMap<&str, usize> = HashMap::new();
    for route in routes {
        if indexed.insert(&route.namespace) {
            entries.push(Entry::Index(&route.namespace));
        }
        let known = groups.get(route.route.as_str());
        match known.and_then(|at| entries.get_mut(*at)) {
            Some(Entry::Route(group)) => {
                group.namespace = &route.namespace;
                group.endpoints.push(route);
                group.schema = route.schema.as_deref().or(group.schema);
            }
            _ => {
                groups.insert(&route.route, entries.len());
                entries.push(Entry::Route(Group {
                    route: &route.route,
                    namespace: &route.namespace,
                    endpoints: vec![route],
                    schema: route.schema.as_deref(),
                }));
            }
        }
    }
    entries
}

/// The URL parameters `entry` takes from `path`, if it matches.
fn matching(entry: &Entry, path: &[u8]) -> Option<Vec<(Key, Value)>> {
    let pattern = Pattern::caseless(&format!("^{}$", entry.route()))?;
    routes::named(&pattern, path)
}

/// The entries `match_request_to_handler()` tries for `path`, in order:
/// those of the namespaces that start it, or every one when none does,
/// core's included.
fn candidates<'e>(entries: &'e [Entry<'e>], path: &[u8]) -> Vec<&'e Entry<'e>> {
    let start = routes::start(path);
    let namespaces = entries.iter().filter_map(|entry| match entry {
        Entry::Index(namespace) => Some(*namespace),
        Entry::Route(_) => None,
    });
    let ours: Vec<&str> = namespaces
        .filter(|namespace| start.starts_with(namespace.as_bytes()))
        .collect();
    if ours.is_empty() && !routes::namespaced(&start) {
        return entries.iter().collect();
    }
    // Each entry is kept in one namespace, so none comes twice.
    let kept = ours.into_iter().flat_map(|namespace| {
        let kept = entries.iter().filter(move |entry| entry.kept_in(namespace));
        kept.collect::<Vec<_>>()
    });
    kept.collect()
}

/// What answers an endpoint: a namespace's index, whose one endpoint is
/// `GET` with no permission callback, or an extension.
#[derive(Clone, Copy)]
enum Handler<'a> {
    Index(&'a str),
    Endpoint(&'a PluginRoute),
}

/// Each endpoint's handler and methods.
fn endpoints<'a>(entry: &'a Entry) -> Vec<(Handler<'a>, Vec<String>)> {
    match entry {
        Entry::Index(namespace) => vec![(Handler::Index(namespace), vec!["GET".into()])],
        Entry::Route(group) => {
            let endpoints = group.endpoints.iter();
            let each = endpoints.map(|e| (Handler::Endpoint(e), e.methods.clone()));
            each.collect()
        }
    }
}

/// An entry reached, its endpoint's handler and the URL parameters.
type Found<'e> = (&'e Entry<'e>, Handler<'e>, Vec<(Key, Value)>);

/// The entry of the extensions' routes `method` on `path` reaches, as
/// `match_request_to_handler()` finds it, its endpoint's handler and the
/// URL parameters.
fn found<'e>(entries: &'e [Entry<'e>], (method, path): (&str, &[u8])) -> Option<Found<'e>> {
    candidates(entries, path).into_iter().find_map(|entry| {
        let endpoints = endpoints(entry);
        let at = routes::serving(endpoints.iter().map(|(_, methods)| methods), method)?;
        let url = matching(entry, path)?;
        endpoints.get(at).map(|(handler, _)| (entry, *handler, url))
    })
}

/// The action of the own nonce of the endpoint of an extension's that
/// `method` on `path` reaches, where its namespace keeps the logged in user
/// on it; none for a namespace's index.
pub(crate) fn own_nonce(plugins: &dyn Plugins, asked: (&str, &[u8])) -> Option<String> {
    let routes = plugins.routes();
    match found(&entries(&routes), asked)? {
        (_, Handler::Endpoint(endpoint), _) => endpoint.nonce.clone(),
        (_, Handler::Index(_), _) => None,
    }
}

/// Whether `path` is under a namespace of `[rest] own_nonce`, in any case and
/// whether or not a route answers it.
pub(crate) fn under_own_nonce(plugins: &dyn Plugins, path: &[u8]) -> bool {
    let routes = plugins.routes();
    let mut kept = routes.iter().filter(|route| route.nonce.is_some());
    kept.any(|route| {
        let index = format!("/{}", route.namespace);
        let start = path.get(..index.len());
        start.is_some_and(|start| start.eq_ignore_ascii_case(index.as_bytes()))
            && matches!(path.get(index.len()), None | Some(b'/'))
    })
}

/// The route of the extensions' `method` on `path` reaches, as
/// `found()` finds it but for a namespace's index, which no batched method
/// serves: its group, endpoint and URL parameters.
fn found_endpoint<'e>(
    entries: &'e [Entry<'e>],
    (method, path): (&str, &[u8]),
) -> Option<(&'e Group<'e>, &'e PluginRoute, Pairs)> {
    candidates(entries, path).into_iter().find_map(|entry| {
        let Entry::Route(group) = entry else {
            return None;
        };
        let methods = group.endpoints.iter().map(|endpoint| &endpoint.methods);
        let at = routes::serving(methods, method)?;
        let url = matching(entry, path)?;
        let endpoint = group.endpoints.get(at);
        endpoint.map(|endpoint| (group, *endpoint, url))
    })
}

/// `dispatch()` of a request no core route matches, over the extensions'
/// routes; none when no route of theirs matches either.
pub(crate) fn dispatch(
    context: &Context,
    asked: (&str, &[u8]),
    (params, refused): (Params, Option<Option<JsonError>>),
) -> Option<Result<Response, Halt>> {
    let routes = registered(context);
    let entries = entries(&routes);
    let (entry, handler, url) = found(&entries, asked)?;
    let params = Params { url, ..params };
    Some(match handler {
        Handler::Endpoint(endpoint) => answer(context, asked, (entry, endpoint), (params, refused)),
        Handler::Index(namespace) => namespace_index(context, (entry, namespace), params, refused),
    })
}

/// `rest_handle_options_request()` of a path no core route matches: the
/// first route of the extensions' that matches it, whatever its
/// namespace or methods, described in the `help` context.
pub(crate) fn options(
    context: &Context,
    path: &[u8],
    params: &Params,
) -> Option<Result<Response, Halt>> {
    let routes = registered(context);
    let entries = entries(&routes);
    let (entry, url) = entries
        .iter()
        .find_map(|entry| matching(entry, path).map(|url| (entry, url)))?;
    let params = Params {
        url,
        ..params.clone()
    };
    let response = Response::new(describe(context, entry, true), 200);
    let request = request(context, ("OPTIONS", path), &params, (context.given, None));
    Some(finished(
        context,
        entry,
        response,
        &params,
        request.as_ref(),
    ))
}

/// `get_namespace_index()` of an extension's namespace.
fn namespace_index(
    context: &Context,
    (entry, namespace): (&Entry, &str),
    params: Params,
    refused: Option<Option<JsonError>>,
) -> Result<Response, Halt> {
    let defaults = vec![
        (Key::String(b"namespace".to_vec()), text(namespace)),
        (Key::String(b"context".to_vec()), text("view")),
    ];
    let params = Params { defaults, ..params };
    let response = match refused {
        Some(Some(error)) => invalid_json(error).into_response(),
        Some(None) => return Err(Halt::NotPorted),
        None => match index::namespace_index(context, &params) {
            Ok(response) => response,
            Err(error) if error.code == crate::response::NOT_PORTED => return Err(Halt::NotPorted),
            Err(error) => error.into_response(),
        },
    };
    finished(context, entry, response, &params, None)
}

/// The descriptions of the routes of the extensions' namespace
/// `namespace`, by route, in their order, if it is one; their schemas in
/// the `help` context.
pub(crate) fn namespace_routes(
    context: &Context,
    namespace: &[u8],
    help: bool,
) -> Option<Vec<(Key, Value)>> {
    let routes = registered(context);
    let entries = entries(&routes);
    let namespace = std::str::from_utf8(namespace).ok()?;
    let ours = entries.iter().filter(|entry| entry.of(namespace));
    let described: Vec<(Key, Value)> = ours
        .map(|entry| {
            (
                Key::String(entry.route().into_bytes()),
                describe(context, entry, help),
            )
        })
        .collect();
    (!described.is_empty()).then_some(described)
}

/// The descriptions of every route the extensions register, namespace
/// indexes included, in the order registered; their schemas in the `help`
/// context.
pub(crate) fn all_routes(context: &Context, help: bool) -> Vec<(Key, Value)> {
    let routes = registered(context);
    let described = entries(&routes).into_iter().map(|entry| {
        let key = Key::String(entry.route().into_bytes());
        (key, describe(context, &entry, help))
    });
    described.collect()
}

/// The namespaces the extensions register, in the order registered.
pub(crate) fn namespaces(context: &Context) -> Vec<String> {
    let routes = registered(context);
    let namespaces = entries(&routes)
        .into_iter()
        .filter_map(|entry| match entry {
            Entry::Index(namespace) => Some(namespace.to_string()),
            Entry::Route(_) => None,
        });
    namespaces.collect()
}

/// The keywords `get_data_for_route()` shows of an argument's schema.
const KEYWORDS: [&str; 25] = [
    "title",
    "description",
    "default",
    "type",
    "format",
    "enum",
    "items",
    "properties",
    "additionalProperties",
    "patternProperties",
    "minProperties",
    "maxProperties",
    "minimum",
    "maximum",
    "exclusiveMinimum",
    "exclusiveMaximum",
    "multipleOf",
    "minLength",
    "maxLength",
    "pattern",
    "minItems",
    "maxItems",
    "uniqueItems",
    "anyOf",
    "oneOf",
];

/// `get_data_for_route()`: the route's schema in the `help` context only.
fn describe(context: &Context, entry: &Entry, help: bool) -> Value {
    let route = entry.route();
    let (namespace, endpoints) = match entry {
        Entry::Index(namespace) => {
            let default =
                |value: &str| object([("default", text(value)), ("required", Value::Bool(false))]);
            let args = object([
                ("namespace", default(namespace)),
                ("context", default("view")),
            ]);
            let get = vec![text("GET")];
            let endpoint = object([("methods", list(get)), ("args", args)]);
            (*namespace, vec![endpoint])
        }
        Entry::Route(group) => {
            let endpoints = group.endpoints.iter().map(|endpoint| {
                let methods = endpoint.methods.iter().map(|m| text(m.as_str())).collect();
                let args = arguments(&endpoint.args).map(|(name, opts)| {
                    let opts = opts.as_array().unwrap_or_default();
                    let mut shown: Vec<(Key, Value)> = opts
                        .iter()
                        .filter(|(key, _)| {
                            KEYWORDS.iter().any(|k| k.as_bytes() == key.to_php_string())
                        })
                        .cloned()
                        .collect();
                    let required = opts.iter().any(|(key, value)| {
                        key.to_php_string() == b"required" && !value.is_empty()
                    });
                    shown.push((Key::String(b"required".to_vec()), Value::Bool(required)));
                    (Key::String(name.as_bytes().to_vec()), Value::Array(shown))
                });
                object([
                    ("methods", list(methods)),
                    ("args", Value::Array(args.collect())),
                ])
            });
            (group.namespace, endpoints.collect())
        }
    };
    let methods = endpoints.iter().flat_map(|endpoint| {
        let methods = endpoint.get_str("methods").and_then(Value::as_array);
        methods
            .unwrap_or_default()
            .iter()
            .map(|(_, method)| method.clone())
    });
    let mut data = vec![
        (Key::String(b"namespace".to_vec()), text(namespace)),
        (Key::String(b"methods".to_vec()), list(methods.collect())),
        (Key::String(b"endpoints".to_vec()), list(endpoints)),
    ];
    let schema = match entry {
        Entry::Route(group) if help => group.schema,
        _ => None,
    };
    // Checked as JSON when registered.
    let schema = schema.and_then(|schema| hyscribe_phpser::json_decode(schema.as_bytes()));
    if let Some(schema) = schema {
        data.push((Key::String(b"schema".to_vec()), schema));
    }
    if !variable(&route) {
        let href = object([("href", text(context.rest_url(&route)))]);
        let links = object([("self", list(vec![href]))]);
        data.push((Key::String(b"_links".to_vec()), links));
    }
    Value::Array(data)
}

/// Whether `route` is variable: a `{` once `get_data_for_route()` has made
/// each named group `(?P<name>...)` one.
pub(crate) fn variable(route: &str) -> bool {
    let bytes = route.as_bytes();
    let group = (0..bytes.len()).any(|at| {
        let Some(rest) = bytes.get(at..).and_then(|rest| rest.strip_prefix(b"(?P<")) else {
            return false;
        };
        let name = rest
            .iter()
            .take_while(|b| b.is_ascii_alphanumeric() || **b == b'_')
            .count();
        let after = rest.get(name..).unwrap_or_default();
        let closed = after.strip_prefix(b">").and_then(|after| {
            after
                .iter()
                .take_while(|b| **b != b'\n')
                .position(|b| *b == b')')
        });
        name > 0 && closed.is_some()
    });
    group || route.contains('{')
}

/// An endpoint's arguments: each name and its schema.
fn arguments(args: &Value) -> impl Iterator<Item = (String, &Value)> {
    let entries = args.as_array().unwrap_or_default().iter();
    entries.map(|(key, schema)| {
        (
            String::from_utf8_lossy(&key.to_php_string()).into_owned(),
            schema,
        )
    })
}

/// An argument's callback of `kind`, by number, if it names one.
fn callback(schema: &Value, kind: &str) -> Option<u32> {
    match schema.get_str(kind) {
        Some(Value::Int(n)) => u32::try_from(*n).ok(),
        _ => None,
    }
}

/// The request as an extension's callback is given it: its method, route,
/// parameters as `get_params()` gives them, content type and body; none
/// where any of them is not UTF-8, which cannot cross.
fn request(
    context: &Context,
    (method, path): (&str, &[u8]),
    params: &Params,
    (given, headers): (Given, Option<&Value>),
) -> Option<Value> {
    let (content_type, body) = given;
    let text_or_null = |of: Option<&[u8]>| of.map_or(Value::Null, |of| Value::String(of.to_vec()));
    let mut merged = params.merged();
    // `rest_route` only under pretty permalinks.
    let plain = context.option("permalink_structure");
    if plain.is_none_or(|structure| crate::unserialized(&structure).is_empty()) {
        merged.retain(|(key, _)| key.to_php_string() != b"rest_route");
    }
    let mut request = object([
        ("method", text(method)),
        ("route", Value::String(path.to_vec())),
        ("params", Value::Array(merged)),
        ("content_type", text_or_null(content_type)),
        ("body", text_or_null(body)),
    ]);
    // A request of a batch has its own headers.
    if let (Value::Array(entries), Some(headers)) = (&mut request, headers) {
        entries.push((Key::String(b"headers".to_vec()), headers.clone()));
    }
    let sources = [
        &params.json,
        &params.post,
        &params.get,
        &params.url,
        &params.defaults,
    ];
    let crosses = sources
        .iter()
        .all(|source| json_encode(&Value::Array(source.to_vec())).is_some());
    (crosses && json_encode(&request).is_some()).then_some(request)
}

/// A list of parameters, as pairs of name and value.
type Pairs = Vec<(Key, Value)>;

/// A request's content type and body.
type Given<'a> = (Option<&'a [u8]>, Option<&'a [u8]>);

/// The extension's answer of `callback` of `endpoint` over `args`; a fatal
/// error where it does not answer.
fn call(
    context: &Context,
    endpoint: &PluginRoute,
    callback: u32,
    args: &[Value],
) -> Result<Value, Halt> {
    match called(context, endpoint, callback, args) {
        Ok(Some(answer)) => Ok(answer),
        Ok(None) | Err(Unrun) => Err(Halt::Fatal),
    }
}

/// [`Plugins::call`], as the request's user.
///
/// [`Plugins::call`]: crate::Plugins::call
fn called(
    context: &Context,
    endpoint: &PluginRoute,
    callback: u32,
    args: &[Value],
) -> Result<Option<Value>, Unrun> {
    let plugins = context.site.plugins();
    plugins.map_or(Ok(None), |plugins| {
        plugins.call(endpoint, callback, args, context.user)
    })
}

/// What `endpoint`'s permission callback answers over `asked`: `false` where
/// it cannot run, and a fatal error where it does not answer.
fn permission(context: &Context, endpoint: &PluginRoute, asked: &Value) -> Result<Value, Halt> {
    let asked = std::slice::from_ref(asked);
    match called(context, endpoint, endpoint.permission, asked) {
        Ok(answer) => answer.ok_or(Halt::Fatal),
        Err(Unrun) => Ok(Value::Bool(false)),
    }
}

/// The active extensions' routes.
fn registered(context: &Context) -> Vec<PluginRoute> {
    context
        .site
        .plugins()
        .map_or_else(Vec::new, Plugins::routes)
}

/// A `WP_Error` an extension answers: an object of a code, a message and
/// data, if any, and nothing else.
fn wp_error(answer: &Value) -> Option<(Value, Value, Value)> {
    let entries = answer.as_array()?;
    let known = |key: &Key| {
        matches!(
            key.to_php_string().as_slice(),
            b"code" | b"message" | b"data"
        )
    };
    let code = answer
        .get_str("code")
        .filter(|code| matches!(code, Value::String(c) if !c.is_empty()));
    let message = answer
        .get_str("message")
        .filter(|message| matches!(message, Value::String(_)));
    let data = answer.get_str("data").cloned().unwrap_or(Value::Null);
    let (code, message) = (code?.clone(), message?.clone());
    entries
        .iter()
        .all(|(key, _)| known(key))
        .then_some((code, message, data))
}

/// A status HTTP sends.
fn status(value: &Value) -> Option<u16> {
    match value {
        Value::Int(n) => u16::try_from(*n).ok().filter(|n| (100..=599).contains(n)),
        _ => None,
    }
}

/// `rest_convert_error_to_response()`: sent with its data's status, else 500.
fn error_response((code, message, data): (Value, Value, Value)) -> Response {
    let sent = data.get_str("status").and_then(status).unwrap_or(500);
    Response::new(
        object([("code", code), ("message", message), ("data", data)]),
        sent,
    )
}

/// The headers an extension may set on its answer: none that frames or
/// encodes it, sets a cookie, CORS, the nonce or a security policy, or
/// asks the server in front to serve a file.
pub fn settable(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    const NAMED: [&str; 11] = [
        "location",
        "link",
        "cache-control",
        "expires",
        "last-modified",
        "etag",
        "vary",
        "content-disposition",
        "content-language",
        "retry-after",
        "www-authenticate",
    ];
    const NOT: [&str; 4] = [
        "x-wp-nonce",
        "x-content-type-options",
        "x-frame-options",
        "x-xss-protection",
    ];
    const NOT_PREFIXED: [&str; 4] = ["x-accel-", "x-sendfile", "x-litespeed-", "x-forwarded-"];
    let own = name.starts_with("x-")
        && !NOT.contains(&name.as_str())
        && !NOT_PREFIXED.iter().any(|prefix| name.starts_with(prefix));
    own || NAMED.contains(&name.as_str())
}

/// `WP_REST_Response::header()`'s name: each word's first letter upper
/// case, `ucwords()` over the words `-` separates.
fn header_name(name: &[u8]) -> String {
    let mut named = String::new();
    let mut word = true;
    for &b in name {
        let b = if b == b' ' { b'-' } else { b };
        named.push(char::from(if word { b.to_ascii_uppercase() } else { b }));
        word = matches!(b, b'-' | b'\t' | b'\r' | b'\n' | 0x0b | 0x0c);
    }
    named
}

/// `rest_ensure_response()` of a callback's answer: a `WP_Error`, a
/// response of its `status`, `headers`, `data` and `links` (SDK 0.9, as
/// `add_links()` takes them), or else data sent 200. A status HTTP cannot
/// send, headers not an object or links not of `add_links()`'s shape is a
/// fatal error. A header neither [`settable`] nor one the endpoint's
/// extension was granted is left out, but for the origin a route under its
/// own nonce allows, which is never sent with credentials.
fn response(context: &Context, answer: Value, endpoint: &PluginRoute) -> Result<Response, Halt> {
    if let Some(error) = wp_error(&answer) {
        return Ok(error_response(error));
    }
    let envelope = answer.as_array().filter(|entries| {
        let known = |key: &Key| {
            matches!(
                key.to_php_string().as_slice(),
                b"status" | b"headers" | b"data" | b"links"
            )
        };
        entries.iter().all(|(key, _)| known(key)) && answer.get_str("data").is_some()
    });
    if envelope.is_none() {
        return Ok(Response::new(answer, 200));
    }
    let sent = answer.get_str("status").map_or(Some(200), status);
    let mut response = Response::new(Value::Null, sent.ok_or(Halt::Fatal)?);
    let headers = answer
        .get_str("headers")
        .map_or(Some(&[][..]), Value::as_array);
    for (name, value) in headers.ok_or(Halt::Fatal)? {
        let name = header_name(&name.to_php_string());
        let value = match value {
            Value::String(_) | Value::Int(_) => {
                String::from_utf8_lossy(&value.to_php_string()).into_owned()
            }
            _ => continue,
        };
        let granted = || {
            let mut own = endpoint.headers.iter();
            own.any(|own| own.eq_ignore_ascii_case(&name))
                || (endpoint.nonce.is_some() && name == "Access-Control-Allow-Origin")
        };
        if settable(&name) || granted() {
            response.header(&name, &value);
        }
    }
    response.data = answer.get_str("data").cloned().unwrap_or_default();
    if let Some(links) = answer.get_str("links") {
        add_links(context, &mut response, links)?;
    }
    Ok(response)
}

/// `add_links( $links )`: each relation's link, or list of links, each an
/// object of its `href` and attributes; a `self` link is given the
/// `targetHints` `get_response_links()` adds unless it has an `allow` hint.
fn add_links(context: &Context, response: &mut Response, links: &Value) -> Result<(), Halt> {
    for (rel, set) in links.as_array().ok_or(Halt::Fatal)? {
        let rel = String::from_utf8_lossy(&rel.to_php_string()).into_owned();
        let single = set.get_str("href").is_some_and(|href| *href != Value::Null);
        let set = match set {
            Value::Array(items) if !single => items.iter().map(|(_, link)| link).collect(),
            link => vec![link],
        };
        for link in set {
            let Some(Value::String(href)) = link.get_str("href") else {
                return Err(Halt::Fatal);
            };
            let mut attributes: Vec<(Key, Value)> = link.as_array().unwrap_or_default().to_vec();
            attributes.retain(|(key, _)| key.to_php_string() != b"href");
            let allow = link.get_path(&["targetHints", "allow"]);
            let hinted = allow.is_some_and(|allow| *allow != Value::Null);
            let hints = match rel == "self" && !hinted {
                true => crate::target_hints(context, href)?,
                false => None,
            };
            attributes.push((Key::String(b"href".to_vec()), Value::String(href.clone())));
            attributes.extend(hints.map(|hints| (Key::String(b"targetHints".to_vec()), hints)));
            response.add_link_attributes(&rel, Value::Array(attributes));
        }
    }
    Ok(())
}

/// `has_valid_params()` of an extension's endpoint: its required
/// arguments, then each `validate_callback` over the parameter it checks.
fn has_valid(
    context: &Context,
    endpoint: &PluginRoute,
    params: &Params,
    request: &Value,
) -> Result<Result<(), RestError>, Halt> {
    let args: Vec<(String, &Value)> = arguments(&endpoint.args).collect();
    let names = args.iter().map(|(name, schema)| (name.as_str(), *schema));
    if let Err(error) = missing(params, names) {
        return Ok(Err(error));
    }
    let mut invalid = Invalid::default();
    for (name, schema) in &args {
        let (Some(value), Some(validate)) =
            (params.get(name), callback(schema, "validate_callback"))
        else {
            continue;
        };
        let given = [value.clone(), request.clone(), text(name.as_str())];
        let answer = call(context, endpoint, validate, &given)?;
        if answer == Value::Bool(false) {
            invalid.not_valid(name);
        } else if let Some((code, message, data)) = wp_error(&answer) {
            invalid.refuse(name, (code, message), data);
        }
    }
    Ok(invalid.check())
}

/// `sanitize_params()` of an extension's endpoint: each parameter of each
/// source by its argument's `sanitize_callback`, or by its schema as
/// `rest_parse_request_arg()` checks it when the argument has a type and
/// no callback; a keyword not ported is answered 501.
fn sanitized(
    context: &Context,
    endpoint: &PluginRoute,
    params: &mut Params,
    request: &Value,
) -> Result<Result<(), RestError>, Halt> {
    let mut invalid = Invalid::default();
    for source in params.sources_mut() {
        for (key, value) in source.iter_mut() {
            let name = String::from_utf8_lossy(&key.to_php_string()).into_owned();
            let Some((_, schema)) = arguments(&endpoint.args).find(|(known, _)| *known == name)
            else {
                continue;
            };
            let typed = schema.get_str("type").is_some_and(|kind| !kind.is_empty());
            let given = schema.get_str("sanitize_callback");
            let checked = match (given, callback(schema, "sanitize_callback")) {
                (_, Some(sanitize)) => {
                    let args = [value.clone(), request.clone(), text(name.as_str())];
                    let answer = call(context, endpoint, sanitize, &args)?;
                    match wp_error(&answer) {
                        Some((code, message, data)) => {
                            invalid.refuse(&name, (code, message), data);
                            None
                        }
                        None => Some(answer),
                    }
                }
                (None, None) if typed => {
                    let parsed = validate_value_from_schema(value, schema, &name)
                        .and_then(|()| sanitize_value_from_schema(value, schema, &name));
                    if parsed == Err(Refusal(None)) {
                        return Err(Halt::NotPorted);
                    }
                    refused(parsed, &name, &mut invalid)
                }
                _ => continue,
            };
            if let Some(checked) = checked {
                *value = checked;
            }
        }
    }
    Ok(invalid.check())
}

/// A request of an extension's endpoint, its arguments checked and
/// sanitized: what the callbacks are given and the check's outcome.
#[derive(Clone)]
struct Prepared {
    params: Params,
    asked: Value,
    checked: Result<(), RestError>,
}

/// The body's JSON, then the arguments of an extension's endpoint checked
/// and sanitized, as `dispatch()` and `has_valid_params()` do.
fn prepare(
    context: &Context,
    (method, path): (&str, &[u8]),
    endpoint: &PluginRoute,
    (params, refused): (Params, Option<Option<JsonError>>),
    sent: (Given, Option<&Value>),
) -> Result<Prepared, Halt> {
    let mut params = Params {
        defaults: defaults(endpoint),
        ..params
    };
    let asked = request(context, (method, path), &params, sent).ok_or(Halt::NotPorted)?;
    let checked = match refused {
        Some(Some(error)) => Err(invalid_json(error)),
        Some(None) => return Err(Halt::NotPorted),
        None => match has_valid(context, endpoint, &params, &asked)? {
            Ok(()) => sanitized(context, endpoint, &mut params, &asked)?,
            Err(error) => Err(error),
        },
    };
    let asked = request(context, (method, path), &params, sent).ok_or(Halt::NotPorted)?;
    Ok(Prepared {
        params,
        asked,
        checked,
    })
}

/// `respond_to_request()` of an extension's endpoint: its permission
/// callback, and its callback only when that answered `true`, then the
/// filters after dispatching.
fn respond(
    context: &Context,
    (entry, endpoint): (&Entry, &PluginRoute),
    prepared: Prepared,
) -> Result<Response, Halt> {
    let Prepared {
        params,
        asked,
        checked,
    } = prepared;
    let response = match checked {
        Err(error) => error.into_response(),
        Ok(()) => {
            let permission = permission(context, endpoint, &asked)?;
            if permission == Value::Bool(true) {
                let asked = std::slice::from_ref(&asked);
                let answer = call(context, endpoint, endpoint.callback, asked)?;
                response(context, answer, endpoint)?
            } else if let Some(error) = wp_error(&permission) {
                error_response(error)
            } else {
                let message = "Sorry, you are not allowed to do that.";
                context.forbidden("rest_forbidden", message).into_response()
            }
        }
    };
    finished(context, entry, response, &params, Some(&asked))
}

/// `dispatch()` of an extension's endpoint: the body's JSON, its arguments
/// checked and sanitized, then its permission callback and callback.
fn answer(
    context: &Context,
    asked: (&str, &[u8]),
    (entry, endpoint): (&Entry, &PluginRoute),
    given: (Params, Option<Option<JsonError>>),
) -> Result<Response, Halt> {
    let sent = (context.given, None);
    let prepared = prepare(context, asked, endpoint, given, sent)?;
    respond(context, (entry, endpoint), prepared)
}

/// A request of a batch to an extension's route, checked as
/// `serve_batch_request_v1()` checks each request before it answers any.
#[derive(Clone)]
pub(crate) struct Batched {
    entry: Held,
    target: Target,
}

impl Batched {
    /// The error its checks found, if any.
    pub(crate) fn failure(&self) -> Option<RestError> {
        match &self.target {
            Target::Endpoint(_, prepared) => prepared.checked.clone().err(),
            Target::Refused(error, ..) => Some(error.clone()),
        }
    }
}

/// The route a path reached, kept past the registry it was found in.
#[derive(Clone)]
struct Held {
    route: String,
    namespace: String,
    endpoints: Vec<PluginRoute>,
    schema: Option<String>,
}

impl Held {
    fn of(group: &Group) -> Held {
        Held {
            route: group.route.to_string(),
            namespace: group.namespace.to_string(),
            endpoints: group.endpoints.iter().copied().cloned().collect(),
            schema: group.schema.map(str::to_string),
        }
    }

    fn entry(&self) -> Entry<'_> {
        Entry::Route(Group {
            route: &self.route,
            namespace: &self.namespace,
            endpoints: self.endpoints.iter().collect(),
            schema: self.schema.as_deref(),
        })
    }
}

/// What a request of a batch comes to.
#[derive(Clone)]
enum Target {
    /// An endpoint of the extension's, its arguments checked.
    Endpoint(PluginRoute, Box<Prepared>),
    /// A route that does not allow batching: the error, and what the
    /// filters after dispatching are given.
    Refused(RestError, Params, Value),
}

/// The request `method` on `path` of a batch, `post` its body's parameters
/// and `get` its query's, to an extension's route; none when none matches.
/// The route must allow batching, else `rest_batch_not_allowed`. The
/// request's own `headers` reach the callback as the manifest lets it read
/// them, and only when the batch itself came as JSON, which a page of
/// another origin cannot send without CORS's say.
pub(crate) fn batch_prepare(
    context: &Context,
    (method, path): (&str, &[u8]),
    (post, get, sent): (Pairs, Pairs, &[(Key, Value)]),
) -> Option<Result<Batched, Halt>> {
    let routes = registered(context);
    let entries = entries(&routes);
    let (group, endpoint, url) = found_endpoint(&entries, (method, path))?;
    let held = Held::of(group);
    let params = Params {
        post,
        get,
        url,
        ..Params::default()
    };
    if !endpoint.allow_batch {
        let message = "The requested route does not support batch requests.";
        let error = RestError::status("rest_batch_not_allowed", message, 400);
        let asked = request(context, (method, path), &params, ((None, Some(b"")), None));
        let target = asked.map(|asked| Target::Refused(error, params, asked));
        let target = target.ok_or(Halt::NotPorted);
        return Some(target.map(|target| Batched {
            entry: held,
            target,
        }));
    }
    let outer_json = content_type(context.given.0).is_some_and(|kind| is_json_media_type(&kind));
    let headers = if outer_json {
        named_headers(sent)
    } else {
        Vec::new()
    };
    let kind = headers
        .iter()
        .find(|(name, _)| name == "content-type")
        .map(|(_, value)| value.as_slice());
    let own = Value::Array(
        headers
            .iter()
            .map(|(name, value)| (Key::String(name.as_bytes().to_vec()), text(value.clone())))
            .collect(),
    );
    let sent = ((kind, Some(&b""[..])), Some(&own));
    let prepared = prepare(context, (method, path), endpoint, (params, None), sent);
    let target = |prepared| Target::Endpoint(endpoint.clone(), Box::new(prepared));
    Some(prepared.map(|prepared| Batched {
        entry: held,
        target: target(prepared),
    }))
}

/// The headers a batch's request gives, as `WP_REST_Request::set_headers()`
/// keeps them: names lower case, a list of values joined by commas, any
/// other value left out.
pub(crate) fn named_headers(sent: &[(Key, Value)]) -> Vec<(String, Vec<u8>)> {
    let mut named: Vec<(String, Vec<u8>)> = Vec::new();
    for (name, value) in sent {
        let name = String::from_utf8_lossy(&name.to_php_string())
            .to_ascii_lowercase()
            .replace('_', "-");
        let value = match value {
            Value::String(value) => value.clone(),
            Value::Array(values) => {
                let each: Vec<Vec<u8>> = values
                    .iter()
                    .filter_map(|(_, value)| match value {
                        Value::String(value) => Some(value.clone()),
                        _ => None,
                    })
                    .collect();
                each.join(&b","[..])
            }
            _ => continue,
        };
        match named.iter_mut().find(|(known, _)| *known == name) {
            Some((_, held)) => *held = value,
            None => named.push((name, value)),
        }
    }
    named
}

/// The answer of `batched` once every request of its batch was checked: the
/// permission callback, the callback and the filters after dispatching.
pub(crate) fn batch_answer(context: &Context, batched: &Batched) -> Result<Response, Halt> {
    let entry = batched.entry.entry();
    match &batched.target {
        Target::Endpoint(endpoint, prepared) => {
            respond(context, (&entry, endpoint), (**prepared).clone())
        }
        Target::Refused(error, params, asked) => finished(
            context,
            &entry,
            error.clone().into_response(),
            params,
            Some(asked),
        ),
    }
}

/// The filters after dispatching an extension's route: the `Allow` header,
/// each method allowed as its endpoint's permission callback answers
/// `true` over `request`, then `_fields`.
fn finished(
    context: &Context,
    entry: &Entry,
    mut response: Response,
    params: &Params,
    request: Option<&Value>,
) -> Result<Response, Halt> {
    let allowed = allowed(context, entry, request)?;
    if !allowed.is_empty() {
        response.header("Allow", &allowed.join(", "));
    }
    if !response.is_error() {
        response.data = fields::filter_fields(response.data, params);
    }
    Ok(response)
}

/// `rest_send_allow_header()` of `entry`: each method allowed as the last
/// of its endpoints' permission callbacks answers `true` over `request`,
/// in the order methods first appear.
fn allowed(context: &Context, entry: &Entry, request: Option<&Value>) -> Result<Vec<String>, Halt> {
    let mut allowed: Vec<(String, bool)> = Vec::new();
    for (handler, methods) in endpoints(entry) {
        for method in methods {
            let allows = match (handler, request) {
                (Handler::Index(_), _) => true,
                (Handler::Endpoint(endpoint), Some(request)) => {
                    permission(context, endpoint, request)? == Value::Bool(true)
                }
                (Handler::Endpoint(_), None) => return Err(Halt::NotPorted),
            };
            match allowed.iter_mut().find(|(known, _)| *known == method) {
                Some((_, held)) => *held = allows,
                None => allowed.push((method, allows)),
            }
        }
    }
    let allowed = allowed.into_iter().filter(|(_, allows)| *allows);
    Ok(allowed.map(|(method, _)| method).collect())
}

/// `get_target_hints_for_link()` of a GET of the extensions' `route` with
/// the query `get`: its URL parameters, arguments checked and sanitized as
/// a request's, then the methods allowed, none where none is or a check
/// fails.
pub(crate) fn target_hints(
    context: &Context,
    route: &[u8],
    get: Vec<(Key, Value)>,
) -> Result<Option<Value>, Halt> {
    let routes = registered(context);
    let entries = entries(&routes);
    let Some((entry, handler, url)) = found(&entries, ("GET", route)) else {
        return Ok(None);
    };
    let params = Params {
        url,
        get,
        ..Params::default()
    };
    let request = match handler {
        Handler::Index(_) => None,
        Handler::Endpoint(endpoint) => {
            let mut params = Params {
                defaults: defaults(endpoint),
                ..params
            };
            let asked = request(context, ("GET", route), &params, ((None, None), None))
                .ok_or(Halt::NotPorted)?;
            let checked = match has_valid(context, endpoint, &params, &asked)? {
                Ok(()) => sanitized(context, endpoint, &mut params, &asked)?,
                Err(error) => Err(error),
            };
            if checked.is_err() {
                return Ok(None);
            }
            Some(
                request(context, ("GET", route), &params, ((None, None), None))
                    .ok_or(Halt::NotPorted)?,
            )
        }
    };
    let allowed = allowed(context, entry, request.as_ref())?;
    if allowed.is_empty() {
        return Ok(None);
    }
    let allow = allowed.into_iter().map(text).collect();
    Ok(Some(object([("allow", list(allow))])))
}

/// The `maximum` of the `per_page` argument of the extensions' endpoint a
/// GET of `route` reaches, which an embedded collection is asked for.
pub(crate) fn per_page_maximum(context: &Context, route: &[u8]) -> Option<i64> {
    let routes = registered(context);
    let entries = entries(&routes);
    let (_, handler, _) = found(&entries, ("GET", route))?;
    let Handler::Endpoint(endpoint) = handler else {
        return None;
    };
    let schema = arguments(&endpoint.args)
        .find(|(name, _)| name == "per_page")?
        .1;
    schema.get_str("maximum").map(Value::to_int)
}

/// An endpoint's arguments' defaults, those that are not null.
fn defaults(endpoint: &PluginRoute) -> Vec<(Key, Value)> {
    let defaults = arguments(&endpoint.args).filter_map(|(name, schema)| {
        let default = schema
            .get_str("default")
            .filter(|value| **value != Value::Null)?;
        Some((Key::String(name.into_bytes()), default.clone()))
    });
    defaults.collect()
}
