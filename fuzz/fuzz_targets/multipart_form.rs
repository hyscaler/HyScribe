// SPDX-License-Identifier: AGPL-3.0-or-later

//! The upload routes' readers never panic: any `Content-Type` gives a
//! boundary or none, any body a form or none, whose files are slices of
//! the body named without a path, at most 20 of them sent with a name, and
//! any `Content-Disposition` a file name or none; a form's `$_FILES` holds
//! only the files that arrived, none over the size it is given, and its
//! `$_POST` is what `parse_str()` makes of the same fields encoded.

#![no_main]

use hyscribe_http::fuzzing::{
    disposition_filename, multipart_boundary, multipart_comment_form, multipart_form,
};
use hyscribe_phpser::{parse_str, rawurlencode};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let split = usize::from(data.first().copied().unwrap_or(0)).min(data.len());
    let (kind, body) = data.split_at(split);
    let _ = disposition_filename(data);
    let boundary = multipart_boundary(kind).unwrap_or(b"fuzz");
    let _ = multipart_comment_form(body, boundary);
    if let Some(form) = multipart_form(body, boundary) {
        assert!(form.files.iter().filter(|file| !file.path.is_empty()).count() <= 20);
        for file in &form.files {
            assert!(!file.name.contains(&b'/') && !file.name.contains(&b'\\'));
            assert!(file.bytes.len() <= body.len());
        }
        let pairs = form.fields.iter();
        let pairs = pairs.map(|(name, value)| [rawurlencode(name), rawurlencode(value)].join(&b'='));
        let encoded = pairs.collect::<Vec<_>>().join(&b'&');
        assert_eq!(form.post(), parse_str(&encoded));
        let max = u64::from(data.last().copied().unwrap_or(0));
        let (_, arrived) = form.files(max);
        assert!(arrived.len() <= form.files.len());
        assert!(arrived.iter().all(|bytes| bytes.len() as u64 <= max));
    }
});
