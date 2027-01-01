// SPDX-License-Identifier: AGPL-3.0-or-later

//! What a manifest grants (ADR 0022): nothing unless named. Every host call
//! checks its grant here before it touches anything.

use std::collections::{BTreeMap, BTreeSet};

use hyscribe_phpser::Value;
use hyscribe_sqlcheck::{Scopes, Shown, named, secret_option};
pub(crate) use hyscribe_sqlcheck::{plain_name, secret_user_meta};

use crate::Tables;
use crate::site::Uploaders;

/// The folder of the personal data exports in the uploads folder.
const EXPORTS: &str = "wp-personal-data-exports";

/// What `[capabilities] images` gives, in words.
pub(crate) const EDITS_IMAGES: &str =
    "edits copies of the media library's images, saved as new files and attachments";

/// The manifest's `[capabilities]`, `[hooks]`, `[meta]`, `[taxonomies]`,
/// `[rest]`, SDK 0.2's `[transients]`, `[roles]` and `[http]`, 0.6's
/// `[request]` and `[users]`, 0.7's `[database]` and 0.9's `[headers]`, once
/// the administrator approved them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Grants {
    /// `[hooks] actions`: actions it adds callbacks to, cron hooks among them.
    pub actions: BTreeSet<String>,
    /// `[hooks] filters`.
    pub filters: BTreeSet<String>,
    /// `[hooks] shortcodes`: the tags it adds.
    pub shortcodes: BTreeSet<String>,
    /// `[hooks] sensitive`: the security sensitive hooks it adds callbacks
    /// to, actions and filters alike.
    pub sensitive: BTreeSet<String>,
    /// Option names it reads and writes.
    pub options: BTreeSet<String>,
    /// `[meta] keys`: meta keys it reads and writes, a name or a prefix
    /// ending in `*`.
    pub meta: BTreeSet<String>,
    /// `[meta] read`: meta keys it only reads, the same way.
    pub read_meta: BTreeSet<String>,
    /// Post types it registers or reads beyond the public ones.
    pub post_types: BTreeSet<String>,
    /// `[taxonomies] write`: the taxonomies it registers, or `pa_*` for all
    /// whose names start so.
    pub taxonomies: BTreeSet<String>,
    /// `[taxonomies] read`: the taxonomies whose terms it reads beyond its
    /// own (SDK 0.6).
    pub read_taxonomies: BTreeSet<String>,
    /// `[taxonomies] assign`: the taxonomies of other extensions whose terms
    /// it gives the posts it writes for the person acting (ADR 0036).
    pub assign_taxonomies: BTreeSet<String>,
    /// Its REST namespaces, such as `contact-form-7/v1`.
    pub rest: BTreeSet<String>,
    /// `wp_mail()`.
    pub mail: bool,
    /// Folders under `uploads/` whose files it may attach to mail.
    pub filesystem: BTreeSet<String>,
    /// `[transients] names`: transients it reads and writes, a name or a
    /// prefix ending in `*`.
    pub transients: BTreeSet<String>,
    /// `[transients] site`: site transients, the same way.
    pub site_transients: BTreeSet<String>,
    /// `[roles] names`: the roles it adds and removes, never WordPress's.
    pub roles: BTreeSet<String>,
    /// `[roles] capabilities`: the capabilities it gives or takes from any
    /// role, its own included.
    pub capabilities: BTreeSet<String>,
    /// `[roles] core_capabilities`: WordPress's own capabilities its roles
    /// may hold, each one of [`ROLE_CEILING`].
    pub core_capabilities: BTreeSet<String>,
    /// `[roles] copy_from`: the roles whose capabilities its roles copy or
    /// are brought in line with (SDK 0.9).
    pub copy_from: BTreeSet<String>,
    /// `[roles] editable`: whether it may list the site's editable roles,
    /// slugs and display names only (SDK 0.9).
    pub editable_roles: bool,
    /// `[capabilities] core_posts`: the WordPress post types it inserts in
    /// `activate` and `upgrade`, `page` alone.
    pub core_posts: BTreeSet<String>,
    /// `[capabilities] other_posts`: the post types it did not register,
    /// each named, whose posts it inserts for the person acting, `post`,
    /// `page` or the type of another extension (SDK 0.9, ADR 0036).
    pub other_posts: BTreeSet<String>,
    /// `[capabilities] change_posts`: the types of `other_posts` whose posts
    /// it also updates, trashes and deletes for the person acting (ADR 0036).
    pub change_posts: BTreeSet<String>,
    /// `[capabilities] post_writes`: where it writes posts of its own types
    /// outside the Plugins screen's actions and the cron: `rest` (its REST
    /// routes), `page` (page views, Ajax and form posts) and `admin` (the
    /// hs-admin screens of a signed in person) (SDK 0.9).
    pub post_writes: BTreeSet<String>,
    /// `[http] hosts`: the hosts it sends requests to, redirects included.
    pub hosts: BTreeSet<String>,
    /// `[http] dynamic`: the site's owner may name more hosts than the
    /// manifest does, on the plugin's permissions screen or the command
    /// line, for an address the site's own users type (SDK 0.9).
    pub dynamic_hosts: bool,
    /// `[http] redirect_dynamic`: the site's owner may name more hosts than
    /// the manifest for the extension to send a visitor to (SDK 0.10).
    pub dynamic_redirects: bool,
    /// `[http] redirect_hosts`: the hosts it may send a visitor to, exact
    /// names or `*.` patterns of [`host_pattern`], over HTTPS only (SDK
    /// 0.10, ADR 0034).
    pub redirect_hosts: BTreeSet<String>,
    /// `[assets] remote_hosts`: the sites whose scripts and styles it may
    /// load on its visitors' pages, exact names or `*.` patterns, over
    /// HTTPS only (SDK 0.10, ADR 0040).
    pub remote_hosts: BTreeSet<String>,
    /// `[assets] remote_admin_hosts`: the same for hs-admin's screens, an
    /// item of its own as such code runs with an administrator's session.
    pub remote_admin_hosts: BTreeSet<String>,
    /// `[hooks] schedules`: the cron recurrences it adds to
    /// `wp_get_schedules()`, each `<name>=<seconds>` (SDK 0.9).
    pub schedules: BTreeSet<String>,
    /// `[hooks] background`: its cron events run in the background
    /// envelope of [`crate::limits::BACKGROUND`] (SDK 0.9).
    pub background: bool,
    /// Named form, Ajax and REST handlers with a longer checked call (ADR 0022).
    pub long_calls: BTreeSet<String>,
    /// `[request] client`: the client's address, user agent and referer,
    /// which are personal data; the site's host and HTTPS come with it (SDK 0.6).
    pub client: bool,
    /// `[init] reads`: in `init`, reads of the transients it names and
    /// `SELECT`s of its own tables, as a plugin registers what its own
    /// stored rows describe (WooCommerce's attribute taxonomies).
    pub init_reads: bool,
    /// `[rest] api_keys`: WooCommerce's REST API keys, kept in the table
    /// `woocommerce_api_keys` it owns, are checked by the host and their
    /// user acts in WooCommerce's namespaces (SDK 0.9).
    pub api_keys: bool,
    /// `[users] profiles`: what an author archive shows of a user, personal
    /// data: the display name, nicename, URL and published posts (SDK 0.6).
    pub profiles: bool,
    /// `[users] logins`: the names users sign in with, beside `profiles`.
    pub logins: bool,
    /// `[users] queries`: any user listed and searched, beside `profiles`,
    /// while the person acting may list users (SDK 0.9).
    pub user_queries: bool,
    /// `[users] served` (SDK 0.10): `role:capability` pairs, both its own.
    /// Who holds the capability is shown the users whose one role that is.
    pub served_users: BTreeSet<String>,
    /// `[users] own_email`: the address of the user who is signed in, in
    /// `wp_get_current_user()` (SDK 0.10).
    pub own_email: bool,
    /// `[users] capabilities`: whether any user may do something, which is
    /// private to the user (SDK 0.9): `user_can()` for a user other than
    /// the current one.
    pub capabilities_of_users: bool,
    /// `[users] meta`: the user meta keys of its own it reads, a name or a
    /// prefix ending in `*`, of the users `profiles` would show.
    pub user_meta: BTreeSet<String>,
    /// `[users] write`: the profile fields it writes with `wp_update_user()`,
    /// each one of [`USER_FIELDS`] (SDK 0.9).
    pub user_writes: BTreeSet<String>,
    /// `[users] login_write`: it changes the names users sign in with.
    pub login_write: bool,
    /// `[users] create`: the roles it creates accounts with, each one of
    /// `[roles] names` or `subscriber` (SDK 0.9).
    pub user_creates: BTreeSet<String>,
    /// `[users] customers`: the roles whose users a person who may edit users
    /// gives a new email address or password through it, each one of `[roles]
    /// names` or `subscriber` and held alone (SDK 0.10).
    pub customers: BTreeSet<String>,
    /// `[users] delete_customers`: the roles whose users a person who may
    /// delete users deletes through it, named and held as in `customers`.
    pub delete_customers: BTreeSet<String>,
    /// `[users] own`: the fields the logged in user changes of their own
    /// account through it, each one of [`OWN_FIELDS`].
    pub own_writes: BTreeSet<String>,
    /// `[users] sign_in`: it signs a user in with their password.
    pub sign_in: bool,
    /// `[users] sessions`: it starts a session without a password, for an
    /// account it created in the same request or the logged in user.
    pub sessions: bool,
    /// `[users] log_out`: it logs the current user out.
    pub log_out: bool,
    /// `[capabilities] hash_schemes`: its own `wp_hash()` schemes, never
    /// those of the login cookies and the nonces (SDK 0.6).
    pub hash_schemes: BTreeSet<String>,
    /// `[capabilities] image_sizes`: the image sizes it adds with
    /// `add_image_size()` (SDK 0.8).
    pub image_sizes: BTreeSet<String>,
    /// `[widgets] registers`: the `id_base` of each widget it registers with
    /// `register_widget()` (SDK 0.9).
    pub widgets: BTreeSet<String>,
    /// `[post_statuses] registers`: the names of the post statuses it
    /// registers with `register_post_status()` (SDK 0.9).
    pub post_statuses: BTreeSet<String>,
    /// `[templates] own`: the template files of its package the template
    /// loader may include in place of the theme's (SDK 0.9).
    pub templates: BTreeSet<String>,
    /// `[templates] pages`: the options of its own that hold the ID of a
    /// page whose template it may take over, once the administrator has
    /// approved the page the option holds (SDK 0.9).
    pub template_pages: BTreeSet<String>,
    /// The page the administrator approved for each of `template_pages`,
    /// as `grants.txt` keeps it beside the approval; `0` for an approval
    /// that named none. Never read from a manifest.
    pub page_ids: BTreeMap<String, u64>,
    /// `[templates] theme_part`: its templates include the theme's header
    /// and footer, so its page carries the theme's chrome (SDK 0.9).
    pub theme_part: bool,
    /// `[capabilities] render_blocks`: its blocks have their inner blocks
    /// and block markup of its own rendered for them (SDK 0.10).
    pub render_blocks: bool,
    /// `[capabilities] block_templates`: the slugs of the block templates
    /// it registers with `register_block_template()` (SDK 0.9).
    pub block_templates: BTreeSet<String>,
    /// `[capabilities] block_template_parts`: the slugs of the template
    /// parts it registers with `block_templates::register_part` (SDK 0.9).
    pub block_template_parts: BTreeSet<String>,
    /// `[database]`: the tables it owns, reads and writes (SDK 0.7).
    pub database: Tables,
    /// `[options] read`: options it only reads, never writes (SDK 0.8).
    pub read_options: BTreeSet<String>,
    /// `[request] cookies`: the cookies it reads, a name or a prefix ending
    /// in `*`, never WordPress's own (SDK 0.8).
    pub cookies: BTreeSet<String>,
    /// `[constants] read`: the constants it reads, never a secret.
    pub constants: BTreeSet<String>,
    /// `[capabilities] images`: the image editor (`images`), over the
    /// attachments its user may see and the files `[uploads]` grants.
    pub images: bool,
    /// `[comments] types`: the comment types it inserts comments of, never
    /// the types core keeps apart (`note`, `reaction`).
    pub comment_types: BTreeSet<String>,
    /// `[comments] client`: the commenter's IP address, which the comment
    /// filters and flood checks are given
    /// only under this grant, as the request's own client grant is (SDK
    /// 0.10, ADR 0034).
    pub comment_client: bool,
    /// `[comments] display`: the comments and the comment form of the post
    /// a page shows, which its templates print (SDK 0.10).
    pub comment_display: bool,
    /// `[comments] status`: the status of a comment the acting user may
    /// moderate, `comments.set-status` (SDK 0.10, ADR 0034).
    pub comment_status: bool,
    /// `[comments] delete`: the comments of its `types` the acting user may
    /// edit, `comments.delete` (SDK 0.10).
    pub comment_delete: bool,
    /// `[uploads] files`: files it places in the uploads folder, as paths
    /// within it.
    pub upload_files: BTreeSet<String>,
    /// `[uploads] folders`: folders of its own in the uploads folder, which
    /// it makes, keeps from the web and places files in.
    pub upload_folders: BTreeSet<String>,
    /// `[capabilities] serve_folders`: folders of the uploads folder whose
    /// files it sends as its answers, one step, never a folder of core's
    /// (SDK 0.9).
    pub serve_folders: BTreeSet<String>,
    /// `[uploads] handle`: whose files of the request it keeps in the
    /// uploads folder, as `wp_handle_upload()` and `media_handle_upload()`
    /// do (SDK 0.9): `users` for those of signed in users who may upload
    /// files, `visitors` for anyone's.
    pub upload_handle: BTreeSet<String>,
    /// `[uploads] sideload`: files made of bytes the extension gives,
    /// kept in its own folders as an upload is (SDK 0.10).
    pub upload_sideload: bool,
    /// `[uploads] contents`: the bytes of the files people upload, while
    /// its `wp_handle_upload` callback runs (SDK 0.10).
    pub upload_contents: bool,
    /// `[uploads] write`: the types of files it writes and deletes in its
    /// own upload folders, for the web to read (SDK 0.10): a name of
    /// [`PUBLIC_TYPES`].
    pub upload_write: BTreeSet<String>,
    /// `[request] set_cookies`: the cookies it sets and clears, named the
    /// same way (SDK 0.9).
    pub set_cookies: BTreeSet<String>,
    /// `[request] script_cookies`: those of them a page's scripts may read;
    /// every other is sent `HttpOnly`.
    pub script_cookies: BTreeSet<String>,
    /// `[headers] read`: the request headers it reads in REST requests,
    /// never a credential, a cookie or the client's address (SDK 0.9).
    pub read_headers: BTreeSet<String>,
    /// `[headers] range`: it reads the `Range` header of any request, a page
    /// or an admin request too (SDK 0.10).
    pub range: bool,
    /// `[headers] send`: the response headers it sends, never a cookie, a
    /// security policy or one that frames the answer (SDK 0.9).
    pub send_headers: BTreeSet<String>,
    /// `[rest] own_nonce`: its REST namespaces whose routes keep the logged
    /// in user on its own nonce, sent as the `Nonce` header, as they would on
    /// `X-WP-Nonce` (SDK 0.9).
    pub own_nonce: BTreeSet<String>,
    /// `[rest] nonce_action`: that nonce's action, never `wp_rest`; part of
    /// the `own_nonce` items, not one of its own.
    pub nonce_action: Option<String>,
    /// `[capabilities] guest_nonces`: the beginnings of its nonce actions a
    /// visitor's nonces of are made for the session it names in place of
    /// user 0, as a `nonce_user_logged_out` filter answers (SDK 0.9).
    pub guest_nonces: BTreeSet<String>,
    /// `[capabilities] salt_hmac`: its tokens signed with the `auth` salt
    /// behind an `@`, the salt never read (SDK 0.9).
    pub salt_hmac: bool,
    /// `[admin] dashboard_widgets`: the ids of the dashboard widgets it adds
    /// (SDK 0.9), never one of core's.
    pub dashboard_widgets: BTreeSet<String>,
    /// `[admin] meta_boxes`: the post types whose editor shows its meta
    /// boxes, one item each (SDK 0.10, ADR 0041).
    pub meta_boxes: BTreeSet<String>,
    /// `[admin] bar_nodes`: the ids of the admin bar items it adds (SDK 0.9),
    /// never one of core's.
    pub bar_nodes: BTreeSet<String>,
    /// `[admin] core_settings`: the core Settings screens it adds sections
    /// and fields to (SDK 0.9), `permalink` alone.
    pub core_settings: BTreeSet<String>,
    /// `[admin] hidden_items`: the entries of core's menus it takes out of
    /// the menu, each `<menu>/<entry>` (SDK 0.10).
    pub hidden_items: BTreeSet<String>,
    /// `[admin] scripts`: its own scripts, inline scripts, script modules
    /// and script translations on hs-admin screens, and its markup there as
    /// it prints it (SDK 0.10, ADR 0032's 2026-12-31 amendment). Without it
    /// those calls are refused there and its markup passes the admin's kses
    /// list ([`crate::Site::admin_markup`]). An extension of an earlier SDK
    /// always has it ([`crate::decisions::effective`]).
    pub admin_scripts: bool,
    /// The plugin file it stands in for, `replaces`, which
    /// `plugin_basename()` answers (SDK 0.8); none for a theme.
    pub plugin_file: Option<String>,
}

/// The dashboard widgets WordPress registers, whose ids no extension takes.
pub(crate) const CORE_WIDGETS: [&str; 12] = [
    "dashboard_right_now",
    "network_dashboard_right_now",
    "dashboard_activity",
    "dashboard_quick_press",
    "dashboard_primary",
    "dashboard_secondary",
    "dashboard_site_health",
    "dashboard_recent_comments",
    "dashboard_recent_drafts",
    "dashboard_incoming_links",
    "dashboard_plugins",
    "dashboard_browser_nag",
];

/// The admin bar items core adds, which no extension takes the id of.
pub(crate) const CORE_BAR_NODES: [&str; 32] = [
    "root",
    "top-secondary",
    "menu-toggle",
    "hyscribe",
    "wp-logo",
    "site-name",
    "site-editor",
    "customize",
    "updates",
    "comments",
    "new-content",
    "edit",
    "view",
    "preview",
    "archive",
    "my-account",
    "user-actions",
    "user-info",
    "edit-profile",
    "logout",
    "search",
    "command-palette",
    "appearance",
    "dashboard",
    "themes",
    "widgets",
    "menus",
    "view-site",
    "new-post",
    "new-page",
    "new-media",
    "new-user",
];

/// The core Settings screens an extension adds sections and fields to.
pub(crate) const CORE_SETTINGS_SCREENS: [&str; 1] = ["permalink"];

/// What the grant of `[http] dynamic` says in words.
pub(crate) const DYNAMIC_HOSTS: &str =
    "the hosts the site's owner names, such as an address a user types";

/// What the grant of `[http] redirect_dynamic` says in words.
pub(crate) const DYNAMIC_REDIRECTS: &str =
    "the hosts the site's owner names, such as the one a shop keeps its downloads on";

/// What `[admin] scripts` gives, in words: the Permissions screen's, the
/// command line's and the note shown for an extension of an earlier SDK.
pub(crate) const ADMIN_SCRIPTS_WORDS: &str = "Run its own scripts on admin screens. They run as the person looking at the screen, so they can do anything that person can do on this site.";

/// Why a call that would put the extension's own script on an hs-admin
/// screen is refused.
pub(crate) const ADMIN_SCRIPTS_REFUSED: &str =
    "its own scripts on admin screens need [admin] scripts, which is not granted";

/// What the grant of `[comments] client` says in words.
pub(crate) const COMMENT_CLIENT: &str =
    "the commenter's IP address, in a new comment's filters and flood checks";

/// What the grant of `[capabilities] render_blocks` says in words.
pub(crate) const RENDER_BLOCKS: &str = "its blocks have the blocks inside them rendered once for each item they list, and block markup of their own, showing only posts the reader may see";

/// What the grant of `[comments] display` says in words.
pub(crate) const COMMENT_DISPLAY: &str = "prints a page's comments and its comment form, which holds the reader's own name, email address and website";

/// The types of file `uploads.put-file` writes, each an item of its own:
/// the extension of the name, never markup, a vector picture or code the
/// server runs.
pub const PUBLIC_TYPES: [&str; 6] = ["css", "js", "json", "txt", "csv", "map"];

/// The most files an extension keeps through `put-file` in all its folders.
pub const MAX_PUBLIC_FILES: usize = 256;
/// The most bytes an extension keeps through `put-file` in all its folders.
pub const MAX_PUBLIC_BYTES: u64 = 32 << 20;
/// The most bytes of one file `put-file` writes.
pub const MAX_PUBLIC_FILE: usize = 4 << 20;

/// What the grant of `[uploads] write` says in words, for `kind`.
pub(crate) fn public_words(kind: &str) -> String {
    match kind {
        "css" => "style sheets (.css) it makes, in its own upload folders, which the site's pages may load".into(),
        "js" => "scripts (.js) it makes, in its own upload folders, which the site's pages may load and run with the authority of the site: approve it only for an extension whose code and sources you trust".into(),
        "json" => "data files (.json) it makes, in its own upload folders, which anyone may read".into(),
        "txt" => "text files (.txt) it makes, in its own upload folders, which anyone may read".into(),
        "csv" => "tables (.csv) it makes, in its own upload folders, which anyone may read".into(),
        "map" => "source maps (.map) it makes, in its own upload folders, which anyone may read".into(),
        other => other.into(),
    }
}

/// What the grant of `[uploads] contents` says in words.
pub(crate) const UPLOAD_CONTENTS: &str = "reads the contents of the files people upload, whoever sends them, while wp_handle_upload runs: private photos and documents among them. It cannot change them";

/// What the grant of `[uploads] sideload` says in words.
pub(crate) const SIDELOAD: &str = "writes files of bytes it holds (a download, a generated picture) into its own upload folders, kept only as an upload of that kind would be: by what the bytes are, never a page, a script or a type that runs. In a request, only for a user who may upload files, unless it also keeps the files visitors send";

/// What the grant of `[comments] status` says in words.
pub(crate) const COMMENT_STATUS: &str =
    "approves, holds, spams or trashes comments the signed in user may moderate";

/// What the grant of `[comments] delete` says in words.
pub(crate) const COMMENT_DELETE: &str = "trashes and deletes comments of the types it inserts that the signed in user may edit, never the site's ordinary comments";

/// What the grant of `[hooks] background` says in words.
pub(crate) const BACKGROUND_WORDS: &str =
    "up to 30 seconds a cron event, where a page takes at most 2";

/// The recurrences WordPress's `wp_get_schedules()` has of its own, which
/// no extension names.
pub(crate) const CORE_SCHEDULES: [&str; 4] = ["hourly", "twicedaily", "daily", "weekly"];

/// The most recurrences one extension adds.
pub(crate) const MAX_SCHEDULES: usize = 8;

/// The shortest and longest interval a recurrence may have, in seconds.
pub(crate) const INTERVALS: std::ops::RangeInclusive<i64> = 60..=604_800;

/// The most events of its hooks an extension has waiting in the `cron`
/// option, which one row holds for them all.
pub const MAX_PENDING_EVENTS: usize = 256;

/// The recurrence `entry`, `<name>=<seconds>`: a lowercase name of letters,
/// digits and `_`, at most 64, and an interval within [`INTERVALS`].
pub fn recurrence(entry: &str) -> Option<(String, i64)> {
    let (name, seconds) = entry.split_once('=')?;
    let named = (1..=64).contains(&name.len())
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_');
    let plain = !seconds.starts_with('0') && seconds.bytes().all(|b| b.is_ascii_digit());
    let seconds: i64 = seconds.parse().ok().filter(|_| plain)?;
    (named && INTERVALS.contains(&seconds)).then(|| (name.to_owned(), seconds))
}

/// Whether `host` is a name a site's owner may approve: lowercase letters,
/// digits and `-` in labels joined by `.`, at most 253 bytes. An address
/// literal is a name of digits and dots, which the outbound client's rules
/// (ADR 0019) refuse where they are not public.
pub fn host_name(host: &str) -> bool {
    let label = |label: &str| {
        (1..=63).contains(&label.len())
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    };
    host.len() <= 253 && host.split('.').all(label)
}

/// Domains many strangers hold a name under, which a host pattern never
/// covers: a `*.` over one would reach every tenant. A short list kept by
/// hand beside the rule that any second level name under a two letter
/// country code that is one of [`SECOND_LEVEL`] is a suffix (ADR 0034).
const SHARED_DOMAINS: &[&str] = &[
    "github.io",
    "gitlab.io",
    "herokuapp.com",
    "appspot.com",
    "cloudfront.net",
    "amazonaws.com",
    "azurewebsites.net",
    "blogspot.com",
    "wordpress.com",
    "wixsite.com",
    "netlify.app",
    "vercel.app",
    "pages.dev",
    "workers.dev",
    "web.app",
    "firebaseapp.com",
    "ngrok.io",
    "onrender.com",
    "fly.dev",
    "glitch.me",
    "repl.co",
    "myshopify.com",
    "weebly.com",
    "squarespace.com",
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
    "akamaihd.net",
    "akamaized.net",
    "aliyuncs.com",
    "amplifyapp.com",
    "awsapprunner.com",
    "azurestaticapps.net",
    "b-cdn.net",
    "backblazeb2.com",
    "bitbucket.io",
    "br.com",
    "carrd.co",
    "cdn77.org",
    "cloudapp.azure.com",
    "cloudapp.net",
    "cloudwaysapps.com",
    "cn.com",
    "co.com",
    "codeberg.page",
    "ddns.net",
    "de.com",
    "deno.dev",
    "duckdns.org",
    "elasticbeanstalk.com",
    "eu.com",
    "eu.org",
    "fastly.net",
    "framer.app",
    "framer.website",
    "gitbook.io",
    "githubusercontent.com",
    "hf.space",
    "jpn.com",
    "js.org",
    "kinsta.cloud",
    "kxcdn.com",
    "linodeobjects.com",
    "myqcloud.com",
    "neocities.org",
    "ngrok.app",
    "ngrok.dev",
    "nip.io",
    "notion.site",
    "ondigitalocean.app",
    "pantheonsite.io",
    "pythonanywhere.com",
    "railway.app",
    "readthedocs.io",
    "replit.app",
    "replit.dev",
    "ru.com",
    "sa.com",
    "sslip.io",
    "streamlit.app",
    "supabase.co",
    "trafficmanager.net",
    "uk.com",
    "us.com",
    "us.org",
    "vultrobjects.com",
    "wasabisys.com",
    "webflow.io",
    "wixstudio.com",
    "wpcomstaging.com",
    "wpengine.com",
    "za.com",
];

/// The second level names a country code's registry hands out to anyone.
const SECOND_LEVEL: [&str; 21] = [
    "co", "com", "net", "org", "gov", "edu", "ac", "or", "ne", "go", "me", "ltd", "plc", "sch",
    "mil", "gob", "gouv", "gen", "firm", "ind", "nic",
];

/// The domain `entry` of `[http] hosts` covers when it is a pattern: `*.`
/// and a domain of at least two labels that is no public suffix, the star
/// standing for exactly one label. None for an exact name or any other use
/// of `*`.
pub fn host_pattern(entry: &str) -> Option<&str> {
    let domain = entry.strip_prefix("*.")?;
    let labels: Vec<&str> = domain.split('.').collect();
    let country = |label: &str| label.len() == 2;
    let suffix =
        matches!(&labels[..], [kind, code] if country(code) && SECOND_LEVEL.contains(kind));
    let shared = SHARED_DOMAINS.iter().any(|shared| {
        domain == *shared
            || domain
                .strip_suffix(shared)
                .is_some_and(|rest| rest.ends_with('.'))
    });
    (labels.len() >= 2 && host_name(domain) && !suffix && !shared).then_some(domain)
}

/// Whether the name `entry` of `[http] redirect_hosts` is one a site's
/// owner may approve: a pattern, or a name of two labels or more that is no
/// address (a name of digits and dots is one the browser reads as an
/// address, whatever the checks of the outbound client say).
fn redirect_entry(entry: &str) -> bool {
    host_pattern(entry).is_some() || redirect_name(entry)
}

/// Whether `host` is a name of two labels or more that a browser does not
/// read as an address: a name whose last label is all digits, or `0x` and
/// hex digits, is one (`1.2.3.4`, `1.2.3.0x4`, `a.123`).
pub(crate) fn redirect_name(host: &str) -> bool {
    let last = host.rsplit('.').next().unwrap_or_default();
    let number = !last.is_empty() && last.bytes().all(|b| b.is_ascii_digit());
    let hex = last
        .strip_prefix("0x")
        .is_some_and(|digits| digits.bytes().all(|b| b.is_ascii_hexdigit()));
    host_name(host) && host.contains('.') && !number && !hex
}

/// Whether `url` is an `https://` one of a host in `hosts`, as a browser
/// reads it: see [`Grants::redirects_to`].
fn is_https_of(hosts: &BTreeSet<String>, url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    let plain = |b: u8| (0x21..0x7f).contains(&b) && b != b'\\';
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let host = authority.to_ascii_lowercase();
    url.bytes().all(plain)
        && redirect_name(&host)
        && hosts.iter().any(|granted| host_matches(granted, &host))
}

/// Whether `host` is `entry`, or one label under the pattern `entry`.
fn host_matches(entry: &str, host: &str) -> bool {
    entry.eq_ignore_ascii_case(host) || under(entry, host)
}

/// Whether `host` is one label under the domain of the pattern `entry`:
/// `a.api.example` is under `*.api.example`, `a.b.api.example` and
/// `api.example` are not.
fn under(entry: &str, host: &str) -> bool {
    let Some(domain) = host_pattern(entry) else {
        return false;
    };
    let one = host
        .strip_suffix(domain)
        .and_then(|head| head.strip_suffix('.'));
    one.is_some_and(|label| !label.is_empty() && !label.contains('.'))
}

/// The options an extension reads without a grant: what a visitor can read
/// from any page of the site (`get_bloginfo()`, the feeds, the date and time
/// formats), and since SDK 0.8 the settings every page shows a visitor:
/// the charset and language in its head, `blog_public` in `robots`, the
/// permalinks in its URLs, its paging, its front page and its theme's files. `admin_email` (the owner's address)
/// and `disallowed_keys` (the owner's moderation list) are not here: they
/// need the manifest's grant. A write needs it always.
const OPEN_OPTIONS: [&str; 24] = [
    "blogname",
    "blogdescription",
    "home",
    "siteurl",
    "html_type",
    "timezone_string",
    "gmt_offset",
    "date_format",
    "time_format",
    "start_of_week",
    "show_avatars",
    "blog_charset",
    "blog_public",
    "WPLANG",
    "permalink_structure",
    "category_base",
    "tag_base",
    "posts_per_page",
    "posts_per_rss",
    "show_on_front",
    "page_on_front",
    "page_for_posts",
    "template",
    "stylesheet",
];

/// The beginnings of WordPress's own cookies and HyScribe's: the login
/// cookies, the settings, the passwords' and a commenter's details.
const CORE_COOKIES: [&str; 8] = [
    "wordpress",
    "wp-settings",
    "wp-postpass",
    "wp-resetpass",
    "wp-saving-post",
    "wp_lang",
    "comment_author",
    "hyscribe",
];

/// Request headers no extension reads: credentials, cookies and who the
/// client is, by a part of the name, then by the whole name.
const HIDDEN_PARTS: [&str; 8] = [
    "authorization",
    "cookie",
    "forward",
    "client-ip",
    "connecting-ip",
    "real-ip",
    "proxy-",
    "remote-",
];
const HIDDEN: [&str; 5] = ["host", "referer", "user-agent", "via", "x-wp-nonce"];

/// Response headers no extension sends by name: those that frame, encode or
/// type the answer, move it, set a cookie or a security policy, or that only
/// a server or CDN in front reads; by the name's beginning, then whole.
const KEPT_PREFIXES: [&str; 15] = [
    "access-control-",
    "cf-",
    "content-security-policy",
    "cross-origin-",
    "proxy-",
    "public-key-pins",
    "sec-",
    "set-cookie",
    "surrogate-",
    "x-accel-",
    "x-content-security-policy",
    "x-forwarded-",
    "x-litespeed-",
    "x-sendfile",
    "x-webkit-csp",
];
const KEPT: [&str; 44] = [
    "age",
    "alt-svc",
    "authentication-info",
    "clear-site-data",
    "connection",
    "content-encoding",
    "content-length",
    "content-location",
    "content-range",
    "content-type",
    "date",
    "document-policy",
    "expect-ct",
    "feature-policy",
    "host",
    "integrity-policy",
    "keep-alive",
    "link",
    "location",
    "nel",
    "no-vary-search",
    "origin-agent-cluster",
    "permissions-policy",
    "refresh",
    "report-to",
    "reporting-endpoints",
    "server",
    "service-worker-allowed",
    "sourcemap",
    "speculation-rules",
    "status",
    "strict-transport-security",
    "te",
    "trailer",
    "transfer-encoding",
    "upgrade",
    "use-as-dictionary",
    "www-authenticate",
    "x-content-type-options",
    "x-frame-options",
    "x-permitted-cross-domain-policies",
    "x-sourcemap",
    "x-wp-nonce",
    "x-xss-protection",
];

/// WordPress's own roles, which no extension removes or adds anew.
const CORE_ROLES: [&str; 5] = [
    "administrator",
    "editor",
    "author",
    "contributor",
    "subscriber",
];

/// WordPress's own capabilities: those its roles hold, then those core's
/// `user_has_cap` filters grant. The `level_*` ones are its own too.
const CORE_CAPABILITIES: [&str; 57] = [
    "switch_themes",
    "edit_themes",
    "activate_plugins",
    "edit_plugins",
    "edit_users",
    "edit_files",
    "manage_options",
    "moderate_comments",
    "manage_categories",
    "manage_links",
    "upload_files",
    "import",
    "unfiltered_html",
    "edit_posts",
    "edit_others_posts",
    "edit_published_posts",
    "publish_posts",
    "edit_pages",
    "read",
    "edit_others_pages",
    "edit_published_pages",
    "publish_pages",
    "delete_pages",
    "delete_others_pages",
    "delete_published_pages",
    "delete_posts",
    "delete_others_posts",
    "delete_published_posts",
    "delete_private_posts",
    "edit_private_posts",
    "read_private_posts",
    "delete_private_pages",
    "edit_private_pages",
    "read_private_pages",
    "delete_users",
    "create_users",
    "unfiltered_upload",
    "edit_dashboard",
    "update_plugins",
    "delete_plugins",
    "install_plugins",
    "update_themes",
    "install_themes",
    "update_core",
    "list_users",
    "remove_users",
    "promote_users",
    "edit_theme_options",
    "delete_themes",
    "export",
    "install_languages",
    "resume_plugins",
    "resume_themes",
    "view_site_health_checks",
    "exist",
    "do_not_allow",
    "customize",
];

/// The core capabilities an extension may give the roles it adds: they
/// only read, and write or manage nothing.
pub const ROLE_ALLOWLIST: [&str; 2] = ["read", "view_site_health_checks"];

/// The most of WordPress's capabilities `[roles] core_capabilities` may
/// give the roles an extension adds: the editor's without `unfiltered_html`,
/// with `level_8`, `level_9`, `list_users`, `edit_theme_options`, `import`
/// and `export`. Three reach past content. `edit_theme_options` changes
/// menus and widgets, and in a block theme opens the Site Editor, which
/// writes the templates every page shows. `level_8` and `level_9` rank a role
/// above an editor for plugins that test user levels. `list_users` only
/// reads the users list. None creates, edits or promotes a user, installs or
/// edits plugins or themes, reaches options or code, or lets markup past
/// kses.
pub const ROLE_CEILING: [&str; 39] = [
    "read",
    "moderate_comments",
    "manage_categories",
    "manage_links",
    "upload_files",
    "edit_posts",
    "edit_others_posts",
    "edit_published_posts",
    "publish_posts",
    "delete_posts",
    "delete_others_posts",
    "delete_published_posts",
    "delete_private_posts",
    "edit_private_posts",
    "read_private_posts",
    "edit_pages",
    "edit_others_pages",
    "edit_published_pages",
    "publish_pages",
    "delete_pages",
    "delete_others_pages",
    "delete_published_pages",
    "delete_private_pages",
    "edit_private_pages",
    "read_private_pages",
    "list_users",
    "edit_theme_options",
    "import",
    "export",
    "level_0",
    "level_1",
    "level_2",
    "level_3",
    "level_4",
    "level_5",
    "level_6",
    "level_7",
    "level_8",
    "level_9",
];

/// What a few of [`ROLE_CEILING`]'s capabilities reach beyond content, as
/// the Plugins screen says it.
const REACHING: [(&str, &str); 4] = [
    (
        "edit_theme_options",
        "edit_theme_options: changes menus and widgets, and in a block theme opens the Site Editor, which writes the templates every page shows",
    ),
    (
        "level_8",
        "level_8: ranks the role above an editor for plugins that test user levels",
    ),
    (
        "level_9",
        "level_9: ranks the role above an editor for plugins that test user levels",
    ),
    ("list_users", "list_users: reads the list of users"),
];

/// What `cap` of [`ROLE_CEILING`] reaches beyond content, in words that
/// begin with its name; none for one that stays within content.
pub(crate) fn reaching(cap: &str) -> Option<&'static str> {
    REACHING
        .iter()
        .find(|(name, _)| *name == cap)
        .map(|(_, what)| *what)
}

/// The profile fields `[users] write` may name: those `wp_update_user()`
/// sanitizes and stores as a column of `wp_users` or as user meta. Never
/// the address, the password, the login or the roles.
pub const USER_FIELDS: [&str; 7] = [
    "display_name",
    "user_nicename",
    "user_url",
    "first_name",
    "last_name",
    "nickname",
    "description",
];

/// The fields of a user no extension writes through `wp_update_user()`:
/// what signs them in, reaches them or decides what they may do.
const KEPT_USER_FIELDS: [&str; 5] = ["user_email", "user_pass", "user_login", "role", "roles"];

/// The fields `[users] own` may name: what a shop's account page changes,
/// the address and the password among them, of the logged in user alone.
pub const OWN_FIELDS: [&str; 5] = [
    "first_name",
    "last_name",
    "display_name",
    "user_email",
    "user_pass",
];

/// The one role of WordPress's own `[users] create` may name.
const LEAST_ROLE: &str = "subscriber";

/// What `[users] logins` gives, as the screens say it.
pub(crate) const LOGINS: &str = "sign in names and registration dates";

/// What `[users] login_write` gives, as the screens say it.
pub(crate) const LOGIN_WRITE: &str =
    "changes the names users sign in with, which signs them out everywhere";

/// The longest `id_base` of a widget.
pub const MAX_WIDGET_BASE: usize = 64;

/// The most post statuses an extension registers.
pub const MAX_POST_STATUSES: usize = 16;

/// The statuses core registers or reserves, which no extension registers:
/// `register_post_status()` would replace a core status of the name.
const CORE_STATUSES: [&str; 14] = [
    "publish",
    "future",
    "draft",
    "pending",
    "private",
    "trash",
    "auto-draft",
    "inherit",
    "request-pending",
    "request-confirmed",
    "request-failed",
    "request-completed",
    "new",
    "any",
];

/// Whether `name` is a status an extension may register: what
/// `sanitize_key()` leaves, at most the 20 bytes of `post_status`, and not
/// core's.
pub(crate) fn post_status_name(name: &str) -> bool {
    (1..=20).contains(&name.len())
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
        && !CORE_STATUSES.contains(&name)
}

/// Whether `name` is a widget's `id_base`: lowercase letters, digits, `_`
/// and `-`.
pub(crate) fn widget_base(name: &str) -> bool {
    (1..=MAX_WIDGET_BASE).contains(&name.len())
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
}

/// Whether `file` is a PHP template file inside the package.
pub(crate) fn template_file(file: &str) -> bool {
    relative(file) && file.ends_with(".php")
}

/// What `[users] queries` gives, as the screens say it: the addresses too
/// where the manifest asks for `[database] personal`.
pub(crate) fn user_queries_words(personal: bool) -> String {
    let emails = if personal { ", email addresses" } else { "" };
    format!(
        "lists and searches every user, customers included, with their roles{emails} and when they registered, while the person acting may list users"
    )
}

/// What `[users] own_email` gives, as the screens say it.
pub(crate) const OWN_EMAIL: &str =
    "reads the email address of the person signed in, as they use the site, never another's";

/// What the pair `pair` of `[users] served` gives, as the screens say it.
pub(crate) fn served_words(pair: &str, personal: bool) -> String {
    let (role, capability) = pair.split_once(':').unwrap_or((pair, ""));
    let emails = if personal { ", email addresses" } else { "" };
    format!(
        "shows whoever holds {capability} the users whose only role is {role}, with their profiles{emails} and the user meta it reads, without the right to list users"
    )
}

/// What `[users] sign_in`, `sessions` and `log_out` give, as the screens
/// say it.
pub(crate) const SIGN_IN: &str = "checks a user's password and signs them in";
pub(crate) const SESSIONS: &str =
    "signs in, without a password, an account it has just created or the current user again";
pub(crate) const LOG_OUT: &str = "ends the current user's session";

/// What `[headers] range` gives.
pub(crate) const RANGE: &str =
    "reads from a request's Range header which part of a file the browser asks for, on any page";

/// The WordPress post types `[capabilities] core_posts` may name.
const CORE_POSTS: [&str; 1] = ["page"];

/// Post types no extension inserts for a person, whatever the manifest
/// names: those that hold files, menus, templates, the site's own settings
/// or other people's requests.
pub(crate) const OTHER_POSTS_REFUSED: [&str; 14] = [
    "attachment",
    "revision",
    "nav_menu_item",
    "wp_template",
    "wp_template_part",
    "wp_global_styles",
    "wp_navigation",
    "wp_block",
    "wp_font_family",
    "wp_font_face",
    "customize_changeset",
    "oembed_cache",
    "user_request",
    "auto-draft",
];

/// What an approved `[capabilities] other_posts` type lets the extension
/// do, in words for the Permissions screen: it reads the posts the person
/// using it may edit, and writes new ones only as that person could.
pub(crate) fn other_posts_words(post_type: &str) -> String {
    format!(
        "{post_type}: reads the {post_type} posts the person using it may edit, with their custom fields, and creates new {post_type} posts as that person could (their permission to create, publish and assign authors and terms, their HTML filtering), in a request they make; never for a visitor or in the background"
    )
}

/// What an approved `[capabilities] change_posts` type lets the extension
/// do, in words for the Permissions screen.
pub(crate) fn change_posts_words(post_type: &str) -> String {
    format!(
        "{post_type}: updates, trashes, restores and deletes for good the {post_type} posts the person using it may edit or delete, in any request they make; never for a visitor or in the background"
    )
}

/// What an approved `[taxonomies] assign` taxonomy lets the extension do,
/// in words for the Permissions screen.
pub(crate) fn assign_words(taxonomy: &str) -> String {
    format!(
        "{taxonomy}: gives its terms to the posts it writes for the person using it, where that person may assign them, and creates a tag that is not there yet, as the editor does"
    )
}

/// The taxonomies `[taxonomies] assign` never names: categories and tags
/// come with `other_posts`, the rest hold menus, themes and formats.
const ASSIGN_REFUSED: [&str; 8] = [
    "category",
    "post_tag",
    "post_format",
    "nav_menu",
    "link_category",
    "wp_theme",
    "wp_template_part_area",
    "wp_pattern_category",
];

/// The most wildcards of `[taxonomies] write`, and the length of the name
/// before each one's `*`.
const MOST_TAXONOMY_WILDCARDS: usize = 4;
const WILDCARD_PREFIX: std::ops::RangeInclusive<usize> = 3..=16;

/// Whether `entry` is a wildcard of `[taxonomies] write`.
pub(crate) fn taxonomy_wildcard(entry: &str) -> bool {
    entry.contains('*')
}

/// Whether `entry` is a wildcard `name` is under.
fn under_wildcard(entry: &str, name: &str) -> bool {
    let prefix = entry.strip_suffix('*');
    prefix.is_some_and(|prefix| name.len() > prefix.len() && name.starts_with(prefix))
}

/// What an approved wildcard of `[taxonomies] write` lets the extension do,
/// in words for the Permissions screen.
pub(crate) fn wildcard_words(entry: &str) -> String {
    format!("{entry}: every taxonomy whose name starts so, made as the site needs them")
}

/// The most taxonomies `[taxonomies] assign` names.
const MOST_ASSIGNED: usize = 32;

/// The most post types `[capabilities] other_posts` names.
const MOST_OTHER_POSTS: usize = 16;

/// What `[uploads] handle` may name: whose files of a request it keeps.
const UPLOAD_HANDLERS: [&str; 2] = ["users", "visitors"];

/// What `[capabilities] post_writes` may name: the requests an extension's
/// post writes are served in.
const POST_WRITES: [&str; 3] = ["rest", "page", "admin"];

/// What the approval screen says of a name of `[capabilities] post_writes`.
pub(crate) fn post_writes_words(name: &str) -> &'static str {
    match name {
        "rest" => "its REST routes, a visitor's requests too",
        "page" => "page views, Ajax requests and form posts, a visitor's too",
        _ => "hs-admin screens, for the person signed in",
    }
}

/// Whether `cap` is one of WordPress's own capabilities.
pub(crate) fn core_capability(cap: &str) -> bool {
    CORE_CAPABILITIES.contains(&cap) || cap.starts_with("level_")
}

/// The table WooCommerce keeps its REST API keys in, without the prefix.
pub(crate) const API_KEYS: &str = "woocommerce_api_keys";

/// What `[rest] api_keys` gives, in words.
pub(crate) const API_KEYS_WORDS: &str =
    "WooCommerce REST API keys: their user acts in the wc/ and wc- namespaces";

/// The hooks whose answer decides a check of a form's submission: an
/// extension's refusal there is refused on the server by `hyscribe plugin
/// grants <id> --refuse hooks.sensitive:<hook>`, so no manifest may require
/// one, or an extension that faults could not be turned off from the server.
pub(crate) const FORM_CHECKS: [&str; 6] = [
    "authenticate",
    "lostpassword_errors",
    "lostpassword_post",
    "pre_comment_on_post",
    "registration_errors",
    "wp_authenticate_user",
];

/// The hooks that change who is logged in, what they may do, what is
/// filtered, or that see passwords, keys or mail; that can answer a REST
/// request before its checks or replace what they, an upload's or a save's
/// let through; that send the editor elsewhere or choose the posts it lists;
/// or whose answer decides a check: a grant of their own.
const SENSITIVE: &[&str] = &[
    "allow_empty_comment",
    "comment_flood_filter",
    "comment_post_redirect",
    "duplicate_comment_id",
    "wp_is_comment_flood",
    "after_password_reset",
    "authenticate",
    "customize_changeset_save_data",
    "determine_current_user",
    "heartbeat_received",
    "login_form",
    "login_form_bottom",
    "login_form_middle",
    "login_form_top",
    "login_head",
    "login_enqueue_scripts",
    "login_errors",
    "login_footer",
    "login_message",
    "lostpassword_errors",
    "lostpassword_form",
    "lostpassword_post",
    "lostpassword_user_data",
    "map_meta_cap",
    "password_reset",
    "password_reset_expiration",
    "page_attributes_dropdown_pages_args",
    "post_password_required",
    "pre_wp_mail",
    "pre_comment_approved",
    "pre_comment_on_post",
    "preprocess_comment",
    "preview_post_link",
    "random_password",
    "redirect_post_location",
    "register_form",
    "script_loader_tag",
    "update_custom_css_data",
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
    "resetpass_form",
    "retrieve_password_key",
    "send_retrieve_password_email",
    "set_auth_cookie",
    "set_logged_in_cookie",
    "upload_mimes",
    "user_has_cap",
    "user_registration_email",
    "user_request_action_confirmed_message",
    "user_request_key_expiration",
    "wp_authenticate_user",
    "wp_check_filetype_and_ext",
    "wp_handle_upload",
    "wp_insert_attachment_data",
    "wp_insert_post_data",
    "wp_kses_allowed_html",
    "wp_kses_force_legacy_parser",
    "wp_link_query_args",
    "wp_login_failed",
    "wp_mail",
    "wp_mail_charset",
    "wp_mail_content_type",
    "wp_mail_failed",
    "wp_mail_from",
    "wp_mail_from_name",
    "wp_mail_succeeded",
    "wp_set_password",
    "wp_untrash_post_status",
    "wp_privacy_personal_data_erasers",
    "wp_privacy_personal_data_erasure_page",
    "wp_privacy_personal_data_export_page",
    "wp_privacy_personal_data_exporters",
];

/// The hooks made sensitive with an SDK, by name: an extension of an
/// earlier one may name them as plain, as its HyScribe took them
/// ([`Grants::made_sensitive`]).
const MADE_SENSITIVE: [(&str, &[&str]); 2] =
    [("0.9", &MADE_SENSITIVE_9), ("0.10", &MADE_SENSITIVE_10)];
const MADE_SENSITIVE_10: [&str; 35] = [
    "allow_empty_comment",
    "comment_flood_filter",
    "comment_post_redirect",
    "duplicate_comment_id",
    "wp_is_comment_flood",
    "customize_changeset_save_data",
    "login_enqueue_scripts",
    "login_errors",
    "login_form",
    "login_form_bottom",
    "login_form_middle",
    "login_form_top",
    "login_message",
    "lostpassword_form",
    "lostpassword_post",
    "page_attributes_dropdown_pages_args",
    "pre_comment_approved",
    "pre_comment_on_post",
    "preview_post_link",
    "redirect_post_location",
    "register_form",
    "resetpass_form",
    "script_loader_tag",
    "send_retrieve_password_email",
    "update_custom_css_data",
    "wp_authenticate_user",
    "wp_check_filetype_and_ext",
    "wp_insert_attachment_data",
    "wp_link_query_args",
    "wp_login_failed",
    "wp_untrash_post_status",
    "wp_privacy_personal_data_erasers",
    "wp_privacy_personal_data_erasure_page",
    "wp_privacy_personal_data_export_page",
    "wp_privacy_personal_data_exporters",
];
const MADE_SENSITIVE_9: [&str; 9] = [
    "heartbeat_received",
    "login_footer",
    "login_head",
    "preprocess_comment",
    "random_password",
    "set_auth_cookie",
    "set_logged_in_cookie",
    "user_registration_email",
    "user_request_action_confirmed_message",
];
/// The prefixes made sensitive with SDK 0.9.
const PREFIXES_MADE_SENSITIVE: [&str; 2] = ["option_page_capability_", "sanitize_option_"];

/// Sensitive hooks by prefix, and whether a name after it in the
/// extension's own options grant is not: the option filters,
/// `rest_pre_insert_{$post_type}`, which changes a save after its checks, and
/// `option_page_capability_{$option_page}`, which decides who saves a group
/// of settings, core's among them, and `admin_action_{$action}`, which acts
/// on a link before the screen it is under checks anything.
const PREFIXED: [(&str, bool); 7] = [
    ("pre_option_", true),
    ("option_", true),
    ("pre_update_option_", true),
    ("sanitize_option_", true),
    ("rest_pre_insert_", false),
    ("option_page_capability_", false),
    (crate::calls::ADMIN_ACTION, false),
];

/// What an `admin_action_{$action}` hook gives, in words.
pub(crate) fn admin_action_words(hook: &str) -> Option<String> {
    let action = hook.strip_prefix(crate::calls::ADMIN_ACTION)?;
    Some(format!(
        "{hook}: does its action {action} for a link or form of the admin, after its own check of who asks"
    ))
}

/// `wp_revisions_to_keep` and `wp_{$post_type}_revisions_to_keep`, whose
/// answer deletes a post's older revisions: sensitive since SDK 0.10.
fn deletes_revisions(hook: &str) -> bool {
    hook.starts_with("wp_") && hook.ends_with("_revisions_to_keep")
}

/// The ids of the Customizer settings core stores, whose
/// `customize_sanitize_{id}` filters answer what is stored.
const CUSTOMIZER_CORE: [&str; 25] = [
    "active_theme",
    "blogname",
    "blogdescription",
    "header_text",
    "site_icon",
    "custom_logo",
    "header_textcolor",
    "background_color",
    "header_video",
    "external_header_video",
    "header_image",
    "header_image_data",
    "background_image",
    "background_image_thumb",
    "background_preset",
    "background_position_x",
    "background_position_y",
    "background_size",
    "background_repeat",
    "background_attachment",
    "show_on_front",
    "page_on_front",
    "page_for_posts",
    "custom_css",
    // And of nav_menu_item[...], nav_menu_locations[...].
    "nav_menu",
];

/// The nonce actions `[rest] nonce_action` never names: core's REST nonce,
/// and `-1`, every action-less nonce's.
const CORE_NONCES: [&str; 2] = ["wp_rest", "-1"];

/// The host reserves both switching actions for its own links (ADR 0042).
pub(crate) fn switch_nonce(action: &str) -> bool {
    action.starts_with("switch_to_user_") || action.starts_with("switch_to_olduser_")
}

/// The first part of each REST namespace core serves routes under: on none
/// of them does `[rest] own_nonce` take the place of core's check.
const CORE_SPACES: [&str; 5] = [
    "wp",
    "oembed",
    "wp-abilities",
    "wp-block-editor",
    "wp-site-health",
];

/// How the Plugins screen heads `[rest] own_nonce`, `[capabilities]
/// guest_nonces` and says what `salt_hmac` does.
pub(crate) const OWN_NONCE: &str = "REST namespaces whose logged in user its own nonce keeps";
pub(crate) const GUEST_NONCES: &str = "Its nonces a visitor's session signs";
pub(crate) const SALT_HMAC: &str = "tokens signed with the site's auth salt, which it never reads";

/// `wp_salt()`'s own schemes: their hashes mint login cookies and nonces.
const CORE_SCHEMES: [&str; 4] = ["auth", "secure_auth", "logged_in", "nonce"];

/// The user meta of a public profile, which `[users] profiles` grants: the
/// biography and the contact methods Yoast SEO 28.9 adds (core adds none).
const PROFILE_META: [&str; 11] = [
    "description",
    "facebook",
    "instagram",
    "linkedin",
    "myspace",
    "pinterest",
    "soundcloud",
    "tumblr",
    "twitter",
    "wikipedia",
    "youtube",
];

/// The option names WordPress reads or writes by a literal name
/// (`reference/options/core-names.sh`), one per line.
const CORE_OPTIONS: &str = include_str!("grants/core-options.txt");

/// The names core builds for what it registers (`reference/options/built-names.php`).
const BUILT_OPTIONS: &str = include_str!("grants/built-options.txt");

/// Every option name of WordPress's own that is fixed, in lines.
fn core_names() -> impl Iterator<Item = &'static str> {
    CORE_OPTIONS.lines().chain(BUILT_OPTIONS.lines())
}

/// Families no prefix may reach: core builds their names from a key, an ID,
/// a theme or a taxonomy at run time, and `wp_` and HyScribe's own are reserved.
const RESERVED_OPTIONS: [&str; 12] = [
    "_transient_",
    "_site_transient_",
    "theme_mods_",
    "mods_",
    "default_term_",
    "new_user_",
    "plugins_delete_result_",
    "revision-upgrade-",
    "connectors_",
    "wp_",
    "hyscribe_",
    "_hyscribe",
];

/// The shortest prefix an options grant may end in `*`.
const SHORTEST_PREFIX: usize = 4;

/// Whether `name` is an option of WordPress's or HyScribe's own, compared
/// without case, as the option names' collation compares them.
fn core_option(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    RESERVED_OPTIONS
        .iter()
        .any(|family| name.starts_with(family))
        || hyscribe_sqlcheck::SECRET_TAILS
            .iter()
            .any(|tail| name.ends_with(tail))
        || core_names().any(|core| core == name)
}

/// Why the options entry `grant` may not stand: a `*` only ends a prefix, and
/// a prefix is long enough and reaches no secret, core option or reserved family.
fn option_prefix_refusal(grant: &str) -> Option<String> {
    let Some(prefix) = grant.strip_suffix('*') else {
        return grant
            .contains('*')
            .then(|| format!("option {grant}: a * ends a prefix"));
    };
    let lower = prefix.to_ascii_lowercase();
    let covers = |name: &str| name.starts_with(&lower);
    let reaches = lower.len() < SHORTEST_PREFIX
        || prefix.contains('*')
        || hyscribe_sqlcheck::SECRET_TAILS
            .iter()
            .any(|tail| lower.contains(tail))
        || RESERVED_OPTIONS
            .iter()
            .any(|family| covers(family) || lower.starts_with(family))
        || core_names().any(covers)
        || sqlcheck_secrets().any(covers);
    reaches.then(|| {
        format!(
            "option prefix {grant} is under {SHORTEST_PREFIX} bytes, has a * inside, or reaches an option of WordPress's or HyScribe's own"
        )
    })
}

/// The transients and site transients WordPress keeps under a fixed name
/// (from its source), which no transient grant reaches.
const CORE_TRANSIENTS: [&str; 11] = [
    "available_translations",
    "dirsize_cache",
    "doing_cron",
    "is_multi_author",
    "plugin_slugs",
    "random_seed",
    "settings_errors",
    "theme_roots",
    "update_core",
    "update_plugins",
    "update_themes",
];

/// The families of transients WordPress names from a key, a feed, a URL, a
/// widget or a browser as it runs, `wp_` and HyScribe's own: no transient
/// grant reaches them.
const TRANSIENT_FAMILIES: [&str; 17] = [
    "browser_",
    "community-events-",
    "dash_",
    "feed_",
    "g_url_details_response_",
    "health-check-",
    "oembed_",
    "php_check_",
    "popular_importers_",
    "poptags_",
    "rss_",
    "scrape_key_",
    "wordpress_credits_",
    "wporg_",
    "wp_",
    "hyscribe_",
    "_hyscribe",
];

/// Whether `name` is a transient of WordPress's or HyScribe's own, compared
/// without case, as the option names' collation compares them.
fn core_transient(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    CORE_TRANSIENTS.contains(&name.as_str())
        || TRANSIENT_FAMILIES
            .iter()
            .any(|family| name.starts_with(family))
}

/// Why the transient entry `grant` may not stand (SDK 0.10): the rules of an
/// options prefix, printable ASCII, a `*` only at its end, a prefix of at
/// least [`SHORTEST_PREFIX`] bytes, and no name or prefix that reaches a
/// transient of WordPress's or HyScribe's own.
fn transient_refusal(grant: &str) -> Option<String> {
    let lower = grant.to_ascii_lowercase();
    let reaches = match lower.strip_suffix('*') {
        None => lower.contains('*') || core_transient(&lower),
        Some(prefix) => {
            let covers = |name: &&str| name.starts_with(prefix);
            prefix.len() < SHORTEST_PREFIX
                || prefix.contains('*')
                || core_transient(prefix)
                || CORE_TRANSIENTS.iter().any(covers)
                || TRANSIENT_FAMILIES.iter().any(covers)
        }
    };
    (reaches || !plain_name(grant)).then(|| {
        format!(
            "transient {grant} is not printable ASCII, has a * before its end, is a prefix under {SHORTEST_PREFIX} bytes, or reaches a transient of WordPress's or HyScribe's own"
        )
    })
}

/// An entry of `ours` that a prefix of `theirs` reaches, or that is a prefix
/// reaching a name or prefix of `theirs`, compared without case. Two exact
/// names alone are no clash: extensions have always shared an option.
pub(crate) fn option_clash(ours: &BTreeSet<String>, theirs: &BTreeSet<String>) -> Option<String> {
    let overlap = |mine: &str, other: &str| {
        let (a, b) = (mine.trim_end_matches('*'), other.trim_end_matches('*'));
        let (a, b) = (a.to_ascii_lowercase(), b.to_ascii_lowercase());
        let (mine_prefix, other_prefix) = (mine.ends_with('*'), other.ends_with('*'));
        other_prefix && a.starts_with(&b) || mine_prefix && b.starts_with(&a)
    };
    ours.iter()
        .find(|mine| theirs.iter().any(|other| overlap(mine, other)))
        .cloned()
}

/// The names [`secret_option`] refuses outright and the tails it refuses
/// after any prefix.
fn sqlcheck_secrets() -> impl Iterator<Item = &'static str> {
    hyscribe_sqlcheck::SECRET_OPTIONS
        .into_iter()
        .chain(hyscribe_sqlcheck::SECRET_TAILS)
}

/// Hooks no extension attaches to: the stand-in for `phpmailer_init`
/// replaces the transport (ADR 0022 refuses its object).
const REFUSED: &[&str] = &["phpmailer_init"];

/// The post type of the personal data requests, whose posts hold a
/// person's address and the key that confirms the request: no grant names it.
const REQUESTS: &str = "user_request";

/// The meta of a personal data request that no grant names: a person's
/// data while it is put together, the file that holds it, and when the
/// request was confirmed and completed.
const REQUEST_META: [&str; 9] = [
    "_export_data_raw",
    "_export_data_grouped",
    "_export_file_name",
    "_export_file_path",
    "_export_file_url",
    "_wp_user_request_confirmed_timestamp",
    "_wp_user_request_completed_timestamp",
    "_wp_user_notified",
    "_wp_admin_notified",
];

/// Whether the meta grant `grant`, a key or a prefix ending in `*`, reaches
/// a key of [`REQUEST_META`], compared without case.
fn reaches_request(grant: &str) -> bool {
    let grant = grant.to_ascii_lowercase();
    match grant.strip_suffix('*') {
        Some(prefix) => REQUEST_META.iter().any(|key| key.starts_with(prefix)),
        None => REQUEST_META.contains(&grant.as_str()),
    }
}

impl Grants {
    /// Whether `hook` needs the sensitive grant for this extension.
    pub fn is_sensitive(&self, hook: &str) -> bool {
        SENSITIVE.contains(&hook)
            || deletes_revisions(hook)
            || hook
                .strip_prefix("customize_sanitize_")
                .is_some_and(|id| CUSTOMIZER_CORE.iter().any(|core| id.starts_with(core)))
            || PREFIXED.iter().any(|(prefix, own)| {
                hook.strip_prefix(prefix)
                    .is_some_and(|name| !(*own && self.option_granted(name)))
            })
    }

    /// Moves the plain hooks made sensitive after SDK `sdk` to the
    /// sensitive ones, and answers them: its manifest would otherwise be
    /// refused once HyScribe is updated.
    pub(crate) fn made_sensitive(&mut self, sdk: &str) -> BTreeSet<String> {
        let since = crate::manifest::since;
        let later = |hook: &str| {
            let mut made = MADE_SENSITIVE
                .iter()
                .filter(|(first, _)| !since(sdk, first));
            made.any(|(_, names)| names.contains(&hook))
        };
        let prefixes = PREFIXES_MADE_SENSITIVE
            .iter()
            .filter(|_| !since(sdk, "0.9"));
        let plain = self.actions.iter().chain(&self.filters);
        let made = plain.filter(|hook| {
            let hook = hook.as_str();
            let prefixed = prefixes.clone().any(|p| hook.starts_with(p));
            let tenth = deletes_revisions(hook) || hook.starts_with(crate::calls::ADMIN_ACTION);
            let tenth = tenth && !since(sdk, "0.10");
            (later(hook) || prefixed || tenth) && self.is_sensitive(hook)
        });
        let made: BTreeSet<String> = made.cloned().collect();
        self.actions.retain(|hook| !made.contains(hook));
        self.filters.retain(|hook| !made.contains(hook));
        self.sensitive.extend(made.iter().cloned());
        made
    }

    /// What it asks for, as the Plugins screen lists it before activation:
    /// each grant that names anything, with its names; the sensitive hooks
    /// apart.
    pub fn listed(&self) -> Vec<(&'static str, Vec<String>)> {
        let mail = self.mail.then(|| "wp_mail()".to_string());
        let client = self
            .client
            .then(|| "the client's address, user agent and referer".to_string());
        let init = self
            .init_reads
            .then(|| "its own transients and tables, as it loads".to_string());
        let api_keys = self.api_keys.then(|| API_KEYS_WORDS.to_string());
        let profiles = self.profiles.then(|| {
            "display names, nicenames, URLs, biographies, contact methods and published posts"
                .to_string()
        });
        let images = self.images.then(|| EDITS_IMAGES.to_string());
        let logins = self.logins.then(|| LOGINS.to_string());
        let queries = user_queries_words(self.database.personal);
        let queries = self.user_queries.then_some(queries);
        let login_write = self.login_write.then(|| LOGIN_WRITE.to_string());
        let theme_part = self.theme_part.then(|| {
            "the theme's header.php, footer.php and sidebar.php, so its page carries the theme's chrome"
                .to_string()
        });
        let salt_hmac = self.salt_hmac.then(|| SALT_HMAC.to_string());
        let editable_roles = self
            .editable_roles
            .then(|| "the site's editable role slugs and display names".to_string());
        let can = self
            .capabilities_of_users
            .then(|| "what any user may do".to_string());
        let flag = |on: bool, words: &str| on.then(|| words.to_string()).into_iter().collect();
        let only_read = self.read_meta.difference(&self.meta).cloned().collect();
        let lists = [
            ("Options", self.options.iter().cloned().collect()),
            (
                "Options it only reads",
                self.read_options.iter().cloned().collect(),
            ),
            ("Post types", self.post_types.iter().cloned().collect()),
            ("Meta keys", self.meta.iter().cloned().collect()),
            ("Meta keys it only reads", only_read),
            (
                "Taxonomies it registers",
                self.taxonomies.iter().cloned().collect(),
            ),
            (
                "Taxonomies it reads",
                self.read_taxonomies.iter().cloned().collect(),
            ),
            (
                "Taxonomies of others whose terms it assigns",
                self.assign_taxonomies.iter().cloned().collect(),
            ),
            ("REST namespaces", self.rest.iter().cloned().collect()),
            ("Actions", self.actions.iter().cloned().collect()),
            ("Filters", self.filters.iter().cloned().collect()),
            ("Shortcodes", self.shortcodes.iter().cloned().collect()),
            ("Mail", mail.into_iter().collect()),
            (
                "Mail attachments from",
                self.filesystem.iter().cloned().collect(),
            ),
            ("Transients", self.transients.iter().cloned().collect()),
            (
                "Site transients",
                self.site_transients.iter().cloned().collect(),
            ),
            ("Roles it adds", self.roles.iter().cloned().collect()),
            (
                "Capabilities it gives roles",
                self.capabilities.iter().cloned().collect(),
            ),
            (
                "WordPress capabilities its roles hold",
                self.core_capabilities.iter().cloned().collect(),
            ),
            (
                "Capabilities of its roles that reach past content",
                REACHING
                    .iter()
                    .filter(|(cap, _)| self.core_capabilities.contains(*cap))
                    .map(|(_, what)| (*what).to_string())
                    .collect(),
            ),
            ("Roles it copies", self.copy_from.iter().cloned().collect()),
            ("Reads of roles", editable_roles.into_iter().collect()),
            (
                "WordPress posts it creates, or restores from the trash, on activation and upgrade",
                self.core_posts.iter().cloned().collect(),
            ),
            (
                "Posts of other types it creates for the person using it",
                self.other_posts.iter().cloned().collect(),
            ),
            (
                "Posts of other types it changes and deletes for the person using it",
                self.change_posts.iter().cloned().collect(),
            ),
            (
                "Requests it writes its posts in",
                self.post_writes.iter().cloned().collect(),
            ),
            (
                "Sends requests to",
                self.hosts
                    .iter()
                    .map(|host| match host_pattern(host) {
                        Some(domain) => format!("{host} (any one label under {domain})"),
                        None => host.clone(),
                    })
                    .collect(),
            ),
            (
                "Sends visitors to",
                self.redirect_hosts
                    .iter()
                    .map(|host| match host_pattern(host) {
                        Some(domain) => format!("{host} (any one label under {domain})"),
                        None => host.clone(),
                    })
                    .collect(),
            ),
            (
                "Loads scripts and styles of other sites on its pages",
                self.remote_hosts
                    .iter()
                    .map(|host| match host_pattern(host) {
                        Some(domain) => format!("{host} (any one label under {domain})"),
                        None => host.clone(),
                    })
                    .collect(),
            ),
            (
                "Loads scripts and styles of other sites in hs-admin",
                self.remote_admin_hosts
                    .iter()
                    .map(|host| match host_pattern(host) {
                        Some(domain) => format!("{host} (any one label under {domain})"),
                        None => host.clone(),
                    })
                    .collect(),
            ),
            (
                "Sends requests to hosts the site names",
                self.dynamic_hosts
                    .then(|| DYNAMIC_HOSTS.to_string())
                    .into_iter()
                    .collect(),
            ),
            (
                "Sends visitors to hosts the site names",
                flag(self.dynamic_redirects, DYNAMIC_REDIRECTS),
            ),
            (
                "Cron recurrences it adds",
                self.schedules.iter().cloned().collect(),
            ),
            (
                "Runs its cron events in the background",
                self.background
                    .then(|| BACKGROUND_WORDS.to_string())
                    .into_iter()
                    .collect(),
            ),
            (
                crate::long_calls::HEADING,
                self.long_calls
                    .iter()
                    .map(|name| crate::long_calls::words(name))
                    .collect(),
            ),
            ("Reads of the request", client.into_iter().collect()),
            ("Reads at load", init.into_iter().collect()),
            ("Signs in API clients", api_keys.into_iter().collect()),
            ("Cookies it reads", self.cookies.iter().cloned().collect()),
            (
                "Constants it reads",
                self.constants.iter().cloned().collect(),
            ),
            ("Images", images.into_iter().collect()),
            (
                "Comment types it inserts",
                self.comment_types.iter().cloned().collect(),
            ),
            (
                "Comment statuses it changes",
                self.comment_status
                    .then(|| COMMENT_STATUS.to_string())
                    .into_iter()
                    .collect(),
            ),
            (
                "Comments it deletes",
                self.comment_delete
                    .then(|| COMMENT_DELETE.to_string())
                    .into_iter()
                    .collect(),
            ),
            (
                "Reads of comments",
                self.comment_client
                    .then(|| COMMENT_CLIENT.to_string())
                    .into_iter()
                    .collect(),
            ),
            (
                "Comments it shows",
                self.comment_display
                    .then(|| COMMENT_DISPLAY.to_string())
                    .into_iter()
                    .collect(),
            ),
            (
                "Files it places in the uploads folder",
                self.upload_files.iter().cloned().collect(),
            ),
            (
                "Its folders in the uploads folder",
                self.upload_folders.iter().cloned().collect(),
            ),
            (
                "Folders whose files it sends",
                self.serve_folders.iter().cloned().collect(),
            ),
            (
                "Files it keeps from requests of",
                self.upload_handle.iter().cloned().collect(),
            ),
            (
                "Files it writes from bytes",
                self.upload_sideload
                    .then(|| SIDELOAD.to_string())
                    .into_iter()
                    .collect(),
            ),
            (
                "Files it reads as they are uploaded",
                self.upload_contents
                    .then(|| UPLOAD_CONTENTS.to_string())
                    .into_iter()
                    .collect(),
            ),
            (
                "Public files it writes",
                self.upload_write.iter().cloned().collect(),
            ),
            (
                "Cookies it sets",
                self.set_cookies.iter().cloned().collect(),
            ),
            (
                "Cookies it lets scripts read",
                self.script_cookies.iter().cloned().collect(),
            ),
            (
                "Request headers it reads",
                self.read_headers.iter().cloned().collect(),
            ),
            ("Which part of a file is asked for", flag(self.range, RANGE)),
            (
                "Response headers it sends",
                self.send_headers.iter().cloned().collect(),
            ),
            (
                "Reads of users",
                profiles.into_iter().chain(logins).chain(can).collect(),
            ),
            ("Lists of all users", queries.into_iter().collect()),
            (
                "Users it shows its own staff",
                self.served_users
                    .iter()
                    .map(|pair| served_words(pair, self.database.personal))
                    .collect(),
            ),
            (
                "The address of who is signed in",
                flag(self.own_email, OWN_EMAIL),
            ),
            (
                "User meta it reads",
                self.user_meta.iter().cloned().collect(),
            ),
            (
                "User fields it writes",
                self.user_writes.iter().cloned().collect(),
            ),
            (
                "Sign in names it changes",
                login_write.into_iter().collect(),
            ),
            (
                "Accounts it creates, by role",
                self.user_creates.iter().cloned().collect(),
            ),
            (
                "Accounts of others it changes, by role",
                self.customers.iter().cloned().collect(),
            ),
            (
                "Accounts of others it deletes, by role",
                self.delete_customers.iter().cloned().collect(),
            ),
            (
                "Fields of their own account a user changes with it",
                self.own_writes.iter().cloned().collect(),
            ),
            ("Signs users in", flag(self.sign_in, SIGN_IN)),
            ("Starts sessions", flag(self.sessions, SESSIONS)),
            ("Logs users out", flag(self.log_out, LOG_OUT)),
            (
                "Signs with its schemes",
                self.hash_schemes.iter().cloned().collect(),
            ),
            (
                "Image sizes it adds",
                self.image_sizes.iter().cloned().collect(),
            ),
            (
                "Widgets it registers",
                self.widgets.iter().cloned().collect(),
            ),
            (
                "Post statuses it registers",
                self.post_statuses.iter().cloned().collect(),
            ),
            (
                "Page templates it may take over",
                self.templates.iter().cloned().collect(),
            ),
            (
                "Pages whose template it may take over",
                self.template_pages.iter().cloned().collect(),
            ),
            (
                "Page templates with the theme's header and footer",
                theme_part.into_iter().collect(),
            ),
            (
                "Block templates it adds",
                self.block_templates.iter().cloned().collect(),
            ),
            (
                "Block template parts it adds",
                self.block_template_parts.iter().cloned().collect(),
            ),
            (
                "Blocks it has rendered",
                flag(self.render_blocks, RENDER_BLOCKS),
            ),
            (OWN_NONCE, self.own_nonce.iter().cloned().collect()),
            (GUEST_NONCES, self.guest_nonces.iter().cloned().collect()),
            ("Signs tokens", salt_hmac.into_iter().collect()),
            (
                "Dashboard widgets it adds",
                self.dashboard_widgets.iter().cloned().collect(),
            ),
            (
                "Meta boxes it adds to the editors of",
                self.meta_boxes.iter().cloned().collect(),
            ),
            (
                "Admin bar items it adds",
                self.bar_nodes.iter().cloned().collect(),
            ),
            (
                "Core settings screens it adds to",
                self.core_settings.iter().cloned().collect(),
            ),
            (
                "WordPress's menu entries it hides",
                self.hidden_items.iter().cloned().collect(),
            ),
            (
                "Scripts on admin screens",
                flag(self.admin_scripts, ADMIN_SCRIPTS_WORDS),
            ),
        ];
        lists
            .into_iter()
            .chain(self.database.listed())
            .filter(|(_, names): &(_, Vec<String>)| !names.is_empty())
            .collect()
    }

    /// The recurrences it adds, `[hooks] schedules`, as name and seconds.
    pub fn recurrences(&self) -> Vec<(String, i64)> {
        self.schedules
            .iter()
            .filter_map(|entry| recurrence(entry))
            .collect()
    }

    /// The hooks its cron events may fire.
    pub fn cron_hooks(&self) -> impl Iterator<Item = &String> {
        self.actions.iter().chain(&self.sensitive)
    }

    /// The checks of `[hooks] schedules`: each a recurrence of its own, not
    /// one of WordPress's names, its name given once, and no more than
    /// [`MAX_SCHEDULES`].
    fn check_cron(&self) -> Result<(), String> {
        let mut names = BTreeSet::new();
        for entry in &self.schedules {
            let Some((name, _)) = recurrence(entry) else {
                return Err(format!(
                    "[hooks] schedules {entry} is not <name>=<seconds>: a lowercase name and from 60 to 604800 seconds"
                ));
            };
            if CORE_SCHEDULES.contains(&name.as_str()) {
                return Err(format!(
                    "[hooks] schedules {name} is WordPress's own recurrence"
                ));
            }
            if !names.insert(name.clone()) {
                return Err(format!("[hooks] schedules names {name} twice"));
            }
        }
        if self.schedules.len() > MAX_SCHEDULES {
            return Err(format!(
                "[hooks] schedules names more than {MAX_SCHEDULES} recurrences"
            ));
        }
        Ok(())
    }

    /// The checks the manifest passes before anything loads: a sensitive
    /// hook named only as an action or filter, a meta or transient grant of
    /// every name, a role grant of WordPress's own roles, a hash scheme of
    /// WordPress's own, an option holding a key or salt, user meta no grant
    /// serves, a hook no extension may have, or tables [`Tables::check`]
    /// refuses refuse the package.
    pub fn check(&self) -> Result<(), String> {
        if self.api_keys && !self.database.own.contains(API_KEYS) {
            return Err(format!(
                "[rest] api_keys needs [database] own to name {API_KEYS}"
            ));
        }
        if let Some(entry) = self
            .hosts
            .iter()
            .find(|entry| entry.contains('*') && host_pattern(entry).is_none())
        {
            return Err(format!(
                "[http] hosts {entry} is not a pattern: * stands in front of a domain of two labels or more that is no public suffix, as *.api.example.com"
            ));
        }
        if let Some(entry) = self
            .redirect_hosts
            .iter()
            .find(|entry| !redirect_entry(entry))
        {
            return Err(format!(
                "[http] redirect_hosts {entry} is not a host name of two labels or more or a * pattern of a domain"
            ));
        }
        let remote = self.remote_hosts.iter().chain(&self.remote_admin_hosts);
        if let Some(entry) = remote.clone().find(|entry| !redirect_entry(entry)) {
            return Err(format!(
                "[assets] remote_hosts {entry} is not a host name of two labels or more or a * pattern of a domain"
            ));
        }
        let named = self.actions.iter().chain(&self.filters);
        if let Some(hook) = named.clone().find(|hook| self.is_sensitive(hook)) {
            return Err(format!(
                "{hook} is a sensitive hook: name it under [hooks] sensitive"
            ));
        }
        if let Some(hook) = named
            .chain(&self.sensitive)
            .find(|hook| REFUSED.contains(&hook.as_str()))
        {
            return Err(format!("{hook} is not a hook extensions attach to"));
        }
        if [&self.meta, &self.read_meta, &self.user_meta]
            .iter()
            .any(|keys| keys.contains("*"))
        {
            return Err("a meta grant names its keys or their prefix".into());
        }
        for key in [&self.meta, &self.read_meta, &self.user_meta]
            .into_iter()
            .flatten()
        {
            plain_key(key)?;
        }
        // The column's collation ignores case, so another spelling reads them too.
        if self
            .post_types
            .iter()
            .any(|name| name.eq_ignore_ascii_case(REQUESTS))
        {
            return Err(format!(
                "{REQUESTS} holds personal data requests: no extension reads or writes them"
            ));
        }
        let mut meta = self.meta.iter().chain(&self.read_meta);
        if let Some(key) = meta.find(|key| reaches_request(key)) {
            return Err(format!(
                "{key} reaches the meta of personal data requests, which no extension reads or writes"
            ));
        }
        if let Some(key) = self.user_meta.iter().find(|key| secret_user_meta(key)) {
            return Err(format!("{key} is user meta no extension reads"));
        }
        let fields = self.user_writes.iter();
        if let Some(field) = fields
            .clone()
            .find(|field| KEPT_USER_FIELDS.contains(&field.as_str()))
        {
            return Err(format!(
                "{field} is a user field no extension writes: [users] login_write changes the login"
            ));
        }
        if let Some(field) = fields
            .clone()
            .find(|field| !USER_FIELDS.contains(&field.as_str()))
        {
            return Err(format!(
                "{field} is not a field [users] write names: {}",
                USER_FIELDS.join(", ")
            ));
        }
        if let Some(cookie) = self.cookies.iter().find(|name| core_cookie(name)) {
            return Err(format!(
                "{cookie} is WordPress's own cookie: no extension reads it"
            ));
        }
        let constants = self.constants.iter();
        if let Some(name) = constants
            .clone()
            .find(|name| !hyscribe_config::constant_name(name))
        {
            return Err(format!("[constants] read {name} is not a constant's name"));
        }
        if let Some(name) = constants
            .clone()
            .find(|name| hyscribe_config::secret_constant(name))
        {
            return Err(format!("{name} is a secret: no extension reads it"));
        }
        if let Some(kind) = self.comment_types.iter().find(|kind| !comment_type(kind)) {
            return Err(format!(
                "[comments] types {kind} is not a comment type of its own: lowercase letters, digits, - and _, at most 20, never note or reaction"
            ));
        }
        let mut uploads = self.upload_files.iter().chain(&self.upload_folders);
        if let Some(path) = uploads.find(|path| !uploaded(path)) {
            return Err(format!(
                "[uploads] {path} is not a path within the uploads folder"
            ));
        }
        // A folder of its own is listed, read and emptied by the extension, and
        // a file is placed in one: neither is the site's own.
        let mut uploads = self.upload_files.iter().chain(&self.upload_folders);
        let first = |path: &str| path.split('/').next().unwrap_or_default().to_string();
        let taken = |path: &&String| {
            let own = self.upload_folders.contains(*path) || path.contains('/');
            own && !servable(&first(path))
        };
        if let Some(path) = uploads.find(taken) {
            return Err(format!(
                "[uploads] {path} is in a folder of the site's own uploads"
            ));
        }
        if let Some(folder) = self.serve_folders.iter().find(|name| !servable(name)) {
            return Err(format!(
                "[capabilities] serve_folders {folder} is not one folder of the uploads folder of its own"
            ));
        }
        if let Some(id_base) = self.widgets.iter().find(|name| !widget_base(name)) {
            return Err(format!(
                "[widgets] registers {id_base} is not an id_base: at most {MAX_WIDGET_BASE} of a-z, 0-9, _ and -"
            ));
        }
        if self.post_statuses.len() > MAX_POST_STATUSES {
            return Err(format!(
                "[post_statuses] registers names at most {MAX_POST_STATUSES} statuses"
            ));
        }
        if let Some(name) = self
            .post_statuses
            .iter()
            .find(|name| !post_status_name(name))
        {
            return Err(format!(
                "[post_statuses] registers {name} is not a status name: at most 20 of a-z, 0-9, _ and -, and not one of core's"
            ));
        }
        if let Some(file) = self.templates.iter().find(|file| !template_file(file)) {
            return Err(format!(
                "[templates] own {file} is not a PHP file inside the package"
            ));
        }
        if let Some(option) = self
            .template_pages
            .iter()
            .find(|option| !self.options.contains(*option))
        {
            return Err(format!(
                "[templates] pages {option} is not an option of its own: name it in [capabilities] options"
            ));
        }
        if let Some(kind) = self
            .upload_write
            .iter()
            .find(|kind| !PUBLIC_TYPES.contains(&kind.as_str()))
        {
            return Err(format!(
                "[uploads] write {kind} is not one of {}",
                PUBLIC_TYPES.join(", ")
            ));
        }
        if let Some(who) = self
            .upload_handle
            .iter()
            .find(|who| !UPLOAD_HANDLERS.contains(&who.as_str()))
        {
            return Err(format!(
                "[uploads] handle {who} is not one of users and visitors"
            ));
        }
        self.check_headers()?;
        self.check_admin()?;
        self.check_cron()?;
        if self.transients.contains("*") || self.site_transients.contains("*") {
            return Err("a transient grant names its transients or their prefix".into());
        }
        if let Some(role) = self
            .roles
            .iter()
            .find(|role| CORE_ROLES.contains(&role.to_ascii_lowercase().as_str()))
        {
            return Err(format!(
                "{role} is WordPress's own role: [roles] names its own"
            ));
        }
        // A user holds the name of each of their roles as a capability too.
        if let Some(role) = self
            .roles
            .iter()
            .find(|role| core_capability(&role.to_ascii_lowercase()))
        {
            return Err(format!(
                "{role} is WordPress's own capability, which its role's users would hold: [roles] names its own"
            ));
        }
        if self.capabilities.contains("*") {
            return Err("a capability grant names its capabilities or their prefix".into());
        }
        let core = |cap: &&String| core_capability(cap) && !ROLE_ALLOWLIST.contains(&cap.as_str());
        if let Some(cap) = self.capabilities.iter().find(core) {
            return Err(format!(
                "{cap} is WordPress's own capability: [roles] capabilities names its own, or read or view_site_health_checks"
            ));
        }
        if let Some(cap) = self
            .core_capabilities
            .iter()
            .find(|cap| !ROLE_CEILING.contains(&cap.as_str()))
        {
            return Err(format!(
                "{cap} is not a capability [roles] core_capabilities gives: the editor's but unfiltered_html, level_8, level_9, list_users, edit_theme_options, import and export"
            ));
        }
        if !self.core_capabilities.is_empty() && self.roles.is_empty() {
            return Err("[roles] core_capabilities needs [roles] names".into());
        }
        self.check_accounts()?;
        if let Some(post_type) = self
            .core_posts
            .iter()
            .find(|post_type| !CORE_POSTS.contains(&post_type.as_str()))
        {
            return Err(format!(
                "{post_type} is not a post type [capabilities] core_posts names: page"
            ));
        }
        self.check_other_posts()?;
        self.check_taxonomy_wildcards()?;
        self.check_assigned()?;
        if let Some(name) = self
            .post_writes
            .iter()
            .find(|name| !POST_WRITES.contains(&name.as_str()))
        {
            return Err(format!(
                "{name} is not a request [capabilities] post_writes names: rest, page and admin"
            ));
        }
        // The option names' collation ignores case, accents, control
        // characters and trailing spaces: only case is left to compare.
        let plain = |name: &&String| {
            name.bytes().all(|b| b.is_ascii_graphic() || b == b' ') && !name.ends_with(' ')
        };
        if let Some(prefix) = self
            .options
            .iter()
            .map(String::as_str)
            .find_map(option_prefix_refusal)
        {
            return Err(prefix);
        }
        if let Some(option) = self.read_options.iter().find(|option| option.contains('*')) {
            return Err(format!(
                "option {option} under [options] read: a read names an option, a prefix is granted to write in [capabilities] options"
            ));
        }
        let options = self.options.iter().chain(&self.read_options);
        if let Some(option) = options.clone().find(|option| !plain(option)) {
            return Err(format!(
                "option {option:?} is not printable ASCII without a trailing space"
            ));
        }
        if let Some(option) = options.clone().find(|option| secret_option(option)) {
            return Err(format!(
                "{option} holds a key, a salt or the roles: no extension reads or writes it"
            ));
        }
        if let Some(scheme) = self
            .hash_schemes
            .iter()
            .find(|scheme| CORE_SCHEMES.contains(&scheme.as_str()))
        {
            return Err(format!(
                "{scheme} is WordPress's own scheme: [capabilities] hash_schemes names its own"
            ));
        }
        if self.reads_users_unseen() {
            return Err("[database] reads users: it needs [users] profiles".into());
        }
        self.check_nonces()?;
        self.database.check()
    }

    /// Its own nonces: `own_nonce` of its namespaces with an action that is
    /// not core's REST nonce, and `guest_nonces` long enough to be its own
    /// and never WordPress's or HyScribe's.
    fn check_nonces(&self) -> Result<(), String> {
        if let Some(namespace) = self.own_nonce.difference(&self.rest).next() {
            return Err(format!(
                "[rest] own_nonce {namespace} is not under [rest] namespaces"
            ));
        }
        let core = |namespace: &&String| {
            let first = namespace.trim_start_matches('/').split('/').next();
            first.is_some_and(|first| {
                CORE_SPACES
                    .iter()
                    .any(|space| space.eq_ignore_ascii_case(first))
            })
        };
        if let Some(namespace) = self.own_nonce.iter().find(core) {
            return Err(format!(
                "[rest] own_nonce {namespace} is under WordPress's own namespace"
            ));
        }
        match (self.own_nonce.is_empty(), self.nonce_action.as_deref()) {
            (false, None) => return Err("[rest] own_nonce needs [rest] nonce_action".into()),
            (true, Some(_)) => return Err("[rest] nonce_action needs [rest] own_nonce".into()),
            (_, Some(action)) if CORE_NONCES.contains(&action) => {
                return Err(format!(
                    "[rest] nonce_action {action} is WordPress's own nonce"
                ));
            }
            (_, Some(action)) if switch_nonce(action) => {
                return Err(format!(
                    "[rest] nonce_action {action} is reserved for user switching"
                ));
            }
            _ => {}
        }
        let refused = |prefix: &&String| {
            let lower = prefix.to_ascii_lowercase();
            prefix.len() < SHORTEST_PREFIX
                || !cookie_name(prefix)
                || ["wp", "hyscribe"]
                    .iter()
                    .any(|core| lower.starts_with(core))
        };
        if let Some(prefix) = self.guest_nonces.iter().find(refused) {
            return Err(format!(
                "[capabilities] guest_nonces {prefix} is under {SHORTEST_PREFIX} bytes, not letters, digits, _ and -, or begins as WordPress's or HyScribe's own"
            ));
        }
        Ok(())
    }

    /// `[capabilities] other_posts`: each type named one by one (never a
    /// wildcard), of the characters of `register_post_type()`'s names, not
    /// one of its own and not one of [`OTHER_POSTS_REFUSED`].
    fn check_other_posts(&self) -> Result<(), String> {
        if self.other_posts.len() > MOST_OTHER_POSTS {
            return Err(format!(
                "[capabilities] other_posts names at most {MOST_OTHER_POSTS} post types"
            ));
        }
        let named = |name: &&String| {
            (1..=20).contains(&name.len())
                && name
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
        };
        if let Some(name) = self.other_posts.iter().find(|name| !named(name)) {
            return Err(format!(
                "[capabilities] other_posts {name:?} is not a post type's name: one by one, lowercase letters, digits, _ and -, at most 20"
            ));
        }
        if let Some(name) = self
            .other_posts
            .iter()
            .find(|name| OTHER_POSTS_REFUSED.contains(&name.as_str()))
        {
            return Err(format!(
                "[capabilities] other_posts {name} is a post type no extension inserts for a person: it holds files, menus, templates, settings or requests"
            ));
        }
        if let Some(name) = self
            .other_posts
            .iter()
            .find(|name| self.post_types.contains(*name))
        {
            return Err(format!(
                "[capabilities] other_posts {name} is a post type of its own: it is named in [capabilities] post_types"
            ));
        }
        match self.change_posts.difference(&self.other_posts).next() {
            Some(name) => Err(format!(
                "[capabilities] change_posts {name} is not named in [capabilities] other_posts"
            )),
            None => Ok(()),
        }
    }

    /// The wildcards of `[taxonomies] write`: `pa_*`, a short name of its own
    /// that ends in `_`, which no taxonomy of WordPress's starts with.
    fn check_taxonomy_wildcards(&self) -> Result<(), String> {
        let wildcards = self.taxonomies.iter().filter(|e| taxonomy_wildcard(e));
        if wildcards.clone().count() > MOST_TAXONOMY_WILDCARDS {
            return Err(format!(
                "[taxonomies] write has at most {MOST_TAXONOMY_WILDCARDS} wildcards"
            ));
        }
        for entry in wildcards {
            let prefix = entry.strip_suffix('*').unwrap_or_default();
            let plain = prefix.ends_with('_')
                && prefix.starts_with(|c: char| c.is_ascii_lowercase())
                && prefix
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_');
            let why = if !plain || !WILDCARD_PREFIX.contains(&prefix.len()) {
                "is not a name of 2 to 15 lower case letters, digits and _, then _*"
            } else if ASSIGN_REFUSED.iter().any(|core| core.starts_with(prefix)) {
                "reaches a taxonomy of WordPress's"
            } else {
                continue;
            };
            return Err(format!("[taxonomies] write {entry} {why}"));
        }
        Ok(())
    }

    /// `[taxonomies] assign`: taxonomies of other extensions, each also in
    /// `[taxonomies] read`, never its own or one of [`ASSIGN_REFUSED`].
    fn check_assigned(&self) -> Result<(), String> {
        if self.assign_taxonomies.len() > MOST_ASSIGNED {
            return Err(format!(
                "[taxonomies] assign names at most {MOST_ASSIGNED} taxonomies"
            ));
        }
        for name in &self.assign_taxonomies {
            let why = if ASSIGN_REFUSED.contains(&name.as_str()) {
                "is WordPress's own"
            } else if self.taxonomy(name).is_ok() {
                "is a taxonomy of its own: it is named in [taxonomies] write"
            } else if !self.read_taxonomies.contains(name) {
                "is not named in [taxonomies] read"
            } else {
                continue;
            };
            return Err(format!("[taxonomies] assign {name} {why}"));
        }
        Ok(())
    }

    /// The roles it creates accounts with, its own or a subscriber's, and
    /// the fields of their account a user changes.
    fn check_accounts(&self) -> Result<(), String> {
        if let Some(role) = self.unowned_role() {
            return Err(format!(
                "{role} is not a role [users] create gives: it names one of [roles] names, or subscriber"
            ));
        }
        if let Some((key, role)) = self.unowned_customer() {
            return Err(format!(
                "[users] {key} {role} is not a role whose accounts it takes: it names one of [roles] names, or subscriber"
            ));
        }
        if let Some(pair) = self.unserved() {
            return Err(format!(
                "[users] served {pair} is not role:capability, a role of [roles] names and a capability of its own"
            ));
        }
        if let Some(field) = self
            .own_writes
            .iter()
            .find(|field| !OWN_FIELDS.contains(&field.as_str()))
        {
            return Err(format!(
                "{field} is not a field [users] own names: {}",
                OWN_FIELDS.join(", ")
            ));
        }
        Ok(())
    }

    /// Whether its visitor nonces of `action` are made for the session it
    /// names: an action that begins with one of its `guest_nonces`.
    pub(crate) fn guest_nonce(&self, action: &str) -> bool {
        self.guest_nonces
            .iter()
            .any(|prefix| action.starts_with(prefix.as_str()))
    }

    /// A role `[users] create` names that is neither one it adds nor a
    /// subscriber's, which [`Grants::check`] refuses and the items of ADR
    /// 0032 never leave standing.
    pub(crate) fn unowned_role(&self) -> Option<String> {
        let mut roles = self.user_creates.iter();
        roles.find(|role| !self.owns_role(role)).cloned()
    }

    fn owns_role(&self, role: &str) -> bool {
        role == LEAST_ROLE || self.roles.contains(role)
    }

    /// As [`Grants::unowned_role`], a role of `[users] customers`, with the
    /// key that names it.
    pub(crate) fn unowned_customer(&self) -> Option<(&'static str, String)> {
        let deleted = self.delete_customers.iter();
        let deleted = deleted.map(|role| ("delete_customers", role));
        let changed = self.customers.iter().map(|role| ("customers", role));
        let mut named = changed.chain(deleted);
        let found = named.find(|(_, role)| !self.owns_role(role));
        found.map(|(key, role)| (key, role.clone()))
    }

    /// A pair of `[users] served` that does not name a role it adds and a
    /// capability of its own.
    pub(crate) fn unserved(&self) -> Option<String> {
        let own = |pair: &str| {
            pair.split_once(':')
                .is_some_and(|(role, cap)| self.roles.contains(role) && self.own_capability(cap))
        };
        self.served_users.iter().find(|pair| !own(pair)).cloned()
    }

    /// The roles `[users] served` shows, each with the capability that a
    /// person who is shown them holds.
    pub fn served(&self) -> impl Iterator<Item = (&str, &str)> {
        self.served_users
            .iter()
            .filter_map(|pair| pair.split_once(':'))
    }

    /// The cookies it sets and the headers it names: none of WordPress's or
    /// HyScribe's own, and none [`hidden`] or [`kept`] keeps from extensions.
    fn check_headers(&self) -> Result<(), String> {
        let mut set = self.set_cookies.iter().chain(&self.script_cookies);
        if let Some(cookie) = set.clone().find(|name| core_cookie(name)) {
            return Err(format!(
                "{cookie} is WordPress's or HyScribe's own cookie: no extension sets it"
            ));
        }
        let spelled = |name: &str| cookie_name(name.strip_suffix('*').unwrap_or(name));
        if let Some(cookie) = set.find(|name| !spelled(name)) {
            return Err(format!(
                "cookie {cookie:?} is not letters, digits, _ and -, or their beginning and *"
            ));
        }
        let script = self.script_cookies.iter();
        if let Some(cookie) = script.into_iter().find(|name| !self.sets(name)) {
            return Err(format!(
                "{cookie} is under [request] script_cookies: name it under set_cookies too"
            ));
        }
        let named = self.read_headers.iter().chain(&self.send_headers);
        if let Some(header) = named.into_iter().find(|name| !header_name(name)) {
            return Err(format!("header {header:?} is not letters, digits and -"));
        }
        if let Some(header) = self.read_headers.iter().find(|name| hidden(name)) {
            return Err(format!("{header} is a request header no extension reads"));
        }
        if let Some(header) = self.send_headers.iter().find(|name| kept(name)) {
            return Err(format!("{header} is a response header no extension sends"));
        }
        Ok(())
    }

    /// Whether `[request] set_cookies` covers the cookie or prefix `name`.
    pub(crate) fn sets(&self, name: &str) -> bool {
        self.set_cookies.contains(name) || named(&self.set_cookies, name)
    }

    /// Whether `[database]` reads `users` without `[users] profiles`, the
    /// one grant that needs another ([`Grants::check`] refuses it, and the
    /// items of ADR 0032 never leave it standing).
    pub(crate) fn reads_users_unseen(&self) -> bool {
        self.database.read.contains("users") && !self.profiles
    }

    /// What the row scoped tables show of the options, meta and users
    /// these grants read and write, `users` the users the reader sees.
    pub(crate) fn scopes(&self, users: Shown) -> Scopes {
        let open = OPEN_OPTIONS.iter().map(|name| (*name).to_owned());
        Scopes {
            options_read: self.options.iter().cloned().chain(open).collect(),
            options_write: self.options.clone(),
            meta_read: self.meta.union(&self.read_meta).cloned().collect(),
            meta_write: self.meta.clone(),
            logins: self.logins,
            users,
        }
    }

    /// An action or filter callback on `hook`.
    pub(crate) fn hook(&self, hook: &str, action: bool) -> Result<(), String> {
        let granted = if self.is_sensitive(hook) {
            &self.sensitive
        } else if action {
            &self.actions
        } else {
            &self.filters
        };
        allow(granted.contains(hook), || {
            format!("{hook} is not in the manifest")
        })
    }

    /// A cron event on `hook`, which fires it as an action.
    pub(crate) fn cron(&self, hook: &str) -> Result<(), String> {
        self.hook(hook, true)
    }

    /// Reading the option `name`: the options WordPress shows every plugin
    /// as site information (`get_bloginfo()` and the date and time settings)
    /// need no grant, and every other option its name in the manifest.
    pub(crate) fn option_read(&self, name: &str) -> Result<(), String> {
        if OPEN_OPTIONS.contains(&name) || self.read_options.contains(name) {
            return Ok(());
        }
        self.option(name)
    }

    /// Whether `[capabilities] options` names the option `name` of the
    /// extension's own: never a core or secret option, which only the exact
    /// name approved by an administrator reaches for a write.
    pub fn owns_option(&self, name: &str) -> bool {
        named(&self.options, name) && plain_name(name) && !secret_option(name) && !core_option(name)
    }

    /// The option `name`, to read or write.
    pub(crate) fn option(&self, name: &str) -> Result<(), String> {
        allow(self.option_granted(name), || {
            format!("option {name} is not in the manifest")
        })
    }

    /// Whether `[capabilities] options` names `name`: exactly, as the
    /// administrator approves it by name even when it is WordPress's own, or
    /// under a prefix ending in `*`, which never reaches a secret or an option
    /// of WordPress's or HyScribe's own, whatever the manifest says.
    fn option_granted(&self, name: &str) -> bool {
        // The exact name alone is what lets a manifest name a core option.
        self.options.contains(name) || self.owns_option(name)
    }

    /// Writing the meta key `key`, by name or by a prefix ending in `*`.
    pub(crate) fn meta(&self, key: &str) -> Result<(), String> {
        plain_key(key)?;
        allow(named(&self.meta, key), || {
            match named(&self.read_meta, key) {
                true => format!("meta key {key} is read only in the manifest"),
                false => format!("meta key {key} is not in the manifest"),
            }
        })
    }

    /// Reading the meta key `key`: `[meta] keys` or `read`.
    pub(crate) fn meta_read(&self, key: &str) -> Result<(), String> {
        plain_key(key)?;
        allow(
            named(&self.meta, key) || named(&self.read_meta, key),
            || format!("meta key {key} is not in the manifest"),
        )
    }

    /// The transient `name`, or the site transient, by name or prefix, and
    /// never one of WordPress's or HyScribe's own or a name the collation
    /// could read as another, whatever an older manifest names.
    pub(crate) fn transient(&self, name: &str, site: bool) -> Result<(), String> {
        let (granted, what) = if site {
            (&self.site_transients, "site transient")
        } else {
            (&self.transients, "transient")
        };
        allow(named(granted, name), || {
            format!("{what} {name} is not in the manifest")
        })?;
        allow(plain_name(name) && !core_transient(name), || {
            format!("{what} {name} is WordPress's or HyScribe's own, or not printable ASCII")
        })
    }

    /// The bounds of the transient grants since SDK 0.10: each entry passes
    /// [`transient_refusal`].
    pub(crate) fn transient_bounds(&self) -> Result<(), String> {
        let entries = self.transients.iter().chain(&self.site_transients);
        match entries.map(String::as_str).find_map(transient_refusal) {
            Some(why) => Err(why),
            None => Ok(()),
        }
    }

    /// The role `name`, to add or remove.
    pub(crate) fn role(&self, name: &str) -> Result<(), String> {
        allow(self.roles.contains(name), || {
            format!("role {name} is not in the manifest")
        })
    }

    /// The role `from`, whose capabilities a role it adds copies or is
    /// brought in line with.
    pub(crate) fn copy_from(&self, from: &str) -> Result<(), String> {
        allow(self.copy_from.contains(from), || {
            format!("role {from} is not one it copies from in the manifest")
        })
    }

    /// `get_editable_roles()`, slugs and display names only.
    pub(crate) fn editable_roles(&self) -> Result<(), String> {
        allow(self.editable_roles, || {
            "[roles] editable is not in the manifest".into()
        })
    }

    /// Whether `cap` is the extension's own: under `[roles] capabilities`
    /// by name or by its prefix (`wpcf7_*`), and neither one of WordPress's
    /// nor a role of its own, which a check may ask for as a capability.
    pub(crate) fn own_capability(&self, cap: &str) -> bool {
        named(&self.capabilities, cap) && !core_capability(cap) && !CORE_ROLES.contains(&cap)
    }

    /// `cap` given to or taken from `role`: its own capabilities on any
    /// role, and on the roles it adds those of [`ROLE_ALLOWLIST`] it names
    /// and those `[roles] core_capabilities` names.
    pub(crate) fn role_capability(&self, role: &str, cap: &str) -> Result<(), String> {
        let named = ROLE_ALLOWLIST.contains(&cap) && self.capabilities.contains(cap)
            || ROLE_CEILING.contains(&cap) && self.core_capabilities.contains(cap);
        allow(
            self.own_capability(cap) || named && self.roles.contains(role),
            || {
                format!(
                    "capability {cap} is not its own in [roles] capabilities, or one it may give role {role}"
                )
            },
        )
    }

    /// A post of the WordPress type `name` inserted, `page` alone.
    pub(crate) fn core_post(&self, name: &str) -> Result<(), String> {
        allow(self.core_posts.contains(name), || {
            format!("post type {name} is not in the manifest's [capabilities] core_posts")
        })
    }

    /// A post of the type `name`, which it did not register, inserted for
    /// the person acting.
    pub(crate) fn other_post(&self, name: &str) -> Result<(), String> {
        allow(self.other_posts.contains(name), || {
            format!("post type {name} is not in the manifest's [capabilities] other_posts")
        })
    }

    /// A post of the type `name`, which it did not register, changed or
    /// deleted for the person acting: the site approved both items.
    pub(crate) fn change_post(&self, name: &str) -> Result<(), String> {
        self.other_post(name)?;
        allow(self.change_posts.contains(name), || {
            format!("post type {name} is not in the manifest's [capabilities] change_posts")
        })
    }

    /// The terms of the taxonomy `name` of another extension given to a
    /// post: the site approved both reading and assigning them.
    pub(crate) fn assign_taxonomy(&self, name: &str) -> Result<(), String> {
        self.read_taxonomy(name)?;
        allow(self.assign_taxonomies.contains(name), || {
            format!("taxonomy {name} is not in the manifest's [taxonomies] assign")
        })
    }

    /// Whether it reads the posts of other types for the person acting.
    pub(crate) fn reads_others(&self) -> bool {
        !self.other_posts.is_empty() || !self.post_types.is_empty()
    }

    /// Posts of its own types written in a request of the kind `name`.
    pub(crate) fn post_write(&self, name: &str) -> Result<(), String> {
        allow(self.post_writes.contains(name), || {
            format!(
                "posts are not written in a {name} request: not in the manifest's [capabilities] post_writes"
            )
        })
    }

    /// A request to, or a redirect through, `host`, its case ignored.
    pub(crate) fn host(&self, host: &str) -> bool {
        let host = host.to_ascii_lowercase();
        self.hosts
            .iter()
            .any(|granted| host_matches(granted, &host))
    }

    /// Whether `location` is a place the extension may send a visitor to:
    /// `https://` and a host of `[http] redirect_hosts`, read as a browser
    /// reads it. The host runs to the first `/`, `?` or `#`, and a location
    /// holding a space, a control character, a backslash (which a browser
    /// reads as `/`), a byte past ASCII, user information (`@`), a port or
    /// an address in place of a name is refused whole.
    pub fn redirects_to(&self, location: &str) -> bool {
        is_https_of(&self.redirect_hosts, location)
    }

    /// Whether `src`, the source of a script or style, is a file of another
    /// site the extension may load: `https://` and a host of `[assets]
    /// remote_hosts` (`remote_admin_hosts` on an hs-admin screen), read as
    /// [`Grants::redirects_to`] reads a location, so a space, a control
    /// character, a backslash, a quote or angle bracket, a byte past ASCII,
    /// user information, a port, a fragment or an address in place of a name
    /// refuses it whole. The path and query are not looked at, as only the
    /// host decides whose code it is.
    pub fn loads_from(&self, src: &str, admin: bool) -> bool {
        let granted = if admin {
            &self.remote_admin_hosts
        } else {
            &self.remote_hosts
        };
        !src.contains(['"', '\'', '<', '>', '`', '#']) && is_https_of(granted, src)
    }

    /// Whether the extension may put a script of its own on the request's
    /// page: anywhere off an hs-admin screen (`screen`), and on one only
    /// under `[admin] scripts`.
    pub(crate) fn admin_script(&self, screen: bool) -> Result<(), String> {
        allow(self.admin_scripts || !screen, || {
            ADMIN_SCRIPTS_REFUSED.into()
        })
    }

    /// The post type `name`, to register or read.
    pub(crate) fn post_type(&self, name: &str) -> Result<(), String> {
        allow(self.post_types.contains(name), || {
            format!("post type {name} is not in the manifest")
        })
    }

    /// The taxonomy `name`, to register.
    pub(crate) fn taxonomy(&self, name: &str) -> Result<(), String> {
        let mut wildcards = self.taxonomies.iter();
        let granted =
            self.taxonomies.contains(name) || wildcards.any(|entry| under_wildcard(entry, name));
        allow(granted, || {
            format!("taxonomy {name} is not in the manifest")
        })
    }

    /// The terms of the taxonomy `name`, to read: one it registers too.
    pub(crate) fn read_taxonomy(&self, name: &str) -> Result<(), String> {
        let granted = self.read_taxonomies.contains(name) || self.taxonomy(name).is_ok();
        allow(granted, || {
            format!("taxonomy {name} is not in the manifest's [taxonomies] read")
        })
    }

    /// What a user other than the current one may do.
    pub(crate) fn user_capabilities(&self) -> Result<(), String> {
        allow(self.capabilities_of_users, || {
            "[users] capabilities is not in the manifest".into()
        })
    }

    /// The users' public profiles, and with `login` their sign in names and
    /// when they registered.
    pub(crate) fn users(&self, login: bool) -> Result<(), String> {
        allow(self.profiles, || {
            "[users] profiles is not in the manifest".into()
        })?;
        allow(!login || self.logins, || {
            "[users] logins is not in the manifest".into()
        })
    }

    /// Any user listed, not only those the site shows its visitors,
    /// or those of its `[users] served` roles.
    pub(crate) fn user_queries(&self) -> Result<(), String> {
        self.users(false)?;
        allow(self.user_queries || !self.served_users.is_empty(), || {
            "[users] queries is not in the manifest".into()
        })
    }

    /// `wp_update_user()` of the profile field `field`.
    pub(crate) fn user_write(&self, field: &str) -> Result<(), String> {
        allow(self.user_writes.contains(field), || {
            format!("{field} is not under [users] write in the manifest")
        })
    }

    /// A change of a user's sign in name.
    pub(crate) fn login_write(&self) -> Result<(), String> {
        allow(self.login_write, || {
            "[users] login_write is not in the manifest".into()
        })
    }

    /// An account created with the role `role`.
    pub(crate) fn creates(&self, role: &str) -> Result<(), String> {
        allow(self.user_creates.contains(role), || {
            format!("role {role} is not under [users] create in the manifest")
        })
    }

    /// The roles whose users are given a new address or password.
    pub(crate) fn customers(&self) -> Result<&BTreeSet<String>, String> {
        allow(!self.customers.is_empty(), || {
            "changing another person's account is not under [users] customers in the manifest"
                .into()
        })?;
        Ok(&self.customers)
    }

    /// The roles whose users are deleted.
    pub(crate) fn deleted_customers(&self) -> Result<&BTreeSet<String>, String> {
        allow(!self.delete_customers.is_empty(), || {
            "deleting another person's account is not under [users] delete_customers in the manifest"
                .into()
        })?;
        Ok(&self.delete_customers)
    }

    /// The logged in user's own `field` changed.
    pub(crate) fn own_write(&self, field: &str) -> Result<(), String> {
        allow(self.own_writes.contains(field), || {
            format!("{field} is not under [users] own in the manifest")
        })
    }

    /// The flag `on` of `[users]`, named `key`.
    pub(crate) fn users_flag(&self, on: bool, key: &str) -> Result<(), String> {
        allow(on, || format!("[users] {key} is not in the manifest"))
    }

    /// Whether an account the extension creates may hold `cap`: `read`, the
    /// lowest user level, or a capability of the extension's own.
    pub fn modest(&self, cap: &str) -> bool {
        cap == "read" || cap == "level_0" || self.own_capability(cap)
    }

    /// Whether an account that holds `name`, a capability or a role, may do
    /// no more than one the extension creates.
    pub fn within(&self, name: &str) -> bool {
        self.modest(name) || name == LEAST_ROLE || self.user_creates.contains(name)
    }

    /// The user meta `key`: a profile's under `profiles`, its own under
    /// `[users] meta`, never a session, a password or a role.
    pub(crate) fn user_meta(&self, key: &str) -> Result<(), String> {
        allow(!secret_user_meta(key), || {
            format!("{key} is user meta no extension reads")
        })?;
        allow(plain_name(key), || {
            format!(
                "user meta {key} is not printable ASCII without a backslash or a space at an end"
            )
        })?;
        if PROFILE_META.iter().any(|own| own.eq_ignore_ascii_case(key)) {
            return self.users(false);
        }
        allow(named(&self.user_meta, key), || {
            format!("user meta {key} is not in the manifest's [users] meta")
        })
    }

    /// A REST route in `namespace`.
    pub(crate) fn rest(&self, namespace: &str) -> Result<(), String> {
        allow(self.rest.contains(namespace), || {
            format!("REST namespace {namespace} is not in the manifest")
        })
    }

    /// A shortcode `tag`.
    pub(crate) fn shortcode(&self, tag: &str) -> Result<(), String> {
        allow(self.shortcodes.contains(tag), || {
            format!("shortcode {tag} is not in the manifest")
        })
    }

    /// Reading its transients and own tables in `init`.
    pub(crate) fn init_read(&self) -> Result<(), String> {
        allow(self.init_reads, || {
            "[init] reads is not in the manifest".into()
        })
    }

    /// Whether the host checks WooCommerce's REST API keys for it: it is
    /// granted `[rest] api_keys` and the keys table.
    pub fn checks_api_keys(&self) -> bool {
        self.api_keys && self.database.own.contains(API_KEYS)
    }

    /// `$_SERVER`'s client address, user agent and referer.
    pub(crate) fn client(&self) -> Result<(), String> {
        allow(self.client, || {
            "[request] client is not in the manifest".into()
        })
    }

    /// `$_COOKIE[ $name ]`: a cookie it names, never WordPress's own.
    pub(crate) fn cookie(&self, name: &str) -> Result<(), String> {
        allow(!core_cookie(name) && named(&self.cookies, name), || {
            format!("cookie {name} is not in the manifest's [request] cookies")
        })
    }

    /// Setting the cookie `name`, and whether scripts may read it.
    pub(crate) fn set_cookie(&self, name: &str) -> Result<bool, String> {
        allow(
            cookie_name(name) && !core_cookie(name) && named(&self.set_cookies, name),
            || format!("cookie {name:?} is not in the manifest's [request] set_cookies"),
        )?;
        Ok(named(&self.script_cookies, name))
    }

    /// The request header `name`, its case ignored.
    pub(crate) fn read_header(&self, name: &str) -> Result<(), String> {
        allow(self.reads(name), || {
            format!("header {name:?} is not in the manifest's [headers] read")
        })
    }

    /// Whether it may read the request header `name`, its case ignored.
    pub fn reads(&self, name: &str) -> bool {
        listed(&self.read_headers, name) && !hidden(name)
    }

    /// Whether it may send the response header `name`, its case ignored.
    pub fn sends(&self, name: &str) -> bool {
        listed(&self.send_headers, name) && !kept(name)
    }

    /// `wp_hash()` with the scheme `name`: one the manifest names, and never
    /// WordPress's own, whatever the manifest says.
    pub(crate) fn hash_scheme(&self, name: &str) -> Result<(), String> {
        allow(!CORE_SCHEMES.contains(&name), || {
            format!("{name} is WordPress's own scheme")
        })?;
        allow(self.hash_schemes.contains(name), || {
            format!("hash scheme {name} is not in the manifest")
        })
    }

    /// The ids of `[admin]`: each of a widget or an item a letter, digit, `_`
    /// or `-` short of 64, and no widget one of core's; the settings screens
    /// those [`CORE_SETTINGS_SCREENS`] lists.
    fn check_admin(&self) -> Result<(), String> {
        let known = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-';
        let plain = |id: &str| (1..=64).contains(&id.len()) && id.bytes().all(known);
        let widgets = [(
            "dashboard_widgets",
            &self.dashboard_widgets,
            &CORE_WIDGETS[..],
        )];
        let nodes = [("bar_nodes", &self.bar_nodes, &CORE_BAR_NODES[..])];
        for (key, names, core) in widgets.into_iter().chain(nodes) {
            if let Some(name) = names.iter().find(|name| !plain(name)) {
                return Err(format!("[admin] {key} {name} is not an id"));
            }
            if let Some(name) = names.iter().find(|name| core.contains(&name.as_str())) {
                return Err(format!(
                    "{name} is of WordPress's own: [admin] {key} names its own"
                ));
            }
        }
        // A post type's key: lower case letters, digits, `_` and `-`, 20 at most.
        let type_key =
            |kind: &&String| !((1..=20).contains(&kind.len()) && kind.bytes().all(known));
        if let Some(kind) = self.meta_boxes.iter().find(type_key) {
            return Err(format!("[admin] meta_boxes {kind} is not a post type"));
        }
        // The Plugins menu is where an administrator refuses an extension.
        let entry = |name: &&String| {
            let known = |b: u8| b.is_ascii_alphanumeric() || b"_-.?=&".contains(&b);
            let named = |part: &str| !part.is_empty() && part.bytes().all(known);
            let parts = name
                .split_once('/')
                .filter(|(menu, _)| *menu != "plugins.php");
            name.len() > 200 || !parts.is_some_and(|(menu, item)| named(menu) && named(item))
        };
        if let Some(name) = self.hidden_items.iter().find(entry) {
            return Err(format!(
                "[admin] hidden_items {name} is not an entry of a menu extensions hide"
            ));
        }
        let screen = |name: &&String| !CORE_SETTINGS_SCREENS.contains(&name.as_str());
        match self.core_settings.iter().find(screen) {
            Some(name) => Err(format!(
                "[admin] core_settings {name} is not a screen extensions add to"
            )),
            None => Ok(()),
        }
    }

    /// A dashboard widget `id` the manifest names.
    pub(crate) fn dashboard_widget(&self, id: &str) -> Result<(), String> {
        allow(self.dashboard_widgets.contains(id), || {
            format!("dashboard widget {id} is not in the manifest's [admin] dashboard_widgets")
        })
    }

    /// The editor of the post type `kind` the manifest adds meta boxes to.
    pub(crate) fn meta_box(&self, kind: &str) -> Result<(), String> {
        allow(self.meta_boxes.contains(kind), || {
            format!("post type {kind} is not in the manifest's [admin] meta_boxes")
        })
    }

    /// An admin bar item `id` the manifest names.
    pub(crate) fn bar_node(&self, id: &str) -> Result<(), String> {
        allow(self.bar_nodes.contains(id), || {
            format!("admin bar item {id} is not in the manifest's [admin] bar_nodes")
        })
    }

    /// A core Settings screen `page` the manifest names.
    pub(crate) fn core_setting(&self, page: &str) -> Result<(), String> {
        allow(self.core_settings.contains(page), || {
            format!("settings screen {page} is not in the manifest's [admin] core_settings")
        })
    }

    /// The entry `item` of core's menu `menu` the manifest hides.
    pub(crate) fn hidden_item(&self, menu: &str, item: &str) -> Result<(), String> {
        let name = format!("{menu}/{item}");
        allow(self.hidden_items.contains(&name), || {
            format!("menu entry {name} is not in the manifest's [admin] hidden_items")
        })
    }

    /// `constant( $name )`: a constant the manifest names.
    pub(crate) fn constant(&self, name: &str) -> Result<(), String> {
        allow(self.constants.contains(name), || {
            format!("constant {name} is not in the manifest's [constants] read")
        })?;
        // The refusal of the manifest holds again at the read.
        allow(!hyscribe_config::secret_constant(name), || {
            format!("{name} is a secret: no extension reads it")
        })
    }

    /// `wp_insert_comment()` of a comment of type `kind`: one `[comments]
    /// types` names.
    pub(crate) fn comment_type(&self, kind: &str) -> Result<(), String> {
        allow(self.comment_types.contains(kind), || {
            format!("comment type {kind} is not in the manifest's [comments] types")
        })
    }

    /// The comments and the comment form of a page: `[comments] display`.
    pub(crate) fn comment_display(&self) -> Result<(), String> {
        allow(self.comment_display, || {
            "a page's comments need [comments] display in the manifest".into()
        })
    }

    /// `wp_set_comment_status()`: `[comments] status`.
    pub(crate) fn comment_status(&self) -> Result<(), String> {
        allow(self.comment_status, || {
            "changing a comment's status is not in the manifest's [comments] status".into()
        })
    }

    /// `wp_spam_comment()`, `wp_trash_comment()` and their reverses: under
    /// `[comments] status`, the comment types of its `types`.
    pub(crate) fn comment_marks(&self) -> Result<&BTreeSet<String>, String> {
        self.comment_status()?;
        Ok(&self.comment_types)
    }

    /// `wp_delete_comment()`: under `[comments] delete`, the comment types
    /// it may delete, those of its `types` WordPress has no use for itself.
    pub(crate) fn comment_deletes(&self) -> Result<BTreeSet<String>, String> {
        allow(self.comment_delete, || {
            "deleting a comment is not in the manifest's [comments] delete".into()
        })?;
        let core = ["comment", "pingback", "trackback"];
        let own = self.comment_types.iter();
        Ok(own
            .filter(|kind| !core.contains(&kind.as_str()))
            .cloned()
            .collect())
    }

    /// A file `path` within the uploads folder it places: one `[uploads]
    /// files` names, or a file right inside one of its `folders`.
    pub(crate) fn upload(&self, path: &str) -> Result<(), String> {
        let inside = |folder: &String| {
            let name = path
                .strip_prefix(folder.as_str())
                .and_then(|rest| rest.strip_prefix('/'));
            name.is_some_and(|name| !name.contains('/'))
        };
        let granted = self.upload_files.contains(path) || self.upload_folders.iter().any(inside);
        allow(granted && uploaded(path), || {
            format!("{path} is not a file the manifest's [uploads] grants")
        })
    }

    /// Whether `subdir` (`/woocommerce_uploads/2026/12`) is a granted folder
    /// or below one: steps of letters, digits, `.`, `_` and `-`, none
    /// hidden, at most 512 bytes.
    fn upload_subdir(&self, subdir: &[u8]) -> bool {
        let Some(path) = std::str::from_utf8(subdir)
            .ok()
            .and_then(|subdir| subdir.strip_prefix('/'))
        else {
            return false;
        };
        let plain = |step: &str| {
            let safe = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-');
            !step.starts_with('.') && step.bytes().all(safe)
        };
        let named =
            path.len() <= 512 && path.split('/').all(|step| !step.is_empty() && plain(step));
        let folder = |folder: &String| {
            let inside = path.strip_prefix(folder.as_str());
            inside.is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
        };
        named && self.upload_folders.iter().any(folder)
    }

    /// Whether `answer` to `apply_filters( 'upload_dir', $given )` is one
    /// the extension may give (SDK 0.8's `[uploads] folders`): the same
    /// array with `subdir` moved into a folder it is granted, `path` and
    /// `url` the base ones with that `subdir`; anything else it left as it
    /// was, so a filter cannot send an upload where the manifest does not
    /// name, nor change the base the files are kept under.
    pub(crate) fn upload_dir(&self, given: &Value, answer: &Value) -> bool {
        let field = |array: &Value, name: &str| -> Option<Vec<u8>> {
            array.get_str(name)?.as_bytes().map(<[u8]>::to_vec)
        };
        let (Some(basedir), Some(baseurl)) = (field(given, "basedir"), field(given, "baseurl"))
        else {
            return false;
        };
        let (Some(subdir), Some(path), Some(url)) = (
            field(answer, "subdir"),
            field(answer, "path"),
            field(answer, "url"),
        ) else {
            return false;
        };
        let same = |name: &str, kept: &[u8]| field(answer, name).is_some_and(|value| value == kept);
        same("basedir", &basedir)
            && same("baseurl", &baseurl)
            && answer.get_str("error") == given.get_str("error")
            && path == [&basedir[..], &subdir].concat()
            && url == [&baseurl[..], &subdir].concat()
            && self.upload_subdir(&subdir)
    }

    /// Whether `answer` to `apply_filters( 'wp_unique_filename', $name, $ext,
    /// $dir )` is one the extension may give: for a file in a folder it is
    /// granted, a plain name that keeps the extension.
    pub(crate) fn unique_filename(&self, ext: &Value, dir: &Value, answer: &Value) -> bool {
        let (Some(ext), Some(dir), Some(name)) =
            (ext.as_bytes(), dir.as_bytes(), answer.as_bytes())
        else {
            return false;
        };
        let (Ok(dir), Ok(name)) = (std::str::from_utf8(dir), std::str::from_utf8(name)) else {
            return false;
        };
        let granted = self.upload_folders.iter().any(|folder| {
            dir.ends_with(&format!("/{folder}")) || dir.contains(&format!("/{folder}/"))
        });
        let plain = !name.is_empty()
            && name.len() <= 255
            && !name.starts_with('.')
            && !name.contains(['/', '\\', '\0'])
            && !name.chars().any(char::is_control);
        granted && plain && name.as_bytes().ends_with(ext)
    }

    /// The file `path` of the uploads folder, `serve_folders`' folder and
    /// any depth below it, never a hidden step or an empty one.
    pub(crate) fn serve(&self, path: &str) -> Result<(), String> {
        let inside = |folder: &String| {
            path.strip_prefix(folder.as_str())
                .is_some_and(|rest| rest.starts_with('/'))
        };
        allow(
            uploaded(path) && self.serve_folders.iter().any(inside),
            || format!("{path} is not in a folder the manifest's serve_folders grants"),
        )
    }

    /// A file kept in a folder of its own, `folder/name` or one sub folder
    /// below it, `folder/sub/name`: the folder one of `[uploads] folders`, the
    /// longest that holds the path, and the rest one [`kept_place`] allows.
    /// The folder and the rest.
    pub(crate) fn kept(&self, path: &str) -> Result<(String, String), String> {
        // Of the granted folders that hold the path, the longest sorts last.
        let found = self.upload_folders.iter().rev().find_map(|folder| {
            let place = path.strip_prefix(folder.as_str())?.strip_prefix('/')?;
            kept_place(place).map(|_| (folder.clone(), place.to_string()))
        });
        found.ok_or_else(|| {
            format!("{path} is not a file of a folder the manifest's [uploads] folders names")
        })
    }

    /// A folder of its own to list: one of `[uploads] folders`, or a sub
    /// folder right below it that [`kept_sub`] allows. The folder and the sub
    /// folder.
    pub(crate) fn kept_folder(&self, path: &str) -> Result<(String, Option<String>), String> {
        if self.upload_folders.contains(path) {
            return Ok((path.to_string(), None));
        }
        let split = path.rsplit_once('/');
        let found =
            split.filter(|(folder, sub)| kept_sub(sub) && self.upload_folders.contains(*folder));
        found
            .map(|(folder, sub)| (folder.to_string(), Some(sub.to_string())))
            .ok_or_else(|| format!("{path} is not a folder the manifest's [uploads] grants"))
    }

    /// Whose files of the request it keeps, `[uploads] handle`: denied
    /// without either.
    pub(crate) fn upload_handlers(&self) -> Result<Uploaders, String> {
        let who = Uploaders {
            users: self.upload_handle.contains("users"),
            visitors: self.upload_handle.contains("visitors"),
        };
        allow(who.users || who.visitors, || {
            "files of a request are not kept: not in the manifest's [uploads] handle".into()
        })?;
        Ok(who)
    }

    /// `put-file` and `delete-file` of `path`: a file right inside one of
    /// `[uploads] folders` of a type `[uploads] write` names, by the end of
    /// its name: the folder and the name.
    pub(crate) fn upload_public(&self, path: &str) -> Result<(String, String), String> {
        let (folder, name) = self.kept(path)?;
        allow(!name.contains('/'), || {
            format!("{path} is not a file right inside a folder of [uploads] folders")
        })?;
        let kind = name.rsplit_once('.').map_or("", |(_, kind)| kind);
        allow(PUBLIC_TYPES.contains(&kind), || {
            format!(
                "{name} is not a file of a type that is written: {}",
                PUBLIC_TYPES.join(", ")
            )
        })?;
        allow(self.upload_write.contains(kind), || {
            format!("{kind} files are not in the manifest's [uploads] write")
        })?;
        Ok((folder, name))
    }

    /// The folders `[uploads] folders` names.
    pub(crate) fn upload_folder_names(&self) -> Vec<String> {
        self.upload_folders.iter().cloned().collect()
    }

    /// The contents of a file being uploaded: `[uploads] contents`.
    pub(crate) fn upload_contents(&self) -> Result<(), String> {
        allow(self.upload_contents, || {
            "reading the files people upload is not in the manifest's [uploads] contents".into()
        })
    }

    /// `wp_handle_sideload()` of bytes into `folder`, one of `[uploads]
    /// folders` or below it: `[uploads] sideload` and a folder of its own,
    /// never the media library's.
    pub(crate) fn upload_sideload(&self, folder: &str) -> Result<(), String> {
        allow(self.upload_sideload, || {
            "writing files from bytes is not in the manifest's [uploads] sideload".into()
        })?;
        allow(!folder.is_empty(), || {
            "a sideload names one of the manifest's [uploads] folders".into()
        })?;
        self.upload_target(folder)
    }

    /// The folder `folder` a request's file is kept in: none for the media
    /// library's own (`wp_upload_dir()`'s year and month), else a folder
    /// `[uploads] folders` names or one below it.
    pub(crate) fn upload_target(&self, folder: &str) -> Result<(), String> {
        let inside = |granted: &String| {
            folder == granted
                || folder
                    .strip_prefix(granted.as_str())
                    .is_some_and(|rest| rest.starts_with('/'))
        };
        let granted = folder.is_empty() || self.upload_folders.iter().any(inside);
        let bounded =
            folder.len() <= MAX_UPLOAD_PATH && folder.split('/').count() <= MAX_UPLOAD_STEPS;
        allow(
            (folder.is_empty() || uploaded(folder)) && granted && bounded,
            || format!("{folder} is not a folder the manifest's [uploads] grants"),
        )
    }

    /// A folder of its own, `[uploads] folders`.
    pub(crate) fn upload_folder(&self, folder: &str) -> Result<(), String> {
        allow(self.upload_folders.contains(folder), || {
            format!("{folder} is not a folder the manifest's [uploads] grants")
        })
    }

    /// `register_widget()` of the widget `id_base`, which the manifest names.
    pub(crate) fn widget(&self, id_base: &str) -> Result<(), String> {
        allow(self.widgets.contains(id_base), || {
            format!("widget {id_base} is not in the manifest")
        })
    }

    /// `register_post_status()` of the status `name`, which the manifest
    /// names.
    pub(crate) fn post_status(&self, name: &str) -> Result<(), String> {
        allow(self.post_statuses.contains(name), || {
            format!("post status {name} is not in the manifest")
        })
    }

    /// A page template file of the package, which the manifest names.
    pub(crate) fn template(&self, file: &str) -> Result<(), String> {
        allow(self.templates.contains(file), || {
            format!("template {file} is not in the manifest")
        })
    }

    /// Whether the request `queried` is of a page whose template this
    /// extension may take: an option of `[templates] pages` that the
    /// extension owns and that holds, as the request reads it, exactly the
    /// ID of the page the administrator approved, which is the page asked
    /// for. An option that was changed to another page since, by the
    /// extension or by anyone, takes nothing.
    pub(crate) fn takes_page(&self, queried: &crate::request::Queried) -> bool {
        let Some(page) = queried.page.filter(|page| *page > 0) else {
            return false;
        };
        let held = page.to_string();
        self.template_pages.iter().any(|option| {
            self.options.contains(option)
                && self.page_ids.get(option) == Some(&page)
                && queried
                    .options
                    .get(option)
                    .is_some_and(|value| value == held.as_bytes())
        })
    }

    /// The options a request must read to decide [`Grants::takes_page`]:
    /// those of `[templates] pages` that hold an approved page.
    pub(crate) fn page_options(&self) -> impl Iterator<Item = &String> {
        self.template_pages
            .iter()
            .filter(|option| self.options.contains(*option))
            .filter(|option| self.page_ids.get(*option).is_some_and(|page| *page > 0))
    }

    /// A page template's include of the theme's header or footer.
    pub(crate) fn theme_part(&self) -> Result<(), String> {
        allow(self.theme_part, || {
            "the theme's header and footer need [templates] theme_part".into()
        })
    }

    /// `blocks.compose`.
    pub(crate) fn render_blocks(&self) -> Result<(), String> {
        allow(self.render_blocks, || {
            "blocks rendered for a block need [capabilities] render_blocks".into()
        })
    }

    /// `wp_get_image_editor()`.
    pub(crate) fn images(&self) -> Result<(), String> {
        allow(self.images, || {
            "editing images is not in the manifest".into()
        })
    }

    /// `add_image_size( $name )`: a size the manifest names.
    pub(crate) fn image_size(&self, name: &str) -> Result<(), String> {
        allow(self.image_sizes.contains(name), || {
            format!("image size {name} is not in the manifest")
        })
    }

    /// `register_block_template()` of `slug`: one the manifest names.
    pub(crate) fn block_template(&self, slug: &str) -> Result<(), String> {
        allow(self.block_templates.contains(slug), || {
            format!("block template {slug} is not in the manifest")
        })
    }

    /// `block_templates::register_part()` of `slug`: one the manifest names.
    pub(crate) fn block_template_part(&self, slug: &str) -> Result<(), String> {
        allow(self.block_template_parts.contains(slug), || {
            format!("block template part {slug} is not in the manifest")
        })
    }

    /// `wp_mail()` with `attachments`, each a path under a granted folder
    /// and a file the extension keeps in one of its own `[uploads] folders`,
    /// `uploads/<folder>/<name>` or `uploads/<folder>/<sub>/<name>`, as
    /// [`Grants::kept`] allows.
    pub(crate) fn mail(&self, attachments: &[String]) -> Result<(), String> {
        allow(self.mail, || "mail is not in the manifest".into())?;
        let outside = attachments.iter().find(|path| {
            !relative(path)
                || !self.filesystem.iter().any(|folder| {
                    path.strip_prefix(folder.as_str())
                        .is_some_and(|rest| rest.starts_with('/'))
                })
        });
        if let Some(path) = outside {
            return Err(format!("{path} is not in a folder the manifest grants"));
        }
        let own = |path: &&String| {
            let rest = path.strip_prefix("uploads/");
            rest.is_some_and(|rest| self.kept(rest).is_ok())
        };
        let other = attachments.iter().find(|path| !own(path));
        other.map_or(Ok(()), |path| {
            Err(format!(
                "{path} is not a file of a folder the manifest's [uploads] folders names"
            ))
        })
    }
}

/// Whether the cookie or prefix `name` could name one of WordPress's own,
/// `*` among them.
fn core_cookie(name: &str) -> bool {
    let name = name.strip_suffix('*').unwrap_or(name).to_ascii_lowercase();
    CORE_COOKIES
        .iter()
        .any(|core| name.starts_with(core) || core.starts_with(name.as_str()))
}

/// Whether `name` is letters, digits, `_` and `-`: no byte of it is read
/// back as another, as `%` is and as PHP reads a dot.
fn cookie_name(name: &str) -> bool {
    let known = |b: u8| b.is_ascii_alphanumeric() || b == b'_' || b == b'-';
    (1..=128).contains(&name.len()) && name.bytes().all(known)
}

fn header_name(name: &str) -> bool {
    let known = |b: u8| b.is_ascii_alphanumeric() || b == b'-';
    (1..=64).contains(&name.len()) && name.bytes().all(known)
}

/// Whether `names` holds the header `name`, its case ignored.
fn listed(names: &BTreeSet<String>, name: &str) -> bool {
    names.iter().any(|held| held.eq_ignore_ascii_case(name))
}

/// Whether the request header `name` is one no extension reads.
fn hidden(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    HIDDEN.contains(&name.as_str()) || HIDDEN_PARTS.iter().any(|part| name.contains(part))
}

/// Whether the response header `name` is one no extension sends.
fn kept(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    KEPT.contains(&name.as_str())
        || name.ends_with("cdn-cache-control")
        || KEPT_PREFIXES.iter().any(|prefix| name.starts_with(prefix))
}

/// A path inside a folder: relative, no `..` or `.` step, no empty step,
/// no backslash, colon or NUL.
pub fn relative(path: &str) -> bool {
    !path.contains(['\\', ':', '\0'])
        && path.split('/').all(|step| !matches!(step, "" | "." | ".."))
}

/// Whether Windows keeps `name` as a file's own name: no drive or stream
/// colon, no trailing dot or space (which it drops), and no device name
/// (`CON`, `NUL`, `COM1`, `LPT1` and so on, with an extension too).
pub fn portable(name: &str) -> bool {
    const DEVICES: [&str; 6] = ["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$"];
    let stem = name.split('.').next().unwrap_or_default().trim_end();
    let stem = stem.to_ascii_uppercase();
    // Windows reads the superscript digits 1 to 3 as digits here.
    let digit = |n: &str| {
        let mut digits = n.chars();
        let one = digits
            .next()
            .is_some_and(|c| c.is_ascii_digit() || "¹²³".contains(c));
        one && digits.next().is_none()
    };
    let numbered = ["COM", "LPT"]
        .iter()
        .any(|device| stem.strip_prefix(device).is_some_and(digit));
    !name.contains(':')
        && !name.ends_with(['.', ' '])
        && !DEVICES.contains(&stem.as_str())
        && !numbered
}

/// Whether `folder` is one the host keeps private, under any letter case a
/// case-insensitive file system treats as the same name.
pub fn reserved(folder: &str) -> bool {
    ["sites", EXPORTS]
        .iter()
        .any(|reserved| folder.eq_ignore_ascii_case(reserved))
}

/// The longest name of a file an extension keeps.
const MAX_KEPT_NAME: usize = 128;

/// The bidirectional controls, which make a name read other than it is.
const BIDI: [char; 12] = [
    '\u{61c}', '\u{200e}', '\u{200f}', '\u{202a}', '\u{202b}', '\u{202c}', '\u{202d}', '\u{202e}',
    '\u{2066}', '\u{2067}', '\u{2068}', '\u{2069}',
];

/// Whether `name` is one a file an extension keeps may have: 1 to 128 bytes
/// of ASCII letters, digits, `.`, `_` and `-` (so `a.min.css`, which
/// `sanitize_file_name()` would mark as `a.min_.css`, stays as it always
/// was), or of UTF-8 that `sanitize_file_name()` leaves as they are; with no
/// separator, control or bidirectional character, no dot or space at either
/// end, no `..`, no name Windows keeps for a device, and neither the
/// folder's own `index.html` nor `.htaccess` in any letter case, so it names
/// a plain file of its folder and no path.
pub fn kept_name(name: &str) -> bool {
    let shown = |c: char| !c.is_control() && !BIDI.contains(&c) && !matches!(c, '/' | '\\');
    let ascii = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-');
    (1..=MAX_KEPT_NAME).contains(&name.len())
        && name.chars().all(shown)
        && !name.starts_with(['.', ' '])
        && !name.ends_with(['.', ' '])
        && !name.contains("..")
        && portable(name)
        && !folder_own(name)
        && (name.bytes().all(ascii)
            || hyscribe_image::upload::sanitize_file_name(name.as_bytes(), false) == name)
}

/// Whether `name` is the folder's own page or `.htaccess`, which keep it
/// from the web, in any letter case.
fn folder_own(name: &str) -> bool {
    name.eq_ignore_ascii_case("index.html") || name.eq_ignore_ascii_case(".htaccess")
}

/// The longest name of a sub folder of an extension's folder.
const MAX_KEPT_SUB: usize = 64;

/// Whether `sub` is one a sub folder of an extension's folder may have: 1 to
/// 64 ASCII letters, digits, `_` and `-`.
pub fn kept_sub(sub: &str) -> bool {
    let known = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-');
    (1..=MAX_KEPT_SUB).contains(&sub.len()) && sub.bytes().all(known)
}

/// Where a kept file lies below its folder: `name`, or `sub/name` one sub
/// folder down, as [`kept_sub`] and [`kept_name`] allow them; the sub folder
/// and the name.
pub fn kept_place(place: &str) -> Option<(Option<&str>, &str)> {
    match place.split_once('/') {
        None => kept_name(place).then_some((None, place)),
        Some((sub, name)) => (kept_sub(sub) && kept_name(name)).then_some((Some(sub), name)),
    }
}

/// Whether `folder` is one folder of its own in the uploads folder: one
/// plain step, never a year's of the dated uploads, the sites' or the
/// personal data exports'.
fn servable(folder: &str) -> bool {
    let year = folder.bytes().all(|b| b.is_ascii_digit());
    uploaded(folder) && !folder.contains('/') && !year && !reserved(folder)
}

/// The longest path, in bytes, and the most folders deep, a kept file's
/// folder may be, so a call cannot make thousands of directories.
const MAX_UPLOAD_PATH: usize = 200;
const MAX_UPLOAD_STEPS: usize = 8;

/// A path within the uploads folder an extension may name: relative, no
/// hidden step, so `.htaccess` stays the host's.
fn uploaded(path: &str) -> bool {
    relative(path) && path.split('/').all(|step| !step.starts_with('.'))
}

/// Whether `kind` is a comment type an extension may insert: a short name
/// of lowercase letters, digits, `-` and `_`, not one core keeps apart.
fn comment_type(kind: &str) -> bool {
    let plain = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_';
    !kind.is_empty()
        && kind.len() <= 20
        && kind.bytes().all(plain)
        && !matches!(kind, "note" | "reaction")
}

/// Refuses a meta key with a backslash, which a write strips after the key
/// was checked (`\_edit_lock` is stored as `_edit_lock`), or a control
/// character.
pub(crate) fn plain_key(key: &str) -> Result<(), String> {
    let odd = |b: u8| b == b'\\' || b.is_ascii_control();
    allow(!key.bytes().any(odd), || {
        format!("meta key {key:?} has a backslash or a control character")
    })
}

fn allow(granted: bool, why: impl FnOnce() -> String) -> Result<(), String> {
    if granted { Ok(()) } else { Err(why()) }
}

#[cfg(test)]
mod tests;
