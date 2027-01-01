// SPDX-License-Identifier: AGPL-3.0-or-later

//! Grant items (ADR 0032): what the site's owner approves or refuses one by
//! one. An item is one name of a grant's list (`http.hosts:www.google.com`),
//! one flag (`capabilities.mail`), the plain hooks as a whole (`hooks`) or
//! the limits as a whole (`limits`). What runs is what the approved items name,
//! of what the manifest asks for: a grant no item names is never given, and one whose dependency is not
//! approved goes with it. The decisions themselves are kept in the
//! plugin's folder ([`crate::decisions`]).

use std::collections::BTreeSet;

use crate::grants::API_KEYS;
use crate::{Grants, Limits, Manifest, Tables};

/// The plain hooks, `[hooks] actions`, `filters` and `shortcodes`, as one
/// item; sensitive hooks are an item each.
pub const HOOKS: &str = "hooks";

/// The key of an item for one action an update added to an extension whose
/// [`HOOKS`] were approved before (`hooks.added-action:wp_footer`): that
/// approval does not cover it, so it waits for one of its own. It is no item
/// of the manifest, only of the decisions, and needs `hooks` too.
const ADDED_ACTION: &str = "hooks.added-action";

/// The key of an item for a filter an update added, the same way: approving
/// a hook's action does not let the extension change what the hook filters.
const ADDED_FILTER: &str = "hooks.added-filter";

/// The key of an item for a shortcode an update added, the same way.
const ADDED_SHORTCODE: &str = "hooks.added-shortcode";

/// The `[limits]` table as one item, mandatory whenever the manifest asks
/// for more than the defaults.
pub const LIMITS: &str = "limits";

/// The flag that lets the site's owner approve hosts the manifest does not
/// name (`[http] dynamic`, SDK 0.9): each is then an item `http.hosts:<host>`
/// of the decisions, shown beside the manifest's own.
pub const DYNAMIC_HOSTS: &str = "http.dynamic-hosts";

/// The same for the hosts it sends visitors to (`[http] redirect_dynamic`,
/// SDK 0.10), each an item `http.redirect_hosts:<host>`.
pub const DYNAMIC_REDIRECTS: &str = "http.dynamic-redirect-hosts";

/// The key of the items that name a host.
const HOSTS: &str = "http.hosts";

/// The key of the items that name a host visitors are sent to.
const REDIRECT_HOSTS: &str = "http.redirect_hosts";

/// A grant's list of names, in the grants.
type List = fn(&mut Grants) -> &mut BTreeSet<String>;

/// A grant's flag, in the grants.
type Flag = fn(&mut Grants) -> &mut bool;

/// Each list of names an item can be, by the manifest's table and key.
const LISTS: &[(&str, List)] = &[
    ("capabilities.options", |g| &mut g.options),
    ("capabilities.post_types", |g| &mut g.post_types),
    ("capabilities.filesystem", |g| &mut g.filesystem),
    ("capabilities.serve_folders", |g| &mut g.serve_folders),
    ("capabilities.hash_schemes", |g| &mut g.hash_schemes),
    ("capabilities.image_sizes", |g| &mut g.image_sizes),
    ("widgets.registers", |g| &mut g.widgets),
    ("post_statuses.registers", |g| &mut g.post_statuses),
    ("templates.own", |g| &mut g.templates),
    ("capabilities.block_templates", |g| &mut g.block_templates),
    ("capabilities.block_template_parts", |g| {
        &mut g.block_template_parts
    }),
    ("templates.pages", |g| &mut g.template_pages),
    ("hooks.sensitive", |g| &mut g.sensitive),
    ("hooks.long_calls", |g| &mut g.long_calls),
    ("meta.keys", |g| &mut g.meta),
    ("meta.read", |g| &mut g.read_meta),
    ("taxonomies.read", |g| &mut g.read_taxonomies),
    ("taxonomies.write", |g| &mut g.taxonomies),
    ("taxonomies.assign", |g| &mut g.assign_taxonomies),
    ("rest.namespaces", |g| &mut g.rest),
    ("rest.own_nonce", |g| &mut g.own_nonce),
    ("capabilities.guest_nonces", |g| &mut g.guest_nonces),
    ("transients.names", |g| &mut g.transients),
    ("transients.site", |g| &mut g.site_transients),
    ("roles.names", |g| &mut g.roles),
    ("roles.capabilities", |g| &mut g.capabilities),
    ("roles.core_capabilities", |g| &mut g.core_capabilities),
    ("roles.copy_from", |g| &mut g.copy_from),
    ("capabilities.core_posts", |g| &mut g.core_posts),
    ("capabilities.other_posts", |g| &mut g.other_posts),
    ("capabilities.change_posts", |g| &mut g.change_posts),
    ("capabilities.post_writes", |g| &mut g.post_writes),
    ("http.hosts", |g| &mut g.hosts),
    ("http.redirect_hosts", |g| &mut g.redirect_hosts),
    ("assets.remote_hosts", |g| &mut g.remote_hosts),
    ("assets.remote_admin_hosts", |g| &mut g.remote_admin_hosts),
    ("hooks.schedules", |g| &mut g.schedules),
    ("request.cookies", |g| &mut g.cookies),
    ("request.set_cookies", |g| &mut g.set_cookies),
    ("request.script_cookies", |g| &mut g.script_cookies),
    ("headers.read", |g| &mut g.read_headers),
    ("headers.send", |g| &mut g.send_headers),
    ("options.read", |g| &mut g.read_options),
    ("users.meta", |g| &mut g.user_meta),
    ("users.write", |g| &mut g.user_writes),
    ("users.create", |g| &mut g.user_creates),
    ("users.customers", |g| &mut g.customers),
    ("users.delete_customers", |g| &mut g.delete_customers),
    ("users.served", |g| &mut g.served_users),
    ("users.own", |g| &mut g.own_writes),
    ("constants.read", |g| &mut g.constants),
    ("comments.types", |g| &mut g.comment_types),
    ("uploads.files", |g| &mut g.upload_files),
    ("uploads.folders", |g| &mut g.upload_folders),
    ("uploads.handle", |g| &mut g.upload_handle),
    ("uploads.write", |g| &mut g.upload_write),
    ("database.own", |g| &mut g.database.own),
    ("database.read", |g| &mut g.database.read),
    ("database.write", |g| &mut g.database.write),
    ("database.indexes", |g| &mut g.database.indexes),
    ("admin.dashboard_widgets", |g| &mut g.dashboard_widgets),
    ("admin.meta_boxes", |g| &mut g.meta_boxes),
    ("admin.bar_nodes", |g| &mut g.bar_nodes),
    ("admin.core_settings", |g| &mut g.core_settings),
    ("admin.hidden_items", |g| &mut g.hidden_items),
];

/// Each flag an item can be.
const FLAGS: &[(&str, Flag)] = &[
    ("capabilities.mail", |g| &mut g.mail),
    ("comments.client", |g| &mut g.comment_client),
    ("comments.display", |g| &mut g.comment_display),
    ("comments.status", |g| &mut g.comment_status),
    ("comments.delete", |g| &mut g.comment_delete),
    ("uploads.sideload", |g| &mut g.upload_sideload),
    ("uploads.contents", |g| &mut g.upload_contents),
    ("capabilities.salt_hmac", |g| &mut g.salt_hmac),
    ("roles.editable", |g| &mut g.editable_roles),
    ("capabilities.images", |g| &mut g.images),
    ("request.client", |g| &mut g.client),
    ("init.reads", |g| &mut g.init_reads),
    ("rest.api_keys", |g| &mut g.api_keys),
    ("users.profiles", |g| &mut g.profiles),
    ("users.logins", |g| &mut g.logins),
    ("users.queries", |g| &mut g.user_queries),
    ("users.own_email", |g| &mut g.own_email),
    ("users.login_write", |g| &mut g.login_write),
    ("users.capabilities", |g| &mut g.capabilities_of_users),
    ("users.sign_in", |g| &mut g.sign_in),
    ("users.sessions", |g| &mut g.sessions),
    ("users.log_out", |g| &mut g.log_out),
    ("headers.range", |g| &mut g.range),
    ("database.personal", |g| &mut g.database.personal),
    ("database.alter", |g| &mut g.database.alter),
    ("templates.theme_part", |g| &mut g.theme_part),
    ("capabilities.render_blocks", |g| &mut g.render_blocks),
    (DYNAMIC_HOSTS, |g| &mut g.dynamic_hosts),
    (DYNAMIC_REDIRECTS, |g| &mut g.dynamic_redirects),
    ("hooks.background", |g| &mut g.background),
    (ADMIN_SCRIPTS, |g| &mut g.admin_scripts),
];

/// The flag of `[admin] scripts` (SDK 0.10): its own scripts on hs-admin
/// screens, and its markup there as it prints it.
pub const ADMIN_SCRIPTS: &str = "admin.scripts";

/// The hooks through which an extension puts scripts or markup on hs-admin
/// screens, by name or by the beginning of their names: an extension of an
/// SDK before 0.10 that names one is told of on its Permissions screen, as
/// it runs with [`ADMIN_SCRIPTS`] without the item.
const ADMIN_HOOKS: [&str; 16] = [
    "admin_enqueue_scripts",
    "enqueue_block_editor_assets",
    "enqueue_block_assets",
    "customize_controls_enqueue_scripts",
    "customize_controls_print_",
    "admin_print_",
    "admin_head",
    "admin_footer",
    "admin_notices",
    "all_admin_notices",
    "in_admin_",
    "load-",
    "manage_",
    "edit_form_",
    "post_submitbox_",
    "restrict_manage_",
];

/// What the Permissions screen and the command line say of `manifest`, of
/// an SDK before 0.10, when what it names puts scripts or markup on
/// hs-admin screens (a hook of [`ADMIN_HOOKS`], or an `[admin]` list of
/// dashboard widgets, admin bar items or settings): the words of
/// [`ADMIN_SCRIPTS`], which it runs with though no item asks for it.
pub fn admin_scripts_note(manifest: &Manifest) -> Option<&'static str> {
    let grants = &manifest.grants;
    let mut hooks = grants.actions.iter().chain(&grants.filters);
    let named = hooks.any(|hook| ADMIN_HOOKS.iter().any(|admin| hook.starts_with(admin)));
    let listed = [
        &grants.dashboard_widgets,
        &grants.bar_nodes,
        &grants.core_settings,
    ];
    let listed = listed.iter().any(|list| !list.is_empty());
    let earlier = !crate::manifest::since(&manifest.sdk, crate::manifest::SDK_10);
    (earlier && (named || listed)).then_some(crate::grants::ADMIN_SCRIPTS_WORDS)
}

/// The lists of the plain hooks, which make the one item [`HOOKS`].
const PLAIN: [List; 3] = [
    |g| &mut g.actions,
    |g| &mut g.filters,
    |g| &mut g.shortcodes,
];

/// Every item `manifest` asks for.
pub fn of(manifest: &Manifest) -> BTreeSet<String> {
    let mut grants = manifest.grants.clone();
    let mut items = BTreeSet::new();
    for &(key, list) in LISTS {
        items.extend(list(&mut grants).iter().map(|name| format!("{key}:{name}")));
    }
    for &(key, flag) in FLAGS {
        if *flag(&mut grants) {
            items.insert(key.to_owned());
        }
    }
    if PLAIN.iter().any(|list| !list(&mut grants).is_empty()) {
        items.insert(HOOKS.to_owned());
    }
    if asks_limits(manifest) {
        items.insert(LIMITS.to_owned());
    }
    items
}

/// The items refusing which refuses the extension: `[extension] requires`,
/// and [`LIMITS`] when it asks for more than the defaults.
pub fn mandatory(manifest: &Manifest) -> BTreeSet<String> {
    let mut items = manifest.requires.clone();
    if asks_limits(manifest) {
        items.insert(LIMITS.to_owned());
    }
    items
}

/// Each item's heading, as the Plugins screen heads what a plugin asks for,
/// by the key before its `:`, in the order the screens show them.
pub const HEADINGS: &[(&str, &str)] = &[
    (HOOKS, "Hooks"),
    (ADDED_ACTION, "Actions an update added"),
    (ADDED_FILTER, "Filters an update added"),
    (ADDED_SHORTCODE, "Shortcodes an update added"),
    ("hooks.sensitive", "Sensitive hooks"),
    ("hooks.long_calls", crate::long_calls::HEADING),
    ("capabilities.options", "Options"),
    ("options.read", "Options it only reads"),
    ("capabilities.post_types", "Post types"),
    ("meta.keys", "Meta keys"),
    ("meta.read", "Meta keys it reads"),
    ("taxonomies.write", "Taxonomies it registers"),
    ("taxonomies.read", "Taxonomies it reads"),
    (
        "taxonomies.assign",
        "Taxonomies of others whose terms it assigns",
    ),
    ("rest.namespaces", "REST namespaces"),
    ("rest.own_nonce", crate::grants::OWN_NONCE),
    ("capabilities.mail", "Mail"),
    ("capabilities.filesystem", "Mail attachments from"),
    ("capabilities.serve_folders", "Folders whose files it sends"),
    ("transients.names", "Transients"),
    ("transients.site", "Site transients"),
    ("roles.names", "Roles it adds"),
    ("roles.capabilities", "Capabilities it gives roles"),
    (
        "roles.core_capabilities",
        "WordPress capabilities its roles hold",
    ),
    ("roles.copy_from", "Roles it copies"),
    ("roles.editable", "Reads of roles"),
    (
        "capabilities.core_posts",
        "WordPress posts it creates, or restores from the trash, on activation and upgrade",
    ),
    (
        "capabilities.other_posts",
        "Posts of other types it creates for the person using it",
    ),
    (
        "capabilities.change_posts",
        "Posts of other types it changes and deletes for the person using it",
    ),
    (
        "capabilities.post_writes",
        "Requests it writes its posts in",
    ),
    ("http.hosts", "Sends requests to"),
    ("http.redirect_hosts", "Sends visitors to"),
    (
        "assets.remote_hosts",
        "Loads scripts and styles of other sites on its pages",
    ),
    (
        "assets.remote_admin_hosts",
        "Loads scripts and styles of other sites in hs-admin",
    ),
    (DYNAMIC_HOSTS, "Sends requests to hosts the site names"),
    (DYNAMIC_REDIRECTS, "Sends visitors to hosts the site names"),
    ("hooks.schedules", "Cron recurrences it adds"),
    ("hooks.background", "Runs its cron events in the background"),
    ("request.client", "Reads of the request"),
    ("init.reads", "Reads at load"),
    ("rest.api_keys", "Signs in API clients"),
    ("request.cookies", "Cookies it reads"),
    ("constants.read", "Constants it reads"),
    ("capabilities.images", "Images"),
    ("comments.types", "Comment types it inserts"),
    ("comments.client", "Reads of comments"),
    ("comments.display", "Comments it shows"),
    ("comments.status", "Comment statuses it changes"),
    ("comments.delete", "Comments it deletes"),
    ("uploads.sideload", "Files it writes from bytes"),
    ("uploads.contents", "Files it reads as they are uploaded"),
    ("uploads.files", "Files it places in the uploads folder"),
    ("uploads.folders", "Its folders in the uploads folder"),
    ("uploads.handle", "Files it keeps from requests of"),
    ("uploads.write", "Public files it writes"),
    ("request.set_cookies", "Cookies it sets"),
    ("request.script_cookies", "Cookies it lets scripts read"),
    ("headers.read", "Request headers it reads"),
    ("headers.range", "Which part of a file is asked for"),
    ("headers.send", "Response headers it sends"),
    ("users.profiles", "Reads of users"),
    ("users.logins", "Reads of users"),
    ("users.queries", "Lists of all users"),
    ("users.served", "Users it shows its own staff"),
    ("users.own_email", "The address of who is signed in"),
    ("users.capabilities", "Reads of users"),
    ("users.meta", "User meta it reads"),
    ("users.write", "User fields it writes"),
    ("users.login_write", "Sign in names it changes"),
    ("users.create", "Accounts it creates, by role"),
    ("users.customers", "Accounts of others it changes, by role"),
    (
        "users.delete_customers",
        "Accounts of others it deletes, by role",
    ),
    (
        "users.own",
        "Fields of their own account a user changes with it",
    ),
    ("users.sign_in", "Signs users in"),
    ("users.sessions", "Starts sessions"),
    ("users.log_out", "Logs users out"),
    ("capabilities.hash_schemes", "Signs with its schemes"),
    ("capabilities.image_sizes", "Image sizes it adds"),
    ("widgets.registers", "Widgets it registers"),
    ("post_statuses.registers", "Post statuses it registers"),
    ("templates.own", "Page templates it may take over"),
    ("templates.pages", "Pages whose template it may take over"),
    (
        "templates.theme_part",
        "Page templates with the theme's header and footer",
    ),
    ("capabilities.block_templates", "Block templates it adds"),
    (
        "capabilities.block_template_parts",
        "Block template parts it adds",
    ),
    ("capabilities.render_blocks", "Blocks it has rendered"),
    ("capabilities.guest_nonces", crate::grants::GUEST_NONCES),
    ("capabilities.salt_hmac", "Signs tokens"),
    ("database.own", "Database tables it creates"),
    ("database.read", "Database tables it reads"),
    ("database.write", "Database tables it writes"),
    ("database.personal", "Personal data in the database"),
    ("database.alter", "Changes to its database tables"),
    ("database.indexes", "Indexes it adds to WordPress's tables"),
    ("admin.dashboard_widgets", "Dashboard widgets it adds"),
    ("admin.meta_boxes", "Meta boxes it adds to the editors of"),
    ("admin.bar_nodes", "Admin bar items it adds"),
    ("admin.core_settings", "Core settings screens it adds to"),
    ("admin.hidden_items", "WordPress's menu entries it hides"),
    (ADMIN_SCRIPTS, "Scripts on admin screens"),
    (LIMITS, "Limits"),
];

/// The heading of `item` and what it gives, in words, as the screens and
/// the command line show it; none for a name that is no item.
pub fn described(manifest: &Manifest, item: &str) -> Option<(&'static str, String)> {
    let (key, name) = item.split_once(':').unwrap_or((item, ""));
    let (_, heading) = HEADINGS.iter().find(|(named, _)| *named == key)?;
    let words = match key {
        HOOKS => "its actions, filters and shortcodes".to_string(),
        LIMITS => {
            let limits = manifest.limits;
            format!(
                "{} ms a call, {} ms a request and {} MiB",
                limits.call().as_millis(),
                limits.request().as_millis(),
                limits.memory() >> 20
            )
        }
        "capabilities.mail" => "wp_mail()".into(),
        "capabilities.images" => crate::grants::EDITS_IMAGES.into(),
        DYNAMIC_HOSTS => crate::grants::DYNAMIC_HOSTS.into(),
        DYNAMIC_REDIRECTS => crate::grants::DYNAMIC_REDIRECTS.into(),
        "hooks.background" => crate::grants::BACKGROUND_WORDS.into(),
        ADMIN_SCRIPTS => crate::grants::ADMIN_SCRIPTS_WORDS.into(),
        "hooks.long_calls" => crate::long_calls::words(name),
        "hooks.sensitive" => {
            crate::grants::admin_action_words(name).unwrap_or_else(|| name.to_string())
        }
        "request.client" => "the client's address, user agent and referer".into(),
        "comments.client" => crate::grants::COMMENT_CLIENT.into(),
        "comments.display" => crate::grants::COMMENT_DISPLAY.into(),
        "capabilities.render_blocks" => crate::grants::RENDER_BLOCKS.into(),
        "comments.status" => crate::grants::COMMENT_STATUS.into(),
        "comments.delete" => crate::grants::COMMENT_DELETE.into(),
        "uploads.sideload" => crate::grants::SIDELOAD.into(),
        "uploads.contents" => crate::grants::UPLOAD_CONTENTS.into(),
        "init.reads" => "its own transients and tables, as it loads".into(),
        "rest.api_keys" => crate::grants::API_KEYS_WORDS.into(),
        "users.profiles" => {
            "display names, nicenames, URLs, biographies, contact methods and published posts"
                .into()
        }
        "users.logins" => crate::grants::LOGINS.into(),
        "users.write" => format!("{name} of any user"),
        "users.login_write" => crate::grants::LOGIN_WRITE.into(),
        "templates.pages" => format!("the page the option {name} holds, once you approve it"),
        "templates.theme_part" => {
            "the theme's header.php, footer.php and sidebar.php, so its page carries the theme's chrome".into()
        }
        "users.create" => format!("creates accounts with the role {name}"),
        "users.customers" => format!(
            "gives an account whose only role is {name} a new email address or password, which whoever has them signs in with, for a signed in person who may edit users"
        ),
        "users.delete_customers" => format!(
            "deletes an account whose only role is {name}, with what the person wrote unless it goes to someone else, for a signed in person who may delete users"
        ),
        "users.own" => format!("{name} of the current user"),
        "users.sign_in" => crate::grants::SIGN_IN.into(),
        "users.sessions" => crate::grants::SESSIONS.into(),
        "users.log_out" => crate::grants::LOG_OUT.into(),
        "headers.range" => crate::grants::RANGE.into(),
        "users.capabilities" => "what any user may do".into(),
        "capabilities.post_writes" => crate::grants::post_writes_words(name).into(),
        "capabilities.other_posts" => crate::grants::other_posts_words(name),
        "capabilities.change_posts" => crate::grants::change_posts_words(name),
        "taxonomies.assign" => crate::grants::assign_words(name),
        "taxonomies.write" if crate::grants::taxonomy_wildcard(name) => {
            crate::grants::wildcard_words(name)
        }
        "capabilities.salt_hmac" => crate::grants::SALT_HMAC.into(),
        "rest.own_nonce" => {
            let action = manifest.grants.nonce_action.as_deref().unwrap_or_default();
            format!("{name}: its nonce {action} in place of X-WP-Nonce")
        }
        "users.served" => {
            crate::grants::served_words(name, manifest.grants.database.personal)
        }
        "users.own_email" => crate::grants::OWN_EMAIL.into(),
        "users.queries" => crate::grants::user_queries_words(manifest.grants.database.personal),
        "database.personal" if manifest.grants.user_queries => {
            format!("{}, users' email addresses", crate::tables::PERSONAL)
        }
        "database.personal" => crate::tables::PERSONAL.into(),
        "database.alter" => crate::tables::ALTER.into(),
        "http.redirect_hosts" => match crate::grants::host_pattern(name) {
            Some(domain) => format!(
                "https pages of any one label under {domain}, the owners of that domain included, where it redirects a visitor"
            ),
            None => format!("https pages of {name}, where it redirects a visitor"),
        },
        "assets.remote_hosts" => remote_words(
            name,
            "on the site's pages, where it runs for every visitor and can act as a signed in one, an administrator included",
            "visitors",
        ),
        "assets.remote_admin_hosts" => remote_words(
            name,
            "in hs-admin, where it runs with an administrator's session and can act as the administrator",
            "administrators",
        ),
        "http.hosts" => match crate::grants::host_pattern(name) {
            Some(domain) => format!(
                "any one label under {domain}: every host of the form <label>.{domain}, the owners of that domain included"
            ),
            None => name.into(),
        },
        "roles.copy_from" => format!("creates roles with the capabilities of {name}"),
        "roles.editable" => "the site's editable role slugs and display names".into(),
        "roles.core_capabilities" => match crate::grants::reaching(name) {
            Some(what) => what.into(),
            None => name.into(),
        },
        "uploads.write" => crate::grants::public_words(name),
        "admin.meta_boxes" => {
            format!(
                "boxes in the editor of {name}, and the whole form its save sends: in the classic editor the title, text and custom fields too"
            )
        }
        "uploads.handle" => match name {
            "users" => "files sent by signed in users who may upload files".into(),
            "visitors" => "files sent by anyone, visitors included, kept in the uploads folder and, through the media library call, added to the media library".into(),
            other => other.into(),
        },
        "database.read" => match crate::tables::shows(name) {
            Some(words) => format!("{name}: {words}"),
            None => name.into(),
        },
        "database.write" => crate::tables::written(name),
        _ => name.into(),
    };
    Some((heading, words))
}

/// The capabilities that make a role one whose copy is a cautious item:
/// they manage the site, its users, its plugins or its unfiltered markup.
pub const ESCALATING: [&str; 7] = [
    "manage_options",
    "edit_users",
    "promote_users",
    "unfiltered_html",
    "install_plugins",
    "edit_plugins",
    "activate_plugins",
];

/// Whether `item` is shown unchecked while pending, as one that sends data
/// out, reads who is asking, writes WordPress's tables, changes who is
/// logged in and what they may do, or signs with the site's salts (ADR
/// 0032); every other is shown checked.
/// `holds` answers whether the site's role holds a capability, for a copy
/// of the administrator or of any role holding one of [`ESCALATING`].
pub fn cautious(item: &str, holds: &dyn Fn(&str, &str) -> bool) -> bool {
    let (key, name) = item.split_once(':').unwrap_or((item, ""));
    match key {
        "hooks.sensitive"
        | "hooks.long_calls"
        | HOSTS
        | "http.redirect_hosts"
        | "assets.remote_hosts"
        | "assets.remote_admin_hosts"
        | DYNAMIC_HOSTS
        | DYNAMIC_REDIRECTS
        | ADMIN_SCRIPTS
        | "templates.pages"
        | "rest.own_nonce" => true,
        "capabilities.guest_nonces" | "capabilities.salt_hmac" => true,
        "uploads.handle" => name == "visitors",
        "uploads.write" => name == "js",
        "capabilities.mail" | "request.client" | "comments.client" | "comments.display"
        | "comments.status" | "comments.delete" | "uploads.sideload" | "uploads.contents"
        | "users.logins" | "database.personal" | "database.alter" => true,
        "users.served" | "users.own_email" => true,
        "users.queries" | "users.write" | "users.login_write" | "users.capabilities" => true,
        "users.customers" | "users.delete_customers" => true,
        "users.create" | "users.own" | "users.sign_in" | "users.sessions" | "users.log_out" => true,
        "rest.api_keys"
        | "capabilities.other_posts"
        | "capabilities.change_posts"
        | "taxonomies.assign" => true,
        "database.write" => crate::tables::core(name),
        "roles.copy_from" => {
            name == "administrator" || ESCALATING.iter().any(|cap| holds(name, cap))
        }
        _ => false,
    }
}

/// The options that give control over a site, each with what writing it
/// allows. `user_roles` stands for the option after any table prefix.
const CONTROL: [(&str, &str); 13] = [
    (
        "default_role",
        "chooses the role every new account gets, administrator included",
    ),
    (
        "users_can_register",
        "opens the site to anyone who creates an account, or closes it",
    ),
    (
        "active_plugins",
        "turns any installed plugin on or off, those that protect the site included",
    ),
    (
        "siteurl",
        "moves the address of the login and the admin, which can send people and their passwords to another site",
    ),
    (
        "home",
        "moves the site's address, which can send every visitor to another site",
    ),
    (
        "admin_email",
        "chooses who gets the site's administration mail",
    ),
    (
        "new_admin_email",
        "names a new address for the site's administration mail, used once it is confirmed",
    ),
    (
        "template",
        "changes the active theme, whose code makes every page",
    ),
    (
        "stylesheet",
        "changes the active theme, whose code makes every page",
    ),
    (
        USER_ROLES,
        "decides what every role may do, so any account can be made an administrator's equal",
    ),
    (
        "permalink_structure",
        "changes the address of every post, so links to the site can stop working",
    ),
    (
        "upload_path",
        "moves the folder uploads are kept in and served from",
    ),
    (
        "upload_url_path",
        "moves the address images and files are loaded from, which can be another site",
    ),
];

/// The option of the user roles, after its table prefix.
const USER_ROLES: &str = "user_roles";

/// What is warned of beside `item`: a sentence for each option of
/// [`CONTROL`] it lets the extension write, by its name or a `*` prefix.
/// None of it is part of a decision.
pub fn warnings(item: &str) -> Vec<String> {
    let Some(named) = item.strip_prefix("capabilities.options:") else {
        return Vec::new();
    };
    let lower = named.to_ascii_lowercase();
    let covers = |option: &str| match lower.strip_suffix('*') {
        Some(prefix) if option == USER_ROLES => {
            prefix.contains(option) || "wp_user_roles".starts_with(prefix)
        }
        Some(prefix) => option.starts_with(prefix),
        None => lower == option || option == USER_ROLES && lower.ends_with(option),
    };
    let warned = CONTROL.iter().filter(|(option, _)| covers(option));
    warned
        .map(|(option, allows)| format!("Writing {option} {allows}."))
        .collect()
}

/// The host of an item `http.hosts:<host>` that names a host a site's owner
/// could approve ([`crate::grants::host_name`]).
fn host_item(item: &str) -> Option<&str> {
    let host = item.strip_prefix("http.hosts:")?;
    crate::grants::host_name(host).then_some(host)
}

/// As [`host_item`], of an item `http.redirect_hosts:<host>`: a name of two
/// labels or more, never an address or a pattern.
fn redirect_item(item: &str) -> Option<&str> {
    let host = item.strip_prefix(REDIRECT_HOSTS)?.strip_prefix(':')?;
    crate::grants::redirect_name(host).then_some(host)
}

/// The host of an item the site's owner may name beside `manifest`'s own,
/// as its flags let them.
pub fn owner_host<'a>(manifest: &Manifest, item: &'a str) -> Option<&'a str> {
    let requests = host_item(item).filter(|_| manifest.grants.dynamic_hosts);
    requests.or_else(|| redirect_item(item).filter(|_| manifest.grants.dynamic_redirects))
}

/// The heading of the item `item` of a host the owner named.
pub fn owner_heading(item: &str) -> &'static str {
    match redirect_item(item) {
        Some(_) => "Sends visitors to",
        None => "Sends requests to",
    }
}

/// Whether `item` is of a hook or shortcode an update added.
pub fn added_hook(item: &str) -> bool {
    let key = item.split_once(':').map(|(key, _)| key);
    key.is_some_and(|key| [ADDED_ACTION, ADDED_FILTER, ADDED_SHORTCODE].contains(&key))
}

/// The hook of the item of an action or a filter an update added, none for
/// a shortcode's, whose name is no hook's.
pub(crate) fn hook_of(item: &str) -> Option<&str> {
    let (key, hook) = item.split_once(':')?;
    [ADDED_ACTION, ADDED_FILTER].contains(&key).then_some(hook)
}

/// The plain hooks and the shortcodes of `grants`, each named as the item it
/// is once an update adds it, an action and a filter of one name apart.
pub fn hooks(grants: &Grants) -> BTreeSet<String> {
    let items = [
        (ADDED_ACTION, &grants.actions),
        (ADDED_FILTER, &grants.filters),
        (ADDED_SHORTCODE, &grants.shortcodes),
    ];
    items
        .into_iter()
        .flat_map(|(key, names)| names.iter().map(move |name| format!("{key}:{name}")))
        .collect()
}

/// `manifest` without the hooks and shortcodes the items `withheld` name.
pub(crate) fn without(manifest: &Manifest, withheld: &BTreeSet<String>) -> Manifest {
    let mut manifest = manifest.clone();
    let grants = &mut manifest.grants;
    let kept = |key: &str, name: &str| !withheld.contains(&format!("{key}:{name}"));
    grants.actions.retain(|hook| kept(ADDED_ACTION, hook));
    grants.filters.retain(|hook| kept(ADDED_FILTER, hook));
    grants.shortcodes.retain(|tag| kept(ADDED_SHORTCODE, tag));
    manifest
}

/// Whether the decisions on `manifest` may hold `item`: one it asks for, one
/// of its hooks where an update added it, or
/// a host of an extension that asks for the owner to name hosts
/// ([`owner_host`]), whose own item is the manifest's.
pub fn allows(manifest: &Manifest, item: &str) -> bool {
    allowing(manifest)(item)
}

/// [`allows`] for many items of one `manifest`, whose items and hooks are
/// worked out once.
pub fn allowing(manifest: &Manifest) -> impl Fn(&str) -> bool {
    let (asked, hooked) = (of(manifest), hooks(&manifest.grants));
    move |item| {
        if added_hook(item) {
            return hooked.contains(item);
        }
        asked.contains(item) || owner_host(manifest, item).is_some()
    }
}

/// Whether `item` is named as [`of`] names items, of whatever manifest:
/// a list's key and a name of printable ASCII without spaces, a flag's key,
/// [`HOOKS`] or [`LIMITS`].
pub fn named(item: &str) -> bool {
    match item.split_once(':') {
        Some((key, name)) => {
            (LISTS.iter().any(|(listed, _)| *listed == key) || added_hook(item))
                && (1..=255).contains(&name.len())
                && name.bytes().all(|b| b.is_ascii_graphic())
        }
        None => [HOOKS, LIMITS].contains(&item) || FLAGS.iter().any(|(flag, _)| *flag == item),
    }
}

/// The grants and limits `manifest` runs with when the items `approved` are
/// approved and every other is not: an error naming a mandatory item that
/// is not approved, as then it does not run at all.
pub fn granted(
    manifest: &Manifest,
    approved: &BTreeSet<String>,
) -> Result<(Grants, Limits), String> {
    if let Some(item) = mandatory(manifest).difference(approved).next() {
        return Err(format!(
            "{item} is required: the extension does not run without it"
        ));
    }
    let mut grants = effective(manifest, approved);
    // The one grant that needs another: a required read of `users` is
    // refused with the reason when its profiles are not approved.
    let item = "database.read:users";
    if manifest.grants.database.read.contains("users")
        && !grants.database.read.contains("users")
        && mandatory(manifest).contains(item)
    {
        return Err(format!(
            "{item} is required but needs users.profiles, which is not approved"
        ));
    }
    // Likewise changing a type's posts and assigning a taxonomy's terms.
    let asked = &manifest.grants;
    let needing = [
        (
            "capabilities.change_posts",
            asked.change_posts.difference(&grants.change_posts),
            "capabilities.other_posts",
        ),
        (
            "taxonomies.assign",
            asked
                .assign_taxonomies
                .difference(&grants.assign_taxonomies),
            "taxonomies.read",
        ),
    ];
    for (key, lost, needed) in needing {
        for name in lost {
            let item = format!("{key}:{name}");
            if mandatory(manifest).contains(&item) {
                return Err(format!(
                    "{item} is required but needs {needed}:{name}, which is not approved"
                ));
            }
        }
    }
    // Likewise `[rest] api_keys` needs the keys table.
    let item = "rest.api_keys";
    if manifest.grants.api_keys && !grants.api_keys && mandatory(manifest).contains(item) {
        return Err(format!(
            "{item} is required but needs database.own:{API_KEYS}, which is not approved"
        ));
    }
    // A cookie scripts may read is one it sets, so it goes with its
    // `request.set_cookies` item.
    let unset = grants
        .script_cookies
        .iter()
        .filter(|name| !grants.sets(name));
    for name in unset.cloned().collect::<Vec<_>>() {
        let item = format!("request.script_cookies:{name}");
        if mandatory(manifest).contains(&item) {
            return Err(format!(
                "{item} is required but needs request.set_cookies, which is not approved"
            ));
        }
        grants.script_cookies.remove(&name);
    }
    // Accounts are created with a role of its own only while it may add it.
    while let Some(role) = grants.unowned_role() {
        let item = format!("users.create:{role}");
        if mandatory(manifest).contains(&item) {
            return Err(format!(
                "{item} is required but needs roles.names:{role}, which is not approved"
            ));
        }
        grants.user_creates.remove(&role);
    }
    while let Some((key, role)) = grants.unowned_customer() {
        let item = format!("users.{key}:{role}");
        if mandatory(manifest).contains(&item) {
            return Err(format!(
                "{item} is required but needs roles.names:{role}, which is not approved"
            ));
        }
        grants.customers.remove(&role);
        grants.delete_customers.remove(&role);
    }
    // Its users are shown for a role and a capability it may add alone.
    while let Some(pair) = grants.unserved() {
        let item = format!("users.served:{pair}");
        if mandatory(manifest).contains(&item) {
            return Err(format!(
                "{item} is required but needs its role and its capability, which are not approved"
            ));
        }
        grants.served_users.remove(&pair);
    }
    // Likewise `[roles] core_capabilities` needs `[roles] names`, which
    // `Grants::check` refuses without: the capabilities go with the roles.
    if !grants.core_capabilities.is_empty() && grants.roles.is_empty() {
        let required = mandatory(manifest);
        if let Some(item) = required
            .iter()
            .find(|item| item.starts_with("roles.core_capabilities:"))
        {
            return Err(format!(
                "{item} is required but needs a roles.names item, which is not approved"
            ));
        }
        grants.core_capabilities.clear();
    }
    Ok((grants, manifest.limits))
}

/// The grants the items `approved` give of `manifest`'s, whether or not its
/// mandatory items are among them: what [`granted`] gives once they are,
/// and what an `uninstall` runs with whatever was approved.
pub fn effective(manifest: &Manifest, approved: &BTreeSet<String>) -> Grants {
    let mut source = manifest.grants.clone();
    let mut grants = Grants {
        plugin_file: source.plugin_file.clone(),
        ..Grants::default()
    };
    for &(key, list) in LISTS {
        let kept = list(&mut source)
            .iter()
            .filter(|name| approved.contains(&format!("{key}:{name}")))
            .cloned()
            .collect::<Vec<_>>();
        list(&mut grants).extend(kept);
    }
    for &(key, flag) in FLAGS {
        *flag(&mut grants) = *flag(&mut source) && approved.contains(key);
    }
    // Its own nonce keeps the user only on a namespace it may serve, and
    // the nonce's action goes with the namespaces that use it.
    let served = grants.rest.clone();
    grants
        .own_nonce
        .retain(|namespace| served.contains(namespace));
    if !grants.own_nonce.is_empty() {
        grants.nonce_action = source.nonce_action.clone();
    }
    // The hosts the owner named are approved only while the flag that lets
    // them is: the manifest's own list is given by its items alone.
    if grants.dynamic_hosts {
        let named = approved.iter().filter_map(|item| host_item(item));
        grants.hosts.extend(named.map(str::to_owned));
    }
    if grants.dynamic_redirects {
        let named = approved.iter().filter_map(|item| redirect_item(item));
        grants.redirect_hosts.extend(named.map(str::to_owned));
    }
    if approved.contains(HOOKS) {
        for list in PLAIN {
            let all = list(&mut source).clone();
            list(&mut grants).extend(all);
        }
    }
    // A hook is plain only while the options that exempt it are granted
    // (`pre_option_ext` with `capabilities.options:ext`), so withholding
    // the option takes the hook with it, never the extension.
    let sensitive = grants.clone();
    grants.actions.retain(|hook| !sensitive.is_sensitive(hook));
    grants.filters.retain(|hook| !sensitive.is_sensitive(hook));
    // A page's option is one the extension owns, which `Grants::check`
    // asks of the manifest: with the option withheld the page goes too.
    let owned = grants.options.clone();
    grants
        .template_pages
        .retain(|option| owned.contains(option));
    // The one grant that needs another: what `Grants::check` refuses is
    // never left standing, so reading `users` goes with `[users] profiles`.
    if grants.reads_users_unseen() {
        grants.database.read.remove("users");
    }
    // Changing posts goes with their type, assigning terms with reading them.
    let types = &grants.other_posts;
    grants.change_posts.retain(|name| types.contains(name));
    let read = &grants.read_taxonomies;
    grants.assign_taxonomies.retain(|name| read.contains(name));
    grants.api_keys = grants.checks_api_keys();
    grants
}

/// Every field of the grants and of the `[database]` tables, named without
/// `..`: a field added to either stops the build here until it is made an
/// item in the tables above, as a grant no item names is never given
/// ([`granted`] starts from nothing).
#[cfg_attr(not(test), allow(dead_code))]
fn every_field(grants: Grants, tables: Tables) {
    let Grants {
        actions: _,
        filters: _,
        shortcodes: _,
        sensitive: _,
        options: _,
        meta: _,
        read_meta: _,
        post_types: _,
        taxonomies: _,
        read_taxonomies: _,
        assign_taxonomies: _,
        rest: _,
        mail: _,
        images: _,
        filesystem: _,
        transients: _,
        site_transients: _,
        roles: _,
        capabilities: _,
        core_capabilities: _,
        copy_from: _,
        editable_roles: _,
        core_posts: _,
        other_posts: _,
        change_posts: _,
        post_writes: _,
        hosts: _,
        dynamic_hosts: _,
        dynamic_redirects: _,
        redirect_hosts: _,
        remote_hosts: _,
        remote_admin_hosts: _,
        schedules: _,
        background: _,
        long_calls: _,
        client: _,
        init_reads: _,
        api_keys: _,
        profiles: _,
        logins: _,
        widgets: _,
        post_statuses: _,
        templates: _,
        template_pages: _,
        page_ids: _,
        theme_part: _,
        render_blocks: _,
        user_queries: _,
        served_users: _,
        own_email: _,
        capabilities_of_users: _,
        user_meta: _,
        user_writes: _,
        login_write: _,
        user_creates: _,
        customers: _,
        delete_customers: _,
        own_writes: _,
        sign_in: _,
        sessions: _,
        log_out: _,
        hash_schemes: _,
        image_sizes: _,
        block_templates: _,
        block_template_parts: _,
        database: _,
        read_options: _,
        cookies: _,
        constants: _,
        upload_files: _,
        upload_folders: _,
        serve_folders: _,
        comment_types: _,
        comment_client: _,
        comment_display: _,
        comment_status: _,
        comment_delete: _,
        upload_sideload: _,
        upload_contents: _,
        upload_write: _,
        upload_handle: _,
        set_cookies: _,
        script_cookies: _,
        read_headers: _,
        range: _,
        send_headers: _,
        own_nonce: _,
        nonce_action: _,
        guest_nonces: _,
        salt_hmac: _,
        dashboard_widgets: _,
        meta_boxes: _,
        bar_nodes: _,
        core_settings: _,
        hidden_items: _,
        admin_scripts: _,
        plugin_file: _,
    } = grants;
    let Tables {
        own: _,
        read: _,
        write: _,
        personal: _,
        alter: _,
        indexes: _,
    } = tables;
}

/// Whether `manifest` asks for more than the default limits.
fn asks_limits(manifest: &Manifest) -> bool {
    manifest.limits != Limits::default()
}

#[cfg(test)]
mod tests;

/// What an item of `[assets] remote_hosts` says: code of another site
/// runs `where_` and that site learns who loads it.
fn remote_words(name: &str, where_: &str, who: &str) -> String {
    let (what, owners) = match crate::grants::host_pattern(name) {
        Some(domain) => (
            format!("any one label under {domain}"),
            ", the owners of that domain included",
        ),
        None => (name.to_string(), ""),
    };
    format!(
        "loads scripts and styles of {what}{owners} {where_}: that code is not this extension's and can change at any time, and that site is told who visits and which page they are on, as {who} load it; markup the extension prints itself is not held to this list"
    )
}
