// SPDX-License-Identifier: AGPL-3.0-or-later

//! `get_search_form()`. A theme's own `searchform.php` is the theme's to
//! render (ADR 0023): the host fires the hooks before it and answers the
//! arguments the file sees.

use hyscribe_kses::{esc_attr, esc_url};
use hyscribe_model::hooks::{apply_filters, do_action};
use hyscribe_phpser::{Key, Value};

use super::tags::home_url;
use super::{Classic, Scope, Unserved};

impl Classic {
    /// `get_search_form( $args )`: the form, or the arguments a theme's
    /// `searchform.php` renders with, and whether `$args['echo']` prints it.
    pub(super) fn search_form(
        &mut self,
        scope: &Scope<'_>,
        given: Option<&Value>,
    ) -> Result<(Value, bool), Unserved> {
        let given = given.cloned().unwrap_or(Value::Array(Vec::new()));
        do_action("pre_get_search_form", &[&given]);
        // A value that is no array is the `$echo` of before 5.2.
        let (echo, given) = match given {
            Value::Array(entries) => (true, entries),
            other => (!other.is_empty(), Vec::new()),
        };
        let defaults = vec![
            (key("echo"), Value::Bool(echo)),
            (key("aria_label"), Value::String(Vec::new())),
        ];
        let parsed = Value::Array(merge(defaults.clone(), given));
        let filtered = apply_filters("search_form_args", parsed, &[]);
        let Value::Array(filtered) = filtered else {
            return Err(Unserved);
        };
        let args = Value::Array(merge(defaults, filtered));
        let echo = args.get_str("echo").is_some_and(|echo| !echo.is_empty());
        let html5 = (scope.supports)("html5/search-form");
        let format = Value::String(if html5 { b"html5" } else { b"xhtml" }.to_vec());
        let format = apply_filters("search_form_format", format, &[&args]);
        if (scope.has_template)("searchform.php") {
            return Ok((args, echo));
        }
        let label = args.get_str("aria_label").filter(|label| !label.is_empty());
        let label = label.map_or(String::new(), |label| {
            format!("aria-label=\"{}\" ", esc_attr(&label.to_php_string()))
        });
        let query = apply_filters("get_search_query", scope.request.search_query.clone(), &[]);
        let html5 = format.to_php_string() == b"html5";
        let form = markup(html5, &label, &home_url(scope.site, b"/"), &query);
        let form = Value::String(form.into_bytes());
        let result = match apply_filters("get_search_form", form.clone(), &[&args]) {
            Value::Null => form,
            result => Value::String(result.to_php_string()),
        };
        Ok((result, echo))
    }
}

/// The form `get_search_form()` prints for a theme without its own, with
/// `label` its `aria-label` attribute.
pub(crate) fn markup(html5: bool, label: &str, home: &[u8], query: &[u8]) -> String {
    let action = esc_url(home);
    let action = String::from_utf8_lossy(&action);
    let query = esc_attr(query);
    if html5 {
        format!(
            "<form role=\"search\" {label}method=\"get\" class=\"search-form\" action=\"{action}\">\n\
             \t\t\t\t<label>\n\
             \t\t\t\t\t<span class=\"screen-reader-text\">Search for:</span>\n\
             \t\t\t\t\t<input type=\"search\" class=\"search-field\" placeholder=\"Search &hellip;\" value=\"{query}\" name=\"s\" />\n\
             \t\t\t\t</label>\n\
             \t\t\t\t<input type=\"submit\" class=\"search-submit\" value=\"Search\" />\n\
             \t\t\t</form>"
        )
    } else {
        format!(
            "<form role=\"search\" {label}method=\"get\" id=\"searchform\" class=\"searchform\" action=\"{action}\">\n\
             \t\t\t\t<div>\n\
             \t\t\t\t\t<label class=\"screen-reader-text\" for=\"s\">Search for:</label>\n\
             \t\t\t\t\t<input type=\"text\" value=\"{query}\" name=\"s\" id=\"s\" />\n\
             \t\t\t\t\t<input type=\"submit\" id=\"searchsubmit\" value=\"Search\" />\n\
             \t\t\t\t</div>\n\
             \t\t\t</form>"
        )
    }
}

fn key(name: &str) -> Key {
    Key::String(name.as_bytes().to_vec())
}

/// `array_merge( $defaults, $given )` of string keyed arrays; a number key
/// is renumbered after the rest.
fn merge(mut merged: Vec<(Key, Value)>, given: Vec<(Key, Value)>) -> Vec<(Key, Value)> {
    let mut next = 0;
    for (key, value) in given {
        match key {
            Key::Int(_) => {
                merged.push((Key::Int(next), value));
                next += 1;
            }
            key => match merged.iter_mut().find(|(known, _)| *known == key) {
                Some(entry) => entry.1 = value,
                None => merged.push((key, value)),
            },
        }
    }
    merged
}
