// SPDX-License-Identifier: AGPL-3.0-or-later

//! `wp_kses()`, ported from WordPress 7.2's `wp-includes/kses.php`, and
//! `wp_kses_post()` over the exported `wp_kses_allowed_html( 'post' )`.
//! WordPress 7.2 runs the HTML API sanitizer of [`sanitize`] unless the
//! `wp_kses_force_legacy_parser` filter returns true (core's own callback,
//! `__return_false`, says it does not); the legacy parser runs the default
//! `pre_kses` filters (`wp_pre_kses_less_than()` and
//! `wp_pre_kses_block_attributes()`).
//!
//! WordPress filters comments and invalid declarations again until they
//! stop changing. The port caps that recursion with a depth limit and a
//! work budget, and drops a token that runs out of either, so that no input
//! can make it unbounded.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::LazyLock;

use hyscribe_html::{Attribute, TagProcessor, decode_attribute, escape};
use hyscribe_kses::{
    ALLOWED_PROTOCOLS, esc_attr, esc_html, safecss_filter_attr, sanitize_key, url_host, url_scheme,
    wp_kses_bad_protocol, wp_kses_no_null_keep_slash_zero, wp_kses_normalize_entities,
};
use hyscribe_model::hooks::{CoreFilter, apply_filters, apply_filters_among_untyped, core_removed};
use hyscribe_phpser::{Key, Value, is_empty_string, json_decode, json_encode, php_trim};

use crate::blocks::{Block, is_pcre_space, parse_blocks, serialize_blocks};
use crate::formatting::{Next, find};
use crate::template::replace;

mod sanitize;

/// Nested comments and declarations deeper than this are dropped.
const MAX_DEPTH: usize = 8;

/// Arrays of block attributes nested deeper than this, counted across the
/// block attribute strings they sit in, are dropped with what they hold:
/// one JSON document's own limit, as a budget for every level together,
/// so that no input recurses past a worker's stack.
const MAX_NESTING: usize = 512;

/// Bytes of repeated filtering allowed for an input of `len` bytes.
fn budget(len: usize) -> usize {
    len.saturating_mul(16) + 4096
}

/// `wp_kses_uri_attributes()`.
const URI_ATTRIBUTES: [&[u8]; 17] = [
    b"action",
    b"archive",
    b"background",
    b"cite",
    b"classid",
    b"codebase",
    b"data",
    b"formaction",
    b"href",
    b"icon",
    b"longdesc",
    b"manifest",
    b"poster",
    b"profile",
    b"src",
    b"usemap",
    b"xmlns",
];

static POST: LazyLock<AllowedHtml> = LazyLock::new(|| {
    AllowedHtml::from_json(include_bytes!(
        "../../../wordpress/wp-includes/kses-post.json"
    ))
});

static DATA: LazyLock<AllowedHtml> = LazyLock::new(|| {
    AllowedHtml::from_json(include_bytes!(
        "../../../wordpress/wp-includes/kses-data.json"
    ))
});

/// `wp_kses_allowed_html( 'pre_user_description' )`: `$allowedtags` with
/// `rel` and `target` on links.
static USER_DESCRIPTION: LazyLock<AllowedHtml> = LazyLock::new(|| {
    let mut allowed = AllowedHtml::from_json(include_bytes!(
        "../../../wordpress/wp-includes/kses-data.json"
    ));
    let link = allowed.0.entry(b"a".to_vec()).or_default();
    link.insert(b"rel".to_vec(), Rules::ANY);
    link.insert(b"target".to_vec(), Rules::ANY);
    allowed
});

/// `pre_comment_content`'s list: `$allowedtags`, and `class` on `span`
/// from `_wp_kses_allow_note_mention_span()`.
static COMMENT: LazyLock<AllowedHtml> = LazyLock::new(|| {
    let mut tags = AllowedHtml::from_json(include_bytes!(
        "../../../wordpress/wp-includes/kses-data.json"
    ));
    let span = tags.0.entry(b"span".to_vec()).or_default();
    span.insert(b"class".to_vec(), Rules::ANY);
    tags
});

/// `wp_kses_allowed_html( $context )`: the tags and attributes `$context`
/// allows, as PHP's array, through the `wp_kses_allowed_html` filter. An
/// array is taken as the list itself (`explicit`); `post` gains `form` when
/// a filter allows `input` or `select` without it.
pub fn wp_kses_allowed_html(context: &Value) -> Value {
    let filter = |tags: Value, context: &[u8]| {
        let context = context.to_vec();
        apply_filters("wp_kses_allowed_html", tags, &[&context])
    };
    if let Value::Array(_) = context {
        return filter(context.clone(), b"explicit");
    }
    let name = match context {
        Value::Bool(true) => b"post".to_vec(),
        other => other.to_php_string(),
    };
    let name = name.as_slice();
    let list = |json: &[u8]| json_decode(json).unwrap_or(Value::Array(Vec::new()));
    let post = || {
        list(include_bytes!(
            "../../../wordpress/wp-includes/kses-post.json"
        ))
    };
    let data = || {
        list(include_bytes!(
            "../../../wordpress/wp-includes/kses-data.json"
        ))
    };
    match name {
        b"post" => {
            let tags = filter(post(), name);
            let has = |tags: &Value, tag: &str| matches!(lookup(tags, tag), Some(value) if *value != Value::Null);
            if has(&tags, "form") || !(has(&tags, "input") || has(&tags, "select")) {
                return tags;
            }
            let form = [
                "action",
                "accept",
                "accept-charset",
                "enctype",
                "method",
                "name",
                "target",
            ];
            let form = form.map(|attribute| (Key::String(attribute.into()), Value::Bool(true)));
            let mut entries = post().as_array().unwrap_or_default().to_vec();
            entries.push((Key::String("form".into()), Value::Array(form.to_vec())));
            filter(Value::Array(entries), name)
        }
        b"user_description" | b"pre_term_description" | b"pre_user_description" => {
            let attributes = ["rel", "target"]
                .map(|attribute| (Key::String(attribute.into()), Value::Bool(true)));
            let entries = data();
            let entries = entries.as_array().unwrap_or_default().iter();
            let entries = entries.map(|(key, value)| match key.to_php_string() == b"a" {
                true => {
                    let own = value.as_array().unwrap_or_default().iter().cloned();
                    (
                        key.clone(),
                        Value::Array(own.chain(attributes.clone()).collect()),
                    )
                }
                false => (key.clone(), value.clone()),
            });
            filter(Value::Array(entries.collect()), name)
        }
        b"strip" => filter(Value::Array(Vec::new()), name),
        b"entities" => {
            let names = hyscribe_kses::ENTITY_NAMES.iter().enumerate();
            let names = names.map(|(at, entity)| {
                (
                    Key::Int(at as i64),
                    Value::String(entity.as_bytes().to_vec()),
                )
            });
            filter(Value::Array(names.collect()), name)
        }
        _ => filter(data(), name),
    }
}

/// `$array[ $key ]` of a PHP array.
fn lookup<'a>(array: &'a Value, key: &str) -> Option<&'a Value> {
    let mut entries = array.as_array().unwrap_or_default().iter();
    let found = entries.find(|(own, _)| own.to_php_string() == key.as_bytes());
    found.map(|(_, value)| value)
}

/// A limit in an `$allowed_html` attribute entry.
enum Check {
    /// `'required' => true`: the tag goes without this attribute.
    Required,
    Valueless(Vec<u8>),
    Values(Vec<Vec<u8>>),
    /// `'value_callback' => '_wp_kses_allow_pdf_objects'`.
    PdfObject,
    /// A limit no core list uses, not ported: it rejects the attribute.
    Unported,
}

/// One attribute's entry in an `$allowed_html` element.
struct Rules {
    checks: Vec<Check>,
    /// Set and not `''`: `null` and `''` allow nothing.
    usable: bool,
    /// Not `null`: `isset()`.
    isset: bool,
    /// Not PHP-empty: `! empty()`.
    truthy: bool,
    /// Truthy and not an array: any value goes.
    any_value: bool,
    /// An array with a limit other than `required` and `valueless`, which
    /// restricts the value itself.
    restricts: bool,
}

impl Rules {
    /// `true`.
    const ANY: Rules = Rules {
        checks: Vec::new(),
        usable: true,
        isset: true,
        truthy: true,
        any_value: true,
        restricts: false,
    };

    /// `'required' => true`.
    fn required(&self) -> bool {
        self.checks.iter().any(|c| matches!(c, Check::Required))
    }
}

/// An element's allowed attributes.
type Attributes = BTreeMap<Vec<u8>, Rules>;

/// An `$allowed_html` array: tag names, each with its allowed attributes.
pub(crate) struct AllowedHtml(BTreeMap<Vec<u8>, Attributes>);

/// `isset( wp_kses_allowed_html( 'post' )[ $tag ] )`.
pub(crate) fn post_allows(tag: &[u8]) -> bool {
    POST.0.contains_key(tag)
}

impl AllowedHtml {
    /// Anything but a JSON object of tags allows nothing.
    pub(crate) fn from_json(json: &[u8]) -> AllowedHtml {
        let Some(Value::Array(tags)) = json_decode(json) else {
            return AllowedHtml(BTreeMap::new());
        };
        let attributes = |spec: Value| match spec {
            Value::Array(attributes) => attributes
                .into_iter()
                .map(|(name, spec)| (name.to_php_string(), rules(spec)))
                .collect(),
            _ => BTreeMap::new(),
        };
        AllowedHtml(
            tags.into_iter()
                .map(|(tag, spec)| (tag.to_php_string(), attributes(spec)))
                .collect(),
        )
    }
}

/// One attribute entry.
fn rules(spec: Value) -> Rules {
    let restricts = matches!(&spec, Value::Array(limits) if limits.iter().any(|(name, _)| {
        !matches!(name.to_php_string().to_ascii_lowercase().as_slice(), b"required" | b"valueless")
    }));
    let blank = spec == Value::String(Vec::new());
    Rules {
        any_value: !matches!(spec, Value::Array(_)) && !spec.is_empty(),
        usable: spec != Value::Null && !blank,
        isset: spec != Value::Null,
        truthy: !spec.is_empty(),
        restricts,
        checks: checks(spec),
    }
}

/// The limits of one attribute entry; `true` has none.
fn checks(spec: Value) -> Vec<Check> {
    let Value::Array(limits) = spec else {
        return Vec::new();
    };
    limits
        .into_iter()
        .filter_map(|(name, limit)| {
            let name = name.to_php_string();
            // `wp_kses_attr()` looks `required` up exactly; the other
            // limits match any case.
            if name == b"required" {
                return (limit == Value::Bool(true)).then_some(Check::Required);
            }
            Some(match (name.to_ascii_lowercase().as_slice(), limit) {
                (b"required", _) => return None,
                (b"valueless", Value::String(expected)) => {
                    Check::Valueless(expected.to_ascii_lowercase())
                }
                (b"values", Value::Array(values)) => Check::Values(
                    values
                        .into_iter()
                        .filter_map(|(_, value)| value.as_bytes().map(<[u8]>::to_vec))
                        .collect(),
                ),
                (b"value_callback", Value::String(callback))
                    if callback == b"_wp_kses_allow_pdf_objects" =>
                {
                    Check::PdfObject
                }
                _ => Check::Unported,
            })
        })
        .collect()
}

/// The tags `_get_plugin_data_markup_translate()` keeps in a plugin's name
/// (`$allowed_tags_in_links`), and with links in its other headers.
static PLUGIN_NAME: LazyLock<AllowedHtml> = LazyLock::new(|| {
    AllowedHtml::from_json(
        br#"{"abbr":{"title":true},"acronym":{"title":true},"code":true,"em":true,"strong":true}"#,
    )
});
static PLUGIN_TEXT: LazyLock<AllowedHtml> = LazyLock::new(|| {
    AllowedHtml::from_json(
        br#"{"abbr":{"title":true},"acronym":{"title":true},"code":true,"em":true,"strong":true,"a":{"href":true,"title":true}}"#,
    )
});

/// A plugin header as `_get_plugin_data_markup_translate()` sanitizes it:
/// its name without links, its description, author or version with them.
pub fn wp_kses_plugin_data(content: &[u8], links: bool) -> Vec<u8> {
    let allowed = if links { &PLUGIN_TEXT } else { &PLUGIN_NAME };
    wp_kses(content, allowed, b"")
}

/// What an extension without `[admin] scripts` may print on an hs-admin
/// screen (ADR 0032's 2026-12-31 amendment): the post list, with the fields
/// of a settings form and its own styles, so its forms keep working.
static ADMIN: LazyLock<AllowedHtml> = LazyLock::new(|| {
    let mut allowed = AllowedHtml::from_json(include_bytes!(
        "../../../wordpress/wp-includes/kses-post.json"
    ));
    let fields = AllowedHtml::from_json(
        br#"{
            "form": {"action": true, "method": true, "name": true, "id": true, "class": true, "enctype": true, "novalidate": true, "autocomplete": true},
            "input": {"type": true, "name": true, "value": true, "id": true, "class": true, "checked": true, "disabled": true, "readonly": true, "required": true, "placeholder": true, "size": true, "maxlength": true, "min": true, "max": true, "step": true, "pattern": true, "list": true, "autocomplete": true, "multiple": true, "accept": true, "form": true, "style": true, "title": true, "aria-describedby": true, "aria-label": true, "role": true},
            "select": {"name": true, "id": true, "class": true, "multiple": true, "disabled": true, "required": true, "size": true, "form": true, "style": true, "aria-describedby": true, "aria-label": true},
            "option": {"value": true, "selected": true, "disabled": true, "label": true, "class": true},
            "optgroup": {"label": true, "disabled": true, "class": true},
            "datalist": {"id": true},
            "style": {"id": true, "media": true},
            "link": {"rel": {"values": ["stylesheet"]}, "href": true, "id": true, "media": true}
        }"#,
    );
    for (tag, attributes) in fields.0 {
        allowed.0.entry(tag).or_default().extend(attributes);
    }
    allowed
});

/// An extension's markup on an hs-admin screen when it may not run script
/// there: [`ADMIN`]'s tags, no script and no event handlers.
pub fn wp_kses_admin(content: &[u8]) -> Vec<u8> {
    wp_kses(content, &ADMIN, b"")
}

/// `wp_kses_post( $data )`. `upload_host` is the host of `wp_upload_dir()`'s
/// URL, with `:port` where it has one: embedded PDFs must come from there.
pub fn wp_kses_post(content: &[u8], upload_host: &[u8]) -> Vec<u8> {
    wp_kses(content, &POST, upload_host)
}

/// `_wp_filter_post_meta_footnotes()`, which `sanitize_meta()` applies to the
/// footnotes a user without `unfiltered_html` writes: each footnote with a
/// content and an ID kept, its ID a key and its content as kses leaves it, as
/// JSON. `None` for a content that is an array, which PHP stops at.
pub fn wp_filter_post_meta_footnotes(footnotes: &[u8], upload_host: &[u8]) -> Option<Vec<u8>> {
    let Some(Value::Array(decoded)) = json_decode(footnotes) else {
        return Some(Vec::new());
    };
    let key = |name: &str| Key::String(name.as_bytes().to_vec());
    let mut kept = Vec::new();
    for (_, footnote) in &decoded {
        let given = |name| footnote.get_str(name).filter(|value| !value.is_empty());
        let (Some(content), Some(id)) = (given("content"), given("id")) else {
            continue;
        };
        if content.as_array().is_some() {
            return None;
        }
        // `sanitize_key()` makes nothing of an array.
        let id = match id {
            Value::Array(_) => String::new(),
            id => sanitize_key(&id.to_php_string()),
        };
        let content = wp_kses_post(&content.to_php_string(), upload_host);
        let footnote = vec![
            (key("id"), Value::String(id.into_bytes())),
            (key("content"), Value::String(content)),
        ];
        kept.push((Key::Int(kept.len() as i64), Value::Array(footnote)));
    }
    // Valid UTF-8 all through, as the footnotes decoded.
    Some(json_encode(&Value::Array(kept)).unwrap_or_default())
}

/// `wp_kses( $data, $allowed_html )` of a list given as a JSON object of
/// tags, each an object of its attributes, as `wp_json_encode()` writes it.
pub fn wp_kses_json(content: &[u8], allowed: &[u8], upload_host: &[u8]) -> Vec<u8> {
    wp_kses(content, &AllowedHtml::from_json(allowed), upload_host)
}

/// The most lists [`AllowedLists`] keeps, and the longest it keeps (bytes).
const KEPT_LISTS: usize = 4;
const KEPT_LIST_BYTES: usize = 64 * 1024;

/// The lists `wp_kses_json()` parsed for one request, so a page that
/// sanitizes many strings against the same list parses it once. A list is
/// found only by its whole text, never by a hash of it, so a changed list
/// cannot be taken for another and let through markup its caller forbids.
/// Four lists at most, none longer than 64 KiB, the oldest dropped first;
/// made with a request's state and dropped with it.
#[derive(Default)]
pub struct AllowedLists(std::sync::Mutex<Vec<(Vec<u8>, std::sync::Arc<AllowedHtml>)>>);

impl AllowedLists {
    /// The list `json` spells, parsed now only if it is not held.
    fn get(&self, json: &[u8]) -> std::sync::Arc<AllowedHtml> {
        let mut held = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((_, list)) = held.iter().find(|(text, _)| text == json) {
            return list.clone();
        }
        let list = std::sync::Arc::new(AllowedHtml::from_json(json));
        if json.len() <= KEPT_LIST_BYTES {
            if held.len() == KEPT_LISTS {
                held.remove(0);
            }
            held.push((json.to_vec(), list.clone()));
        }
        list
    }
}

/// [`wp_kses_json`] with the lists of the request kept in `lists`.
pub fn wp_kses_json_kept(
    content: &[u8],
    allowed: &[u8],
    upload_host: &[u8],
    lists: &AllowedLists,
) -> Vec<u8> {
    wp_kses(content, &lists.get(allowed), upload_host)
}

/// `wp_kses_data( $data )`: only the tags of `$allowedtags`.
pub fn wp_kses_data(content: &[u8]) -> Vec<u8> {
    wp_kses(content, &DATA, b"")
}

/// `wp_kses( $data, 'pre_user_description' )`, as a user's biography is
/// saved.
pub fn wp_kses_user_description(content: &[u8]) -> Vec<u8> {
    wp_kses(content, &USER_DESCRIPTION, b"")
}

/// `wp_kses( $content, array() )`: no tags at all.
pub fn wp_kses_no_tags(content: &[u8]) -> Vec<u8> {
    wp_kses(content, &AllowedHtml(BTreeMap::new()), b"")
}

/// `wp_kses( $content, 'pre_comment_content' )`, as `wp_filter_kses()`
/// filters a comment's content.
pub fn wp_kses_comment(content: &[u8]) -> Vec<u8> {
    wp_kses(content, &COMMENT, b"")
}

/// `wp_rel_ugc()` on unslashed text, on a site whose `home_url()` is
/// `home`: `rel="nofollow ugc"` on each `<a ...>` written on one line,
/// `rel="ugc"` on internal links, added to any `rel` the link has.
pub fn wp_rel_ugc(text: &[u8], home: &[u8]) -> Vec<u8> {
    let home = url_host(home).map(|host| host.to_ascii_lowercase());
    let mut out = Vec::with_capacity(text.len());
    let (mut at, mut from) = (0, 0);
    while let Some(start) = text
        .get(from..)
        .and_then(|rest| rest.windows(3).position(|w| w.eq_ignore_ascii_case(b"<a ")))
        .map(|i| from + i)
    {
        // `|<a (.+?)>|i`: a byte, then the first `>` or newline after it.
        let body = start + 3;
        let stop = text
            .get(body + 1..)
            .and_then(|rest| rest.iter().position(|&b| b == b'>' || b == b'\n'))
            .map(|i| body + 1 + i);
        match (text.get(body), stop) {
            (Some(b'\n'), _) => from = body,
            // Nothing later can match either.
            (_, None) => from = text.len(),
            (_, Some(end)) if text.get(end) == Some(&b'>') => {
                out.extend_from_slice(text.get(at..start).unwrap_or_default());
                let attributes = text.get(body..end).unwrap_or_default();
                out.extend(rel_ugc_link(attributes, home.as_deref()));
                at = end + 1;
                from = at;
            }
            (_, Some(newline)) => from = newline,
        }
    }
    out.extend_from_slice(text.get(at..).unwrap_or_default());
    out
}

/// `wp_rel_callback()` with `nofollow ugc`, for one link's attributes.
fn rel_ugc_link(attributes: &[u8], home: Option<&[u8]>) -> Vec<u8> {
    let hair = wp_kses_hair(attributes);
    let internal = hair
        .iter()
        .find(|attribute| attribute.name == b"href")
        .is_some_and(|href| is_internal_link(&href.value, home));
    let mut rel: Vec<&[u8]> = if internal {
        vec![b"ugc"]
    } else {
        vec![b"nofollow", b"ugc"]
    };
    let mut text = attributes.to_vec();
    if let Some(old) = hair.iter().find(|attribute| attribute.name == b"rel") {
        let mut parts: Vec<&[u8]> = Vec::new();
        for part in old.value.split(|&b| b == b' ').map(php_trim).chain(rel) {
            if !parts.contains(&part) {
                parts.push(part);
            }
        }
        rel = parts;
        let mut html = Vec::new();
        for attribute in hair.iter().filter(|attribute| attribute.name != b"rel") {
            html.extend_from_slice(&attribute.name);
            if !attribute.valueless {
                html.extend_from_slice(b"=\"");
                html.extend_from_slice(esc_attr(&attribute.value).as_bytes());
                html.push(b'"');
            }
            html.push(b' ');
        }
        text = php_trim(&html).to_vec();
    }
    let rel = esc_attr(&rel.join(&b' '));
    [&b"<a "[..], &text, b" rel=\"", rel.as_bytes(), b"\">"].concat()
}

/// `wp_is_internal_link()`: a protocol and the home URL's host. Callers'
/// links have an allowed protocol or none, kses or the URL pattern saw to it.
pub(crate) fn is_internal_link(link: &[u8], home: Option<&[u8]>) -> bool {
    let link = link.to_ascii_lowercase();
    url_scheme(&link).is_some() && url_host(&link).is_some_and(|host| Some(&host[..]) == home)
}

/// `wp_kses( $content, $allowed_html )` with the default protocols.
pub(crate) fn wp_kses(content: &[u8], allowed: &AllowedHtml, upload_host: &[u8]) -> Vec<u8> {
    if force_legacy_parser() {
        wp_kses_legacy(content, allowed, upload_host)
    } else {
        sanitize::wp_sanitize_html_kses(content, allowed, upload_host, 0, 0)
    }
}

/// Whether `apply_filters( 'wp_kses_force_legacy_parser', true )` is
/// truthy, as `wp_kses()` asks: core's `__return_false` at 10 from
/// `default-filters.php`, then an answer of any type.
fn force_legacy_parser() -> bool {
    const HOOK: &str = "wp_kses_force_legacy_parser";
    let mut core: Vec<CoreFilter<'_>> = Vec::new();
    if !core_removed(HOOK, "__return_false", 10) {
        core.push((10, Box::new(|_| Value::Bool(false))));
    }
    !apply_filters_among_untyped(HOOK, Value::Bool(true), core).is_empty()
}

/// `wp_kses()` with the legacy parser.
fn wp_kses_legacy(content: &[u8], allowed: &AllowedHtml, upload_host: &[u8]) -> Vec<u8> {
    Kses {
        allowed,
        upload_host,
        budget: budget(content.len()),
    }
    .kses(content, true, 0)
}

struct Kses<'a> {
    allowed: &'a AllowedHtml,
    upload_host: &'a [u8],
    budget: usize,
}

impl Kses<'_> {
    /// One `wp_kses()` call. `blocks` is false inside `filter_block_content()`,
    /// which unhooks `wp_pre_kses_block_attributes()` while it runs.
    fn kses(&mut self, content: &[u8], blocks: bool, depth: usize) -> Vec<u8> {
        let content = wp_kses_normalize_entities(&wp_kses_no_null_keep_slash_zero(content));
        let content = wp_pre_kses_less_than(&content);
        let content = if blocks {
            self.filter_block_content(&content, depth)
        } else {
            content
        };
        self.split(&content, blocks, depth)
    }

    /// `wp_kses_split()`: every comment, declaration and tag-like span goes
    /// through `wp_kses_split2()`, the text between them stays.
    fn split(&mut self, content: &[u8], blocks: bool, depth: usize) -> Vec<u8> {
        let mut out = Vec::with_capacity(content.len());
        let mut closers = Next::new(content, b"-->");
        let mut newlines = Next::new(content, b"\n");
        let mut at = 0;
        while let Some(start) = content
            .get(at..)
            .and_then(|rest| rest.iter().position(|&b| b == b'<' || b == b'>'))
            .map(|i| at + i)
        {
            out.extend_from_slice(content.get(at..start).unwrap_or_default());
            let end = token_end(content, start, &mut closers, &mut newlines);
            let token = content.get(start..end).unwrap_or_default();
            out.extend(self.split2(token, blocks, depth));
            at = end;
        }
        out.extend_from_slice(content.get(at..).unwrap_or_default());
        out
    }

    /// `wp_kses_split2()`.
    fn split2(&mut self, token: &[u8], blocks: bool, depth: usize) -> Vec<u8> {
        // wp_kses_stripslashes()
        let token = replace(token, b"\\\"", b"\"");
        if token.first() != Some(&b'<') {
            return b"&gt;".to_vec();
        }
        if let Some(opener) = invalid_markup(&token) {
            let inner = token.get(2..token.len() - 1).unwrap_or_default();
            return match self.refilter(inner, blocks, depth) {
                Some(inner) => [&b"<"[..], &[opener], &inner, b">"].concat(),
                None => Vec::new(),
            };
        }
        if token.starts_with(b"<!--") {
            let inner = replace(&replace(&token, b"<!--", b""), b"-->", b"");
            let inner = match self.refilter(&inner, blocks, depth) {
                Some(inner) if !inner.is_empty() => inner,
                _ => return Vec::new(),
            };
            let mut inner = collapse_dashes(&inner);
            // `-$`, where `$` also matches before a final newline.
            if inner.ends_with(b"-") {
                inner.pop();
            } else if inner.ends_with(b"-\n") {
                inner.remove(inner.len() - 2);
            }
            return [&b"<!--"[..], &inner, b"-->"].concat();
        }
        let Some((closer, name, attributes)) = element(&token) else {
            return Vec::new();
        };
        let Some(allowed) = self.allowed.0.get(&name.to_ascii_lowercase()) else {
            return Vec::new();
        };
        if closer {
            return [&b"</"[..], name, b">"].concat();
        }
        self.attr(name, attributes, allowed)
    }

    /// `wp_kses()` again until the content stops changing, as `wp_kses_split2()`
    /// does for comments and invalid declarations; `None` past the limits.
    fn refilter(&mut self, content: &[u8], blocks: bool, depth: usize) -> Option<Vec<u8>> {
        if depth >= MAX_DEPTH {
            return None;
        }
        let mut content = content.to_vec();
        loop {
            self.budget = self.budget.checked_sub(content.len() + 1)?;
            let next = self.kses(&content, blocks, depth + 1);
            if next == content {
                return Some(content);
            }
            content = next;
        }
    }

    /// `wp_kses_attr()`.
    fn attr(&self, element: &[u8], attributes: &[u8], allowed: &Attributes) -> Vec<u8> {
        let xhtml_slash: &[u8] = match attributes.iter().rposition(|&b| !is_pcre_space(b)) {
            Some(last) if attributes.get(last) == Some(&b'/') => b" /",
            _ => b"",
        };
        let mut required: BTreeSet<&[u8]> = allowed
            .iter()
            .filter(|(_, rules)| rules.checks.iter().any(|c| matches!(c, Check::Required)))
            .map(|(name, _)| name.as_slice())
            .collect();
        let stripped = if xhtml_slash.is_empty() {
            [&b"<"[..], element, b">"].concat()
        } else {
            Vec::new()
        };
        let mut kept = Vec::new();
        for attribute in wp_kses_hair(attributes) {
            let is_required = required.remove(attribute.name.as_slice());
            match self.attr_check(&attribute, allowed) {
                Some(whole) => {
                    kept.push(b' ');
                    kept.extend(whole);
                }
                None if is_required => return stripped,
                None => {}
            }
        }
        if !required.is_empty() {
            return stripped;
        }
        // PHP strips `<` and `>` here, but none are left: the token ends at its
        // first `>`, wp_pre_kses_less_than() escaped any `<`, values are encoded.
        [&b"<"[..], element, &kept, xhtml_slash, b">"].concat()
    }

    /// `wp_kses_attr_check()`: the attribute as it may stay, or `None`.
    fn attr_check(&self, attribute: &Hair, allowed: &Attributes) -> Option<Vec<u8>> {
        let name = attribute.name.as_slice();
        let rules = allowed
            .get(name)
            .filter(|rules| rules.usable)
            .or_else(|| data_rules(name, allowed).filter(|rules| rules.truthy))?;
        if binds_restricted_value(name, allowed) {
            return None;
        }
        let mut value = attribute.value.clone();
        let mut whole = attribute.whole.clone();
        if name == b"style" {
            let decoded = decode_attribute(&value);
            let filtered = safecss_filter_attr(&decoded);
            if is_empty_string(&filtered) {
                return None;
            }
            if filtered != decoded {
                let encoded = esc_attr(&filtered).into_bytes();
                // str_replace() swaps every copy of the value, even one
                // inside the name.
                whole = replace(&whole, &value, &encoded);
                value = encoded;
            }
        }
        rules
            .checks
            .iter()
            .all(|check| check_attr_val(check, &value, attribute.valueless, self.upload_host))
            .then_some(whole)
    }

    /// `filter_block_content()`, as `wp_pre_kses_block_attributes()` runs it:
    /// the attributes of every block filtered, the blocks serialized again.
    fn filter_block_content(&mut self, text: &[u8], depth: usize) -> Vec<u8> {
        let mut blocks = parse_blocks(&fix_comment_closers(text));
        for block in &mut blocks {
            self.filter_block_kses(block, depth);
        }
        serialize_blocks(&blocks)
    }

    /// `filter_block_kses()`.
    fn filter_block_kses(&mut self, block: &mut Block, depth: usize) {
        let template_part = block.name.as_deref() == Some("core/template-part");
        if let Some(attrs) = block.attrs.take() {
            let allowed = self.allowed;
            // Its strings go through kses without blocks: no deeper arrays.
            block.attrs = Some(filter_block_kses_array(
                &attrs,
                1,
                template_part,
                allowed,
                &mut |text, _| self.kses(text, false, depth),
            ));
        }
        for inner in &mut block.inner_blocks {
            self.filter_block_kses(inner, depth);
        }
    }
}

/// `wp_kses_check_attr_val()`; embedded PDFs must come from `upload_host`.
fn check_attr_val(check: &Check, value: &[u8], valueless: bool, upload_host: &[u8]) -> bool {
    match check {
        Check::Required => true,
        Check::Valueless(expected) => expected == if valueless { b"y" } else { b"n" },
        Check::Values(values) => values.contains(&value.to_ascii_lowercase()),
        Check::PdfObject => allow_pdf_object(value, upload_host),
        Check::Unported => false,
    }
}

/// `_wp_kses_allow_pdf_objects()`.
fn allow_pdf_object(url: &[u8], upload_host: &[u8]) -> bool {
    let on_upload_host = |scheme: &[u8]| {
        url.strip_prefix(scheme)
            .and_then(|rest| rest.strip_prefix(upload_host))
            .is_some_and(|rest| rest.starts_with(b"/"))
    };
    !url.contains(&b'?')
        && !url.contains(&b'#')
        && url.ends_with(b".pdf")
        && (on_upload_host(b"http://") || on_upload_host(b"https://"))
}

/// `filter_block_kses_value()` in an array `nesting` deep, its strings
/// through `kses` with that nesting.
fn filter_block_kses_value(
    value: &Value,
    nesting: usize,
    template_part: bool,
    allowed: &AllowedHtml,
    kses: &mut dyn FnMut(&[u8], usize) -> Vec<u8>,
) -> Value {
    match value {
        Value::Array(entries) => Value::Array(filter_block_kses_array(
            entries,
            nesting + 1,
            template_part,
            allowed,
            kses,
        )),
        Value::String(text) => Value::String(kses(text, nesting)),
        other => other.clone(),
    }
}

/// `filter_block_kses_value()` for an array `nesting` deep: keys and values
/// filtered; past [`MAX_NESTING`], empty.
fn filter_block_kses_array(
    entries: &[(Key, Value)],
    nesting: usize,
    template_part: bool,
    allowed: &AllowedHtml,
    kses: &mut dyn FnMut(&[u8], usize) -> Vec<u8>,
) -> Vec<(Key, Value)> {
    if nesting > MAX_NESTING {
        return Vec::new();
    }
    // PHP's ordered array: unset keys leave a gap, set keys keep their
    // place or go last, and an index finds each key. Every entry's value is
    // set or unset below, so the slots start empty rather than as copies.
    let mut out: Vec<Option<(Key, Value)>> = entries
        .iter()
        .map(|(key, _)| Some((key.clone(), Value::Null)))
        .collect();
    let mut at: HashMap<Key, usize> = HashMap::new();
    for (i, (key, _)) in entries.iter().enumerate() {
        at.entry(key.clone()).or_insert(i);
    }
    for (key, value) in entries {
        let filtered_key = match key {
            Key::String(name) => Key::from_php_string(kses(name, nesting)),
            Key::Int(_) => key.clone(),
        };
        let mut filtered = filter_block_kses_value(value, nesting, template_part, allowed, kses);
        // filter_block_core_template_part_attributes()
        if template_part && filtered_key == Key::String(b"tagName".to_vec()) && !filtered.is_empty()
        {
            let known = filtered
                .as_bytes()
                .is_some_and(|tag| allowed.0.contains_key(tag));
            if !known {
                filtered = Value::String(Vec::new());
            }
        }
        if filtered_key != *key
            && let Some(i) = at.remove(key)
            && let Some(entry) = out.get_mut(i)
        {
            *entry = None;
        }
        if let Some(Some((_, slot))) = at.get(&filtered_key).and_then(|&i| out.get_mut(i)) {
            *slot = filtered
        } else {
            at.insert(filtered_key.clone(), out.len());
            out.push(Some((filtered_key, filtered)));
        }
    }
    out.into_iter().flatten().collect()
}

/// The end of the `wp_kses_split()` token at `start`, a `<` or `>`.
fn token_end(content: &[u8], start: usize, closers: &mut Next, newlines: &mut Next) -> usize {
    let len = content.len();
    let tail = content.get(start..).unwrap_or_default();
    let next_gt = |from: usize| {
        content
            .get(from..)
            .and_then(|rest| rest.iter().position(|&b| b == b'>'))
            .map(|i| from + i + 1)
    };
    if tail.first() == Some(&b'>') {
        return start + 1;
    }
    // `<!--.*?(-->|$)`: `.` stops at a line feed, `$` also matches before a
    // final one.
    if tail.starts_with(b"<!--") {
        let line_end = newlines.from(start + 4).unwrap_or(len);
        match closers.from(start + 4) {
            Some(closer) if closer + 3 <= line_end => return closer + 3,
            _ if line_end + 1 >= len => return line_end,
            _ => {}
        }
    }
    // `</[^a-zA-Z][^>]*>`
    if tail.get(1) == Some(&b'/')
        && tail.get(2).is_some_and(|b| !b.is_ascii_alphabetic())
        && let Some(end) = next_gt(start + 3)
    {
        return end;
    }
    // `<![^>]*>`
    if tail.get(1) == Some(&b'!')
        && let Some(end) = next_gt(start + 2)
    {
        return end;
    }
    // `<[^>]*(>|$)`
    next_gt(start).unwrap_or(len)
}

/// The opener of a `wp_kses_split2()` token that matches
/// `^(?:</[^a-zA-Z][^>]*>|<![a-z][^>]*>)$`.
fn invalid_markup(token: &[u8]) -> Option<u8> {
    let [_, opener, first, rest @ ..] = token else {
        return None;
    };
    let valid = match opener {
        b'/' => !first.is_ascii_alphabetic(),
        b'!' => first.is_ascii_lowercase(),
        _ => false,
    };
    // Tokens end at their first `>`, so it must be the last byte.
    let closed = rest
        .iter()
        .position(|&b| b == b'>')
        .is_some_and(|at| at + 1 == rest.len());
    (valid && closed).then_some(*opener)
}

/// `%^<\s*(/\s*)?([a-zA-Z0-9-]+)([^>]*)>?$%` on a token that starts with
/// `<`: whether the tag closes, its name and its attributes.
fn element(token: &[u8]) -> Option<(bool, &[u8], &[u8])> {
    let body = token.get(1..).unwrap_or_default();
    let body = skip_spaces(body.strip_suffix(b">").unwrap_or(body));
    let (closer, body) = match body.strip_prefix(b"/") {
        Some(rest) => (true, skip_spaces(rest)),
        None => (false, body),
    };
    let name_len = body
        .iter()
        .take_while(|&&b| b.is_ascii_alphanumeric() || b == b'-')
        .count();
    let name = body.get(..name_len).unwrap_or_default();
    let attributes = body.get(name_len..).unwrap_or_default();
    (!name.is_empty()).then_some((closer, name, attributes))
}

fn skip_spaces(text: &[u8]) -> &[u8] {
    let spaces = text.iter().take_while(|&&b| is_pcre_space(b)).count();
    text.get(spaces..).unwrap_or_default()
}

/// `preg_replace( '/--+/', '-', $content )`.
fn collapse_dashes(content: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(content.len());
    for &b in content {
        if b != b'-' || out.last() != Some(&b'-') {
            out.push(b);
        }
    }
    out
}

/// One attribute from `wp_kses_hair()`.
pub(crate) struct Hair {
    pub(crate) name: Vec<u8>,
    pub(crate) value: Vec<u8>,
    pub(crate) whole: Vec<u8>,
    valueless: bool,
}

/// The `data-*` entry for a `data-` attribute named `/^data-[a-z0-9_-]+$/`.
fn data_rules<'a>(name: &[u8], allowed: &'a Attributes) -> Option<&'a Rules> {
    allowed
        .get(&b"data-*"[..])
        .filter(|_| sanitize::is_data_name(name))
}

/// `_wp_kses_directive_binds_value_restricted_attribute()` (7.1.4): a binding, on an
/// element whose values KSES restricts, of an attribute not allowed there with any value.
fn binds_restricted_value(name: &[u8], allowed: &Attributes) -> bool {
    let Some(bound) = name.strip_prefix(b"data-wp-bind--") else {
        return false;
    };
    if !allowed.values().any(|rules| rules.restricts) {
        return false;
    }
    // The name before a unique ID is checked too.
    let before_id = find(bound, 0, b"---").and_then(|at| bound.get(..at));
    [Some(bound), before_id]
        .into_iter()
        .flatten()
        .any(|attribute| {
            !allowed
                .get(attribute)
                .filter(|rules| rules.isset)
                .or_else(|| data_rules(attribute, allowed).filter(|rules| rules.isset))
                .is_some_and(|rules| rules.any_value)
        })
}

/// `wp_kses_hair()`: the attributes as the HTML API reads them, URLs
/// through `wp_kses_bad_protocol()`, values encoded again.
pub(crate) fn wp_kses_hair(attributes: &[u8]) -> Vec<Hair> {
    let mut processor = TagProcessor::new(&[&b"<wp "[..], attributes, b">"].concat());
    processor.next_tag(None, None);
    let names = processor
        .get_attribute_names_with_prefix(b"")
        .unwrap_or_default();
    names
        .into_iter()
        .map(|name| match processor.get_attribute(&name) {
            Some(Attribute::Value(value)) => {
                let value = if URI_ATTRIBUTES.contains(&name.as_slice()) {
                    wp_kses_bad_protocol(&value, &ALLOWED_PROTOCOLS)
                } else {
                    value
                };
                let recoded = escape(&value);
                Hair {
                    whole: [&name[..], b"=\"", &recoded, b"\""].concat(),
                    name,
                    value: recoded,
                    valueless: false,
                }
            }
            _ => Hair {
                whole: name.clone(),
                name,
                value: Vec::new(),
                valueless: true,
            },
        })
        .collect()
}

/// `wp_pre_kses_less_than()`: escapes every `<` that no `>` closes before
/// the next `<`.
fn wp_pre_kses_less_than(content: &[u8]) -> Vec<u8> {
    // `$` in `%<[^>]*?((?=<)|>|$)%` also matches before a final newline.
    let dollar = content.len() - usize::from(content.ends_with(b"\n"));
    let mut out = Vec::with_capacity(content.len());
    let mut at = 0;
    while let Some(start) = content
        .get(at..)
        .and_then(|rest| rest.iter().position(|&b| b == b'<'))
        .map(|i| at + i)
    {
        out.extend_from_slice(content.get(at..start).unwrap_or_default());
        let stop = content
            .get(start + 1..)
            .and_then(|rest| rest.iter().position(|&b| b == b'<' || b == b'>'))
            .map_or(dollar, |i| (start + 1 + i).min(dollar));
        if content.get(stop) == Some(&b'>') {
            out.extend_from_slice(content.get(start..=stop).unwrap_or_default());
            at = stop + 1;
        } else {
            let span = content.get(start..stop).unwrap_or_default();
            out.extend_from_slice(esc_html(span).as_bytes());
            at = stop;
        }
    }
    out.extend_from_slice(content.get(at..).unwrap_or_default());
    out
}

/// `filter_block_content()`'s `%<!--(.*?)--->%` replacement: a comment
/// closed by three dashes gets two, its trailing dashes trimmed.
fn fix_comment_closers(text: &[u8]) -> Vec<u8> {
    let mut closers = Next::new(text, b"--->");
    let mut newlines = Next::new(text, b"\n");
    let mut out = Vec::with_capacity(text.len());
    let mut at = 0;
    let mut from = 0;
    while let Some(start) = find(text, from, b"<!--") {
        let line_end = newlines.from(start + 4).unwrap_or(text.len());
        match closers.from(start + 4) {
            Some(closer) if closer + 4 <= line_end => {
                out.extend_from_slice(text.get(at..start).unwrap_or_default());
                let inner = text.get(start + 4..closer).unwrap_or_default();
                let kept = inner.iter().rposition(|&b| b != b'-').map_or(0, |i| i + 1);
                out.extend_from_slice(b"<!--");
                out.extend_from_slice(inner.get(..kept).unwrap_or_default());
                out.extend_from_slice(b"-->");
                at = closer + 4;
                from = at;
            }
            _ => from = start + 1,
        }
    }
    out.extend_from_slice(text.get(at..).unwrap_or_default());
    out
}

/// The messages an extension's answer refuses a form with
/// ([`hyscribe_model::form_errors::refusals`]), each as `wp_kses_data()`
/// leaves it: markup of a comment's kind, never script.
pub fn refusal_messages(answer: &Value) -> Vec<String> {
    let messages = hyscribe_model::form_errors::refusals(answer);
    let kept = |message: Vec<u8>| String::from_utf8_lossy(&wp_kses_data(&message)).into_owned();
    messages.into_iter().map(kept).collect()
}

#[cfg(test)]
mod tests;
