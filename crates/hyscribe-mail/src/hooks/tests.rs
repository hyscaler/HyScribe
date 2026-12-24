// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;

#[test]
fn nothing_attached_leaves_every_value_as_it_was() {
    let atts = Mail {
        to: b"a@example.test".to_vec(),
        ..Mail::default()
    };
    assert_eq!(NoHooks.wp_mail(atts.clone()), atts);
    assert_eq!(NoHooks.pre_wp_mail(&atts), None);
    assert_eq!(NoHooks.wp_mail_from(b"a".to_vec()), b"a");
    assert_eq!(NoHooks.wp_mail_from_name(b"b".to_vec()), b"b");
    assert_eq!(NoHooks.wp_mail_content_type(b"c".to_vec()), b"c");
    assert_eq!(NoHooks.wp_mail_charset(b"d".to_vec()), b"d");
    assert!(NoHooks.opens("wp_notify_postauthor"));
    NoHooks.wp_mail_succeeded(&atts);
    NoHooks.wp_mail_failed(&atts, "why");
}
