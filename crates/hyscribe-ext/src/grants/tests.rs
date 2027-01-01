// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;
use hyscribe_phpser::Key;

fn set(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|name| (*name).into()).collect()
}

fn grants() -> Grants {
    Grants {
        actions: set(&["init", "wpcf7_event"]),
        filters: set(&["the_content", "option_wpcf7"]),
        shortcodes: set(&["contact-form-7"]),
        sensitive: set(&["map_meta_cap", "option_siteurl"]),
        options: set(&["wpcf7"]),
        meta: set(&["_form", "_yoast_wpseo_*"]),
        read_meta: set(&["_form", "_thumbnail_id"]),
        post_types: set(&["wpcf7_contact_form"]),
        taxonomies: set(&["wpcf7_kind"]),
        read_taxonomies: set(&["category", "product_cat"]),
        assign_taxonomies: set(&["product_cat"]),
        rest: set(&["contact-form-7/v1"]),
        mail: true,
        images: true,
        filesystem: set(&["uploads/wpcf7_uploads"]),
        transients: set(&["wpcf7_*"]),
        site_transients: set(&["wpcf7_site"]),
        roles: set(&["wpseo_manager"]),
        capabilities: set(&["wpseo_manage_options"]),
        core_capabilities: set(&["edit_pages", "level_9"]),
        copy_from: set(&["editor"]),
        editable_roles: true,
        core_posts: set(&["page"]),
        other_posts: set(&["post", "page"]),
        change_posts: set(&["post"]),
        post_writes: set(&["rest", "page", "admin"]),
        hosts: set(&["www.google.com"]),
        dynamic_hosts: true,
        dynamic_redirects: true,
        redirect_hosts: set(&["pay.example.com"]),
        remote_hosts: set(&["cdn.example.com", "*.assets.example.org"]),
        remote_admin_hosts: set(&["admin.example.com", "*.admin-assets.example.org"]),
        schedules: set(&["wpcf7_minute=60"]),
        background: true,
        long_calls: set(&[]),
        client: true,
        init_reads: false,
        api_keys: false,
        profiles: true,
        logins: true,
        user_queries: true,
        served_users: set(&["wpseo_manager:wpseo_manage_options"]),
        own_email: true,
        capabilities_of_users: true,
        user_meta: set(&["wpseo_title", "_yoast_wpseo_*"]),
        user_writes: set(&["nickname", "description"]),
        login_write: true,
        user_creates: set(&["wpseo_manager"]),
        customers: set(&["wpseo_manager"]),
        delete_customers: set(&["wpseo_manager"]),
        own_writes: set(&["user_email"]),
        sign_in: true,
        sessions: true,
        log_out: true,
        range: true,
        hash_schemes: set(&["wpcf7_submission"]),
        image_sizes: set(&["wpcf7_thumb"]),
        widgets: set(&["wpcf7_widget"]),
        post_statuses: set(&["wpcf7_hold"]),
        templates: set(&["templates/form.php"]),
        template_pages: set(&["wpcf7"]),
        page_ids: BTreeMap::new(),
        theme_part: true,
        block_templates: set(&["single-wpcf7_form"]),
        block_template_parts: set(&["wpcf7-header"]),
        database: Tables {
            own: set(&["cf7_log"]),
            read: set(&["posts", "other_log"]),
            write: set(&["shared_log"]),
            personal: true,
            alter: true,
            indexes: set(&["posts.cf7_type(post_type)"]),
        },
        cookies: set(&[]),
        constants: set(&["WC_REMOVE_ALL_DATA"]),
        upload_files: set(&[]),
        upload_folders: set(&[]),
        serve_folders: set(&["wpcf7_downloads"]),
        comment_types: set(&[]),
        comment_client: true,
        comment_display: true,
        comment_status: true,
        comment_delete: true,
        upload_sideload: true,
        upload_contents: true,
        upload_write: set(&["css"]),
        upload_handle: set(&[]),
        set_cookies: set(&["wpcf7_*"]),
        script_cookies: set(&["wpcf7_seen"]),
        read_headers: set(&["Nonce"]),
        send_headers: set(&["X-Robots-Tag", "Cart-Token"]),
        dashboard_widgets: set(&["wpcf7_dashboard"]),
        bar_nodes: set(&["wpcf7-bar"]),
        core_settings: set(&["permalink"]),
        hidden_items: set(&["options-general.php/options-writing.php"]),
        meta_boxes: set(&["post"]),
        admin_scripts: true,
        read_options: set(&["blog_public"]),
        own_nonce: set(&[]),
        nonce_action: None,
        guest_nonces: set(&[]),
        salt_hmac: false,
        render_blocks: true,
        plugin_file: None,
    }
}

#[test]
fn sensitive_hooks_by_name_and_by_option() {
    let grants = grants();
    for hook in SENSITIVE {
        assert!(grants.is_sensitive(hook), "{hook}");
    }
    assert!(grants.is_sensitive("wp_kses_force_legacy_parser"));
    assert!(grants.is_sensitive("option_siteurl"));
    assert!(grants.is_sensitive("pre_option_siteurl"));
    assert!(grants.is_sensitive("pre_update_option_siteurl"));
    assert!(grants.is_sensitive("sanitize_option_default_role"));
    assert!(grants.is_sensitive("sanitize_option_blogname"));
    assert!(grants.is_sensitive("update_custom_css_data"));
    assert!(!grants.is_sensitive("option_wpcf7"));
    assert!(!grants.is_sensitive("pre_option_wpcf7"));
    assert!(!grants.is_sensitive("pre_update_option_wpcf7"));
    assert!(!grants.is_sensitive("sanitize_option_wpcf7"));
    assert!(!grants.is_sensitive("update_option_siteurl"));
    assert!(!grants.is_sensitive("the_content"));
}

/// The sensitive hooks of HyScribe 0.2.8, by name and by prefix.
const SENSITIVE_IN_0_2_8: [&str; 37] = [
    "after_password_reset",
    "authenticate",
    "determine_current_user",
    "lostpassword_errors",
    "lostpassword_user_data",
    "map_meta_cap",
    "password_reset",
    "password_reset_expiration",
    "post_password_required",
    "pre_wp_mail",
    "registration_errors",
    "rest_allow_anonymous_comments",
    "rest_authentication_errors",
    "rest_dispatch_request",
    "rest_endpoints",
    "rest_post_dispatch",
    "rest_pre_dispatch",
    "rest_pre_echo_response",
    "rest_pre_serve_request",
    "rest_request_after_callbacks",
    "rest_request_before_callbacks",
    "retrieve_password_key",
    "upload_mimes",
    "user_has_cap",
    "user_request_key_expiration",
    "wp_handle_upload",
    "wp_insert_post_data",
    "wp_kses_allowed_html",
    "wp_kses_force_legacy_parser",
    "wp_mail",
    "wp_mail_charset",
    "wp_mail_content_type",
    "wp_mail_failed",
    "wp_mail_from",
    "wp_mail_from_name",
    "wp_mail_succeeded",
    "wp_set_password",
];
const PREFIXED_IN_0_2_8: [&str; 4] = [
    "pre_option_",
    "option_",
    "pre_update_option_",
    "rest_pre_insert_",
];

/// What moves to the sensitive hooks is what 0.2.8 took as plain, no more
/// and no less.
#[test]
fn hooks_made_sensitive_are_those_0_2_8_took_as_plain() {
    let made = &set(SENSITIVE) - &set(&SENSITIVE_IN_0_2_8);
    assert_eq!(&set(&MADE_SENSITIVE_9) | &set(&MADE_SENSITIVE_10), made);
    assert!(set(&MADE_SENSITIVE_9).is_disjoint(&set(&MADE_SENSITIVE_10)));
    let prefixes = set(&PREFIXED.map(|(prefix, _)| prefix));
    let made = &prefixes - &set(&PREFIXED_IN_0_2_8);
    let since_10 = set(&[crate::calls::ADMIN_ACTION]);
    assert_eq!(&set(&PREFIXES_MADE_SENSITIVE) | &since_10, made);
}

/// What changes what the Customizer stores needs the sensitive grant.
#[test]
fn the_hooks_that_change_what_the_customizer_stores_are_sensitive() {
    let grants = grants();
    assert!(grants.is_sensitive("customize_changeset_save_data"));
    for id in [
        "blogname",
        "page_on_front",
        "custom_css[twentytwentyfive]",
        "nav_menu[3]",
        "nav_menu_item[-1]",
        "nav_menu_locations[primary]",
    ] {
        assert!(
            grants.is_sensitive(&format!("customize_sanitize_{id}")),
            "{id}"
        );
    }
    assert!(!grants.is_sensitive("customize_sanitize_my_color"));
    assert!(!grants.is_sensitive("customize_sanitize_js_blogname"));
    assert!(!grants.is_sensitive("customize_validate_blogname"));
}

/// The hooks that can answer a REST request before its checks or change a
/// save or an upload after them, and those whose answer decides a check,
/// need the sensitive grant: named as a plain filter or action they refuse
/// the package, and a callback is taken only under the sensitive grant.
#[test]
fn hooks_around_the_checks_are_sensitive() {
    let around = [
        "allow_empty_comment",
        "comment_flood_filter",
        "comment_post_redirect",
        "duplicate_comment_id",
        "wp_is_comment_flood",
        "rest_pre_dispatch",
        "rest_request_before_callbacks",
        "rest_dispatch_request",
        "rest_request_after_callbacks",
        "rest_post_dispatch",
        "rest_pre_serve_request",
        "rest_pre_echo_response",
        "rest_authentication_errors",
        "rest_endpoints",
        "rest_allow_anonymous_comments",
        "rest_pre_insert_post",
        "rest_pre_insert_page",
        "rest_pre_insert_attachment",
        "rest_pre_insert_wp_template",
        "rest_pre_insert_ext_item",
        "rest_pre_insert_wpcf7",
        // Who saves a group of settings: the site's, or a plugin's.
        "option_page_capability_general",
        "option_page_capability_wpcf7",
        "registration_errors",
        // Where a new account's password link is sent.
        "user_registration_email",
        // It hands the extension the passwords another one draws.
        "random_password",
        "lostpassword_errors",
        "lostpassword_user_data",
        "password_reset_expiration",
        // It drops a reset's mail while the form says it was sent.
        "send_retrieve_password_email",
        "user_request_key_expiration",
        // It prints on the login screen that confirms a request.
        "user_request_action_confirmed_message",
        "post_password_required",
        "wp_handle_upload",
        "wp_check_filetype_and_ext",
        // It hands the extension what each page sends on a timer.
        "heartbeat_received",
        "login_head",
        "login_footer",
        // It is printed over the login form as markup.
        "login_message",
        // The login and registration screens take an extension's markup.
        "login_enqueue_scripts",
        "register_form",
        // A form's field and its check, which a CAPTCHA extension adds.
        "login_form",
        "login_form_top",
        "login_form_middle",
        "login_form_bottom",
        "lostpassword_form",
        "lostpassword_post",
        "pre_comment_on_post",
        "wp_authenticate_user",
        "wp_login_failed",
        "login_errors",
        "resetpass_form",
        "authenticate",
        // An attachment's row before it is stored, and what a post is once
        // it is out of the trash, publish among it.
        "wp_insert_attachment_data",
        "wp_untrash_post_status",
        // Hs-admin's screens give it core's own scripts' tags.
        "script_loader_tag",
        // Its answer is printed on a login screen as markup.
        "user_request_action_confirmed_message",
        // A page of a person's exported or erased data, as the exporters
        // and erasers answer it.
        "wp_privacy_personal_data_export_page",
        "wp_privacy_personal_data_erasure_page",
    ];
    for hook in around {
        let mut named = grants();
        assert!(named.is_sensitive(hook), "{hook}");
        named.filters.insert(hook.into());
        let refused = format!("{hook} is a sensitive hook: name it under [hooks] sensitive");
        assert_eq!(named.check(), Err(refused.clone()));
        let mut named = grants();
        named.actions.insert(hook.into());
        assert_eq!(named.check(), Err(refused));
        assert!(named.hook(hook, true).is_err(), "{hook}");
        named.actions.remove(hook);
        named.sensitive.insert(hook.into());
        assert_eq!(named.check(), Ok(()));
        assert_eq!(named.hook(hook, false), Ok(()));
    }
    for hook in ["rest_insert_post", "rest_prepare_post", "rest_pre_insert"] {
        assert!(!grants().is_sensitive(hook), "{hook}");
    }
}

#[test]
fn checks_the_manifest_before_loading() {
    assert_eq!(grants().check(), Ok(()));
    let mut named = grants();
    named.filters.insert("user_has_cap".into());
    assert_eq!(
        named.check(),
        Err("user_has_cap is a sensitive hook: name it under [hooks] sensitive".into())
    );
    let mut named = grants();
    named.actions.insert("pre_update_option_home".into());
    assert_eq!(
        named.check(),
        Err("pre_update_option_home is a sensitive hook: name it under [hooks] sensitive".into())
    );
    for list in [0, 1, 2] {
        let mut refused = grants();
        [
            &mut refused.actions,
            &mut refused.filters,
            &mut refused.sensitive,
        ]
        .into_iter()
        .nth(list)
        .map(|hooks| hooks.insert("phpmailer_init".into()));
        assert_eq!(
            refused.check(),
            Err("phpmailer_init is not a hook extensions attach to".into())
        );
    }
    for list in [0, 1, 2] {
        let mut every = grants();
        [&mut every.meta, &mut every.read_meta, &mut every.user_meta]
            .into_iter()
            .nth(list)
            .map(|keys| keys.insert("*".into()));
        assert_eq!(
            every.check(),
            Err("a meta grant names its keys or their prefix".into())
        );
    }
}

/// `users` read by SQL shows public profiles, so it needs `profiles`; the
/// row scopes follow the options, meta and users grants.
#[test]
fn the_row_scopes_follow_the_other_grants() {
    let mut named = grants();
    named.database.read.insert("users".into());
    assert_eq!(named.check(), Ok(()));
    named.profiles = false;
    assert_eq!(
        named.check(),
        Err("[database] reads users: it needs [users] profiles".into())
    );
    let scopes = grants().scopes(Shown::Authors(3));
    assert!(scopes.options_read.contains("wpcf7"));
    assert!(scopes.options_read.contains("blogname"));
    assert_eq!(scopes.options_read.len(), OPEN_OPTIONS.len() + 1);
    assert_eq!(scopes.options_write, set(&["wpcf7"]));
    assert_eq!(
        scopes.meta_read,
        set(&["_form", "_thumbnail_id", "_yoast_wpseo_*"])
    );
    assert_eq!(scopes.meta_write, set(&["_form", "_yoast_wpseo_*"]));
    assert!(scopes.logins);
    assert_eq!(scopes.users, Shown::Authors(3));
}

/// A plugin signs with the schemes its manifest names. WordPress's own
/// refuse the package when named and are denied even by a set that holds one.
#[test]
fn hash_schemes_are_a_plugin_s_own() {
    let grants = grants();
    assert_eq!(grants.hash_scheme("wpcf7_submission"), Ok(()));
    assert_eq!(
        grants.hash_scheme("wpcf7"),
        Err("hash scheme wpcf7 is not in the manifest".into())
    );
    assert_eq!(CORE_SCHEMES, ["auth", "secure_auth", "logged_in", "nonce"]);
    // The keys and salts themselves are no extension's options.
    let mut secrets = vec!["secret_key".to_string()];
    for scheme in CORE_SCHEMES {
        secrets.extend([format!("{scheme}_key"), format!("{scheme}_salt")]);
    }
    // Names the options' collation could match to a secret are refused.
    for option in ["a\u{fa}th_key", "auth\u{1}_key", "auth_key ", "tab\tbed"] {
        let mut named = self::grants();
        named.options.insert(option.into());
        let refused = format!("option {option:?} is not printable ASCII without a trailing space");
        assert_eq!(named.check(), Err(refused));
    }
    // As are recovery mode's keys and the roles, in any case.
    secrets
        .extend(["recovery_keys", "wp_user_roles", "AUTH_KEY", "x_User_Roles"].map(String::from));
    for option in &secrets {
        let mut named = self::grants();
        named.options.insert(option.clone());
        let refused =
            format!("{option} holds a key, a salt or the roles: no extension reads or writes it");
        assert_eq!(named.check(), Err(refused));
    }
    for scheme in CORE_SCHEMES {
        let own = Err(format!("{scheme} is WordPress's own scheme"));
        assert_eq!(grants.hash_scheme(scheme), own);
        let mut named = self::grants();
        named.hash_schemes.insert(scheme.into());
        assert_eq!(named.hash_scheme(scheme), own);
        let refused = format!(
            "{scheme} is WordPress's own scheme: [capabilities] hash_schemes names its own"
        );
        assert_eq!(named.check(), Err(refused));
    }
}

#[test]
fn option_prefixes_reach_only_the_extension_s_own_names() {
    let mut grants = grants();
    grants.options = set(&["wpcf7", "woocommerce_*", "widget_woocommerce_*"]);
    assert_eq!(grants.check(), Ok(()));
    for name in [
        "wpcf7",
        "woocommerce_",
        "woocommerce_flat_rate_12_settings",
        "widget_woocommerce_products",
    ] {
        assert_eq!(grants.option(name), Ok(()), "{name}");
    }
    // Neither a name outside, nor another case, nor a secret under a prefix.
    for name in ["woocommerce", "WooCommerce_x", "wpcf7_x", "blogname"] {
        assert!(grants.option(name).is_err(), "{name}");
    }
    for name in ["woocommerce_wp_user_roles", "woocommerce_user_roles"] {
        assert!(grants.option(name).is_err(), "{name}");
    }
    for name in [
        "woocommerce_abc_paused_extensions",
        "woocommerce_widget_block_user_roles",
    ] {
        assert!(grants.option(name).is_err(), "{name}");
    }
    grants.options = set(&["widget_woocommerce_*", "wpcf7", "woocommerce_*"]);
    assert_eq!(grants.option("widget_woocommerce_products"), Ok(()));
    // Under a prefix granted by hand, what WordPress builds is out of reach
    // too: the widgets, the taxonomies' options, themes and transients.
    grants.options = set(&["widget_*", "category_*", "default_*", "theme_*", "_trans*"]);
    for name in [
        "widget_block",
        "widget_recent-posts",
        "category_children",
        "default_term_category",
        "default_category",
        "theme_mods_twentytwentyfive",
        "_transient_x",
        "core_updater.lock",
    ] {
        assert!(core_option(name), "{name}");
    }
    for name in [
        "widget_block",
        "category_children",
        "theme_mods_x",
        "_transient_x",
    ] {
        assert!(grants.option(name).is_err(), "{name}");
    }
    // Neighbours of those names are not core's.
    for name in [
        "widget_woocommerce_x",
        "category_childrens",
        "xwidget_block",
    ] {
        assert!(!core_option(name), "{name}");
    }
    assert_eq!(grants.option("widget_woocommerce_x"), Ok(()));
    grants.options = set(&["x_*"]);
    grants.options.insert("auth_*".into());
    assert!(grants.option("auth_key").is_err());
    // A name of core's under a prefix granted by hand is refused as well.
    grants.options = set(&["blog*"]);
    assert!(grants.option("blogname").is_err());
    // A prefix of an option's own sensitive hooks.
    grants.options = set(&["woocommerce_*"]);
    assert!(!grants.is_sensitive("option_woocommerce_api_enabled"));
    assert!(!grants.is_sensitive("pre_update_option_woocommerce_x"));
    assert!(grants.is_sensitive("option_woocommerce"));
    assert!(grants.is_sensitive("option_blogname"));
}

/// A preview lays values over the extension's own options only: the exact
/// name of a core option, which an administrator may approve for a write, is
/// not its own.
#[test]
fn an_extension_owns_the_options_its_manifest_names_that_are_not_core() {
    let mut grants = grants();
    grants.options = set(&["wpcf7", "woocommerce_*", "blogname", "auth_key"]);
    for name in ["wpcf7", "woocommerce_", "woocommerce_x"] {
        assert!(grants.owns_option(name), "{name}");
    }
    for name in ["blogname", "auth_key", "woocommerce_user_roles", "other"] {
        assert!(!grants.owns_option(name), "{name}");
    }
    assert_eq!(grants.option("blogname"), Ok(()));
}

#[test]
fn option_prefixes_are_refused_when_short_or_overlapping_core() {
    let refuse = |name: &str| {
        let mut grants = grants();
        grants.options = set(&["wpcf7", name]);
        grants.check().is_err_and(|why| why.starts_with("option"))
    };
    // Short, bare and misplaced stars.
    for prefix in ["*", "a*", "ab*", "abc*", "foo*bar", "foo**", "*foo", "f*o*"] {
        assert!(refuse(prefix), "{prefix}");
    }
    // Prefixes of core's names, of every length that reaches one.
    for prefix in [
        "blogn*",
        "blog_*",
        "siteurl*",
        "active_*",
        "user*",
        "user_r*",
        "BLOGNAME*",
        "secre*",
        "auth*",
        "recovery*",
        "mailserver*",
        "akismet_*",
    ] {
        assert!(refuse(prefix), "{prefix}");
    }
    // Core's and HyScribe's families, reached from either side.
    for prefix in [
        "wp_*",
        "wp_my_*",
        "_transient_*",
        "_transient_woocommerce_*",
        "_site_transient_x*",
        "theme_mods_*",
        "theme_mods_mine*",
        "hyscribe_*",
        "hyscribe_mine_*",
        "_hyscribe*",
        "hyscr*",
        "_tran*",
        "theme*",
    ] {
        assert!(refuse(prefix), "{prefix}");
    }
    // Prefixes of the extension's own: four bytes is enough, and a name
    // that merely starts with a core name or a family is not core's.
    for prefix in [
        "wpcf7*",
        "wooc*",
        "widget_woocommerce_*",
        "homepage_*",
        "wpx_*",
        "my_blogname_*",
    ] {
        let mut grants = grants();
        grants.options = set(&["wpcf7", prefix]);
        assert_eq!(grants.check(), Ok(()), "{prefix}");
    }
    // The names WordPress builds at run time: a core widget's option, a
    // taxonomy's children and default term, and the families that carry an
    // ID, a key or a theme.
    for prefix in [
        "widget_b*",
        "widget_*",
        "widget_c*",
        "widget_calendar*",
        "widget_media_*",
        "widget_nav*",
        "widget_re*",
        "widget_tag*",
        "category_c*",
        "post_tag_*",
        "nav_menu_*",
        "wp_theme_*",
        "default_*",
        "default_term_x*",
        "default_cat*",
        "mods_mine*",
        "new_user_*",
        "plugins_delete_*",
        "revision-upgrade-*",
        "connectors_ai_x*",
        "core_updater*",
        "term_split*",
        "update_comment*",
        "plugin_paused*",
        "foo_paused_extensions*",
        "foo_user_roles*",
        "x_paused_extensions_y*",
    ] {
        assert!(refuse(prefix), "{prefix}");
    }
    // Another widget's option is the extension's own.
    for prefix in ["widget_woocommerce_*", "widget_w3_*", "widget_wc*"] {
        let mut grants = grants();
        grants.options = set(&["wpcf7", prefix]);
        assert_eq!(grants.check(), Ok(()), "{prefix}");
    }
    // A read names an option: a prefix under it grants nothing.
    let mut reads = grants();
    reads.read_options = set(&["woocommerce_*"]);
    let refused = reads.check().unwrap_err();
    assert!(
        refused.starts_with("option woocommerce_* under [options] read"),
        "{refused}"
    );
    // An exact name with a star inside is not a name.
    assert!(refuse("foo*bar"));
}

#[test]
fn overlapping_option_prefixes_clash_between_extensions() {
    let (one, two) = (
        set(&["woocommerce_*", "cf7"]),
        set(&["woocommerce_gateway_*"]),
    );
    assert_eq!(option_clash(&one, &two), Some("woocommerce_*".to_string()));
    assert_eq!(
        option_clash(&two, &one),
        Some("woocommerce_gateway_*".to_string())
    );
    assert_eq!(
        option_clash(&set(&["woocommerce_x"]), &one),
        Some("woocommerce_x".to_string())
    );
    assert_eq!(option_clash(&set(&["cf7"]), &one), None);
    assert_eq!(option_clash(&set(&["cf8", "woo_*"]), &one), None);
    assert_eq!(option_clash(&set(&["woocommerce"]), &one), None);
    assert_eq!(option_clash(&set(&[]), &one), None);
}

#[test]
fn hooks_by_kind_and_sensitivity() {
    let grants = grants();
    assert_eq!(grants.hook("init", true), Ok(()));
    assert_eq!(
        grants.hook("init", false),
        Err("init is not in the manifest".into())
    );
    assert_eq!(grants.hook("the_content", false), Ok(()));
    assert_eq!(
        grants.hook("the_content", true),
        Err("the_content is not in the manifest".into())
    );
    assert_eq!(grants.hook("map_meta_cap", false), Ok(()));
    assert_eq!(grants.hook("map_meta_cap", true), Ok(()));
    assert_eq!(grants.hook("option_siteurl", false), Ok(()));
    assert_eq!(grants.hook("option_wpcf7", false), Ok(()));
    assert_eq!(
        grants.hook("user_has_cap", false),
        Err("user_has_cap is not in the manifest".into())
    );
    assert_eq!(grants.cron("wpcf7_event"), Ok(()));
    assert_eq!(
        grants.cron("wp_version_check"),
        Err("wp_version_check is not in the manifest".into())
    );
}

#[test]
fn names_by_grant() {
    let grants = grants();
    assert_eq!(grants.option("wpcf7"), Ok(()));
    assert_eq!(
        grants.option("siteurl"),
        Err("option siteurl is not in the manifest".into())
    );
    assert_eq!(grants.meta("_form"), Ok(()));
    assert_eq!(grants.meta("_yoast_wpseo_title"), Ok(()));
    assert_eq!(grants.meta("_yoast_wpseo_"), Ok(()));
    assert_eq!(
        grants.meta("_form_x"),
        Err("meta key _form_x is not in the manifest".into())
    );
    assert_eq!(
        grants.meta("_yoast_wpse"),
        Err("meta key _yoast_wpse is not in the manifest".into())
    );
    assert_eq!(grants.post_type("wpcf7_contact_form"), Ok(()));
    assert_eq!(
        grants.post_type("page"),
        Err("post type page is not in the manifest".into())
    );
    assert_eq!(grants.taxonomy("wpcf7_kind"), Ok(()));
    assert_eq!(
        grants.taxonomy("category"),
        Err("taxonomy category is not in the manifest".into())
    );
    assert_eq!(grants.rest("contact-form-7/v1"), Ok(()));
    assert_eq!(
        grants.rest("wp/v2"),
        Err("REST namespace wp/v2 is not in the manifest".into())
    );
    assert_eq!(grants.shortcode("contact-form-7"), Ok(()));
    assert_eq!(
        grants.shortcode("gallery"),
        Err("shortcode gallery is not in the manifest".into())
    );
    assert_eq!(grants.transient("wpcf7_x", false), Ok(()));
    assert_eq!(grants.transient("wpcf7_site", true), Ok(()));
    assert_eq!(
        grants.transient("wpcf7_site_x", true),
        Err("site transient wpcf7_site_x is not in the manifest".into())
    );
    assert_eq!(
        grants.transient("doing_cron", false),
        Err("transient doing_cron is not in the manifest".into())
    );
    assert_eq!(grants.role("wpseo_manager"), Ok(()));
    assert_eq!(
        grants.role("editor"),
        Err("role editor is not in the manifest".into())
    );
    assert_eq!(grants.copy_from("editor"), Ok(()));
    assert_eq!(
        grants.copy_from("administrator"),
        Err("role administrator is not one it copies from in the manifest".into())
    );
    assert_eq!(grants.editable_roles(), Ok(()));
    assert_eq!(
        Grants::default().editable_roles(),
        Err("[roles] editable is not in the manifest".into())
    );
    assert_eq!(grants.core_post("page"), Ok(()));
    assert_eq!(
        grants.core_post("post"),
        Err("post type post is not in the manifest's [capabilities] core_posts".into())
    );
    assert_eq!(grants.post_write("rest"), Ok(()));
    let mut narrow = grants.clone();
    narrow.post_writes = set(&["rest"]);
    assert_eq!(
        narrow.post_write("page"),
        Err("posts are not written in a page request: not in the manifest's [capabilities] post_writes".into())
    );
    assert!(grants.host("WWW.google.com"));
    assert!(!grants.host("google.com"));
}

/// Its own capabilities go on any role and map to core's (SDK 0.8); of
/// WordPress's, `read` and `view_site_health_checks` go on its own roles
/// only, and `[roles] capabilities` names no other.
#[test]
fn own_capabilities_and_the_role_allowlist() {
    let mut grants = grants();
    grants.capabilities = set(&["wpseo_manage_options", "read", "view_site_health_checks"]);
    assert!(grants.own_capability("wpseo_manage_options"));
    assert!(!grants.own_capability("read"));
    assert!(!grants.own_capability("wpseo_other"));
    assert_eq!(
        grants.role_capability("editor", "wpseo_manage_options"),
        Ok(())
    );
    assert_eq!(grants.role_capability("wpseo_manager", "read"), Ok(()));
    assert_eq!(
        grants.role_capability("wpseo_manager", "view_site_health_checks"),
        Ok(())
    );
    let refused = |role: &str, cap: &str| {
        Err(format!(
            "capability {cap} is not its own in [roles] capabilities, or one it may give role {role}"
        ))
    };
    assert_eq!(
        grants.role_capability("editor", "read"),
        refused("editor", "read")
    );
    assert_eq!(
        grants.role_capability("wpseo_manager", "edit_posts"),
        refused("wpseo_manager", "edit_posts")
    );
    assert_eq!(grants.check(), Ok(()));
    grants.capabilities = set(&["read"]);
    assert_eq!(grants.role_capability("wpseo_manager", "read"), Ok(()));
    grants.capabilities = set(&["view_site_health_checks"]);
    assert_eq!(
        grants.role_capability("wpseo_manager", "read"),
        refused("wpseo_manager", "read")
    );
    grants.capabilities = set(&["wpcf7_*"]);
    // The capability of `[users] served` is its own no longer.
    assert_eq!(
        grants.check(),
        Err("[users] served wpseo_manager:wpseo_manage_options is not role:capability, a role of [roles] names and a capability of its own".into())
    );
    grants.served_users = set(&["wpseo_manager:wpcf7_read"]);
    assert!(grants.own_capability("wpcf7_edit_contact_form"));
    assert!(!grants.own_capability("wpcf"));
    assert!(grants.own_capability("wpcf7_read"));
    assert_eq!(grants.check(), Ok(()));
    grants.capabilities = set(&["*"]);
    assert!(!grants.own_capability("manage_options"));
    assert_eq!(
        grants.check(),
        Err("a capability grant names its capabilities or their prefix".into())
    );
    for core in ["manage_options", "level_10", "exist", "customize"] {
        grants.capabilities = set(&[core]);
        assert!(!grants.own_capability(core));
        assert_eq!(
            grants.check(),
            Err(format!(
                "{core} is WordPress's own capability: [roles] capabilities names its own, or read or view_site_health_checks"
            ))
        );
    }
}

/// `[roles] core_capabilities` gives its own roles WordPress's capabilities
/// up to the editor's without `unfiltered_html`, and a few more; never one
/// beyond that list, nor to a role not its own.
#[test]
fn core_capabilities_go_on_its_own_roles_up_to_the_ceiling() {
    let mut grants = grants();
    assert_eq!(grants.check(), Ok(()));
    assert_eq!(
        grants.role_capability("wpseo_manager", "edit_pages"),
        Ok(())
    );
    assert_eq!(grants.role_capability("wpseo_manager", "level_9"), Ok(()));
    let refused = |role: &str, cap: &str| {
        Err(format!(
            "capability {cap} is not its own in [roles] capabilities, or one it may give role {role}"
        ))
    };
    for (role, cap) in [
        ("editor", "edit_pages"),
        ("administrator", "level_9"),
        ("wpseo_manager", "edit_posts"),
        ("wpseo_manager", "read"),
    ] {
        assert_eq!(grants.role_capability(role, cap), refused(role, cap));
    }
    // Named but beyond the ceiling, as a manifest that skipped the check.
    grants.core_capabilities = set(&["manage_options"]);
    assert_eq!(
        grants.role_capability("wpseo_manager", "manage_options"),
        refused("wpseo_manager", "manage_options")
    );
    for cap in [
        "unfiltered_html",
        "manage_options",
        "install_plugins",
        "edit_plugins",
        "activate_plugins",
        "edit_users",
        "promote_users",
        "create_users",
        "unfiltered_upload",
        "level_10",
        "customize",
        "wpseo_manage_options",
    ] {
        grants.core_capabilities = set(&[cap]);
        assert_eq!(
            grants.check(),
            Err(format!(
                "{cap} is not a capability [roles] core_capabilities gives: the editor's but unfiltered_html, level_8, level_9, list_users, edit_theme_options, import and export"
            ))
        );
    }
    grants.core_capabilities = ROLE_CEILING.iter().map(|cap| (*cap).into()).collect();
    assert_eq!(grants.check(), Ok(()));
    grants.roles = set(&[]);
    assert_eq!(
        grants.check(),
        Err("[roles] core_capabilities needs [roles] names".into())
    );
    grants.core_capabilities = set(&[]);
    grants.user_creates = set(&[]);
    let unowned = grants.check().unwrap_err();
    assert!(unowned.starts_with("[users] customers"), "{unowned}");
    grants.customers = set(&[]);
    let unowned = grants.check().unwrap_err();
    assert!(unowned.starts_with("[users] delete_customers"), "{unowned}");
    grants.delete_customers = set(&[]);
    let unserved = grants.check().unwrap_err();
    assert!(unserved.starts_with("[users] served"), "{unserved}");
    grants.served_users = set(&[]);
    assert_eq!(grants.check(), Ok(()));
}

/// `[capabilities] core_posts` names `page` alone.
#[test]
fn core_posts_name_pages_alone() {
    let mut grants = grants();
    for post_type in ["post", "attachment", "wp_template", "nav_menu_item"] {
        grants.core_posts = set(&["page", post_type]);
        assert_eq!(
            grants.check(),
            Err(format!(
                "{post_type} is not a post type [capabilities] core_posts names: page"
            ))
        );
    }
}

/// `[capabilities] post_writes` names the kinds of request a post is
/// written in.
#[test]
fn post_writes_name_requests() {
    let mut grants = grants();
    for name in ["cron", "Rest", "", "plugins"] {
        grants.post_writes = set(&["rest", name]);
        assert_eq!(
            grants.check(),
            Err(format!(
                "{name} is not a request [capabilities] post_writes names: rest, page and admin"
            ))
        );
    }
}

#[test]
fn mail_and_its_attachments() {
    let granted = || Grants {
        upload_folders: set(&["wpcf7_uploads"]),
        ..grants()
    };
    let grants = granted();
    let files = |paths: &[&str]| {
        paths
            .iter()
            .map(|path| (*path).into())
            .collect::<Vec<String>>()
    };
    assert_eq!(grants.mail(&[]), Ok(()));
    assert_eq!(
        grants.mail(&files(&["uploads/wpcf7_uploads/a1/cv.pdf"])),
        Ok(())
    );
    for outside in [
        "uploads/wpcf7_uploads",
        "uploads/wpcf7_uploadsx/cv.pdf",
        "uploads/wpcf7_uploads/../../wp-config.php",
        "uploads/wpcf7_uploads//cv.pdf",
        "uploads/wpcf7_uploads/./cv.pdf",
        "uploads/wpcf7_uploads/a\\cv.pdf",
        "uploads/other/cv.pdf",
        "/uploads/wpcf7_uploads/cv.pdf",
    ] {
        assert_eq!(
            grants.mail(&files(&["uploads/wpcf7_uploads/ok.pdf", outside])),
            Err(format!("{outside} is not in a folder the manifest grants")),
        );
    }
    // A folder mail may attach from, whose files are the extension's own only
    // where it keeps them.
    for not_own in [
        "uploads/wpcf7_uploads/a1/.htaccess",
        "uploads/wpcf7_uploads/.a1/cv.pdf",
        "uploads/wpcf7_uploads/a1/b2/cv.pdf",
        "uploads/wpcf7_uploads/index.html",
        "uploads/wpcf7_uploads/a b.pdf",
        "uploads/2026/cv.pdf",
        "uploads/wpcf7_uploads_old/cv.pdf",
        "other/wpcf7_uploads/cv.pdf",
    ] {
        let mut grants = granted();
        for folder in ["uploads/2026", "uploads/wpcf7_uploads_old", "other"] {
            grants.filesystem.insert(folder.into());
        }
        assert_eq!(
            grants.mail(&files(&["uploads/wpcf7_uploads/ok.pdf", not_own])),
            Err(format!(
                "{not_own} is not a file of a folder the manifest's [uploads] folders names"
            )),
        );
    }
    let quiet = Grants::default();
    assert_eq!(quiet.mail(&[]), Err("mail is not in the manifest".into()));
}

#[test]
fn relative_paths() {
    assert!(relative("public/js/app.js"));
    assert!(relative("a"));
    for path in [
        "", "/a", "a/", "a//b", "./a", "a/../b", "..", "a\\b", "c:a", "a\0",
    ] {
        assert!(!relative(path), "{path:?}");
    }
}

/// The names `listed` gives under `heading`.
fn named<'a>(listed: &'a [(&str, Vec<String>)], heading: &str) -> &'a [String] {
    let found = listed.iter().find(|(label, _)| *label == heading);
    &found.unwrap_or_else(|| panic!("no heading {heading}")).1
}

#[test]
fn lists_what_it_asks_for() {
    let listed = grants().listed();
    let labels: Vec<&str> = listed.iter().map(|(label, _)| *label).collect();
    assert_eq!(
        labels,
        [
            "Options",
            "Options it only reads",
            "Post types",
            "Meta keys",
            "Meta keys it only reads",
            "Taxonomies it registers",
            "Taxonomies it reads",
            "Taxonomies of others whose terms it assigns",
            "REST namespaces",
            "Actions",
            "Filters",
            "Shortcodes",
            "Mail",
            "Mail attachments from",
            "Transients",
            "Site transients",
            "Roles it adds",
            "Capabilities it gives roles",
            "WordPress capabilities its roles hold",
            "Capabilities of its roles that reach past content",
            "Roles it copies",
            "Reads of roles",
            "WordPress posts it creates, or restores from the trash, on activation and upgrade",
            "Posts of other types it creates for the person using it",
            "Posts of other types it changes and deletes for the person using it",
            "Requests it writes its posts in",
            "Sends requests to",
            "Sends visitors to",
            "Loads scripts and styles of other sites on its pages",
            "Loads scripts and styles of other sites in hs-admin",
            "Sends requests to hosts the site names",
            "Sends visitors to hosts the site names",
            "Cron recurrences it adds",
            "Runs its cron events in the background",
            "Reads of the request",
            "Constants it reads",
            "Images",
            "Comment statuses it changes",
            "Comments it deletes",
            "Reads of comments",
            "Comments it shows",
            "Folders whose files it sends",
            "Files it writes from bytes",
            "Files it reads as they are uploaded",
            "Public files it writes",
            "Cookies it sets",
            "Cookies it lets scripts read",
            "Request headers it reads",
            "Which part of a file is asked for",
            "Response headers it sends",
            "Reads of users",
            "Lists of all users",
            "Users it shows its own staff",
            "The address of who is signed in",
            "User meta it reads",
            "User fields it writes",
            "Sign in names it changes",
            "Accounts it creates, by role",
            "Accounts of others it changes, by role",
            "Accounts of others it deletes, by role",
            "Fields of their own account a user changes with it",
            "Signs users in",
            "Starts sessions",
            "Logs users out",
            "Signs with its schemes",
            "Image sizes it adds",
            "Widgets it registers",
            "Post statuses it registers",
            "Page templates it may take over",
            "Pages whose template it may take over",
            "Page templates with the theme's header and footer",
            "Block templates it adds",
            "Block template parts it adds",
            "Blocks it has rendered",
            "Dashboard widgets it adds",
            "Meta boxes it adds to the editors of",
            "Admin bar items it adds",
            "Core settings screens it adds to",
            "WordPress's menu entries it hides",
            "Scripts on admin screens",
            "Database tables it creates",
            "Database tables it reads",
            "Database tables it writes",
            "Personal data in the database",
            "Indexes it adds to WordPress's tables",
            "Changes to its database tables",
        ]
    );
    assert_eq!(
        named(
            &listed,
            "Loads scripts and styles of other sites on its pages"
        ),
        [
            "*.assets.example.org (any one label under assets.example.org)",
            "cdn.example.com"
        ]
    );
    assert_eq!(
        named(
            &listed,
            "Loads scripts and styles of other sites in hs-admin"
        ),
        [
            "*.admin-assets.example.org (any one label under admin-assets.example.org)",
            "admin.example.com"
        ]
    );
    assert_eq!(
        named(&listed, "Scripts on admin screens"),
        [
            "Run its own scripts on admin screens. They run as the person looking at the screen, so they can do anything that person can do on this site."
        ]
    );
    assert_eq!(named(&listed, "Options it only reads"), ["blog_public"]);
    assert_eq!(named(&listed, "Post types"), ["wpcf7_contact_form"]);
    // A key it also writes is listed once, under the keys it writes.
    assert_eq!(named(&listed, "Meta keys it only reads"), ["_thumbnail_id"]);
    assert_eq!(named(&listed, "Mail"), ["wp_mail()"]);
    assert_eq!(named(&listed, "Roles it copies"), ["editor"]);
    assert_eq!(
        named(&listed, "Reads of roles"),
        ["the site's editable role slugs and display names"]
    );
    assert_eq!(
        named(&listed, "Reads of the request"),
        ["the client's address, user agent and referer"]
    );
    assert_eq!(named(&listed, "Constants it reads"), ["WC_REMOVE_ALL_DATA"]);
    assert_eq!(named(&listed, "Images"), [crate::grants::EDITS_IMAGES]);
    assert_eq!(
        named(&listed, "Folders whose files it sends"),
        ["wpcf7_downloads"]
    );
    assert_eq!(
        named(&listed, "Files it writes from bytes"),
        [crate::grants::SIDELOAD]
    );
    assert_eq!(
        named(&listed, "Files it reads as they are uploaded"),
        [crate::grants::UPLOAD_CONTENTS]
    );
    assert_eq!(
        named(&listed, "Taxonomies of others whose terms it assigns"),
        ["product_cat"]
    );
    assert_eq!(
        named(
            &listed,
            "Posts of other types it changes and deletes for the person using it"
        ),
        ["post"]
    );
    assert_eq!(named(&listed, "Cookies it sets"), ["wpcf7_*"]);
    assert_eq!(
        named(&listed, "Cookies it lets scripts read"),
        ["wpcf7_seen"]
    );
    assert_eq!(named(&listed, "Request headers it reads"), ["Nonce"]);
    assert_eq!(
        named(&listed, "Response headers it sends"),
        ["Cart-Token", "X-Robots-Tag"]
    );
    assert_eq!(
        named(&listed, "Reads of users"),
        [
            "display names, nicenames, URLs, biographies, contact methods and published posts",
            "sign in names and registration dates",
            "what any user may do"
        ]
    );
    assert_eq!(
        named(&listed, "Lists of all users"),
        [crate::grants::user_queries_words(true)]
    );
    assert_eq!(
        named(&listed, "Comments it deletes"),
        [crate::grants::COMMENT_DELETE]
    );
    assert_eq!(
        named(&listed, "Users it shows its own staff"),
        [
            "shows whoever holds wpseo_manage_options the users whose only role is wpseo_manager, with their profiles, email addresses and the user meta it reads, without the right to list users"
        ]
    );
    assert_eq!(
        named(&listed, "The address of who is signed in"),
        [crate::grants::OWN_EMAIL]
    );
    assert_eq!(
        named(&listed, "User meta it reads"),
        ["_yoast_wpseo_*", "wpseo_title"]
    );
    assert_eq!(
        named(&listed, "User fields it writes"),
        ["description", "nickname"]
    );
    assert_eq!(
        named(&listed, "Sign in names it changes"),
        [crate::grants::LOGIN_WRITE]
    );
    assert_eq!(
        named(&listed, "Accounts it creates, by role"),
        ["wpseo_manager"]
    );
    for heading in [
        "Accounts of others it changes, by role",
        "Accounts of others it deletes, by role",
    ] {
        assert_eq!(named(&listed, heading), ["wpseo_manager"]);
    }
    assert_eq!(
        named(
            &listed,
            "Fields of their own account a user changes with it"
        ),
        ["user_email"]
    );
    assert_eq!(named(&listed, "Signs users in"), [crate::grants::SIGN_IN]);
    assert_eq!(named(&listed, "Starts sessions"), [crate::grants::SESSIONS]);
    assert_eq!(named(&listed, "Logs users out"), [crate::grants::LOG_OUT]);
    assert_eq!(
        named(&listed, "Signs with its schemes"),
        ["wpcf7_submission"]
    );
    assert_eq!(named(&listed, "Image sizes it adds"), ["wpcf7_thumb"]);
    assert_eq!(named(&listed, "Widgets it registers"), ["wpcf7_widget"]);
    assert_eq!(named(&listed, "Post statuses it registers"), ["wpcf7_hold"]);
    assert_eq!(
        named(&listed, "Page templates it may take over"),
        ["templates/form.php"]
    );
    assert_eq!(
        named(&listed, "Pages whose template it may take over"),
        ["wpcf7"]
    );
    assert_eq!(
        named(&listed, "Page templates with the theme's header and footer"),
        [
            "the theme's header.php, footer.php and sidebar.php, so its page carries the theme's chrome"
        ]
    );
    assert_eq!(
        named(&listed, "Block templates it adds"),
        ["single-wpcf7_form"]
    );
    assert_eq!(
        named(&listed, "Block template parts it adds"),
        ["wpcf7-header"]
    );
    assert_eq!(
        named(&listed, "Dashboard widgets it adds"),
        ["wpcf7_dashboard"]
    );
    assert_eq!(named(&listed, "Admin bar items it adds"), ["wpcf7-bar"]);
    assert_eq!(
        named(&listed, "Core settings screens it adds to"),
        ["permalink"]
    );
    assert_eq!(named(&listed, "Database tables it creates"), ["cf7_log"]);
    assert_eq!(
        named(&listed, "Database tables it reads"),
        [
            "other_log",
            "posts: every post, drafts and private posts included"
        ]
    );
    assert_eq!(named(&listed, "Database tables it writes"), ["shared_log"]);
    assert_eq!(
        named(&listed, "Personal data in the database"),
        ["commenters' email and IP addresses and browsers, posts' passwords"]
    );
    assert_eq!(
        named(&listed, "WordPress capabilities its roles hold"),
        ["edit_pages", "level_9"]
    );
    assert_eq!(
        named(&listed, "Capabilities of its roles that reach past content"),
        ["level_9: ranks the role above an editor for plugins that test user levels"]
    );
    assert_eq!(
        named(
            &listed,
            "WordPress posts it creates, or restores from the trash, on activation and upgrade"
        ),
        ["page"]
    );
    assert_eq!(
        named(&listed, "Requests it writes its posts in"),
        ["admin", "page", "rest"]
    );
    assert_eq!(
        named(&listed, "Indexes it adds to WordPress's tables"),
        ["posts.cf7_type(post_type)"]
    );
    assert_eq!(
        named(&listed, "Sends requests to hosts the site names"),
        [DYNAMIC_HOSTS]
    );
    assert_eq!(
        named(&listed, "Sends visitors to hosts the site names"),
        [DYNAMIC_REDIRECTS]
    );
    assert_eq!(
        named(&listed, "Cron recurrences it adds"),
        ["wpcf7_minute=60"]
    );
    assert_eq!(
        named(&listed, "Runs its cron events in the background"),
        [BACKGROUND_WORDS]
    );
    assert_eq!(Grants::default().listed(), []);
}

/// Terms are read of a taxonomy the manifest reads or registers; users'
/// profiles need `[users] profiles`, and their sign in names `logins` too.
#[test]
fn term_and_user_reads_need_their_grants() {
    let grants = grants();
    assert_eq!(grants.read_taxonomy("category"), Ok(()));
    assert_eq!(grants.read_taxonomy("wpcf7_kind"), Ok(()));
    assert_eq!(
        grants.read_taxonomy("post_tag"),
        Err("taxonomy post_tag is not in the manifest's [taxonomies] read".into())
    );
    assert_eq!(grants.users(false), Ok(()));
    assert_eq!(grants.users(true), Ok(()));
    let profiles = Grants {
        logins: false,
        ..grants.clone()
    };
    assert_eq!(profiles.users(false), Ok(()));
    let no_logins = Err("[users] logins is not in the manifest".into());
    assert_eq!(profiles.users(true), no_logins);
    assert_eq!(profiles.user_queries(), Ok(()));
    let served = Grants {
        user_queries: false,
        ..grants.clone()
    };
    assert_eq!(served.user_queries(), Ok(()));
    let pairs: Vec<_> = served.served().collect();
    assert_eq!(pairs, [("wpseo_manager", "wpseo_manage_options")]);
    let unlisted = Grants {
        user_queries: false,
        served_users: set(&[]),
        ..grants.clone()
    };
    let no_queries = Err("[users] queries is not in the manifest".into());
    assert_eq!(unlisted.user_queries(), no_queries);
    // The sign in names alone grant nothing.
    let logins = Grants {
        profiles: false,
        ..grants
    };
    let no_profiles = Err("[users] profiles is not in the manifest".into());
    assert_eq!(logins.users(false), no_profiles.clone());
    assert_eq!(logins.user_queries(), no_profiles.clone());
    assert_eq!(logins.users(true), no_profiles);
}

/// `[meta] read` reads a key and never writes it; `[meta] keys` does both.
#[test]
fn read_only_meta_is_read_and_not_written() {
    let grants = grants();
    assert_eq!(grants.meta_read("_thumbnail_id"), Ok(()));
    assert_eq!(grants.meta_read("_form"), Ok(()));
    assert_eq!(grants.meta_read("_yoast_wpseo_title"), Ok(()));
    let unnamed = Err("meta key _edit_lock is not in the manifest".into());
    assert_eq!(grants.meta_read("_edit_lock"), unnamed);
    assert_eq!(grants.meta("_edit_lock"), unnamed);
    assert_eq!(
        grants.meta("_thumbnail_id"),
        Err("meta key _thumbnail_id is read only in the manifest".into())
    );
    assert_eq!(grants.meta("_form"), Ok(()));
    let prefixed = Grants {
        read_meta: set(&["_wp_*"]),
        ..Grants::default()
    };
    assert_eq!(prefixed.meta_read("_wp_page_template"), Ok(()));
    assert_eq!(
        prefixed.meta("_wp_page_template"),
        Err("meta key _wp_page_template is read only in the manifest".into())
    );
}

/// A public profile's meta under `profiles`, the extension's own under
/// `[users] meta`, and a session, a password or a role under no grant.
#[test]
fn user_meta_is_read_of_public_profiles_and_own_keys() {
    let grants = grants();
    for key in PROFILE_META {
        assert_eq!(grants.user_meta(key), Ok(()), "{key}");
    }
    assert_eq!(grants.user_meta("wpseo_title"), Ok(()));
    assert_eq!(grants.user_meta("_yoast_wpseo_profile_updated"), Ok(()));
    assert_eq!(
        grants.user_meta("wpseo_metadesc"),
        Err("user meta wpseo_metadesc is not in the manifest's [users] meta".into())
    );
    let no_profiles = Grants {
        profiles: false,
        ..grants.clone()
    };
    let refused = Err("[users] profiles is not in the manifest".into());
    assert_eq!(no_profiles.user_meta("description"), refused);
    assert_eq!(no_profiles.user_meta("wpseo_title"), Ok(()));
    let every = Grants {
        user_meta: set(&[
            "session_tokens",
            "_application_passwords",
            "_new_email",
            "wp_capabilities",
        ]),
        read_meta: set(&["wp_2_user_level"]),
        ..grants
    };
    for key in [
        "session_tokens",
        "_application_passwords",
        "wp_capabilities",
        "wp_2_capabilities",
        "wp_user_level",
        "wp_2_user_level",
        "SESSION_Tokens",
        "_Application_Passwords",
        "_new_email",
        "_NEW_EMAIL",
        "WP_Capabilities",
        "WP_User_Level",
    ] {
        assert!(secret_user_meta(key), "{key}");
        let never = Err(format!("{key} is user meta no extension reads"));
        assert_eq!(every.user_meta(key), never, "{key}");
    }
    for key in [
        "description",
        "wp_user-settings",
        "capabilities_note",
        "level",
    ] {
        assert!(!secret_user_meta(key), "{key}");
    }
    assert_eq!(
        every.check(),
        Err("_application_passwords is user meta no extension reads".into())
    );
}

/// A name is matched as the database stores and compares it: a spelling its
/// collation or `wp_unslash()` reads as another name is under no grant.
#[test]
fn a_name_that_reaches_another_row_is_under_no_grant() {
    let prefixes = Grants {
        meta: set(&["_form*"]),
        user_meta: set(&["w*", "s*", "_*", "\\*", "Description"]),
        options: set(&["acme_*"]),
        ..Grants::default()
    };
    for key in [
        "wp_capabilit\u{ed}es",
        "wp_\u{ff43}apabilities",
        "wp_capabilities ",
        "sess\u{ad}ion_tokens",
        "_application_passw\u{f6}rds",
        "w\\p_x",
        "w\0",
    ] {
        let why = "is not printable ASCII without a backslash or a space at an end";
        assert_eq!(
            prefixes.user_meta(key),
            Err(format!("user meta {key} {why}"))
        );
    }
    for key in ["w\\p_capabiliti\\es", "\\wp_capabilitie\\s"] {
        assert!(prefixes.user_meta(key).is_err(), "{key}");
    }
    assert_eq!(prefixes.user_meta("w a"), Ok(()));
    let profile = Err("[users] profiles is not in the manifest".to_string());
    assert_eq!(prefixes.user_meta("Description"), profile);
    for name in [
        "acme_user_rol\u{e9}s",
        "acme_user_roles ",
        "acme_\u{ad}x",
        "acme_a\\b",
    ] {
        assert!(prefixes.option(name).is_err(), "{name:?}");
    }
    assert_eq!(prefixes.option("acme_a b"), Ok(()));
    let slash = |key: &str| {
        Err(format!(
            "meta key {key:?} has a backslash or a control character"
        ))
    };
    assert_eq!(prefixes.meta("_form\\s"), slash("_form\\s"));
    assert_eq!(prefixes.meta("_form\u{e9}"), Ok(()));
    for list in 0..3 {
        let mut slashed = Grants::default();
        [
            &mut slashed.meta,
            &mut slashed.read_meta,
            &mut slashed.user_meta,
        ]
        .into_iter()
        .nth(list)
        .map(|keys| keys.insert("\\*".into()));
        assert_eq!(slashed.check(), slash("\\*"));
    }
}

/// `[users] write` names profile fields only, never what signs a user in,
/// reaches them or decides their role; each field and a login change is
/// written only as granted.
#[test]
fn users_are_written_as_granted() {
    let grants = Grants {
        user_writes: set(&["nickname", "user_url"]),
        ..Grants::default()
    };
    assert_eq!(grants.check(), Ok(()));
    assert_eq!(grants.user_write("nickname"), Ok(()));
    assert_eq!(
        grants.user_write("first_name"),
        Err("first_name is not under [users] write in the manifest".into())
    );
    assert_eq!(
        grants.login_write(),
        Err("[users] login_write is not in the manifest".into())
    );
    let login = Grants {
        login_write: true,
        ..Grants::default()
    };
    assert_eq!(login.login_write(), Ok(()));
    let every = Grants {
        user_writes: USER_FIELDS.iter().map(|field| field.to_string()).collect(),
        ..Grants::default()
    };
    assert_eq!(every.check(), Ok(()));
    for field in ["user_email", "user_pass", "user_login", "role", "roles"] {
        let named = Grants {
            user_writes: set(&["nickname", field]),
            ..Grants::default()
        };
        let why = format!(
            "{field} is a user field no extension writes: [users] login_write changes the login"
        );
        assert_eq!(named.check(), Err(why), "{field}");
    }
    let other = Grants {
        user_writes: set(&["user_registered"]),
        ..Grants::default()
    };
    let why = "user_registered is not a field [users] write names: display_name, \
               user_nicename, user_url, first_name, last_name, nickname, description";
    assert_eq!(other.check(), Err(why.into()));
}

/// `[users] create` names a role of its own or a subscriber's, never one
/// that is a capability of WordPress's, as a role is a capability of its
/// user; `[users] own` the fields a user changes of their own account.
#[test]
fn accounts_are_made_as_granted() {
    let named = |creates: &[&str]| Grants {
        roles: set(&["customer"]),
        user_creates: set(creates),
        ..Grants::default()
    };
    let grants = named(&["customer", "subscriber"]);
    assert_eq!(grants.check(), Ok(()));
    assert_eq!(grants.creates("customer"), Ok(()));
    assert_eq!(
        grants.creates("editor"),
        Err("role editor is not under [users] create in the manifest".into())
    );
    for role in ["editor", "administrator", "contributor", "shop_manager"] {
        let why = format!(
            "{role} is not a role [users] create gives: it names one of [roles] names, or subscriber"
        );
        assert_eq!(named(&[role]).check(), Err(why), "{role}");
    }
    for role in ["manage_options", "level_7"] {
        let mut named = named(&[role]);
        named.roles.insert(role.into());
        let why = format!(
            "{role} is WordPress's own capability, which its role's users would hold: [roles] names its own"
        );
        assert_eq!(named.check(), Err(why), "{role}");
    }
    let changed = |role: &str| Grants {
        roles: set(&["customer"]),
        customers: set(&[role]),
        ..Grants::default()
    };
    for role in ["customer", "subscriber"] {
        assert_eq!(changed(role).check(), Ok(()));
        assert_eq!(changed(role).customers(), Ok(&set(&[role])));
        assert!(changed(role).deleted_customers().is_err());
    }
    let deleting = Grants {
        delete_customers: set(&["editor"]),
        ..Grants::default()
    };
    assert_eq!(
        deleting.check(),
        Err("[users] delete_customers editor is not a role whose accounts it takes: it names one of [roles] names, or subscriber".into())
    );
    assert_eq!(deleting.deleted_customers(), Ok(&set(&["editor"])));
    assert!(deleting.customers().is_err());
    assert_eq!(
        changed("editor").check(),
        Err("[users] customers editor is not a role whose accounts it takes: it names one of [roles] names, or subscriber".into())
    );
    assert_eq!(
        named(&["customer"]).customers(),
        Err(
            "changing another person's account is not under [users] customers in the manifest"
                .into()
        )
    );
    let own = |field: &str| Grants {
        own_writes: set(&[field]),
        ..Grants::default()
    };
    for field in OWN_FIELDS {
        assert_eq!(own(field).check(), Ok(()));
        assert_eq!(own(field).own_write(field), Ok(()));
    }
    assert_eq!(
        own("user_email").own_write("user_pass"),
        Err("user_pass is not under [users] own in the manifest".into())
    );
    assert_eq!(
        own("role").check(),
        Err(
            "role is not a field [users] own names: first_name, last_name, display_name, \
             user_email, user_pass"
                .into()
        )
    );
    assert_eq!(grants.users_flag(true, "sign_in"), Ok(()));
    assert_eq!(
        grants.users_flag(false, "sign_in"),
        Err("[users] sign_in is not in the manifest".into())
    );
}

/// What an account the extension creates may hold, and what one may do that
/// counts as no more than that.
#[test]
fn a_modest_account_holds_read_and_its_own() {
    let grants = Grants {
        capabilities: set(&["shop_*", "edit_posts", "view_site_health_checks"]),
        user_creates: set(&["customer"]),
        ..Grants::default()
    };
    for cap in ["read", "level_0", "shop_buy"] {
        assert!(grants.modest(cap) && grants.within(cap), "{cap}");
    }
    let more = [
        "level_1",
        "edit_posts",
        "view_site_health_checks",
        "other_cap",
        "manage_options",
    ];
    for cap in more {
        assert!(!grants.modest(cap) && !grants.within(cap), "{cap}");
    }
    for role in ["customer", "subscriber"] {
        assert!(!grants.modest(role) && grants.within(role), "{role}");
    }
    assert!(!grants.within("editor"));
}

/// A constant is read only where the manifest names it.
#[test]
fn constants_are_read_as_granted() {
    let grants = grants();
    assert_eq!(grants.constant("WC_REMOVE_ALL_DATA"), Ok(()));
    assert_eq!(
        grants.constant("WP_DEBUG"),
        Err("constant WP_DEBUG is not in the manifest's [constants] read".into())
    );
    // A secret is refused at the read even where a manifest got past its load.
    let grants = Grants {
        constants: set(&["DATABASE_URL", "AUTH_KEY", "REDIS_PASS"]),
        ..Grants::default()
    };
    for name in ["DATABASE_URL", "AUTH_KEY", "REDIS_PASS"] {
        assert_eq!(
            grants.constant(name),
            Err(format!("{name} is a secret: no extension reads it"))
        );
    }
}

/// What an `upload_dir` filter may answer: the same array with `subdir` in or
/// below a folder it is granted, `path` and `url` following, the base and
/// everything else as given.
#[test]
fn upload_dir_answers_stay_in_granted_folders() {
    let grants = Grants {
        upload_folders: set(&["logs", "a/b"]),
        ..Grants::default()
    };
    let entry = |name: &str, value: Value| (Key::String(name.into()), value);
    let text = |s: &str| Value::String(s.as_bytes().to_vec());
    let array = |subdir: &str, base: &str, error: bool| {
        Value::Array(vec![
            entry("path", text(&format!("/up{subdir}"))),
            entry("url", text(&format!("http://x/up{subdir}"))),
            entry("subdir", text(subdir)),
            entry("basedir", text(base)),
            entry("baseurl", text("http://x/up")),
            entry("error", Value::Bool(error)),
        ])
    };
    let given = array("/2026/12", "/up", false);
    let longest = format!("/logs/{}", "x".repeat(507));
    for subdir in ["/logs", "/logs/2026/12", "/a/b/c.d_e-f", longest.as_str()] {
        assert!(
            grants.upload_dir(&given, &array(subdir, "/up", false)),
            "{subdir}"
        );
    }
    for subdir in [
        "",
        "/",
        "/2026/12",
        "/logsx",
        "/logs/",
        "/logs//x",
        "/logs/../x",
        "/logs/.x",
        "/logs/a b",
        "/a",
        "logs",
        &format!("/logs/{}", "x".repeat(508)),
    ] {
        assert!(
            !grants.upload_dir(&given, &array(subdir, "/up", false)),
            "{subdir}"
        );
    }
    // The base moved, the error set, a field gone or the path not following.
    assert!(!grants.upload_dir(&given, &array("/logs", "/other", false)));
    assert!(!grants.upload_dir(&given, &array("/logs", "/up", true)));
    assert!(!grants.upload_dir(&text("x"), &array("/logs", "/up", false)));
    assert!(!grants.upload_dir(&given, &text("x")));
    let mut mismatch = array("/logs", "/up", false);
    if let Value::Array(items) = &mut mismatch {
        items[0] = entry("path", text("/elsewhere/logs"));
    }
    assert!(!grants.upload_dir(&given, &mismatch));
    if let Value::Array(items) = &mut mismatch {
        items[0] = entry("path", text("/up/logs"));
        items[1] = entry("url", text("http://evil/logs"));
    }
    assert!(!grants.upload_dir(&given, &mismatch));
    assert!(!Grants::default().upload_dir(&given, &array("/logs", "/up", false)));
    // A non UTF-8 subdir.
    let mut bytes = array("/logs", "/up", false);
    if let Value::Array(items) = &mut bytes {
        items[2] = entry("subdir", Value::String(vec![b'/', 0xff]));
        items[0] = entry(
            "path",
            Value::String([b"/up/".as_slice(), &[0xff]].concat()),
        );
        items[1] = entry(
            "url",
            Value::String([b"http://x/up/".as_slice(), &[0xff]].concat()),
        );
    }
    assert!(!grants.upload_dir(&given, &bytes));
}

/// What a `wp_unique_filename` filter may answer: in a folder it is granted,
/// a plain name that keeps the extension.
#[test]
fn unique_filenames_stay_plain_in_granted_folders() {
    let grants = Grants {
        upload_folders: set(&["logs"]),
        ..Grants::default()
    };
    let text = |s: &str| Value::String(s.as_bytes().to_vec());
    let ask = |dir: &str, ext: &str, name: &str| {
        grants.unique_filename(&text(ext), &text(dir), &text(name))
    };
    assert!(ask("/up/logs", ".pdf", "a-1.pdf"));
    assert!(ask("/up/logs/2026/12", ".pdf", "a-1.pdf"));
    assert!(ask("/up/logs", "", "a-1"));
    assert!(!ask("/up/2026/12", ".pdf", "a-1.pdf"));
    assert!(!ask("/up/logsx", ".pdf", "a-1.pdf"));
    for name in [
        "",
        ".htaccess.pdf",
        "a/b.pdf",
        "a\\b.pdf",
        "a\0b.pdf",
        "a\nb.pdf",
        "a-1.png",
    ] {
        assert!(!ask("/up/logs", ".pdf", name), "{name:?}");
    }
    assert!(!ask(
        "/up/logs",
        ".pdf",
        &format!("{}.pdf", "x".repeat(252))
    ));
    assert!(ask("/up/logs", ".pdf", &format!("{}.pdf", "x".repeat(251))));
    assert!(!grants.unique_filename(&Value::Null, &text("/up/logs"), &text("a")));
    let bad = Value::String(vec![0xff]);
    assert!(!grants.unique_filename(&text(""), &bad, &text("a")));
    assert!(!grants.unique_filename(&text(""), &text("/up/logs"), &bad));
}

/// A file it sends is below a folder `serve_folders` names, at any depth,
/// never the folder itself, a hidden step or a path leading out; and a
/// folder is one of its own, never core's.
#[test]
fn files_are_sent_from_the_folders_granted() {
    let grants = Grants {
        serve_folders: set(&["woocommerce_uploads", "other"]),
        ..Grants::default()
    };
    for path in [
        "woocommerce_uploads/a.pdf",
        "woocommerce_uploads/2026/12/b.pdf",
        "other/c",
    ] {
        assert_eq!(grants.serve(path), Ok(()), "{path}");
    }
    for path in [
        "woocommerce_uploads",
        "woocommerce_uploads/",
        "woocommerce_uploads2/a.pdf",
        "woocommerce_upload/a.pdf",
        "woocommerce_uploads/../wp-config.php",
        "woocommerce_uploads//a.pdf",
        "woocommerce_uploads/.htaccess",
        "woocommerce_uploads/.x/a.pdf",
        "woocommerce_uploads\\a.pdf",
        "2026/12/a.png",
        "",
    ] {
        let why = format!("{path} is not in a folder the manifest's serve_folders grants");
        assert_eq!(grants.serve(path), Err(why), "{path}");
    }
    let folder = |name: &str| Grants {
        serve_folders: set(&[name]),
        ..Grants::default()
    };
    assert_eq!(folder("woocommerce_uploads").check(), Ok(()));
    for name in [
        "2026",
        "a/b",
        "",
        "..",
        ".hidden",
        "sites",
        "SITES",
        "wp-personal-data-exports",
        "WP-PERSONAL-DATA-EXPORTS",
    ] {
        let why = format!(
            "[capabilities] serve_folders {name} is not one folder of the uploads folder of its own"
        );
        assert_eq!(folder(name).check(), Err(why), "{name:?}");
    }
    // A name with digits and letters is its own: only a year is core's.
    assert_eq!(folder("2026x").check(), Ok(()));
}

/// A comment is inserted of a type the manifest names, and a manifest names
/// no type core keeps apart or the column cannot hold.
#[test]
fn comments_are_inserted_as_granted() {
    let grants = Grants {
        comment_types: set(&["review", "ext-order_note9"]),
        ..Grants::default()
    };
    assert_eq!(grants.comment_type("review"), Ok(()));
    assert_eq!(grants.check(), Ok(()));
    let why = "comment type comment is not in the manifest's [comments] types".to_string();
    assert_eq!(grants.comment_type("comment"), Err(why));
    for kind in [
        "",
        "note",
        "reaction",
        "Review",
        "a b",
        "twenty_one_characters",
    ] {
        let grants = Grants {
            comment_types: set(&[kind]),
            ..Grants::default()
        };
        let refused = grants.check().unwrap_err();
        assert!(
            refused.starts_with(&format!("[comments] types {kind} is not a comment type")),
            "{kind}: {refused}"
        );
    }
    let listed = grants.listed();
    let kinds = vec!["ext-order_note9".to_string(), "review".into()];
    assert_eq!(listed[0], ("Comment types it inserts", kinds));
}

/// A file it keeps is `folder/name` or `folder/sub/name` of one of its
/// `[uploads] folders`, the name ASCII letters, digits, dots, underscores
/// and hyphens or a name `sanitize_file_name()` leaves: never hidden,
/// holding `..`, the folder's `index.html`, or over 128 bytes.
#[test]
fn files_are_kept_in_the_folders_granted() {
    let grants = Grants {
        upload_folders: set(&["wc-logs", "a/b"]),
        ..Grants::default()
    };
    for path in [
        "wc-logs/a.log",
        "wc-logs/fatal-errors_2026-12-22.log",
        "wc-logs/日志.log",
        "a/b/c",
        "wc-logs/a/b",
        "wc-logs/2027-01_x/report.csv",
        "a/b/c/d",
    ] {
        let (folder, name) = grants.kept(path).unwrap();
        assert_eq!(format!("{folder}/{name}"), path);
    }
    // The longest granted folder that holds the path is its folder.
    let place = ("a/b".to_string(), "c/d".to_string());
    assert_eq!(grants.kept("a/b/c/d"), Ok(place));
    let long = format!("wc-logs/{}", "a".repeat(129));
    let deep = format!("wc-logs/{}/a", "s".repeat(65));
    for path in [
        "wc-logs/a/b/c",
        "wc-logs/.s/a",
        "wc-logs/s.t/a",
        "wc-logs/a b/c",
        "wc-logs//a",
        "wc-logs/s/",
        "wc-logs/s/index.html",
        "wc-logs/INDEX.HTML",
        "wc-logs/.HTACCESS",
        "wc-logs/a\u{202e}gol.txt",
        "wc-logs/a\tb",
        "wc-logs/a.",
        "wc-logs/a ",
        " wc-logs/a",
        "wc-logs/ a",
        "wc-logs/CON.txt",
        "wc-logs/lpt1",
        "wc-logs/é.log",
        "wc-logs/a#b",
        &deep,
    ] {
        assert!(grants.kept(path).is_err(), "{path}");
    }
    let widest = format!("wc-logs/{}/a", "s".repeat(64));
    assert!(grants.kept(&widest).is_ok());
    for path in [
        "wc-logs",
        "wc-logs/",
        "wc-logs/.htaccess",
        "wc-logs/.a",
        "wc-logs/index.html",
        "wc-logs/a..b",
        "wc-logs/../a",
        "wc-logs/a b",
        "other/a",
        "a/a",
        "wc-logs\\a",
        "/wc-logs/a",
        &long,
    ] {
        let why =
            format!("{path} is not a file of a folder the manifest's [uploads] folders names");
        assert_eq!(grants.kept(path), Err(why), "{path}");
    }
    assert!(kept_name(&"a".repeat(128)));
    assert!(!kept_name(&"a".repeat(129)) && !kept_name("") && !kept_name("é"));
    assert!(kept_name("a.b-c_d") && kept_name("index.htm") && !kept_name("index.html"));
    assert!(kept_name("日志") && !kept_name("a\u{200f}b") && !kept_name("a\u{7f}"));
    // Plain ASCII names are kept as they always were, even those
    // `sanitize_file_name()` would mark (`a.min_.css`) or rename (`c` to
    // `unnamed-file.c`); any other name is one it leaves as it is.
    assert!(kept_name("a.min.css") && kept_name("a_b.min.css") && kept_name("a-b.min.css"));
    assert!(kept_name("c") && !kept_name("日.min.css") && kept_name("日.css"));
    assert!(!kept_name("a b") && !kept_name("a\\b") && !kept_name("a/b"));
    assert!(kept_sub("a") && kept_sub(&"Z-_9".repeat(16)) && !kept_sub(&"a".repeat(65)));
    assert!(!kept_sub("") && !kept_sub("a.b") && !kept_sub("日") && !kept_sub("a b"));
    assert_eq!(kept_place("a.log"), Some((None, "a.log")));
    assert_eq!(kept_place("s/a.log"), Some((Some("s"), "a.log")));
    for place in [
        "",
        "/a",
        "s/",
        "s/t/a",
        ".s/a",
        "s/.a",
        "s t/a",
        "s/index.html",
    ] {
        assert_eq!(kept_place(place), None, "{place}");
    }
}

/// A folder listed is one of `[uploads] folders` or a sub folder right
/// below it, never two down, a hidden one or one it was not granted.
#[test]
fn a_folder_of_its_own_is_listed_with_its_sub_folders() {
    let grants = Grants {
        upload_folders: set(&["wc-logs", "a/b"]),
        ..Grants::default()
    };
    let folder = |name: &str, sub: Option<&str>| Ok((name.to_string(), sub.map(String::from)));
    assert_eq!(grants.kept_folder("wc-logs"), folder("wc-logs", None));
    assert_eq!(grants.kept_folder("a/b"), folder("a/b", None));
    let dated = folder("wc-logs", Some("2027"));
    assert_eq!(grants.kept_folder("wc-logs/2027"), dated);
    assert_eq!(grants.kept_folder("a/b/c"), folder("a/b", Some("c")));
    for path in [
        "wc-logs/",
        "wc-logs/a/b",
        "wc-logs/.a",
        "wc-logs/a.b",
        "wc-logs/..",
        "a",
        "a/c",
        "other",
        "other/a",
        "/wc-logs",
    ] {
        let why = format!("{path} is not a folder the manifest's [uploads] grants");
        assert_eq!(grants.kept_folder(path), Err(why), "{path}");
    }
}

/// A file it places is one `[uploads] files` names or one right inside one
/// of its folders, never a hidden name or a path leading out.
#[test]
fn uploads_are_placed_as_granted() {
    let grants = Grants {
        upload_files: set(&["a.png", "x/b.png"]),
        upload_folders: set(&["logs"]),
        ..Grants::default()
    };
    for path in ["a.png", "x/b.png", "logs/c.log"] {
        assert_eq!(grants.upload(path), Ok(()), "{path}");
    }
    for path in [
        "b.png",
        "logs",
        "logs/",
        "logs/d/c.log",
        "logs/.htaccess",
        "logsx/c.log",
        "x/c.png",
    ] {
        let why = format!("{path} is not a file the manifest's [uploads] grants");
        assert_eq!(grants.upload(path), Err(why), "{path}");
    }
    assert_eq!(grants.upload_folder("logs"), Ok(()));
    let why = "x is not a folder the manifest's [uploads] grants".to_string();
    assert_eq!(grants.upload_folder("x"), Err(why));
    // The site's own folders are nobody's to keep files in, list or empty:
    // the exports of personal data, a year's uploads, the sites'.
    let exports = "wp-personal-data-exports";
    let with = |files: &[&str], folders: &[&str]| {
        let grants = Grants {
            upload_files: set(files),
            upload_folders: set(folders),
            ..Grants::default()
        };
        grants.check()
    };
    for folder in [exports, "WP-Personal-Data-Exports", "2026", "sites"] {
        let inside = format!("{folder}/a.png");
        let deeper = format!("{folder}/12");
        for (files, folders, named) in [
            (&[][..], &[folder][..], folder),
            (&[][..], &[deeper.as_str()][..], deeper.as_str()),
            (&[inside.as_str()][..], &[][..], inside.as_str()),
        ] {
            let why = format!("[uploads] {named} is in a folder of the site's own uploads");
            assert_eq!(with(files, folders), Err(why), "{named}");
        }
    }
    let own = with(
        &["2026.png", "a.png", "x/b.png"],
        &["2026x", "a/b", "a/2026"],
    );
    assert_eq!(own, Ok(()));
    let listed = grants.listed();
    let files = vec!["a.png".to_string(), "x/b.png".into()];
    assert_eq!(listed[0], ("Files it places in the uploads folder", files));
    assert_eq!(
        listed[1],
        (
            "Its folders in the uploads folder",
            vec!["logs".to_string()]
        )
    );
}

/// `[uploads] handle` names users, visitors or both; none keeps nothing, and
/// a folder for a file of the request is the media library's own or one of
/// its folders or below, never a hidden or a leading-out path.
#[test]
fn a_requests_files_are_kept_as_granted() {
    let none = Grants::default();
    let why = "files of a request are not kept: not in the manifest's [uploads] handle";
    assert_eq!(none.upload_handlers(), Err(why.to_string()));
    let users = Grants {
        upload_handle: set(&["users"]),
        ..Grants::default()
    };
    let who = Uploaders {
        users: true,
        visitors: false,
    };
    assert_eq!(users.upload_handlers(), Ok(who));
    let both = Grants {
        upload_handle: set(&["users", "visitors"]),
        upload_folders: set(&["logs", "a/b"]),
        ..Grants::default()
    };
    let who = Uploaders {
        users: true,
        visitors: true,
    };
    assert_eq!(both.upload_handlers(), Ok(who));
    for folder in ["", "logs", "logs/2026", "a/b", "a/b/c"] {
        assert_eq!(both.upload_target(folder), Ok(()), "{folder}");
    }
    for folder in [
        "a",
        "logsx",
        "logs/",
        "logs//x",
        "logs/../x",
        "logs/.hidden",
        "other",
        "/logs",
        "logs\\x",
    ] {
        let why = format!("{folder} is not a folder the manifest's [uploads] grants");
        assert_eq!(both.upload_target(folder), Err(why), "{folder}");
    }
    // Below a granted folder, a path is bounded in its depth and length.
    let steps = |count: usize| format!("logs{}", "/a".repeat(count));
    assert_eq!(both.upload_target(&steps(MAX_UPLOAD_STEPS - 1)), Ok(()));
    let deep = steps(MAX_UPLOAD_STEPS);
    let why = format!("{deep} is not a folder the manifest's [uploads] grants");
    assert_eq!(both.upload_target(&deep), Err(why));
    let long = format!("logs/{}", "a".repeat(MAX_UPLOAD_PATH));
    assert!(both.upload_target(&long).is_err());
    let edge = format!("logs/{}", "a".repeat(MAX_UPLOAD_PATH - 5));
    assert_eq!(both.upload_target(&edge), Ok(()));
    // A file of the request with no folder of its own is the library's.
    assert_eq!(none.upload_target(""), Ok(()));
    let named = Grants {
        upload_handle: set(&["everyone"]),
        ..Grants::default()
    };
    let why = "[uploads] handle everyone is not one of users and visitors";
    assert_eq!(named.check(), Err(why.to_string()));
    let listed = both.listed();
    let who = vec!["users".to_string(), "visitors".into()];
    assert!(listed.contains(&("Files it keeps from requests of", who)));
}

/// A sideload needs `[uploads] sideload` and a folder of the manifest's or
/// one below it, never the media library's own.
#[test]
fn a_sideload_needs_the_flag_and_a_folder() {
    let off = Grants {
        upload_folders: set(&["logs"]),
        ..Grants::default()
    };
    let flag = "writing files from bytes is not in the manifest's [uploads] sideload";
    assert_eq!(off.upload_sideload("logs"), Err(flag.to_string()));
    let on = Grants {
        upload_sideload: true,
        ..off
    };
    assert_eq!(on.upload_sideload("logs"), Ok(()));
    assert_eq!(on.upload_sideload("logs/2026"), Ok(()));
    let named = "a sideload names one of the manifest's [uploads] folders";
    assert_eq!(on.upload_sideload(""), Err(named.to_string()));
    let outside = "other is not a folder the manifest's [uploads] grants";
    assert_eq!(on.upload_sideload("other"), Err(outside.to_string()));
    let listed = on.listed();
    let said = (
        "Files it writes from bytes",
        vec![crate::grants::SIDELOAD.to_string()],
    );
    assert!(listed.contains(&said));
}

/// `[uploads] write` names types of a fixed few; a path is a file right
/// inside a granted folder of a granted type.
#[test]
fn public_files_are_of_the_granted_types_in_the_granted_folders() {
    let on = Grants {
        upload_write: set(&["css", "json"]),
        upload_folders: set(&["assets"]),
        ..Grants::default()
    };
    assert_eq!(on.check(), Ok(()));
    let said = Ok(("assets".to_string(), "a.css".to_string()));
    assert_eq!(on.upload_public("assets/a.css"), said);
    assert!(on.upload_public("assets/a.min.css").is_ok());
    assert_eq!(on.upload_folder_names(), vec!["assets".to_string()]);
    let js = "js files are not in the manifest's [uploads] write";
    assert_eq!(on.upload_public("assets/a.js"), Err(js.to_string()));
    for path in [
        "assets/a.html",
        "assets/a.svg",
        "assets/a.xml",
        "assets/a.php",
        "assets/a",
        "assets/.css",
    ] {
        assert!(on.upload_public(path).is_err(), "{path}");
    }
    assert!(on.upload_public("other/a.css").is_err());
    // A file it keeps may lie in a sub folder; one the web reads may not.
    let sub = "assets/sub/a.css is not a file right inside a folder of [uploads] folders";
    assert_eq!(on.upload_public("assets/sub/a.css"), Err(sub.to_string()));
    let bad = Grants {
        upload_write: set(&["css", "html"]),
        ..Grants::default()
    };
    let why = "[uploads] write html is not one of css, js, json, txt, csv, map";
    assert_eq!(bad.check(), Err(why.to_string()));
    let said = (
        "Public files it writes",
        vec!["css".to_string(), "json".to_string()],
    );
    assert!(on.listed().contains(&said));
}

/// The bounds of the public files: 4 MiB a file, 256 files and 32 MiB in all.
#[test]
fn public_files_are_bounded() {
    assert_eq!(crate::MAX_PUBLIC_FILE, 4 * 1024 * 1024);
    assert_eq!(crate::MAX_PUBLIC_FILES, 256);
    assert_eq!(crate::MAX_PUBLIC_BYTES, 32 * 1024 * 1024);
}

/// The cookies it sets are its own, spelled in letters, digits, `_` and
/// `-`, and those scripts read are among them.
#[test]
fn own_cookies_only() {
    let check = |set_cookies: &[&str], script_cookies: &[&str]| {
        let grants = Grants {
            set_cookies: set(set_cookies),
            script_cookies: set(script_cookies),
            ..Grants::default()
        };
        grants.check()
    };
    assert_eq!(
        check(&["wp_shop_*", "cart"], &["cart", "wp_shop_*"]),
        Ok(())
    );
    assert_eq!(check(&["wp_shop_*"], &["wp_shop_hash"]), Ok(()));
    for own in [
        "wordpress_logged_in_x",
        "Hyscribe_x",
        "hyscribe-resetpass-1",
        "wp-resetpass-1",
        "wp-settings-1",
        "wp-saving-post",
        "wp-postpass_868d72495b7d63175cfbaed4ef4dd9ea",
        "comment_author_x",
        "wp_lang",
        "wp*",
        "*",
    ] {
        let why = format!("{own} is WordPress's or HyScribe's own cookie: no extension sets it");
        assert_eq!(check(&[own], &[]), Err(why.clone()));
        assert_eq!(check(&["cart"], &[own]), Err(why));
    }
    let long = "c".repeat(129);
    for name in [
        "a b",
        "a;b",
        "a=b",
        "%77ordpress",
        "a.b",
        "a*b",
        long.as_str(),
    ] {
        let why =
            format!("cookie {name:?} is not letters, digits, _ and -, or their beginning and *");
        assert_eq!(check(&[name], &[]), Err(why));
    }
    for (sets, scripts) in [(&["cart"][..], "other"), (&["ca_x_*"], "ca_*")] {
        let why =
            format!("{scripts} is under [request] script_cookies: name it under set_cookies too");
        assert_eq!(check(sets, &[scripts]), Err(why));
    }
    let grants = Grants {
        set_cookies: set(&["cart", "shop_*", "wordpress_x"]),
        script_cookies: set(&["shop_hash"]),
        ..Grants::default()
    };
    assert_eq!(grants.set_cookie("cart"), Ok(false));
    assert_eq!(grants.set_cookie("shop_1"), Ok(false));
    assert_eq!(grants.set_cookie("shop_hash"), Ok(true));
    for name in ["other", "wordpress_x", "shop_1; path=/", ""] {
        assert!(grants.set_cookie(name).is_err(), "{name}");
    }
}

/// No grant names a credential, a cookie or the client among the request's
/// headers, nor a cookie, a policy or framing among the answer's.
#[test]
fn headers_kept_from_extensions() {
    let read = |name: &str| {
        let read_headers = set(&[name]);
        Grants {
            read_headers,
            ..Grants::default()
        }
    };
    let send = |name: &str| {
        let send_headers = set(&[name]);
        Grants {
            send_headers,
            ..Grants::default()
        }
    };
    for name in ["Nonce", "Cart-Token", "X-WC-Store-API-Nonce", "Accept"] {
        assert_eq!(read(name).check(), Ok(()));
        assert_eq!(read(name).read_header(&name.to_lowercase()), Ok(()));
        assert!(read(name).read_header("other").is_err());
    }
    for name in HIDDEN.into_iter().chain([
        "Authorization",
        "Proxy-Authorization",
        "X-Authorization",
        "Cookie",
        "Cookie2",
        "Forwarded",
        "X-Forwarded-For",
        "X-Real-IP",
        "True-Client-IP",
        "CF-Connecting-IP",
        "Remote-Addr",
    ]) {
        let why = format!("{name} is a request header no extension reads");
        assert_eq!(read(name).check(), Err(why));
        assert!(!read(name).reads(name), "{name}");
    }
    for name in [
        "Nonce",
        "User-ID",
        "Cache-Control",
        "Vary",
        "X-Robots-Tag",
        "Referrer-Policy",
    ] {
        assert_eq!(send(name).check(), Ok(()));
        assert!(send(name).sends(&name.to_lowercase()));
        assert!(!send(name).sends("X-Other"));
    }
    for name in KEPT.into_iter().chain([
        "Set-Cookie",
        "Set-Cookie2",
        "Access-Control-Allow-Origin",
        "Content-Security-Policy-Report-Only",
        "Cross-Origin-Opener-Policy",
        "CDN-Cache-Control",
        "Cloudflare-CDN-Cache-Control",
        "Surrogate-Control",
        "X-Accel-Redirect",
        "X-Sendfile",
        "X-LiteSpeed-Cache-Control",
    ]) {
        let why = format!("{name} is a response header no extension sends");
        assert_eq!(send(name).check(), Err(why));
        assert!(!send(name).sends(name), "{name}");
    }
    let long = "x".repeat(65);
    for name in ["", "X Y", "X_Y", "X:Y", "X\r\nY", "X-*", long.as_str()] {
        let why = format!("header {name:?} is not letters, digits and -");
        assert_eq!(read(name).check(), Err(why.clone()));
        assert_eq!(send(name).check(), Err(why));
    }
}

/// A capability that reaches past content is named on the Plugins screen
/// with what it reaches, and a plain one is not.
#[test]
fn capabilities_that_reach_past_content_are_said_so() {
    let reaching = |caps: &[&str]| {
        let grants = Grants {
            core_capabilities: set(caps),
            ..Grants::default()
        };
        let listed = grants.listed();
        listed
            .into_iter()
            .find(|(label, _)| *label == "Capabilities of its roles that reach past content")
            .map(|(_, what)| what)
    };
    assert_eq!(reaching(&["edit_pages", "read"]), None);
    let all = reaching(&["edit_theme_options", "level_8", "level_9", "list_users"]).unwrap();
    assert_eq!(all.len(), 4);
    assert!(all[0].starts_with(
        "edit_theme_options: changes menus and widgets, and in a block theme opens the Site Editor"
    ));
    assert!(all[1].starts_with("level_8: ranks the role above an editor"));
}

/// A plugin adds the image sizes its manifest names.
#[test]
fn image_sizes_are_named() {
    let grants = grants();
    assert_eq!(grants.image_size("wpcf7_thumb"), Ok(()));
    assert_eq!(
        grants.image_size("thumb"),
        Err("image size thumb is not in the manifest".into())
    );
}

/// A plugin registers the widgets and takes over the page templates its
/// manifest names, and names them as relative PHP files.
#[test]
fn widgets_and_page_templates_are_named() {
    let grants = grants();
    assert_eq!(grants.widget("wpcf7_widget"), Ok(()));
    assert_eq!(
        grants.widget("other"),
        Err("widget other is not in the manifest".into())
    );
    assert_eq!(grants.template("templates/form.php"), Ok(()));
    assert_eq!(
        grants.template("single.php"),
        Err("template single.php is not in the manifest".into())
    );
    assert_eq!(grants.theme_part(), Ok(()));
    let without = Grants::default();
    assert_eq!(grants.render_blocks(), Ok(()));
    assert_eq!(
        without.render_blocks(),
        Err("blocks rendered for a block need [capabilities] render_blocks".into())
    );
    assert_eq!(
        without.theme_part(),
        Err("the theme's header and footer need [templates] theme_part".into())
    );
    for (base, ok) in [
        ("wpcf7", true),
        ("a_b-c1", true),
        ("", false),
        ("Upper", false),
        ("a b", false),
        ("1a", true),
        (&"a".repeat(MAX_WIDGET_BASE), true),
        (&"a".repeat(MAX_WIDGET_BASE + 1), false),
    ] {
        let mut named = Grants::default();
        named.widgets.insert(base.to_string());
        assert_eq!(named.check().is_ok(), ok, "{base}");
    }
    for (file, ok) in [
        ("templates/form.php", true),
        ("form.php", true),
        ("", false),
        ("form.html", false),
        ("/etc/x.php", false),
        ("../x.php", false),
        ("a/../x.php", false),
        ("a//x.php", false),
        ("a\\x.php", false),
    ] {
        let mut named = Grants::default();
        named.templates.insert(file.to_string());
        assert_eq!(named.check().is_ok(), ok, "{file}");
    }
}

/// A plugin registers the block templates its manifest names, by slug.
#[test]
fn block_templates_are_named() {
    let grants = grants();
    assert_eq!(grants.block_template("single-wpcf7_form"), Ok(()));
    assert_eq!(
        grants.block_template("single"),
        Err("block template single is not in the manifest".into())
    );
}

/// A plugin registers the template parts its manifest names, by slug.
#[test]
fn block_template_parts_are_named() {
    let grants = grants();
    assert_eq!(grants.block_template_part("wpcf7-header"), Ok(()));
    assert_eq!(
        grants.block_template_part("header"),
        Err("block template part header is not in the manifest".into())
    );
}

/// A page's option is one the extension owns, and the template of a page is
/// taken only for the page approved for the option, while the option, read
/// as the request stands, holds exactly that page's ID.
#[test]
fn a_page_s_template_is_taken_only_for_the_approved_page() {
    use crate::request::Queried;
    let mut grants = grants();
    grants.page_ids.insert("wpcf7".into(), 12);
    let asked = |page: Option<u64>, held: Option<&str>| Queried {
        page,
        options: held
            .map(|held| ("wpcf7".to_string(), held.as_bytes().to_vec()))
            .into_iter()
            .collect(),
        ..Default::default()
    };
    assert!(grants.takes_page(&asked(Some(12), Some("12"))));
    // The option now holds another page, or the request is of another.
    assert!(!grants.takes_page(&asked(Some(12), Some("13"))));
    assert!(!grants.takes_page(&asked(Some(13), Some("13"))));
    assert!(!grants.takes_page(&asked(Some(12), Some("012"))));
    assert!(!grants.takes_page(&asked(Some(12), Some(" 12"))));
    assert!(!grants.takes_page(&asked(Some(12), Some("12 "))));
    assert!(!grants.takes_page(&asked(Some(12), Some("12.0"))));
    assert!(!grants.takes_page(&asked(Some(12), None)));
    assert!(!grants.takes_page(&asked(None, Some("12"))));
    // An approval that named no page takes none, even of page 0.
    let mut none = grants.clone();
    none.page_ids.insert("wpcf7".into(), 0);
    assert!(!none.takes_page(&asked(Some(0), Some("0"))));
    assert!(!none.takes_page(&asked(Some(12), Some("12"))));
    // An option the extension does not own takes nothing.
    let mut foreign = grants.clone();
    foreign.options.clear();
    assert!(!foreign.takes_page(&asked(Some(12), Some("12"))));
    // Nothing is approved, nothing is bound.
    let mut unbound = grants.clone();
    unbound.page_ids.clear();
    assert!(!unbound.takes_page(&asked(Some(12), Some("12"))));
    assert_eq!(grants.page_options().collect::<Vec<_>>(), ["wpcf7"]);
    assert_eq!(none.page_options().count(), 0);
    assert_eq!(foreign.page_options().count(), 0);
    assert_eq!(unbound.page_options().count(), 0);
    // The manifest names an option of its own.
    let mut stray = Grants::default();
    stray.template_pages.insert("other".into());
    assert!(
        stray
            .check()
            .unwrap_err()
            .contains("[templates] pages other")
    );
    stray.options.insert("other".into());
    assert_eq!(stray.check(), Ok(()));
}

/// Every option core's installer writes and every one the manifest needs no
/// grant to read is an option of WordPress's own, so no prefix reaches one.
#[test]
fn the_lists_hold_every_option_the_installer_and_the_open_ones_name() {
    for name in OPEN_OPTIONS {
        assert!(core_option(name), "{name}");
        let prefix: String = name.chars().take(4).collect();
        assert!(
            option_prefix_refusal(&format!("{prefix}*")).is_some(),
            "{name}"
        );
    }
    let rows = include_str!("../../../hyscribe-write/src/install/rows.tsv");
    let options = rows
        .lines()
        .skip_while(|line| !line.starts_with("@options"))
        .skip(1)
        .take_while(|line| !line.starts_with('@'));
    let mut count = 0;
    for line in options {
        let name = line.split('\t').nth(1).unwrap();
        let name = name.replace("%prefix%", "wp_");
        assert!(core_option(&name), "{name}");
        count += 1;
    }
    assert!(count > 100, "{count}");
}

#[test]
fn registered_post_statuses_are_counted_and_named() {
    let statuses = |count: usize| {
        let mut named = grants();
        named.post_statuses = (0..count).map(|n| format!("ext_s{n}")).collect();
        named.check()
    };
    assert_eq!(statuses(MAX_POST_STATUSES), Ok(()));
    assert_eq!(
        statuses(MAX_POST_STATUSES + 1),
        Err("[post_statuses] registers names at most 16 statuses".into())
    );
    let mut bad = grants();
    bad.post_statuses = ["Ext".to_string()].into();
    assert_eq!(
        bad.check(),
        Err("[post_statuses] registers Ext is not a status name: at most 20 of a-z, 0-9, _ and -, and not one of core's".into())
    );
    for name in ["ext-hold", "ext_hold9", "a"] {
        assert!(post_status_name(name), "{name}");
    }
    for name in [
        "", "Ext", "ext hold", "ext.hold", "ext?hold", "ext+hold", "publish",
    ] {
        assert!(!post_status_name(name), "{name}");
    }
}

/// `[init] reads` is listed before activation and is the one grant that
/// lets `init` read its own data.
#[test]
fn init_reads_are_listed_and_granted() {
    let none = Grants::default();
    assert_eq!(
        none.init_read(),
        Err("[init] reads is not in the manifest".into())
    );
    assert!(none.listed().is_empty());
    let grants = Grants {
        init_reads: true,
        ..Grants::default()
    };
    assert_eq!(grants.init_read(), Ok(()));
    assert_eq!(
        grants.listed(),
        vec![(
            "Reads at load",
            vec!["its own transients and tables, as it loads".to_string()]
        )]
    );
}

/// `[rest] own_nonce` names its own namespaces with a nonce action of its
/// own, never core's; `[capabilities] guest_nonces` prefixes of its own, a
/// visitor's session used for the actions they begin only.
#[test]
fn own_and_guest_nonces_are_its_own() {
    let with = |own: &[&str], action: Option<&str>, guests: &[&str]| Grants {
        rest: set(&["x/v1"]),
        own_nonce: set(own),
        nonce_action: action.map(String::from),
        guest_nonces: set(guests),
        ..Grants::default()
    };
    assert_eq!(
        with(&["x/v1"], Some("x_store"), &["x_guest"]).check(),
        Ok(())
    );
    assert_eq!(with(&[], None, &[]).check(), Ok(()));
    let refused = |grants: Grants| grants.check().unwrap_err();
    assert_eq!(
        refused(with(&["y/v1"], Some("x"), &[])),
        "[rest] own_nonce y/v1 is not under [rest] namespaces"
    );
    assert_eq!(
        refused(with(&["x/v1"], None, &[])),
        "[rest] own_nonce needs [rest] nonce_action"
    );
    assert_eq!(
        refused(with(&[], Some("x"), &[])),
        "[rest] nonce_action needs [rest] own_nonce"
    );
    for core in [
        "wp/v2",
        "WP/v2",
        "wp/x",
        "oembed/1.0",
        "wp-abilities/v1",
        "wp-block-editor/v1",
        "wp-site-health/v1",
    ] {
        let grants = Grants {
            rest: set(&[core]),
            ..with(&[core], Some("x_store"), &[])
        };
        assert_eq!(
            refused(grants),
            format!("[rest] own_nonce {core} is under WordPress's own namespace")
        );
    }
    let near = Grants {
        rest: set(&["wpx/v1"]),
        ..with(&["wpx/v1"], Some("x_store"), &[])
    };
    assert_eq!(near.check(), Ok(()));
    for core in ["wp_rest", "-1"] {
        assert_eq!(
            refused(with(&["x/v1"], Some(core), &[])),
            format!("[rest] nonce_action {core} is WordPress's own nonce")
        );
    }
    for action in ["switch_to_user_1", "switch_to_olduser_x"] {
        assert_eq!(
            refused(with(&["x/v1"], Some(action), &[])),
            format!("[rest] nonce_action {action} is reserved for user switching")
        );
    }
    for prefix in [
        "abc",
        "a b c",
        "wp_guest",
        "WPguest",
        "hyscribe_x",
        "HyScribeX",
    ] {
        assert_eq!(
            refused(with(&[], None, &[prefix])),
            format!(
                "[capabilities] guest_nonces {prefix} is under 4 bytes, not letters, digits, _ and -, or begins as WordPress's or HyScribe's own"
            ),
            "{prefix}"
        );
    }
    assert_eq!(with(&[], None, &["abcd"]).check(), Ok(()));
    let grants = with(&[], None, &["x_guest", "y_cart"]);
    assert!(grants.guest_nonce("x_guest"));
    assert!(grants.guest_nonce("y_cart_1"));
    assert!(!grants.guest_nonce("x_gues"));
    assert!(!grants.guest_nonce("a_x_guest"));
    let grants = Grants {
        salt_hmac: true,
        ..with(&["x/v1"], Some("x_store"), &["x_guest"])
    };
    let listed = grants.listed();
    let names = |names: &[&str]| {
        names
            .iter()
            .map(|name| name.to_string())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        listed[1..],
        [
            (OWN_NONCE, names(&["x/v1"])),
            (GUEST_NONCES, names(&["x_guest"])),
            ("Signs tokens", names(&[SALT_HMAC])),
        ]
    );
}

/// `[admin]` names plain ids, never WordPress's own widget or item, and only
/// the screens core's list allows; each is used only where named.
#[test]
fn admin_grants_are_ids_and_screens() {
    let named = |widget: &str, node: &str, screen: &str| Grants {
        dashboard_widgets: set(&[widget]),
        bar_nodes: set(&[node]),
        core_settings: set(&[screen]),
        ..Grants::default()
    };
    assert_eq!(named("a_b-1", "view-store", "permalink").check(), Ok(()));
    assert_eq!(Grants::default().check(), Ok(()));
    let boxes = |kind: &str| Grants {
        meta_boxes: set(&[kind]),
        ..Grants::default()
    };
    assert_eq!(boxes("post").check(), Ok(()));
    assert_eq!(
        boxes("Post").check(),
        Err("[admin] meta_boxes Post is not a post type".into())
    );
    assert_eq!(
        boxes(&"p".repeat(21)).check(),
        Err(format!(
            "[admin] meta_boxes {} is not a post type",
            "p".repeat(21)
        ))
    );
    for bad in ["", "a b", "a.b", "p/q"] {
        assert_eq!(
            boxes(bad).check(),
            Err(format!("[admin] meta_boxes {bad} is not a post type")),
            "{bad:?}"
        );
    }
    assert_eq!(boxes(&"p".repeat(20)).check(), Ok(()));
    assert_eq!(boxes("a_b-1").check(), Ok(()));
    assert_eq!(boxes("post").meta_box("post"), Ok(()));
    let long = "x".repeat(65);
    for bad in ["", "A", "a b", "a.b", long.as_str()] {
        assert_eq!(
            named(bad, "n", "permalink").check(),
            Err(format!("[admin] dashboard_widgets {bad} is not an id"))
        );
        assert_eq!(
            named("w", bad, "permalink").check(),
            Err(format!("[admin] bar_nodes {bad} is not an id"))
        );
    }
    assert_eq!(named(&"x".repeat(64), "n", "permalink").check(), Ok(()));
    assert_eq!(
        named("dashboard_activity", "n", "permalink").check(),
        Err(
            "dashboard_activity is of WordPress's own: [admin] dashboard_widgets names its own"
                .into()
        )
    );
    assert_eq!(
        named("w", "site-name", "permalink").check(),
        Err("site-name is of WordPress's own: [admin] bar_nodes names its own".into())
    );
    assert_eq!(
        named("w", "n", "general").check(),
        Err("[admin] core_settings general is not a screen extensions add to".into())
    );
    let hides = |item: &str| {
        let hidden_items = set(&[item]);
        Grants {
            hidden_items,
            ..Grants::default()
        }
    };
    let typed = "edit.php?post_type=page/post-new.php?post_type=page";
    for fine in ["tools.php/import.php", typed] {
        assert_eq!(hides(fine).check(), Ok(()));
    }
    let fits = format!("tools.php/{}", "a".repeat(190));
    assert_eq!(hides(&fits).check(), Ok(()));
    let long = fits + "a";
    let bad = [
        "plugins.php/plugin-install.php",
        "tools.php",
        "tools.php/",
        "/import.php",
        "tools.php/a b",
        &long,
    ];
    for bad in bad {
        let why = format!("[admin] hidden_items {bad} is not an entry of a menu extensions hide");
        assert_eq!(hides(bad).check(), Err(why));
    }
    let hidden = hides("tools.php/import.php");
    assert_eq!(hidden.hidden_item("tools.php", "import.php"), Ok(()));
    let why = "menu entry tools.php/export.php is not in the manifest's [admin] hidden_items";
    assert_eq!(
        hidden.hidden_item("tools.php", "export.php"),
        Err(why.into())
    );
    let grants = named("w", "n", "permalink");
    assert_eq!(grants.dashboard_widget("w"), Ok(()));
    assert_eq!(grants.bar_node("n"), Ok(()));
    assert_eq!(grants.core_setting("permalink"), Ok(()));
    assert_eq!(
        grants.dashboard_widget("x"),
        Err("dashboard widget x is not in the manifest's [admin] dashboard_widgets".into())
    );
    assert_eq!(
        grants.bar_node("x"),
        Err("admin bar item x is not in the manifest's [admin] bar_nodes".into())
    );
    assert_eq!(
        grants.core_setting("general"),
        Err("settings screen general is not in the manifest's [admin] core_settings".into())
    );
}

/// A transient entry keeps an options prefix's rules and reaches none of
/// core's or HyScribe's transients, by name or by prefix, whatever the case.
#[test]
fn transient_entries_keep_the_options_bounds() {
    for refused in [
        "abc*",
        "a*bcde",
        "abcd*e*",
        "doing_cron",
        "Doing_Cron",
        "update_core",
        "upda*",
        "update_*",
        "rand*",
        "the_roots",
        "feed*",
        "feed_mod_x",
        "feed_abc*",
        "dash_v2_x",
        "BROWSER_x",
        "php_check_*",
        "health-check-site-status-result",
        "health*",
        "wp_cache",
        "wp_x*",
        "wpor*",
        "oembed_*",
        "rss_*",
        "scrape_key_1",
        "hyscribe_state",
        "_hyscribe*",
        "settings_errors",
        "caf\u{e9}_x",
        "ext x ",
        "ext\\x",
    ] {
        let why = transient_refusal(refused);
        let reached = refused != "the_roots";
        assert_eq!(why.is_some(), reached, "{refused}");
    }
    for kept in [
        "ext_cache",
        "ext_tmp_*",
        "wpcf7_*",
        "shop*",
        "feeds_x",
        "dashboard_x",
    ] {
        assert_eq!(transient_refusal(kept), None, "{kept}");
    }
    let why = transient_refusal("abc*").unwrap_or_default();
    let start = "transient abc* is not printable ASCII";
    assert!(why.starts_with(start), "{why}");
    // Of either kind, the first entry that breaks them.
    let mut grants = Grants {
        transients: set(&["ext_*"]),
        ..Grants::default()
    };
    assert_eq!(grants.transient_bounds(), Ok(()));
    grants.site_transients = set(&["wp_a*", "zz_update_plugins"]);
    let refusal = transient_refusal("wp_a*").unwrap_or_default();
    assert_eq!(grants.transient_bounds(), Err(refusal));
}

/// A call to one of core's transients is refused whatever an older
/// manifest names, as is a name the collation could read as another.
#[test]
fn a_transient_call_never_reaches_core_s_whatever_the_grant() {
    let grants = Grants {
        transients: set(&["doing_cron", "upd*", "UPD*", "ext_*", "caf\u{e9}"]),
        site_transients: set(&["update_*", "wp_*"]),
        ..Grants::default()
    };
    let own = |what: &str, name: &str| -> Result<(), String> {
        let why = "is WordPress's or HyScribe's own, or not printable ASCII";
        Err(format!("{what} {name} {why}"))
    };
    for name in ["doing_cron", "update_core", "UPDATE_core", "caf\u{e9}"] {
        assert_eq!(grants.transient(name, false), own("transient", name));
    }
    for name in ["update_themes", "wp_x"] {
        assert_eq!(grants.transient(name, true), own("site transient", name));
    }
    for (name, site) in [("update_x", false), ("ext_x", false), ("update_x", true)] {
        assert_eq!(grants.transient(name, site), Ok(()), "{name}");
    }
    assert_eq!(
        grants.transient("ext_x", true),
        Err("site transient ext_x is not in the manifest".into())
    );
}

/// The personal data requests, their posts and what an export keeps in
/// their meta, are in no grant, by name or by a prefix that reaches them.
#[test]
fn no_grant_reaches_the_personal_data_requests() {
    let checked = |grants: Grants| grants.check();
    let types = |name: &str| Grants {
        post_types: set(&[name]),
        ..Grants::default()
    };
    assert!(checked(types("user_requests")).is_ok());
    let refused = checked(types("user_request")).unwrap_err();
    assert!(refused.starts_with("user_request holds personal data"));
    assert_eq!(checked(types("User_Request")), Err(refused));
    for (key, open) in [
        ("_export_file_name", false),
        ("_export_data_raw", false),
        ("_wp_user_request_completed_timestamp", false),
        ("_exp*", false),
        ("_EXPORT_File_Name", false),
        ("_Exp*", false),
        ("_export_file_name*", false),
        ("_wp_user_notified", false),
        ("_export_file", true),
        ("_export_files*", true),
        ("_exporter*", true),
        ("_wp_attached_file", true),
    ] {
        for (meta, read_meta) in [(set(&[key]), set(&[])), (set(&[]), set(&[key]))] {
            let ours = checked(Grants {
                meta,
                read_meta,
                ..Grants::default()
            });
            assert_eq!(ours.is_ok(), open, "{key}: {ours:?}");
        }
    }
}

/// What a user other than the current one may do needs `[users]
/// capabilities`, which no other grant of users gives.
#[test]
fn other_users_capabilities_need_their_grant() {
    let with = Grants {
        capabilities_of_users: true,
        ..Grants::default()
    };
    assert_eq!(with.user_capabilities(), Ok(()));
    let others = Grants {
        profiles: true,
        logins: true,
        ..Grants::default()
    };
    let missing = Err("[users] capabilities is not in the manifest".to_string());
    assert_eq!(others.user_capabilities(), missing);
    assert_eq!(Grants::default().user_capabilities(), missing);
    // The listing names it among the reads of users.
    let listed = with.listed();
    let users = listed
        .iter()
        .find(|(heading, _)| *heading == "Reads of users");
    let words = vec!["what any user may do".to_string()];
    assert_eq!(users.map(|(_, items)| items.clone()), Some(words));
}

/// `[rest] api_keys` needs the keys table among its own, and the host
/// checks keys only while both are granted.
#[test]
fn api_keys_need_their_table() {
    let mut grants = Grants {
        api_keys: true,
        ..Grants::default()
    };
    assert_eq!(
        grants.check(),
        Err("[rest] api_keys needs [database] own to name woocommerce_api_keys".into())
    );
    assert!(!grants.checks_api_keys());
    grants.database.own = set(&["woocommerce_api_keys"]);
    assert_eq!(grants.check(), Ok(()));
    assert!(grants.checks_api_keys());
    let listed = grants.listed();
    let keys = listed
        .iter()
        .find(|(label, _)| *label == "Signs in API clients");
    assert_eq!(keys.unwrap().1, [API_KEYS_WORDS]);
    grants.api_keys = false;
    assert!(!grants.checks_api_keys());
}

#[test]
fn recurrences_and_host_names() {
    let some = |name: &str, seconds| Some((name.to_owned(), seconds));
    assert_eq!(recurrence("every_minute=60"), some("every_minute", 60));
    assert_eq!(recurrence("w1=604800"), some("w1", 604_800));
    for bad in [
        "",
        "a",
        "a=",
        "=60",
        "a=59",
        "a=604801",
        "a=+60",
        "a=060",
        "a=6 0",
        "A=60",
        "a-b=60",
        "a=99999999999999999999",
    ] {
        assert_eq!(recurrence(bad), None, "{bad}");
    }
    assert_eq!(recurrence(&format!("{}=60", "a".repeat(65))), None);
    assert!(host_name("hooks.example") && host_name("a-b.c1.example") && host_name("localhost"));
    assert!(host_name("93.184.216.34"));
    for bad in [
        "",
        "Hooks.example",
        "a..b",
        ".a",
        "a.",
        "-a.example",
        "a-.example",
        "a b",
        "a_b.example",
        "a:80",
        "[::1]",
        "a/b",
        "ex\u{e4}mple.test",
    ] {
        assert!(!host_name(bad), "{bad}");
    }
    assert!(!host_name(&format!("{}.example", "a".repeat(64))));
    assert!(!host_name(&["a"; 130].join(".")));
    assert!(host_name(&format!("{}.example", "a".repeat(63))));
}

#[test]
fn the_recurrences_and_cron_hooks_of_a_grant() {
    let grants = grants();
    assert_eq!(grants.recurrences(), [("wpcf7_minute".to_owned(), 60)]);
    let hooks: Vec<&String> = grants.cron_hooks().collect();
    assert!(hooks.iter().any(|hook| *hook == "wpcf7_event"));
    assert!(hooks.iter().any(|hook| *hook == "map_meta_cap"));
    assert!(!hooks.iter().any(|hook| *hook == "the_content"));
}

/// A manifest adds at most `MAX_SCHEDULES` recurrences: that many pass, one
/// more is refused.
#[test]
fn the_recurrences_a_manifest_adds_are_bounded() {
    let with = |count: usize| Grants {
        schedules: (0..count).map(|at| format!("every_{at}=60")).collect(),
        ..Grants::default()
    };
    assert_eq!(with(MAX_SCHEDULES).check_cron(), Ok(()));
    assert_eq!(
        with(MAX_SCHEDULES + 1).check_cron(),
        Err(format!(
            "[hooks] schedules names more than {MAX_SCHEDULES} recurrences"
        ))
    );
}

/// `[capabilities] other_posts` names each type, never a wildcard, a type
/// that holds files or settings, an own type or more than 16.
#[test]
fn other_posts_are_named_one_by_one() {
    let mut grants = grants();
    for name in ["*", "", "Post", "a b", "aaaaaaaaaaaaaaaaaaaaaa"] {
        grants.other_posts = set(&[name]);
        let why = grants.check().unwrap_err();
        assert!(why.contains("is not a post type's name"), "{name}: {why}");
    }
    for name in ["attachment", "wp_template", "user_request", "nav_menu_item"] {
        grants.other_posts = set(&[name]);
        let why = grants.check().unwrap_err();
        assert!(
            why.contains("no extension inserts for a person"),
            "{name}: {why}"
        );
    }
    grants.post_types = set(&["ext_item"]);
    grants.other_posts = set(&["ext_item"]);
    assert!(
        grants
            .check()
            .unwrap_err()
            .contains("a post type of its own")
    );
    grants.change_posts.clear();
    grants.other_posts = (0..16).map(|n| format!("type{n}")).collect();
    assert_eq!(grants.check(), Ok(()));
    grants.other_posts = (0..17).map(|n| format!("type{n}")).collect();
    assert!(grants.check().unwrap_err().contains("at most 16"));
    grants.other_posts = set(&["post", "page", "product"]);
    assert_eq!(grants.check(), Ok(()));
    assert_eq!(grants.other_post("product"), Ok(()));
    assert!(grants.other_post("event").is_err());
    grants.change_posts = set(&["post", "event"]);
    assert_eq!(
        grants.check().unwrap_err(),
        "[capabilities] change_posts event is not named in [capabilities] other_posts"
    );
    grants.change_posts = set(&["post"]);
    assert_eq!(grants.check(), Ok(()));
    assert_eq!(grants.change_post("post"), Ok(()));
    assert!(
        grants
            .change_post("page")
            .unwrap_err()
            .contains("change_posts")
    );
    // The site withheld the type itself.
    grants.other_posts = set(&["page"]);
    assert!(
        grants
            .change_post("post")
            .unwrap_err()
            .contains("other_posts")
    );
    assert!(grants.reads_others());
    assert!(!crate::Grants::default().reads_others());
}

/// A wildcard of `[taxonomies] write` covers the names under it alone, and
/// its prefix is a short name of its own that reaches none of WordPress's.
#[test]
fn a_wildcard_covers_the_taxonomies_of_its_prefix() {
    let with = |entries: &[&str]| Grants {
        taxonomies: set(entries),
        ..Grants::default()
    };
    let shop = with(&["pa_*", "product_cat"]);
    assert_eq!(shop.check(), Ok(()));
    for name in ["pa_color", "pa_1", "product_cat"] {
        assert_eq!(shop.taxonomy(name), Ok(()), "{name}");
        assert_eq!(shop.read_taxonomy(name), Ok(()), "{name}");
    }
    for name in ["pa_", "pa", "paint", "xpa_color", "PA_color", "category"] {
        assert!(shop.taxonomy(name).is_err(), "{name}");
        assert!(shop.read_taxonomy(name).is_err(), "{name}");
    }
    assert_eq!(with(&["a1_*", "abcdefghijklmno_*"]).check(), Ok(()));
    for entry in [
        "*",
        "_*",
        "a_*",
        "pa*",
        "pa_*x",
        "*pa_*",
        "Pa_*",
        "1a_*",
        "p-a_*",
        "pé_*",
        "abcdefghijklmnop_*",
    ] {
        let why = with(&[entry]).check().unwrap_err();
        assert!(why.contains("is not a name of 2 to 15"), "{why}");
    }
    for entry in ["wp_*", "post_*", "nav_*", "link_*", "wp_template_*"] {
        let why = with(&[entry]).check().unwrap_err();
        assert!(why.ends_with("reaches a taxonomy of WordPress's"), "{why}");
    }
    assert_eq!(with(&["aa_*", "ab_*", "ac_*", "ad_*"]).check(), Ok(()));
    let five = with(&["aa_*", "ab_*", "ac_*", "ad_*", "ae_*"]);
    assert!(five.check().unwrap_err().contains("at most 4 wildcards"));
    let assigning = Grants {
        read_taxonomies: set(&["pa_color"]),
        assign_taxonomies: set(&["pa_color"]),
        ..with(&["pa_*"])
    };
    assert!(assigning.check().unwrap_err().contains("of its own"));
}

/// `[taxonomies] assign` names taxonomies of other extensions that it reads,
/// never WordPress's own or its own, at most 32.
#[test]
fn the_taxonomies_it_assigns_are_others_it_reads() {
    let mut grants = grants();
    let mut why = |name: &str, own: bool| {
        grants.assign_taxonomies = set(&[name]);
        grants.taxonomies = if own { set(&[name]) } else { set(&[]) };
        grants.check().unwrap_err()
    };
    for name in ["category", "post_tag", "nav_menu", "wp_theme"] {
        assert!(why(name, false).ends_with("is WordPress's own"), "{name}");
    }
    assert!(why("product_cat", true).contains("[taxonomies] write"));
    assert!(why("product_tag", false).ends_with("is not named in [taxonomies] read"));
    let named = |most: usize| {
        (0..most)
            .map(|n| format!("tax{n}"))
            .collect::<BTreeSet<_>>()
    };
    grants.taxonomies = set(&[]);
    grants.read_taxonomies = named(33);
    grants.assign_taxonomies = named(33);
    assert!(grants.check().unwrap_err().contains("at most 32"));
    grants.assign_taxonomies = named(32);
    assert_eq!(grants.check(), Ok(()));
    assert_eq!(grants.assign_taxonomy("tax31"), Ok(()));
    assert!(
        grants
            .assign_taxonomy("tax32")
            .unwrap_err()
            .contains("assign")
    );
    grants.read_taxonomies = set(&[]);
    assert!(
        grants
            .assign_taxonomy("tax31")
            .unwrap_err()
            .contains("read")
    );
}

/// A pattern covers exactly one label under its domain, whatever the case,
/// and nothing else.
#[test]
fn a_host_pattern_matches_one_label() {
    let grants = Grants {
        hosts: set(&["*.api.example.com", "www.example.org"]),
        ..Grants::default()
    };
    for yes in [
        "us1.api.example.com",
        "US2.API.example.com",
        "www.example.org",
    ] {
        assert!(grants.host(yes), "{yes}");
    }
    for no in [
        "api.example.com",
        "a.b.api.example.com",
        ".api.example.com",
        "xapi.example.com",
        "us1.api.example.com.evil.test",
        "example.com",
        "evil-api.example.com",
    ] {
        assert!(!grants.host(no), "{no}");
    }
    assert_eq!(host_pattern("*.api.example.com"), Some("api.example.com"));
    assert_eq!(host_pattern("*.cdninstagram.com"), Some("cdninstagram.com"));
    for no in [
        "www.example.com",
        "*.com",
        "*.co.uk",
        "*.com.au",
        "*.sub.github.io",
        "*.x.herokuapp.com",
        "*.github.io",
        "*.b-cdn.net",
        "*.azurestaticapps.net",
        "*.project.supabase.co",
        "*.uk.com",
        "*.eu.org",
        "*.",
        "*.-a.example.com",
    ] {
        assert_eq!(host_pattern(no), None, "{no}");
    }
    assert_eq!(host_pattern("*.foo.co.uk"), Some("foo.co.uk"));
    assert_eq!(host_pattern("*.co.example"), Some("co.example"));
    assert_eq!(host_pattern("*.xgithub.io"), Some("xgithub.io"));
    assert_eq!(host_pattern("*.a.edu"), Some("a.edu"));
    for suffix in [
        "*.ne.jp",
        "*.go.kr",
        "*.me.uk",
        "*.ltd.uk",
        "*.plc.uk",
        "*.sch.uk",
        "*.mil.br",
        "*.gob.mx",
        "*.gouv.fr",
        "*.gen.in",
        "*.firm.in",
        "*.ind.in",
        "*.nic.in",
    ] {
        assert_eq!(host_pattern(suffix), None, "{suffix}");
    }
    for shared in [
        "azureedge.net",
        "windows.net",
        "googleusercontent.com",
        "run.app",
        "digitaloceanspaces.com",
        "r2.dev",
        "trycloudflare.com",
        "ngrok-free.app",
        "surge.sh",
        "tumblr.com",
    ] {
        assert_eq!(host_pattern(&format!("*.{shared}")), None, "{shared}");
        assert_eq!(host_pattern(&format!("*.x.{shared}")), None, "x.{shared}");
    }
    let listed = grants.listed();
    let (_, hosts) = listed
        .iter()
        .find(|(heading, _)| *heading == "Sends requests to")
        .unwrap();
    assert!(hosts.contains(&"*.api.example.com (any one label under api.example.com)".to_string()));
    assert!(hosts.contains(&"www.example.org".to_string()));
}

/// A redirect goes to `https://` and an approved host only, read as a
/// browser reads the address: nothing in front of the host, nothing that a
/// browser would turn into another one.
#[test]
fn a_redirect_goes_to_an_approved_https_host_only() {
    let grants = Grants {
        redirect_hosts: set(&["pay.example.com", "*.auth.example.org"]),
        ..Grants::default()
    };
    for yes in [
        "https://pay.example.com",
        "https://pay.example.com/",
        "https://PAY.example.com/a?b=c#d",
        "https://pay.example.com?x=1",
        "https://pay.example.com#frag",
        "https://eu.auth.example.org/oauth?client=1&state=%2F",
    ] {
        assert!(grants.redirects_to(yes), "{yes}");
    }
    for no in [
        "",
        "/local",
        "//pay.example.com/",
        "http://pay.example.com/",
        "HTTPS://pay.example.com/",
        "https:pay.example.com",
        "https://other.example.com/",
        "https://pay.example.com.evil.test/",
        "https://evil.test/pay.example.com",
        "https://evil.test#@pay.example.com",
        "https://evil.test?pay.example.com",
        "https://user@pay.example.com/",
        "https://pay.example.com@evil.test/",
        "https://evil.test\\@pay.example.com/",
        "https://pay.example.com\\.evil.test/",
        "https://pay.example.com:8443/",
        "https://pay.example.com./",
        "https://pay.example.com /",
        "https://pay.example.com\t/",
        "https://pay.example.com\n/",
        "https://pay.example.com/\0",
        "https://pay.example.com/\u{e9}",
        "https://pay%2eexample.com/",
        "https://pay.example.com%2f.evil.test/",
        "https://auth.example.org/",
        "https://a.b.auth.example.org/",
        "https://*.auth.example.org/",
        "https://[::1]/",
        "https://127.0.0.1/",
        "https:///pay.example.com/",
    ] {
        assert!(!grants.redirects_to(no), "{no:?}");
    }
    assert!(!Grants::default().redirects_to("https://pay.example.com/"));
}

/// A script or style of another site is loaded over `https://` from an
/// approved host only, for the kind of page its host is approved for, read
/// as a redirect location is, and nothing that could leave the attribute it
/// is printed in.
#[test]
fn a_remote_source_is_https_from_an_approved_host_of_the_kind_of_page() {
    let grants = Grants {
        remote_hosts: set(&["cdn.example.com", "*.widgets.example.org"]),
        remote_admin_hosts: set(&["admin.example.com"]),
        ..Grants::default()
    };
    for yes in [
        "https://cdn.example.com/app.js",
        "https://CDN.example.com/app.js?v=1&b=2",
        "https://eu.widgets.example.org/a/b.css",
        "https://cdn.example.com",
    ] {
        assert!(grants.loads_from(yes, false), "{yes}");
        assert!(!grants.loads_from(yes, true), "{yes}");
    }
    assert!(grants.loads_from("https://admin.example.com/a.js", true));
    assert!(!grants.loads_from("https://admin.example.com/a.js", false));
    for no in [
        "",
        "/app.js",
        "//cdn.example.com/app.js",
        "http://cdn.example.com/app.js",
        "HTTPS://cdn.example.com/app.js",
        "https://other.example.com/app.js",
        "https://cdn.example.com.evil.test/app.js",
        "https://evil.test?cdn.example.com",
        "https://user@cdn.example.com/app.js",
        "https://cdn.example.com@evil.test/app.js",
        "https://cdn.example.com\\.evil.test/app.js",
        "https://cdn.example.com:8443/app.js",
        "https://cdn.example.com /app.js",
        "https://cdn.example.com/a\"b.js",
        "https://cdn.example.com/a'b.js",
        "https://cdn.example.com/a<b.js",
        "https://cdn.example.com/a>b.js",
        "https://cdn.example.com/a`b.js",
        "https://cdn.example.com/app.js#frag",
        "https://cdn.example.com/\u{e9}.js",
        "https://cdn.example.com/\0.js",
        "https://127.0.0.1/app.js",
        "https://[::1]/app.js",
        "https://widgets.example.org/app.js",
        "https://a.b.widgets.example.org/app.js",
    ] {
        assert!(!grants.loads_from(no, false), "{no:?}");
        assert!(!grants.loads_from(no, true), "{no:?}");
    }
    assert!(!Grants::default().loads_from("https://cdn.example.com/a.js", false));
}

/// `[assets] remote_hosts` and `remote_admin_hosts` name hosts as
/// `redirect_hosts` does.
#[test]
fn remote_hosts_are_names_or_patterns() {
    for key in ["remote_hosts", "remote_admin_hosts"] {
        let with = |entry: &str| {
            let hosts = set(&[entry]);
            match key {
                "remote_hosts" => Grants {
                    remote_hosts: hosts,
                    ..Grants::default()
                },
                _ => Grants {
                    remote_admin_hosts: hosts,
                    ..Grants::default()
                },
            }
        };
        for yes in ["cdn.example.com", "*.widgets.example.org"] {
            assert_eq!(with(yes).check(), Ok(()), "{yes}");
        }
        for no in [
            "localhost",
            "127.0.0.1",
            "*.com",
            "Cdn.example.com",
            "a.test:80",
            "",
        ] {
            let why = with(no).check().expect_err(no);
            assert!(why.contains("[assets] remote_hosts"), "{no}: {why}");
        }
    }
}

/// `[http] redirect_hosts` names hosts of two labels or more, no address,
/// or a pattern of a domain.
#[test]
fn redirect_hosts_are_names_or_patterns() {
    let with = |entry: &str| Grants {
        redirect_hosts: set(&[entry]),
        ..Grants::default()
    };
    for yes in [
        "pay.example.com",
        "a.b",
        "*.auth.example.org",
        "xn--e1afmkfd.test",
    ] {
        assert_eq!(with(yes).check(), Ok(()), "{yes}");
    }
    // A last label a browser reads as a number, or `0x` and hex digits.
    for no in ["a.123", "a.0x7f", "a.0x", "1.2.3.0x4", "a.0X1"] {
        assert!(with(no).check().is_err(), "{no}");
    }
    for yes in ["a.0xzz", "a.1a", "a.x1", "123.example"] {
        assert_eq!(with(yes).check(), Ok(()), "{yes}");
    }
    for no in [
        "localhost",
        "127.0.0.1",
        "1.2",
        "*.com",
        "*.co.uk",
        "*",
        "Pay.example.com",
        "a..b",
        "a b.test",
        "https://a.test",
        "a.test/",
        "a.test:8080",
        "",
    ] {
        let why = with(no).check().expect_err(no);
        assert!(why.contains("redirect_hosts"), "{no}: {why}");
    }
    let listed = with("*.auth.example.org").listed();
    let (_, shown) = listed
        .iter()
        .find(|(heading, _)| *heading == "Sends visitors to")
        .unwrap();
    assert_eq!(
        shown,
        &["*.auth.example.org (any one label under auth.example.org)"]
    );
    let listed = with("pay.example.com").listed();
    let (_, shown) = listed
        .iter()
        .find(|(heading, _)| *heading == "Sends visitors to")
        .unwrap();
    assert_eq!(shown, &["pay.example.com"]);
}

/// A script of its own needs `[admin] scripts` on an hs-admin screen only.
#[test]
fn own_scripts_on_admin_screens_need_their_grant() {
    let without = Grants::default();
    assert_eq!(without.admin_script(false), Ok(()));
    assert_eq!(
        without.admin_script(true),
        Err("its own scripts on admin screens need [admin] scripts, which is not granted".into())
    );
    let with = Grants {
        admin_scripts: true,
        ..Grants::default()
    };
    assert_eq!(with.admin_script(true), Ok(()));
    assert_eq!(with.admin_script(false), Ok(()));
}

/// A name Windows reads as a device or a stream, or trims, is no file's own
/// name there.
#[test]
fn names_windows_would_misread_are_not_portable() {
    for name in [
        "CON",
        "con.jpg",
        "Nul",
        "prn",
        "AUX .txt",
        "COM1.png",
        "lpt9",
        "COM\u{b9}",
        "conin$",
        "CONOUT$",
        "a:b.jpg",
        "a.jpg.",
        "a.jpg ",
    ] {
        assert!(!portable(name), "{name:?}");
    }
    for name in [
        "CONSOLE.jpg",
        "COM10.png",
        "com",
        "comx",
        "icon.png",
        "a.b.jpg",
        "null.jpg",
        ".htaccess",
    ] {
        assert!(portable(name), "{name:?}");
    }
}

/// A meta key with a backslash or a control character is refused in the
/// manifest and of every call, a prefix that would take it included.
#[test]
fn a_meta_key_has_no_slashes_or_control_characters() {
    let named = |key: &str| [key.to_string()].into_iter().collect::<BTreeSet<_>>();
    let odd = |key: &str| {
        Err(format!(
            "meta key {key:?} has a backslash or a control character"
        ))
    };
    for key in ["\\_edit_lock", "wp\\_capabilities", "a\0", "a\n*", "a\x7f"] {
        for grants in [
            Grants {
                meta: named(key),
                ..Grants::default()
            },
            Grants {
                read_meta: named(key),
                ..Grants::default()
            },
            Grants {
                user_meta: named(key),
                ..Grants::default()
            },
        ] {
            assert_eq!(grants.check(), odd(key));
        }
    }
    let grants = Grants {
        meta: named("wp*"),
        user_meta: named("wp*"),
        ..Grants::default()
    };
    let key = "wp\\_capabilities";
    assert_eq!(grants.meta(key), odd(key));
    assert_eq!(grants.meta_read(key), odd(key));
    let secret = Err(format!("{key} is user meta no extension reads"));
    assert_eq!(grants.user_meta(key), secret);
    assert_eq!(grants.meta("wp_x"), Ok(()));
}
