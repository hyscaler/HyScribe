// SPDX-License-Identifier: AGPL-3.0-or-later

//! The `CREATE TABLE` reader of an extension's `dbDelta()` (ADR 0025) never
//! panics, takes only tables of its own, and what it writes holds no
//! backslash, no byte above 127 and only closed literals.

#![no_main]

use hyscribe_db::delta;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|bytes: &[u8]| {
    let Ok(text) = std::str::from_utf8(bytes) else {
        return;
    };
    let own = ["log".to_string(), "t".to_string()];
    if let Ok(creates) = delta::read(text, "wp_", &own) {
        for create in creates {
            assert!(matches!(create.table(), "wp_log" | "wp_t"));
            let sql = create.sql();
            assert!(sql.is_ascii() && !sql.contains('\\') && !sql.contains(';'));
            assert_eq!(sql.matches('\'').count() % 2, 0);
        }
    }
});
