// SPDX-License-Identifier: AGPL-3.0-or-later

//! A personal data export's report (`wp-admin/includes/privacy-tools.php`):
//! what the exporters gave, put in groups and items, and the HTML and JSON
//! written of them. Every value is escaped or filtered here, as it holds
//! what visitors and extensions wrote.

use std::collections::HashMap;

use hyscribe_kses::{esc_attr, esc_html, esc_url};
use hyscribe_model::hooks::{CoreFilter, apply_filters_among_with};
use hyscribe_phpser::{Key, Value, array_merge, is_empty_string, json_encode};
use hyscribe_render::formatting::sanitize_title_with_dashes;
use hyscribe_render::kses::wp_kses_data;

/// `$array[ $name ] = $value`'s entry.
fn entry(name: &str, value: Value) -> (Key, Value) {
    (Key::String(name.into()), value)
}

/// A string value.
fn text(value: &[u8]) -> Value {
    Value::String(value.to_vec())
}

/// `$datum[ $name ]` as PHP reads it as text, empty when not given.
fn field(datum: &Value, name: &str) -> Vec<u8> {
    let value = datum.get_str(name).map(Value::to_php_string);
    value.unwrap_or_default()
}

/// `$value` as an array's entries, none for any other value.
fn entries(value: Option<&Value>) -> &[(Key, Value)] {
    value.and_then(Value::as_array).unwrap_or_default()
}

/// A name and value pair of an exported item.
pub fn pair(name: &str, value: Value) -> Value {
    Value::Array(vec![
        entry("name", text(name.as_bytes())),
        entry("value", value),
    ])
}

/// The filter of the exporters.
pub const EXPORTERS: &str = "wp_privacy_personal_data_exporters";
/// The filter of the erasers.
pub const ERASERS: &str = "wp_privacy_personal_data_erasers";

/// `apply_filters( 'wp_privacy_personal_data_exporters', array() )`: core's
/// and the extensions', each its name and callback by its key.
pub fn exporters() -> Vec<(Key, Value)> {
    let exporter = |priority, key, name, callback| {
        let label = "exporter_friendly_name";
        registered(priority, key, [(label, name), ("callback", callback)])
    };
    listed(
        EXPORTERS,
        vec![
            exporter(
                1,
                "wordpress-user",
                "WordPress User",
                "wp_user_personal_data_exporter",
            ),
            exporter(
                10,
                "wordpress-comments",
                "WordPress Comments",
                "wp_comments_personal_data_exporter",
            ),
            exporter(
                10,
                "wordpress-media",
                "WordPress Media",
                "wp_media_personal_data_exporter",
            ),
        ],
    )
}

/// `apply_filters( 'wp_privacy_personal_data_erasers', array() )`.
pub fn erasers() -> Vec<(Key, Value)> {
    let comments = [
        ("eraser_friendly_name", "WordPress Comments"),
        ("callback", "wp_comments_personal_data_eraser"),
    ];
    listed(
        ERASERS,
        vec![registered(10, "wordpress-comments", comments)],
    )
}

/// Core's callback on either filter, which adds `fields` as `key`.
fn registered(
    priority: i32,
    key: &'static str,
    fields: [(&'static str, &'static str); 2],
) -> CoreFilter<'static> {
    let add = move |list: Value| {
        let fields = fields.map(|(name, value)| entry(name, text(value.as_bytes())));
        let (key, added) = entry(key, Value::Array(fields.to_vec()));
        let mut held = entries(Some(&list)).to_vec();
        match held.iter_mut().find(|(known, _)| *known == key) {
            Some((_, value)) => *value = added,
            None => held.push((key, added)),
        }
        Value::Array(held)
    };
    (priority, Box::new(add))
}

fn listed(filter: &str, core: Vec<CoreFilter<'_>>) -> Vec<(Key, Value)> {
    let list = apply_filters_among_with(filter, Value::Array(Vec::new()), Vec::new, core);
    entries(Some(&list)).to_vec()
}

/// `$list` as PHP numbers it.
pub fn list(items: Vec<Value>) -> Value {
    let numbered = (0..).map(Key::Int).zip(items);
    Value::Array(numbered.collect())
}

/// An item an exporter gives: its group's ID, label and description, its
/// own ID, and its pairs.
pub fn datum(group: [&str; 3], item_id: &str, data: Vec<Value>) -> Value {
    let [id, label, description] = group;
    Value::Array(vec![
        entry("group_id", text(id.as_bytes())),
        entry("group_label", text(label.as_bytes())),
        entry("group_description", text(description.as_bytes())),
        entry("item_id", text(item_id.as_bytes())),
        entry("data", list(data)),
    ])
}

/// A group while the raw data is put in order.
#[derive(Default)]
struct Group {
    label: Vec<u8>,
    description: Vec<u8>,
    /// The items' keys in the order they were first given.
    order: Vec<Key>,
    items: HashMap<Key, Vec<(Key, Value)>>,
}

impl Group {
    /// The pairs of `datum` put with its item's.
    fn add(&mut self, datum: &Value) {
        let item = Key::from_php_string(field(datum, "item_id"));
        let order = &mut self.order;
        let held = self.items.entry(item.clone()).or_insert_with(|| {
            order.push(item);
            Vec::new()
        });
        let given = entries(datum.get_str("data")).to_vec();
        *held = array_merge(given, std::mem::take(held));
    }
}

/// `_export_data_grouped` of `_export_data_raw`: the items by group, each
/// group labelled and described by its first item, and an item given again
/// with its later pairs before its earlier ones.
pub fn grouped(raw: &Value) -> Value {
    let mut order: Vec<Key> = Vec::new();
    let mut groups: HashMap<Key, Group> = HashMap::new();
    for (_, datum) in entries(Some(raw)) {
        let key = Key::from_php_string(field(datum, "group_id"));
        let group = groups.entry(key.clone()).or_insert_with(|| {
            order.push(key);
            let description = field(datum, "group_description");
            Group {
                label: field(datum, "group_label"),
                description: match is_empty_string(&description) {
                    true => Vec::new(),
                    false => description,
                },
                ..Group::default()
            }
        });
        group.add(datum);
    }
    let groups = order.into_iter().map(|key| {
        let mut group = groups.remove(&key).unwrap_or_default();
        let items = std::mem::take(&mut group.order).into_iter();
        let items = items.map(|item| {
            let pairs = group.items.remove(&item).unwrap_or_default();
            (item, Value::Array(pairs))
        });
        let items = items.collect();
        let value = Value::Array(vec![
            entry("group_label", Value::String(group.label)),
            entry("group_description", Value::String(group.description)),
            entry("items", Value::Array(items)),
        ]);
        (key, value)
    });
    Value::Array(groups.collect())
}

/// What the report's first group says of it.
pub struct About<'a> {
    /// The request's address.
    pub email: &'a [u8],
    /// `get_bloginfo( 'name' )`.
    pub name: &'a [u8],
    /// `get_bloginfo( 'url' )`.
    pub url: &'a [u8],
    /// `current_time( 'mysql' )`.
    pub time: &'a str,
}

/// `$groups` with the report's own `about` group first.
fn with_about(about: &About, groups: &Value) -> Vec<(Key, Value)> {
    let own = Value::Array(vec![
        entry("group_label", text(b"About")),
        entry("group_description", text(b"Overview of export report.")),
        entry(
            "items",
            Value::Array(vec![entry(
                "about-1",
                list(vec![
                    pair("Report generated for", text(about.email)),
                    pair("For site", text(about.name)),
                    pair("At URL", text(about.url)),
                    pair("On", text(about.time.as_bytes())),
                ]),
            )]),
        ),
    ]);
    array_merge(vec![entry("about", own)], entries(Some(groups)).to_vec())
}

/// ` <span class="count">(n)</span>` of more than one item.
fn count(items: &[(Key, Value)]) -> String {
    match items.len() {
        0 | 1 => String::new(),
        n => format!(" <span class=\"count\">({n})</span>"),
    }
}

/// `sanitize_title_with_dashes( $label . '-' . $group_id )`, escaped.
fn anchor(id: &Key, label: &[u8]) -> String {
    let name = [label, b"-", &id.to_php_string()].concat();
    esc_attr(&sanitize_title_with_dashes(&name, false))
}

/// A pair's value as the report shows it: a link when it looks like one,
/// and only the tags a comment may have.
fn shown(value: &[u8]) -> String {
    let link =
        !value.contains(&b' ') && (value.starts_with(b"http://") || value.starts_with(b"https://"));
    let html = if link {
        let url = String::from_utf8_lossy(&esc_url(value)).into_owned();
        wp_kses_data(format!("<a href=\"{url}\">{}</a>", esc_html(value)).as_bytes())
    } else {
        wp_kses_data(value)
    };
    String::from_utf8_lossy(&html).into_owned()
}

/// `wp_privacy_generate_personal_data_export_group_html()`, with the way
/// back to the top when the report has `more` groups.
fn group_html(id: &Key, group: &Value, more: bool) -> String {
    let label = field(group, "group_label");
    let items = entries(group.get_str("items"));
    let mut html = format!(
        "<h2 id=\"{}\">{}{}</h2>",
        anchor(id, &label),
        esc_html(&label),
        count(items)
    );
    let description = field(group, "group_description");
    if !description.is_empty() {
        html.push_str(&format!("<p>{}</p>", esc_html(&description)));
    }
    html.push_str("<div>");
    for (_, pairs) in items {
        html.push_str("<table><tbody>");
        for (_, pair) in entries(Some(pairs)) {
            html.push_str(&format!(
                "<tr><th>{}</th><td>{}</td></tr>",
                esc_html(&field(pair, "name")),
                shown(&field(pair, "value"))
            ));
        }
        html.push_str("</tbody></table>");
    }
    if more {
        html.push_str("<div class=\"return-to-top\"><a href=\"#top\"><span aria-hidden=\"true\">&uarr; </span> Go to top</a></div>");
    }
    html.push_str("</div>");
    html
}

/// The report's styles.
const STYLE: &str = "body { color: black; font-family: Arial, sans-serif; font-size: 11pt; margin: 15px auto; width: 860px; }table { background: #f0f0f0; border: 1px solid #ddd; margin-bottom: 20px; width: 100%; }th { padding: 5px; text-align: left; width: 20%; }td { padding: 5px; }tr:nth-child(odd) { background-color: #fafafa; }.return-to-top { text-align: right; }";

/// The export's two files.
pub struct Report {
    /// `index.html`.
    pub html: String,
    /// `export.json`.
    pub json: Vec<u8>,
}

/// `wp_privacy_generate_personal_data_export_file()`'s report of the
/// grouped data `groups`; none when it cannot be written as JSON.
pub fn report(about: &About, groups: &Value) -> Option<Report> {
    let groups = with_about(about, groups);
    let title = format!(
        "Personal Data Export for {}",
        String::from_utf8_lossy(about.email)
    );
    let more = groups.len() > 1;
    let mut html = format!(
        "<!DOCTYPE html>\n<html>\n<head>\n<meta http-equiv='Content-Type' content='text/html; charset=UTF-8' />\n<style>{STYLE}</style><title>{}</title></head>\n<body>\n<h1 id=\"top\">Personal Data Export</h1>",
        esc_html(title.as_bytes())
    );
    if more {
        html.push_str("<div id=\"table_of_contents\"><h2>Table of Contents</h2><ul>");
        for (id, group) in &groups {
            let label = field(group, "group_label");
            html.push_str(&format!(
                "<li><a href=\"#{}\">{}{}</a></li>",
                anchor(id, &label),
                esc_html(&label),
                count(entries(group.get_str("items")))
            ));
        }
        html.push_str("</ul></div>");
    }
    for (id, group) in &groups {
        html.push_str(&group_html(id, group, more));
    }
    html.push_str("</body>\n</html>\n");
    let json = json_encode(&Value::Array(groups))?;
    let json = [b"{\"", title.as_bytes(), b"\":", &json, b"}"].concat();
    Some(Report { html, json })
}

#[cfg(test)]
mod tests;
