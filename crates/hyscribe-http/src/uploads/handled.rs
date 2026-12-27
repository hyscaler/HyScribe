// SPDX-License-Identifier: AGPL-3.0-or-later

//! `wp_handle_upload` over a file that was just written (ADR 0034). The file
//! stays the host's: an answer's URL, type and folder are not taken.

use std::cell::RefCell;

use axum::body::Bytes;
use hyscribe_model::hooks::{apply_filters_among_with, checked, has_filter};
use hyscribe_phpser::{Key, Value};

use super::{Handled, NOT_CHECKED};

thread_local! {
    /// The bytes of the file `wp_handle_upload` runs over on this thread.
    static CONTENTS: RefCell<Option<Bytes>> = const { RefCell::new(None) };
}

/// Puts the contents of an upload around this one back, also on a panic.
struct Restore(Option<Bytes>);

impl Drop for Restore {
    fn drop(&mut self) {
        let before = self.0.take();
        CONTENTS.with(|contents| contents.replace(before));
    }
}

/// Runs `run` with `bytes` as what [`contents`] reads.
pub(crate) fn over<R>(bytes: &Bytes, run: impl FnOnce() -> R) -> R {
    let _restore = Restore(CONTENTS.with(|contents| contents.replace(Some(bytes.clone()))));
    run()
}

/// At most `limit` bytes from `offset` of the file `wp_handle_upload` runs
/// over on this thread, empty past its end; none outside that filter.
pub(crate) fn contents(offset: u64, limit: usize) -> Option<Vec<u8>> {
    CONTENTS.with(|contents| {
        let contents = contents.borrow();
        let bytes = contents.as_ref()?;
        let rest = bytes.get(offset as usize..).unwrap_or_default();
        Some(rest.get(..limit).unwrap_or(rest).to_vec())
    })
}

/// What the filter asks for.
#[derive(Debug, Default, PartialEq)]
pub struct Answer {
    /// `error`: the upload is refused with this message.
    pub error: Option<String>,
    /// The last step of `file`, when it names another file of the same
    /// folder.
    pub name: Option<String>,
}

/// `apply_filters( 'wp_handle_upload', array( 'file' => $new_file, 'url' =>
/// $url, 'type' => $type ), $context )` of `upload`, kept below `basedir`:
/// refused where a filter did not run to its end.
pub(super) fn filtered(upload: &Handled, basedir: &[u8], context: &str) -> Answer {
    let hook = "wp_handle_upload";
    if !has_filter(hook) {
        return Answer::default();
    }
    let field = |name: &str, value: &[u8]| (Key::String(name.into()), Value::String(value.into()));
    let path = [basedir, b"/", upload.file.as_bytes()].concat();
    let given = Value::Array(vec![
        field("file", &path),
        field("url", &upload.url),
        field("type", upload.mime.as_bytes()),
    ]);
    let args = || vec![Value::String(context.into())];
    let filter = || apply_filters_among_with(hook, given, args, Vec::new());
    let (answered, ran) = over(&upload.bytes, || checked(hook, filter));
    let text = |name: &str| answered.get_str(name).and_then(Value::as_bytes);
    let shown = |text: &[u8]| String::from_utf8_lossy(text).into_owned();
    let split = |path: &[u8]| {
        let at = path.iter().rposition(|&b| b == b'/').map_or(0, |at| at + 1);
        let (folder, name) = path.split_at(at);
        (folder.to_vec(), shown(name))
    };
    let ((folder, old), new) = (split(&path), text("file").map(split));
    let error = text("error").filter(|error| !error.is_empty()).map(shown);
    Answer {
        error: error.or_else(|| ran.err().map(|_| NOT_CHECKED.into())),
        name: new
            .filter(|(to, name)| *to == folder && *name != old)
            .map(|(_, name)| name),
    }
}

#[cfg(test)]
mod tests;
