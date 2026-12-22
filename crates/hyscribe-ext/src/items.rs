// SPDX-License-Identifier: AGPL-3.0-or-later

//! Grant items (ADR 0032): what the site's owner approves or refuses one by
//! one. An item is one name of a grant's list (`http.hosts:www.google.com`),
//! one flag (`capabilities.mail`), the plain hooks as a whole (`hooks`) or
//! the limits as a whole (`limits`). What runs is what the approved items name,
//! of what the manifest asks for: a grant no item names is never given, and one whose dependency is not
//! approved goes with it. The decisions themselves are kept in the
//! plugin's folder ([`crate::decisions`]).

use std::collections::BTreeSet;

use crate::{Grants, Limits, Manifest, Tables};

/// The plain hooks, `[hooks] actions`, `filters` and `shortcodes`, as one
/// item; sensitive hooks are an item each.
pub const HOOKS: &str = "hooks";

/// The `[limits]` table as one item, mandatory whenever the manifest asks
/// for more than the defaults.
pub const LIMITS: &str = "limits";

/// The flag that lets the site's owner approve hosts the manifest does not
/// name (`[http] dynamic`, SDK 0.9): each is then an item `http.hosts:<host>`
/// of the decisions, shown beside the manifest's own.
pub const DYNAMIC_HOSTS: &str = "http.dynamic-hosts";

/// The key of the items that name a host.
const HOSTS: &str = "http.hosts";

/// A grant's list of names, in the grants.
type List = fn(&mut Grants) -> &mut BTreeSet<String>;

/// A grant's flag, in the grants.
type Flag = fn(&mut Grants) -> &mut bool;

/// Each list of names an item can be, by the manifest's table and key.
const LISTS: [(&str, List); 34] = [
    ("capabilities.options", |g| &mut g.options),
    ("capabilities.post_types", |g| &mut g.post_types),
    ("capabilities.filesystem", |g| &mut g.filesystem),
    ("capabilities.hash_schemes", |g| &mut g.hash_schemes),
    ("capabilities.image_sizes", |g| &mut g.image_sizes),
    ("hooks.sensitive", |g| &mut g.sensitive),
    ("meta.keys", |g| &mut g.meta),
    ("meta.read", |g| &mut g.read_meta),
    ("taxonomies.read", |g| &mut g.read_taxonomies),
    ("taxonomies.write", |g| &mut g.taxonomies),
    ("rest.namespaces", |g| &mut g.rest),
    ("transients.names", |g| &mut g.transients),
    ("transients.site", |g| &mut g.site_transients),
    ("roles.names", |g| &mut g.roles),
    ("roles.capabilities", |g| &mut g.capabilities),
    ("roles.core_capabilities", |g| &mut g.core_capabilities),
    ("roles.copy_from", |g| &mut g.copy_from),
    ("capabilities.core_posts", |g| &mut g.core_posts),
    ("http.hosts", |g| &mut g.hosts),
    ("hooks.schedules", |g| &mut g.schedules),
    ("request.cookies", |g| &mut g.cookies),
    ("request.set_cookies", |g| &mut g.set_cookies),
    ("request.script_cookies", |g| &mut g.script_cookies),
    ("headers.read", |g| &mut g.read_headers),
    ("headers.send", |g| &mut g.send_headers),
    ("options.read", |g| &mut g.read_options),
    ("users.meta", |g| &mut g.user_meta),
    ("constants.read", |g| &mut g.constants),
    ("uploads.files", |g| &mut g.upload_files),
    ("uploads.folders", |g| &mut g.upload_folders),
    ("database.own", |g| &mut g.database.own),
    ("database.read", |g| &mut g.database.read),
    ("database.write", |g| &mut g.database.write),
    ("database.indexes", |g| &mut g.database.indexes),
];

/// Each flag an item can be.
const FLAGS: [(&str, Flag); 7] = [
    ("capabilities.mail", |g| &mut g.mail),
    ("request.client", |g| &mut g.client),
    ("users.profiles", |g| &mut g.profiles),
    ("users.logins", |g| &mut g.logins),
    ("database.personal", |g| &mut g.database.personal),
    (DYNAMIC_HOSTS, |g| &mut g.dynamic_hosts),
    ("hooks.background", |g| &mut g.background),
];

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
    for (key, list) in LISTS {
        items.extend(list(&mut grants).iter().map(|name| format!("{key}:{name}")));
    }
    for (key, flag) in FLAGS {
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
pub const HEADINGS: [(&str, &str); 43] = [
    (HOOKS, "Hooks"),
    ("hooks.sensitive", "Sensitive hooks"),
    ("capabilities.options", "Options"),
    ("options.read", "Options it only reads"),
    ("capabilities.post_types", "Post types"),
    ("meta.keys", "Meta keys"),
    ("meta.read", "Meta keys it reads"),
    ("taxonomies.write", "Taxonomies it registers"),
    ("taxonomies.read", "Taxonomies it reads"),
    ("rest.namespaces", "REST namespaces"),
    ("capabilities.mail", "Mail"),
    ("capabilities.filesystem", "Mail attachments from"),
    ("transients.names", "Transients"),
    ("transients.site", "Site transients"),
    ("roles.names", "Roles it adds"),
    ("roles.capabilities", "Capabilities it gives roles"),
    (
        "roles.core_capabilities",
        "WordPress capabilities its roles hold",
    ),
    ("roles.copy_from", "Roles it copies"),
    (
        "capabilities.core_posts",
        "WordPress posts it creates on activation and upgrade",
    ),
    ("http.hosts", "Sends requests to"),
    (DYNAMIC_HOSTS, "Sends requests to hosts the site names"),
    ("hooks.schedules", "Cron recurrences it adds"),
    ("hooks.background", "Runs its cron events in the background"),
    ("request.client", "Reads of the request"),
    ("request.cookies", "Cookies it reads"),
    ("constants.read", "Constants it reads"),
    ("uploads.files", "Files it places in the uploads folder"),
    ("uploads.folders", "Its folders in the uploads folder"),
    ("request.set_cookies", "Cookies it sets"),
    ("request.script_cookies", "Cookies it lets scripts read"),
    ("headers.read", "Request headers it reads"),
    ("headers.send", "Response headers it sends"),
    ("users.profiles", "Reads of users"),
    ("users.logins", "Reads of users"),
    ("users.meta", "User meta it reads"),
    ("capabilities.hash_schemes", "Signs with its schemes"),
    ("capabilities.image_sizes", "Image sizes it adds"),
    ("database.own", "Database tables it creates"),
    ("database.read", "Database tables it reads"),
    ("database.write", "Database tables it writes"),
    ("database.personal", "Personal data in the database"),
    ("database.indexes", "Indexes it adds to WordPress's tables"),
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
        DYNAMIC_HOSTS => crate::grants::DYNAMIC_HOSTS.into(),
        "hooks.background" => crate::grants::BACKGROUND_WORDS.into(),
        "request.client" => "the client's address, user agent and referer".into(),
        "users.profiles" => {
            "display names, nicenames, URLs, biographies, contact methods and published posts"
                .into()
        }
        "users.logins" => "sign in names".into(),
        "database.personal" => {
            "commenters' email and IP addresses and browsers, posts' passwords".into()
        }
        "roles.copy_from" => format!("creates roles with the capabilities of {name}"),
        "roles.core_capabilities" => match crate::grants::reaching(name) {
            Some(what) => what.into(),
            None => name.into(),
        },
        "database.read" => match crate::tables::shows(name) {
            Some(words) => format!("{name}: {words}"),
            None => name.into(),
        },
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
/// out, reads who is asking, writes WordPress's tables or changes who is
/// logged in and what they may do (ADR 0032); every other is shown checked.
/// `holds` answers whether the site's role holds a capability, for a copy
/// of the administrator or of any role holding one of [`ESCALATING`].
pub fn cautious(item: &str, holds: &dyn Fn(&str, &str) -> bool) -> bool {
    let (key, name) = item.split_once(':').unwrap_or((item, ""));
    match key {
        "hooks.sensitive" | HOSTS | DYNAMIC_HOSTS => true,
        "capabilities.mail" | "request.client" | "users.logins" | "database.personal" => true,
        "database.write" => crate::tables::core(name),
        "roles.copy_from" => {
            name == "administrator" || ESCALATING.iter().any(|cap| holds(name, cap))
        }
        _ => false,
    }
}

/// The host of an item `http.hosts:<host>` that names a host a site's owner
/// could approve ([`crate::grants::host_name`]).
pub fn host_item(item: &str) -> Option<&str> {
    let host = item.strip_prefix("http.hosts:")?;
    crate::grants::host_name(host).then_some(host)
}

/// Whether the decisions on `manifest` may hold `item`: one it asks for, or
/// a host of an extension that asks for the owner to name hosts
/// (`[http] dynamic`), whose own item is the manifest's.
pub fn allows(manifest: &Manifest, item: &str) -> bool {
    of(manifest).contains(item) || (manifest.grants.dynamic_hosts && host_item(item).is_some())
}

/// Whether `item` is named as [`of`] names items, of whatever manifest:
/// a list's key and a name of printable ASCII without spaces, a flag's key,
/// [`HOOKS`] or [`LIMITS`].
pub fn named(item: &str) -> bool {
    match item.split_once(':') {
        Some((key, name)) => {
            LISTS.iter().any(|(listed, _)| *listed == key)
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
    for (key, list) in LISTS {
        let kept = list(&mut source)
            .iter()
            .filter(|name| approved.contains(&format!("{key}:{name}")))
            .cloned()
            .collect::<Vec<_>>();
        list(&mut grants).extend(kept);
    }
    for (key, flag) in FLAGS {
        *flag(&mut grants) = *flag(&mut source) && approved.contains(key);
    }
    // The hosts the owner named are approved only while the flag that lets
    // them is: the manifest's own list is given by its items alone.
    if grants.dynamic_hosts {
        let named = approved.iter().filter_map(|item| host_item(item));
        grants.hosts.extend(named.map(str::to_owned));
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
    // The one grant that needs another: what `Grants::check` refuses is
    // never left standing, so reading `users` goes with `[users] profiles`.
    if grants.reads_users_unseen() {
        grants.database.read.remove("users");
    }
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
        rest: _,
        mail: _,
        filesystem: _,
        transients: _,
        site_transients: _,
        roles: _,
        capabilities: _,
        core_capabilities: _,
        copy_from: _,
        core_posts: _,
        hosts: _,
        dynamic_hosts: _,
        schedules: _,
        background: _,
        client: _,
        profiles: _,
        logins: _,
        user_meta: _,
        hash_schemes: _,
        image_sizes: _,
        database: _,
        read_options: _,
        cookies: _,
        constants: _,
        upload_files: _,
        upload_folders: _,
        set_cookies: _,
        script_cookies: _,
        read_headers: _,
        send_headers: _,
        plugin_file: _,
    } = grants;
    let Tables {
        own: _,
        read: _,
        write: _,
        personal: _,
        indexes: _,
    } = tables;
}

/// Whether `manifest` asks for more than the default limits.
fn asks_limits(manifest: &Manifest) -> bool {
    manifest.limits != Limits::default()
}

#[cfg(test)]
mod tests;
