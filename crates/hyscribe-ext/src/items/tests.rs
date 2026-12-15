// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;

const GUEST: &str = include_str!("../../guest/hyscribe.ext.toml");

/// The test extension's manifest, which names every list and every flag
/// but `[database] personal`, with that flag added and limits if `limits`.
fn full(limits: bool) -> Manifest {
    let limits = if limits {
        "[limits]\ncall_ms = 100\n"
    } else {
        ""
    };
    let text = format!("{GUEST}personal = true\n{limits}");
    Manifest::parse(text.as_bytes()).unwrap()
}

fn set(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|item| (*item).to_owned()).collect()
}

#[test]
fn every_grant_is_an_item() {
    let manifest = full(true);
    let items = of(&manifest);
    for item in [
        "capabilities.options:ext",
        "capabilities.post_types:ext_item",
        "capabilities.filesystem:uploads/ext",
        "capabilities.hash_schemes:ext_scheme",
        "capabilities.mail",
        "hooks",
        "hooks.sensitive:map_meta_cap",
        "meta.keys:_ext_*",
        "meta.read:_thumbnail_id",
        "taxonomies.read:category",
        "taxonomies.write:ext_kind",
        "rest.namespaces:ext/v1",
        "transients.names:ext_tmp_*",
        "transients.site:ext_site*",
        "roles.names:ext_manager",
        "roles.capabilities:read",
        "http.hosts:api.test",
        "request.client",
        "request.cookies:ext_pref",
        "options.read:users_can_register",
        "users.profiles",
        "users.logins",
        "users.meta:ext_title",
        "database.own:ext_log",
        "database.read:users",
        "database.write:postmeta",
        "database.personal",
        "limits",
    ] {
        assert!(items.contains(item), "{item}");
    }
    // A plain hook is never an item of its own.
    assert!(!items.iter().any(|item| item.starts_with("hooks.actions")));
    assert!(!items.contains("hooks.sensitive"));
    // Approving every item grants the manifest as it is.
    let all = granted(&manifest, &items).unwrap();
    assert_eq!(all, (manifest.grants.clone(), manifest.limits));
    // Each item withheld takes something away.
    for item in &items {
        let mut less = items.clone();
        less.remove(item);
        match granted(&manifest, &less) {
            Ok((grants, _)) => assert_ne!(grants, manifest.grants, "{item}"),
            Err(why) => assert_eq!(
                why,
                "limits is required: the extension does not run without it"
            ),
        }
    }
}

#[test]
fn nothing_approved_grants_nothing() {
    let manifest = full(false);
    let (grants, limits) = granted(&manifest, &BTreeSet::new()).unwrap();
    let none = Grants {
        plugin_file: manifest.grants.plugin_file.clone(),
        ..Grants::default()
    };
    assert_eq!(grants, none);
    assert_eq!(limits, Limits::default());
    assert!(mandatory(&manifest).is_empty());
}

#[test]
fn an_item_the_manifest_does_not_ask_for_grants_nothing() {
    let small = Manifest::parse(
        b"[extension]\nkind = 'plugin'\nid = 'demo'\nversion = '1'\nsdk = '0.1'\n\
          replaces = 'demo/demo.php'\nlicense = 'GPL-2.0-or-later'\nname = 'Demo'\n",
    )
    .unwrap();
    assert!(of(&small).is_empty());
    let everything = of(&full(false));
    let (grants, limits) = granted(&small, &everything).unwrap();
    assert_eq!((grants, limits), (small.grants, small.limits));
}

#[test]
fn the_plain_hooks_are_one_item() {
    let manifest = full(false);
    let mut items = of(&manifest);
    items.remove(HOOKS);
    let (grants, _) = granted(&manifest, &items).unwrap();
    assert!(grants.actions.is_empty() && grants.filters.is_empty() && grants.shortcodes.is_empty());
    assert_eq!(grants.sensitive, manifest.grants.sensitive);
    let one = set(&["hooks", "hooks.sensitive:map_meta_cap"]);
    let (grants, _) = granted(&manifest, &one).unwrap();
    assert_eq!(grants.actions, manifest.grants.actions);
    assert_eq!(grants.filters, manifest.grants.filters);
    assert_eq!(grants.shortcodes, manifest.grants.shortcodes);
    assert_eq!(grants.sensitive, set(&["map_meta_cap"]));
    assert_eq!(grants.options, BTreeSet::new());
}

#[test]
fn mandatory_items_are_the_limits_and_what_it_requires() {
    let manifest = full(true);
    assert_eq!(mandatory(&manifest), set(&["limits"]));
    let refused = granted(&manifest, &set(&["hooks"]));
    assert_eq!(
        refused,
        Err("limits is required: the extension does not run without it".into())
    );
    let (_, limits) = granted(&manifest, &set(&["limits"])).unwrap();
    assert_eq!(limits, manifest.limits);
    assert_ne!(limits, Limits::default());
    let text = format!("{GUEST}[limits]\ncall_ms = 100\n").replacen(
        "sdk = \"0.9\"",
        "sdk = \"0.9\"\nrequires = ['http.hosts:api.test', 'hooks']",
        1,
    );
    let requiring = Manifest::parse(text.as_bytes()).unwrap();
    assert_eq!(
        mandatory(&requiring),
        set(&["hooks", "http.hosts:api.test", "limits"])
    );
    assert_eq!(
        granted(&requiring, &set(&["limits", "hooks"])),
        Err("http.hosts:api.test is required: the extension does not run without it".into())
    );
    let approved = set(&["limits", "hooks", "http.hosts:api.test"]);
    let (grants, _) = granted(&requiring, &approved).unwrap();
    assert_eq!(grants.hosts, set(&["api.test"]));
    assert!(!grants.mail);
}
