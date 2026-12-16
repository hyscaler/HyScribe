// SPDX-License-Identifier: AGPL-3.0-or-later

//! The `Range` header of a request for an upload in a bucket never panics,
//! and no range it gives reaches past the object.

#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    hyscribe_http::fuzzing::upload_range(data);
});
