// SPDX-License-Identifier: AGPL-3.0-or-later

//! The media item the uploader asks `async-upload.php` for once a file is
//! stored (`fetch=3`): its thumbnail, title, file name, and the links to
//! edit it and copy its URL.

use hyscribe_kses::{esc_html, esc_url};
use hyscribe_phpser::is_empty_string;

use crate::admin_bar::html_excerpt;
use crate::list_table::fill;

const ITEM: &str = include_str!("fetch-item.html");

/// What the item shows of an attachment.
pub struct Item<'a> {
    /// The URL of its thumbnail, or of its type's icon, as `wp_get_attachment_image_src()` gives it.
    pub thumbnail: Option<&'a [u8]>,
    /// `post_title`.
    pub title: &'a [u8],
    /// The base name of its attached file.
    pub file: &'a [u8],
    /// `get_edit_post_link()`, for a user who may edit it.
    pub edit: Option<&'a [u8]>,
    /// `wp_get_attachment_url()`.
    pub url: &'a [u8],
}

/// `async-upload.php`'s answer to `fetch=3`.
pub fn media_item(item: &Item<'_>) -> String {
    let lossy = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
    let thumbnail = item.thumbnail.map_or_else(String::new, |src| {
        format!(
            "<img class=\"pinkynail\" src=\"{}\" alt=\"\" />",
            lossy(&esc_url(src))
        )
    });
    // The title is never empty, but the file name stands in for one.
    let title = if is_empty_string(item.title) {
        item.file
    } else {
        item.title
    };
    let excerpt = html_excerpt(&lossy(title), 60, "&hellip;");
    let edit = match item.edit {
        Some(link) => format!(
            "<a class=\"edit-attachment\" href=\"{}\">Edit</a>",
            lossy(&esc_url(link))
        ),
        None => "<span class=\"edit-attachment\">Success</span>".to_string(),
    };
    fill(
        ITEM,
        &[
            ("thumb", thumbnail),
            ("title", esc_html(excerpt.as_bytes())),
            ("file", esc_html(item.file)),
            ("edit", edit),
            ("url", lossy(&esc_url(item.url))),
        ],
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item<'a>(title: &'a [u8], edit: Option<&'a [u8]>) -> Item<'a> {
        Item {
            thumbnail: Some(b"http://x.test/a-150x150.jpg"),
            title,
            file: b"a\"b.jpg",
            edit,
            url: b"http://x.test/a.jpg",
        }
    }

    #[test]
    fn an_editor_gets_the_edit_link() {
        let html = media_item(&item(
            b"Pic",
            Some(b"http://x.test/post?post=5&amp;action=edit"),
        ));
        assert!(html.starts_with("\t\t\t<div class=\"media-item-wrapper\">\n"));
        assert!(html.contains("<img class=\"pinkynail\" src=\"http://x.test/a-150x150.jpg\" alt=\"\" />\t\t\t\t\t<div class=\"filename new\">"));
        assert!(html.contains("<strong>Pic</strong>"));
        assert!(html.contains(
            "<span class=\"media-list-subtitle word-wrap-break-word\">a&quot;b.jpg</span>"
        ));
        assert!(html.contains("<a class=\"edit-attachment\" href=\"http://x.test/post?post=5&#038;action=edit\">Edit</a>"));
        assert!(html.contains("data-clipboard-text=\"http://x.test/a.jpg\""));
        assert!(html.ends_with("</div>\n\t\t\t"));
    }

    #[test]
    fn others_get_success_and_an_empty_title_the_file_name() {
        for title in [&b""[..], b"0"] {
            let html = media_item(&item(title, None));
            assert!(html.contains("<span class=\"edit-attachment\">Success</span>"));
            assert!(html.contains("<strong>a&quot;b.jpg</strong>"));
        }
    }

    #[test]
    fn a_long_title_is_cut_and_a_missing_thumbnail_left_out() {
        let long = "x".repeat(70);
        let mut shown = item(long.as_bytes(), None);
        shown.thumbnail = None;
        let html = media_item(&shown);
        assert!(html.contains(&format!("<strong>{}&hellip;</strong>", "x".repeat(60))));
        assert!(!html.contains("pinkynail"));
    }
}
