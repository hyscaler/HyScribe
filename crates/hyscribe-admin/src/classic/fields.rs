// SPDX-License-Identifier: AGPL-3.0-or-later

//! The Custom Fields box, `post_custom_meta_box()`, and the row its Ajax
//! actions answer.

use hyscribe_auth::caps::is_protected_meta;
use hyscribe_kses::{esc_attr, esc_html, esc_textarea};
use hyscribe_phpser::{Maybe, Value, maybe_unserialize, strnatcasecmp};

use super::ClassicSite;
use crate::text;

const TABLE: &str = "<table id=\"list-table\">\n\t<thead>\n\t<tr>\n\t\t<th class=\"left\">Name</th>\n\t\t<th>Value</th>\n\t</tr>\n\t</thead>\n\t<tbody id='the-list' data-wp-lists='list:meta'>\n\t";
const EMPTY_TABLE: &str = "\n<table id=\"list-table\" style=\"display: none;\">\n\t<thead>\n\t<tr>\n\t\t<th class=\"left\">Name</th>\n\t\t<th>Value</th>\n\t</tr>\n\t</thead>\n\t<tbody id=\"the-list\" data-wp-lists=\"list:meta\">\n\t<tr><td></td></tr>\n\t</tbody>\n</table>";
const FORM: &str = include_str!("fields.html");

/// `_list_meta_row()` of the entry `id`: none for a protected key, or for a
/// value that is a serialized array or object.
pub fn meta_row(site: &dyn ClassicSite, (id, key, value): (u64, &[u8], &[u8])) -> Option<String> {
    if is_protected_meta(key) {
        return None;
    }
    let value = match maybe_unserialize(value) {
        Maybe::Plain(_) => value.to_vec(),
        Maybe::Value(Value::String(value)) => value,
        _ => return None,
    };
    let (delete, add) = (
        site.nonce(&format!("delete-meta_{id}")),
        site.nonce("add-meta"),
    );
    let change = site.nonce("change-meta");
    Some(format!(
        "\n\t<tr id='meta-{id}'>\n\t\t<td class='left'><label class='screen-reader-text' for='meta-{id}-key'>Key</label><input name='meta[{id}][key]' id='meta-{id}-key' type='text' size='20' value='{}' />\n\t\t<div class='submit'><input type=\"submit\" name=\"deletemeta[{id}]\" id=\"deletemeta[{id}]\" class=\"button deletemeta button-small\" value=\"Delete\" data-wp-lists=\"delete:the-list:meta-{id}::_ajax_nonce={delete}\"  />\n\t\t<input type=\"submit\" name=\"meta-{id}-submit\" id=\"meta-{id}-submit\" class=\"button updatemeta button-small\" value=\"Update\" data-wp-lists=\"add:the-list:meta-{id}::_ajax_nonce-add-meta={add}\"  /></div><input type=\"hidden\" id=\"_ajax_nonce\" name=\"_ajax_nonce\" value=\"{change}\" /></td>\n\t\t<td><label class='screen-reader-text' for='meta-{id}-value'>Value</label><textarea name='meta[{id}][value]' id='meta-{id}-value' rows='2' cols='30'>{}</textarea></td>\n\t</tr>",
        esc_attr(key),
        text(&esc_textarea(&value))
    ))
}

/// The box of the post `id`: the fields the user may edit, and the form that
/// adds one.
pub(super) fn fields_box(site: &dyn ClassicSite, id: u64) -> String {
    let entries = site.meta_entries(id);
    let mut entries = entries
        .iter()
        .filter(|(_, key, _)| !is_protected_meta(key) && site.can_meta("edit_post_meta", id, key))
        .peekable();
    let list = if entries.peek().is_some() {
        let rows: String = entries
            .filter_map(|(id, key, value)| meta_row(site, (*id, key, value)))
            .collect();
        format!("\t{TABLE}{rows}\t</tbody>\n</table>\n\t")
    } else {
        format!("\t{EMPTY_TABLE}")
    };
    let mut keys = site.meta_keys();
    keys.sort_by(|a, b| strnatcasecmp(a, b));
    let input = if keys.is_empty() {
        "<input type=\"text\" id=\"metakeyinput\" name=\"metakeyinput\" value=\"\" />\n".to_string()
    } else {
        let options: String = keys
            .iter()
            .filter(|key| !is_protected_meta(key) && site.can_meta("add_post_meta", id, key))
            .map(|key| {
                format!(
                    "\n<option value='{}'>{}</option>",
                    esc_attr(key),
                    esc_html(key)
                )
            })
            .collect();
        format!(
            "<select id=\"metakeyselect\" name=\"metakeyselect\">\n<option value=\"#NONE#\">&mdash; Select &mdash;</option>\n\t\t{options}</select>\n<input class=\"hidden\" type=\"text\" id=\"metakeyinput\" name=\"metakeyinput\" value=\"\" aria-label=\"New custom field name\" />\n<button type=\"button\" id=\"newmeta-button\" class=\"button button-small hide-if-no-js\" onclick=\"jQuery('#metakeyinput, #metakeyselect, #enternew, #cancelnew').toggleClass('hidden');jQuery('#metakeyinput, #metakeyselect').filter(':visible').trigger('focus');\">\n<span id=\"enternew\">Enter new</span>\n<span id=\"cancelnew\" class=\"hidden\">Cancel</span></button>\n"
        )
    };
    crate::list_table::fill(
        FORM,
        &[
            ("list", list),
            ("input", input),
            ("nonce", site.nonce("add-meta")),
        ],
    )
}
