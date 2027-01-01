// SPDX-License-Identifier: AGPL-3.0-or-later

//! The manifest, `hyscribe.ext.toml` (ADR 0022): what the extension is,
//! what it stands in for, what it may touch and how long it may run.
//! Untrusted input: read strictly, every key known, every name checked.

use std::collections::BTreeSet;

use crate::{Grants, Limits, Tables};

mod toml;

use toml::Item;

/// The manifest's file name at the top of a package and of its folder.
pub const FILE: &str = "hyscribe.ext.toml";

/// The most a manifest may hold, in bytes.
pub(crate) const MAX_BYTES: u64 = 64 << 10;

/// The longest name a grant may list, as `faults.txt` records a hook.
const MAX_NAME: usize = 255;

/// The longest text of `[extension]` shown on the Plugins screen.
const MAX_TEXT: usize = 1_000;

/// The SDK versions the host links (ADR 0022).
pub const SDK: [&str; 10] = [
    "0.1", "0.2", "0.3", "0.4", "0.5", "0.6", "0.7", "0.8", "0.9", "0.10",
];

/// The first SDK with host patterns in `[http] hosts`, `[http]
/// redirect_hosts` and `redirect_dynamic`, `[comments] client`, `delete` and `display`, `[users]
/// served` and `own_email`, a wildcard of `[taxonomies] write`, `comments.set-status`,
/// `uploads.sideload`, `uploads.put-file` and `uploads.delete-file` (ADR
/// 0034). A manifest naming any of them under an earlier SDK is refused, so
/// a HyScribe that predates them says which version the package needs
/// instead of meeting a key it does not know.
pub const SDK_10: &str = "0.10";

/// The SDK version that brought `[database]`, the `db` interface and the
/// `upgrade` and `uninstall` exports (ADR 0025).
pub const DATABASE: &str = "0.7";

/// The first SDK with the WordPress basics, `[request] cookies` among them.
pub const BASICS: &str = "0.8";

/// The first SDK whose manifest names the grant items it cannot run
/// without, `[extension] requires` (ADR 0032).
pub const REQUIRES: &str = "0.9";

/// The first SDK with rewrite endpoints and tags, and `respond` with the
/// page's own status (0).
pub const ENDPOINTS: &str = "0.9";

/// The first SDK with the `files` interface and `[capabilities]
/// serve_folders`.
pub const FILES: &str = "0.9";

/// The first SDK with the `headers` interface: cookies it sets and the
/// request and response headers of `[headers]`; and with
/// `block-templates` and `[capabilities] block_templates` and
/// `block_template_parts`.
pub const HEADERS: &str = "0.9";

/// The first SDK with the `images` interface, the image editor.
pub const IMAGES: &str = "0.9";

/// The first SDK with `[capabilities] post_writes`: posts written in REST
/// routes, page views and hs-admin screens.
pub const POST_WRITES: &str = "0.9";

/// The first SDK with the `comments` interface: `[comments] types`.
pub const COMMENTS: &str = "0.9";

/// The first SDK with the `users` interface: the profile fields of
/// `[users] write`, the sign in names of `[users] login_write` and the
/// accounts of `[users] create`, `own`, `sign_in`, `sessions` and `log_out`.
pub const USER_WRITES: &str = "0.9";

/// The first SDK with an extension's own nonces and tokens: `[rest]
/// own_nonce` and `nonce_action`, `[capabilities] guest_nonces` and
/// `salt_hmac`.
pub const NONCES: &str = "0.9";

/// The first SDK with `[roles] editable`: listing the site's editable roles.
pub const EDITABLE_ROLES: &str = "0.9";

/// The first SDK with `[users] queries`.
pub const USER_QUERIES: &str = "0.9";

/// The first SDK with `[users] capabilities`: `user_can()` for any user.
pub const USER_CAN: &str = "0.9";
/// The first SDK with `[uploads] handle`: a request's files kept in the
/// uploads folder.
pub const HANDLE_UPLOADS: &str = "0.9";

/// The SDK versions without the `theme` world (ADR 0023).
const BEFORE_THEMES: [&str; 2] = ["0.1", "0.2"];

/// What a package is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A plugin, installed into `hyscribe/plugins/<id>/`.
    Plugin,
    /// A theme, installed into `hyscribe/themes/<id>/` (phase 10).
    Theme,
}

impl Kind {
    /// The kind in a sentence.
    pub fn word(self) -> &'static str {
        match self {
            Kind::Plugin => "plugin",
            Kind::Theme => "theme",
        }
    }
}

/// A manifest as read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Manifest {
    /// `kind`.
    pub kind: Kind,
    /// `id`: the WordPress slug, its folder's name.
    pub id: String,
    /// `version`.
    pub version: String,
    /// `sdk`: the SDK version the component was built against.
    pub sdk: String,
    /// `replaces`: the plugin file `active_plugins` names,
    /// `<folder>/<file>.php` in the original plugin's folder, which for a
    /// renamed port is not its `id`.
    pub replaces: Option<String>,
    /// `replaces_versions`: the original's versions it stands in for.
    pub replaces_versions: Option<String>,
    /// `compatibility`: `full` or `partial`.
    pub compatibility: Option<String>,
    /// `license`, an SPDX expression.
    pub license: String,
    /// `name`, the plugin's `Plugin Name` header; a theme's headers are
    /// read from its `public/style.css`, as PHP reads them, so a theme has
    /// none of these.
    pub name: String,
    /// `description`, its `Description` header.
    pub description: String,
    /// `author`, its `Author` header.
    pub author: String,
    /// `author_uri`, its `Author URI` header.
    pub author_uri: String,
    /// `plugin_uri`, its `Plugin URI` header.
    pub plugin_uri: String,
    /// `requires`: the grant items it does not run without (ADR 0032),
    /// each one of [`crate::items::of`] this manifest.
    pub requires: BTreeSet<String>,
    /// `[comments] private_types`: the comment types WordPress's comment
    /// lists, feeds, counts and REST answers leave out while the plugin is
    /// active (SDK 0.9). A restriction, not a grant, so no item.
    pub private_types: BTreeSet<String>,
    /// The hooks a manifest names as plain that were made
    /// sensitive after its SDK: moved to `grants.sensitive`, and never
    /// approved by an approval of the whole manifest.
    pub made_sensitive: BTreeSet<String>,
    /// What it asks for: `[capabilities]`, `[hooks]`, `[meta]`,
    /// `[taxonomies]`, `[rest]`, `[transients]`, `[roles]`, `[http]`,
    /// `[request]`, `[users]`, `[database]`, `[constants]` and `[comments]`.
    pub grants: Grants,
    /// `[limits]`.
    pub limits: Limits,
}

impl Manifest {
    /// Reads a manifest; anything the format does not allow refuses it,
    /// with the reason.
    pub fn parse(bytes: &[u8]) -> Result<Manifest, String> {
        if bytes.len() as u64 > MAX_BYTES {
            return Err(format!("{FILE} is larger than {MAX_BYTES} bytes"));
        }
        let text = std::str::from_utf8(bytes).map_err(|_| format!("{FILE} is not UTF-8"))?;
        let mut tables = toml::parse(text)?;
        let mut taken = |name: &str| {
            let found = tables.iter().position(|(table, _)| table == name);
            let keys = found.map(|n| tables.remove(n).1).unwrap_or_default();
            Keys(keys, name.into(), None)
        };
        let mut extension = taken("extension");
        let mut capabilities = taken("capabilities");
        let mut hooks = taken("hooks");
        let mut meta = taken("meta");
        let mut taxonomies = taken("taxonomies");
        let mut rest = taken("rest");
        let mut transients = taken("transients");
        let mut roles = taken("roles");
        let mut http = taken("http");
        let mut assets = taken("assets");
        let mut request = taken("request");
        let mut users = taken("users");
        let mut database = taken("database");
        let mut options = taken("options");
        let mut constants = taken("constants");
        let mut uploads = taken("uploads");
        let mut headers = taken("headers");
        let mut widgets = taken("widgets");
        let mut post_statuses = taken("post_statuses");
        let mut templates = taken("templates");
        let mut init = taken("init");
        let mut comments = taken("comments");
        let mut admin = taken("admin");
        let limits = taken("limits");
        if let Some((table, _)) = tables.first() {
            return Err(format!("{FILE} has no table [{table}]"));
        }
        let given = extension.text("kind");
        let kind_error = extension.2.take();
        let kind = match given.as_deref() {
            Some("plugin") => Some(Kind::Plugin),
            Some("theme") => Some(Kind::Theme),
            _ => None,
        };
        let id = extension.text("id").filter(|id| slug(id));
        let mut manifest = Manifest {
            kind: kind.unwrap_or(Kind::Plugin),
            id: id.clone().unwrap_or_default(),
            version: extension.required("version", version),
            sdk: extension.sdk(),
            replaces: extension.text("replaces"),
            replaces_versions: extension.optional("replaces_versions", expression),
            compatibility: extension.optional("compatibility", |c| matches!(c, "full" | "partial")),
            license: extension.required("license", expression),
            name: match kind {
                Some(Kind::Theme) => extension.optional("name", shown).unwrap_or_default(),
                _ => extension.required("name", shown),
            },
            description: extension.optional("description", shown).unwrap_or_default(),
            author: extension.optional("author", shown).unwrap_or_default(),
            author_uri: extension.optional("author_uri", shown).unwrap_or_default(),
            plugin_uri: extension.optional("plugin_uri", shown).unwrap_or_default(),
            requires: extension.names("requires"),
            private_types: comments.names("private_types"),
            made_sensitive: BTreeSet::new(),
            grants: Grants {
                options: capabilities.names("options"),
                post_types: capabilities.names("post_types"),
                mail: capabilities.flag("mail"),
                images: capabilities.flag("images"),
                filesystem: capabilities.names("filesystem"),
                actions: hooks.names("actions"),
                filters: hooks.names("filters"),
                shortcodes: hooks.names("shortcodes"),
                sensitive: hooks.names("sensitive"),
                meta: meta.names("keys"),
                read_meta: meta.names("read"),
                read_taxonomies: taxonomies.names("read"),
                taxonomies: taxonomies.names("write"),
                assign_taxonomies: taxonomies.names("assign"),
                rest: rest.names("namespaces"),
                own_nonce: rest.names("own_nonce"),
                nonce_action: rest.optional("nonce_action", visible),
                guest_nonces: capabilities.names("guest_nonces"),
                salt_hmac: capabilities.flag("salt_hmac"),
                render_blocks: capabilities.flag("render_blocks"),
                transients: transients.names("names"),
                site_transients: transients.names("site"),
                roles: roles.names("names"),
                capabilities: roles.names("capabilities"),
                core_capabilities: roles.names("core_capabilities"),
                copy_from: roles.names("copy_from"),
                editable_roles: roles.flag("editable"),
                core_posts: capabilities.names("core_posts"),
                other_posts: capabilities.names("other_posts"),
                change_posts: capabilities.names("change_posts"),
                post_writes: capabilities.names("post_writes"),
                hosts: http.names("hosts"),
                dynamic_hosts: http.flag("dynamic"),
                dynamic_redirects: http.flag("redirect_dynamic"),
                redirect_hosts: http.names("redirect_hosts"),
                remote_hosts: assets.names("remote_hosts"),
                remote_admin_hosts: assets.names("remote_admin_hosts"),
                schedules: hooks.names("schedules"),
                background: hooks.flag("background"),
                long_calls: hooks.names("long_calls"),
                client: request.flag("client"),
                init_reads: init.flag("reads"),
                api_keys: rest.flag("api_keys"),
                cookies: request.names("cookies"),
                constants: constants.names("read"),
                upload_files: uploads.names("files"),
                upload_folders: uploads.names("folders"),
                serve_folders: capabilities.names("serve_folders"),
                comment_types: comments.names("types"),
                comment_client: comments.flag("client"),
                comment_display: comments.flag("display"),
                comment_status: comments.flag("status"),
                comment_delete: comments.flag("delete"),
                upload_handle: uploads.names("handle"),
                upload_sideload: uploads.flag("sideload"),
                upload_contents: uploads.flag("contents"),
                upload_write: uploads.names("write"),
                set_cookies: request.names("set_cookies"),
                script_cookies: request.names("script_cookies"),
                read_headers: headers.names("read"),
                range: headers.flag("range"),
                send_headers: headers.names("send"),
                dashboard_widgets: admin.names("dashboard_widgets"),
                meta_boxes: admin.names("meta_boxes"),
                bar_nodes: admin.names("bar_nodes"),
                core_settings: admin.names("core_settings"),
                hidden_items: admin.names("hidden_items"),
                admin_scripts: admin.flag("scripts"),
                read_options: options.names("read"),
                profiles: users.flag("profiles"),
                logins: users.flag("logins"),
                user_queries: users.flag("queries"),
                served_users: users.names("served"),
                own_email: users.flag("own_email"),
                capabilities_of_users: users.flag("capabilities"),
                user_meta: users.names("meta"),
                user_writes: users.names("write"),
                login_write: users.flag("login_write"),
                user_creates: users.names("create"),
                customers: users.names("customers"),
                delete_customers: users.names("delete_customers"),
                own_writes: users.names("own"),
                sign_in: users.flag("sign_in"),
                sessions: users.flag("sessions"),
                log_out: users.flag("log_out"),
                hash_schemes: capabilities.names("hash_schemes"),
                image_sizes: capabilities.names("image_sizes"),
                widgets: widgets.names("registers"),
                post_statuses: post_statuses.names("registers"),
                templates: templates.names("own"),
                template_pages: templates.names("pages"),
                page_ids: std::collections::BTreeMap::new(),
                theme_part: templates.flag("theme_part"),
                block_templates: capabilities.names("block_templates"),
                block_template_parts: capabilities.names("block_template_parts"),
                database: Tables {
                    own: database.names("own"),
                    read: database.names("read"),
                    write: database.names("write"),
                    personal: database.flag("personal"),
                    alter: database.flag("alter"),
                    indexes: database.names("indexes"),
                },
                plugin_file: None,
            },
            limits: limits.limits()?,
        };
        if kind.is_none() {
            return Err(
                kind_error.unwrap_or_else(|| "[extension] kind must be plugin or theme".into())
            );
        }
        if id.is_none() {
            return Err(
                "[extension] id must be a slug: lowercase letters, digits, - and _, at most 100"
                    .into(),
            );
        }
        for keys in [
            extension,
            capabilities,
            hooks,
            meta,
            taxonomies,
            rest,
            transients,
            roles,
            http,
            assets,
            request,
            users,
            database,
            options,
            constants,
            uploads,
            headers,
            widgets,
            post_statuses,
            templates,
            init,
            comments,
            admin,
        ] {
            keys.done()?;
        }
        manifest.made_sensitive = manifest.grants.made_sensitive(&manifest.sdk);
        manifest.check()?;
        manifest.grants.plugin_file = manifest.replaces.clone();
        Ok(manifest)
    }

    /// The checks across keys: a plugin names the file it stands in for, in
    /// a folder of HyScribe's own only when it is its own; a port is not
    /// under GPL-2.0-only (ADR 0004), the grants pass [`Grants::check`],
    /// and what it requires (SDK 0.9) is among what it asks for. Which
    /// installed extension holds a folder is checked at install, among them
    /// all.
    fn check(&self) -> Result<(), String> {
        let folder = self.replaces.as_deref().map(replaced_folder);
        match (self.kind, folder) {
            (Kind::Plugin, Some(Some(folder))) => {
                if folder.starts_with("hyscribe") && folder != self.id {
                    return Err(format!(
                        "[extension] replaces names {folder}/, a folder of HyScribe's own: only the extension {folder} may"
                    ));
                }
            }
            (Kind::Theme, None) => {}
            (Kind::Plugin, _) => {
                return Err(
                    "[extension] replaces must be a plugin file <folder>/<file>.php, both slugs"
                        .into(),
                );
            }
            (Kind::Theme, Some(_)) => return Err("a theme replaces no plugin file".into()),
        }
        if self.kind == Kind::Theme {
            let shown = [
                &self.name,
                &self.description,
                &self.author,
                &self.author_uri,
                &self.plugin_uri,
            ];
            if shown.iter().any(|text| !text.is_empty()) {
                return Err("a theme's name and headers are read from its public/style.css".into());
            }
            if !self.private_types.is_empty() {
                return Err("a theme keeps no comment type private".into());
            }
            if !self.grants.database.own.is_empty() {
                return Err(
                    "a theme owns no table: it has no activate, upgrade or uninstall to make or drop one"
                        .into(),
                );
            }
            if BEFORE_THEMES.contains(&self.sdk.as_str()) {
                return Err("a theme is built against SDK 0.3 or later".into());
            }
        }
        if !self.grants.database.is_empty() && !since(&self.sdk, DATABASE) {
            return Err(format!("[database] needs SDK {DATABASE} or later"));
        }
        let keys = [
            ("[database] indexes", &self.grants.database.indexes, BASICS),
            (
                "[capabilities] image_sizes",
                &self.grants.image_sizes,
                BASICS,
            ),
            ("[request] cookies", &self.grants.cookies, BASICS),
            ("[options] read", &self.grants.read_options, BASICS),
            ("[request] set_cookies", &self.grants.set_cookies, HEADERS),
            (
                "[request] script_cookies",
                &self.grants.script_cookies,
                HEADERS,
            ),
            ("[headers] read", &self.grants.read_headers, HEADERS),
            ("[headers] send", &self.grants.send_headers, HEADERS),
            ("[comments] private_types", &self.private_types, HEADERS),
            (
                "[capabilities] post_writes",
                &self.grants.post_writes,
                POST_WRITES,
            ),
            (
                "[capabilities] other_posts",
                &self.grants.other_posts,
                POST_WRITES,
            ),
            ("[comments] types", &self.grants.comment_types, COMMENTS),
            ("[users] write", &self.grants.user_writes, USER_WRITES),
            ("[widgets] registers", &self.grants.widgets, HEADERS),
            (
                "[post_statuses] registers",
                &self.grants.post_statuses,
                HEADERS,
            ),
            ("[templates] own", &self.grants.templates, HEADERS),
            (
                "[capabilities] block_templates",
                &self.grants.block_templates,
                HEADERS,
            ),
            (
                "[capabilities] block_template_parts",
                &self.grants.block_template_parts,
                HEADERS,
            ),
            ("[templates] pages", &self.grants.template_pages, HEADERS),
            ("[rest] own_nonce", &self.grants.own_nonce, NONCES),
            (
                "[capabilities] guest_nonces",
                &self.grants.guest_nonces,
                NONCES,
            ),
            (
                "[admin] dashboard_widgets",
                &self.grants.dashboard_widgets,
                HEADERS,
            ),
            ("[admin] bar_nodes", &self.grants.bar_nodes, HEADERS),
            ("[admin] core_settings", &self.grants.core_settings, HEADERS),
            (
                "[capabilities] serve_folders",
                &self.grants.serve_folders,
                FILES,
            ),
            ("[users] create", &self.grants.user_creates, USER_WRITES),
            ("[users] own", &self.grants.own_writes, USER_WRITES),
            (
                "[uploads] handle",
                &self.grants.upload_handle,
                HANDLE_UPLOADS,
            ),
            ("[users] customers", &self.grants.customers, SDK_10),
            (
                "[users] delete_customers",
                &self.grants.delete_customers,
                SDK_10,
            ),
            ("[uploads] write", &self.grants.upload_write, SDK_10),
            ("[admin] hidden_items", &self.grants.hidden_items, SDK_10),
            ("[admin] meta_boxes", &self.grants.meta_boxes, SDK_10),
            (
                "[capabilities] change_posts",
                &self.grants.change_posts,
                SDK_10,
            ),
            (
                "[taxonomies] assign",
                &self.grants.assign_taxonomies,
                SDK_10,
            ),
        ];
        let early = keys
            .iter()
            .find(|(_, names, sdk)| !names.is_empty() && !since(&self.sdk, sdk));
        if let Some((key, _, sdk)) = early {
            return Err(format!("{key} needs SDK {sdk} or later"));
        }
        if self.grants.salt_hmac && !since(&self.sdk, NONCES) {
            return Err(format!(
                "[capabilities] salt_hmac needs SDK {NONCES} or later"
            ));
        }
        let flags = [
            ("login_write", self.grants.login_write),
            ("sign_in", self.grants.sign_in),
            ("sessions", self.grants.sessions),
            ("log_out", self.grants.log_out),
        ];
        let early = flags.iter().find(|(_, on)| *on);
        if let Some((key, _)) = early.filter(|_| !since(&self.sdk, USER_WRITES)) {
            return Err(format!("[users] {key} needs SDK {USER_WRITES} or later"));
        }
        if self.grants.database.alter && !since(&self.sdk, SDK_10) {
            return Err(format!("[database] alter needs SDK {SDK_10} or later"));
        }
        if self.grants.theme_part && !since(&self.sdk, HEADERS) {
            return Err(format!(
                "[templates] theme_part needs SDK {HEADERS} or later"
            ));
        }
        if let Some(kind) = self.private_types.iter().find(|kind| !private_type(kind)) {
            return Err(format!(
                "[comments] private_types {kind} is not a comment type of its own: lower case letters, digits and _, at most 20 bytes, and none of WordPress's"
            ));
        }
        if self.grants.comment_client && !since(&self.sdk, SDK_10) {
            return Err(format!("[comments] client needs SDK {SDK_10} or later"));
        }
        if self.grants.comment_display && !since(&self.sdk, SDK_10) {
            return Err(format!("[comments] display needs SDK {SDK_10} or later"));
        }
        if self.grants.render_blocks && !since(&self.sdk, SDK_10) {
            return Err(format!(
                "[capabilities] render_blocks needs SDK {SDK_10} or later"
            ));
        }
        if self.grants.upload_sideload && !since(&self.sdk, SDK_10) {
            return Err(format!("[uploads] sideload needs SDK {SDK_10} or later"));
        }
        if self.grants.upload_contents && !since(&self.sdk, SDK_10) {
            return Err(format!("[uploads] contents needs SDK {SDK_10} or later"));
        }
        if self.grants.admin_scripts && !since(&self.sdk, SDK_10) {
            return Err(format!("[admin] scripts needs SDK {SDK_10} or later"));
        }
        if self.grants.comment_status && !since(&self.sdk, SDK_10) {
            return Err(format!("[comments] status needs SDK {SDK_10} or later"));
        }
        let mut taxonomies = self.grants.taxonomies.iter();
        if taxonomies.any(|entry| crate::grants::taxonomy_wildcard(entry))
            && !since(&self.sdk, SDK_10)
        {
            return Err(format!(
                "a wildcard of [taxonomies] write needs SDK {SDK_10} or later"
            ));
        }
        if self.grants.comment_delete && !since(&self.sdk, SDK_10) {
            return Err(format!("[comments] delete needs SDK {SDK_10} or later"));
        }
        if !self.grants.served_users.is_empty() && !since(&self.sdk, SDK_10) {
            return Err(format!("[users] served needs SDK {SDK_10} or later"));
        }
        if self.grants.dynamic_redirects && !since(&self.sdk, SDK_10) {
            return Err(format!(
                "[http] redirect_dynamic needs SDK {SDK_10} or later"
            ));
        }
        if self.grants.range && !since(&self.sdk, SDK_10) {
            return Err(format!("[headers] range needs SDK {SDK_10} or later"));
        }
        if self.grants.sends("referrer-policy") && !since(&self.sdk, SDK_10) {
            return Err(format!(
                "Referrer-Policy under [headers] send needs SDK {SDK_10} or later"
            ));
        }
        if self.grants.own_email && !since(&self.sdk, SDK_10) {
            return Err(format!("[users] own_email needs SDK {SDK_10} or later"));
        }
        if self.grants.user_queries && !since(&self.sdk, USER_QUERIES) {
            return Err(format!("[users] queries needs SDK {USER_QUERIES} or later"));
        }
        let cron = [
            ("[http] dynamic", self.grants.dynamic_hosts),
            ("[hooks] schedules", !self.grants.schedules.is_empty()),
            ("[hooks] background", self.grants.background),
        ];
        if let Some((key, _)) = cron.iter().find(|(_, asked)| *asked)
            && !since(&self.sdk, HEADERS)
        {
            return Err(format!("{key} needs SDK {HEADERS} or later"));
        }
        if self.grants.hosts.iter().any(|host| host.contains('*')) && !since(&self.sdk, SDK_10) {
            return Err(format!("[http] hosts with * need SDK {SDK_10} or later"));
        }
        let remote = &self.grants.remote_hosts;
        if !(remote.is_empty() && self.grants.remote_admin_hosts.is_empty())
            && !since(&self.sdk, SDK_10)
        {
            return Err(format!("[assets] remote_hosts needs SDK {SDK_10} or later"));
        }
        if !self.grants.redirect_hosts.is_empty() && !since(&self.sdk, SDK_10) {
            return Err(format!("[http] redirect_hosts needs SDK {SDK_10} or later"));
        }
        if !self.grants.constants.is_empty() && !since(&self.sdk, BASICS) {
            return Err(format!("[constants] read needs SDK {BASICS} or later"));
        }
        if self.grants.capabilities_of_users && !since(&self.sdk, USER_CAN) {
            return Err(format!(
                "[users] capabilities needs SDK {USER_CAN} or later"
            ));
        }
        let uploads = self.grants.upload_files.len() + self.grants.upload_folders.len();
        if uploads > 0 && !since(&self.sdk, BASICS) {
            return Err(format!("[uploads] needs SDK {BASICS} or later"));
        }
        if self.grants.init_reads && !since(&self.sdk, REQUIRES) {
            return Err(format!("[init] reads needs SDK {REQUIRES} or later"));
        }
        if self.grants.images && !since(&self.sdk, IMAGES) {
            return Err(format!("[capabilities] images needs SDK {IMAGES} or later"));
        }
        if !self.requires.is_empty() && !since(&self.sdk, REQUIRES) {
            return Err(format!(
                "[extension] requires needs SDK {REQUIRES} or later"
            ));
        }
        if self.grants.editable_roles && !since(&self.sdk, EDITABLE_ROLES) {
            return Err(format!(
                "[roles] editable needs SDK {EDITABLE_ROLES} or later"
            ));
        }
        if let Some(item) = self.requires.difference(&crate::items::of(self)).next() {
            return Err(format!(
                "[extension] requires {item}, which this manifest does not ask for"
            ));
        }
        crate::long_calls::check(self)?;
        let checks = crate::grants::FORM_CHECKS.iter();
        if let Some(hook) = checks
            .map(|hook| format!("hooks.sensitive:{hook}"))
            .find(|item| self.requires.contains(item))
        {
            return Err(format!(
                "[extension] requires {hook}, which the server must always be able to refuse"
            ));
        }
        if self.replaces.is_some() && matches!(self.license.as_str(), "GPL-2.0-only" | "GPL-2.0") {
            return Err("a port is never under GPL-2.0-only (ADR 0004)".into());
        }
        let folders = self.grants.filesystem.iter();
        if let Some(folder) = folders
            .clone()
            .find(|folder| !crate::grants::relative(folder))
        {
            return Err(format!(
                "[capabilities] filesystem {folder} is not a folder"
            ));
        }
        self.grants.check()?;
        // An older manifest still loads; the host refuses its calls to core's
        // transients whatever it names.
        match since(&self.sdk, SDK_10) {
            true => self.grants.transient_bounds(),
            false => Ok(()),
        }
    }
}

/// Whether SDK `sdk` is `version` or later, both of [`SDK`].
pub fn since(sdk: &str, version: &str) -> bool {
    let at = |v: &str| SDK.iter().position(|known| *known == v);
    at(sdk) >= at(version)
}

/// The folder of a plugin file `<folder>/<file>.php`, both parts slugs;
/// none for anything else.
pub fn replaced_folder(file: &str) -> Option<&str> {
    let (folder, name) = file.split_once('/')?;
    let stem = name.strip_suffix(".php")?;
    (slug(folder) && slug(stem)).then_some(folder)
}

/// A WordPress slug as HyScribe names a folder after it, never one Windows
/// reads as a device.
pub fn slug(text: &str) -> bool {
    (1..=100).contains(&text.len())
        && crate::grants::portable(text)
        && text
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
}

/// The comment types WordPress and its comment forms use, which no
/// extension may declare private: that would hide the site's own comments.
const CORE_COMMENT_TYPES: [&str; 6] = [
    "comment",
    "review",
    "pingback",
    "trackback",
    "note",
    "reaction",
];

/// Whether `kind` can name a comment type of an extension's own: the
/// `comment_type` column holds 20 bytes, and the name is written in SQL
/// without quotes to escape, so it holds lower case letters, digits and `_`.
fn private_type(kind: &str) -> bool {
    let named = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_';
    (1..=20).contains(&kind.len()) && kind.bytes().all(named) && !CORE_COMMENT_TYPES.contains(&kind)
}

/// Printable ASCII without spaces, as a version or name of a grant.
fn visible(text: &str) -> bool {
    (1..=MAX_NAME).contains(&text.len()) && text.bytes().all(|b| b.is_ascii_graphic())
}

/// A version as a file name may hold it: ASCII letters, digits, `.`, `+`,
/// `_` and `-`, at most 64.
pub fn version(text: &str) -> bool {
    (1..=64).contains(&text.len())
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'+' | b'_' | b'-'))
}

/// Printable ASCII, spaces allowed, as an SPDX or version expression.
fn expression(text: &str) -> bool {
    (1..=MAX_NAME).contains(&text.len()) && text.bytes().all(|b| b == b' ' || b.is_ascii_graphic())
}

/// Text the Plugins screen shows: no control characters, not too long.
fn shown(text: &str) -> bool {
    text.len() <= MAX_TEXT && !text.chars().any(char::is_control)
}

/// The keys of one table, taken as they are read, its name, and the first
/// value that did not read; whatever is left over is unknown, and either
/// refuses the manifest.
struct Keys(Vec<(String, Item)>, String, Option<String>);

impl Keys {
    fn take(&mut self, key: &str) -> Option<Item> {
        let found = self.0.iter().position(|(named, _)| named == key)?;
        Some(self.0.remove(found).1)
    }

    /// Keeps the first refusal, `key` not being `what`.
    fn wrong(&mut self, key: &str, what: &str) {
        let why = format!("[{}] {key} must be {what}", self.1);
        self.2.get_or_insert(why);
    }

    fn text(&mut self, key: &str) -> Option<String> {
        match self.take(key) {
            Some(Item::Text(text)) => Some(text),
            None => None,
            Some(_) => {
                self.wrong(key, "a string");
                None
            }
        }
    }

    fn optional(&mut self, key: &str, valid: fn(&str) -> bool) -> Option<String> {
        let text = self.text(key);
        if text.as_deref().is_some_and(|text| !valid(text)) {
            self.wrong(key, "a valid value");
        }
        text
    }

    /// The `sdk` of the extension: one of [`SDK`], else a refusal naming the
    /// versions this HyScribe links.
    fn sdk(&mut self) -> String {
        let text = self.text("sdk").unwrap_or_default();
        if text.is_empty() {
            self.wrong("sdk", "given");
        } else if !SDK.contains(&text.as_str()) {
            let what = format!(
                "one of the versions this HyScribe links: {}",
                SDK.join(", ")
            );
            self.wrong("sdk", &what);
        }
        text
    }

    fn required(&mut self, key: &str, valid: fn(&str) -> bool) -> String {
        let text = self.optional(key, valid).unwrap_or_default();
        if text.is_empty() {
            self.wrong(key, "given");
        }
        text
    }

    fn flag(&mut self, key: &str) -> bool {
        match self.take(key) {
            None => false,
            Some(Item::Bool(flag)) => flag,
            Some(_) => {
                self.wrong(key, "true or false");
                false
            }
        }
    }

    fn names(&mut self, key: &str) -> BTreeSet<String> {
        match self.take(key) {
            None => BTreeSet::new(),
            Some(Item::List(names)) if names.iter().all(|name| visible(name)) => {
                names.into_iter().collect()
            }
            Some(_) => {
                self.wrong(key, "a list of names without spaces");
                BTreeSet::new()
            }
        }
    }

    fn limits(self) -> Result<Limits, String> {
        let mut asked = Vec::new();
        for (key, item) in &self.0 {
            let Item::Int(value) = item else {
                return Err(format!("[limits] {key} must be an integer"));
            };
            asked.push((key.as_str(), *value));
        }
        Limits::asked(&asked)
    }

    fn done(self) -> Result<(), String> {
        match (self.2, self.0.first()) {
            (Some(why), _) => Err(why),
            (None, Some((key, _))) => Err(format!("[{}] has no key {key}", self.1)),
            (None, None) => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests;
