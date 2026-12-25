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
        types: Vec::new(),
    };
    assert_eq!(caps.comment_post(1), None);
    assert_eq!(caps.term_taxonomy(1), None);
    assert!(!caps.constant("MULTISITE") && caps.constant("DISALLOW_UNFILTERED_HTML"));
    caps.constants.disallow_unfiltered_html = false;
    assert!(!caps.constant("DISALLOW_UNFILTERED_HTML"));
}

/// A post type an extension registered is checked by its own capabilities,
/// as `map_meta_cap()` reads them, and one nobody registered by core's.
#[test]
fn a_registered_type_is_checked_by_its_own_capabilities() {
    let roles = br#"a:1:{s:6:"keeper";a:2:{s:4:"name";s:6:"Keeper";s:12:"capabilities";a:4:{s:4:"read";b:1;s:12:"edit_tickets";b:1;s:22:"edit_published_tickets";b:1;s:14:"delete_tickets";b:1;}}}"#;
    let own = br#"a:1:{s:6:"keeper";b:1;}"#;
    let post = |author| CapPost {
        id: 9,
        author,
        status: "publish".into(),
        post_type: "ticket".into(),
        parent: 0,
    };
    let caps = |types: Vec<(String, TypeCaps)>| {
        Caps {
            prefix: "wp_".into(),
            options: vec![("wp_user_roles".into(), roles.to_vec())],
            user: 7,
            exists: true,
            capabilities: Some(own.to_vec()),
            post: Some((post(7), None)),
            constants: Constants::default(),
            types: Vec::new(),
        }
        .with_types(types)
    };
    let args = hyscribe_phpser::json_decode(
        br#"{"capability_type":["ticket","tickets"],"map_meta_cap":true}"#,
    )
    .unwrap();
    let kind = vec![("ticket".to_string(), TypeCaps::registered(&args))];
    let id = [Value::Int(9)];
    let caps_of = caps(kind);
    assert!(caps_of.can("edit_post", &id));
    // The role has `delete_tickets` but not `delete_published_tickets`.
    assert!(!caps_of.can("delete_post", &id));
    assert!(caps_of.can_type("edit_posts", "ticket"));
    assert!(!caps_of.can_type("publish_posts", "ticket"));
    assert!(!caps_of.can_type("edit_posts", "page"));
    // Without the registration the type is unknown: `edit_others_posts`.
    let unknown = caps(Vec::new());
    assert!(!unknown.can("edit_post", &id));
    assert!(!unknown.can_type("edit_posts", "ticket"));
}
