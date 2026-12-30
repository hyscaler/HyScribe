// SPDX-License-Identifier: AGPL-3.0-or-later

//! `do_shortcode()` over core's shortcodes: `[caption]` and `[wp_caption]`
//! (`img_caption_shortcode()`), `[gallery]` (`gallery_shortcode()`),
//! `[audio]`, `[video]` and `[playlist]`. A block theme has `html5` support
//! for captions and galleries, so only their HTML5 markup is made. `[embed]`
//! runs before the blocks, on its own (`WP_Embed::run_shortcode()`), and
//! gives nothing afterwards, as its callback is `__return_false()` then. A
//! shortcode inside an HTML attribute stays as written. The tags extensions
//! add are registered after core's, and their callbacks answer them.

mod gallery;
pub(crate) mod media;
mod playlist;

use hyscribe_kses::{esc_attr, sanitize_html_class};
use hyscribe_model::{Post, hooks};
use hyscribe_phpser::{Key, Value, is_empty_string};

use crate::attachment::attachment_url;
use crate::blocks::{Block, parse_blocks};
use crate::classic::visible;
use crate::formatting::{CORE_SHORTCODE_TAGS, find};
use crate::global::{Global, publishing};
use crate::kses::wp_kses_post;
use crate::shortcode::{
    MAX_DEPTH, Shortcode, escape_brackets_in_elements, image_sources, positions,
    replace_shortcodes, shortcode_atts, shortcode_parse_atts, tags_in, unescape_invalid_shortcodes,
};
use crate::template::Renderer;

/// The text of an attribute set by name.
pub(crate) fn att<'a>(atts: &'a [(String, Value)], name: &str) -> &'a Value {
    static NULL: Value = Value::Null;
    atts.iter()
        .find(|(known, _)| known == name)
        .map_or(&NULL, |(_, value)| value)
}

/// The value of attribute `name` as the shortcode gave it, if it did.
pub(crate) fn given<'a>(attr: &'a [(Key, Value)], name: &str) -> Option<&'a Value> {
    let key = Key::from_php_string(name.as_bytes().to_vec());
    attr.iter().find(|(known, _)| *known == key).map(|(_, v)| v)
}

/// `wp_validate_boolean( $value )`.
pub(crate) fn validate_boolean(value: &Value) -> bool {
    let text = value.to_php_string();
    !text.eq_ignore_ascii_case(b"false") && !is_empty_string(&text)
}

/// `array_keys( $shortcode_tags )`: core's tags, then those extensions
/// added.
pub(crate) struct Tags(Vec<String>);

impl Tags {
    /// The tags as the request's extensions have them now.
    pub(crate) fn now() -> Tags {
        Tags(hooks::shortcode_tags())
    }

    /// Every tag, in the order registered.
    pub(crate) fn all(&self) -> Vec<&[u8]> {
        let own = self.0.iter().map(String::as_bytes);
        CORE_SHORTCODE_TAGS.iter().copied().chain(own).collect()
    }

    /// Whether an extension added `tag`, whose callback answers it.
    fn extension(&self, tag: &[u8]) -> bool {
        self.0.iter().any(|own| own.as_bytes() == tag)
    }
}

/// `call_user_func( $shortcode_tags[ $tag ], $attr, $content, $tag )` for
/// an extension's tag, its answer cast to a string; `None` when it did not
/// answer, which leaves the shortcode as written.
fn extension_shortcode(
    m: &Shortcode<'_>,
    attr: &[(Key, Value)],
    global: Global,
) -> Option<Vec<u8>> {
    let tag = String::from_utf8_lossy(m.tag);
    // `$m[5]` is set, empty, for a tag without a closing one.
    let content = Value::String(m.content.unwrap_or_default().to_vec());
    let answer = publishing(global, || {
        hooks::shortcode(&tag, Value::Array(attr.to_vec()), content)
    });
    answer.map(|answer| answer.to_php_string())
}

/// What `do_shortcode()` may take: the bytes its shortcodes make, at every
/// depth, and when the last of them may start.
#[derive(Clone, Copy, Debug)]
pub struct ShortcodeBounds {
    /// The bytes left.
    pub room: usize,
    /// When no further shortcode runs.
    pub until: std::time::Instant,
}

impl ShortcodeBounds {
    pub(crate) fn late(&self) -> bool {
        let now = std::time::Instant::now();
        self.until.saturating_duration_since(now).is_zero()
    }
}

impl Renderer<'_> {
    /// `do_shortcode( $content )` within `bounds`, or which of them it passed.
    pub(crate) fn do_shortcode_within(
        &mut self,
        content: &[u8],
        bounds: ShortcodeBounds,
    ) -> Result<Vec<u8>, &'static str> {
        self.shortcode_bounds = Some(bounds);
        let expanded = self.do_shortcode(content);
        match self.shortcode_bounds.take() {
            Some(left) if left.room == 0 => Err("the shortcodes made too much"),
            Some(left) if left.late() => Err("the shortcodes ran past the call's time"),
            _ => Ok(expanded),
        }
    }

    /// Whether [`Renderer::do_shortcode_within`]'s bounds let one more run.
    pub(crate) fn may_expand(&self) -> bool {
        self.shortcode_bounds
            .is_none_or(|left| left.room > 0 && !left.late())
    }

    /// `do_shortcode( $content )`.
    pub(crate) fn do_shortcode(&mut self, content: &[u8]) -> Vec<u8> {
        let outer = self.context.loading.in_shortcode;
        self.context.loading.in_shortcode = true;
        let expanded = self.run_shortcodes(content, None);
        self.context.loading.in_shortcode = outer;
        expanded
    }

    /// `get_post_galleries( $post, $html )`: each `[gallery]` shortcode of
    /// the post's content, with the post as its `id` where it names none,
    /// then each gallery block, in the order of the blocks, those nested in
    /// other blocks after the top level ones. With `html` their markup, else
    /// their attributes and the images' URLs; none for a post without one.
    pub(crate) fn post_galleries(&mut self, post: &Post, html: bool) -> Option<Vec<Value>> {
        let content = &post.content;
        if find(content, 0, b"[gallery").is_none() && find(content, 0, b"wp:gallery").is_none() {
            return None;
        }
        let mut galleries = Vec::new();
        let registered = Tags::now();
        let tags = tags_in(&registered.all(), content);
        replace_shortcodes(content, &tags, &mut |found| {
            if found.tag == b"gallery" {
                let mut attributes = shortcode_parse_atts(found.atts);
                let mut atts = found.atts.to_vec();
                if given(&attributes, "id").is_none() {
                    atts.extend(format!(" id=\"{}\"", post.id).into_bytes());
                }
                let shortcode = Shortcode {
                    atts: &atts,
                    ..*found
                };
                let gallery = self.do_shortcode_tag(&shortcode, &registered, false);
                galleries.push(if html {
                    Value::String(gallery)
                } else {
                    set_att(&mut attributes, "src", unique(image_sources(&gallery)));
                    Value::Array(attributes)
                });
            }
            found.whole.to_vec()
        });
        let mut blocks: std::collections::VecDeque<Block> = parse_blocks(content).into();
        while let Some(block) = blocks.pop_front() {
            match block.name.as_deref() {
                None => {}
                Some("core/gallery") if html => {
                    galleries.push(Value::String(gallery_markup(block)))
                }
                Some("core/gallery") => galleries.push(self.gallery_images(&block)),
                Some(_) => blocks.extend(block.inner_blocks),
            }
        }
        Some(galleries)
    }

    /// A gallery block as an array: the images' IDs, of its inner blocks or
    /// its own `ids`, and the URLs of those the viewer sees, else the URLs
    /// its markup shows.
    fn gallery_images(&self, block: &Block) -> Value {
        let list = |value: Value| match value {
            Value::Array(items) => items.into_iter().map(|(_, item)| item).collect(),
            _ => Vec::new(),
        };
        let attribute = |block: &Block, name: &str| {
            given(block.attrs.as_deref().unwrap_or_default(), name)
                .cloned()
                .unwrap_or_default()
        };
        let ids: Vec<Value> = if block.inner_blocks.is_empty() {
            list(attribute(block, "ids"))
        } else {
            let inner = block.inner_blocks.iter();
            inner.map(|image| attribute(image, "id")).collect()
        };
        let key = |name: &str| Key::String(name.as_bytes().to_vec());
        if ids.is_empty() {
            let sources = image_sources(&block.inner_html);
            return Value::Array(vec![(key("src"), unique(sources))]);
        }
        let site = self.context.site;
        let urls = ids.iter().filter_map(|id| {
            let id = u64::try_from(id.to_int()).ok()?;
            let image = site
                .post(id)
                .filter(|post| post.post_type == "attachment")?;
            visible(site, &image).then(|| attachment_url(site, id))?
        });
        let urls = unique(urls.collect());
        let ids: Vec<Vec<u8>> = ids.iter().map(Value::to_php_string).collect();
        Value::Array(vec![
            (key("ids"), Value::String(ids.join(&b','))),
            (key("src"), urls),
        ])
    }

    /// `WP_Embed::run_shortcode( $content )`: `[embed]` alone.
    pub(crate) fn run_embed_shortcode(&mut self, content: &[u8]) -> Vec<u8> {
        self.run_shortcodes(content, Some(b"embed"))
    }

    /// `do_shortcode( $content )` with every tag registered, or with `only`
    /// one, which then is the embeds' own.
    fn run_shortcodes(&mut self, content: &[u8], only: Option<&[u8]>) -> Vec<u8> {
        if self.shortcode_depth >= MAX_DEPTH {
            return content.to_vec();
        }
        let registered = Tags::now();
        let all = only.map_or_else(|| registered.all(), |tag| vec![tag]);
        let tags = tags_in(&all, content);
        if tags.is_empty() {
            return content.to_vec();
        }
        // The brackets of HTML elements are escaped for the replacing, so
        // shortcodes in attributes stay as written.
        let content = escape_brackets_in_elements(content);
        self.shortcode_depth += 1;
        let content = replace_shortcodes(&content, &tags, &mut |shortcode| {
            if !self.may_expand() {
                return shortcode.whole.to_vec();
            }
            let output = self.do_shortcode_tag(shortcode, &registered, only.is_some());
            if let Some(left) = &mut self.shortcode_bounds {
                left.room = left.room.saturating_sub(output.len());
            }
            output
        });
        self.shortcode_depth -= 1;
        unescape_invalid_shortcodes(&content)
    }

    /// `do_shortcode_tag( $m )`, with `embeds` while
    /// `WP_Embed::run_shortcode()` runs.
    fn do_shortcode_tag(&mut self, m: &Shortcode<'_>, registered: &Tags, embeds: bool) -> Vec<u8> {
        if m.escaped() {
            return m.unwrapped().to_vec();
        }
        let hooks = self.context.site.hooks();
        let attr = shortcode_parse_atts(m.atts);
        if let Some(output) = hooks.pre_do_shortcode_tag(m.tag, &attr, m) {
            return output;
        }
        let output = if embeds {
            Some(self.embed_shortcode(&attr, m.content))
        } else if registered.extension(m.tag) {
            extension_shortcode(m, &attr, self.global())
        } else {
            Some(self.shortcode_output(m.tag, &attr, m.content))
        };
        // An extension's tag that did not answer.
        let Some(output) = output else {
            return m.whole.to_vec();
        };
        let open: &[u8] = if m.open { b"[" } else { b"" };
        let close: &[u8] = if m.close { b"]" } else { b"" };
        let output = [open, &output, close].concat();
        hooks.do_shortcode_tag(output, m.tag, &attr, m)
    }

    /// What the callback of core's shortcode `tag` returns: nothing for
    /// `[embed]`, whose callback is `__return_false()`.
    fn shortcode_output(
        &mut self,
        tag: &[u8],
        attr: &[(Key, Value)],
        content: Option<&[u8]>,
    ) -> Vec<u8> {
        match tag {
            b"wp_caption" | b"caption" => self.img_caption_shortcode(attr, content),
            b"gallery" => self.gallery_shortcode(attr.to_vec()),
            b"playlist" => self.wp_playlist_shortcode(attr.to_vec()),
            b"audio" => self.wp_audio_shortcode(attr, content),
            b"video" => self.wp_video_shortcode(attr, content),
            _ => Vec::new(),
        }
    }

    /// `shortcode_atts( $pairs, $attr, $shortcode )`, filtered.
    pub(crate) fn shortcode_atts(
        &self,
        shortcode: &str,
        pairs: &[(&str, Value)],
        attr: &[(Key, Value)],
    ) -> Vec<(String, Value)> {
        let out = shortcode_atts(pairs, attr);
        self.context
            .site
            .hooks()
            .shortcode_atts(shortcode, out, pairs, attr)
    }

    /// `wp_unique_prefixed_id( $prefix )`.
    pub(crate) fn unique_prefixed_id(&mut self, prefix: &[u8]) -> Vec<u8> {
        let counter = self.prefixed_ids.entry(prefix.to_vec()).or_insert(0);
        *counter += 1;
        [prefix, counter.to_string().as_bytes()].concat()
    }

    /// `img_caption_shortcode( $attr, $content )` under `html5` support.
    pub(crate) fn img_caption_shortcode(
        &mut self,
        attr: &[(Key, Value)],
        content: Option<&[u8]>,
    ) -> Vec<u8> {
        let site = self.context.site;
        let hooks = site.hooks();
        let mut content = content.unwrap_or_default().to_vec();
        let mut attr = attr.to_vec();
        match given(&attr, "caption") {
            // New style: the caption follows the image and its link.
            None => {
                if let Some((image, caption)) = split_image(&content) {
                    let caption = Value::String(hyscribe_phpser::php_trim(&caption).to_vec());
                    attr.push((Key::String(b"caption".to_vec()), caption));
                    content = image;
                }
            }
            Some(caption) => {
                let caption = caption.to_php_string();
                if caption.contains(&b'<') {
                    let kept = wp_kses_post(&caption, &self.context.upload_host());
                    set_att(&mut attr, "caption", Value::String(kept));
                }
            }
        }
        let output = hooks.img_caption_shortcode(&attr, &content);
        if !is_empty_string(&output) {
            return output;
        }
        let pairs = [
            ("id", Value::String(Vec::new())),
            ("caption_id", Value::String(Vec::new())),
            ("align", Value::String(b"alignnone".to_vec())),
            ("width", Value::String(Vec::new())),
            ("caption", Value::String(Vec::new())),
            ("class", Value::String(Vec::new())),
        ];
        let atts = self.shortcode_atts("caption", &pairs, &attr);
        let width = att(&atts, "width").to_int();
        let caption = att(&atts, "caption").to_php_string();
        if width < 1 || is_empty_string(&caption) {
            return content;
        }
        let text = |name: &str| att(&atts, name).to_php_string();
        let (mut id, mut describedby, mut caption_id) =
            (String::new(), String::new(), String::new());
        let mut figure_id = Vec::new();
        if !is_empty_string(&text("id")) {
            let prefix = [&sanitize_html_class(&text("id"), b"")[..], b"-"].concat();
            let unique = self.unique_prefixed_id(&prefix);
            figure_id = unique.strip_suffix(b"-1").unwrap_or(&unique).to_vec();
            id = format!("id=\"{}\" ", esc_attr(&figure_id));
        }
        let mut caption_value = Vec::new();
        if !is_empty_string(&text("caption_id")) {
            let prefix = [&sanitize_html_class(&text("caption_id"), b"")[..], b"-"].concat();
            let unique = self.unique_prefixed_id(&prefix);
            caption_value = unique.strip_suffix(b"-1").unwrap_or(&unique).to_vec();
        } else if !is_empty_string(&figure_id) {
            let underscores: Vec<u8> = figure_id
                .iter()
                .map(|&b| if b == b'_' { b'-' } else { b })
                .collect();
            caption_value = [&b"caption-"[..], &underscores].concat();
        }
        if !is_empty_string(&caption_value) {
            caption_id = format!("id=\"{}\" ", esc_attr(&caption_value));
            describedby = format!("aria-describedby=\"{}\" ", esc_attr(&caption_value));
        }
        let class = [b"wp-caption ", &text("align")[..], b" ", &text("class")].concat();
        let class = hyscribe_phpser::php_trim(&class).to_vec();
        let caption_width = hooks.img_caption_shortcode_width(width, &atts, &content);
        let style = if caption_width != 0 {
            format!("style=\"width: {caption_width}px\" ")
        } else {
            String::new()
        };
        let inner = self.do_shortcode(&content);
        [
            format!(
                "<figure {id}{describedby}{style}class=\"{}\">",
                esc_attr(&class)
            )
            .as_bytes(),
            &inner,
            format!("<figcaption {caption_id}class=\"wp-caption-text\">").as_bytes(),
            &caption,
            b"</figcaption></figure>",
        ]
        .concat()
    }
}

/// `$attr[ $name ] = $value`: in place, or added last.
pub(crate) fn set_att(attr: &mut Vec<(Key, Value)>, name: &str, value: Value) {
    set_key(attr, Key::from_php_string(name.as_bytes().to_vec()), value);
}

/// A gallery block's markup: its images' as one figure, or its own.
fn gallery_markup(block: Block) -> Vec<u8> {
    if block.inner_blocks.is_empty() {
        return block.inner_html;
    }
    let inner: Vec<Vec<u8>> = block
        .inner_blocks
        .into_iter()
        .map(|image| image.inner_html)
        .collect();
    [b"<figure>", &inner.join(&b' ')[..], b"</figure>"].concat()
}

/// `array_values( array_unique( $urls ) )`.
fn unique(urls: Vec<Vec<u8>>) -> Value {
    let mut seen = std::collections::HashSet::new();
    let urls = urls.into_iter().filter(|url| seen.insert(url.clone()));
    let urls = urls.enumerate();
    Value::Array(
        urls.map(|(at, url)| (Key::Int(at as i64), Value::String(url)))
            .collect(),
    )
}

/// `$attr[ $key ] = $value`: in place, or added last.
pub(crate) fn set_key(attr: &mut Vec<(Key, Value)>, key: Key, value: Value) {
    match attr.iter_mut().find(|(known, _)| *known == key) {
        Some(found) => found.1 = value,
        None => attr.push((key, value)),
    }
}

/// `preg_match( '#((?:<a [^>]+>\s*)?<img [^>]+>(?:\s*</a>)?)(.*)#is', $content )`:
/// the image with its link, and what follows.
fn split_image(content: &[u8]) -> Option<(Vec<u8>, Vec<u8>)> {
    let lower = content.to_ascii_lowercase();
    let closers = positions(&lower, b">");
    // `[^>]+>` from `at`: a first character that is no `>`, then up to the
    // next `>`; the offset after it.
    let tag_end = |at: usize| {
        let close = closers.get(closers.partition_point(|&p| p < at)).copied();
        close.filter(|&close| close > at).map(|close| close + 1)
    };
    let starts = |at: usize, opener: &[u8]| lower.get(at..).is_some_and(|r| r.starts_with(opener));
    let mut from = 0;
    while let Some(start) = find(&lower, from, b"<") {
        from = start + 1;
        let linked = starts(start, b"<a ")
            .then(|| tag_end(start + 3).map(|end| skip_space(&lower, end)))
            .flatten()
            .filter(|&at| starts(at, b"<img "));
        let Some(image_at) = linked.or_else(|| starts(start, b"<img ").then_some(start)) else {
            continue;
        };
        let Some(mut end) = tag_end(image_at + 5) else {
            continue;
        };
        let after = skip_space(&lower, end);
        if starts(after, b"</a>") {
            end = after + 4;
        }
        return Some((
            content.get(start..end).unwrap_or_default().to_vec(),
            content.get(end..).unwrap_or_default().to_vec(),
        ));
    }
    None
}

/// The offset after the whitespace `\s*` takes from `at`.
fn skip_space(text: &[u8], mut at: usize) -> usize {
    while text
        .get(at)
        .is_some_and(|&b| matches!(b, b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r'))
    {
        at += 1;
    }
    at
}

#[cfg(test)]
mod tests;
