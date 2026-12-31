// SPDX-License-Identifier: AGPL-3.0-or-later

//! `get_the_excerpt()`: a post's hand-written excerpt, or the one
//! `wp_trim_excerpt()` makes from its content.

use hyscribe_html::{TagProcessor, TextClass};
use hyscribe_kses::wp_strip_all_tags;
use hyscribe_model::Post;
use hyscribe_model::hooks::{
    CoreFilter, apply_filters, apply_filters_among_untyped, apply_filters_among_with, has_filter,
};
use hyscribe_phpser::{Value, php_trim};

use crate::autop::wpautop;
use crate::blocks::{Block, parse_blocks};
use crate::content::{get_the_content, replace_insecure_home_url};
use crate::content_tags::filter_content_tags;
use crate::core_blocks::{prepared, render};
use crate::formatting::{contains, convert_chars, wptexturize};
use crate::global::publishing;
use crate::interactivity::list;
use crate::shortcode::{shortcode_unautop, strip_shortcodes};
use crate::shortcodes::Tags;
use crate::site::{Request, Site};
use crate::template::{Renderer, replace, site_smilies};
use crate::theme::Theme;

/// The blocks whose markup an excerpt keeps (`null` is HTML between
/// blocks), and those it looks inside.
const INNER_BLOCKS: [Option<&str>; 13] = [
    None,
    Some("core/freeform"),
    Some("core/heading"),
    Some("core/html"),
    Some("core/list"),
    Some("core/list-item"),
    Some("core/media-text"),
    Some("core/paragraph"),
    Some("core/preformatted"),
    Some("core/pullquote"),
    Some("core/quote"),
    Some("core/table"),
    Some("core/verse"),
];
const WRAPPER_BLOCKS: [&str; 4] = ["core/columns", "core/column", "core/group", "core/list"];

/// `excerpt_length`'s default and `excerpt_more`'s.
const EXCERPT_LENGTH: i64 = 55;
pub(crate) const EXCERPT_MORE: &[u8] = b" [&hellip;]";

/// The callbacks the caller adds to `excerpt_length` and `excerpt_more` as
/// it asks for the excerpt, each a priority and the answer it gives. WordPress
/// adds them after the extensions are loaded, so one at a priority an
/// extension also uses runs after the extension's: the caller names the next
/// priority, where this runs core's before the extensions' of it.
#[derive(Clone, Copy, Default)]
pub(crate) struct Added<'a> {
    pub length: Option<(i32, i64)>,
    pub more: Option<(i32, &'a [u8])>,
}

/// `(int) apply_filters( 'excerpt_length', $default )` with the callbacks of
/// `added` among the extensions'.
pub(crate) fn excerpt_length(default: i64, added: Option<(i32, i64)>) -> i64 {
    // PHP_INT_MAX is later than every extension priority, including i32::MAX.
    if let Some((i32::MAX, length)) = added {
        if has_filter("excerpt_length") {
            apply_filters_among_untyped("excerpt_length", Value::Int(default), Vec::new());
        }
        return length;
    }
    let core: Vec<CoreFilter<'_>> = added
        .map(|(priority, length)| -> CoreFilter<'_> {
            (priority, Box::new(move |_| Value::Int(length)))
        })
        .into_iter()
        .collect();
    apply_filters_among_untyped("excerpt_length", Value::Int(default), core).to_int()
}

/// `apply_filters( 'excerpt_more', ' [&hellip;]' )` as `wp_trim_words()`
/// takes it: its `&hellip;` for null.
fn excerpt_more(added: Option<(i32, &[u8])>) -> Vec<u8> {
    let core: Vec<CoreFilter<'_>> = added
        .map(|(priority, more)| -> CoreFilter<'_> {
            (priority, Box::new(move |_| Value::String(more.to_vec())))
        })
        .into_iter()
        .collect();
    let more = Value::String(EXCERPT_MORE.to_vec());
    match apply_filters_among_untyped("excerpt_more", more, core) {
        Value::Null => b"&hellip;".to_vec(),
        more => more.to_php_string(),
    }
}

/// `get_the_excerpt( $post )` outside a page, as the admin's lists read it.
pub fn the_excerpt(theme: &Theme, site: &dyn Site, post: &Post) -> Vec<u8> {
    let request = Request::default();
    let mut renderer = Renderer::new(theme, site, &request);
    renderer.context.post_id = Some(post.id);
    renderer.get_the_excerpt(post)
}

impl Renderer<'_> {
    /// `get_the_excerpt()` for `post`, the loop's post.
    pub(crate) fn get_the_excerpt(&mut self, post: &Post) -> Vec<u8> {
        self.excerpt(post, &Added::default())
    }

    /// `apply_filters( 'the_excerpt', get_the_excerpt() )` for `post`, with
    /// a request's `excerpt_length` as the REST API's callback on that filter
    /// gives it at PHP_INT_MAX.
    pub(crate) fn the_excerpt_filtered(&mut self, post: &Post, length: Option<i64>) -> Vec<u8> {
        let added = Added {
            length: length.map(|length| (i32::MAX, length)),
            more: None,
        };
        let excerpt = self.excerpt(post, &added);
        let site = self.context.site;
        let tags = Tags::now();
        let all = tags.all();
        let excerpt = wptexturize(&excerpt, &all);
        let excerpt = convert_chars(&site_smilies(site, &excerpt));
        let excerpt = shortcode_unautop(&wpautop(&excerpt, true), &all);
        let excerpt = replace_insecure_home_url(site, &excerpt);
        filter_content_tags(
            site,
            &self.context.loading,
            &excerpt,
            crate::media::Filter::Other("the_excerpt"),
        )
    }

    /// `render_block_core_post_excerpt()`: the excerpt, which the block's
    /// own more link and length rule, made here for the block callback.
    pub(crate) fn post_excerpt(&mut self, block: &Block) -> Vec<u8> {
        let context = &self.context;
        let Some(post) = context.post() else {
            return Vec::new();
        };
        let name = "core/post-excerpt";
        let parsed = block.attrs.as_deref().unwrap_or_default();
        let has_more = prepared(name, parsed)
            .get_str("moreText")
            .is_some_and(|text| !text.is_empty());
        // The more link replaces `excerpt_more`, a callback at priority 10
        // added as the block renders; 101 words leave the block's length to
        // trim, its callback at the last priority.
        let added = Added {
            length: Some((i32::MAX, 101)),
            more: has_more.then_some((11, &b""[..])),
        };
        let excerpt = self.excerpt(&post, &added);
        render(&self.context, name, parsed, &excerpt).unwrap_or_default()
    }

    /// `get_the_excerpt()` with the callbacks `added` adds to `excerpt_length`
    /// and `excerpt_more`.
    pub(crate) fn excerpt(&mut self, post: &Post, added: &Added<'_>) -> Vec<u8> {
        if self.context.password_required(post) {
            return b"There is no excerpt because this is a protected post.".to_vec();
        }
        // wp_trim_excerpt()
        if !php_trim(&post.excerpt).is_empty() {
            return post.excerpt.clone();
        }
        if self.making_excerpt {
            return Vec::new();
        }
        self.making_excerpt = true;
        let content = get_the_content(self, post, Some(b""), false);
        let content = strip_shortcodes(&content, &Tags::now().all());
        let content = self.excerpt_remove_blocks(&content);
        let content = excerpt_remove_footnotes(&content);
        // Without `do_blocks()` and `wp_filter_content_tags()`, which
        // `wp_trim_excerpt()` takes off.
        let content = self.with_global(post, |renderer| {
            renderer.apply_the_content(&content, &[8, 10, 11, 20])
        });
        let content = replace(&content, b"]]>", b"]]&gt;");
        self.making_excerpt = false;
        let (length, more) = publishing(self.global(), || {
            let length = excerpt_length(EXCERPT_LENGTH, added.length);
            (length, excerpt_more(added.more))
        });
        wp_trim_words(&content, length, &more)
    }

    /// `excerpt_remove_blocks()`: the rendered blocks an excerpt can show.
    fn excerpt_remove_blocks(&mut self, content: &[u8]) -> Vec<u8> {
        if !contains(content, b"<!-- wp:") {
            return content.to_vec();
        }
        let wrappers = WRAPPER_BLOCKS.map(|name| Some(name.to_string()));
        let wrappers = filtered("excerpt_allowed_wrapper_blocks", wrappers.into());
        let inner = INNER_BLOCKS.map(|name| name.map(str::to_string));
        let names = inner.into_iter().chain(wrappers.iter().cloned()).collect();
        let allowed = filtered("excerpt_allowed_blocks", names);
        let mut out = Vec::new();
        for block in parse_blocks(content).iter().filter(|b| visible(b)) {
            if !allowed.contains(&block.name) {
                continue;
            }
            if wrappers.contains(&block.name) && !block.inner_blocks.is_empty() {
                out.extend(self.excerpt_inner_blocks(block, &allowed));
                continue;
            }
            let plain = block.inner_blocks.iter().all(|inner| {
                INNER_BLOCKS.contains(&inner.name.as_deref()) && inner.inner_blocks.is_empty()
            });
            if plain {
                out.extend(self.block(block));
            }
        }
        out
    }

    /// `_excerpt_render_inner_blocks()`.
    fn excerpt_inner_blocks(&mut self, parent: &Block, allowed: &[Option<String>]) -> Vec<u8> {
        let mut out = Vec::new();
        for block in parent.inner_blocks.iter().filter(|b| visible(b)) {
            if !allowed.contains(&block.name) {
                continue;
            }
            if block.inner_blocks.is_empty() {
                out.extend(self.block(block));
            } else {
                out.extend(self.excerpt_inner_blocks(block, allowed));
            }
        }
        out
    }
}

/// A PHP array of block names, with `null` for free text. Keep the
/// original list if the answer is malformed or too large.
fn filtered(hook: &str, names: Vec<Option<String>>) -> Vec<Option<String>> {
    if !has_filter(hook) {
        return names;
    }
    let values = names.iter().map(|name| match name {
        Some(name) => Value::String(name.as_bytes().to_vec()),
        None => Value::Null,
    });
    let answer = apply_filters(hook, Value::Array(list(values.collect())), &[]);
    block_names(&answer).unwrap_or(names)
}

fn block_names(answer: &Value) -> Option<Vec<Option<String>>> {
    let entries = answer.as_array()?;
    if entries.len() > 256 {
        return None;
    }
    let name = |(_, value): &(_, Value)| match value {
        Value::Null => Some(None),
        Value::String(bytes) => Some(Some(std::str::from_utf8(bytes).ok()?.to_string())),
        _ => None,
    };
    entries.iter().map(name).collect()
}

/// Not hidden with `metadata.blockVisibility` set to `false`.
pub(crate) fn visible(block: &Block) -> bool {
    let visibility = block
        .attrs
        .as_deref()
        .and_then(|attrs| hyscribe_phpser::lookup(attrs, "metadata"))
        .and_then(|metadata| metadata.get_str("blockVisibility"));
    visibility != Some(&Value::Bool(false))
}

/// `excerpt_remove_footnotes()`: footnote markers go, found token by token as
/// `<sup data-fn class>`, optional whitespace, `<a href id>` holding only
/// digits, optional whitespace and `</sup>`.
fn excerpt_remove_footnotes(content: &[u8]) -> Vec<u8> {
    if !contains(content, b"data-fn") {
        return content.to_vec();
    }
    let mut p = TagProcessor::new(content);
    let mut out = Vec::new();
    let mut at = 0;
    let mut reprocess = false;
    while reprocess || p.next_token() {
        reprocess = false;
        // The `<sup data-fn="..." class="...">` opening tag.
        if p.is_tag_closer()
            || p.get_tag().as_deref() != Some(b"SUP")
            || p.get_attribute(b"data-fn").is_none()
            || p.get_attribute(b"class").is_none()
        {
            continue;
        }
        let opening = p.token_start().unwrap_or_default();
        if !p.next_token() {
            break;
        }
        if !skip_whitespace(&mut p) {
            reprocess = true;
            continue;
        }
        // The `<a href="..." id="...">` opening tag, an all-digit text node
        // and `</a>`.
        if p.is_tag_closer()
            || p.get_token_name().as_deref() != Some(b"A")
            || p.get_attribute(b"href").is_none()
            || p.get_attribute(b"id").is_none()
        {
            reprocess = true;
            continue;
        }
        if !p.next_token() || p.get_token_name().as_deref() != Some(b"#text") {
            reprocess = true;
            continue;
        }
        let number = p.get_modifiable_text();
        if number.is_empty() || !number.iter().all(u8::is_ascii_digit) {
            reprocess = true;
            continue;
        }
        if !p.next_token() || p.get_token_name().as_deref() != Some(b"A") || !p.is_tag_closer() {
            reprocess = true;
            continue;
        }
        if !p.next_token() {
            break;
        }
        if !skip_whitespace(&mut p) {
            reprocess = true;
            continue;
        }
        // The `</sup>` closing tag.
        if p.get_token_name().as_deref() != Some(b"SUP") || !p.is_tag_closer() {
            reprocess = true;
            continue;
        }
        out.extend(content.get(at..opening).unwrap_or_default());
        at = p.parsed_up_to();
    }
    if at == 0 {
        return content.to_vec();
    }
    out.extend(content.get(at..).unwrap_or_default());
    out
}

/// Past a whitespace-only text node, if the token is one; `false` when it is
/// a text node of anything else.
fn skip_whitespace(p: &mut TagProcessor) -> bool {
    if p.get_token_name().as_deref() != Some(b"#text") {
        return true;
    }
    p.subdivide_text_appropriately();
    if p.text_class() != TextClass::Whitespace {
        return false;
    }
    p.next_token();
    true
}

/// `wp_trim_words( $text, $num_words, $more )` for a language that counts
/// words.
pub fn wp_trim_words(text: &[u8], num_words: i64, more: &[u8]) -> Vec<u8> {
    let stripped = wp_strip_all_tags(text, false);
    let words: Vec<&[u8]> = stripped
        .split(|b| matches!(b, b'\n' | b'\r' | b'\t' | b' '))
        .filter(|word| !word.is_empty())
        .collect();
    // A negative count splits everything, then always drops the last word.
    let kept = match usize::try_from(num_words) {
        Ok(n) => words.get(..n).filter(|_| words.len() > n),
        Err(_) => words.get(..words.len().saturating_sub(1)),
    };
    let trimmed = match kept {
        Some(kept) => [&kept.join(&b' ')[..], more].concat(),
        None => words.join(&b' '),
    };
    if !has_filter("wp_trim_words") {
        return trimmed;
    }
    let args = || {
        vec![
            Value::Int(num_words),
            Value::String(more.to_vec()),
            Value::String(text.to_vec()),
        ]
    };
    apply_filters_among_with("wp_trim_words", Value::String(trimmed), args, Vec::new())
        .to_php_string()
}

#[cfg(test)]
mod tests;
