// SPDX-License-Identifier: AGPL-3.0-or-later

//! `core/post-content`: the post's content through `get_the_content()` and
//! the `the_content` filters.
//!
//! Not ported yet: `wp_link_pages()`, `force_balance_tags()` on
//! a teaser, attachments and `wp_filter_content_tags()`.

use hyscribe_kses::{esc_attr, esc_url, url_host, url_scheme};
use hyscribe_model::{Post, hooks};
use hyscribe_phpser::{Maybe, Value, add_query_arg, is_empty_string, maybe_unserialize, php_trim};

use crate::attachment::prepend::prepend_attachment;
use crate::autop::wpautop;
use crate::blocks::Block;
use crate::content_tags::wp_filter_content_tags;
use crate::core_blocks::prepared;
use crate::formatting::{capital_p_dangit, contains, wptexturize};
use crate::global::publishing;
use crate::post::{the_title, wp_post};
use crate::shortcode::shortcode_unautop;
use crate::shortcodes::Tags;
use crate::site::{Request, Site};
use crate::supports::get_block_wrapper_attributes;
use crate::template::{Renderer, replace, site_smilies};

impl Renderer<'_> {
    /// `render_block_core_post_content()`.
    pub(crate) fn post_content(&mut self, block: &Block) -> Vec<u8> {
        let Some(id) = self.context.post_id else {
            return Vec::new();
        };
        if self.open_posts.contains(&id) {
            return Vec::new();
        }
        let Some(post) = self.context.post() else {
            return Vec::new();
        };
        self.open_posts.push(id);
        let mut content = get_the_content(self, &post, true);
        // The password form's button, in a block theme.
        if self.context.password_required(&post) {
            self.assets.enqueue_style("wp-block-button");
        }
        // has_block( 'core/nextpage' ): page links for a post in pages.
        if contains(&post.content, b"<!-- wp:nextpage ") {
            content.extend(wp_link_pages(self, &post));
        }
        let content = self.content_filtered(&post, &content);
        self.open_posts.pop();
        if is_empty_string(&content) {
            return Vec::new();
        }
        let parsed = block.attrs.as_deref().unwrap_or_default();
        let attributes = prepared("core/post-content", parsed);
        let tag = attributes
            .get_str("tagName")
            .and_then(Value::as_bytes)
            .map(<[u8]>::to_ascii_lowercase)
            .filter(|tag| matches!(tag.as_slice(), b"div" | b"main" | b"section" | b"article"))
            .unwrap_or_else(|| b"div".to_vec());
        let extra = [("class", Value::String(b"entry-content".to_vec()))];
        let wrapper = get_block_wrapper_attributes(
            "core/post-content",
            parsed,
            &extra,
            &self.context.theme.global,
        );
        [
            b"<",
            &tag[..],
            b" ",
            wrapper.as_bytes(),
            b">",
            &content,
            b"</",
            &tag,
            b">",
        ]
        .concat()
    }

    /// `apply_filters( 'the_content', get_the_content() )`, with the `]]>`
    /// escape between them.
    pub(crate) fn the_content(&mut self, post: &Post) -> Vec<u8> {
        let content = get_the_content(self, post, true);
        self.content_filtered(post, &content)
    }

    /// The `the_content` filters on the content of `post`, the global post,
    /// `]]>` escaped first.
    fn content_filtered(&mut self, post: &Post, content: &[u8]) -> Vec<u8> {
        let global = (post.post_type == "attachment").then(|| post.clone());
        let outer = std::mem::replace(&mut self.attachment, global);
        let filtered = self.the_content_filters(content);
        self.attachment = outer;
        filtered
    }

    /// The `the_content` filters on `content`, `]]>` escaped first.
    pub(crate) fn the_content_filters(&mut self, content: &[u8]) -> Vec<u8> {
        let content = replace(content, b"]]>", b"]]&gt;");
        self.apply_the_content(&content, &THE_CONTENT_PRIORITIES)
    }

    /// `apply_filters( 'the_content', $content )`: core's callbacks at
    /// `priorities` in order, with those extensions added among them.
    pub(crate) fn apply_the_content(&mut self, content: &[u8], priorities: &[i32]) -> Vec<u8> {
        let (mut stage, mut blocks) = (0, false);
        let global = self.global();
        let mut run = |upto: Option<i32>, mut value: Vec<u8>| {
            while let Some(&priority) = priorities.get(stage) {
                if upto.is_some_and(|upto| priority > upto) {
                    break;
                }
                value = match priority {
                    // `WP_Embed` runs before `do_blocks()`.
                    8 => {
                        let hooked = self.hooked_the_content(&value);
                        self.embeds(&hooked)
                    }
                    9 => self.do_blocks(&value, &mut blocks),
                    _ => self.content_stage(priority, &value, !blocks),
                };
                stage += 1;
            }
            value
        };
        let in_the_content = crate::global::Global {
            in_the_content: true,
            ..global
        };
        let filtered = publishing(in_the_content, || {
            hooks::apply_filters_core("the_content", content.to_vec(), &mut run)
        });
        // `_restore_wpautop_hook()` puts wpautop() back last, for the content after.
        self.autop_restored |= blocks;
        filtered
    }

    /// `apply_block_hooks_to_content_from_post_object()`, which core adds
    /// to `the_content` at 8, for the post being rendered.
    fn hooked_the_content(&self, content: &[u8]) -> Vec<u8> {
        let post = self
            .context
            .post_id
            .and_then(|id| self.context.site.post(id));
        let Some(post) = post.filter(|_| crate::block_hooks::active()) else {
            return content.to_vec();
        };
        let ignored = self
            .context
            .site
            .post_meta(post.id, "_wp_ignored_hooked_blocks");
        crate::block_hooks::from_post_object(
            content,
            (&post.post_type, ignored.as_deref()),
            &crate::post::wp_post(&post),
            crate::block_hooks::Callback::Insert,
            self.context.theme.slug().as_bytes(),
        )
        .content
    }

    /// `do_blocks()`, unless an extension took it off `the_content`. It takes
    /// `wpautop()` off for content with blocks.
    fn do_blocks(&mut self, content: &[u8], blocks: &mut bool) -> Vec<u8> {
        if hooks::core_removed("the_content", "do_blocks", 9) {
            return content.to_vec();
        }
        let outer = self.context.loading.in_the_content;
        self.context.loading.in_the_content = true;
        let rendered = self.render_top_level(content);
        self.context.loading.in_the_content = outer;
        *blocks = contains(content, b"<!-- wp:");
        rendered
    }

    /// The callbacks core adds to `the_content` at `priority` from 10 on,
    /// but those an extension took off.
    fn content_stage(&mut self, priority: i32, content: &[u8], autop: bool) -> Vec<u8> {
        let site = self.context.site;
        let autop = autop && !hooks::core_removed("the_content", "wpautop", priority);
        let autop_restored = self.autop_restored;
        let autop_at = |restored: bool, content: Vec<u8>| {
            if autop && restored == autop_restored {
                wpautop(&content, true)
            } else {
                content
            }
        };
        let content = content.to_vec();
        let off = |function: &str| hooks::core_removed("the_content", function, priority);
        match priority {
            10 => {
                let registered = Tags::now();
                let registered = registered.all();
                let content = unless(off("wptexturize"), content, |text| {
                    wptexturize(&text, &registered)
                });
                let content = autop_at(false, content);
                let content = unless(off("shortcode_unautop"), content, |text| {
                    shortcode_unautop(&text, &registered)
                });
                let content = match self.attachment.clone() {
                    Some(post) => {
                        let prepended = match self.video_attachment(&post) {
                            Some(player) => [player, b"\n".to_vec()].concat(),
                            None => prepend_attachment(
                                site,
                                &self.context.loading,
                                &post,
                                &self.audio_instances,
                                &mut self.assets,
                            ),
                        };
                        [prepended, content].concat()
                    }
                    None => content,
                };
                let content = unless(off("wp_replace_insecure_home_url"), content, |text| {
                    replace_insecure_home_url(site, &text)
                });
                autop_at(true, content)
            }
            11 => {
                let content = unless(off("capital_p_dangit"), content, |text| {
                    capital_p_dangit(&text)
                });
                unless(off("do_shortcode"), content, |text| {
                    // `doing_filter( 'the_content' )` for the images shortcodes make.
                    let outer = std::mem::replace(&mut self.context.loading.in_the_content, true);
                    let done = self.do_shortcode(&text);
                    self.context.loading.in_the_content = outer;
                    done
                })
            }
            12 => unless(off("wp_filter_content_tags"), content, |text| {
                wp_filter_content_tags(site, &self.context.loading, &text)
            }),
            _ => unless(off("convert_smilies"), content, |text| {
                site_smilies(site, &text)
            }),
        }
    }
}

/// `content` as it is when `removed` (an extension took the callback off),
/// else what `run` makes of it.
fn unless(removed: bool, content: Vec<u8>, run: impl FnOnce(Vec<u8>) -> Vec<u8>) -> Vec<u8> {
    if removed { content } else { run(content) }
}

/// The priorities at which core adds callbacks to `the_content`: `WP_Embed`
/// at 8, `do_blocks` at 9, the formatting at 10, `do_shortcode` at 11,
/// `wp_filter_content_tags` at 12 and `convert_smilies` at 20.
pub(crate) const THE_CONTENT_PRIORITIES: [i32; 6] = [8, 9, 10, 11, 12, 20];

/// `get_the_content()` for the main loop's post: the password form for a
/// protected post, else the requested page of the content, whole on a
/// singular request or in a feed and up to its more tag elsewhere, with a
/// more link unless `more_link` is false (an empty `$more_link_text`).
pub(crate) fn get_the_content(renderer: &Renderer<'_>, post: &Post, more_link: bool) -> Vec<u8> {
    let context = &renderer.context;
    if context.password_required(post) {
        return password_form(renderer, post);
    }
    let pages = split_pages(&post.content);
    let page = usize::try_from(context.request.page)
        .unwrap_or(1)
        .clamp(1, pages.len());
    let content = pages.get(page - 1).map_or(&[][..], Vec::as_slice);
    let Some((start, end)) = more_tag(content) else {
        return content.to_vec();
    };
    // The more tag's own text, as `<!--more Read on-->` gives it.
    let label = hyscribe_kses::strip_tags(&hyscribe_kses::wp_kses_no_null(
        hyscribe_phpser::php_trim(content.get(start + 8..end - 3).unwrap_or_default()),
    ));
    let (teaser, rest) = (
        content.get(..start).unwrap_or_default(),
        content.get(end..).unwrap_or_default(),
    );
    let without_delimiters = |part: &[u8]| remove_more_delimiters(content, part);
    let (teaser, rest) = (without_delimiters(teaser), without_delimiters(rest));
    if shows_more(context.request, post) {
        let teaser = if contains(&post.content, b"<!--noteaser-->") && page == 1 {
            Vec::new()
        } else {
            teaser
        };
        return [
            &teaser[..],
            format!("<span id=\"more-{}\"></span>", post.id).as_bytes(),
            &rest,
        ]
        .concat();
    }
    if !more_link {
        return teaser;
    }
    let link_text = if label.is_empty() {
        // `the_title_attribute()`.
        let title = esc_attr(&hyscribe_kses::strip_tags(&the_title(post)));
        format!("<span aria-label=\"Continue reading {title}\">(more&hellip;)</span>").into_bytes()
    } else {
        label
    };
    let link = renderer_permalink(renderer, post);
    let element = [
        &b" <a href=\""[..],
        &link,
        format!("#more-{}\" class=\"more-link\">", post.id).as_bytes(),
        &link_text,
        b"</a>",
    ]
    .concat();
    let element = hooks::apply_filters("the_content_more_link", element, &[&link_text]);
    [&teaser[..], &element].concat()
}

/// A part of `content` without `core/more` block delimiters, which
/// `get_the_content()` removes when the content has that block.
fn remove_more_delimiters(content: &[u8], part: &[u8]) -> Vec<u8> {
    if !contains(content, b"<!-- wp:more") {
        return part.to_vec();
    }
    let mut out = Vec::with_capacity(part.len());
    let mut rest = part;
    for _ in 0..=part.len() {
        // `/<!-- \/?wp:more(.*?) -->/`: the earliest delimiter of either kind.
        let open = ["<!-- wp:more", "<!-- /wp:more"]
            .iter()
            .filter_map(|d| rest.windows(d.len()).position(|w| w == d.as_bytes()))
            .min();
        let Some(at) = open else {
            break;
        };
        let after = rest.get(at..).unwrap_or_default();
        let Some(close) = after.windows(4).position(|w| w == b" -->") else {
            break;
        };
        out.extend_from_slice(rest.get(..at).unwrap_or_default());
        rest = after.get(close + 4..).unwrap_or_default();
    }
    out.extend_from_slice(rest);
    out
}

/// generate_postdata()'s `$more`: the whole post when it is the one asked
/// for, and in feeds.
fn shows_more(request: &Request, post: &Post) -> bool {
    request.singular && request.queried_object_id == post.id || request.feed
}

/// `wp_link_pages()` for `post`: a link to each of its pages, the one shown
/// marked current unless only its teaser shows.
pub(crate) fn wp_link_pages(renderer: &Renderer<'_>, post: &Post) -> Vec<u8> {
    let count = split_pages(&post.content).len();
    if count < 2 {
        return Vec::new();
    }
    let request = renderer.context.request;
    // The global `$page`, which only get_the_content() clamps.
    let page = usize::try_from(request.page).unwrap_or(1).max(1);
    let more = shows_more(request, post);
    let permalink = renderer_permalink(renderer, post);
    let mut out = b"<p class=\"post-nav-links\">Pages:".to_vec();
    for i in 1..=count {
        let number = i.to_string();
        out.push(b' ');
        if i != page || !more && page == 1 {
            let url = if i == 1 {
                permalink.clone()
            } else {
                crate::permalinks::post_page(renderer.context.site, post, &permalink, i)
            };
            // get_preview_post_link() on a preview.
            let url = if request.preview {
                add_query_arg(&[(b"preview", Some(b"true"))], &url)
            } else {
                url
            };
            out.extend_from_slice(
                &[
                    b"<a href=\"",
                    &esc_url(&url)[..],
                    b"\" class=\"post-page-numbers\">",
                    number.as_bytes(),
                    b"</a>",
                ]
                .concat(),
            );
        } else {
            out.extend_from_slice(format!("<span class=\"post-page-numbers current\" aria-current=\"page\">{number}</span>").as_bytes());
        }
    }
    out.extend_from_slice(b"</p>");
    out
}

fn renderer_permalink(renderer: &Renderer<'_>, post: &Post) -> Vec<u8> {
    crate::permalinks::permalink(renderer.context.site, post)
}

/// The pages of a post's content, split at `<!--nextpage-->` as
/// `generate_postdata()` splits them.
fn split_pages(content: &[u8]) -> Vec<Vec<u8>> {
    const BREAK: &[u8] = b"<!--nextpage-->";
    if !contains(content, BREAK) {
        return vec![content.to_vec()];
    }
    // generate_postdata() takes the newlines and block delimiters around
    // each break away first.
    let mut content = content.to_vec();
    for (from, to) in [
        (&b"\n<!--nextpage-->\n"[..], BREAK),
        (b"\n<!--nextpage-->", BREAK),
        (b"<!--nextpage-->\n", BREAK),
        (b"<!-- wp:nextpage -->", b""),
        (b"<!-- /wp:nextpage -->", b""),
    ] {
        content = replace(&content, from, to);
    }
    let content = content.strip_prefix(BREAK).unwrap_or(&content);
    let mut pages = Vec::new();
    let mut rest = content;
    for _ in 0..=content.len() {
        match rest.windows(BREAK.len()).position(|w| w == BREAK) {
            Some(at) => {
                pages.push(rest.get(..at).unwrap_or_default().to_vec());
                rest = rest.get(at + BREAK.len()..).unwrap_or_default();
            }
            None => break,
        }
    }
    pages.push(rest.to_vec());
    pages
}

/// Where the first `<!--more ...-->` starts and ends.
fn more_tag(content: &[u8]) -> Option<(usize, usize)> {
    let start = content.windows(8).position(|w| w == b"<!--more")?;
    let end = content
        .get(start..)
        .unwrap_or_default()
        .windows(3)
        .position(|w| w == b"-->")?
        + start
        + 3;
    Some((start, end))
}

/// `wp_get_raw_referer()`: the `_wp_http_referer` query var when it is a
/// string that is not empty, else the `Referer` header when that is not.
fn raw_referer(request: &Request) -> Option<&[u8]> {
    let given = request
        .get
        .get_str("_wp_http_referer")
        .and_then(Value::as_bytes)
        .filter(|referer| !is_empty_string(referer));
    given.or(request
        .referer
        .as_deref()
        .filter(|referer| !is_empty_string(referer)))
}

/// `get_the_password_form()`: the form, with the message
/// of a wrong password when the visitor comes back to the post's own
/// address with a password cookie that did not open it.
pub(crate) fn password_form(renderer: &Renderer<'_>, post: &Post) -> Vec<u8> {
    let site = renderer.context.site;
    let request = renderer.context.request;
    let action = esc_url(
        &[
            &site.option("siteurl").unwrap_or_default()[..],
            b"/wp-login.php?action=postpass",
        ]
        .concat(),
    );
    let permalink = renderer_permalink(renderer, post);
    let id = post.id;
    let wrong = request.postpass.is_some() && raw_referer(request) == Some(&permalink[..]);
    let args = |message: &[u8]| vec![wp_post(post), Value::String(message.to_vec())];
    let message = if wrong {
        hooks::apply_filters_among_with(
            "the_password_form_incorrect_password",
            Value::String(b"Invalid password.".to_vec()),
            || vec![wp_post(post)],
            Vec::new(),
        )
        .to_php_string()
    } else {
        Vec::new()
    };
    let (class, aria, invalid) = if wrong {
        (
            " password-form-error".to_string(),
            format!(" aria-describedby=\"error-pwbox-{id}\""),
            format!(
                "<div class=\"post-password-form-invalid-password\" role=\"alert\"><p id=\"error-pwbox-{id}\">{}</p></div>",
                String::from_utf8_lossy(&message)
            ),
        )
    } else {
        Default::default()
    };
    let redirect = esc_attr(&permalink);
    // Only a block theme's button is a block button.
    let (open, button_class, close) = if site.block_theme() {
        (
            "<span class=\"wp-block-button\">",
            " class=\"wp-block-button__link wp-element-button\"",
            "</span>",
        )
    } else {
        ("", "", "")
    };
    let form = format!(
        "<form action=\"{}\" class=\"post-password-form{class}\" method=\"post\"><input type=\"hidden\" name=\"redirect_to\" value=\"{redirect}\" />{invalid}\n\
         \t<p>This content is password-protected. To view it, please enter the password below.</p>\n\
         \t<p><label for=\"pwbox-{id}\">Password: <input name=\"post_password\" id=\"pwbox-{id}\" type=\"password\" spellcheck=\"false\" required size=\"20\"{aria} /></label> \
         {open}<input type=\"submit\" name=\"Submit\"{button_class} value=\"Enter\" />{close}</p></form>\n\t",
        String::from_utf8_lossy(&action)
    );
    let form = hooks::apply_filters_among_with(
        "the_password_form",
        Value::String(form.into_bytes()),
        || args(&message),
        Vec::new(),
    );
    form.to_php_string()
}

/// `wp_replace_insecure_home_url()`: links to the site's HTTP address
/// become HTTPS, escaped slashes included, when
/// `wp_should_replace_insecure_home_url()` says so.
pub(crate) fn replace_insecure_home_url(site: &dyn Site, content: &[u8]) -> Vec<u8> {
    let Some(https) = https_home_url(site) else {
        return content.to_vec();
    };
    let http = replace(&https, b"https://", b"http://");
    let escaped = |url: &[u8]| replace(url, b"/", b"\\/");
    replace(
        &replace(content, &http, &https),
        &escaped(&http),
        &escaped(&https),
    )
}

/// `home_url( '', 'https' )` when `wp_should_replace_insecure_home_url()`:
/// home and siteurl on HTTPS, on the same host, and the
/// `https_migration_required` option set. `home_url()` is the home as
/// rendering reads it everywhere, with its stored scheme: as PHP builds it
/// when `is_ssl()` is false, so a stored `http://` home on a request PHP
/// sees as HTTPS is the one difference. It is trimmed, as `site_url()`
/// trims siteurl; `wp_is_site_url_using_https()` reads siteurl's scheme as
/// stored.
fn https_home_url(site: &dyn Site) -> Option<Vec<u8>> {
    let home = site.home_url();
    let siteurl = site.option("siteurl").unwrap_or_default();
    let https = |url: &[u8]| url_scheme(url).as_deref() == Some(b"https".as_slice());
    let required = || match site.option("https_migration_required") {
        None => false,
        Some(stored) => match maybe_unserialize(&stored) {
            Maybe::Plain(text) => !is_empty_string(text),
            Maybe::Value(value) => !value.is_empty(),
            Maybe::Invalid(_) => false,
        },
    };
    let trimmed = php_trim(&home);
    (https(&home)
        && https(&siteurl)
        && url_host(trimmed) == url_host(php_trim(&siteurl))
        && required())
    .then(|| trimmed.to_vec())
}

#[cfg(test)]
mod tests;
