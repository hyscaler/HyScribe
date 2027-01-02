<p align="center">
  <img src="https://brand.hyscribe.com/assets/png/og-image-1200x630.png" alt="HyScribe: WordPress in Rust, a drop-in replacement for WordPress" width="820">
</p>

<h1 align="center">HyScribe</h1>

<p align="center"><b>WordPress in Rust: a drop-in replacement for WordPress, written in Rust.</b></p>

<p align="center">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-AGPL--3.0-003364" alt="License: AGPL-3.0"></a>
  <a href="https://github.com/hyscaler/HyScribe/releases/latest"><img src="https://img.shields.io/github/v/release/hyscaler/HyScribe?color=003364" alt="Latest release"></a>
  <a href="https://docs.hyscribe.com"><img src="https://img.shields.io/badge/docs-docs.hyscribe.com-003364" alt="Documentation"></a>
</p>

<p align="center">
  <a href="https://hyscribe.com"><b>Website</b></a> ·
  <a href="https://docs.hyscribe.com"><b>Docs</b></a> ·
  <a href="#quickstart"><b>Install</b></a> ·
  <a href="https://github.com/hyscaler/HyScribe/releases/latest"><b>Latest release</b></a> ·
  <a href="mailto:contact@hyscribe.com"><b>Porting help</b></a>
</p>

HyScribe is a Rust WordPress: the WordPress you know, served by a Rust runtime instead of PHP. Point the `hyscribe` binary at an existing WordPress database and `wp-content` folder, answer a short setup wizard, and the site is served by a single native process. No PHP runtime, no schema migration, and the database stays readable by PHP WordPress, so you can switch back at any time.

PHP2Shell (October 2026) showed that every WordPress site can be compromised through the PHP runtime itself, with no plugin at fault. HyScribe keeps WordPress's data, URLs and ecosystem, and replaces the runtime with memory-safe Rust and sandboxed plugins. See [docs/VISION.md](docs/VISION.md).

<p align="center">
  <img src=".github/readme/dashboard.png" alt="The hs-admin dashboard of a HyScribe site, with the welcome banner and the familiar WordPress widgets" width="820">
</p>

## Why HyScribe

| | |
| --- | --- |
| **Your site, unchanged** | The same database, the same URLs, the same content and users. Nothing is migrated and no table is altered |
| **No PHP to attack** | A memory-safe Rust core with secure defaults. No PHP file is ever run, and every parser of untrusted input is fuzzed ([docs/SECURITY_MODEL.md](docs/SECURITY_MODEL.md)) |
| **Plugins in a sandbox** | Extensions run as WebAssembly packages with declared permissions, time and memory limits, instead of code with the run of the server |
| **One binary** | A static build with no runtime dependency but the database. Unpack, start, finish setup in the browser |
| **Checked against WordPress** | PHP WordPress is the test oracle: pages, REST answers and database writes are compared with what PHP produces |
| **A way back** | PHP WordPress can read everything HyScribe wrote. A test suite proves it on every release |

## Plugins: the HyScribe SDK

The HyScribe SDK is what a plugin author writes against: the Rust crate `hyscribe-sdk` (in [crates/hyscribe-sdk](crates/hyscribe-sdk), imported as `hyscribe_sdk`). It builds plugins and, with its `theme` feature, classic themes ([ADR 0023](docs/adr/0023-classic-themes.md)), each compiled to a sandboxed WebAssembly component for `wasm32-wasip2`. The HyScribe SDK has its own version, 0.10 in the latest release, which is not the HyScribe release number; a package's manifest names the SDK version it needs in `sdk = "0.10"`, and the host refuses a component built for an SDK version it does not know or newer than itself, naming the version it was built for (manifests naming 0.1 to 0.9 still load, though only 0.10 reaches the newest calls). WordPress's PHP plugins never run as they are, and HyScribe supports only a standard WordPress database with no plugins installed. A plugin is a port to the HyScribe SDK.

### Write plugins in the language you know

Every extension talks to the host through one WebAssembly interface (a WIT package), so any language that compiles to a WebAssembly component can build a HyScribe plugin or theme. Each guide below builds a working plugin step by step, and each was run end to end on a HyScribe site before it was published:

| Language | Guide | Status |
| --- | --- | --- |
| Rust | [first plugin](docs/extensions/rust/first-plugin.md), [plugins](docs/extensions/rust/plugins.md), [themes](docs/extensions/rust/themes.md) | Supported: the HyScribe SDK itself |
| JavaScript and TypeScript | [plugins and themes](docs/extensions/javascript/plugins.md) | Tested |
| Go | [plugins](docs/extensions/go/plugins.md), [themes](docs/extensions/go/themes.md) | Tested |
| C and C++ | [plugins and themes](docs/extensions/c/plugins.md) | Tested |
| Ruby | [plugins and themes](docs/extensions/ruby/plugins.md) | Experimental |
| PHP | [plugins and themes](docs/extensions/php/plugins.md) | Experimental: PHP compiled to WebAssembly travels inside the package, so the site still runs no PHP |
| Python | [plugins and themes](docs/extensions/python/plugins.md) | Experimental |
| C# | [plugins and themes](docs/extensions/csharp/plugins.md) | Experimental |

Whatever the language, a plugin gets the same sandbox: only the database tables, options, files, outbound hosts and mail its manifest declares, within the same time and memory limits. The PHP route is the shortest way to move existing PHP logic across, but it is not WordPress: only the functions its prelude offers exist, so an existing plugin does not run unchanged. The [extension guides](docs/extensions/README.md) start with the one interface every language shares.

What is in the latest release, [v0.2.18](https://github.com/hyscaler/HyScribe/releases/tag/v0.2.18), with HyScribe SDK 0.10:

- **WordPress's names:** hooks keep their WordPress names and argument order. `hooks::on_filter` is `add_filter`, `shortcodes::register` is `add_shortcode`, and the rest of the HyScribe SDK follows the same pattern (`options`, `meta`, `query`, `rest`, `admin`, `assets`, `mail`, `cron` and more). The table is in [docs/EXTENSIONS.md](docs/EXTENSIONS.md), and the permission each call needs in [docs/extensions/permissions.md](docs/extensions/permissions.md)
- **Deny by default:** a plugin's manifest, `hyscribe.ext.toml`, lists what it asks for, and an administrator approves it on the Plugins screen. Grants cover hooks, options, post types, meta keys, taxonomies, REST namespaces, transients, roles, outbound HTTP hosts, mail, folders for attachments, the client's address, users' profiles and logins, and database tables. A call outside the grants is refused
- **Limits:** each call and each request has a CPU time budget, and each plugin has a memory limit. A plugin that goes over is stopped and, if it keeps failing, disabled. The defaults and ceilings are in [ADR 0022](docs/adr/0022-extension-host.md)
- **What a plugin can do:** hook the front end, filter `the_content`, add to the head, register shortcodes, blocks and post types, serve REST routes, add admin pages and settings with the settings API, enqueue scripts and styles, send mail, and read posts, terms, users and options within its grants. It can keep its own database tables, created through a port of `dbDelta()` and used through a guarded `$wpdb` that checks every statement against its grants ([ADR 0025](docs/adr/0025-database-access-for-extensions.md))
- **Signed packages:** a plugin ships as a `.hyx` package with a signature. `hyscribe plugin install <file>` checks the signature, and `hyscribe plugin install <name>`, `hyscribe plugin update` and `hyscribe plugin delete <id>` work from the hosted registry and the installed folder ([ADR 0024](docs/adr/0024-registry-and-package-signing.md)). Since v0.2.2, extensions also read and write WordPress's options, meta tables and users within their grants. Extension packages (`.hyx`) are published separately, from the HyScribe-Extensions repository: the [first signed ports](https://github.com/hyscaler/HyScribe-Extensions/releases/tag/v0.2.4) stand in, in part, for Contact Form 7, WPForms Lite, Rank Math SEO, XML Sitemap Generator for Google, Spectra, Classic Editor, Yoast Duplicate Post, Duplicate Page, Disable Comments, CookieYes and Maintenance. They are listed in the [HyScribe Extensions Library](https://extensions.hyscribe.org/) and published in the hosted registry at `https://registry.hyscribe.org/`, where `hyscribe plugin install <name>` fetches one. The registry's key list is signed by one root key compiled into the binary, which also signs the index and the packages. With `EXTENSION_BROWSER_INSTALL=on` (off by default), administrators can also install a plugin from hs-admin's Add Plugins, by upload or from the registry, update one the registry has a newer version of, and delete an inactive plugin or an installed theme, each after confirming with their password
- **New in SDK 0.8:** the WordPress functions plugins call most (options reads, the locale, nonce fields, `get_user_by()`, cookies and request data by name, asset helpers), save actions of posts, terms, comments, meta and options, updates to posts of a plugin's own types, user options and date formatting, reads of posts' content, URLs, attachments and widget areas, a plugin's own capabilities and roles, and admin page load actions. A plugin's statements can also run as a database account of its own, an opt-in since v0.2.7 (`DB_EXTENSION_USERS`, ADR 0025)
- **New in SDK 0.9:** the owner approves or refuses each permission of a plugin, item by item, on its Permissions screen or with `hyscribe plugin grants` (ADR 0032), and a plugin runs with the approved items only. Under those grants a plugin registers post types, taxonomies, roles, pages and terms that the front end, the REST API's types routes and the admin serve, writes posts, terms, comments and users, and edits images; adds block templates, template parts, page templates and widgets, rewrite rules, endpoints and tags, list screens and term screens for its types, dashboard widgets, admin bar items and a settings section on Permalinks; changes the main query of list pages and feeds through typed clauses (ADR 0033); sets cookies and sends headers; holds database transactions and declares indexes on core tables; keeps, sends and serves files; sends mail and runs events from cron; and uses its own nonces, signed tokens and WooCommerce's REST API keys
- **New in v0.2.6:** extensions schedule, unschedule and look up WP-Cron events, which the service runs when due within the extension's limits; read the options they were granted in `init`, and load again when one changes; read the page context (conditional tags, the request URI, the locale, whether the visitor is logged in) on `template_redirect` and in REST requests; read user meta granted under `[users] meta`; and query posts by `cat` and `tag_id` and terms by `parent`. `options.php` saves an extension's settings page as PHP saves a plugin's
- **New in v0.2.18 (SDK 0.10 and more hooks):** host patterns in `[http] hosts`, `[http] redirect_hosts` for redirects to approved https hosts and the comment filters `pre_comment_approved` and `comments::set_status` (ADR 0034); `uploads::sideload`, `put_file` and `delete_file` with `upload_mimes` and `wp_check_filetype_and_ext`; scripts and styles of other sites from approved hosts (ADR 0040); posts of other types inserted for the person using the plugin (ADR 0036); meta boxes in the block editor and Help tabs on a plugin's pages (ADR 0041); admin screens for the post types a plugin registers (list, Trash, Quick Edit, Bulk Edit and submenu pages); add-ons that extend a parent plugin through the hooks that cross between extensions (ADR 0035); many more core hooks, with PHP's names and argument order, for lists, widgets, themes, resource hints, Additional CSS, mail, login screens and the REST lifecycle; checks in the login, lost password and comment forms for a CAPTCHA or anti-spam plugin; and the RSS and Navigation Menu widgets on the front end
- **Your licence:** the HyScribe SDK is Apache-2.0 OR MIT, so a plugin author chooses the plugin's licence. HyScribe itself stays AGPL-3.0-or-later

A plugin that adds a filter and a shortcode, in the shape of the test extension in [crates/hyscribe-ext/guest](crates/hyscribe-ext/guest):

```rust
#![no_std]
extern crate alloc;
use alloc::{format, string::{String, ToString}, vec::Vec};
use hyscribe_sdk::{Plugin, Value, hooks, shortcodes};

hyscribe_sdk::callbacks! {
    enum Callback {
        Content => content,
        Hello => hello,
    }
}

fn content(args: Vec<Value>) -> Result<Value, String> {
    match args.into_iter().next() {
        Some(Value::Text(text)) => Ok(Value::Text(format!("{text}<!-- seen -->"))),
        other => Ok(other.unwrap_or(Value::Null)),
    }
}

fn hello(_args: Vec<Value>) -> Result<Value, String> {
    Ok(Value::Text("<b>Hello</b>".to_string()))
}

struct Mine;

impl Plugin for Mine {
    fn init() -> Result<(), String> {
        hooks::on_filter("the_content", Callback::Content, 10, 1).map_err(|e| format!("{e:?}"))?;
        shortcodes::register("hello", Callback::Hello).map_err(|e| format!("{e:?}"))
    }
    fn activate() -> Result<(), String> { Ok(()) }
    fn deactivate() -> Result<(), String> { Ok(()) }
    fn invoke(callback: u32, args: Vec<Value>) -> Result<Value, String> {
        Callback::invoke(callback, args)
    }
}

hyscribe_sdk::plugin!(Mine);
```

Its manifest names the `the_content` filter under `[hooks] filters` and `hello` under `shortcodes`; [crates/hyscribe-ext/guest/hyscribe.ext.toml](crates/hyscribe-ext/guest/hyscribe.ext.toml) is a complete manifest. Build for the `wasm32-wasip2` target:

```
rustup target add wasm32-wasip2
crates/hyscribe-ext/guest/build.sh    # builds the test extension and prints the path of its .wasm
```

For your own plugin, `cargo build --release --target wasm32-wasip2` on a crate with `crate-type = ["cdylib"]` and a dependency on `hyscribe-sdk` does the same (the crate is not on crates.io, so depend on it by path or by git from this repository; `hyscribe-sdk = { path = "...", features = ["theme"] }` with `theme!` in place of `plugin!` builds a classic theme, as in [crates/hyscribe-ext/guest/theme](crates/hyscribe-ext/guest/theme)). [docs/EXTENSIONS.md](docs/EXTENSIONS.md) has the manifest, the package format and the table of the HyScribe SDK's calls against WordPress's functions. The design is in [ADR 0002](docs/adr/0002-wasm-extension-runtime.md), [ADR 0022](docs/adr/0022-extension-host.md), [ADR 0024](docs/adr/0024-registry-and-package-signing.md) and [ADR 0025](docs/adr/0025-database-access-for-extensions.md).

## What it can do

[v0.2.18](https://github.com/hyscaler/HyScribe/releases/tag/v0.2.18) (2027-01-02) is the current release, the largest since v0.2.9: HyScribe SDK 0.10, the Customizer for the active theme, the classic editor where a plugin turns the block editor off, plugins and themes updated and deleted from hs-admin, the classic image editor, `hyscribe search-replace` to move a site to a new address, user switching (off by default), the forms of personal data requests, and faster pages for sites with a theme or plugins from packages. v0.2.17 (2027-01-01) was a security release: a large request body no longer takes many times its size in memory before a login is checked, a user no longer learns the titles of posts they may not read, and one request can hold the database, a connection or memory only within bounds. It also prints the Site Icon on the front end, sends a mail whose Reply-To is no address, reads options stored with autoload off, serves a plugin's own admin page after it saves settings, and opens Site Health under an installed theme. v0.2.16 (2026-12-31) was v0.2.15 with two fixes. A view of the Plugins screen no longer deactivates the plugins HyScribe does not run, so PHP WordPress still has them after a switch back, and menus save again while an installed theme is active. v0.2.15 (2026-12-31) was v0.2.14 with two fixes: Settings, General opens on a site with a Site Icon, and an old upload without a stored file size no longer refuses its edit screen and the media lists. v0.2.14 (2026-12-31) was v0.2.13 with fixes: the block editor works while a theme package is active, the Navigation Menu widget prints its menu, blocks under a classic theme take the theme's layout and their own styles as in WordPress, and the block types a plugin registers are in the REST API and the editors. v0.2.13 (2026-12-29) was a security release: a read of the REST API that lists very many items, which any visitor could send, is refused past 5,000 instead of keeping a processor busy. v0.2.12, of the same day, was a security release too: custom CSS in a block's attributes needs the right to edit CSS, as in WordPress; a custom field is no longer read as another whose name the database takes for the same; no plugin reads a post's password from Quick Edit or Bulk Edit; a plugin writes posts only in the kinds of request its permission names; the login limits hold for guesses sent at the same time, and those of reset mails for a whole IPv6 network; and a page stops rendering at the request's time limit, with long posts read in a time that grows with their length. They follow v0.2.11 (2026-12-27), v0.2.10 (2026-12-25), v0.2.9 (2026-12-25), v0.2.8 (2026-12-18), v0.2.7 (2026-12-17), v0.2.6 (2026-12-14), v0.2.5 (2026-12-10), v0.2.4 (2026-12-08), v0.2.3 (2026-12-05), v0.2.2 (2026-12-04), v0.2.1 (2026-12-03), v0.2.0 (2026-12-02) and v0.1.0 (2026-11-26, the first). v0.2.0 added archives for macOS and Windows, a container image, the extension SDK with sandboxed grants and CPU time limits, database access for extensions with their own tables, and uploads up to `UPLOAD_MAX_SIZE`. v0.2.1 supports MySQL 8.4 as MariaDB's equal, with TLS to the database, and shows the toolbar to a logged in user on block themes. v0.2.2 is a security release: it serves and is checked against WordPress 7.1.5, with the security fixes of WordPress 7.1.4 and 7.1.5 ported, and a site installed with 7.1.3 keeps working unchanged. v0.2.3 is the speed release: an object cache of database reads in memory (`OBJECT_CACHE`, ADR 0026), a page cache of visitors' pages on disk (`PAGE_CACHE`, ADR 0027), mimalloc as the allocator of the Linux musl builds in its secure mode (ADR 0028), fewer and better indexed database queries per page, less CPU per request on the slow routes, static files served before the site loads, and a fix for the scripts hs-admin prints. It also moves the extension host to wasmtime 50.0.4 for its security fixes. Both caches are on by default in primary mode and off in shadow mode, where PHP WordPress writes; `OBJECT_CACHE_SIZE`, `OBJECT_CACHE_TTL`, `PAGE_CACHE_TTL` and `PAGE_CACHE_MAX_SIZE` bound them, `OBJECT_CACHE=off` and `PAGE_CACHE=off` turn them off, and `hyscribe cache flush` empties them after a write made to the database by other means ([docs/operators/configuration.md](docs/operators/configuration.md)). On the default WordPress install it drops in against the same database, serves it, writes to it through hs-admin and the REST API with the same checks as PHP, and hands it back to PHP WordPress with no check failing. v0.2.4 is the plugin API release: HyScribe SDK 0.8, save actions and content reads for extensions, the toolbar and the comment form's hooks on classic themes' pages, the Site Health Ajax checks, the themes list over REST, and more MP4 and QuickTime uploads. It also updates serde_json for two security advisories published since v0.2.3. v0.2.5 opens the hosted registry at `https://registry.hyscribe.org/` to installs by name, signs its key list with one compiled-in root key, lets administrators install plugins from hs-admin's Add Plugins behind `EXTENSION_BROWSER_INSTALL`, and fixes the footer's compression test, Site Health's empty tab, `generate-password`, a draft's comments and the Users list's links to author archives. v0.2.6 is the WordPress 7.2 release: it serves and is checked against WordPress 7.2, with its default theme Ipsum, its admin screens (Fonts, Connectors, About), its sitemaps, feeds and getID3, and stays compatible back to WordPress 7.0, so a site upgraded from 7.0 or 7.1 keeps working. A database at WordPress 7.0 or 7.1's version is upgraded to 7.2's from hs-admin's Database Update Required screen or with `hyscribe upgrade`, writing what PHP's upgrade writes and never on its own. The Themes screen lists installed theme packages and gives the refusals, notices and links PHP gives, extensions can schedule and run cron events, read options in `init`, read the page context on `template_redirect` and read user meta, the extension guides of all eight languages cover these, every file and folder an installation writes gets an explicit private mode, and WordPress 7.2's kses, cover block and oEmbed handling, upload folders and lock files are hardened. v0.2.7 is the hosting release: uploads can live in an S3 or Azure bucket ([docs/operators/storage.md](docs/operators/storage.md)), `CDN_CACHE_TTL` marks visitors' pages for a CDN in front, `TRUSTED_PROXIES=private` suits managed platforms, `DATABASE_URL` names the database, `hyscribe install` makes a site without a browser, and the search of Add Plugins lists as you type. v0.2.8 is a security release with no new features: a user granted `edit_theme_options` without `switch_themes` (an editor given that capability, for example) could switch the active theme without the activation nonce, and now is refused as in PHP WordPress; upgrading is recommended. v0.2.9 is the plugin API and admin release: HyScribe SDK 0.9 with a permission for each thing a plugin may do, approved or refused item by item, and calls for post types, taxonomies, comments, users, templates, widgets, the main query, headers and files; Appearance > Menus and the classic Widgets screen with their saves; Export's download and personal data requests carried out; image editing in the block editor and the media library; a theme package installed from the command line; and security fixes to the grants of extensions and to the widget routes. The acceptance runs are recorded in [docs/ACCEPTANCE.md](docs/ACCEPTANCE.md).

Legend: ✅ working today, ❌ not supported.

| Area | Status | What you get |
| --- | --- | --- |
| Drop in on an existing site | ✅ | One binary and a setup wizard serve a WordPress 7.0, 7.1 or 7.2 site from its database and `wp-content`, with no schema change |
| Pages match PHP WordPress | ✅ | On the default install, pages match PHP WordPress byte for byte |
| Switch back to PHP WordPress | ✅ | The database stays readable by PHP WordPress; checked by its own test suite |
| Block themes | ✅ | Ipsum and Twenty Twenty-Two to Twenty-Five are built in and switch from Appearance; a site on another theme is served with Ipsum |
| Blocks and formatting | ✅ | Core blocks, global styles and WordPress's text formatting, checked against PHP |
| hs-admin (`/hs-admin/`) | ✅ | The default install's screens: posts, pages, media, comments, categories and tags, users, settings, Menus, the classic Widgets screen, Export and the personal data tools, and WordPress 7.2's About, Fonts and Connectors |
| Database upgrades | ✅ | A WordPress 7.0 or 7.1 database is upgraded to 7.2's from hs-admin's Database Update Required screen or with `hyscribe upgrade`, as PHP upgrades it; never on its own |
| Block editor and site editor | ✅ | Writing and editing posts and pages; templates, template parts, patterns and global styles |
| Media and uploads | ✅ | Images (JPEG, PNG, GIF, WebP and BMP) with their sizes made, all but BMP edited in the block editor, the media library and the classic image editor, and documents, spreadsheets, presentations, archives, text and CSV, Word, Excel and PowerPoint 97 to 2003 files, PDFs (kept without preview images), MP3 files with their tags and cover pictures, and MP4, M4A, M4V, QuickTime and 3GPP files with their cover pictures, and Ogg, FLAC, Matroska and WebM files; Windows Media, AVI and FLV files answer `501`, as their readers are not ported |
| Uploads in a bucket | ✅ | Amazon S3 and stores with its API, and Azure Blob, served from the bucket's address or through HyScribe; `hyscribe storage push`, `pull` and `verify` move a site's files |
| REST API | ✅ | Reads for most core routes; writes for posts, pages, templates, global styles, menus, patterns, terms, settings, comments and users |
| Login and users | ✅ | Login at `/hs-login` with existing accounts, lost and reset password, registration, roles and capabilities; logged in users see their private posts, drafts and previews on the site as each role does in PHP WordPress |
| Comments | ✅ | Posting and moderating |
| Mail | ✅ | Through an SMTP relay you configure |
| Scheduled jobs | ✅ | WordPress's seven core jobs and extensions' own WP-Cron events run in the service |
| Moving a site | ✅ | `hyscribe search-replace <old> <new>` replaces an address in the core tables, serialized values included; it only reports without `--apply` |
| Release archives | ✅ | Reproducible static builds for Linux x86_64 and arm64, Windows x86_64 and macOS (Apple Silicon and Intel, not yet signed by Apple), with checksums, SBOMs and build provenance |


## Quickstart

Linux (x86_64 or arm64), macOS 11 and later (Apple Silicon or Intel) and Windows 10 and later (x86_64). You need an existing WordPress 7.0, 7.1 or 7.2 site's database (MariaDB or MySQL) and its `wp-content` folder; try it on a copy.

```bash
# Linux: linux-amd64 or linux-arm64. macOS: darwin-arm64 (Apple Silicon) or darwin-amd64 (Intel)
curl -fLO https://github.com/hyscaler/HyScribe/releases/latest/download/hyscribe-latest-linux-amd64.tar.gz
curl -fLO https://github.com/hyscaler/HyScribe/releases/latest/download/SHA256SUMS.txt
sha256sum -c SHA256SUMS.txt --ignore-missing    # macOS: shasum -a 256 -c SHA256SUMS.txt --ignore-missing
gh attestation verify hyscribe-latest-linux-amd64.tar.gz --repo hyscaler/HyScribe
tar -xzf hyscribe-latest-linux-amd64.tar.gz && cd hyscribe
./hyscribe service start      # then finish setup in the browser
```

On macOS the binary is not signed by Apple yet, and the platform is tested less than Linux: read [On macOS](docs/operators/install.md#on-macos) first. On Windows take `hyscribe-latest-windows-amd64.zip` and run `hyscribe.exe service start`, after reading [On Windows](docs/operators/install.md#on-windows).

### Try it with Docker

On Linux, macOS or Windows with Docker: the same binary in an image for amd64 and arm64, with a MariaDB beside it.

```bash
curl -fLO https://raw.githubusercontent.com/hyscaler/HyScribe/main/docker/compose.yaml
printf 'DB_PASSWORD=%s\n' "$(openssl rand -hex 24)" > .env
docker compose up -d
docker compose cp hyscribe:/hyscribe/logs/setup-secret . && cat setup-secret
```

Open `http://127.0.0.1:8080/`, enter the secret and tick "This is a new site" (database host `db`, name and user `wordpress`, the password from `.env`). The image is `docker.io/hyscribe/hyscribe`, also on GitHub Container Registry as `ghcr.io/hyscaler/hyscribe`. [Docker](docs/operators/docker.md) covers a copy of an existing site, upgrades, backups and security.

The operator documentation, also shipped in the archive as `hyscribe/docs/`, covers installing, configuration, running the service, switching a site over and back, backups, upgrades, security and what is not supported: [docs/operators/](docs/operators/README.md). The design behind it is in [docs/DEPLOYMENT.md](docs/DEPLOYMENT.md).

## Coming from WordPress

- **Your themes:** the block themes Ipsum and Twenty Twenty-Two to Twenty Twenty-Five are built in. A site on another theme is served with Ipsum, and classic themes are served only in part.
- **Your plugins:** PHP plugins do not run, because there is no PHP. A plugin needs a port to the extension runtime. [Eleven popular plugins are ported in part](https://github.com/hyscaler/HyScribe-Extensions/releases/tag/v0.2.4), as signed packages; browse them at the [HyScribe Extensions Library](https://extensions.hyscribe.org/) and install them by name from the registry at `https://registry.hyscribe.org/`.
- **Need a custom theme or plugin ported?** Write to [contact@hyscribe.com](mailto:contact@hyscribe.com).
- **Changed your mind?** Stop HyScribe and start PHP WordPress on the same database. [Switching a site over and back](docs/operators/switching.md) has the steps.

## Status

The current release is [v0.2.18](https://github.com/hyscaler/HyScribe/releases/tag/v0.2.18) (2027-01-02); every release is listed on the [releases page](https://github.com/hyscaler/HyScribe/releases), and [docs/ROADMAP.md](docs/ROADMAP.md) states what works today by area and the known limits. What answers `501 Not Implemented` and still works in PHP WordPress on the same database is listed in [docs/operators/not-supported.md](docs/operators/not-supported.md).

What works of the extension runtime today: plugins, written with the HyScribe SDK, run as sandboxed WebAssembly packages, installed from a signed local package or by name from the hosted registry at `https://registry.hyscribe.org/` (and, with `EXTENSION_BROWSER_INSTALL=on`, from hs-admin's Add Plugins), activated and deactivated as PHP does. The HyScribe SDK is at 0.10, with admin pages, meta boxes, the settings API, REST routes, uploads, save actions, content reads and database access with a plugin's own tables, its statements checked by the SQL checker and the grants of its manifest; per-extension database accounts are an opt-in (`DB_EXTENSION_USERS`). Extension packages are published separately, from the [HyScribe-Extensions releases](https://github.com/hyscaler/HyScribe-Extensions/releases/tag/v0.2.4). Since v0.2.2, extensions read and write WordPress's options, meta tables and users limited to the rows their grants allow, with secrets never served. Eleven popular plugins are ported in part (Contact Form 7, WPForms Lite, Rank Math SEO, XML Sitemap Generator for Google, Spectra, Classic Editor, Yoast Duplicate Post, Duplicate Page, Disable Comments, CookieYes and Maintenance), each package listing what of its plugin it covers. Classic themes work in part: the template hierarchy, the head and footer, the toolbar for a logged in user, many template tags (titles, archives, terms, dates, pagination, menus, login links, avatars, comments and their callbacks, custom headers and backgrounds) and the widgets, each checked against PHP; the Customizer's screen, preview and save work since v0.2.18, for the active theme, with the Menus panel and, for a classic theme with sidebars, the Widgets panel. The macOS archives are not signed by Apple, and HyScribe has had no external security audit.

### Not supported

| Area | Status | Note |
| --- | --- | --- |
| WordPress's PHP plugins | ❌ | They never run: HyScribe has no PHP runtime. A plugin needs a port to the extension runtime, in Rust or any of the [eight languages with a guide](#write-plugins-in-the-language-you-know) |
| Multisite | ❌ | Refused at start |
| XML-RPC | ❌ | Not supported |
| Database client certificates | ❌ | TLS to the database is used when the server offers it (`DB_SSL_MODE`, `DB_SSL_CA`); client certificates are not supported |

## FAQ

<details>
<summary><b>Is HyScribe WordPress in Rust?</b></summary>
<br>

Yes. HyScribe is a WordPress Rust port: it reads and writes the same database, serves the same URLs, themes and admin screens, and answers the REST API as PHP WordPress does, with the runtime rewritten in Rust. Plugins run as sandboxed WebAssembly built with the HyScribe SDK, also in Rust. It is not a fork of WordPress's PHP code and runs no PHP.

</details>

<details>
<summary><b>What does it support today?</b></summary>
<br>

A WordPress 7.0, 7.1 or 7.2 site on MariaDB or MySQL. PHP plugins do not run: a plugin needs a port to the extension runtime ([Will my plugins work?](#faq)). What still answers `501 Not Implemented` is listed in [docs/operators/not-supported.md](docs/operators/not-supported.md). HyScribe has had no external security audit yet. Back up the database and uploads before you switch a site over.

</details>

<details>
<summary><b>Does it change my database?</b></summary>
<br>

No table is altered and nothing is migrated. HyScribe writes only what PHP WordPress would write, which is checked against PHP for every kind of write.

</details>

<details>
<summary><b>Can I go back to PHP WordPress?</b></summary>
<br>

Yes, at any time. The database stays readable by PHP WordPress, and a switch-back test suite runs on every release.

</details>

<details>
<summary><b>Will my plugins work?</b></summary>
<br>

Not as they are. WordPress's PHP plugins never run on HyScribe. Plugins are ported to sandboxed WebAssembly packages written with the HyScribe SDK, which also builds classic themes, or in any of eight languages, PHP among them ([Write plugins in the language you know](#write-plugins-in-the-language-you-know)); the runtime and HyScribe SDK 0.9 are in the latest release (v0.2.13), and SDK 0.10 is built since, and [eleven popular plugins are ported in part](https://github.com/hyscaler/HyScribe-Extensions/releases/tag/v0.2.4). For help porting your own, write to [contact@hyscribe.com](mailto:contact@hyscribe.com).

</details>

<details>
<summary><b>Which WordPress versions and themes?</b></summary>
<br>

Sites on WordPress 7.0, 7.1 or 7.2. The block themes Ipsum and Twenty Twenty-Two to Twenty Twenty-Five are built in; classic themes are served only in part.

</details>

<details>
<summary><b>What does it cost?</b></summary>
<br>

Nothing. HyScribe is open source under the AGPL-3.0-or-later licence.

</details>

## Built with

Rust throughout: one static binary serves the site, hs-admin and the REST API over MariaDB or MySQL. Extensions run on a WebAssembly component runtime. PHP WordPress is used only as the test oracle.

## Going further

- [docs.hyscribe.com](https://docs.hyscribe.com) and [docs/operators](docs/operators): installing, configuration, running the service, switching a site over and back, backups, upgrades and security.
- [What is not supported](docs/operators/not-supported.md): the full list of what still answers `501` or differs from WordPress.
- [docs/SECURITY_MODEL.md](docs/SECURITY_MODEL.md) and [docs/COMPATIBILITY.md](docs/COMPATIBILITY.md): the security rules and the compatibility contract.
- [Writing extensions](docs/extensions/README.md): step by step guides to plugins and themes, by language.
- [docs/EXTENSIONS.md](docs/EXTENSIONS.md): the extension runtime's manifest, SDK surface and lifecycle.
- [docs/ROADMAP.md](docs/ROADMAP.md) and [PROGRESS.md](PROGRESS.md): the releases, what works today and the live checklist.

## Build from source

```
reference/default-install/db.sh up        # MariaDB with a fresh WordPress 7.2 install
cargo build --release -p hyscribe
mkdir -p try && cp target/release/hyscribe try/
printf 'DB_HOST=127.0.0.1\nDB_PORT=33061\nDB_NAME=wordpress\nDB_USER=wordpress\nDB_PASSWORD=reference-only\nWP_HOME=http://127.0.0.1:8080\n' > try/.env
chmod 600 try/.env && try/hyscribe service start   # then open http://127.0.0.1:8080/
```

The build downloads the pinned WordPress release from wordpress.org with `curl` and unpacks its `wp-includes` with `tar`, after checking its SHA-256, so the build host needs both and network access. For an offline build, point `HYSCRIBE_WORDPRESS_TARBALL` at a copy of `wordpress-7.2.tar.gz`.

## Development

Rust stable 1.99 or later.

```
cargo test --workspace                 # all tests
cargo llvm-cov --workspace --ignore-filename-regex '/tests/' \
  --fail-under-lines 100 --fail-under-regions 100   # the coverage gate
cargo mutants --workspace              # mutation testing
cargo deny check                       # licenses, advisories, sources
reference/default-install/build.sh     # rebuild the default install fixture
scripts/package.sh x86_64-unknown-linux-musl dist   # release archive (on a Mac: aarch64-apple-darwin)
scripts/smoke-test.sh dist/hyscribe_*_linux_amd64.tar.gz   # install it and run the service
```

Every change ships with tests, and coverage stays at 100% ([docs/TESTING.md](docs/TESTING.md)).

## Contributing

Bug reports, compatibility reports, docs fixes, tests and code are welcome: see [CONTRIBUTING.md](CONTRIBUTING.md) and the [Code of Conduct](CODE_OF_CONDUCT.md). Report vulnerabilities privately, as [SECURITY.md](SECURITY.md) says.

## License

The code is AGPL-3.0-or-later. See [LICENSE](LICENSE) and [ADR 0004](docs/adr/0004-licensing.md).

HyScribe is developed and supported by [HyScaler](https://hyscaler.com). A copy or a fork keeps that attribution, as [NOTICE](NOTICE) says.

The HyScribe name and logo are not covered by that licence; see [brand/README.md](brand/README.md).

WordPress is a registered trademark of the WordPress Foundation. HyScribe is an independent project and is not affiliated with, sponsored by or endorsed by the WordPress Foundation or Automattic.
