// SPDX-License-Identifier: AGPL-3.0-or-later

//! The files of `$attachments`.

use std::sync::Arc;

/// A file of `$attachments`, read when the message was mailed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Attachment {
    /// The path as `$attachments` gave it.
    pub path: String,
    /// Its bytes; none when it was not there, which PHPMailer leaves out.
    pub bytes: Option<Arc<[u8]>>,
}

impl Attachment {
    /// The name the message shows: the path's last step.
    pub fn name(&self) -> &str {
        self.path.rsplit('/').next().unwrap_or_default()
    }

    /// The type PHPMailer's `filenameToType()` gives the name.
    pub fn kind(&self) -> &'static str {
        let ext = self.name().rsplit_once('.').map(|(_, ext)| ext);
        kind(&ext.unwrap_or_default().to_ascii_lowercase())
    }
}

/// PHPMailer's `_mime_types()`.
fn kind(ext: &str) -> &'static str {
    match ext {
        "xl" => "application/excel",
        "js" => "application/javascript",
        "hqx" => "application/mac-binhex40",
        "cpt" => "application/mac-compactpro",
        "bin" => "application/macbinary",
        "doc" | "word" => "application/msword",
        "xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        "xltx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.template",
        "potx" => "application/vnd.openxmlformats-officedocument.presentationml.template",
        "ppsx" => "application/vnd.openxmlformats-officedocument.presentationml.slideshow",
        "pptx" => "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        "sldx" => "application/vnd.openxmlformats-officedocument.presentationml.slide",
        "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        "dotx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.template",
        "xlam" => "application/vnd.ms-excel.addin.macroEnabled.12",
        "xlsb" => "application/vnd.ms-excel.sheet.binary.macroEnabled.12",
        "oda" => "application/oda",
        "pdf" => "application/pdf",
        "ai" | "eps" | "ps" => "application/postscript",
        "smi" | "smil" => "application/smil",
        "mif" => "application/vnd.mif",
        "xls" => "application/vnd.ms-excel",
        "ppt" => "application/vnd.ms-powerpoint",
        "wbxml" => "application/vnd.wap.wbxml",
        "wmlc" => "application/vnd.wap.wmlc",
        "dcr" | "dir" | "dxr" => "application/x-director",
        "dvi" => "application/x-dvi",
        "gtar" => "application/x-gtar",
        "php3" | "php4" | "php" | "phtml" => "application/x-httpd-php",
        "phps" => "application/x-httpd-php-source",
        "swf" => "application/x-shockwave-flash",
        "sit" => "application/x-stuffit",
        "tar" | "tgz" => "application/x-tar",
        "xht" | "xhtml" => "application/xhtml+xml",
        "zip" => "application/zip",
        "mid" | "midi" => "audio/midi",
        "mp2" | "mp3" | "mpga" => "audio/mpeg",
        "m4a" => "audio/mp4",
        "aif" | "aifc" | "aiff" => "audio/x-aiff",
        "ram" | "rm" => "audio/x-pn-realaudio",
        "rpm" => "audio/x-pn-realaudio-plugin",
        "ra" => "audio/x-realaudio",
        "wav" => "audio/x-wav",
        "mka" => "audio/x-matroska",
        "bmp" => "image/bmp",
        "gif" => "image/gif",
        "jpeg" | "jpe" | "jpg" => "image/jpeg",
        "png" => "image/png",
        "tiff" | "tif" => "image/tiff",
        "webp" => "image/webp",
        "avif" => "image/avif",
        "heif" => "image/heif",
        "heifs" => "image/heif-sequence",
        "heic" => "image/heic",
        "heics" => "image/heic-sequence",
        "eml" => "message/rfc822",
        "css" => "text/css",
        "html" | "htm" | "shtml" => "text/html",
        "log" | "text" | "txt" => "text/plain",
        "rtx" => "text/richtext",
        "rtf" => "text/rtf",
        "vcf" | "vcard" => "text/vcard",
        "ics" => "text/calendar",
        "xml" | "xsl" => "text/xml",
        "csv" => "text/csv",
        "wmv" => "video/x-ms-wmv",
        "mpeg" | "mpe" | "mpg" => "video/mpeg",
        "mp4" | "m4v" => "video/mp4",
        "mov" | "qt" => "video/quicktime",
        "rv" => "video/vnd.rn-realvideo",
        "avi" => "video/x-msvideo",
        "movie" => "video/x-sgi-movie",
        "webm" => "video/webm",
        "mkv" => "video/x-matroska",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn types_are_phpmailer_s() {
        for line in include_str!("../tests/golden/attachment-types.tsv").lines() {
            let (name, kind) = line.split_once('\t').unwrap();
            let file = Attachment {
                path: format!("uploads/a.b/{name}"),
                bytes: None,
            };
            assert_eq!((file.name(), file.kind()), (name, kind));
        }
    }
}
