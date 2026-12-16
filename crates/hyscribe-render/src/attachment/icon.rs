// SPDX-License-Identifier: AGPL-3.0-or-later

//! `wp_mime_type_icon()`: the icon of an attachment that is no image.

use super::wp_basename;

/// `wp_get_ext_types()`, less the images, which have no icon.
const EXT_TYPES: [(&str, &[&str]); 8] = [
    (
        "audio",
        &[
            "aac", "ac3", "aif", "aiff", "flac", "m3a", "m4a", "m4b", "mka", "mp1", "mp2", "mp3",
            "ogg", "oga", "ram", "wav", "wma",
        ],
    ),
    (
        "video",
        &[
            "3g2", "3gp", "3gpp", "asf", "avi", "divx", "dv", "flv", "m4v", "mkv", "mov", "mp4",
            "mpeg", "mpg", "mpv", "ogm", "ogv", "qt", "rm", "vob", "wmv",
        ],
    ),
    (
        "document",
        &[
            "doc", "docx", "docm", "dotm", "odt", "pages", "pdf", "xps", "oxps", "rtf", "wp",
            "wpd", "psd", "xcf",
        ],
    ),
    (
        "spreadsheet",
        &["numbers", "ods", "xls", "xlsx", "xlsm", "xlsb"],
    ),
    (
        "interactive",
        &[
            "swf", "key", "ppt", "pptx", "pptm", "pps", "ppsx", "ppsm", "sldx", "sldm", "odp",
        ],
    ),
    ("text", &["asc", "csv", "tsv", "txt"]),
    (
        "archive",
        &[
            "bz2", "cab", "dmg", "gz", "rar", "sea", "sit", "sqx", "tar", "tgz", "zip", "7z",
        ],
    ),
    ("code", &["css", "htm", "html", "php", "js"]),
];

/// `wp_mime_type_icon( $id, '.svg' )`'s icon name: the type of the file's
/// extension or of its MIME type that has an icon, else the default one.
pub fn icon_name(file: &[u8], mime: &str) -> &'static str {
    let name = wp_basename(file);
    let extension = name
        .rsplit(|b| *b == b'.')
        .next()
        .filter(|e| e.len() < name.len())
        .map(|e| String::from_utf8_lossy(e).to_ascii_lowercase())
        .unwrap_or_default();
    let ext_type = EXT_TYPES
        .iter()
        .find(|(_, extensions)| extensions.contains(&extension.as_str()))
        .map(|(group, _)| *group);
    let group = mime.split_once('/').map(|(group, _)| group);
    [ext_type, group]
        .into_iter()
        .flatten()
        .find_map(|candidate| {
            EXT_TYPES
                .iter()
                .map(|(icon, _)| *icon)
                .find(|icon| *icon == candidate)
        })
        .unwrap_or("default")
}
