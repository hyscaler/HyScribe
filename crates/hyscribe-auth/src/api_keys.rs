// SPDX-License-Identifier: AGPL-3.0-or-later

//! WooCommerce's REST API keys as `WC_REST_Authentication` (WooCommerce
//! 11.3, GPL-3.0-or-later) checks them: a client's consumer key and secret
//! by HTTP Basic or the query string over HTTPS, else an OAuth 1.0a
//! one-legged signature, against a row of the keys table. The host checks
//! them for an extension whose manifest asks for `[rest] api_keys`; no
//! extension says who the user is.

use std::cmp::Ordering;

use hyscribe_phpser::{
    Key, Maybe, Value, addslashes, array_merge, base64_decode, base64_encode, bin2hex, encode,
    hash_equals, maybe_unserialize, php_trim, rawurldecode, rawurlencode, string_to_float,
    urldecode,
};
use sha1::Sha1;
use sha2::Sha256;

/// `wc_api_hash( $data )`: `hash_hmac( 'sha256', $data, 'wc-api' )`, as
/// the table keeps a consumer key.
pub fn wc_api_hash(data: &[u8]) -> String {
    bin2hex(&crate::hmac::<Sha256>(data, b"wc-api", 64))
}

/// What the checks read of a key's row.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Row {
    /// `consumer_secret`.
    pub consumer_secret: Vec<u8>,
    /// `nonces`, serialized.
    pub nonces: Vec<u8>,
}

/// The lookup of a key by `wc_api_hash()` of it: its row, and what else
/// the caller keeps of it.
pub type Lookup<'a, T> = dyn FnMut(&[u8]) -> Option<(Row, T)> + 'a;

/// What `authenticate()` reads of a request.
pub struct Asked<'a> {
    /// `is_ssl()`.
    pub https: bool,
    /// `$_SERVER['REQUEST_METHOD']`.
    pub method: &'a str,
    /// The path of `$_SERVER['REQUEST_URI']`, as sent.
    pub path: &'a [u8],
    /// The `home` option.
    pub home: &'a str,
    /// `$_GET`.
    pub get: &'a [(Key, Value)],
    /// `$_POST`.
    pub post: &'a [(Key, Value)],
    /// The `Authorization` header.
    pub authorization: Option<&'a [u8]>,
    /// `time()`.
    pub now: i64,
}

/// What a request's key comes to, `T` being what the lookup found.
#[derive(Debug, PartialEq, Eq)]
pub enum Verdict<T> {
    /// No key was given, or none the table knows by HTTP Basic: the
    /// request goes on as it was.
    Absent,
    /// The key, and after an OAuth request the `nonces` to store.
    Key(T, Option<Vec<u8>>),
    /// The error `rest_authentication_errors` answers, sent 401: its code
    /// and message.
    Refused(&'static str, String),
}

/// The REST API's URL prefix and its slash (`rest_get_url_prefix()`).
const REST_PREFIX: &[u8] = b"wp-json/";

/// `trim( $text, '/' )`.
fn trim_slashes(text: &[u8]) -> &[u8] {
    let start = text.iter().position(|b| *b != b'/').unwrap_or(text.len());
    let end = text
        .iter()
        .rposition(|b| *b != b'/')
        .map_or(start, |at| at + 1);
    text.get(start..end).unwrap_or_default()
}

/// The path of a request as WordPress matches its rules: past the home
/// URL's path, in either case, and past `index.php/`, without the slashes
/// around it.
pub fn request_path<'a>(path: &'a [u8], home: &str) -> &'a [u8] {
    let mut path = trim_slashes(path);
    let after_scheme = home.split_once("://").map_or(home, |(_, rest)| rest);
    let home_path = after_scheme.find('/').and_then(|at| after_scheme.get(at..));
    let home_path = home_path.unwrap_or_default();
    let home_path = trim_slashes(home_path.as_bytes());
    let starts = path
        .get(..home_path.len())
        .is_some_and(|start| start.eq_ignore_ascii_case(home_path));
    if !home_path.is_empty() && starts {
        path = trim_slashes(path.get(home_path.len()..).unwrap_or_default());
    }
    path.strip_prefix(b"index.php/").unwrap_or(path)
}

/// `route_from_request_uri()`: the `rest_route` of the query string, else
/// the route past the REST prefix of the path, empty for none.
pub fn uri_route(path: &[u8], get: &[(Key, Value)], home: &str) -> Vec<u8> {
    match hyscribe_phpser::lookup(get, "rest_route") {
        Some(Value::String(route)) => trim_slashes(route).to_vec(),
        Some(_) => Vec::new(),
        None => request_path(path, home)
            .strip_prefix(REST_PREFIX)
            .map_or_else(Vec::new, |route| trim_slashes(route).to_vec()),
    }
}

/// `is_wc_namespace()`.
fn is_wc_namespace(route: &[u8]) -> bool {
    route.starts_with(b"wc/") || route.starts_with(b"wc-")
}

/// `is_store_api_route()`: the Store API, whose requests keys never
/// authenticate.
fn is_store_api_route(route: &[u8]) -> bool {
    let route = trim_slashes(&urldecode(route)).to_ascii_lowercase();
    route == b"wc/store" || route.starts_with(b"wc/store/")
}

/// `is_request_to_rest_api()`: the request's URI or the route it resolved
/// to, its `rest_route` without the slashes around it, is in one of
/// WooCommerce's namespaces, and neither is in the Store API.
pub fn applies(uri_route: &[u8], resolved: &[u8]) -> bool {
    (is_wc_namespace(uri_route) || is_wc_namespace(resolved))
        && !is_store_api_route(uri_route)
        && !is_store_api_route(resolved)
}

/// `is_resolved_route_in_scope()`: a key may reach the route it resolved
/// to.
pub fn in_scope(uri_route: &[u8], resolved: &[u8]) -> bool {
    if is_store_api_route(resolved) {
        return false;
    }
    let decoded = urldecode(uri_route);
    is_wc_namespace(resolved) || resolved == uri_route || resolved == trim_slashes(&decoded)
}

/// `update_last_access()`'s check: the request's path, past the REST
/// prefix, is the route being served.
pub fn records_access(path: &[u8], home: &str, route: &[u8]) -> bool {
    let path = request_path(path, home);
    path.strip_prefix(REST_PREFIX).unwrap_or(path) == trim_slashes(route)
}

/// The error of a key that may not reach the route.
pub const OUT_OF_SCOPE: &str = "The provided API key cannot be used to access this endpoint.";

/// The code of the errors a key's checks answer.
pub const ERROR: &str = "woocommerce_rest_authentication_error";

/// `authenticate()`: HTTP Basic over HTTPS, then OAuth 1.0a. `lookup`
/// finds a row by the consumer key given, as `get_user_data_by_consumer_key()`
/// does by `wc_api_hash( sanitize_text_field( $key ) )`, with what it
/// found beside the row.
pub fn authenticate<T>(asked: &Asked, lookup: &mut Lookup<'_, T>) -> Verdict<T> {
    let mut refused = None;
    if asked.https {
        match basic(asked, lookup) {
            Ok(Some(key)) => return Verdict::Key(key, None),
            Ok(None) => {}
            Err(message) => refused = Some(message),
        }
    }
    let refuse = |message: &str| Verdict::Refused(ERROR, message.into());
    match oauth(asked, lookup) {
        OAuth::Absent => refused.map_or(Verdict::Absent, refuse),
        OAuth::Missing(message) => {
            Verdict::Refused("woocommerce_rest_authentication_missing_parameter", message)
        }
        OAuth::Refused(message) => refuse(message),
        OAuth::Key(key, nonces) => Verdict::Key(key, Some(nonces)),
    }
}

/// PHP's truth of a parameter: a string but `""` and `"0"`.
fn truthy(value: Option<&Value>) -> Option<&[u8]> {
    match value {
        Some(Value::String(text)) if !text.is_empty() && text != b"0" => Some(text),
        _ => None,
    }
}

/// `perform_basic_authentication()`: the query string's `consumer_key` and
/// `consumer_secret`, else the `Authorization: Basic` header's user and
/// password, as PHP gives them as `PHP_AUTH_USER` and `PHP_AUTH_PW`; all
/// slashed, as WordPress leaves `$_GET` and `$_SERVER`. The key whose
/// secret matched.
fn basic<T>(asked: &Asked, lookup: &mut Lookup<'_, T>) -> Result<Option<T>, &'static str> {
    let get = |name| truthy(hyscribe_phpser::lookup(asked.get, name));
    let header = asked.authorization.and_then(php_auth);
    let given = match (get("consumer_key"), get("consumer_secret")) {
        (Some(key), Some(secret)) => Some((key.to_vec(), secret.to_vec())),
        _ => header.filter(|(user, pw)| !user.is_empty() && !pw.is_empty()),
    };
    let given = given.map(|(key, secret)| (addslashes(&key), addslashes(&secret)));
    let Some((key, secret)) = given.filter(|(key, secret)| key != b"0" && secret != b"0") else {
        return Ok(None);
    };
    let Some((row, found)) = lookup(&key) else {
        return Ok(None);
    };
    match hash_equals(&row.consumer_secret, &secret) {
        true => Ok(Some(found)),
        false => Err("Consumer secret is invalid."),
    }
}

/// `PHP_AUTH_USER` and `PHP_AUTH_PW` of an `Authorization` header: a
/// `Basic` one's decoded text up to its first colon, and after it, each
/// ending at a NUL byte.
fn php_auth(header: &[u8]) -> Option<(Vec<u8>, Vec<u8>)> {
    let encoded = header
        .get(..6)
        .filter(|scheme| scheme.eq_ignore_ascii_case(b"basic "))
        .and(header.get(6..))?;
    let decoded = base64_decode(encoded);
    let colon = decoded.iter().position(|b| *b == b':')?;
    let to_nul = |text: &[u8]| text.split(|b| *b == 0).next().unwrap_or_default().to_vec();
    let (user, pw) = decoded.split_at(colon);
    Some((to_nul(user), to_nul(pw.get(1..).unwrap_or_default())))
}

/// How the OAuth parameters of a request turn out.
enum OAuth<T> {
    /// None of them: not an OAuth request.
    Absent,
    /// Some but not all: the error's message.
    Missing(String),
    Refused(&'static str),
    /// The key and the nonces to store.
    Key(T, Vec<u8>),
}

/// The parameters an OAuth request must give.
const OAUTH: [&str; 5] = [
    "oauth_consumer_key",
    "oauth_timestamp",
    "oauth_nonce",
    "oauth_signature",
    "oauth_signature_method",
];

/// `perform_oauth_authentication()`.
fn oauth<T>(asked: &Asked, lookup: &mut Lookup<'_, T>) -> OAuth<T> {
    let mut params = array_merge(asked.get.to_vec(), asked.post.to_vec());
    let header = asked.authorization.map(php_trim).map(parse_header);
    if let Some(header) = header.filter(|header| !header.is_empty()) {
        params = array_merge(params, header);
    }
    let given = |name| hyscribe_phpser::lookup(&params, name).filter(|value| !value.is_empty());
    let missing: Vec<&str> = OAUTH
        .into_iter()
        .filter(|name| given(name).is_none())
        .collect();
    if missing.len() == OAUTH.len() {
        return OAuth::Absent;
    }
    if !missing.is_empty() {
        return OAuth::Missing(missing_message(&missing));
    }
    let key = given("oauth_consumer_key").and_then(Value::as_bytes);
    let Some((row, found)) = lookup(key.unwrap_or_default()) else {
        return OAuth::Refused("Consumer key is invalid.");
    };
    if let Err(message) = check_signature(asked, &row, params.clone()) {
        return OAuth::Refused(message);
    }
    let (timestamp, nonce) = (given("oauth_timestamp"), given("oauth_nonce"));
    match check_timestamp_and_nonce(&row, timestamp, nonce, asked.now) {
        Ok(nonces) => OAuth::Key(found, nonces),
        Err(message) => OAuth::Refused(message),
    }
}

/// `_n( 'Missing OAuth parameter %s', 'Missing OAuth parameters %s' )` of
/// the names missing, joined with `, `.
fn missing_message(missing: &[&str]) -> String {
    let joined = missing.join(", ");
    match missing.len() {
        1 => format!("Missing OAuth parameter {joined}"),
        _ => format!("Missing OAuth parameters {joined}"),
    }
}

/// `parse_header()`: the `oauth_*` parameters of an `Authorization: OAuth`
/// header, each value quoted or up to a comma, `urldecode()`d, as
/// `preg_match_all( '/(oauth_[a-z_-]*)=(:?"([^"]*)"|([^,]*))/' )` finds
/// them.
fn parse_header(header: &[u8]) -> Vec<(Key, Value)> {
    let mut params: Vec<(Key, Value)> = Vec::new();
    if !header.starts_with(b"OAuth ") {
        return params;
    }
    let mut at = 0;
    while let Some(rest) = header.get(at..).filter(|rest| !rest.is_empty()) {
        let Some((name, value, used)) = oauth_pair(rest) else {
            at += 1;
            continue;
        };
        let name = Key::from_php_string(name.to_vec());
        let value = Value::String(urldecode(value));
        match params.iter_mut().find(|(known, _)| *known == name) {
            Some((_, held)) => *held = value,
            None => params.push((name, value)),
        }
        at += used;
    }
    params
}

/// The match of `parse_header()`'s pattern at the start of `text`: the
/// name, the value it takes (the quoted one, unless empty or `0`, else the
/// one up to a comma) and the length matched.
fn oauth_pair(text: &[u8]) -> Option<(&[u8], &[u8], usize)> {
    let after = text.strip_prefix(b"oauth_")?;
    let named = after
        .iter()
        .take_while(|b| matches!(b, b'a'..=b'z' | b'_' | b'-'));
    let (name, rest) = text.split_at((6 + named.count()).min(text.len()));
    let value = rest.strip_prefix(b"=")?;
    let colon = usize::from(value.first() == Some(&b':'));
    let opened = value.get(colon..).unwrap_or_default().strip_prefix(b"\"");
    let quoted = opened.and_then(|inner| {
        let end = inner.iter().position(|b| *b == b'"');
        end.map(|end| (inner.get(..end).unwrap_or_default(), colon + end + 2))
    });
    let (taken, used) = match quoted {
        Some((inner, used)) if inner.is_empty() || inner == b"0" => (b"".as_slice(), used),
        Some(found) => found,
        None => {
            let end = value.iter().position(|b| *b == b',').unwrap_or(value.len());
            (value.get(..end).unwrap_or_default(), end)
        }
    };
    Some((name, taken, name.len() + 1 + used))
}

/// `check_oauth_signature()`: the signature of the request's method, URL
/// and sorted, encoded parameters, HMAC-SHA1 or HMAC-SHA256 keyed by the
/// secret, compared in constant time.
fn check_signature(
    asked: &Asked,
    row: &Row,
    mut params: Vec<(Key, Value)>,
) -> Result<(), &'static str> {
    let at = params
        .iter()
        .position(|(key, _)| key.to_php_string() == b"oauth_signature");
    let given = at.map(|at| params.remove(at).1);
    let Some(Value::String(given)) = given else {
        return Err("Invalid signature - provided signature does not match.");
    };
    let spaced: Vec<u8> = given
        .iter()
        .map(|b| if *b == b' ' { b'+' } else { *b })
        .collect();
    let consumer_signature = rawurldecode(&spaced);
    params.sort_by_key(|(key, _)| key.to_php_string());
    let params = normalize(params);
    let query = join_with_equals_sign(&params, Vec::new(), b"").join(b"%26".as_slice());
    let base = rawurlencode(&base_uri(asked));
    let string_to_sign = [
        asked.method.to_ascii_uppercase().as_bytes(),
        b"&",
        &base,
        b"&",
        &query,
    ]
    .concat();
    let method = hyscribe_phpser::lookup(&params, "oauth_signature_method");
    let mut secret = row.consumer_secret.clone();
    secret.push(b'&');
    let signature = match method.and_then(Value::as_bytes) {
        Some(b"HMAC-SHA1") => crate::hmac::<Sha1>(&string_to_sign, &secret, 64),
        Some(b"HMAC-SHA256") => crate::hmac::<Sha256>(&string_to_sign, &secret, 64),
        _ => return Err("Invalid signature - signature method is invalid."),
    };
    match hash_equals(base64_encode(&signature).as_bytes(), &consumer_signature) {
        true => Ok(()),
        false => Err("Invalid signature - provided signature does not match."),
    }
}

/// The URL of the request as it is signed: `get_home_url( null, $path,
/// $scheme )` of its path past the home URL's own (`get_home_url( null,
/// '/', 'relative' )`), in the request's scheme.
fn base_uri(asked: &Asked) -> Vec<u8> {
    let home = asked.home.as_bytes();
    let scheme_end = home.windows(3).position(|w| w == b"://");
    let after = scheme_end.map_or(home, |at| home.get(at + 3..).unwrap_or_default());
    let home_path = after.iter().position(|b| *b == b'/');
    let home_path = home_path.and_then(|at| after.get(at..)).unwrap_or_default();
    let wp_base = [home_path, b"/"].concat();
    let path = asked
        .path
        .strip_prefix(wp_base.as_slice())
        .unwrap_or(asked.path);
    let scheme: &[u8] = if asked.https { b"https://" } else { b"http://" };
    let mut url = [scheme, after].concat();
    if !path.is_empty() && path != b"0" {
        url.push(b'/');
        let start = path.iter().position(|b| *b != b'/').unwrap_or(path.len());
        url.extend_from_slice(path.get(start..).unwrap_or_default());
    }
    url
}

/// `wc_rest_urlencode_rfc3986()`: `rawurlencode()`, deeply.
fn encoded(value: &Value) -> Value {
    match value {
        Value::Array(entries) => Value::Array(
            entries
                .iter()
                .map(|(key, value)| (key.clone(), encoded(value)))
                .collect(),
        ),
        value => Value::String(rawurlencode(&value.to_php_string())),
    }
}

/// `normalize_parameters()`: each key and value encoded; no two keys
/// encode the same.
fn normalize(params: Vec<(Key, Value)>) -> Vec<(Key, Value)> {
    let encode_key = |key: Key| Key::from_php_string(rawurlencode(&key.to_php_string()));
    params
        .into_iter()
        .map(|(key, value)| (encode_key(key), encoded(&value)))
        .collect()
}

/// `join_with_equals_sign()`: `key=value`, each encoded again, a nested
/// array's keys as `key%5Bnested%5D`.
fn join_with_equals_sign(
    params: &[(Key, Value)],
    mut joined: Vec<Vec<u8>>,
    prefix: &[u8],
) -> Vec<Vec<u8>> {
    for (key, value) in params {
        let mut key = key.to_php_string();
        if !prefix.is_empty() && prefix != b"0" {
            key = [prefix, b"%5B", &key, b"%5D"].concat();
        }
        match value {
            Value::Array(entries) => joined = join_with_equals_sign(entries, joined, &key),
            value => joined.push(rawurlencode(
                &[key.as_slice(), b"=", &value.to_php_string()].concat(),
            )),
        }
    }
    joined
}

/// PHP 8's `$given <=> $now` of a timestamp parameter: as numbers when it
/// is numeric, else as strings; an array is the greater.
fn compare(given: &Value, now: i64) -> Ordering {
    match given {
        Value::String(text) if given.is_numeric() => {
            let given = string_to_float(text);
            given.partial_cmp(&(now as f64)).unwrap_or(Ordering::Equal)
        }
        Value::String(text) => text.as_slice().cmp(now.to_string().as_bytes()),
        _ => Ordering::Greater,
    }
}

/// `check_oauth_timestamp_and_nonce()`: a timestamp within 15 minutes of
/// now and a nonce the key has not used in them; the nonces kept, those
/// older than 15 minutes dropped, serialized as the row stores them. A
/// nonce that is not a string is refused as used.
fn check_timestamp_and_nonce(
    row: &Row,
    timestamp: Option<&Value>,
    nonce: Option<&Value>,
    now: i64,
) -> Result<Vec<u8>, &'static str> {
    const WINDOW: i64 = 15 * 60;
    let timestamp = timestamp.cloned().unwrap_or_default();
    let early = compare(&timestamp, now - WINDOW) == Ordering::Less;
    if early || compare(&timestamp, now + WINDOW) == Ordering::Greater {
        return Err("Invalid timestamp.");
    }
    let used = "Invalid nonce - nonce has already been used.";
    let Some(Value::String(nonce)) = nonce else {
        return Err(used);
    };
    let mut nonces = match maybe_unserialize(&row.nonces) {
        Maybe::Value(Value::Array(entries)) => entries,
        _ => Vec::new(),
    };
    let seen = |held: &Value| match held {
        Value::Array(list) => list.iter().any(|(_, held)| held.as_bytes() == Some(nonce)),
        held => held.as_bytes() == Some(nonce),
    };
    if nonces.iter().any(|(_, held)| seen(held)) {
        return Err(used);
    }
    let key = Key::from_php_string(timestamp.to_php_string());
    let nonce = Value::String(nonce.clone());
    match nonces.iter_mut().find(|(known, _)| *known == key) {
        Some((_, Value::Array(list))) => {
            let ints = list.iter().filter_map(|(key, _)| match key {
                Key::Int(n) => Some(*n),
                Key::String(_) => None,
            });
            let next = ints.max().map_or(0, |n| n + 1);
            list.push((Key::Int(next), nonce));
        }
        Some((_, held)) => {
            let first = std::mem::take(held);
            *held = Value::Array(vec![(Key::Int(0), first), (Key::Int(1), nonce)]);
        }
        None => nonces.push((key, nonce)),
    }
    nonces.retain(|(key, _)| {
        let key = Value::String(key.to_php_string());
        key.is_numeric() && compare(&key, now - WINDOW) != Ordering::Less
    });
    Ok(encode(&Value::Array(nonces)))
}

#[cfg(test)]
mod tests;
