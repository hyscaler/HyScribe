# 0032: Capability assignment for extensions

- Status: Accepted (2026-12-15), amended 2026-12-17, 2026-12-20, 2026-12-22 (`users.queries`), 2026-12-25 (the hooks an update adds, decided by the owner; a theme's permissions, accepted 2026-12-30) and 2026-12-31 (scripts on admin screens, decided by the owner)
- Date: 2026-12-15

## Context

An extension's grants are its manifest's `[capabilities]`, `[meta]`, `[taxonomies]`, `[rest]`, `[transients]`, `[roles]`, `[http]`, `[request]`, `[options]`, `[users]`, `[database]`, `[hooks]` and `[limits]` (docs/EXTENSIONS.md). What exists:

- Approval is all or nothing. Activation copies the installed manifest to `plugins/<id>/approved.ext.toml` (ADR 0022's 11.3 amendment). `hyscribe_ext::installed` marks a plugin `approved` only while the copy's grants and limits equal the installed manifest's, and the runtime loads it with the approved copy's grants. Any difference, fewer grants included, stops the extension until it is activated again
- The Plugins screen lists what a plugin asks for (`Grants::listed`) in HyScribe's part of the row, sensitive hooks apart, and activation approves the whole list (`activate_plugins` and a nonce, as PHP's `plugins.php`)
- An update whose grants differ from the approved ones is refused without `--allow-new-grants`, which installs it and leaves it stopped until activated again (ADR 0024's 2026-11-22 amendment)
- Every host function checks its grant in the store's state and answers `denied` otherwise; registrations happen in `init` only (ADR 0022)
- An extension adds and removes its own roles and gives its own capabilities to any role, written as `WP_Roles` writes `{prefix}user_roles` (`[roles]`, SDK 0.2 and 0.8). Its own capabilities may also be mapped to core capabilities through `auth::map_meta_cap`, as Contact Form 7 maps `wpcf7_edit_contact_form` to `publish_pages`
- An admin page carries the capability it was added with, checked by the host as `user_can_access_admin_page()` does; a REST route's permission callback is the extension's own code
- `DB_EXTENSION_USERS` (ADR 0025) gives each extension with a `[database]` grant its own database account where the site's account may create one. It becomes `off` by default, so the SQL checker and the approved grants are the limit on what an extension's statements reach

The owner decided capability assignment by the site's owner, in three parts: approve or refuse each grant on install, activation and update; change grants later from a screen of each plugin; and choose which roles may use what a plugin adds, stored only in data PHP WordPress also accepts.

## Decision

### The unit of decision: one grant item

A grant item is one entry of what the Plugins screen lists: one name of a list, one boolean, the plain hooks as a whole, or the limits as a whole. Each item has a stable name, used by the screens, the command line and the stored decisions:

- `<table>.<key>:<name>` for a name of a list: `capabilities.options:wpcf7`, `meta.keys:_form`, `http.hosts:www.google.com`, `hooks.sensitive:map_meta_cap`, `database.write:wc_orders`, `rest.namespaces:contact-form-7/v1`
- `<table>.<key>` for a boolean: `capabilities.mail`, `request.client`, `init.reads`, `users.profiles`, `users.logins`, `users.queries`, `users.login_write`, `users.sign_in`, `users.sessions`, `users.log_out`, `database.personal`, `database.alter`
- `hooks` for the plain hooks, `[hooks] actions`, `filters` and `shortcodes` together, as one item
- `limits` for the `[limits]` table as one item (it asks for something only when it sets a limit other than its default)

Plain hooks are one item (owner, 2026-12-15): a port's actions, filters and shortcodes work together, refusing one of them (an `init` action, say) usually leaves the port doing nothing, and a port may hold dozens. Sensitive hooks stay one item each, as each changes who is logged in, what they may do or what is filtered.

### Mandatory items

An item is mandatory when refusing it refuses the plugin: the screens show it checked and disabled, and refusing it on the command line is refused with the reason.

- **`limits`** is always mandatory when the manifest asks for limits other than the defaults (a `[limits]` table of default values asks nothing): ADR 0022 lets an extension never run with less than it was built to expect without saying so, and a limit cut back would turn into timeouts that disable the extension
- **`[extension] requires`**, a new manifest key (SDK 0.9): an array of item names the author declares the port cannot work without, for example the option that holds its settings or the own table its data lives in. Every name must be an item of the same manifest, else the package is refused at install. The registry's review checks that `requires` is no longer than the port needs
- Nothing else is mandatory. A plugin with every optional item refused still activates and loads, and does what its mandatory items let it do
- A package built for an SDK before 0.9 has no `requires`, and every item of it but `limits` is optional (owner, 2026-12-15): ports already meet `denied` and `failed` wherever a host call fails, as with `HTTP_OUTBOUND` off

### How a refused item behaves at each call site

A refused item is withheld by the host. Two rules hold for every call site:

- **Registrations are dropped.** A registration in `init` of a name the manifest grants but the site refused answers success and is not registered, so a port's `init` never fails because of a refusal. The site then behaves as a PHP site where that registration was never made (or was removed by another plugin's `remove_action()`, `remove_shortcode()` or `rest_endpoints` filter). A registration of a name the manifest does not grant at all still answers `denied`, as today: that is a bug in the port, not the owner's choice
- **Calls answer `denied`.** Any other host call of a refused item answers `sdk-error.denied`, as an ungranted call does today, and the SDK's wrappers turn it into the value PHP's function answers when it fails. A refusal is never a fault: it does not count towards disabling the extension, and it is logged once a request at the `debug` level only

Each item, refused:

| Item | Refused |
| --- | --- |
| `hooks` | every plain callback is dropped; each hook runs without it. A cron event of a refused hook is not fired and `cron::schedule` of it answers `false`, as `wp_schedule_event()` answers when a `pre_schedule_event` filter refuses it |
| `hooks` (shortcodes) | dropped; `[tag]` prints as text, as PHP prints an unregistered shortcode |
| `hooks.sensitive:<hook>` | dropped, as a plain hook; firing it from the extension answers `denied` |
| `capabilities.options`, `options.read` | `get_option()` answers the default, `update_option()`, `add_option()` and `delete_option()` answer `false`; `register_setting()` of it is dropped, so a save through `options.php` ignores the field as PHP ignores an unregistered one |
| `capabilities.post_types`, `taxonomies.write` | the registration is dropped: the posts and terms stay in the database, hidden as PHP hides them when the plugin is inactive; a query naming the type reads nothing |
| `capabilities.post_writes` | a post or term write of the extension's own types in a request of the kind (a REST route, a page view, an hs-admin screen) answers `denied` and writes nothing; the Plugins screen's actions and the cron keep theirs |
| `taxonomies.read`, `meta.read`, `users.meta` | reads answer as for a key or taxonomy with no value |
| `meta.keys` | reads answer empty, writes `false`; `register_meta()` of it is dropped |
| `rest.namespaces` | every route of the namespace is dropped; a request answers `rest_no_route` (404), as PHP without the plugin |
| `capabilities.mail` | `wp_mail()` answers `false`, as PHP answers when `pre_wp_mail` returns `false`; nothing is sent and `wp_mail_failed` does not fire |
| `capabilities.serve_folders` | `files::serve` of a file in it, on a page view or an admin page's `load` action, answers `denied` and nothing is sent, as PHP without the plugin has no such download |
| `capabilities.render_blocks` | `blocks::compose` answers `denied`: the block prints what its callback answers alone |
| `capabilities.filesystem` | a mail naming an attachment under the folder answers `false`, as PHP's `wp_mail()` answers when PHPMailer cannot attach the file |
| `transients.names`, `transients.site` | `get_transient()` answers `false`, `set_transient()` and `delete_transient()` answer `false` |
| `roles.names` | `add_role()` answers null, `remove_role()` changes nothing |
| `roles.capabilities` | `add_cap()` and `remove_cap()` of it change nothing; a `map_meta_cap` mapping of it is dropped, so a check of the capability answers `false` for every user (no role holds a capability nobody may give) |
| `roles.copy_from` | `roles::add_from` and `roles::sync` from it answer false and change nothing (amendment 2026-12-17) |
| `http.redirect_hosts` | `rewrite::redirect` of a location on the host goes through `wp_safe_redirect()`'s check of the site's host: hs-admin, as for any host not approved (ADR 0034) |
| `comments.client` | `preprocess_comment` and `pre_comment_approved` are handed the comment's data without `comment_author_IP` (ADR 0034) |
| `comments.display` | `comments_template`, `wp_list_comments`, `paginate_comments_links` and `comment_form` are refused |
| `http.hosts` | the request answers PHP's `WP_Error` for a blocked host, `http_request_failed` with "User has blocked requests through HTTP.", as `WP_HTTP_BLOCK_EXTERNAL` answers |
| `request.client` | the address, user agent and referer answer empty, as PHP answers when `$_SERVER` lacks them |
| `init.reads` | `transients::get` and `db::query` in `init` answer `failed` as they always did there ("runs in a request, not in init") |
| `request.cookies` | the cookie reads as absent |
| `users.profiles`, `users.logins` | reads answer as for a user the site does not show (`false`) |
| `users.queries` | `get_users()` without `has_published_posts` and `WP_User_Query` answer `denied` and nothing is read; the list of published authors stays (SDK 0.9). Approved, they still answer only while the person acting may list users, and tell or search an address only with `database.personal` approved too and a sign in name only with `users.logins` |
| `users.write:<field>` | `users::wp_update_user` naming the field answers `denied` and writes nothing (SDK 0.9) |
| `users.login_write` | `users::update_login` answers `denied`; no login changes and no session ends (SDK 0.9) |
| `users.create:<role>` | `users::wp_insert_user` with the role answers `denied` and no account is made (SDK 0.9) |
| `users.own:<field>` | `users::update_own_account` naming the field answers `denied` and writes nothing (SDK 0.9) |
| `users.sign_in` | `users::wp_signon` answers `denied`: no password is checked and no one is signed in (SDK 0.9) |
| `users.sessions` | `users::start_session` answers `denied`: an account made at checkout signs in with its password afterwards (SDK 0.9) |
| `users.log_out` | `users::wp_logout` answers `denied` and the session stays; WordPress's own logout link still ends it (SDK 0.9) |
| `constants.read` | `constant()` of it answers `denied`, as for a constant the manifest does not name |
| `comments.types` | `comments::insert` and `comments::new` of a comment of the type answer `denied`; no comment is written. A `preprocess_comment` callback giving a comment the type leaves it the type it had |
| `uploads.files`, `uploads.folders` | `uploads::copy_file`, `insert_attachment` and `protect_folder` of it, and `files::list`, `read`, `append`, `keep_upload` and `remove` of a file in a folder, answer `denied`; nothing is written |
| `uploads.handle` | `uploads::handle_upload` and `media_handle_upload` answer `denied` for the users or visitors withheld; nothing is written. `visitors` lets anyone, with no capability, keep files in the uploads folder and, through `media_handle_upload`, add attachments to the media library; the calls check no nonce, which the extension's form does |
| `capabilities.hash_schemes` | `wp_hash()` with the scheme answers `denied`; the SDK answers an empty string, which verifies nothing |
| `capabilities.images` | Each call of the image editor (SDK 0.9) answers `denied`; nothing is read or written |
| `capabilities.image_sizes` | `add_image_size()` of the name answers `denied` and the size is not registered, as PHP without the plugin has no such size |
| `widgets.registers` | `widgets::register` of the `id_base` answers success and drops the registration; every saved `id_base-N` is skipped by `dynamic_sidebar()`, as PHP skips the widgets of a plugin that is not active |
| `post_statuses.registers` | `content::register_post_status` of the name answers success and drops the registration, as PHP without the plugin has no such status |
| `templates.own` | `plugin_templates::add` of the file answers success and drops it, so a `template_include` answer naming it leaves the theme's template, as PHP's loader includes the theme's when the plugin is not active |
| `templates.theme_part` | `plugin_templates::theme_part` answers `denied`; a template that includes the theme's header and footer prints without them |
| `capabilities.block_templates` | `register_block_template()` of the slug answers success and the template is not registered, so the theme's own template of the slug, or the next of the hierarchy, is served |
| `capabilities.block_template_parts` | `block_templates::register_part()` of the slug answers success and the part is not registered, so no block of the plugin's theme shows it |
| `database.own` | `db::delta` answers `failed`; statements naming the table answer `false` with `last_error` saying the table is not granted |
| `database.read`, `database.write` | statements naming the table (or writing it, for `write` refused and `read` approved) answer `false` with `last_error`, as `$wpdb` answers a refused statement |
| `database.personal` | the personal columns are left out of the derived tables, as without the grant today |
| `database.indexes:<table>.<name>(<columns>)` | `db::add_index` of it answers `denied` and nothing is added to the core table; the plugin's statements run without the index, slower, as PHP's run when its `ALTER TABLE` failed |
| `database.alter` (2026-12-28, accepted 2026-12-30) | `db::alter` answers `denied` and changes nothing, and `db::drop_table` serves `uninstall` alone |

The effective grants are built from nothing, not cut down from the manifest: only what an approved item names is copied over (and `plugin_file`, which is no grant). A grant that no item names is therefore refused, so a grant added to the manifest format cannot be given by oversight; the build stops until the new grant is made an item.

A grant that needs another goes with it: the effective grants never hold what the manifest checks refuse at install, and those checks are the rules used, not a second list. Today there are three such rules. `database.read:users` needs `users.profiles`, so with `users.profiles` refused the read of `users` is dropped too (and the Plugins screen says so next to the item), and when `database.read:users` is mandatory the plugin is refused with that reason instead. A `request.script_cookies` name needs the `request.set_cookies` item that covers it, and a `users.create` role the `roles.names` item of that role (`subscriber` needs none), and each goes the same way. The same holds for a plain hook that is plain only because an option is granted (`pre_option_ext` with `capabilities.options:ext`): refusing the option drops the hook, as the checks would otherwise refuse the plugin. A new rule of that kind is added in the grants' check and reaches the items with it.

A refused item never makes the host write anything of its own: the only data written is what the port writes through its approved items, which is data the PHP plugin writes when the same calls fail in PHP. The test plan below checks this against PHP.

### Where decisions are stored

In the plugin's folder, never in the database (ADR 0003), as `approved.ext.toml` and `faults.txt` are today.

- `plugins/<id>/grants.txt` replaces `approved.ext.toml`. UTF-8 text, one record a line, fields separated by one space:

```
hyscribe-grants 1
package contact-form-7 5.9.0 <sha256 of the manifest> contact-form-7/wp-contact-form-7.php
approve capabilities.options:wpcf7 1797465600 1
refuse http.hosts:www.google.com 1797465600 1
approve limits 1797465600 1
```

- The header names the format. `package` names the manifest the decisions were last made against, by id, version and SHA-256, and the plugin file it stood in for, which `hyscribe plugin delete` checks `active_plugins` for as it checked the approved copy's. Each decision is `approve` or `refuse`, the item, the time and the deciding user's ID (`0` for the command line)
- An item of the installed manifest with no line is pending, and a pending item is withheld like a refused one. A line naming an item the installed manifest no longer has is dropped at the next write
- Read strictly, like `faults.txt`: at most 64 KiB and one line per item; an unknown record, an item name that does not parse, two lines for one item, or a missing header makes the whole file unreadable, and an unreadable file counts as every item refused, which stops a plugin with mandatory items (fail closed, logged, and the Plugins screen says so). The reader gets a fuzz target, `ext_grants`
- Written whole: a new file in the same folder, mode `0600`, flushed and renamed over the old one, under the extension's lock
- The package format already allows nothing at the top of a package but its own entries; `grants.txt` joins `faults.txt`, `origin.txt` and `upgraded.txt` among the names no package may carry
- **Migration.** A folder with `approved.ext.toml` and no `grants.txt` is read once as every item of the approved copy approved and every other item of the installed manifest pending; `grants.txt` is written and `approved.ext.toml` deleted at the first write of decisions. A plugin approved today keeps running with the same grants

The runtime loads an extension with its effective grants: the installed manifest's items less the refused and pending ones. Each `Grants` field is filtered by item, and the runtime's version check adds `grants.txt`'s device, inode, size and time to those it watches, so a decision takes effect at the next request. With `DB_EXTENSION_USERS` on, the extension's account is made from the effective `[database]` grants, and made again after any change to them.

### Activation, install and update

- **Install** (command line or Add Plugins) records no decisions. It prints, or the result page shows, each item with its name and whether it is mandatory
- **Activation** with any pending item goes to the plugin's permissions screen first (below). Activation proper (ADR 0022's 11.3 amendment) runs only once no mandatory item is refused or pending; its `activate` export runs with the effective grants. Activating again re-enables a disabled extension as before and does not ask again for items already decided
- **Deactivation** keeps `grants.txt`, so activating again does not ask again. `hyscribe plugin delete` removes it with the folder
- **An update with more.** An update whose manifest adds items installs with them pending. The extension keeps running on its effective grants, which hold none of the new items, unless a new item is mandatory: then it stops, as today's all or nothing update stops it, until the item is approved. The Plugins screen's HyScribe part of the row says "This update asks for N new permissions" with a link to the permissions screen
- **An update with fewer.** Lines for items the new manifest lacks are dropped; nothing stops
- **`--allow-new-grants` keeps its meaning narrowed:** without it, an update whose new items include a mandatory one is refused, since it would stop the plugin; with it, the update installs and the plugin stops until the item is approved. An update adding only optional items needs no flag
- **Limits raised by an update** are a change to the mandatory `limits` item: its decision is dropped and the item is pending, so the plugin stops until it is approved, as ADR 0022 asks

### The command line

The operator at the server's command line is trusted as today; no password is asked.

- `hyscribe plugin grants <id>` lists each item, its state (approved, refused, pending), whether it is mandatory, and its description as the screen words it
- `hyscribe plugin grants <id> --approve <item>... --refuse <item>...` records decisions; `--approve-all` and `--refuse-optional` decide every pending item at once (`--refuse-optional` approves the mandatory ones). Refusing a mandatory item is refused with the reason. `hooks` names the plain hooks, and a group of the form `http.hosts:*` names every item of a list
- `hyscribe plugin activate <id> [--approve ...] [--refuse ...] [--approve-all]` and `hyscribe plugin deactivate <id>` run the Plugins screen's activation and deactivation, writing `active_plugins` and `recently_activated` row for row as the screen does (write oracle `admin-plugins-*`). Activation with a pending item and no flag that decides it is refused, listing what is pending
- `hyscribe plugin install` and `update` print each item; `update` also prints what is new and which of the new items are mandatory. `--allow-new-grants` as above
- `hyscribe plugin roles <id>` lists the plugin's own capabilities against the roles; `hyscribe plugin roles <id> --give <role>:<capability>... --take <role>:<capability>...` writes them as the roles screen does

### The screens in hs-admin

Following ADR 0008: wp-admin's markup and classes, under `/hs-admin/`, URLs without `.php`. Two screens are new, reached from the Plugins screen and from no menu item, as PHP reaches `plugin-editor.php` or `update.php` from a row.

- **Plugins screen.** Each extension's row gets the row actions `Permissions` and `Roles` (through `plugin_action_links`, as a PHP plugin adds its `Settings` link). HyScribe's part of the row says how many items are refused and how many are pending, instead of today's whole list, which moves to the permissions screen
- **Permissions** (`/hs-admin/plugin-permissions?plugin=<file>`): `div.wrap`, `h1` "Permissions for <name>", then one `table.form-table` section per kind, the headings as `Grants::listed` names them ("Options", "Sends requests to", "Tables it writes"). Each row is a `fieldset` of checkboxes, one an item, each with its description and a `p.description` for core tables and personal data in words, as ADR 0025 words them. Mandatory items are checked and `disabled`, with "Required by this plugin". Sensitive hooks are in their own section inside `div.notice.notice-warning.inline` with ADR 0022's warning. Pending items carry `span.update-plugins`' count style beside the section heading. The form ends with `submit_button()`'s markup: "Save Changes", or "Activate with these permissions" when reached from Activate
- **Defaults for pending items.** Pending items are shown unchecked when they are sensitive hooks, `http.hosts`, `capabilities.mail`, `request.client`, `users.logins`, `users.queries`, `users.write`, `users.login_write`, `database.personal`, `database.indexes`, `database.alter`, `uploads.handle:visitors`, a core table under `database.write`, or a `roles.copy_from` of the administrator or of a role holding `manage_options`, `edit_users`, `promote_users`, `unfiltered_html`, `install_plugins`, `edit_plugins` or `activate_plugins`, and checked otherwise; nothing is decided until the form is saved
- **Roles** (`/hs-admin/plugin-roles?plugin=<file>`): `div.wrap`, `h1` "Roles for <name>", a short paragraph saying the choice is saved in the site's roles and kept by PHP WordPress, then a `table.wp-list-table.widefat.fixed.striped` with one row per capability and one column per role, as `WP_Roles` names them, with a checkbox in each cell (`th.check-column`'s markup). Each capability row says what it opens: the admin pages added with it, by title, and settings pages. Below, read only, the capabilities its pages need that it cannot assign (see below), each with the reason
- The two screens share a `nav-tab-wrapper` (`Permissions | Roles`), as Site Health's tabs do
- Every string the screens print from a manifest, a page title or a role name goes through `esc_html` or `esc_attr`

### The role mapping

What may be assigned is the plugin's own primitive capabilities, those a role must hold for a check to pass:

- The names under `[roles] capabilities` that are exact, the names matching its prefix entries found in any role of `{prefix}user_roles`, and the capabilities its admin pages and `register_setting()` calls name, when they are its own
- Leaving out every capability the extension maps with `auth::map_meta_cap`: a mapped capability is never checked against a role, so assigning it would do nothing. The screen lists it read only, as "Follows <core capabilities>"
- Leaving out core capabilities: an admin page added with `manage_options` lists "Needs Manage options, which only Users and roles may change", read only. Giving a role a core capability is a site wide change outside a plugin's scope

**Storage.** A choice is written to `{prefix}user_roles` by `hyscribe-write`'s roles writer, exactly as `WP_Roles::add_cap( $role, $cap, true )` and `WP_Roles::remove_cap( $role, $cap )` write it (the capability added as `true`, or its key removed), as role editor plugins such as Members and User Role Editor write it. Nothing else is written. A user's own capabilities (`{prefix}capabilities` user meta) are never touched.

**The owner's choice wins over the plugin.** A port may call `add_cap` again on activation or `upgrade`, as Yoast SEO does. The owner's choices are also recorded in `plugins/<id>/roles.txt` (the format of `grants.txt`: `give <role> <capability> <time> <user>` and `take ...`), and the host answers `denied` to the extension's `add_cap` or `remove_cap` that would undo one, so the plugin cannot take back what the owner decided. A capability the owner never touched stays the plugin's to manage.

**Switching back.** `{prefix}user_roles` holds only what `WP_Roles` writes, so PHP WordPress reads the roles as saved, and the PHP plugin checks the same primitive capabilities its port checks, so the same roles reach the same pages. `roles.txt` and `grants.txt` are HyScribe's and PHP never reads them: switched back, the PHP plugin runs with everything PHP gives it (PHP has no sandbox), and may add its capabilities back on its own activation, as it would on a PHP site with a role editor. The switch back suite checks both.

### Threat model

- **A plugin approving its own grants.** `grants.txt` and `roles.txt` live in the plugin's folder, which no extension can write: a component reads no files, the package format refuses the names, and install keeps them through the swap as it keeps `faults.txt`. An extension's `options` grant cannot name a HyScribe file, and no option holds a decision
- **A plugin's admin page posting the forms.** An extension's admin page prints its own markup and scripts in hs-admin's origin, as a PHP plugin's page does, so its script can read the screens' nonces and post them with the administrator's cookies. Nonces alone therefore do not protect an increase. Every save that approves an item (a sensitive hook included) or gives a role a capability asks for the administrator's password, checked as browser install checks it (ADR 0024's 2026-12-09 amendment): within the login limits of ADR 0018, a wrong password counting as a failed login. Refusing an item or taking a capability from a role never asks for it (owner, 2026-12-15), as reducing a plugin's reach is what a hijacked session can do least harm with
- **A stale form.** The form posts the SHA-256 of the manifest it showed; a save against another (an update installed in between) is refused and the screen shown again, so no decision applies to an item the administrator did not see
- **CSRF.** POST only; a nonce of each screen and plugin (`plugin-permissions_<file>`, `plugin-roles_<file>`) checked with `check_admin_referer()`'s rules; the screens send hs-admin's `frame-ancestors 'self'`; the login cookies are hs-admin's as today
- **Who may open the screens.** Permissions: `activate_plugins`, the capability that already approves grants at activation; Roles: `activate_plugins` and `promote_users`, as both change what users may do. Both are core primitive capabilities. An extension cannot map them (its `map_meta_cap` answers only for its own capabilities), cannot be given them by a role (its `[roles] capabilities` names no core capability but `read` and `view_site_health_checks`), and `user_has_cap` is a sensitive hook the owner sees apart
- **Escalation through roles.** The roles screen gives only the plugin's own primitive capabilities, so no choice there raises a user above what core grants; what a capability opens is the plugin's pages and routes, which the screen names. Giving one to `subscriber` is the owner's choice and is shown with a warning, as the screen lists everyone who can then reach a page
- **Escalation through updates.** New items are pending, and pending is refused, so an update never gains reach by itself; a raised limit stops the plugin until approved
- **A refusal as an attack.** Refusing a security plugin's sensitive hooks (a refused `authenticate` hook can switch off a second factor) weakens the site. It needs the nonce and `activate_plugins` but no password, as the owner decided; it is logged, and the Plugins screen's row says the item is refused
- **The database.** With `DB_EXTENSION_USERS` off by default, the SQL checker is the only wall and it enforces the effective `[database]` grants; with accounts on, they are made from the same effective grants, so a refused table is refused twice
- **Audit.** Every decision is logged with the user, the plugin, the item and the outcome, and kept in `grants.txt` and `roles.txt` with its time and user

### Themes

A classic theme's grants (ADR 0023) keep whole approval at activation: a theme is all its templates, and the Themes screen has no row for per item decisions. The same file format serves them if that changes. (The last 2026-12-25 amendment proposes that it does.)

## Test plan

Every part with tests in the same change, 100% lines and regions, no surviving mutants (ADR 0007), over MariaDB and MySQL.

**Units (`hyscribe-ext`).**

- `grants.txt` and `roles.txt`: the reader and writer round trip; every malformed line, oversize file and duplicate item fails closed; fuzz targets `ext_grants` and `ext_roles`
- Item names: every manifest key yields its items and back; `requires` naming an item the manifest lacks refuses the package
- Effective grants: the installed manifest less refused and pending items, for every `Grants` field; an item outside the manifest is never effective whatever `grants.txt` says
- Migration from `approved.ext.toml`

**The runtime, through the test extension.**

- For every item kind, refused: the registration is dropped (the hook not run, the route `rest_no_route`, the shortcode as text) or the call answers `denied`, and no fault is counted
- A name outside the manifest still answers `denied` at registration
- A refusal matrix: the test extension activated with each optional item refused in turn, its pages, routes, admin pages, Ajax actions and cron run with no trap and no fault
- A decision takes effect at the next request; a mandatory item refused stops the plugin; the update cases (more optional, more mandatory, fewer, raised limits)

**Against PHP, the oracle.** The plugin the test extension stands in for, `reference/plugins/hyscribe-test`, learns an option `ext_refused` naming items, and reproduces each refusal as PHP would meet it: a dropped registration is not made; a refused call is answered by PHP's own short circuits (`pre_http_request` with `WP_HTTP_BLOCK_EXTERNAL`'s error, `pre_wp_mail` answering `false`, `pre_option_*` answering the default, `pre_schedule_event` refusing, `rest_endpoints` without the namespace).

- `reference/grants/golden.sh`: pages, REST answers and admin pages with each refusal, into `crates/hyscribe-http/tests/golden/extension-refused.tsv`
- `reference/writes/golden.sh admin-plugins-activate-refused-<item>`: the rows activation and a request write with each refusal, so no refusal writes a row PHP would not
- `reference/writes/golden.sh admin-plugin-roles-give` and `-take`: `{prefix}user_roles` as `WP_Roles::add_cap()` and `remove_cap()` write it for the roles screen's saves
- `reference/plugins/golden.sh` variants `x32roles`: the stand-in's admin page and settings page as an editor given its capability and not, against `extension-admin.tsv`'s cases
- The screens' parts that are PHP's: the form table rows, the list table's header and check column, `submit_button()`, the nonce fields and the password form, recorded from PHP into `crates/hyscribe-admin/tests/golden/plugin-permissions-parts.tsv`; the screens themselves have no PHP page and are compared by their parts, with the screenshot suite's `expected.list` naming them

**Security.**

- Each screen refuses a user without its capability (an editor, a subscriber), a GET save, a missing or wrong nonce, a stale manifest hash and, where asked for, a wrong password, which counts as a failed login and meets the lockout
- A save from an extension's admin page script without the password approves nothing
- A package carrying `grants.txt` or `roles.txt` is refused
- The roles screen refuses a core capability, a mapped capability and another plugin's capability, posted by hand
- The extension's `add_cap` undoing an owner's choice answers `denied`
- With `DB_EXTENSION_USERS` on, the account follows a refused table (`hyscribe-db`)

**Command line.** `plugin grants`, `activate`, `deactivate` and `roles`, each flag and refusal, in `crates/hyscribe/src/tests.rs`.

**Switch back.** `reference/switch-back/actions.list` gains a refusal and a role choice; `check.php` asserts PHP loads with the roles as saved, `get_role( 'editor' )->has_cap()` answers the choice, and the stand-in's admin page opens for the editor given the capability.

## Consequences

- The owner decides each item; a plugin runs with what was approved and degrades where it was refused, without a fault
- Updates that ask for more no longer stop a plugin unless what they add is mandatory
- Ports must handle `denied` on every optional item as their PHP plugin handles the same call failing; the registry's review checks `requires` and a refusal matrix of each port
- Two files join the plugin's folder, read strictly and fuzzed; `approved.ext.toml` goes after its migration
- The role mapping writes only `{prefix}user_roles` as `WP_Roles` writes it, so PHP WordPress reads it after a switch back
- The command line gains `plugin grants`, `activate`, `deactivate` and `roles`
- docs/EXTENSIONS.md (the manifest's `requires`, the refusal table), docs/SECURITY_MODEL.md (per item approval, the password check), docs/ADMIN.md (the two screens) and docs/CLI change with the implementation

## Amendment 2026-12-17: what is built, provisioning and updates

### Built

- `grants.txt` as above, read without following links, written whole with mode `0600` under the install lock, and carried through an install's swap. The fuzz target `ext_grants` reads it
- The runtime runs each plugin with its effective grants, built from nothing as above. A plugin with a mandatory item withheld does not load, and its fault says which item and that it is approved on the plugin's Permissions screen
- Activation goes to the Permissions screen while any item is pending, or while the plugin would not run with what is decided; with nothing pending it activates directly, as before
- The Permissions screen (`/hs-admin/plugin-permissions?plugin=<file>`): `h1` "Permissions for <name>", one `table.form-table` row per heading with a checkbox per item, mandatory items checked and disabled with "Required by this plugin", pending ones marked "Not yet decided" and checked by the defaults above, the sensitive hooks' warning in `div.notice.notice-warning.inline`, the password field, and "Save Changes" or "Activate with these permissions". A save that approves anything not approved before asks for the password, checked as browser install and the login check it; one that only refuses does not. The screen and its save answer only a user with `activate_plugins`, as `plugins.php` dies first for anyone else; the save is POST only, checks the nonce `plugin-permissions_<file>`, refuses a stale manifest hash, logs each decision with the user, and makes an active plugin's database account again for the new tables
- The Plugins screen's row keeps PHP's row actions; HyScribe's part of the row links the Permissions screen and says how many items are pending or refused. A link added through `plugin_action_links` would change rows the PHP oracle's goldens compare
- `hyscribe plugin grants <id> [--approve <item>...] [--refuse <item>...] [--approve-all] [--refuse-optional]`; `--approve-all` and `--refuse-optional` decide only pending items that no flag names, and cannot be given together. `hyscribe plugin install` and `update` print each item with its heading, its description and whether it is required
- Not yet built: `hyscribe plugin activate`, `deactivate` and `roles`, the Roles screen with `roles.txt` and its role mapping, and the PHP oracle's refusal goldens (`reference/grants/golden.sh`, `admin-plugins-activate-refused-<item>`). Until they are built, `{prefix}user_roles` is written only by the extension's own calls, as before

### Provisioning: withholding is real

Decided 2026-12-17: refusing `database.own:<table>` or `roles.names:<role>` is a real refusal, not only of later use. The alternative, making every declared table and role whatever was decided and withholding only the extension's later use of them, was not taken: it would write to the database what the owner refused.

- With every `database.own` table refused, `db::delta` answers `failed`; a refused table is not made
- A registration of a role the manifest declares but the site refused (`add_role`, `add_role_from`, `sync_role`, and a `role_cap` of it) answers success and changes nothing, as the rule for registrations above; a role the manifest does not declare still answers `denied`. A capability under `roles.capabilities` refused is left out of the role it is added with
- In `uninstall` only, the extension may drop the tables and remove the roles its manifest declares, whatever was approved, so a plugin deleted after a refusal leaves nothing of what an earlier approval let it make. `hyscribe plugin delete --keep-data` still skips `uninstall`. Every other call in `uninstall` runs with the effective grants

### Copying roles: the source is a grant

`roles::add_from` and `roles::sync` (SDK 0.8) checked only that the role written was declared, then took every capability of the source role, so a manifest with one role and no capabilities could copy the administrator's `manage_options`, `edit_users` and `unfiltered_html`, which approval never showed. Since SDK 0.9 the source is part of the grant: `[roles] copy_from` lists the roles a plugin copies from or brings its roles in line with, one item each, `roles.copy_from:<role>`, shown as "creates roles with the capabilities of <role>". A source not declared is denied; one refused or pending answers false and changes nothing, as a withheld role does; an approved one is copied as stored, as PHP's `add_role( $role, $name, get_role( $from )->capabilities )` copies it, so a port such as WooCommerce, whose `shop_manager` is built from core capabilities, keeps working once its owner approves the copy. A copy of the administrator, or of any role holding one of the capabilities listed under the defaults above, is cautious and shown unchecked.

Decided 2026-12-20 (the owner's option B for the question of core roles as sources): consent per source is the rule for core roles. A source the manifest lists under `copy_from` and the owner approved is copied as stored; a declared source the owner refused or left pending answers false and changes nothing. A source the manifest does not list is not denied outright: each capability that `add_from` copies, and each that `sync` would change, must be one `[roles] capabilities` names, as `roles::add` requires, so a role of its own, or a role made only of capabilities the manifest names, stays a source without a declaration, and `author`, `editor` or `administrator` without one is refused. The two checks never widen each other: the strict check applies exactly where no consent was asked.

Amended 2026-12-22: the per capability check of a source not listed is the check `roles::add` makes for the role being written, not a match against the names of `[roles] capabilities`, whose prefixes could name WordPress's own capabilities (`manage_*` passed `manage_options`). A capability withheld answers false and changes nothing, as for `roles::add`. The site is given the capabilities checked and copies, or changes, none other in the same write, so a capability the source gains between the check and the write stops the copy.

### A page's template: the approval is for a page

Decided 2026-12-22 (the owner's choice that a plugin may take over only the page the administrator chose). A shop plugin shows its product archive on an ordinary page, the page its option `woocommerce_shop_page_id` holds, and replaces the theme's template there. The manifest names the options (`[templates] pages`, each also in `[capabilities] options`, never page IDs or slugs), and each is the item `templates.pages:<option>`: its own permission, shown unchecked until decided, which the Permissions screen words with the title of the page the option holds now, or "no page is chosen".

The plugin owns the option, so it can write another page's ID into it after the administrator looked. Approving the option alone would let it take over any page it names, unseen. Choices weighed: approve the option and trust it (a hole); forbid the plugin to write it (breaks the plugin, which creates its pages on activation); bind the approval to the page. The last is built:

- Approving `templates.pages:<option>` records the page the option holds beside the decision, as a `page <item> <id>` line of `grants.txt` (`0` when none was chosen), written by the same save. The Permissions form posts back the page it showed (`page[<item>]`), and a save whose option holds another page by then is refused, so the page approved is the page the administrator saw. The command line names it: `--approve templates.pages:<option>=<page ID>`
- The host offers the plugin's template for a page only if the option, read at the request, holds exactly that page's ID (decimal digits, no sign, space or leading zero), the ID is the page asked for and the one approved, the page is published, the option is in the approved `[capabilities] options` and the item is approved. Anything else leaves the theme's template, as PHP's loader does with the plugin inactive
- An option that moves to another page takes nothing, and the Permissions screen shows the approval as changed and unchecked with the new page's title; approving it again binds the new page and, as any approval of a changed meaning, asks for the password. Saving other items does not rebind it: a page is rebound only when the form is posted with the page it showed and the item checked
- Refusing the item, or the option it needs, drops the page. An update that makes the item required renews it and its page with it. The front page set to the page takes the template as any page does

| Item | Refused |
| --- | --- |
| `templates.pages:<option>` | the plugin's template is never offered for the page; the theme's prints it, as PHP's loader prints it with the plugin inactive |

### Updates: renewed items

An update renews an item when what approving it meant has changed, and drops its decision during the install's swap so it is pending again:

- `limits`, when the new manifest's limits differ from the old one's
- every item that is in the new manifest's `requires` and was not in the old one's

The other decisions are kept. Until the renewed and new items are decided, the plugin runs as follows: with only optional items pending, it keeps running on its effective grants, which hold none of them; with a mandatory item pending (new, newly required, or `limits` changed), it stops at the next request, its fault naming the item, and runs again from the request after the item is approved. `hyscribe plugin install <name>` and `update` refuse such an update of a running plugin without `--allow-new-grants`, naming the items that would stop it; an update of a plugin that is not running needs no flag


## Amendment 2026-12-22: hosts named by the owner, recurrences and background time

Three items join the list. `http.dynamic-hosts` (`[http] dynamic = true`) lets the site's owner name hosts the manifest cannot, each stored as an approved `http.hosts:<host>` line in `grants.txt`, not part of `of(manifest)`: a decision may hold one while the manifest asks for the flag, and an approved one is granted only while the flag is. `hooks.schedules:<name>=<seconds>` is one item for each cron recurrence the manifest adds, and `hooks.background` a flag. Each is shown unchecked while pending when it is `http.dynamic-hosts` or a host, and checked otherwise, and a host named by the owner asks for the password like any approval.

| Item | Refused |
| --- | --- |
| `http.dynamic-hosts` | the hosts the owner named are withheld too; `http::host_pending` still names a host that awaits approval |
| `http.hosts:<host>` the owner named | the request answers PHP's `WP_Error` for a blocked host, as for a refused host of the manifest |
| `hooks.schedules:<name>=<seconds>` | `cron::schedule` of the recurrence answers `denied`; an event of it stays in the option and is left for PHP; `cron::schedules` does not list it |
| `hooks.background` | the cron's events run in the extension's page limits |

The Permissions form shows the named hosts beside the manifest's own under "Sends requests to", each a checkbox, with a field for more (one a line). A name that is not a host name, or more than 64 hosts, refuses the whole save. The command line lists named hosts after the manifest's items.

## Amendment 2026-12-25: what an update drops and what it says

- **Dropped at the update.** The install that swaps a new version in drops the lines of `grants.txt` for items the new manifest lacks, before the new folder is in place, not at the next write of decisions. An item dropped by one version and asked for again by a later one is pending. A host the old manifest listed and the new one does not is dropped too, even where the owner may name hosts; a host the owner named stays while the manifest asks for `http.dynamic-hosts`
- **An approval of an earlier version.** An update of a plugin that still has `approved.ext.toml` writes it down as `grants.txt` in the same step, with the copy's items that both the installed manifest and the new one ask for, and removes the copy. The `package` line names the copy's version and plugin file. A hook made sensitive since the copy, which it showed as plain, is not among them and stays pending
- **Another nonce action.** `rest.own_nonce:<namespace>` is approved with the `nonce_action` the screen names beside it. An update that changes the action makes those items pending again; other namespaces and the plugin's other permissions keep their decisions
- **Hooks an update adds.** `hooks` stays one item, so an approved plugin's update that attaches to further plain hooks, or adds shortcodes, runs them at once, and the commands and the browser's update page name each. Replaced the same day by the next amendment: they wait for approval

## Amendment 2026-12-25: the hooks an update adds wait for approval

Decided 2026-12-25 by the owner: when an update of a plugin adds hooks the installed version did not have, an administrator approves them again. Until then the plugin runs without them.

- **Items.** The plain hooks and shortcodes of a first install stay one item, `hooks`, asked as before. Each action an update adds to a plugin whose `hooks` is approved is an item of its own, `hooks.added-action:<name>`, each filter `hooks.added-filter:<name>` and each shortcode `hooks.added-shortcode:<tag>`. An action and a filter of one name are two items, though they are one hook in WordPress: an action hears of a value and a filter changes it, so a callback that moves from one to the other is asked again. A sensitive hook is `hooks.sensitive:<hook>` as before, and waits as before
- **Kept.** These items are no part of the manifest, which cannot say what an earlier version had, so `grants.txt` holds them: `pending <item>` from the update on, then `approve` or `refuse` with the time and the user. A hook of the manifest with no line of its own is covered by `hooks`. An item both pending and decided, a pending item of another kind or one twice makes the file unreadable, which refuses everything
- **Withheld.** While a hook is pending or refused, registering on it answers success and is dropped, as for `hooks`: the plugin keeps running and nothing is logged. Added hooks need `hooks` too: refusing that withholds all. They stop no plugin and are never required, so an update that only adds hooks needs no flag. `--allow-new-grants` installs a version that would stop for a required permission, and approves nothing; `--approve-all` approves the pending hooks with the other pending items, and `--approve 'hooks.added-action:*'` (or `-filter`, `-shortcode`) those of one kind alone
- **Not asked again.** A hook once decided keeps its decision through later updates. One approved while it was sensitive and named as plain by the next version stays approved, as an action and as a filter; a shortcode of that name is another thing and is asked for
- **A downgrade, or a hook dropped.** The new version is compared with the installed one, whichever is later. The lines of hooks the new version lacks go, pending or decided, so a hook dropped and added again waits again. A downgrade that brings back a hook the installed version had dropped asks for it too
- **`hooks` not approved.** Where `hooks` is pending, refused or renewed by the update, no item is added: approving `hooks` then approves what the installed manifest names, which is what the screen shows
- **Existing sites.** A new HyScribe asks nothing by itself: the hooks of the installed version count as decided, for a plugin with `grants.txt` and for one with the older `approved.ext.toml`. The rule starts with each plugin's next update
- **Shown.** The Permissions screen lists them under "Actions an update added", "Filters an update added" and "Shortcodes an update added", checked and marked "Not yet decided"; approving takes the password. The Plugins screen counts them among the undecided permissions, activating a plugin with one undecided asks first, and `plugin update`, `plugin install` and the browser's update page list them as withheld until decided
- **Size.** Decisions that would make `grants.txt` larger than the 64 KiB it is read to are refused, and the file stays as it was

### Themes (accepted 2026-12-30)

Accepted 2026-12-30: a theme's permissions are decided as a plugin's, in `themes/<id>/grants.txt`. Before, a theme's approval was a copy of its manifest with no items, so the hooks an SDK made sensitive could not be approved for it, and any difference from the copy stopped it.

- **First activation.** The Themes screen lists what the theme asks for and activating it approves it, without the password, in `approved.ext.toml`. The link carries the SHA-256 of the manifest it lists, checked under the install lock: where another one was installed since, nothing is approved or switched and the theme's permissions screen shows what is installed now. A hook the theme's older SDK names as plain and that became sensitive is left pending, for the administrator to approve apart
- **After it.** `approved.ext.toml` is read as decisions: each item of the copy approved, the hooks the installed manifest has and the copy lacks pending. The first decision or update writes them to `grants.txt` and removes the copy
- **Deciding.** `/hs-admin/theme-permissions?theme=<id>`, under Appearance, is the plugin's screen for a theme: `switch_themes`, a nonce of its own, the password to approve. `hyscribe theme grants <id>` takes the flags of `hyscribe plugin grants`. The Themes screen links it for the active theme, with how many permissions are undecided or refused, and for others with one undecided. Activating a theme with a permission undecided, or one that does not run, opens it first
- **An update.** A theme runs on without a permission or hook its update adds. It stops, and the site is served with Twenty Twenty-Five, only for a required permission or limits not approved, as a plugin does; the browser refuses such an upload over a running theme and takes others

## Amendment 2026-12-27 (Accepted): options that control the site, and registration dates

- **A warning beside the option.** An item `capabilities.options:<name>` that writes a core option giving control over the site has a warning line of its own, as the sensitive hooks have: under the group on the Permissions screen, and under the item in `hyscribe plugin grants`, `plugin install` and `plugin update`. It says what writing the option allows. The options are `default_role`, `users_can_register`, `active_plugins`, `siteurl`, `home`, `admin_email`, `new_admin_email`, `template`, `stylesheet`, `{prefix}user_roles`, `permalink_structure`, `upload_path` and `upload_url_path`, compared without case, by name or under a `*` prefix. The manifest check refuses the user roles and any prefix that reaches a core option already; the warning does not rely on that
- **Nothing is asked again.** The warning is no part of an item, its words, the manifest's hash or `grants.txt`, so every decision made stands, and what is checked while undecided is as before. `options.read` has no warning, as reading changes nothing
- **Registration dates.** `user_registered` belongs to `users.logins` in every path that tells it (ADR 0025's amendment of the same day). `users.profiles` keeps the words it had

## Amendment 2026-12-28 (accepted 2026-12-30): menu entries an extension hides

`[admin] hidden_items` (SDK 0.10) names the entries of WordPress's menus an extension takes out with `remove_submenu_page()`, each as `<menu>/<entry>`. The Permissions screen lists it as "WordPress's menu entries it hides".

- It is a permission because an administrator who does not find a screen may believe it is gone. It is not a sensitive one: the entry leaves the menu alone, the screen's address and its checks stay
- The entries of the Plugins menu are refused in the manifest, so an extension cannot hide where it is turned off
- An extension's own menus need no permission, and another extension's entries stay
- An entry the administrator refuses stays in the menu and the extension runs on, as with every registration withheld

## Amendment (2026-12-28, accepted 2026-12-30): exporters and erasers of personal data

`wp_privacy_personal_data_exporters` and `wp_privacy_personal_data_erasers` are sensitive hooks: a permission of their own each, asked for again where an earlier manifest names one as plain. What they add is called with the address of whoever asked for their data to be exported or erased, which no other permission of the extension need show it. There is no new manifest key.

The callback of an entry is a filter of the extension's own, called only while that extension has a callback on the list's filter, so the approval of the list decides.

## Amendment 2026-12-31 (decided by the owner): scripts on admin screens

Code an extension puts on an hs-admin screen runs in the browser of the person looking at it, with that person's session: it can do anything that person can do on the site. `[admin] scripts = true` (SDK 0.10, item `admin.scripts`) asks for that as a permission of its own, required, refusable or optional as any other item, and cautious. The Permissions screen, `hyscribe plugin grants` and the install and update review list it as "Scripts on admin screens: Run its own scripts on admin screens. They run as the person looking at the screen, so they can do anything that person can do on this site."

- **Refused calls.** Without the item, on an hs-admin screen (not `admin-ajax.php` or `admin-post.php`), registering a script of its own, an inline script (on any handle), script translations, localized data, a script module and a Customizer type with templates of its own answer `Denied`; a block's scripts and modules are not registered there. Styles need no item. A script registered off the admin, for the front end, goes on
- **Filtered markup.** What it prints on such a screen passes `wp_kses_admin()`: the post list of kses with the fields of a form (`input`, `select`, `option`, `optgroup`, `datalist`) and its own styles (`style`, a stylesheet `link`), so settings pages keep working. That is the smaller harm than refusing the output: its pages and their titles, meta boxes, dashboard widgets, settings sections and fields, the Help panel, toolbar items, what its callbacks of printing actions print and the strings with a tag it answers to the admin's markup filters (row actions, plugin links, list columns and views, post states, bulk actions, media fields, the updated messages, the footer texts, the default avatars and avatars, the title's placeholder, the editor's settings with its `editor_css`, the media library's data, the privacy tools' lists and pages, and the titles, contents, comment texts, names and descriptions of posts, comments, terms and widgets a screen shows), whether the host asks for the filter or a step of another extension's chain carries the answer, and its classic widgets' forms. With the item it prints as it did
- **Answers not taken.** Kses cannot make a script safe, so where an answer is a script or names one (`script_loader_tag`, `mce_external_plugins`, `wp_inline_script_attributes`) the callback's answer is not taken without the item and the value stays as it was. `block_editor_settings_all` keeps the `__unstableResolvedAssets` it was handed, whose script tags the editor's canvas, a frame of the same origin, runs; `pre_get_avatar_data` and `get_avatar_data` keep their `extra_attr`, printed as it is in the image tag. The rest of those answers is the extension's, unfiltered, as kses would damage patterns and styles. TinyMCE's and Quicktags' settings (`tiny_mce_before_init`, `teeny_mce_before_init`, `quicktags_settings`) need no rule: the host prints them as data only, never a function, and refuses the settings that load or run a script
- **Ajax.** `admin-ajax.php` is no screen, yet hs-admin's scripts put its answers into the open screen: Quick Edit's rows, comment replies, added terms, the media library, widgets, the Menus screen. There the markup filters, the answers held above and what its callbacks of core's printing actions print are held as on a screen; what it prints or sends with `wp_send_json()` on its own `wp_ajax_*` action is its own and stays, as does core's markup that action asks for
- **Earlier SDKs.** An extension of an SDK before 0.10 keeps its scripts and markup as before: `decisions::effective` grants it the item. The Permissions screen and the command line show the item's words as a note when such an extension registers an admin hook (`admin_enqueue_scripts`, `load-*`, `admin_head`, `admin_notices`, `manage_*` and the like) or names dashboard widgets, toolbar items or core settings screens in its manifest
- **Updates.** An update to an SDK 0.10 manifest with the item asks for its approval as any new item does; one without the item loses it
- **Not covered.** The front end, which ADR 0040 and the page's own escaping govern; `admin-post.php`; `admin_body_class`, which the host escapes as an attribute; the editor's settings but the canvas assets, among them patterns, whose HTML blocks preview in a sandboxed frame only on the user's request; the heartbeat's answer, which core's scripts read as text; the login screen's `login_message` and `login_errors`; the REST API, but a widget's form, which only the admin shows and which passes the list whatever the request
