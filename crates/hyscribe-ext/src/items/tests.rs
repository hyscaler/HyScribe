// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;

const GUEST: &str = include_str!("../../guest/hyscribe.ext.toml");

/// The test extension's manifest, which names every list and every flag
/// but `[database] personal` and `alter` and `[rest] api_keys`, with those and the keys
/// table added, and limits if `limits`.
fn full(limits: bool) -> Manifest {
    let limits = if limits {
        "[limits]\ncall_ms = 100\n"
    } else {
        ""
    };
    // A plain hook that is plain only for the option `ext` it is named after.
    let guest = GUEST.replacen("actions = [", "actions = [\n\"pre_option_ext\",", 1);
    let guest = guest
        .replacen("[rest]\n", "[rest]\napi_keys = true\n", 1)
        .replacen(
            "[database]\nown = [",
            "[database]\nown = [\"woocommerce_api_keys\", ",
            1,
        );
    let text = format!("{guest}personal = true\nalter = true\n{limits}");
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
        "capabilities.filesystem:uploads/ext_uploads",
        "capabilities.serve_folders:ext_downloads",
        "capabilities.hash_schemes:ext_scheme",
        "capabilities.image_sizes:ext_wide",
        "widgets.registers:ext_widget",
        "post_statuses.registers:ext_hold",
        "templates.own:templates/ext-archive.php",
        "templates.pages:ext_shop_page",
        "templates.theme_part",
        "capabilities.block_templates:404",
        "capabilities.block_template_parts:checkout-header",
        "capabilities.mail",
        "capabilities.images",
        "hooks",
        "hooks.sensitive:map_meta_cap",
        "meta.keys:_ext_*",
        "meta.read:_thumbnail_id",
        "taxonomies.read:category",
        "taxonomies.write:ext_kind",
        "rest.namespaces:ext/v1",
        "rest.api_keys",
        "transients.names:ext_tmp_*",
        "transients.site:ext_site*",
        "roles.names:ext_manager",
        "roles.capabilities:read",
        "roles.core_capabilities:level_9",
        "roles.copy_from:author",
        "roles.editable",
        "capabilities.core_posts:page",
        "capabilities.other_posts:post",
        "capabilities.other_posts:page",
        "capabilities.post_writes:rest",
        "http.hosts:api.test",
        "http.dynamic-hosts",
        "hooks.schedules:ext_minute=60",
        "hooks.background",
        "request.client",
        "init.reads",
        "request.cookies:ext_pref",
        "request.set_cookies:ext_pref",
        "request.script_cookies:ext_c_*",
        "headers.read:Nonce",
        "headers.send:X-Ext-Page",
        "options.read:users_can_register",
        "users.profiles",
        "users.logins",
        "users.queries",
        "users.capabilities",
        "users.meta:ext_title",
        "users.write:nickname",
        "users.login_write",
        "users.create:ext_customer",
        "users.own:user_email",
        "users.sign_in",
        "users.sessions",
        "users.log_out",
        "headers.range",
        "constants.read:WC_REMOVE_ALL_DATA",
        "comments.types:review",
        "uploads.files:ext-placeholder.png",
        "uploads.folders:ext_uploads",
        "uploads.handle:users",
        "uploads.handle:visitors",
        "database.own:ext_log",
        "database.read:users",
        "database.write:postmeta",
        "database.personal",
        "database.alter",
        "database.indexes:comments.ext_idx_type(comment_type,comment_post_ID)",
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
    // The hook plain only for an approved option stays out with it.
    let mut plain = manifest.grants.actions.clone();
    plain.remove("pre_option_ext");
    assert_eq!(grants.actions, plain);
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
        "sdk = \"0.10\"",
        "sdk = \"0.10\"\nrequires = ['http.hosts:api.test', 'hooks']",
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

/// Grants with every field holding one name or set, no `..`, so a field
/// added to [`Grants`] stops this test's build too.
fn marked() -> Grants {
    let one = || BTreeSet::from(["x".to_owned()]);
    Grants {
        actions: one(),
        filters: one(),
        shortcodes: one(),
        sensitive: one(),
        options: one(),
        meta: one(),
        read_meta: one(),
        post_types: one(),
        taxonomies: one(),
        read_taxonomies: one(),
        assign_taxonomies: one(),
        rest: one(),
        mail: true,
        images: true,
        filesystem: one(),
        transients: one(),
        site_transients: one(),
        roles: one(),
        capabilities: one(),
        core_capabilities: one(),
        copy_from: one(),
        editable_roles: true,
        core_posts: one(),
        other_posts: one(),
        change_posts: one(),
        post_writes: one(),
        hosts: one(),
        dynamic_hosts: true,
        dynamic_redirects: true,
        redirect_hosts: one(),
        remote_hosts: one(),
        remote_admin_hosts: one(),
        schedules: one(),
        background: true,
        long_calls: one(),
        client: true,
        init_reads: true,
        api_keys: true,
        profiles: true,
        logins: true,
        user_queries: true,
        served_users: one(),
        own_email: true,
        capabilities_of_users: true,
        user_meta: one(),
        user_writes: one(),
        login_write: true,
        user_creates: one(),
        customers: one(),
        delete_customers: one(),
        own_writes: one(),
        sign_in: true,
        sessions: true,
        log_out: true,
        range: true,
        hash_schemes: one(),
        image_sizes: one(),
        widgets: one(),
        post_statuses: one(),
        templates: one(),
        template_pages: one(),
        page_ids: std::collections::BTreeMap::new(),
        theme_part: true,
        block_templates: one(),
        block_template_parts: one(),
        database: Tables {
            own: one(),
            read: one(),
            write: one(),
            personal: true,
            alter: true,
            indexes: one(),
        },
        read_options: one(),
        cookies: one(),
        constants: one(),
        upload_files: one(),
        upload_folders: one(),
        serve_folders: one(),
        comment_types: one(),
        comment_client: true,
        comment_display: true,
        comment_status: true,
        comment_delete: true,
        upload_sideload: true,
        upload_contents: true,
        upload_write: one(),
        upload_handle: one(),
        set_cookies: one(),
        script_cookies: one(),
        read_headers: one(),
        send_headers: one(),
        own_nonce: one(),
        nonce_action: Some("x".into()),
        guest_nonces: one(),
        salt_hmac: true,
        render_blocks: true,
        dashboard_widgets: one(),
        bar_nodes: one(),
        core_settings: one(),
        hidden_items: one(),
        meta_boxes: one(),
        admin_scripts: true,
        plugin_file: None,
    }
}

#[test]
fn each_field_is_reached_by_one_entry_of_the_tables() {
    let mut all = Grants::default();
    let mut seen = Vec::new();
    let mut touch = |change: &dyn Fn(&mut Grants)| {
        let mut alone = Grants::default();
        change(&mut alone);
        assert_ne!(alone, Grants::default());
        assert!(!seen.contains(&alone), "two entries reach one field");
        change(&mut all);
        seen.push(alone);
    };
    let lists = LISTS.iter().map(|(_, list)| *list).chain(PLAIN);
    for list in lists {
        touch(&|g| {
            list(g).insert("x".to_owned());
        });
    }
    for &(_, flag) in FLAGS {
        touch(&|g| *flag(g) = true);
    }
    // The nonce's action is no item: it follows `rest.own_nonce`.
    all.nonce_action = Some("x".into());
    assert_eq!(all, marked());
    every_field(all.clone(), all.database);
    assert_eq!(seen.len(), LISTS.len() + FLAGS.len() + PLAIN.len());
}

#[test]
fn everything_approved_gives_exactly_the_manifest() {
    let mut manifest = full(false);
    manifest.grants = marked();
    manifest.grants.served_users = set(&["x:x"]);
    manifest.grants.customers = set(&["x"]);
    manifest.grants.delete_customers = set(&["x"]);
    let own = &mut manifest.grants.database.own;
    own.insert(API_KEYS.to_owned());
    manifest.grants.plugin_file = Some("demo/demo.php".into());
    let mut items = BTreeSet::new();
    for (key, _) in LISTS {
        items.insert(format!("{key}:x"));
    }
    items.insert("users.served:x:x".into());
    items.extend(FLAGS.iter().map(|(key, _)| (*key).to_owned()));
    items.insert(HOOKS.to_owned());
    items.insert(format!("database.own:{API_KEYS}"));
    let (grants, _) = granted(&manifest, &items).unwrap();
    assert_eq!(grants, manifest.grants);
    let (none, _) = granted(&manifest, &BTreeSet::new()).unwrap();
    assert_eq!(
        none,
        Grants {
            plugin_file: Some("demo/demo.php".into()),
            ..Grants::default()
        }
    );
}

#[test]
fn reading_users_goes_with_the_profiles() {
    let manifest = full(false);
    let mut items = of(&manifest);
    items.remove("users.profiles");
    assert!(items.contains("database.read:users"));
    let (grants, _) = granted(&manifest, &items).unwrap();
    assert!(!grants.profiles);
    assert!(!grants.database.read.contains("users"));
    assert_eq!(grants.check(), Ok(()));
    // The other reads stay.
    assert_eq!(
        grants.database.read.len() + 1,
        manifest.grants.database.read.len()
    );
    // With both approved nothing is dropped.
    let (grants, _) = granted(&manifest, &of(&manifest)).unwrap();
    assert!(grants.database.read.contains("users"));
}

#[test]
fn a_required_read_of_users_needs_the_profiles() {
    let text = format!("{GUEST}\n").replacen(
        "sdk = \"0.10\"",
        "sdk = \"0.10\"\nrequires = ['database.read:users']",
        1,
    );
    let manifest = Manifest::parse(text.as_bytes()).unwrap();
    let mut items = of(&manifest);
    items.remove("users.profiles");
    assert_eq!(
        granted(&manifest, &items),
        Err(
            "database.read:users is required but needs users.profiles, which is not approved"
                .into()
        )
    );
}

/// The accounts of a role it may not add are not its to change or delete.
#[test]
fn a_customer_s_role_goes_with_the_role() {
    let manifest = full(false);
    let role = "roles.names:ext_customer".to_string();
    for (customers, heading, words) in [
        (
            "users.customers:ext_customer",
            "Accounts of others it changes, by role",
            "gives an account whose only role is ext_customer a new email address or password, which whoever has them signs in with, for a signed in person who may edit users",
        ),
        (
            "users.delete_customers:ext_customer",
            "Accounts of others it deletes, by role",
            "deletes an account whose only role is ext_customer, with what the person wrote unless it goes to someone else, for a signed in person who may delete users",
        ),
    ] {
        assert!(cautious(customers, &|_, _| false));
        assert_eq!(
            described(&manifest, customers),
            Some((heading, words.to_string()))
        );
        // Each is approved by itself, and neither comes with the other.
        let mut items = BTreeSet::from([role.clone(), customers.to_string()]);
        let (grants, _) = granted(&manifest, &items).unwrap();
        let given = [&grants.customers, &grants.delete_customers];
        let given = given.map(|roles| roles.contains("ext_customer"));
        let changes = customers.starts_with("users.customers");
        assert_eq!(given, [changes, !changes]);
        items.remove(&role);
        let (grants, _) = granted(&manifest, &items).unwrap();
        assert!(grants.customers.is_empty() && grants.delete_customers.is_empty());
        assert_eq!(grants.check(), Ok(()));
        let requires = format!("sdk = \"0.10\"\nrequires = ['{customers}']");
        let text = GUEST.replacen("sdk = \"0.10\"", &requires, 1);
        let manifest = Manifest::parse(text.as_bytes()).unwrap();
        assert_eq!(
            granted(&manifest, &items),
            Err(format!(
                "{customers} is required but needs roles.names:ext_customer, which is not approved"
            ))
        );
    }
}

/// The users it is shown for a role and a capability go with either.
#[test]
fn the_users_of_a_role_go_with_the_role() {
    let served = "users.served:ext_customer:ext_manage";
    let requires = format!("sdk = \"0.10\"\nrequires = ['{served}']");
    let text = GUEST.replacen("sdk = \"0.10\"", &requires, 1);
    let required = Manifest::parse(text.as_bytes()).unwrap();
    for needs in ["roles.names:ext_customer", "roles.capabilities:ext_manage"] {
        let manifest = full(false);
        let mut items = of(&manifest);
        assert!(items.contains(served) && items.remove(needs), "{needs}");
        let (grants, _) = granted(&manifest, &items).unwrap();
        assert!(grants.served_users.is_empty(), "{needs}");
        assert_eq!(
            granted(&required, &items),
            Err(format!(
                "{served} is required but needs its role and its capability, which are not approved"
            ))
        );
    }
}

/// A role it may not add is one it creates no account with; a subscriber's
/// needs no other item.
#[test]
fn an_account_s_role_goes_with_the_role() {
    let manifest = full(false);
    let mut items = of(&manifest);
    items.remove("roles.names:ext_customer");
    items.remove("roles.names:ext_shop");
    let (grants, _) = granted(&manifest, &items).unwrap();
    assert_eq!(grants.user_creates, set(&["subscriber"]));
    assert_eq!(grants.check(), Ok(()));
    let text = GUEST.replacen(
        "sdk = \"0.10\"",
        "sdk = \"0.10\"\nrequires = ['users.create:ext_shop']",
        1,
    );
    let manifest = Manifest::parse(text.as_bytes()).unwrap();
    assert_eq!(
        granted(&manifest, &items),
        Err(
            "users.create:ext_shop is required but needs roles.names:ext_shop, which is not approved"
                .into()
        )
    );
}

#[test]
fn a_script_cookie_goes_with_the_cookie_set() {
    let manifest = full(false);
    let mut items = of(&manifest);
    items.remove("request.set_cookies:ext_c_*");
    let (grants, _) = granted(&manifest, &items).unwrap();
    assert!(grants.script_cookies.is_empty());
    assert_eq!(grants.set_cookies, set(&["ext_pref"]));
    assert_eq!(grants.check(), Ok(()));
    let text = format!("{GUEST}\n").replacen(
        "sdk = \"0.10\"",
        "sdk = \"0.10\"\nrequires = ['request.script_cookies:ext_c_*']",
        1,
    );
    let manifest = Manifest::parse(text.as_bytes()).unwrap();
    assert_eq!(
        granted(&manifest, &items),
        Err("request.script_cookies:ext_c_* is required but needs request.set_cookies, which is not approved".into())
    );
}

#[test]
fn core_capabilities_go_with_the_roles() {
    let manifest = full(false);
    let mut items = of(&manifest);
    items.retain(|item| !item.starts_with("roles.names:"));
    assert!(items.contains("roles.core_capabilities:read"));
    let (grants, _) = granted(&manifest, &items).unwrap();
    assert!(grants.roles.is_empty() && grants.core_capabilities.is_empty());
    assert_eq!(grants.check(), Ok(()));
    let text = format!("{GUEST}\n").replacen(
        "sdk = \"0.10\"",
        "sdk = \"0.10\"\nrequires = ['roles.core_capabilities:read']",
        1,
    );
    let manifest = Manifest::parse(text.as_bytes()).unwrap();
    assert_eq!(
        granted(&manifest, &items),
        Err(
            "roles.core_capabilities:read is required but needs a roles.names item, which is not approved"
                .into()
        )
    );
}

/// API clients are checked against the keys table, so the grant goes with
/// it, and requiring the one without the other is refused.
#[test]
fn api_keys_go_with_their_table() {
    let manifest = full(false);
    let mut items = of(&manifest);
    items.remove("database.own:woocommerce_api_keys");
    let (grants, _) = granted(&manifest, &items).unwrap();
    assert!(!grants.api_keys && !effective(&manifest, &items).api_keys);
    let mut required = manifest.clone();
    required.requires.insert("rest.api_keys".into());
    assert_eq!(
        granted(&required, &items),
        Err(
            "rest.api_keys is required but needs database.own:woocommerce_api_keys, which is not approved"
                .into()
        )
    );
    assert!(granted(&required, &of(&manifest)).unwrap().0.api_keys);
}

#[test]
fn no_withheld_item_leaves_grants_the_checks_refuse() {
    let manifest = full(false);
    let items = of(&manifest);
    for item in &items {
        let mut less = items.clone();
        less.remove(item);
        let (grants, _) = granted(&manifest, &less).unwrap();
        assert_eq!(grants.check(), Ok(()), "{item}");
    }
}

/// Changing posts goes with their type and assigning terms with reading
/// them; an extension that requires either does not run without both.
#[test]
fn a_change_goes_with_what_it_changes() {
    let mut manifest = full(false);
    let grants = &mut manifest.grants;
    grants.other_posts = set(&["post", "page"]);
    grants.change_posts = set(&["post", "page"]);
    grants.read_taxonomies = set(&["brand", "label"]);
    grants.assign_taxonomies = set(&["brand", "label"]);
    for (item, needed) in [
        (
            "capabilities.change_posts:post",
            "capabilities.other_posts:post",
        ),
        ("taxonomies.assign:brand", "taxonomies.read:brand"),
    ] {
        manifest.requires = set(&[]);
        let mut approved = of(&manifest);
        approved.remove(needed);
        let (left, _) = granted(&manifest, &approved).unwrap();
        assert_eq!(left.check(), Ok(()), "{needed}");
        let kept = left.change_posts.len() + left.assign_taxonomies.len();
        assert_eq!(kept, 3, "{needed}");
        manifest.requires = set(&[item]);
        let why = format!("{item} is required but needs {needed}, which is not approved");
        assert_eq!(granted(&manifest, &approved).map(drop), Err(why));
        approved.insert(needed.into());
        assert!(granted(&manifest, &approved).is_ok());
    }
}

#[test]
fn a_hook_exempt_by_a_refused_option_is_dropped() {
    let manifest = full(false);
    assert!(manifest.grants.actions.contains("pre_option_ext"));
    let mut items = of(&manifest);
    items.remove("capabilities.options:ext");
    let (grants, _) = granted(&manifest, &items).unwrap();
    assert!(!grants.actions.contains("pre_option_ext"));
    assert!(!grants.actions.is_empty());
    assert_eq!(grants.check(), Ok(()));
    // With the option approved it stays.
    let (grants, _) = granted(&manifest, &of(&manifest)).unwrap();
    assert!(grants.actions.contains("pre_option_ext"));
}

/// The types of public files are described in words of their own, the
/// script's warning among them.
#[test]
fn public_file_types_are_worded_apart() {
    let mut manifest = full(true);
    manifest.grants.upload_write = set(&["css", "js"]);
    for kind in ["css", "js"] {
        let item = format!("uploads.write:{kind}");
        let (heading, words) = described(&manifest, &item).unwrap();
        assert_eq!(heading, "Public files it writes");
        assert_eq!(words, crate::grants::public_words(kind));
    }
}

/// Every item has a heading and words, worded as the Plugins screen words
/// its grant; a name that is no item has none.
#[test]
fn every_item_is_described() {
    let manifest = full(true);
    for item in of(&manifest) {
        let (heading, words) = described(&manifest, &item).unwrap();
        assert!(!heading.is_empty() && !words.is_empty(), "{item}");
    }
    let said = |item: &str| described(&manifest, item).unwrap();
    assert_eq!(
        said("hooks"),
        ("Hooks", "its actions, filters and shortcodes".into())
    );
    assert_eq!(
        said("limits"),
        (
            "Limits",
            "100 ms a call, 250 ms a request and 16 MiB".into()
        )
    );
    assert_eq!(said("capabilities.mail"), ("Mail", "wp_mail()".into()));
    let named = "hooks.sensitive:admin_action_copy";
    let mut acting = manifest.clone();
    acting.grants.sensitive.insert("admin_action_copy".into());
    assert_eq!(
        described(&acting, named).unwrap(),
        (
            "Sensitive hooks",
            "admin_action_copy: does its action copy for a link or form of the admin, after its own check of who asks".into()
        )
    );
    assert_eq!(
        said("admin.meta_boxes:post"),
        (
            "Meta boxes it adds to the editors of",
            "boxes in the editor of post, and the whole form its save sends: in the classic editor the title, text and custom fields too".into()
        )
    );
    let writes = [
        ("rest", "its REST routes, a visitor's requests too"),
        (
            "page",
            "page views, Ajax requests and form posts, a visitor's too",
        ),
        ("admin", "hs-admin screens, for the person signed in"),
    ];
    for (kind, words) in writes {
        let item = format!("capabilities.post_writes:{kind}");
        let of = ("Requests it writes its posts in", words.to_string());
        assert_eq!(said(&item), of);
    }
    let edits = "edits copies of the media library's images, saved as new files and attachments";
    assert_eq!(said("capabilities.images"), ("Images", edits.into()));
    assert_eq!(
        said("roles.copy_from:author"),
        (
            "Roles it copies",
            "creates roles with the capabilities of author".into()
        )
    );
    assert_eq!(
        said("roles.editable"),
        (
            "Reads of roles",
            "the site's editable role slugs and display names".into()
        )
    );
    assert_eq!(
        said("request.client"),
        (
            "Reads of the request",
            "the client's address, user agent and referer".into()
        )
    );
    assert_eq!(
        said("init.reads"),
        (
            "Reads at load",
            "its own transients and tables, as it loads".into()
        )
    );
    assert_eq!(
        said("rest.api_keys"),
        (
            "Signs in API clients",
            "WooCommerce REST API keys: their user acts in the wc/ and wc- namespaces".into()
        )
    );
    assert!(said("users.profiles").1.starts_with("display names"));
    assert_eq!(
        said("templates.pages:ext_shop_page"),
        (
            "Pages whose template it may take over",
            "the page the option ext_shop_page holds, once you approve it".into()
        )
    );
    assert_eq!(
        said("users.logins"),
        (
            "Reads of users",
            "sign in names and registration dates".into()
        )
    );
    assert_eq!(
        said("users.capabilities"),
        ("Reads of users", "what any user may do".into())
    );
    assert_eq!(
        said("users.write:nickname"),
        ("User fields it writes", "nickname of any user".into())
    );
    assert_eq!(
        said("users.login_write"),
        (
            "Sign in names it changes",
            "changes the names users sign in with, which signs them out everywhere".into()
        )
    );
    // Each of the two items that together tell addresses names them.
    let lists = "lists and searches every user, customers included, with their roles";
    let while_acting = "and when they registered, while the person acting may list users";
    assert_eq!(
        said("users.queries"),
        (
            "Lists of all users",
            format!("{lists}, email addresses {while_acting}")
        )
    );
    assert_eq!(
        said("database.personal").1,
        format!("{}, users' email addresses", crate::tables::PERSONAL)
    );
    let served = |manifest: &Manifest| described(manifest, "users.served:shopper:shop_run");
    let shown = "shows whoever holds shop_run the users whose only role is shopper, with their";
    let without = "and the user meta it reads, without the right to list users";
    assert_eq!(
        served(&manifest).unwrap().1,
        format!("{shown} profiles, email addresses {without}")
    );
    let mut alone = manifest.clone();
    alone.grants.database.personal = false;
    assert_eq!(
        served(&alone).unwrap().1,
        format!("{shown} profiles {without}")
    );
    assert_eq!(
        described(&alone, "users.queries").unwrap().1,
        format!("{lists} {while_acting}")
    );
    alone.grants.user_queries = false;
    let personal = described(&alone, "database.personal").unwrap().1;
    assert_eq!(personal, crate::tables::PERSONAL);
    assert_eq!(
        said("users.create:ext_customer"),
        (
            "Accounts it creates, by role",
            "creates accounts with the role ext_customer".into()
        )
    );
    assert_eq!(
        said("users.own:user_email"),
        (
            "Fields of their own account a user changes with it",
            "user_email of the current user".into()
        )
    );
    assert_eq!(
        said("users.sign_in"),
        (
            "Signs users in",
            "checks a user's password and signs them in".into()
        )
    );
    assert_eq!(
        said("users.sessions"),
        (
            "Starts sessions",
            "signs in, without a password, an account it has just created or the current user again"
                .into()
        )
    );
    assert_eq!(
        said("users.log_out"),
        ("Logs users out", "ends the current user's session".into())
    );
    assert_eq!(
        said("headers.range"),
        (
            "Which part of a file is asked for",
            "reads from a request's Range header which part of a file the browser asks for, on any page"
                .into()
        )
    );
    assert_eq!(
        said("database.read:posts"),
        (
            "Database tables it reads",
            format!("posts: {}", crate::tables::shows("posts").unwrap())
        )
    );
    assert_eq!(
        said("database.read:ext_other"),
        ("Database tables it reads", "ext_other".into())
    );
    assert_eq!(
        said("database.write:posts"),
        ("Database tables it writes", crate::tables::written("posts"))
    );
    assert!(crate::tables::written("posts").contains("without the filtering"));
    assert_eq!(
        said("database.write:ext_fields"),
        ("Database tables it writes", "ext_fields".into())
    );
    assert_eq!(
        said("http.hosts:api.test"),
        ("Sends requests to", "api.test".into())
    );
    let kept = "Files it keeps from requests of";
    assert_eq!(
        said("uploads.handle:users"),
        (
            kept,
            "files sent by signed in users who may upload files".into()
        )
    );
    assert_eq!(
        said("uploads.handle:visitors"),
        (
            kept,
            "files sent by anyone, visitors included, kept in the uploads folder and, through the media library call, added to the media library"
                .into()
        )
    );
    assert_eq!(said("uploads.handle:others"), (kept, "others".into()));
    // A capability that reaches past content says so; any other is its name.
    let (heading, words) = said("roles.core_capabilities:level_9");
    assert_eq!(heading, "WordPress capabilities its roles hold");
    assert!(words.starts_with("level_9: ranks the role above an editor"));
    assert_eq!(
        said("roles.core_capabilities:edit_pages"),
        (heading, "edit_pages".into())
    );
    assert_eq!(
        said("rest.own_nonce:ext/store"),
        (
            crate::grants::OWN_NONCE,
            "ext/store: its nonce ext_store in place of X-WP-Nonce".into()
        )
    );
    assert_eq!(
        said("capabilities.salt_hmac"),
        ("Signs tokens", crate::grants::SALT_HMAC.into())
    );
    assert_eq!(described(&manifest, "nothing"), None);
    assert_eq!(described(&manifest, "nothing:x"), None);
    let (heading, words) = said("http.hosts:*.api.example.com");
    assert_eq!(heading, "Sends requests to");
    assert!(
        words.contains("any one label under api.example.com"),
        "{words}"
    );
    assert!(words.contains("owners of that domain"), "{words}");
    assert_eq!(said("http.hosts:www.google.com").1, "www.google.com");
    assert_eq!(
        said("comments.client"),
        ("Reads of comments", crate::grants::COMMENT_CLIENT.into())
    );
    assert_eq!(
        said("capabilities.render_blocks"),
        (
            "Blocks it has rendered",
            crate::grants::RENDER_BLOCKS.into()
        )
    );
    assert_eq!(
        said("comments.display"),
        ("Comments it shows", crate::grants::COMMENT_DISPLAY.into())
    );
    assert_eq!(
        said("comments.status"),
        (
            "Comment statuses it changes",
            crate::grants::COMMENT_STATUS.into()
        )
    );
    assert_eq!(
        said("comments.delete"),
        ("Comments it deletes", crate::grants::COMMENT_DELETE.into())
    );
    let words = crate::grants::public_words("js");
    assert!(words.contains("authority of the site"), "{words}");
    for (kind, ends) in [
        ("css", ".css"),
        ("json", ".json"),
        ("txt", ".txt"),
        ("csv", ".csv"),
        ("map", ".map"),
    ] {
        assert!(crate::grants::public_words(kind).contains(ends), "{kind}");
    }
    assert_eq!(crate::grants::public_words("other"), "other");
    assert_eq!(
        said("uploads.sideload"),
        ("Files it writes from bytes", crate::grants::SIDELOAD.into())
    );
    assert_eq!(
        said("uploads.contents"),
        (
            "Files it reads as they are uploaded",
            crate::grants::UPLOAD_CONTENTS.into()
        )
    );
    let (heading, words) = said("http.redirect_hosts:*.auth.example.org");
    assert_eq!(heading, "Sends visitors to");
    assert!(
        words.contains("any one label under auth.example.org"),
        "{words}"
    );
    let (_, words) = said("http.redirect_hosts:pay.example.com");
    assert_eq!(
        words,
        "https pages of pay.example.com, where it redirects a visitor"
    );
    assert!(cautious("http.redirect_hosts:pay.example.com", &|_, _| {
        false
    }));
}

/// The items of `[assets]` say that code of another site runs on the
/// pages, and that its owner learns who visits; they are shown unchecked.
#[test]
fn remote_asset_hosts_say_whose_code_runs_where() {
    let manifest = full(true);
    let said = |item: &str| described(&manifest, item).unwrap();
    let (heading, words) = said("assets.remote_hosts:cdn.example.com");
    assert_eq!(
        heading,
        "Loads scripts and styles of other sites on its pages"
    );
    assert!(words.contains("cdn.example.com"), "{words}");
    // Such code shares its origin with hs-admin, and other markup is free.
    let who = "can act as a signed in one, an administrator included";
    assert!(words.contains(who), "{words}");
    assert!(words.contains("not held to this list"), "{words}");
    assert!(words.contains("is told who visits"), "{words}");
    let (_, words) = said("assets.remote_hosts:*.widgets.example.org");
    assert!(
        words.contains(
            "any one label under widgets.example.org, the owners of that domain included"
        ),
        "{words}"
    );
    let (heading, words) = said("assets.remote_admin_hosts:cdn.example.com");
    assert_eq!(
        heading,
        "Loads scripts and styles of other sites in hs-admin"
    );
    assert!(words.contains("an administrator's session"), "{words}");
    for key in ["assets.remote_hosts", "assets.remote_admin_hosts"] {
        assert!(cautious(&format!("{key}:cdn.example.com"), &|_, _| false));
    }
}

/// `[admin] scripts` is one item, shown unchecked, that says its scripts run
/// as the person looking at the screen.
#[test]
fn admin_scripts_say_whose_session_they_run_with() {
    let manifest = full(false);
    assert!(of(&manifest).contains("admin.scripts"));
    let (heading, words) = described(&manifest, "admin.scripts").unwrap();
    assert_eq!(heading, "Scripts on admin screens");
    assert_eq!(
        words,
        "Run its own scripts on admin screens. They run as the person looking at the screen, so they can do anything that person can do on this site."
    );
    assert!(cautious("admin.scripts", &|_, _| false));
    assert!(named("admin.scripts"));
    // Refused, it is withheld; the test extension asks for it alone.
    let mut items = of(&manifest);
    items.remove("admin.scripts");
    assert!(!granted(&manifest, &items).unwrap().0.admin_scripts);
    assert!(granted(&manifest, &of(&manifest)).unwrap().0.admin_scripts);
}

/// An extension of an SDK before 0.10 that names a hook or an `[admin]` list
/// putting scripts or markup on hs-admin screens is told of with the item's
/// words; one that names none, and one of SDK 0.10, are not.
#[test]
fn an_earlier_sdk_is_told_of_its_admin_scripts() {
    let manifest = |sdk: &str, more: &str| {
        let text = format!(
            "[extension]\nkind = 'plugin'\nid = 'demo'\nversion = '1'\nsdk = '{sdk}'\n\
             replaces = 'demo/demo.php'\nlicense = 'GPL-2.0-or-later'\nname = 'Demo'\n{more}"
        );
        Manifest::parse(text.as_bytes()).unwrap()
    };
    let words = Some(crate::grants::ADMIN_SCRIPTS_WORDS);
    for more in [
        "[hooks]\nactions = ['admin_enqueue_scripts']\n",
        "[hooks]\nactions = ['load-tools.php']\n",
        "[hooks]\nfilters = ['manage_posts_columns']\n",
        "[admin]\ndashboard_widgets = ['demo']\n",
        "[admin]\nbar_nodes = ['demo']\n",
        "[admin]\ncore_settings = ['permalink']\n",
    ] {
        assert_eq!(admin_scripts_note(&manifest("0.9", more)), words, "{more}");
        assert_eq!(admin_scripts_note(&manifest("0.10", more)), None, "{more}");
    }
    let plain = manifest("0.9", "[hooks]\nactions = ['wp_head']\n");
    assert_eq!(admin_scripts_note(&plain), None);
    assert_eq!(admin_scripts_note(&manifest("0.9", "")), None);
}

/// An option that gives control over the site is warned of where it may be
/// written, in any case and under a prefix, one line for each; none is where
/// it is only read, for an extension's own option or for another permission.
#[test]
fn the_options_that_control_a_site_are_warned_of() {
    let role =
        "Writing default_role chooses the role every new account gets, administrator included.";
    assert_eq!(warnings("capabilities.options:default_role"), [role]);
    assert_eq!(warnings("capabilities.options:Default_Role"), [role]);
    assert_eq!(warnings("capabilities.options:default_*"), [role]);
    let named = |item: &str| {
        let lines = warnings(&format!("capabilities.options:{item}"));
        let option = |line: &String| line.split(' ').nth(1).unwrap().to_owned();
        lines.iter().map(option).collect::<Vec<_>>()
    };
    for option in [
        "users_can_register",
        "active_plugins",
        "siteurl",
        "home",
        "admin_email",
        "new_admin_email",
        "template",
        "stylesheet",
        "permalink_structure",
        "upload_path",
        "upload_url_path",
    ] {
        assert_eq!(named(option), [option]);
    }
    assert_eq!(named("upload_*"), ["upload_path", "upload_url_path"]);
    for roles in [
        "wp_user_roles",
        "shop_user_roles",
        "wp_u*",
        "shop_user_roles*",
    ] {
        assert_eq!(named(roles), ["user_roles"], "{roles}");
    }
    assert_eq!(named("*").len(), CONTROL.len());
    for own in ["ext", "ext_*", "homes", "template_", "my_home", "shop_u*"] {
        assert!(named(own).is_empty(), "{own}");
    }
    for item in ["options.read:home", "transients.names:home", "hooks"] {
        assert!(warnings(item).is_empty(), "{item}");
    }
}

/// An added action or filter names its hook; a shortcode has none, nor has
/// an item without a name.
#[test]
fn an_added_item_names_its_hook() {
    for (item, hook) in [
        (format!("{ADDED_ACTION}:init"), Some("init")),
        (format!("{ADDED_FILTER}:the_title"), Some("the_title")),
        (format!("{ADDED_SHORTCODE}:ext"), None),
        (ADDED_ACTION.to_string(), None),
    ] {
        assert_eq!(hook_of(&item), hook, "{item}");
    }
}

/// The items shown unchecked until decided (ADR 0032's defaults): a copy
/// of the administrator, or of any role holding a capability that manages
/// the site, its users or its plugins, among them.
#[test]
fn the_cautious_items() {
    // `shop_admin` holds `manage_options`; `author` holds none of them.
    let holds = |role: &str, cap: &str| role == "shop_admin" && cap == "manage_options";
    for item in [
        "hooks.sensitive:map_meta_cap",
        "http.hosts:api.test",
        "capabilities.mail",
        "request.client",
        "rest.api_keys",
        "capabilities.other_posts:product",
        "capabilities.change_posts:product",
        "taxonomies.assign:product_cat",
        "comments.delete",
        "users.logins",
        "users.served:ext_customer:ext_cap",
        "users.own_email",
        "users.queries",
        "users.write:nickname",
        "users.login_write",
        "users.capabilities",
        "users.create:ext_customer",
        "users.own:user_email",
        "users.sign_in",
        "users.sessions",
        "users.log_out",
        "database.personal",
        "templates.pages:ext_shop_page",
        "database.write:postmeta",
        "uploads.handle:visitors",
        "uploads.write:js",
        "uploads.contents",
        "roles.copy_from:administrator",
        "roles.copy_from:shop_admin",
        "rest.own_nonce:ext/store",
        "capabilities.guest_nonces:ext_guest",
        "capabilities.salt_hmac",
    ] {
        assert!(cautious(item, &holds), "{item}");
    }
    for item in [
        "hooks",
        "limits",
        "capabilities.options:ext",
        "users.profiles",
        "database.write:ext_fields",
        "database.read:posts",
        "uploads.handle:users",
        "uploads.write:css",
        "uploads.write:json",
        "roles.copy_from:author",
        "roles.editable",
    ] {
        assert!(!cautious(item, &holds), "{item}");
    }
    for cap in ESCALATING {
        let holds = |role: &str, held: &str| role == "custom" && held == cap;
        assert!(cautious("roles.copy_from:custom", &holds), "{cap}");
    }
}

/// `named` accepts the items `of` names and nothing else: a list's key with a
/// printable name of 1 to 255 bytes, a flag, hooks or limits.
#[test]
fn named_items_are_those_of_names() {
    assert!(named("capabilities.options:blogname"));
    assert!(named(&format!("capabilities.options:{}", "a".repeat(255))));
    assert!(!named(&format!("capabilities.options:{}", "a".repeat(256))));
    assert!(!named("capabilities.options:"));
    assert!(!named("capabilities.options:has space"));
    assert!(!named("capabilities.options:tab\t"));
    assert!(!named("capabilities.options:caf\u{e9}"));
    assert!(!named("unknown.list:name"));
    assert!(!named("capabilities.mail:name"));
    assert!(named("capabilities.mail"));
    assert!(!named("roles.editable:administrator"));
    assert!(named("roles.editable"));
    assert!(named("users.logins"));
    assert!(named("users.capabilities"));
    assert!(named(HOOKS));
    assert!(named(LIMITS));
    assert!(!named("capabilities.options"));
    assert!(!named("nothing"));
}

/// A page's option goes with the option: withholding the option the
/// extension owns takes the page's template with it, never the extension.
#[test]
fn a_page_goes_with_its_option() {
    let manifest = full(false);
    let mut approved = of(&manifest);
    let grants = effective(&manifest, &approved);
    assert!(grants.template_pages.contains("ext_shop_page"));
    approved.remove("capabilities.options:ext_shop_page");
    let grants = effective(&manifest, &approved);
    assert!(grants.template_pages.is_empty());
    assert!(!grants.options.contains("ext_shop_page"));
    assert!(grants.check().is_ok());
    // The page item alone, with no option, grants nothing.
    let alone = set(&["templates.pages:ext_shop_page"]);
    assert!(effective(&manifest, &alone).template_pages.is_empty());
}

#[test]
fn hosts_the_owner_names_are_granted_with_the_flag_only() {
    let manifest = full(false);
    let named = "http.hosts:hooks.example";
    assert!(allows(&manifest, named));
    assert!(allows(&manifest, "http.hosts:api.test"));
    assert!(!allows(&manifest, "http.hosts:Bad Host"));
    assert!(!allows(&manifest, "http.hosts:*"));
    assert!(!allows(&manifest, "capabilities.options:other"));
    assert_eq!(host_item(named), Some("hooks.example"));
    assert_eq!(host_item("http.hosts:-x.example"), None);
    assert_eq!(host_item("http.hosts:"), None);
    assert_eq!(host_item("options.read:x"), None);
    let mut approved = set(&["http.dynamic-hosts", named]);
    let (grants, _) = granted(&manifest, &approved).unwrap();
    assert_eq!(grants.hosts, set(&["hooks.example"]));
    assert!(grants.dynamic_hosts);
    // The flag withheld, the host the owner named goes with it.
    approved.remove("http.dynamic-hosts");
    let (grants, _) = granted(&manifest, &approved).unwrap();
    assert!(grants.hosts.is_empty() && !grants.dynamic_hosts);
    // A manifest that does not ask to have hosts named allows none.
    let text = GUEST.replacen("dynamic = true\n", "", 1);
    let plain = Manifest::parse(text.as_bytes()).unwrap();
    assert!(!allows(&plain, named));
    let (grants, _) = granted(&plain, &set(&["http.dynamic-hosts", named])).unwrap();
    assert!(grants.hosts.is_empty());
}

#[test]
fn redirect_hosts_the_owner_names_need_their_own_flag() {
    let manifest = full(false);
    let named = "http.redirect_hosts:files.example";
    assert_eq!(owner_host(&manifest, named), Some("files.example"));
    assert_eq!(owner_heading(named), "Sends visitors to");
    assert_eq!(
        owner_heading("http.hosts:files.example"),
        "Sends requests to"
    );
    // A list named without a host, or one that only begins as this does.
    for list in [
        "http.redirect_hosts",
        "http.redirect_hosts_of:files.example",
    ] {
        assert_eq!(owner_host(&manifest, list), None);
        assert_eq!(owner_heading(list), "Sends requests to");
    }
    for wrong in ["localhost", "10.0.0.1", "a.0x7f", "*.example.com", ""] {
        assert!(!allows(&manifest, &format!("http.redirect_hosts:{wrong}")));
    }
    let to = "https://files.example/a";
    let with = |items: &[&str]| granted(&manifest, &set(items)).unwrap().0.redirects_to(to);
    assert!(with(&["http.dynamic-redirect-hosts", named]));
    assert!(!with(&[named]));
    assert!(!with(&["http.dynamic-hosts", named]));
    assert!(!with(&[
        "http.dynamic-redirect-hosts",
        "http.hosts:files.example"
    ]));
    let text = GUEST.replacen("redirect_dynamic = true\n", "", 1);
    let plain = Manifest::parse(text.as_bytes()).unwrap();
    assert!(!allows(&plain, named) && allows(&plain, "http.hosts:files.example"));
    assert!(cautious("http.dynamic-redirect-hosts", &|_, _| false));
}

#[test]
fn the_new_items_are_described_and_cautious() {
    let manifest = full(false);
    let words = |item| described(&manifest, item).unwrap();
    assert_eq!(
        words("http.dynamic-redirect-hosts"),
        (
            "Sends visitors to hosts the site names",
            "the hosts the site's owner names, such as the one a shop keeps its downloads on"
                .to_owned()
        )
    );
    assert_eq!(
        words("http.dynamic-hosts"),
        (
            "Sends requests to hosts the site names",
            "the hosts the site's owner names, such as an address a user types".to_owned()
        )
    );
    assert_eq!(
        words("hooks.schedules:ext_minute=60"),
        ("Cron recurrences it adds", "ext_minute=60".to_owned())
    );
    assert_eq!(
        words("hooks.background"),
        (
            "Runs its cron events in the background",
            "up to 30 seconds a cron event, where a page takes at most 2".to_owned()
        )
    );
    let holds = |_: &str, _: &str| false;
    assert!(cautious("http.dynamic-hosts", &holds));
    assert!(cautious("http.hosts:hooks.example", &holds));
    assert!(!cautious("hooks.schedules:ext_minute=60", &holds));
    assert!(!cautious("hooks.background", &holds));
}

/// An approved other post type is worded for the Permissions screen.
#[test]
fn an_other_post_type_is_described() {
    let (heading, words) = described(&full(false), "capabilities.other_posts:product").unwrap();
    assert_eq!(
        heading,
        "Posts of other types it creates for the person using it"
    );
    assert!(words.starts_with("product: reads the product posts the person using it may edit"));
    assert!(words.contains("never for a visitor or in the background"));
    let (heading, words) = described(&full(false), "capabilities.change_posts:product").unwrap();
    assert_eq!(
        heading,
        "Posts of other types it changes and deletes for the person using it"
    );
    assert!(words.starts_with("product: updates, trashes, restores and deletes for good"));
    let (heading, words) = described(&full(false), "taxonomies.assign:product_cat").unwrap();
    assert_eq!(heading, "Taxonomies of others whose terms it assigns");
    assert!(words.starts_with("product_cat: gives its terms to the posts it writes"));
    let (heading, words) = described(&full(false), "taxonomies.write:pa_*").unwrap();
    assert_eq!(heading, "Taxonomies it registers");
    assert_eq!(
        words,
        "pa_*: every taxonomy whose name starts so, made as the site needs them"
    );
    let (_, words) = described(&full(false), "taxonomies.write:brand").unwrap();
    assert_eq!(words, "brand");
}
