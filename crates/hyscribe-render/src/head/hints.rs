// SPDX-License-Identifier: AGPL-3.0-or-later

//! `wp_resource_hints()`: the `<link>` tags that hint a browser at hosts and
//! pages the document will need: the other sites its scripts and styles come
//! from, as the extensions' `wp_resource_hints` filter leaves them.

use hyscribe_kses::{esc_attr, esc_url, esc_url_protocols, wp_parse_url};
use hyscribe_model::hooks::{apply_filters, core_removed, has_filter};
use hyscribe_phpser::{Key, Value};

/// The relation types, in the order core prints them.
const RELATIONS: [&str; 4] = ["dns-prefetch", "preconnect", "prefetch", "prerender"];

/// The attributes core prints.
const ATTRIBUTES: [&[u8]; 6] = [b"as", b"crossorigin", b"href", b"pr", b"rel", b"type"];

/// `wp_dependencies_unique_hosts()`: the host of each of `sources`, the
/// addresses of the queued scripts, then of the queued styles, once and
/// without the host of `home`, the site's own.
pub fn unique_hosts<'a>(sources: impl Iterator<Item = &'a str>, home: &[u8]) -> Vec<Vec<u8>> {
    let host = |url: &[u8]| wp_parse_url(url).and_then(|parsed| parsed.host);
    let own = host(home).unwrap_or_default();
    let mut hosts: Vec<Vec<u8>> = Vec::new();
    for found in sources.filter_map(|source| host(source.as_bytes())) {
        if found != own && !hosts.contains(&found) {
            hosts.push(found);
        }
    }
    hosts
}

/// `wp_resource_hints()`, core's callback on `hook` at a priority: `hosts`
/// are [`unique_hosts`]'s, for `dns-prefetch`. Nothing is printed once an
/// extension took the callback off.
pub fn resource_hints(hosts: &[Vec<u8>], (hook, priority): (&str, i32)) -> Vec<u8> {
    let asked = !hosts.is_empty() || has_filter("wp_resource_hints");
    if !asked || core_removed(hook, "wp_resource_hints", priority) {
        return Vec::new();
    }
    let hosts = hosts.iter().zip(0..);
    let mut hosts: Atts = hosts
        .map(|(host, at)| (Key::Int(at), Value::String(host.clone())))
        .collect();
    let mut out = Vec::new();
    for relation in RELATIONS {
        let given = Value::String(relation.as_bytes().to_vec());
        // Only `dns-prefetch`, the first, starts with the hosts.
        let urls = Value::Array(std::mem::take(&mut hosts));
        let urls = apply_filters("wp_resource_hints", urls, &[&given]);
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
