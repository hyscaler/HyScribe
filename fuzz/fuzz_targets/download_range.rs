// SPDX-License-Identifier: AGPL-3.0-or-later

//! The `Range` header of a request for a file an extension sends never
//! panics, and no part it gives reaches past the file.

#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    hyscribe_http::fuzzing::download_range(data);
});
