// SPDX-License-Identifier: AGPL-3.0-or-later

//! The reader of an object store's list and error bodies never panics, on
//! any bytes: it gives balanced events, a listing, an error body or an
//! error, within its limits of depth, names and text.

#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    hyscribe_storage::fuzzing::xml(data);
});
