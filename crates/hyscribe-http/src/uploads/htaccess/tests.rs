// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;

/// What denies everything, and what only some files or nothing, as Apache
/// 2.4 answers each of these (a 403 for the first group, an image served
/// for the second).
#[test]
fn only_a_deny_of_everything_at_the_top_denies() {
    for text in [
        "deny from all",
        " Deny From All \n",
        "Order deny,allow\nDeny from all\n",
        "# kept\nOrder allow,deny\n\nDeny from all\n",
        "Require all denied",
        "DENY FROM ALL # a comment Apache refuses with a 500\n",
        "deny from all but\n",
        "REQUIRE ALL DENIED\r\n",
        "<IfModule mod_authz_core.c>\nRequire all denied\n</IfModule>\n<IfModule !mod_authz_core.c>\nOrder deny,allow\nDeny from all\n</IfModule>\n",
        "Options -Indexes\ndeny \\\nfrom all\n",
        "<IfModule mod_rewrite.c>\nRewriteEngine on\n</IfModule>\n</Files>\nDeny from all",
    ] {
        assert!(denies_all(text.as_bytes()), "{text:?}");
    }
    for text in [
        "",
        "Options -Indexes",
        "# deny from all",
        "  # Require all denied\n",
        "<Files *.php>\ndeny from all\n</Files>\n",
        "<FilesMatch \"\\.php$\">\nRequire all denied\n</FilesMatch>",
        "<Files *.php>\n<IfModule mod_authz_core.c>\nRequire all denied\n</IfModule>\n</Files>\n",
        "<Files a> deny from all </Files>",
        "deny from 10.0.0.1",
        "Require all granted",
        "x deny from all",
        "<If \"%{REQUEST_URI} =~ /a/\">\nRequire all denied\n</If>",
    ] {
        assert!(!denies_all(text.as_bytes()), "{text:?}");
    }
    // Bytes that are not text still read as far as they go.
    assert!(denies_all(b"\xff\nDeny from all"));
}

/// A folder is denied by its own `.htaccess`, one too long to read whole or
/// that cannot be read denies, and a folder with none does not.
#[test]
fn a_folder_is_read_whole_or_denied() {
    let dir = tempfile::tempdir().unwrap();
    assert!(!denies(dir.path()));
    let file = dir.path().join(".htaccess");
    std::fs::write(&file, "Options -Indexes\n").unwrap();
    assert!(!denies(dir.path()));
    std::fs::write(&file, "Require all denied\n").unwrap();
    assert!(denies(dir.path()));
    let long = format!("{}Require all denied\n", "# x\n".repeat(20_000));
    std::fs::write(&file, &long).unwrap();
    assert!(denies(dir.path()));
    let padded = format!("Options -Indexes\n{}", "# x\n".repeat(20_000));
    std::fs::write(&file, &padded).unwrap();
    assert!(denies(dir.path()), "longer than is read");
    std::fs::remove_file(&file).unwrap();
    std::fs::create_dir(&file).unwrap();
    assert!(denies(dir.path()), "not a file");
}
