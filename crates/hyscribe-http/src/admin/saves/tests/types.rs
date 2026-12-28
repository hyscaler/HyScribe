// SPDX-License-Identifier: AGPL-3.0-or-later

//! The post types the test extension registers (`reference/plugins/
//! hyscribe-test`), as the list screens' and the writes' tests read them.

use std::sync::Arc;

use hyscribe_ext::OwnType;
use hyscribe_model::hooks::Dispatch;
use hyscribe_phpser::{Value, json_decode};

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
        default_term: false,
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

/// The ticket with the terms of `admin-own-posts-bulk-edit-terms`: labels
/// and held labels, both hierarchical, categories and tags. The lease has
/// tags alone, as in `admin-own-posts-bulk-edit-tags`, the doc categories.
pub(in crate::admin) fn with_labels(mut own: OwnType) -> OwnType {
    if own.name == "ext_ticket" {
        for name in ["ext_label", "ext_held"] {
            own.taxonomies.push(hyscribe_ext::OwnTaxonomy {
                name: name.into(),
                hierarchical: true,
                object_types: vec![own.name.clone()],
                counter: None,
                default_term: false,
            });
        }
        let taxonomies = r#"["ext_ticket_kind","category","post_tag"]"#;
        let taxonomies = json_decode(taxonomies.as_bytes()).unwrap();
        hyscribe_phpser::wp_array_set(&mut own.args, &["taxonomies"], taxonomies);
    }
    for (name, only) in [
        ("ext_lease", r#"["post_tag"]"#),
        ("ext_doc", r#"["category"]"#),
    ] {
        if own.name == name {
            let only = json_decode(only.as_bytes()).unwrap();
            hyscribe_phpser::wp_array_set(&mut own.args, &["taxonomies"], only);
        }
    }
    own
}

/// Their screens: the administrator may not assign the held ones.
pub(in crate::admin) fn label_screens() -> Vec<hyscribe_admin::own_taxonomies::TaxonomyScreen> {
    let held = r#"{"hierarchical":true,"capabilities":{"assign_terms":"ext_nobody"}}"#;
    [
        ("ext_label", r#"{"hierarchical":true}"#),
        ("ext_held", held),
    ]
    .map(|(name, args)| {
        hyscribe_admin::own_taxonomies::TaxonomyScreen::registered(
            name,
            &["ext_ticket".to_string()],
            &json_decode(args.as_bytes()).unwrap(),
        )
    })
    .into()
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
pub(in crate::admin) fn request() -> Arc<dyn Dispatch> {
    let own = registered().into_iter().map(|own| (own.name, own.args));
    hyscribe_testkit::hooks::registered(own.collect(), Vec::new())
}

/// [`request`] with the tickets of [`with_labels`].
pub(in crate::admin) fn labelled_request() -> Arc<dyn Dispatch> {
    let own = registered().into_iter().map(with_labels);
    let own = own.map(|own| (own.name, own.args));
    hyscribe_testkit::hooks::registered(own.collect(), Vec::new())
}

/// The tickets' request with the write oracle's `wp_insert_post_data`
/// callback, which keeps what it is handed in the excerpt (`$mark_insert_data`).
struct Marks(Arc<dyn Dispatch>);

impl Dispatch for Marks {
    fn attached(&self, hook: &str) -> bool {
        hook == "wp_insert_post_data"
    }

    fn filter(&self, hook: &str, value: Value, args: &[Value]) -> Value {
        assert_eq!(hook, "wp_insert_post_data");
        let [postarr, unsanitized, update] = args else {
            panic!("{args:?}");
        };
        let text = |from: &Value, name: &str| from.get_str(name).unwrap().to_php_string();
        let id = match text(postarr, "ID") {
            id if [&b"0"[..], b"1", b"2", b"970", b"971"].contains(&&id[..]) => id,
            _ => b"other".to_vec(),
        };
        let optional = |name: &str| {
            let given = postarr.get_str(name);
            given.map(Value::to_php_string).unwrap_or_default()
        };
        let category = postarr.get_str("post_category");
        let category = category.and_then(Value::as_array).unwrap_or_default();
        let category: Vec<_> = category.iter().map(|(_, id)| id.to_php_string()).collect();
        let update: &[u8] = match update {
            Value::Bool(true) => b"update",
            _ => b"new",
        };
        let excerpt = [
            id,
            text(postarr, "post_title"),
            text(unsanitized, "post_title"),
            text(postarr, "post_content"),
            text(postarr, "post_status"),
            text(postarr, "comment_status"),
            text(postarr, "post_author"),
            optional("post_name"),
            text(postarr, "menu_order"),
            category.join(&b","[..]),
            optional("page_template"),
            update.to_vec(),
        ]
        .join(&b"|"[..]);
        let post_type = text(&value, "post_type");
        if ![&b"post"[..], b"page", b"ext_ticket"].contains(&&post_type[..]) {
            return value;
        }
        let mut row = value;
        hyscribe_phpser::wp_array_set(&mut row, &["post_excerpt"], Value::String(excerpt));
        row
    }

    fn action(&self, _: &str, _: &[Value]) {}

    fn post_types(&self) -> Vec<(String, Value)> {
        self.0.post_types()
    }
}

/// [`request`] with the callback of [`Marks`].
pub(crate) fn marks() -> Arc<dyn Dispatch> {
    Arc::new(Marks(request()))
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
