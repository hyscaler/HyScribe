// SPDX-License-Identifier: AGPL-3.0-or-later

//! The Site Icon on wp_head, the admin and login screens, and favicon.ico.

use hyscribe_kses::esc_url;
use hyscribe_model::hooks::{Core, apply_filters_taking_any, do_action};
use hyscribe_phpser::{Key, Value, is_empty_string};

use crate::attachment::{Size, src_filtered};
use crate::formatting::{set_url_scheme, with_scheme};
use crate::site::Site;

/// The attachment URL of get_site_icon_url(), before the fallback and filter.
fn attachment(site: &dyn Site, size: i64) -> Option<Vec<u8>> {
    let id = Value::String(site.option("site_icon")?).to_int();
    let id = u64::try_from(id).ok().filter(|id| *id != 0)?;
    let size = if size >= 512 {
        Size::Named("full")
    } else {
        Size::Dimensions {
            width: size,
            height: size,
            original_ratio: false,
        }
    };
    let (url, _, _) = src_filtered(site, id, size, None)?;
    if is_empty_string(&url) {
        return None;
    }
    if site.home_url().starts_with(b"https:") {
        Some(with_scheme(&url, b"https"))
    } else {
        Some(url)
    }
}

/// The fallback passes through the same filter, even when it is empty.
fn filtered(url: Vec<u8>, size: i64) -> Vec<u8> {
    apply_filters_taking_any("get_site_icon_url", Value::String(url), || {
        vec![Value::Int(size), Value::Int(0)]
    })
    .to_php_string()
}

/// The location do_favicon() gives wp_redirect().
pub fn favicon_url(site: &dyn Site) -> Vec<u8> {
    do_action("do_faviconico", &[]);
    let url = attachment(site, 32).unwrap_or_else(|| {
        let logo = format!(
            "{}/wp-includes/images/w-logo-gray-white-bg.png",
            super::footer::siteurl(site)
        );
        set_url_scheme(site, logo.as_bytes())
    });
    filtered(url, 32)
}

pub(super) fn wp_site_icon(site: &dyn Site) -> Core<'_> {
    Core::at(99, move || {
        if super::removed("wp_site_icon", 99) {
            return Vec::new();
        }
        site_icon_tags(&|size| attachment(site, size), site.customize_preview()).into_bytes()
    })
}

/// wp_site_icon() with the attachment URL at each size. A Customizer
/// preview always has a 32 pixel link for the frame to update.
pub fn site_icon_tags(icon: &dyn Fn(i64) -> Option<Vec<u8>>, preview: bool) -> String {
    let url = |size| filtered(icon(size).unwrap_or_default(), size);
    if is_empty_string(&url(512)) && !preview {
        return String::new();
    }
    let tags = [
        (32, r#"<link rel="icon" href="%s" sizes="32x32" />"#),
        (192, r#"<link rel="icon" href="%s" sizes="192x192" />"#),
        (180, r#"<link rel="apple-touch-icon" href="%s" />"#),
        (
            270,
            r#"<meta name="msapplication-TileImage" content="%s" />"#,
        ),
    ];
    let mut meta = Vec::new();
    for (size, tag) in tags {
        let mut src = url(size);
        if is_empty_string(&src) {
            if size != 32 || !preview {
                continue;
            }
            src = b"/favicon.ico".to_vec();
        }
        let tag = tag.replace("%s", &String::from_utf8_lossy(&esc_url(&src)));
        meta.push(Value::String(tag.into_bytes()));
    }
    let tags = Value::Array((0..).map(Key::Int).zip(meta).collect());
    let tags = apply_filters_taking_any("site_icon_meta_tags", tags, Vec::new);
    let mut out = String::new();
    for (_, tag) in tags.as_array().unwrap_or_default() {
        if !tag.is_empty() {
            out.push_str(&String::from_utf8_lossy(&tag.to_php_string()));
            out.push('\n');
        }
    }
    out
}
