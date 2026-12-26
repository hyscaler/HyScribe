// SPDX-License-Identifier: AGPL-3.0-or-later

//! `get_avatar()`, `get_avatar_data()` and `get_avatar_url()` with the
//! filters extensions attach to them: `pre_get_avatar`, `pre_get_avatar_data`,
//! `get_avatar_url`, `get_avatar_data` and `get_avatar`. Run only while one
//! has a callback; the plain port in [`super::avatar`] answers the same
//! without.
//!
//! An extension is never given an address: where WordPress hands
//! `$id_or_email` it gets the user's ID, or for a person with no account the
//! address's hash as `<hash>@sha256.gravatar.com`, a form `get_avatar_data()`
//! takes itself.

use hyscribe_kses::{esc_attr, esc_url};
use hyscribe_model::hooks::{apply_filters_among_with, apply_filters_taking_any, has_filter};
use hyscribe_phpser::{Key, Value, absint, is_empty_string};

use super::avatar::{email_hash, gravatar_url};
use crate::media::{Filter, Given, Loading};

type Args = Vec<(Key, Value)>;

const HOOKS: [&str; 5] = [
    "pre_get_avatar",
    "pre_get_avatar_data",
    "get_avatar_data",
    "get_avatar_url",
    "get_avatar",
];

/// Whether an extension has a callback on any avatar filter.
pub(super) fn attached() -> bool {
    HOOKS.iter().any(|hook| has_filter(hook))
}

/// What an extension is told of a user: the ID.
pub(super) fn who_user(id: u64) -> Value {
    Value::Int(i64::try_from(id).unwrap_or(i64::MAX))
}

/// What an extension is told of an address: its hash, or nothing for none.
pub(super) fn who_email(email: &[u8]) -> Value {
    let hash = email_hash(email);
    if hash.is_empty() {
        Value::String(Vec::new())
    } else {
        Value::String(format!("{hash}@sha256.gravatar.com").into_bytes())
    }
}

/// One avatar asked for.
pub(super) struct Spec<'a> {
    pub option: &'a dyn Fn(&str) -> Option<Vec<u8>>,
    /// `$id_or_email` as an extension is told it.
    pub who: Value,
    /// The hash of the address, which itself stays in the host.
    pub hash: &'a str,
    /// The name the initials come from.
    pub name: &'a [u8],
    /// `false` for a comment type that has no avatars.
    pub has_avatars: bool,
    pub size: i64,
    /// `$default_value`, empty for the site's.
    pub default: &'a str,
    pub alt: &'a [u8],
    pub class: &'a str,
    pub extra: &'a str,
    /// `loading`, `fetchpriority` and `decoding`.
    pub loading: [Option<&'a str>; 3],
    pub force_default: bool,
    pub force_display: bool,
}

fn key(name: &str) -> Key {
    Key::String(name.as_bytes().to_vec())
}

fn get<'a>(args: &'a Args, name: &str) -> Option<&'a Value> {
    let key = key(name);
    args.iter().find(|(known, _)| *known == key).map(|(_, v)| v)
}

fn field(args: &Args, name: &str) -> Value {
    get(args, name).cloned().unwrap_or(Value::Null)
}

fn put(args: &mut Args, name: &str, value: Value) {
    let key = key(name);
    match args.iter_mut().find(|(known, _)| *known == key) {
        Some((_, known)) => *known = value,
        None => args.push((key, value)),
    }
}

fn text(value: &str) -> Value {
    Value::String(value.as_bytes().to_vec())
}

/// `wp_parse_args( $args, $defaults )`.
fn parse_args(given: Args, defaults: Args) -> Args {
    let mut args = defaults;
    for (name, value) in given {
        match args.iter_mut().find(|(known, _)| *known == name) {
            Some((_, known)) => *known = value,
            None => args.push((name, value)),
        }
    }
    args
}

fn optional(value: Option<&str>) -> Value {
    value.map_or(Value::Null, text)
}

/// `get_avatar()`'s arguments as `pre_get_avatar` is handed them.
fn arguments(spec: &Spec<'_>) -> Args {
    let rating = (spec.option)("avatar_rating").unwrap_or_default();
    let class = if spec.class.is_empty() {
        Value::Null
    } else {
        text(spec.class)
    };
    vec![
        (key("size"), Value::Int(spec.size)),
        (key("height"), Value::Int(spec.size)),
        (key("width"), Value::Int(spec.size)),
        (key("default"), text(spec.default)),
        (key("force_default"), Value::Bool(spec.force_default)),
        (key("rating"), Value::String(rating)),
        (key("scheme"), Value::Null),
        (key("alt"), Value::String(spec.alt.to_vec())),
        (key("class"), class),
        (key("force_display"), Value::Bool(spec.force_display)),
        (key("loading"), optional(spec.loading[0])),
        (key("fetchpriority"), optional(spec.loading[1])),
        (key("decoding"), optional(spec.loading[2])),
        (key("extra_attr"), text(spec.extra)),
    ]
}

/// A filter whose value is the arguments' array, with `$id_or_email`.
fn filter_args(hook: &str, args: Args, who: &Value) -> Args {
    let given = || vec![who.clone()];
    let answer = apply_filters_among_with(hook, Value::Array(args.clone()), given, Vec::new());
    answer.as_array().map(<[_]>::to_vec).unwrap_or(args)
}

/// `get_option( 'avatar_default', 'mystery' )`.
fn site_default(spec: &Spec<'_>) -> Value {
    Value::String((spec.option)("avatar_default").unwrap_or_else(|| b"mystery".to_vec()))
}

/// A size or dimension as `get_avatar_data()` reads it: `absint()` of a
/// number, else `fallback`, which a zero takes too.
fn dimension(value: Option<&Value>, fallback: i64) -> Value {
    let size = value
        .filter(|value| value.is_numeric())
        .map_or(0, |value| i64::try_from(absint(value)).unwrap_or(i64::MAX));
    Value::Int(if size == 0 { fallback } else { size })
}

/// `get_avatar_data( $id_or_email, $args )`.
fn data(spec: &Spec<'_>, given: Args) -> Args {
    let defaults = vec![
        (key("size"), Value::Int(96)),
        (key("height"), Value::Null),
        (key("width"), Value::Null),
        (key("default"), site_default(spec)),
        (key("force_default"), Value::Bool(false)),
        (
            key("rating"),
            Value::String((spec.option)("avatar_rating").unwrap_or_default()),
        ),
        (key("scheme"), Value::Null),
        (key("processed_args"), Value::Null),
        (key("extra_attr"), text("")),
    ];
    let mut args = parse_args(given, defaults);
    let size = dimension(get(&args, "size"), 96);
    put(&mut args, "size", size.clone());
    let fallback = size.to_int();
    for name in ["height", "width"] {
        let value = dimension(get(&args, name), fallback);
        put(&mut args, name, value);
    }
    if get(&args, "default").is_none_or(Value::is_empty) {
        put(&mut args, "default", site_default(spec));
    }
    let default = match field(&args, "default") {
        // A `switch` compares loosely, and true is as good as its first case.
        Value::Bool(true) => b"mm".to_vec(),
        default => default.to_php_string(),
    };
    match default.as_slice() {
        b"mm" | b"mystery" | b"mysteryman" => put(&mut args, "default", text("mm")),
        b"gravatar_default" => put(&mut args, "default", Value::Bool(false)),
        _ => {}
    }
    let forced = Value::Bool(!field(&args, "force_default").is_empty());
    put(&mut args, "force_default", forced);
    let rating = field(&args, "rating").to_php_string().to_ascii_lowercase();
    put(&mut args, "rating", Value::String(rating));
    put(&mut args, "found_avatar", Value::Bool(false));
    let args = filter_args("pre_get_avatar_data", args, &spec.who);
    if get(&args, "url").is_some_and(|url| !matches!(url, Value::Null)) {
        return filter_args("get_avatar_data", args, &spec.who);
    }
    let mut args = args;
    if !spec.has_avatars {
        put(&mut args, "url", Value::Bool(false));
        return filter_args("get_avatar_data", args, &spec.who);
    }
    put(
        &mut args,
        "found_avatar",
        Value::Bool(!is_empty_string(spec.hash.as_bytes())),
    );
    let url = gravatar_url(
        spec.hash,
        spec.name,
        field(&args, "size").to_int(),
        &field(&args, "default").to_php_string(),
        !field(&args, "force_default").is_empty(),
        &field(&args, "rating").to_php_string(),
    );
    let given = || vec![spec.who.clone(), Value::Array(args.clone())];
    let url = apply_filters_taking_any("get_avatar_url", Value::String(url), given);
    put(&mut args, "url", url);
    filter_args("get_avatar_data", args, &spec.who)
}

/// `get_avatar_url( $id_or_email, array( 'size' => $size ) )`, with
/// `force_default` where the spec has it.
pub(super) fn get_avatar_url(spec: &Spec<'_>) -> Vec<u8> {
    let mut args = vec![(key("size"), Value::Int(spec.size))];
    if spec.force_default {
        args.push((key("force_default"), Value::Bool(true)));
    }
    field(&data(spec, args), "url").to_php_string()
}

/// Whether `extra` already holds the attribute `name`, as
/// `preg_match( '/\bname\s*=/' )` says.
fn has_attribute(extra: &str, name: &str) -> bool {
    let word = |c: char| c.is_ascii_alphanumeric() || c == '_';
    extra.match_indices(name).any(|(at, _)| {
        let before = extra.get(..at).and_then(|head| head.chars().next_back());
        let after = extra.get(at + name.len()..).unwrap_or_default();
        !before.is_some_and(word) && after.trim_start().starts_with('=')
    })
}

/// `get_avatar()`'s `class`: a string or an array of them.
fn classes(class: &Value, list: &mut Vec<String>) {
    match class {
        Value::Array(entries) => {
            list.extend(
                entries
                    .iter()
                    .map(|(_, c)| String::from_utf8_lossy(&c.to_php_string()).into_owned()),
            );
        }
        class if !class.is_empty() => {
            list.push(String::from_utf8_lossy(&class.to_php_string()).into_owned());
        }
        _ => {}
    }
}

/// `apply_filters( 'get_avatar', $avatar, ... )` and the text PHP prints.
fn shown(html: Value, who: &Value, args: &Args) -> Vec<u8> {
    let given = || {
        vec![
            who.clone(),
            field(args, "size"),
            field(args, "default"),
            field(args, "alt"),
            Value::Array(args.clone()),
        ]
    };
    apply_filters_taking_any("get_avatar", html, given).to_php_string()
}

/// `get_avatar()`: empty where it returns `false`.
pub(super) fn get_avatar(spec: &Spec<'_>) -> Vec<u8> {
    avatar_with(spec, arguments(spec))
}

/// `get_avatar( ..., $args )` with the arguments `given` over those of
/// `spec`, whose size, default and alternative text are parameters of its
/// own, and what `loading` makes of an image of that size.
pub(super) fn get_avatar_given(
    spec: &Spec<'_>,
    given: Args,
    default: Value,
    loading: &Loading,
) -> Vec<u8> {
    let own = |(name, _): &(Key, Value)| !["size", "default", "alt"].map(key).contains(name);
    let defaults = arguments(spec);
    let mut args = parse_args(given.into_iter().filter(own).collect(), defaults);
    put(&mut args, "default", default);
    for side in ["height", "width"] {
        if field(&args, side).is_empty() {
            put(&mut args, side, Value::Int(spec.size));
        }
    }
    let set = |name: &str| match field(&args, name) {
        Value::Null => None,
        value => Some(value.to_php_string()),
    };
    let (lazy, priority) = (set("loading"), set("fetchpriority"));
    let made = loading.optimization(
        true,
        &Given {
            width: Some(field(&args, "width").to_int()),
            height: Some(field(&args, "height").to_int()),
            loading: lazy.as_deref(),
            fetchpriority: priority.as_deref(),
        },
        Filter::None,
    );
    let decoding = made.decoding.filter(|_| set("decoding").is_none());
    for (name, value) in [
        ("loading", made.loading),
        ("fetchpriority", made.fetchpriority),
        ("decoding", decoding),
    ] {
        if let Some(value) = value {
            put(&mut args, name, text(value));
        }
    }
    avatar_with(spec, args)
}

/// [`get_avatar`] with its arguments as they are after their defaults.
fn avatar_with(spec: &Spec<'_>, args: Args) -> Vec<u8> {
    let given = || vec![spec.who.clone(), Value::Array(args.clone())];
    let pre = apply_filters_taking_any("pre_get_avatar", Value::Null, given);
    if !matches!(pre, Value::Null) {
        return shown(pre, &spec.who, &args);
    }
    let shows = (spec.option)("show_avatars").is_some_and(|v| !is_empty_string(&v));
    if !spec.force_display && !shows {
        return Vec::new();
    }
    let mut doubled = args.clone();
    put(
        &mut doubled,
        "size",
        Value::Int(spec.size.saturating_mul(2)),
    );
    let url2x = field(&data(spec, doubled), "url");
    let args = data(spec, args);
    let url = field(&args, "url");
    if url.is_empty() {
        return Vec::new();
    }
    let size = field(&args, "size").to_int();
    let mut list = vec![
        "avatar".to_owned(),
        format!("avatar-{size}"),
        "photo".to_owned(),
    ];
    if field(&args, "found_avatar").is_empty() || !field(&args, "force_default").is_empty() {
        list.push("avatar-default".to_owned());
    }
    classes(&field(&args, "class"), &mut list);
    let mut extra =
        String::from_utf8_lossy(&field(&args, "extra_attr").to_php_string()).into_owned();
    let choices: [(&str, &[&str]); 3] = [
        ("loading", &["lazy", "eager"]),
        ("fetchpriority", &["high", "low", "auto"]),
        ("decoding", &["async", "sync", "auto"]),
    ];
    for (name, allowed) in choices {
        let value = String::from_utf8_lossy(&field(&args, name).to_php_string()).into_owned();
        if allowed.contains(&value.as_str()) && !has_attribute(&extra, name) {
            if !extra.is_empty() {
                extra.push(' ');
            }
            extra.push_str(&format!("{name}='{value}'"));
        }
    }
    let html = format!(
        "<img alt='{}' src='{}' srcset='{} 2x' class='{}' height='{}' width='{}' {extra}/>",
        esc_attr(&field(&args, "alt").to_php_string()),
        String::from_utf8_lossy(&esc_url(&url.to_php_string())),
        String::from_utf8_lossy(&esc_url(&url2x.to_php_string())),
        esc_attr(list.join(" ").as_bytes()),
        field(&args, "height").to_int(),
        field(&args, "width").to_int(),
    );
    shown(Value::String(html.into_bytes()), &spec.who, &args)
}
