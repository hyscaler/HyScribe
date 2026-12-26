// SPDX-License-Identifier: AGPL-3.0-or-later

//! What `$wpdb` takes as the texts of a comment: valid UTF-8 no longer than
//! the column, `wpdb::process_fields()`.

use hyscribe_phpser::{addslashes, stripslashes};

use super::NewComment;

/// A column's length, as `wpdb::get_col_length()` gives it.
#[derive(Clone, Copy)]
enum Length {
    /// A `varchar`'s, in characters.
    Chars(usize),
    /// A `tinytext`'s or `text`'s, in bytes.
    Bytes(usize),
}

const AUTHOR: Length = Length::Bytes(255);
const EMAIL: Length = Length::Chars(100);
const URL: Length = Length::Chars(200);
const CONTENT: Length = Length::Bytes(65_535);

/// `wpdb::strip_invalid_text()` of one value.
fn stripped(text: &[u8], length: Length) -> Vec<u8> {
    let (bytes, chars) = match length {
        Length::Bytes(most) => (most, usize::MAX),
        Length::Chars(most) => (usize::MAX, most),
    };
    let text = text.get(..bytes).unwrap_or(text);
    let valid = text.utf8_chunks().flat_map(|chunk| chunk.valid().chars());
    valid.take(chars).collect::<String>().into_bytes()
}

/// Whether the database takes every text of `comment` as it is.
pub(super) fn stored_whole(comment: &NewComment) -> bool {
    [
        (&comment.author[..], AUTHOR),
        (&comment.author_email, EMAIL),
        (&comment.author_url, URL),
        (&comment.author_ip, Length::Chars(100)),
        (&comment.content, CONTENT),
        (&comment.agent, Length::Chars(255)),
        (comment.comment_type.as_bytes(), Length::Chars(20)),
    ]
    .into_iter()
    .all(|(text, length)| stripped(text, length) == text)
}

/// `wpdb::strip_invalid_text_for_column()` of the author, the address, the
/// URL and the content, slashed as `wp_new_comment()` has them there.
pub(super) fn strip(comment: &mut NewComment) {
    for (text, length) in [
        (&mut comment.author, AUTHOR),
        (&mut comment.author_email, EMAIL),
        (&mut comment.author_url, URL),
        (&mut comment.content, CONTENT),
    ] {
        *text = stripslashes(&stripped(&addslashes(text), length));
    }
}
