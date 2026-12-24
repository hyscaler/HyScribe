// SPDX-License-Identifier: AGPL-3.0-or-later

//! `wp_resource_hints()`: the `<link>` tags that hint a browser at hosts and
//! pages the document will need, as the extensions' `wp_resource_hints`
//! filter leaves them.

use hyscribe_kses::{esc_attr, esc_url, esc_url_protocols, wp_parse_url};
use hyscribe_model::hooks::{apply_filters, core_removed, has_filter};
use hyscribe_phpser::{Key, Value};

/// The relation types, in the order core prints them.
const RELATIONS: [&str; 4] = ["dns-prefetch", "preconnect", "prefetch", "prerender"];

/// The attributes core prints.
const ATTRIBUTES: [&[u8]; 6] = [b"as", b"crossorigin", b"href", b"pr", b"rel", b"type"];

/// `wp_resource_hints()`. The hosts of the queued scripts and styles that
/// core lists for `dns-prefetch` are none here, as every asset of a page is
/// served from the site itself; the filter adds the rest. Nothing is printed
/// while no extension has a callback on the filter, or while one took core's
/// `wp_head` callback off.
pub(crate) fn resource_hints() -> Vec<u8> {
    if !has_filter("wp_resource_hints") || core_removed("wp_head", "wp_resource_hints", 2) {
        return Vec::new();
    }
    let mut out = Vec::new();
    for relation in RELATIONS {
        let given = Value::String(relation.as_bytes().to_vec());
        let urls = apply_filters("wp_resource_hints", Value::Array(Vec::new()), &[&given]);
        let Value::Array(urls) = urls else {
            continue;
        };
        for atts in unique(relation, urls) {
            out.extend(link(&atts));
        }
    }
    out
}

/// A link's attributes, in order.
type Atts = Vec<(Key, Value)>;

/// What the loop of `wp_resource_hints()` keeps of the filter's `urls`: each
/// distinct address once, with its attributes.
fn unique(relation: &str, urls: Atts) -> Vec<Atts> {
    let mut unique: Vec<(Vec<u8>, Atts)> = Vec::new();
    for (_, url) in urls {
        let (mut atts, url) = match url {
            Value::Array(atts) => {
                let href = atts.iter().find(|(key, _)| *key == named("href"));
                match href {
                    Some((_, href)) => {
                        let href = href.to_php_string();
                        (atts, href)
                    }
                    None => continue,
                }
            }
            Value::Object { .. } | Value::Null => continue,
            scalar => (Vec::new(), scalar.to_php_string()),
        };
        let mut url = esc_url_protocols(&url, &["http", "https"]);
        if url.is_empty() || unique.iter().any(|(seen, _)| *seen == url) {
            continue;
        }
        if relation == "preconnect" || relation == "dns-prefetch" {
            let Some(parsed) = wp_parse_url(&url) else {
                continue;
            };
            let Some(host) = parsed.host.filter(|host| !host.is_empty()) else {
                continue;
            };
            url = match parsed
                .scheme
                .filter(|scheme| relation == "preconnect" && !scheme.is_empty())
            {
                Some(scheme) => [&scheme[..], b"://", &host].concat(),
                None => [&b"//"[..], &host].concat(),
            };
        }
        set(
            &mut atts,
            "rel",
            Value::String(relation.as_bytes().to_vec()),
        );
        set(&mut atts, "href", Value::String(url.clone()));
        match unique.iter_mut().find(|(seen, _)| *seen == url) {
            Some(found) => found.1 = atts,
            None => unique.push((url, atts)),
        }
    }
    unique.into_iter().map(|(_, atts)| atts).collect()
}

/// The key of a named attribute.
fn named(name: &str) -> Key {
    Key::String(name.as_bytes().to_vec())
}

/// `$atts[ $name ] = $value`.
fn set(atts: &mut Atts, name: &str, value: Value) {
    match atts.iter_mut().find(|(key, _)| *key == named(name)) {
        Some(found) => found.1 = value,
        None => atts.push((named(name), value)),
    }
}

/// The `<link>` tag of `atts`, whose attributes are only those core
/// prints, and whose values are scalar.
fn link(atts: &[(Key, Value)]) -> Vec<u8> {
    let mut html = Vec::new();
    for (attr, value) in atts {
        if matches!(value, Value::Array(_) | Value::Object { .. } | Value::Null) {
            continue;
        }
        let value = value.to_php_string();
        match attr {
            Key::String(name) if ATTRIBUTES.contains(&&name[..]) => {
                let value = if name == b"href" {
                    esc_url(&value)
                } else {
                    esc_attr(&value).into_bytes()
                };
                html.extend_from_slice(b" ");
                html.extend_from_slice(name);
                html.extend_from_slice(b"='");
                html.extend_from_slice(&value);
                html.push(b'\'');
            }
            Key::Int(_) => {
                html.push(b' ');
                html.extend(esc_attr(&value).into_bytes());
            }
            Key::String(_) => {}
        }
    }
    let trimmed = html.strip_prefix(b" ").unwrap_or(&html);
    [&b"<link "[..], trimmed, b" />\n"].concat()
}
