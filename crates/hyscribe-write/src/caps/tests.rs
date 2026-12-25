// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;

/// The capabilities read only the options, user, post and constants they load.
#[test]
fn caps_read_what_they_load() {
    let mut caps = Caps {
        prefix: "wp_".into(),
        options: Vec::new(),
        user: 1,
        exists: true,
        capabilities: None,
        post: None,
        constants: Constants::default(),
    };
    assert_eq!(caps.comment_post(1), None);
    assert_eq!(caps.term_taxonomy(1), None);
    assert!(!caps.constant("MULTISITE") && caps.constant("DISALLOW_UNFILTERED_HTML"));
    caps.constants.disallow_unfiltered_html = false;
    assert!(!caps.constant("DISALLOW_UNFILTERED_HTML"));
}

/// A post type an extension of the request registered is checked by its own
/// capabilities, as `map_meta_cap()` reads them, and one nobody registered
/// by core's.
#[test]
fn a_registered_type_is_checked_by_its_own_capabilities() {
    let own = br#"a:3:{s:12:"edit_tickets";b:1;s:22:"edit_published_tickets";b:1;s:14:"delete_tickets";b:1;}"#;
    let post = CapPost {
        id: 9,
        author: 7,
        status: "publish".into(),
        post_type: "ticket".into(),
        parent: 0,
    };
    let caps = Caps {
        prefix: "wp_".into(),
        options: Vec::new(),
        user: 7,
        exists: true,
        capabilities: Some(own.to_vec()),
        post: Some((post, None)),
        constants: Constants::default(),
    };
    let args = br#"{"capability_type":["ticket","tickets"],"map_meta_cap":true}"#;
    let args = hyscribe_phpser::json_decode(args).unwrap();
    let request = hyscribe_testkit::hooks::registered(vec![("ticket".into(), args)], Vec::new());
    let id = [Value::Int(9)];
    hyscribe_model::hooks::scoped(&request, || {
        assert!(caps.can("edit_post", &id));
        // They have `delete_tickets` but not `delete_published_tickets`.
        assert!(!caps.can("delete_post", &id));
        assert!(caps.can_type("edit_posts", "ticket"));
        assert!(!caps.can_type("publish_posts", "ticket"));
        assert!(!caps.can_type("edit_posts", "page"));
    });
    assert!(!caps.can("edit_post", &id));
    assert!(!caps.can_type("edit_posts", "ticket"));
}
