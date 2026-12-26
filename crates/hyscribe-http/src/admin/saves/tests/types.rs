// SPDX-License-Identifier: AGPL-3.0-or-later

//! The post types the test extension registers (`reference/plugins/
//! hyscribe-test`), as the list screens' and the writes' tests read them.

use hyscribe_ext::OwnType;
use hyscribe_phpser::json_decode;

/// A post type of the test extension with the arguments it registers it
/// with.
fn own(name: &str, args: &str) -> OwnType {
    OwnType {
        name: name.into(),
        args: json_decode(args.as_bytes()).unwrap(),
        taxonomies: Vec::new(),
        statuses: Vec::new(),
    }
}

/// The type with the taxonomy of the `ext_screens` state, `ext_ticket_kind`.
fn with_kind(mut own: OwnType) -> OwnType {
    own.taxonomies.push(hyscribe_ext::OwnTaxonomy {
        name: "ext_ticket_kind".into(),
        hierarchical: false,
        object_types: vec![own.name.clone()],
        counter: None,
    });
    own
}

/// The taxonomy of the `ext_screens` state as the admin shows it.
pub(in crate::admin) fn kind_screen() -> hyscribe_admin::own_taxonomies::TaxonomyScreen {
    let args = r#"{"labels":{"name":"Kinds","singular_name":"Kind"},"show_in_rest":true,"show_in_menu":false,"show_admin_column":true}"#;
    hyscribe_admin::own_taxonomies::TaxonomyScreen::registered(
        "ext_ticket_kind",
        &["ext_ticket".to_string()],
        &json_decode(args.as_bytes()).unwrap(),
    )
}

/// The shop's types, and the types of the `ext_screens` state.
pub(crate) fn registered() -> Vec<OwnType> {
    vec![
        own(
            "ext_product",
            r#"{"public":true,"labels":{"name":"Products","singular_name":"Product"},"has_archive":"ext-shop","rewrite":{"slug":"ext-product","with_front":false,"feeds":true},"supports":["title","editor","excerpt","thumbnail","comments"]}"#,
        ),
        own("ext_gadget", r#"{"public":true,"has_archive":true}"#),
        own(
            "ext_doc",
            r#"{"public":true,"hierarchical":true,"rewrite":{"slug":"ext-docs"}}"#,
        ),
        with_kind(own(
            "ext_ticket",
            r#"{"labels":{"name":"Tickets","singular_name":"Ticket","add_new_item":"New ticket","edit_item":"Edit ticket"},"public":true,"show_in_rest":true,"rest_base":"ext-tickets","capability_type":["ticket","tickets"],"map_meta_cap":true,"supports":["title","editor","excerpt","author","custom-fields","revisions","comments"],"menu_position":57,"taxonomies":["ext_ticket_kind"]}"#,
        )),
        own(
            "ext_lease",
            r#"{"labels":{"name":"Leases","singular_name":"Lease"},"public":false,"show_ui":true,"capability_type":"page","hierarchical":true,"supports":["title","page-attributes"],"menu_position":58}"#,
        ),
        own("ext_closed", r#"{"public":true,"show_ui":false}"#),
    ]
}

/// A type whose arguments the writes do not take.
pub(in crate::admin) fn unwritable() -> OwnType {
    own("ext_unwritable", r#"{"public":true,"query_var":"x"}"#)
}

/// The dispatcher of a request whose extension registered them, which the
/// capability checks read.
pub(in crate::admin) fn request() -> std::sync::Arc<dyn hyscribe_model::hooks::Dispatch> {
    let own = registered().into_iter().map(|own| (own.name, own.args));
    hyscribe_testkit::hooks::registered(own.collect(), Vec::new())
}

/// The same as the admin shows them.
pub(in crate::admin) fn shown() -> Vec<hyscribe_admin::own_types::OwnType> {
    registered()
        .iter()
        .map(|own| hyscribe_admin::own_types::OwnType::registered(&own.name, &own.args, Vec::new()))
        .collect()
}

/// What the test extension gives holders of `edit_others_posts` in its
/// `ext_screens` state: the capabilities of the tickets.
pub(in crate::admin) const TICKET_CAPS: [&str; 10] = [
    "edit_tickets",
    "edit_others_tickets",
    "delete_tickets",
    "publish_tickets",
    "read_private_tickets",
    "delete_private_tickets",
    "delete_published_tickets",
    "delete_others_tickets",
    "edit_private_tickets",
    "edit_published_tickets",
];
