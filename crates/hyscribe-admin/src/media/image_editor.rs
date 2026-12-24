// SPDX-License-Identifier: AGPL-3.0-or-later

//! `wp_image_editor()`: the panel the Edit Image button opens, which
//! `wp_ajax_image_editor()` sends as the `html` of its answer.

use hyscribe_phpser::{Value, float_to_string, wp_basename};

mod template;

/// The note above the panel: what a save or a restore answered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Note<'a> {
    /// `$msg->error`.
    Error(&'a str),
    /// `$msg->msg`.
    Msg(&'a str),
}

/// The thumbnail the settings show, where `image_edit_thumbnails_separately`
/// is on and the image has one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Thumbnail<'a> {
    /// `esc_url( $thumb['url'] )`.
    pub url: &'a str,
    /// `wp_constrain_dimensions( ..., 160, 120 )`: the width and height.
    pub size: (i64, i64),
}

/// What `wp_image_editor()` reads.
pub struct Panel<'a> {
    /// The attachment's ID.
    pub id: u64,
    /// `wp_create_nonce( "image_editor-$id" )`.
    pub nonce: &'a str,
    /// `esc_url( admin_url( 'admin-ajax.php', 'relative' ) )`.
    pub ajax: &'a str,
    /// `wp_get_attachment_metadata( $id )`.
    pub meta: &'a Value,
    /// `get_post_meta( $id, '_wp_attachment_backup_sizes', true )`.
    pub backup_sizes: &'a Value,
    /// Whether the image editor rotates the attachment's type.
    pub rotate: bool,
    /// The message of the edit just made.
    pub note: Option<Note<'a>>,
    /// `rand( 1, 99999 )`, the preview URL's cache breaker.
    pub rand: u32,
    /// The thumbnail settings, which only a filter turns on.
    pub thumbnail: Option<Thumbnail<'a>>,
}

/// Whether the original is not the file the attachment shows now.
fn can_restore(meta: &Value, backup_sizes: &Value) -> bool {
    let original = backup_sizes
        .get_str("full-orig")
        .and_then(|full| full.get_str("file"));
    let file = meta.get_str("file");
    match (original, file) {
        (Some(original), Some(file)) => {
            wp_basename(&file.to_php_string()) != original.to_php_string()
        }
        _ => false,
    }
}

/// `template` with each `@NAME@` of `values` replaced in one pass, so a
/// value is never searched for another's name.
fn fill(template: &str, values: &[(&str, &str)]) -> String {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some((head, tail)) = rest.split_once('@') {
        out.push_str(head);
        let named = values.iter().find_map(|(name, value)| {
            let after = tail.strip_prefix(name)?.strip_prefix('@')?;
            Some((*value, after))
        });
        match named {
            Some((value, after)) => {
                out.push_str(value);
                rest = after;
            }
            None => {
                out.push('@');
                rest = tail;
            }
        }
    }
    out.push_str(rest);
    out
}

/// The panel's HTML; `None` where the metadata holds no width and height,
/// which PHP answers with `die()`.
pub fn image_editor(panel: &Panel<'_>) -> Option<String> {
    let set = |name| {
        panel
            .meta
            .get_str(name)
            .filter(|value| !matches!(value, Value::Null))
    };
    let (width, height) = (set("width")?, set("height")?);
    let big = width.to_float().max(height.to_float());
    let sizer = float_to_string(600.0 / big.max(600.0));
    let note = match panel.note {
        Some(Note::Error(error)) => {
            format!("<div class='notice notice-error' role='alert'><p>{error}</p></div>")
        }
        Some(Note::Msg(msg)) => {
            format!("<div class='notice notice-success' role='alert'><p>{msg}</p></div>")
        }
        None => String::new(),
    };
    let (rotate, rotate_note) = match panel.rotate {
        true => (template::ROTATE_ON, template::NOTE_ON),
        false => (template::ROTATE_OFF, template::NOTE_OFF),
    };
    let restore = match can_restore(panel.meta, panel.backup_sizes) {
        true => template::RESTORE,
        false => "",
    };
    let html = [
        template::HEAD,
        rotate,
        template::MID1,
        rotate_note,
        template::MID2,
        restore,
        template::TAIL,
        if panel.thumbnail.is_some() {
            template::THUMBNAILS
        } else {
            ""
        },
        template::TAIL_END,
    ]
    .concat();
    let text = |value: &Value| String::from_utf8_lossy(&value.to_php_string()).into_owned();
    let id = panel.id.to_string();
    let rand = panel.rand.to_string();
    let (thumb_w, thumb_h) = panel.thumbnail.map_or((0, 0), |thumb| thumb.size);
    let (thumb_w, thumb_h) = (thumb_w.to_string(), thumb_h.to_string());
    let values = [
        ("THUMB_URL", panel.thumbnail.map_or("", |thumb| thumb.url)),
        ("THUMB_W", thumb_w.as_str()),
        ("THUMB_H", thumb_h.as_str()),
        ("NOTE", note.as_str()),
        ("ID", id.as_str()),
        ("NONCE", panel.nonce),
        ("SIZER", sizer.as_str()),
        ("AJAX", panel.ajax),
        ("RAND", rand.as_str()),
        ("W", &text(width)),
        ("H", &text(height)),
    ];
    let html = fill(&html, &values);
    Some(html)
}

#[cfg(test)]
mod tests;
