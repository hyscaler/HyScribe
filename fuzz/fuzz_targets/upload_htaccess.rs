// SPDX-License-Identifier: AGPL-3.0-or-later

//! An uploads folder's `.htaccess` is read without panicking, whatever the
//! bytes; a deny of everything before them is never undone by what follows,
//! and a deny for the scripts alone denies nothing else.

#![no_main]

use hyscribe_http::fuzzing::htaccess_denies_all;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let _ = htaccess_denies_all(data);
    for deny in [&b"Require all denied\n"[..], b"Deny from all\n"] {
        let denied = [deny, data].concat();
        assert!(htaccess_denies_all(&denied));
    }
    // A section opened and closed on one line is not understood: denied.
    assert!(htaccess_denies_all(
        b"<IfModule mod_authz_core.c> Require all denied </IfModule>\n"
    ));
    assert!(htaccess_denies_all(b"<Files a> deny from all </Files>\n"));
    // Refused unless an `Allow` names the request, whatever else it holds.
    assert!(htaccess_denies_all(b"Order Allow,Deny\n"));
    assert!(htaccess_denies_all(
        b"Order Allow,Deny\n<Files a.png>\nAllow from all\n</Files>\n"
    ));
    let scripts = [
        &b"<Files *.php>\nDeny from all\n</Files>\n"[..],
        b"Options -Indexes\n",
    ];
    assert!(!htaccess_denies_all(&scripts.concat()));
});
