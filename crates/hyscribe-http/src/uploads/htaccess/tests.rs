// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;

/// What denies everything, and what only some files or nothing, as Apache
/// 2.4 answers each of these (a 403 for the first group, an image served
/// for the second).
#[test]
fn only_a_deny_that_applies_to_every_request_denies() {
    for text in [
        "deny from all",
        " Deny From All \n",
        "Order deny,allow\nDeny from all\n",
        "# kept\nOrder allow,deny\n\nDeny from all\n",
        "Require all denied",
        "Order Allow,Deny",
        // A section opened and closed on one line is not understood.
        "<IfModule mod_authz_core.c> Require all denied </IfModule>",
        "<Files a> deny from all </Files>",
        "<Files *.php>\n<IfModule x> Require all denied </IfModule>\n</Files>",
        "Options -Indexes\n<IfModule x></IfModule>\n",
        "Order allow , deny\nAllow from 10.0.0.1\n",
        "ORDER MUTUAL-FAILURE\n<Files a.png>\nAllow from all\n</Files>",
        "Order allow,deny\n<Files a.png>\nAllow from all\n</Files>\n",
        "Allow from 10.0.0.1\nOrder allow,deny\n",
        "REQUIRE ALL DENIED\r\n",
        "DENY FROM ALL # a comment Apache refuses with a 500\n",
        "deny from all but\n",
        "<IfModule mod_authz_core.c>\nRequire all denied\n</IfModule>\n<IfModule !mod_authz_core.c>\nOrder deny,allow\nDeny from all\n</IfModule>\n",
        "Options -Indexes\ndeny \\\nfrom all\n",
        "<IfModule mod_rewrite.c>\nRewriteEngine on\n</IfModule>\n</Files>\nDeny from all",
        "<RequireAll>\nRequire all denied\n</RequireAll>",
        "<RequireAny>\n<RequireAll>\nRequire all denied\n</RequireAll>\n</RequireAny>",
        "<RequireAll>\nRequire all granted\nRequire not ip 10.0.0.1\n</RequireAll>",
        "<Limit GET POST>\nRequire all denied\n</Limit>",
        "<limit get>\nDeny from all\n</limit>",
        "<LimitExcept POST>\nRequire all denied\n</LimitExcept>",
        "Require ip 10.0.0.1",
        "Require valid-user",
        "Require user bob",
        "Require all denied extra",
        "Deny from 10.0.0.1",
        "<Files *>\nRequire all denied\n</Files>",
        "<Files  *  >\nRequire all denied\n</Files>",
        "<Files \"*\">\ndeny from all\n</Files>",
        "<FilesMatch \".*\">\nRequire all denied\n</FilesMatch>",
        "<FilesMatch \".\">\nRequire all denied\n</FilesMatch>",
        "<FilesMatch \"\">\nRequire all denied\n</FilesMatch>",
        "<FilesMatch ^.*$>\ndeny from all\n</FilesMatch>",
        "Options -Indexes\ndeny from all",
        // Apache answers 500 for these two, which serves nothing as well.
        "<RequireNone>\nRequire all denied\n</RequireNone>",
        "<Files>\nRequire all denied\n</Files>",
        "<FilesMatch>\nRequire all denied\n</FilesMatch>",
        "<FilesMatch a b>\nRequire all denied\n</FilesMatch>",
        "<Files a b>\nRequire all denied\n</Files>",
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
        "Require all granted",
        "Order allow,deny\nAllow from all\n",
        "Order Deny,Allow",
        "Order deny,allow\nAllow from 10.0.0.1\n",
        "Order\nAllow from 10.0.0.1\n",
        "Order allow,deny\n<IfModule mod_access_compat.c>\nALLOW FROM ALL\n</IfModule>",
        "Allow from all\nOrder Allow,Deny",
        "Allow from all",
        "<RequireAll>\nRequire all granted\n<RequireNone>\nRequire all denied\n</RequireNone>\n</RequireAll>",
        "<Limit POST>\nRequire all denied\n</Limit>",
        "<LimitExcept GET POST>\nRequire all denied\n</LimitExcept>",
        "<RequireAll>\n<Files *.php>\nRequire all denied\n</Files>\n</RequireAll>",
        "x deny from all",
        "<If \"%{REQUEST_URI} =~ /a/\">\nRequire all denied\n</If>",
        "<FilesMatch \"^\\.\">\nRequire all denied\n</FilesMatch>",
        "<Files .htaccess>\nRequire all denied\n</Files>",
        "<>\nRequire all denied\n</>",
        "<Files \"my file.php\">\nRequire all denied\n</Files>",
        "<FilesMatch \"\\.(php|phtml) $\">\nRequire all denied\n</FilesMatch>",
        "<FilesMatch 'a b'>\nRequire all denied\n</FilesMatch>",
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
    // The longest one that is read is read whole, a byte more is not.
    let limit = LIMIT as usize;
    let fill =
        |tail: &str, extra: usize| format!("{}{tail}", "#".repeat(limit + extra - tail.len()));
    std::fs::write(&file, fill("\nOptions -Indexes", 0)).unwrap();
    assert!(!denies(dir.path()), "at the limit");
    std::fs::write(&file, fill("\nDeny from all", 0)).unwrap();
    assert!(denies(dir.path()), "its last line is read");
    std::fs::write(&file, fill("\nOptions -Indexes", 1)).unwrap();
    assert!(denies(dir.path()), "a byte past the limit");
    std::fs::write(&file, format!("{}\nOptions -Indexes", "#".repeat(2_000))).unwrap();
    assert!(!denies(dir.path()), "a few kilobytes");
    std::fs::remove_file(&file).unwrap();
    std::fs::create_dir(&file).unwrap();
    assert!(denies(dir.path()), "not a file");
}

/// A link is not followed: it denies, whatever it points at.
#[cfg(unix)]
#[test]
fn a_linked_htaccess_denies() {
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("plain");
    std::fs::write(&target, "Options -Indexes\n").unwrap();
    let folder = dir.path().join("folder");
    std::fs::create_dir(&folder).unwrap();
    std::os::unix::fs::symlink(&target, folder.join(".htaccess")).unwrap();
    assert!(denies(&folder));
    let nowhere = dir.path().join("nowhere");
    std::fs::remove_file(folder.join(".htaccess")).unwrap();
    std::os::unix::fs::symlink(&nowhere, folder.join(".htaccess")).unwrap();
    assert!(denies(&folder));
}
