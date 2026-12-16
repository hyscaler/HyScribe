// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;

fn answers(extra: &[(&str, &str)]) -> HashMap<String, String> {
    [
        ("INSTALL_ADMIN_USER", "owner"),
        ("INSTALL_ADMIN_EMAIL", "owner@example.org"),
        ("INSTALL_ADMIN_PASSWORD", "correct horse"),
        ("WP_HOME", "https://example.org"),
    ]
    .iter()
    .chain(extra)
    .map(|(k, v)| (k.to_string(), v.to_string()))
    .collect()
}

#[test]
fn the_answers_come_from_keys() {
    let site = new_site(&answers(&[("INSTALL_SITE_TITLE", "My Site")])).unwrap();
    assert_eq!(site.title, "My Site");
    assert_eq!(site.login, "owner");
    assert_eq!(site.email, "owner@example.org");
    assert_eq!(site.password.expose(), "correct horse");
    assert!(site.public);
    assert_eq!(site.home, "https://example.org");
    let hidden = new_site(&answers(&[("INSTALL_SITE_PUBLIC", "off")])).unwrap();
    assert!(!hidden.public);
    assert_eq!(hidden.title, "");
}

#[test]
fn a_missing_key_is_named_and_a_password_is_never_shown() {
    for key in [
        "INSTALL_ADMIN_USER",
        "INSTALL_ADMIN_EMAIL",
        "INSTALL_ADMIN_PASSWORD",
        "WP_HOME",
    ] {
        let mut values = answers(&[]);
        values.remove(key);
        assert_eq!(
            new_site(&values).unwrap_err().to_string(),
            format!("{key} is not set")
        );
        values.insert(key.into(), String::new());
        assert_eq!(
            new_site(&values).unwrap_err().to_string(),
            format!("{key} is not set")
        );
    }
    let err = new_site(&answers(&[("INSTALL_SITE_PUBLIC", "maybe")])).unwrap_err();
    assert_eq!(
        err.to_string(),
        "INSTALL_SITE_PUBLIC is invalid: must be true or false"
    );
    let shown = format!("{:?}", new_site(&answers(&[])).unwrap());
    assert!(!shown.contains("correct horse"), "{shown}");
    assert!(shown.contains("owner@example.org"), "{shown}");
}
