// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;
use crate::tests::{check, fails_at_each_step, rolled_back, text};

fn caps(names: &[(&str, bool)]) -> Caps {
    let caps = names
        .iter()
        .map(|(cap, grant)| ((*cap).to_string(), *grant));
    caps.collect()
}

#[tokio::test]
async fn adds_roles() {
    check(
        "roles-add",
        async |_| (),
        async |write, ()| {
            let granted = caps(&[
                ("read", true),
                ("oracle_cap", true),
                ("edit_posts", false),
                ("read", false),
            ]);
            let added = add_role(write, "oracle_manager", "Oracle Manager", &granted);
            assert!(added.await.unwrap());
            assert!(!add_role(write, "editor", "Again", &[]).await.unwrap());
            assert!(!add_role(write, "0", "Empty name", &[]).await.unwrap());
            assert!(add_role(write, "oracle_empty", "Empty", &[]).await.unwrap());
            let read = Read::Action(write).role("oracle_manager").await.unwrap();
            let expected = caps(&[("read", false), ("oracle_cap", true), ("edit_posts", false)]);
            assert_eq!(read, Some(expected));
        },
    )
    .await;
}

#[tokio::test]
async fn gives_and_takes_capabilities() {
    check(
        "roles-caps",
        async |_| (),
        async |write, ()| {
            let mut set = async |role, cap, grant| set_cap(write, role, cap, grant).await.unwrap();
            assert!(set("administrator", "oracle_cap", Some(true)).await);
            assert!(set("editor", "oracle_cap", Some(false)).await);
            assert!(set("author", "upload_files", None).await);
            assert!(set("author", "oracle_none", None).await);
            assert!(set("contributor", "read", Some(true)).await);
            assert!(!set("oracle_missing", "oracle_cap", Some(true)).await);
        },
    )
    .await;
}

#[tokio::test]
async fn removes_roles() {
    let setup = async |write: &mut Write<'_>| {
        let granted = caps(&[("read", true)]);
        add_role(write, "oracle_gone", "Gone", &granted)
            .await
            .unwrap();
        let role = text("oracle_gone");
        update_option(write, "default_role", &role, None)
            .await
            .unwrap();
    };
    check("roles-remove", setup, async |write, ()| {
        assert!(remove_role(write, "oracle_gone").await.unwrap());
        assert!(!remove_role(write, "oracle_none").await.unwrap());
        assert!(remove_role(write, "contributor").await.unwrap());
    })
    .await;
}

/// A role made from another's capabilities as stored, and a role brought
/// in line with another, for each capability they share.
#[tokio::test]
async fn copies_and_syncs_roles() {
    let setup = async |write: &mut Write<'_>| {
        let granted = caps(&[
            ("read", false),
            ("edit_posts", false),
            ("oracle_cap", true),
            ("upload_files", true),
        ]);
        add_role(write, "oracle_synced", "Synced", &granted)
            .await
            .unwrap();
    };
    check("roles-copy", setup, async |write, ()| {
        assert!(
            add_role_from(write, "oracle_copy", "Copy", "author", None)
                .await
                .unwrap()
        );
        assert!(
            !add_role_from(write, "editor", "Again", "author", None)
                .await
                .unwrap()
        );
        assert!(
            !add_role_from(write, "", "Empty", "author", None)
                .await
                .unwrap()
        );
        assert!(
            !add_role_from(write, "oracle_none", "None", "oracle_missing", None)
                .await
                .unwrap()
        );
        assert!(
            sync_role(write, "oracle_synced", "contributor", None)
                .await
                .unwrap()
        );
        assert!(
            !sync_role(write, "oracle_missing", "contributor", None)
                .await
                .unwrap()
        );
        assert!(
            !sync_role(write, "oracle_synced", "oracle_missing", None)
                .await
                .unwrap()
        );
        let synced = caps(&[
            ("read", true),
            ("edit_posts", true),
            ("oracle_cap", true),
            ("upload_files", true),
        ]);
        assert_eq!(
            Read::Action(write).role("oracle_synced").await.unwrap(),
            Some(synced)
        );
    })
    .await;
}

/// Roles stored in shapes WordPress never writes: no capabilities, or not
/// an array at all, and no roles option.
#[tokio::test]
async fn odd_roles() {
    rolled_back(async |write| {
        let roles = Value::Array(vec![
            (key("bare"), Value::Array(vec![(key("name"), text("Bare"))])),
            (key("flat"), text("flat")),
            (key("nulled"), Value::Null),
            (key("num"), Value::Array(vec![(key("name"), Value::Int(3))])),
            (
                key("odd"),
                Value::Array(vec![
                    (key("extra"), Value::Array(Vec::new())),
                    (key("capabilities"), Value::Array(Vec::new())),
                ]),
            ),
        ]);
        update_option(write, "wp_user_roles", &roles, None)
            .await
            .unwrap();
        assert_eq!(
            editable_roles(write).await.unwrap(),
            vec![("bare".into(), "Bare".into())]
        );
        assert_eq!(
            Read::Action(write).role("bare").await.unwrap(),
            Some(Vec::new())
        );
        assert_eq!(Read::Action(write).role("nulled").await.unwrap(), None);
        assert!(set_cap(write, "bare", "read", Some(true)).await.unwrap());
        assert_eq!(
            Read::Action(write).role("bare").await.unwrap(),
            Some(caps(&[("read", true)]))
        );
        assert!(!set_cap(write, "flat", "read", Some(true)).await.unwrap());
        assert!(set_cap(write, "odd", "read", Some(true)).await.unwrap());
        assert_eq!(
            Read::Action(write).role("odd").await.unwrap(),
            Some(caps(&[("read", true)]))
        );
        // A removed role the default role does not name leaves it as it is.
        update_option(write, "default_role", &text("odd"), None)
            .await
            .unwrap();
        assert!(remove_role(write, "bare").await.unwrap());
        assert_eq!(
            get_option(write, "default_role").await.unwrap(),
            text("odd")
        );
        crate::options::delete_option(write, "wp_user_roles")
            .await
            .unwrap();
        assert_eq!(editable_roles(write).await.unwrap(), Vec::new());
        assert_eq!(Read::Action(write).role("bare").await.unwrap(), None);
        assert!(add_role(write, "first", "First", &[]).await.unwrap());
        assert_eq!(
            editable_roles(write).await.unwrap(),
            vec![("first".into(), "First".into())]
        );
        assert_eq!(
            Read::Action(write).role("first").await.unwrap(),
            Some(Vec::new())
        );
    })
    .await;
}

#[tokio::test]
async fn roles_return_each_database_error() {
    let setup = async |write: &mut Write<'_>| {
        let role = text("contributor");
        update_option(write, "default_role", &role, None)
            .await
            .unwrap();
    };
    fails_at_each_step(setup, async |write, ()| {
        Read::Action(write).role("editor").await?;
        editable_roles(write).await?;
        add_role(write, "oracle_new", "New", &[]).await?;
        set_cap(write, "oracle_new", "read", Some(true)).await?;
        add_role_from(write, "oracle_copy", "Copy", "author", None).await?;
        sync_role(write, "oracle_copy", "editor", None).await?;
        remove_role(write, "contributor").await?;
        Ok(())
    })
    .await;
}

/// A synced capability takes its own value from the other role, not
/// another capability's, and a capability the other lacks is kept.
#[tokio::test]
async fn syncs_each_capability_to_its_own_value() {
    rolled_back(async |write| {
        let target = caps(&[("a", true), ("b", true), ("c", false)]);
        add_role(write, "target", "Target", &target).await.unwrap();
        let source = caps(&[("a", false), ("b", true), ("d", true)]);
        add_role(write, "source", "Source", &source).await.unwrap();
        assert!(sync_role(write, "target", "source", None).await.unwrap());
        let synced = caps(&[("a", false), ("b", true), ("c", false)]);
        assert_eq!(
            Read::Action(write).role("target").await.unwrap(),
            Some(synced)
        );
    })
    .await;
}

/// A copy or a sync limited to some capabilities writes nothing when the
/// source holds another, or the sync would change another.
#[tokio::test]
async fn copies_only_the_capabilities_allowed() {
    rolled_back(async |write| {
        let source = caps(&[("a", true), ("b", false)]);
        add_role(write, "source", "Source", &source).await.unwrap();
        let only = |names: &[&str]| {
            names
                .iter()
                .map(|name| name.to_string())
                .collect::<Vec<_>>()
        };
        let some = only(&["a"]);
        assert!(
            !add_role_from(write, "copy", "Copy", "source", Some(&some))
                .await
                .unwrap()
        );
        assert_eq!(Read::Action(write).role("copy").await.unwrap(), None);
        let both = only(&["b", "a"]);
        assert!(
            add_role_from(write, "copy", "Copy", "source", Some(&both))
                .await
                .unwrap()
        );
        assert_eq!(
            Read::Action(write).role("copy").await.unwrap(),
            Some(source.clone())
        );
        let target = caps(&[("a", false), ("c", true)]);
        add_role(write, "target", "Target", &target).await.unwrap();
        let none = only(&["c"]);
        assert!(
            !sync_role(write, "target", "source", Some(&none))
                .await
                .unwrap()
        );
        assert_eq!(
            Read::Action(write).role("target").await.unwrap(),
            Some(target)
        );
        // `c` is not shared, so it needs no place among them.
        assert!(
            sync_role(write, "target", "source", Some(&some))
                .await
                .unwrap()
        );
        let synced = caps(&[("a", true), ("c", true)]);
        assert_eq!(
            Read::Action(write).role("target").await.unwrap(),
            Some(synced)
        );
        // Now the values agree, the sync changes nothing that needs a place.
        assert!(
            sync_role(write, "target", "source", Some(&[]))
                .await
                .unwrap()
        );
        assert!(
            add_role_from(write, "empty", "Empty", "copy", Some(&both))
                .await
                .unwrap()
        );
    })
    .await;
}

/// `editable_roles()` lists the site's roles as slugs and display names in
/// stored order, without capabilities, reflecting additions and removals.
#[tokio::test]
async fn lists_editable_roles_in_site_order() {
    rolled_back(async |write| {
        let pair = |(slug, name): (&str, &str)| (slug.to_string(), name.to_string());
        let defaults: Vec<(String, String)> = [
            ("administrator", "Administrator"),
            ("editor", "Editor"),
            ("author", "Author"),
            ("contributor", "Contributor"),
            ("subscriber", "Subscriber"),
        ]
        .into_iter()
        .map(pair)
        .collect();
        assert_eq!(editable_roles(write).await.unwrap(), defaults);
        let granted = caps(&[("read", true), ("manage_options", true)]);
        assert!(
            add_role(write, "zeta", "Zeta Role|User role", &granted)
                .await
                .unwrap()
        );
        assert!(add_role(write, "alpha", "Alpha", &[]).await.unwrap());
        let mut expected = defaults.clone();
        expected.push(pair(("zeta", "Zeta Role|User role")));
        expected.push(pair(("alpha", "Alpha")));
        assert_eq!(editable_roles(write).await.unwrap(), expected);
        assert!(remove_role(write, "contributor").await.unwrap());
        expected.retain(|(slug, _)| slug != "contributor");
        assert_eq!(editable_roles(write).await.unwrap(), expected);
    })
    .await;
}
