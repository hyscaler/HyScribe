// SPDX-License-Identifier: AGPL-3.0-or-later

//! What the metadata services of AWS and Azure answer, and the base64 and
//! dates in it, are read without a panic on any bytes, and base64 of any
//! bytes reads back as them.

#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    hyscribe_storage::fuzzing::credentials(data);
});
