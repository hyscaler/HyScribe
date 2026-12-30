// SPDX-License-Identifier: AGPL-3.0-or-later

//! `WP_Embed`: the `[embed]` shortcode (`run_shortcode()`) and URLs alone on
//! their line or in their paragraph (`autoembed()`) turned into embeds, each
//! through the URL handlers and `WP_Embed::shortcode()` with its
//! cache in the post's `_oembed_` meta, written as PHP writes it in primary
//! mode only. A page view's `usecache` serves a cached embed however old,
//! so `oembed_ttl` only matters when a post is saved. While fetches are
//! off, an uncached URL stays as it is, as PHP leaves one whose fetch
//! failed, and nothing is written.
//!
//! Differs from PHP, for the site's safety (security over parity): the
//! cover block's embedded background fetches at most [`MAX_FETCHES`] embeds
//! in one render, where PHP fetches every one. Past that, and while fetches
//! are off, a cover keeps its saved markup; an embed the site kept in
//! memory costs nothing. Each embed may make a few requests (its page, the
//! provider's endpoint).
//!
//! Not ported: the `oembed_cache` posts of content without a post, and a new
//! embed of the site's own posts, whose URL stays as it is unless PHP cached
//! its embed ([`embeds_own_site`] tells); neither fetches.

mod cache;
mod oembed;

use hyscribe_kses::{esc_html, esc_url, url_host};
use hyscribe_model::hooks::{apply_filters, has_filter};
use hyscribe_phpser::{Key, Value, is_empty_string, md5, urlencode};

use crate::attachment::prepend::{AUDIO, VIDEO_TYPES};
use crate::autop::replace_in_html_tags;
use crate::formatting::{Next, contains};
use crate::outbound::Size;
use crate::shortcode::{escape_brackets_in_elements, replace_shortcodes, shortcode_parse_atts};
use crate::shortcodes::given;
use crate::site::Site;
use crate::template::{Renderer, replace};

pub use cache::OembedCache;
use oembed::{Got, wp_oembed_get};

/// What a failed embed caches.
const UNKNOWN: &[u8] = b"{{unknown}}";

/// `wp_embed_defaults()` before its filter: the theme's `$content_width`, or
/// 500, wide, and one and a half times that high up to 1000.
fn core_defaults(site: &dyn Site) -> Size {
    let width = Some(site.content_width()).filter(|width| *width != 0);
    let width = width.unwrap_or(500);
    Size {
        width,
        height: (-(width.saturating_mul(-3)).div_euclid(2)).min(1000),
    }
}

/// `wp_embed_defaults( $url )`: the size, `width` and `height` as the
/// `embed_defaults` filter of the extensions leaves them. An answer that is
/// not an array, or lacks a side, keeps core's.
fn embed_defaults(site: &dyn Site, url: &[u8]) -> Size {
    let core = core_defaults(site);
    if !has_filter("embed_defaults") {
        return core;
    }
    let sides = Value::Array(vec![
        (Key::String(b"width".to_vec()), Value::Int(core.width)),
        (Key::String(b"height".to_vec()), Value::Int(core.height)),
    ]);
    let answer = apply_filters("embed_defaults", sides, &[&Value::String(url.to_vec())]);
    let Value::Array(entries) = &answer else {
        return core;
    };
    let side = |name, core| given(entries, name).map_or(core, Value::to_int);
    Size {
        width: side("width", core.width),
        height: side("height", core.height),
    }
}

/// How many embeds one render fetches at most. PHP fetches every one, so a
/// page of covers with distinct URLs makes the site fetch for as long as it
/// takes; this is a deliberate difference, for the site's safety. An embed
/// the site already kept costs nothing, and the rest keep their saved markup
/// as when outbound requests are off.
pub(crate) const MAX_FETCHES: u32 = 10;

/// `wp_oembed_get( $url )` as the cover block calls it: the embed's HTML,
/// `None` for `false`, while fetches are off and past [`MAX_FETCHES`] in
/// one render, whose count `fetched` keeps.
pub(crate) fn oembed_html(
    site: &dyn Site,
    url: &[u8],
    fetched: &std::cell::Cell<u32>,
) -> Option<Vec<u8>> {
    let cache = site.oembed_cache();
    let defaults = embed_defaults(site, url);
    let key =
        cache.map(|_| OembedCache::key(&site.home_url(), url, defaults.width, defaults.height));
    let now = std::time::Instant::now();
    if let Some(kept) = cache.zip(key.as_deref()).and_then(|(c, k)| c.get(k, now)) {
        return kept;
    }
    if fetched.get() >= MAX_FETCHES {
        return None;
    }
    // A fetch that failed is kept as well, so a page that cannot be reached
    // is not asked for again on every render; one that was off is not.
    let got = match wp_oembed_get(site, url, defaults) {
        Got::Html(html) => Some(Some(html)),
        Got::Failed | Got::Away => Some(None),
        Got::Off => None,
    };
    // An embed that was not fetched, as no fetch was made, is not counted.
    if got.is_some() {
        fetched.set(fetched.get() + 1);
    }
    if let Some((cache, key)) = cache.zip(key)
        && let Some(kept) = &got
    {
        cache.put(key, kept.clone(), now);
    }
    got.flatten()
}

/// A pattern's match around a URL: the ends of the URL and of the whole.
type Found = Option<(usize, usize)>;

/// PCRE's `\s`.
pub(crate) fn is_space(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | b'\n' | b'\x0b' | b'\x0c' | b'\r')
}

/// The length of `https?://` at the start of `text`, ignoring case.
fn scheme(text: &[u8]) -> Option<usize> {
    [&b"http://"[..], b"https://"]
        .into_iter()
        .find(|scheme| {
            text.get(..scheme.len())
                .is_some_and(|s| s.eq_ignore_ascii_case(scheme))
        })
        .map(<[u8]>::len)
}

/// The end of `https?://[^\s<>"]+` at `at` in `text`, ignoring case.
fn url_end(text: &[u8], at: usize) -> Option<usize> {
    let rest = text.get(at..).unwrap_or_default();
    scheme(rest).and_then(|scheme| {
        let length = rest
            .get(scheme..)
            .unwrap_or_default()
            .iter()
            .take_while(|&&b| !is_space(b) && !matches!(b, b'<' | b'>' | b'"'))
            .count();
        (length > 0).then_some(at + scheme + length)
    })
}

/// The end of the run of `\s` from `at`.
fn spaces(text: &[u8], at: usize) -> usize {
    let run = text.get(at..).unwrap_or_default();
    at + run.iter().take_while(|&&b| is_space(b)).count()
}

/// The start of the run of `\s` that ends at `at`, from `from` on.
fn spaces_before(text: &[u8], from: usize, at: usize) -> usize {
    let run = text.get(from..at).unwrap_or_default();
    at - run.iter().rev().take_while(|&&b| is_space(b)).count()
}

/// `|^(\s*)(https?://[^\s<>"]+)(\s*)$|im` of the URL at `lead`, matching
/// from `from` on.
fn alone(text: &[u8], from: usize, lead: usize) -> Found {
    let start = spaces_before(text, from, lead);
    let before = text.get(start.saturating_sub(1)..lead).unwrap_or_default();
    if start > 0 && !before.contains(&b'\n') {
        return None;
    }
    let url = url_end(text, lead)?;
    let trail = spaces(text, url);
    // `$` holds at the end or before a newline; the greedy run gives back
    // what follows its last newline otherwise.
    let end = match text.get(trail) {
        None | Some(b'\n') => trail,
        Some(_) => {
            let run = text.get(url..trail).unwrap_or_default();
            url + run.iter().rposition(|&b| b == b'\n')?
        }
    };
    Some((url, end))
}

/// `|(<p(?: [^>]*)?>\s*)(https?://[^\s<>"]+)(\s*<\/p>)|i` of the URL at
/// `lead`, matching from `from` on.
fn paragraph(text: &[u8], from: usize, lead: usize) -> Found {
    let open = spaces_before(text, from, lead).checked_sub(1)?;
    let tag = text.get(from..open)?;
    if text.get(open) != Some(&b'>') {
        return None;
    }
    let tag = tag.rsplit(|&b| b == b'>').next().unwrap_or_default();
    let plain = tag
        .last_chunk::<2>()
        .is_some_and(|end| end.eq_ignore_ascii_case(b"<p"));
    if !plain && !tag.windows(3).any(|w| w.eq_ignore_ascii_case(b"<p ")) {
        return None;
    }
    let url = url_end(text, lead)?;
    let close = spaces(text, url);
    let closed = text
        .get(close..close + 4)
        .is_some_and(|tag| tag.eq_ignore_ascii_case(b"</p>"));
    closed.then_some((url, close + 4))
}

/// The video ID `#https?://(www.)?youtube\.com/(?:v|embed)/([^/]+)#i`
/// finds first in `url`.
fn youtube_id(url: &[u8]) -> Option<&[u8]> {
    (0..url.len()).find_map(|at| {
        let rest = url.get(at..).unwrap_or_default();
        let after = rest.get(scheme(rest)?..).unwrap_or_default();
        // `(www.)?` takes four bytes when what follows still matches.
        let www = after
            .get(..3)
            .is_some_and(|w| w.eq_ignore_ascii_case(b"www"));
        let tries = [after.get(4..).filter(|_| www), Some(after)];
        tries.into_iter().flatten().find_map(|rest| {
            let host = rest
                .get(..12)
                .filter(|h| h.eq_ignore_ascii_case(b"youtube.com/"))?;
            let path = rest.get(host.len()..).unwrap_or_default();
            let skip = [&b"v/"[..], b"embed/"].into_iter().find(|p| {
                path.get(..p.len())
                    .is_some_and(|w| w.eq_ignore_ascii_case(p))
            })?;
            let id = path.get(skip.len()..).unwrap_or_default();
            let id = id.split(|&b| b == b'/').next().unwrap_or_default();
            (!id.is_empty()).then_some(id)
        })
    })
}

/// `/<blockquote\s[^>]*?wp-embedded-content/`
fn embedded_quote(html: &[u8]) -> bool {
    // An opening without the class needs no other search before its `>`.
    let mut quotes = Next::new(html, b"<blockquote");
    let mut from = 0;
    while let Some(at) = quotes.from(from) {
        from = at + 11;
        let tag = html.get(from..).unwrap_or_default();
        if !tag.first().is_some_and(|&b| is_space(b)) {
            continue;
        }
        let inside = tag.split(|&b| b == b'>').next().unwrap_or_default();
        if contains(inside, b"wp-embedded-content") {
            return true;
        }
        from += inside.len();
    }
    false
}

/// What embeds a URL without asking a provider, `get_embed_handler_html()`.
enum Handler<'a> {
    /// The YouTube embed URL handler, with the video's ID.
    YouTube(&'a [u8]),
    /// `wp_embed_handler_audio()`.
    Audio,
    /// `wp_embed_handler_video()`.
    Video,
}

/// The handler of `url`, if one takes it.
fn handler(url: &[u8]) -> Option<Handler<'_>> {
    if let Some(id) = youtube_id(url) {
        return Some(Handler::YouTube(id));
    }
    // `#^https?://.+?\.(mp3|...)$#i`: a character at least before the dot.
    let body = url.get(scheme(url)?..).unwrap_or_default();
    let dot = body.iter().rposition(|&b| b == b'.').filter(|&at| at > 0)?;
    let kind = body.get(dot + 1..).unwrap_or_default();
    let of = |types: &[(&str, &str)]| {
        let mut known = types.iter().map(|(known, _)| known.as_bytes());
        known.any(|known| known.eq_ignore_ascii_case(kind))
    };
    if of(&AUDIO) {
        return Some(Handler::Audio);
    }
    of(&VIDEO_TYPES).then_some(Handler::Video)
}

/// The size `$attr`, over `wp_embed_defaults()`, asks for, and
/// `md5( $url . serialize( $attr ) )`, which names the embed's cache.
fn cache_key(site: &dyn Site, url: &[u8], attr: &[(Key, Value)]) -> (Size, String) {
    // `WP_Embed::shortcode()` asks for the defaults, and so does
    // `get_embed_handler_html()` after it, which the filter hears as well.
    embed_defaults(site, url);
    let defaults = embed_defaults(site, url);
    let mut args = vec![
        (Key::String(b"width".to_vec()), Value::Int(defaults.width)),
        (Key::String(b"height".to_vec()), Value::Int(defaults.height)),
    ];
    // `array_merge()` sets named arguments and adds the others; `attr` has
    // each name once, so only a side can be there already.
    let mut unnamed = 0;
    for (key, value) in attr {
        let key = match key {
            Key::Int(_) => {
                unnamed += 1;
                Key::Int(unnamed - 1)
            }
            named => named.clone(),
        };
        match args.iter_mut().take(2).find(|(side, _)| *side == key) {
            Some(side) => side.1 = value.clone(),
            None => args.push((key, value.clone())),
        }
    }
    let side = |name| given(&args, name).map_or(0, Value::to_int);
    let size = Size {
        width: side("width"),
        height: side("height"),
    };
    let key = md5(&[url, &hyscribe_phpser::encode(&Value::Array(args))].concat());
    (size, key)
}

/// The URL of an `[embed]`: its content, else its `src`.
fn embed_url(attr: &[(Key, Value)], content: Option<&[u8]>) -> Vec<u8> {
    let content = content.filter(|url| !is_empty_string(url));
    content.map_or_else(
        || given(attr, "src").map_or_else(Vec::new, Value::to_php_string),
        <[u8]>::to_vec,
    )
}

/// The post `update_post_meta()` writes `post`'s meta to: a revision's
/// parent, else the post itself.
fn meta_target(site: &dyn Site, post: u64) -> u64 {
    let revision = site.post(post).filter(|post| post.post_type == "revision");
    let parent = revision.map(|post| post.parent);
    parent.filter(|parent| *parent != 0).unwrap_or(post)
}

/// Whether `url` is on the site's own host.
fn own(site: &dyn Site, url: &[u8]) -> bool {
    let home = url_host(&site.home_url());
    home.is_some() && url_host(url) == home
}

/// Whether the `the_content` filters would embed a page of this site in
/// `content` of the post `post` that PHP has not cached the embed of: what
/// is not ported, so its URL stays as it is.
pub fn embeds_own_site(site: &dyn Site, post: u64, content: &[u8]) -> bool {
    let left = |url: &[u8], attr: &[(Key, Value)]| {
        let url = replace(url, b"&amp;", b"&");
        own(site, &url)
            && handler(&url).is_none()
            && site
                .post_meta(post, &format!("_oembed_{}", cache_key(site, &url, attr).1))
                .is_none_or(|cache| is_empty_string(&cache))
    };
    let mut found = false;
    let rest = replace_shortcodes(
        &escape_brackets_in_elements(content),
        &[b"embed"],
        &mut |shortcode| {
            let attr = shortcode_parse_atts(shortcode.atts);
            let url = embed_url(&attr, shortcode.content);
            found |= !shortcode.escaped() && left(&url, &attr);
            Vec::new()
        },
    );
    let rest = replace_in_html_tags(&rest, b"\n", BREAK);
    for matcher in [alone, paragraph] {
        each(&rest, matcher, &mut |url| {
            found |= left(url, &[]);
            url.to_vec()
        });
    }
    found
}

/// What stands for a line feed inside a tag while the lines are read.
const BREAK: &[u8] = b"<!-- wp-line-break -->";

/// `preg_replace_callback()` of a pattern `matcher` finds around a URL,
/// which is given to `callback`.
fn each(
    text: &[u8],
    matcher: fn(&[u8], usize, usize) -> Found,
    callback: &mut dyn FnMut(&[u8]) -> Vec<u8>,
) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len());
    let (mut copied, mut lead) = (0, 0);
    while let Some(rest) = text.get(lead..).filter(|rest| !rest.is_empty()) {
        let found = scheme(rest).and_then(|_| matcher(text, copied, lead));
        let Some((url, end)) = found else {
            lead += 1;
            continue;
        };
        out.extend(text.get(copied..lead).unwrap_or_default());
        out.extend(callback(text.get(lead..url).unwrap_or_default()));
        out.extend(text.get(url..end).unwrap_or_default());
        (copied, lead) = (end, end);
    }
    out.extend(text.get(copied..).unwrap_or_default());
    out
}

impl Renderer<'_> {
    /// `WP_Embed::run_shortcode()`, then `WP_Embed::autoembed()`.
    pub(crate) fn embeds(&mut self, content: &[u8]) -> Vec<u8> {
        let content = self.run_embed_shortcode(content);
        self.autoembed(&content)
    }

    /// `WP_Embed::autoembed()`.
    pub(crate) fn autoembed(&mut self, content: &[u8]) -> Vec<u8> {
        let content = replace_in_html_tags(content, b"\n", BREAK);
        // PHP first looks for `#(^|\s|>)https?://#i`, which only saves work.
        let mut embed = |url: &[u8]| self.embed(url, &[]).unwrap_or_else(|url| url);
        let lines = each(&content, alone, &mut embed);
        let paragraphs = each(&lines, paragraph, &mut embed);
        replace(&paragraphs, BREAK, b"\n")
    }

    /// `WP_Embed::shortcode( $attr, $url )` of an `[embed]`: a URL without
    /// an embed becomes a link, `maybe_make_link()`.
    pub(crate) fn embed_shortcode(
        &mut self,
        attr: &[(Key, Value)],
        content: Option<&[u8]>,
    ) -> Vec<u8> {
        let url = embed_url(attr, content);
        if is_empty_string(&url) {
            return Vec::new();
        }
        self.embed(&url, attr).unwrap_or_else(|url| {
            let text = esc_html(&url);
            [
                b"<a href=\"",
                &esc_url(&url)[..],
                b"\">",
                text.as_bytes(),
                b"</a>",
            ]
            .concat()
        })
    }

    /// `WP_Embed::shortcode( $attr, $url )`: the embed, or the URL as the
    /// error when there is none.
    fn embed(&mut self, url: &[u8], attr: &[(Key, Value)]) -> Result<Vec<u8>, Vec<u8>> {
        let url = replace(url, b"&amp;", b"&");
        if let Some(handler) = handler(&url) {
            return Ok(self.handled(&handler, &url, attr));
        }
        let site = self.context.site;
        let Some(post) = self.context.post_id else {
            return Err(url);
        };
        let (size, suffix) = cache_key(site, &url, attr);
        let key = format!("_oembed_{suffix}");
        let cache = site.post_meta(post, &key).unwrap_or_default();
        if cache == UNKNOWN {
            return Err(url);
        }
        if !is_empty_string(&cache) {
            return Ok(self.embed_html(cache, &url, size, post));
        }
        if own(site, &url) || site.out_of_time() {
            return Err(url);
        }
        // A redirect off the allowed hosts is kept in memory only, as PHP
        // follows it; without this every view would ask again.
        let memory = site.oembed_cache();
        let away = [&b"away "[..], &url].concat();
        let away = OembedCache::key(&site.home_url(), &away, size.width, size.height);
        let now = std::time::Instant::now();
        if memory.is_some_and(|memory| memory.get(&away, now).is_some()) {
            return Err(url);
        }
        match wp_oembed_get(site, &url, size) {
            Got::Off => Err(url),
            Got::Away => {
                if let Some(memory) = memory {
                    memory.put(away, None, now);
                }
                Err(url)
            }
            Got::Html(html) => {
                let now = self.context.request.now.to_string();
                let target = meta_target(site, post);
                site.update_post_meta(target, &key, &html);
                site.update_post_meta(target, &format!("_oembed_time_{suffix}"), now.as_bytes());
                Ok(self.embed_html(html, &url, size, post))
            }
            Got::Failed => {
                site.update_post_meta(meta_target(site, post), &key, UNKNOWN);
                Err(url)
            }
        }
    }

    /// `apply_filters( 'embed_oembed_html', ... )` with core's
    /// `wp_maybe_enqueue_oembed_host_js()`.
    fn embed_html(&mut self, html: Vec<u8>, url: &[u8], size: Size, post: u64) -> Vec<u8> {
        let hooks = self.context.site.hooks();
        let html = hooks.embed_oembed_html(html, url, size, post);
        if embedded_quote(&html) {
            self.assets.enqueue_script("wp-embed");
        }
        html
    }

    /// What `handler` makes of `url`: the embed of the video's page, or the
    /// player's shortcode, which `do_shortcode()` runs later.
    fn handled(&mut self, handler: &Handler<'_>, url: &[u8], attr: &[(Key, Value)]) -> Vec<u8> {
        let src = || String::from_utf8_lossy(&esc_url(url)).into_owned();
        let shortcode = match handler {
            Handler::YouTube(id) => {
                let page = [&b"https://youtube.com/watch?v="[..], &urlencode(id)].concat();
                return self.autoembed(&page);
            }
            Handler::Audio => format!("[audio src=\"{}\" /]", src()),
            Handler::Video => {
                let side = |name| given(attr, name).filter(|side| !side.is_empty());
                let size = match (side("width"), side("height")) {
                    (Some(width), Some(height)) => format!(
                        "width=\"{}\" height=\"{}\" ",
                        width.to_int(),
                        height.to_int()
                    ),
                    _ => String::new(),
                };
                format!("[video {size} src=\"{}\" /]", src())
            }
        };
        shortcode.into_bytes()
    }
}

#[cfg(test)]
pub(crate) mod tests;
