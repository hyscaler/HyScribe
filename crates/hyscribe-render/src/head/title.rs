// SPDX-License-Identifier: AGPL-3.0-or-later

//! `wp_get_document_title()`: the parts the query gave, through the filters
//! `pre_get_document_title`, `document_title_separator`,
//! `document_title_parts` and `document_title`, the last among core's
//! callbacks, which escape the title the extensions' parts give too. A
//! title `pre_get_document_title` answers is printed as it is, as in PHP.

use hyscribe_kses::esc_html;
use hyscribe_model::hooks::{CoreFilter, apply_filters, apply_filters_among};
use hyscribe_phpser::{Key, Value, is_empty_string};

use crate::formatting::{CORE_SHORTCODE_TAGS, capital_p_dangit, convert_chars, wptexturize};

/// The last part of a document title.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Context {
    /// `$title['tagline']`, on the front page.
    Tagline(String),
    /// `$title['site']`, elsewhere.
    Site(String),
}

/// What `wp_get_document_title()` builds a page's title from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocumentTitle {
    /// `$title['title']`.
    pub title: String,
    /// `$title['page']`, on a page past the first.
    pub page: Option<String>,
    /// The tagline or the site's name.
    pub context: Context,
}

fn part(name: &str, text: &str) -> (Key, Value) {
    let text = Value::String(text.as_bytes().to_vec());
    (Key::String(name.as_bytes().to_vec()), text)
}

/// A core filter of `document_title` over the title as a string.
fn core(priority: i32, filter: fn(&[u8]) -> Vec<u8>) -> CoreFilter<'static> {
    let filter = move |title: Value| Value::String(filter(&title.to_php_string()));
    (priority, Box::new(filter))
}

impl DocumentTitle {
    /// `$title` as `document_title_parts` is handed it.
    fn parts(&self) -> Value {
        let mut parts = vec![part("title", &self.title)];
        parts.extend(self.page.as_deref().map(|page| part("page", page)));
        parts.push(match &self.context {
            Context::Tagline(tagline) => part("tagline", tagline),
            Context::Site(site) => part("site", site),
        });
        Value::Array(parts)
    }

    /// `wp_get_document_title()`.
    pub fn get(&self) -> Vec<u8> {
        let pre = apply_filters("pre_get_document_title", Vec::<u8>::new(), &[]);
        if !is_empty_string(&pre) {
            return pre;
        }
        let sep = apply_filters("document_title_separator", b"-".to_vec(), &[]);
        let parts = apply_filters("document_title_parts", self.parts(), &[]);
        // implode( " $sep ", array_filter( $title ) ).
        let glue = [&b" "[..], &sep, b" "].concat();
        let kept = parts.as_array().unwrap_or_default().iter();
        let kept: Vec<Vec<u8>> = kept
            .filter(|(_, part)| !part.is_empty())
            .map(|(_, part)| part.to_php_string())
            .collect();
        let core = vec![
            core(10, |title| wptexturize(title, &CORE_SHORTCODE_TAGS)),
            core(10, convert_chars),
            core(10, |title| esc_html(title).into_bytes()),
            core(11, capital_p_dangit),
        ];
        let title = Value::String(kept.join(&glue[..]));
        apply_filters_among("document_title", title, core).to_php_string()
    }
}

#[cfg(test)]
impl DocumentTitle {
    /// The title of a page with no title of its own on the site `name`.
    pub(crate) fn of_site(name: &str) -> DocumentTitle {
        DocumentTitle {
            title: String::new(),
            page: None,
            context: Context::Site(name.into()),
        }
    }
}

#[cfg(test)]
mod tests;
