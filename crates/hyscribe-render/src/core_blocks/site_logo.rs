// SPDX-License-Identifier: AGPL-3.0-or-later

//! The site logo block, `render_block_core_site_logo()` over
//! `get_custom_logo()`: the logo image at its full size, or scaled to the
//! block's width, linked home.

use hyscribe_html::{Attribute, TagProcessor};
use hyscribe_kses::{esc_html, esc_url};
use hyscribe_model::hooks::apply_filters;
use hyscribe_phpser::{Maybe, Value, is_empty_string, maybe_unserialize};

use super::{Block, Context};
use crate::attachment::{ImageOptions, attachment_is_image, wp_get_attachment_image};
use crate::formatting::{CORE_SHORTCODE_TAGS, convert_chars, find, wptexturize};
use crate::media::Loading;
use crate::site::{Request, Site};

/// `render_block_core_site_logo()`.
pub(super) fn site_logo(context: &Context<'_>, block: &Block<'_>) -> Vec<u8> {
    let width = block.attribute("width").filter(|width| !width.is_empty());
    // The filter the block puts on `wp_get_attachment_image_src`.
    let resize = |image_width: i64, image_height: i64| {
        let width = width.map_or(0.0, Value::to_float);
        let height = width / (image_width as f64 / image_height as f64);
        (width as i64, height as i64)
    };
    let options = ImageOptions {
        resize: width.map(|_| &resize as &dyn Fn(i64, i64) -> (i64, i64)),
        ..ImageOptions::default()
    };
    let logo = custom_logo(
        (context.site, context.request),
        (context.theme.slug(), false),
        &context.loading,
        &options,
    );
    if logo.is_empty() {
        return Vec::new();
    }
    let is_link = block.attribute("isLink").is_some_and(|v| !v.is_empty());
    let logo = if !is_link {
        unlink(&logo)
    } else if block
        .attribute("linkTarget")
        .map(Value::to_php_string)
        .as_deref()
        == Some(b"_blank")
    {
        // Only a first link whose `rel` is "home" is ours to label.
        let mut tags = TagProcessor::new(&logo);
        tags.next_tag(Some(b"a"), None);
        if tags.get_attribute(b"rel") == Some(Attribute::Value(b"home".to_vec())) {
            tags.set_attribute(b"aria-label", b"(Home link, opens in a new tab)");
            tags.set_attribute(b"target", b"_blank");
        }
        tags.get_updated_html().to_vec()
    } else {
        logo
    };
    let class: &[u8] = if width.is_none() {
        b"is-default-size"
    } else {
        b""
    };
    [
        format!("<div {}>", block.wrapper(context, class)).as_bytes(),
        &logo,
        b"</div>",
    ]
    .concat()
}

/// `get_custom_logo()` for the theme `stylesheet`, which supports the
/// custom logo's `unlink-homepage-logo` when `unlink`.
pub(crate) fn custom_logo(
    page: (&dyn Site, &Request),
    theme: (&str, bool),
    loading: &Loading,
    options: &ImageOptions<'_>,
) -> Vec<u8> {
    let logo = unfiltered_logo(page, theme, loading, options);
    apply_filters("get_custom_logo", logo, &[&0_i64])
}

fn unfiltered_logo(
    (site, request): (&dyn Site, &Request),
    (stylesheet, unlink): (&str, bool),
    loading: &Loading,
    options: &ImageOptions<'_>,
) -> Vec<u8> {
    let home = esc_url(&[&site.home_url()[..], b"/"].concat());
    let Some(id) = logo(site, stylesheet) else {
        if !site.customize_preview() {
            return Vec::new();
        }
        // The Customizer's frame needs the element to put a logo in.
        return [
            &b"<a href=\""[..],
            &home,
            b"\" class=\"custom-logo-link\" style=\"display:none;\"><img class=\"custom-logo\" alt=\"\" /></a>",
        ]
        .concat();
    };
    let mut attr: Vec<(&str, Vec<u8>)> =
        vec![("class", b"custom-logo".to_vec()), ("loading", Vec::new())];
    // On the front page an unlinked logo has an empty `alt`.
    let unlinked = unlink && request.front_page && !request.is_paged();
    let alt = site
        .post_meta(id, "_wp_attachment_image_alt")
        .unwrap_or_default();
    if unlinked {
        attr.push(("alt", Vec::new()));
    } else if is_empty_string(&alt) {
        // `get_bloginfo( 'name', 'display' )`.
        let name = site.option("blogname").unwrap_or_default();
        let name = convert_chars(&wptexturize(&name, &CORE_SHORTCODE_TAGS));
        attr.push(("alt", esc_html(&name).into_bytes()));
    }
    let image = wp_get_attachment_image(site, loading, id, "full", &attr, options);
    if image.is_empty() {
        return image;
    }
    if unlinked {
        return [
            &b"<span class=\"custom-logo-link\">"[..],
            &image,
            b"</span>",
        ]
        .concat();
    }
    let current = !request.is_paged() && request.is_site_home(site);
    [
        b"<a href=\"".as_slice(),
        &home,
        b"\" class=\"custom-logo-link\" rel=\"home\"",
        if current {
            b" aria-current=\"page\""
        } else {
            b""
        },
        b">",
        &image,
        b"</a>",
    ]
    .concat()
}

/// `has_custom_logo()`: the logo's attachment, when it is an image.
pub(crate) fn logo(site: &dyn Site, stylesheet: &str) -> Option<u64> {
    let id = u64::try_from(logo_id(site, stylesheet).to_int()).unwrap_or(0);
    let post = site.post(id)?;
    attachment_is_image(site, &post).then_some(id)
}

/// The `site_logo` option, which `_override_custom_logo_theme_mod()` puts
/// before the theme's `custom_logo` mod.
fn logo_id(site: &dyn Site, stylesheet: &str) -> Value {
    if let Some(logo) = site.option("site_logo") {
        return Value::String(logo);
    }
    let name = format!("theme_mods_{stylesheet}");
    let mods = site.option(&name).unwrap_or_default();
    match maybe_unserialize(&mods) {
        Maybe::Value(mods) => mods.get_str("custom_logo").cloned().unwrap_or(Value::Null),
        _ => Value::Null,
    }
}

/// `preg_replace( '#<a.*?>(.*?)</a>#i', '\1', $logo )` for the logo's own
/// markup, which has no line breaks.
fn unlink(logo: &[u8]) -> Vec<u8> {
    let lower = logo.to_ascii_lowercase();
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(start) = find(&lower, at, b"<a") {
        let opened = find(&lower, start + 2, b">");
        let closed = opened.and_then(|end| Some((end, find(&lower, end, b"</a>")?)));
        let Some((end, close)) = closed else {
            break;
        };
        out.extend_from_slice(logo.get(at..start).unwrap_or_default());
        out.extend_from_slice(logo.get(end + 1..close).unwrap_or_default());
        at = close + 4;
    }
    out.extend_from_slice(logo.get(at..).unwrap_or_default());
    out
}

#[cfg(test)]
mod tests;
