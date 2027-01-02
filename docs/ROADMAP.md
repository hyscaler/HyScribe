# Roadmap

This page is the status of HyScribe: the releases, what works today by area and the known limits. It records what is built. PHP plugins do not run: a site's plugins need ports to the extension runtime.

Security is the first priority ([ADR 0006](adr/0006-security-first.md)), and every change ships with full test coverage and no surviving mutants ([ADR 0007](adr/0007-full-test-coverage.md)). The live checklist is [PROGRESS.md](../PROGRESS.md), the dated decisions are in [HISTORY.md](../HISTORY.md), and the acceptance runs are in [ACCEPTANCE.md](ACCEPTANCE.md).

## Releases

| Release | Date | What shipped |
| --- | --- | --- |
| [v0.2.18](https://github.com/hyscaler/HyScribe/releases/tag/v0.2.18) | 2027-01-02 | HyScribe SDK 0.10: host patterns, redirect hosts and comment filters (ADR 0034), meta boxes and help tabs (ADR 0041), scripts and styles of other sites (ADR 0040), posts of other types (ADR 0036), upload calls and many more core hooks for extensions; admin screens for an extension's post types; add-ons that extend extensions (ADR 0035); `hyscribe search-replace`; deleting plugins and themes and updating plugins from hs-admin with `EXTENSION_BROWSER_INSTALL`; the classic image editor, BMP sizes and a bounded share of the page cache for searches; many classic theme template tags, theme comment callbacks, the RSS and Navigation Menu widgets and checks in the login, lost password and comment forms. The Customizer's screen, preview and saves for the active theme (ADR 0037), in part |
| [v0.2.17](https://github.com/hyscaler/HyScribe/releases/tag/v0.2.17) | 2027-01-01 | A security release: request bodies, connections and database reads of one request are bounded, and titles of posts a user may not read are kept from them; the Site Icon on the front end |
| [v0.2.16](https://github.com/hyscaler/HyScribe/releases/tag/v0.2.16) | 2026-12-31 | Two fixes: a view of the Plugins screen leaves other plugins active, and the Menus screen saves under an installed theme |
| [v0.2.15](https://github.com/hyscaler/HyScribe/releases/tag/v0.2.15) | 2026-12-31 | Two fixes: Settings, General opens with a Site Icon, and old uploads without a stored file size open |
| [v0.2.14](https://github.com/hyscaler/HyScribe/releases/tag/v0.2.14) | 2026-12-31 | Fixes for the block editor, the Navigation Menu widget and blocks under a theme from a package |
| [v0.2.13](https://github.com/hyscaler/HyScribe/releases/tag/v0.2.13) | 2026-12-29 | A security release: a REST read that lists more than 5,000 items is refused |
| [v0.2.12](https://github.com/hyscaler/HyScribe/releases/tag/v0.2.12) | 2026-12-29 | A security release: custom CSS in blocks, custom fields, post passwords, login limits and a time limit on rendering a page |
| [v0.2.11](https://github.com/hyscaler/HyScribe/releases/tag/v0.2.11) | 2026-12-27 | A security release: what a request hands to a plugin is bounded, metadata whose value is NULL reads as in PHP, and repeated attributes in markup no longer use gigabytes |
| [v0.2.10](https://github.com/hyscaler/HyScribe/releases/tag/v0.2.10) | 2026-12-25 | A security release: a request to a REST route a plugin registered no longer leaves its copy of the site in memory |
| [v0.2.9](https://github.com/hyscaler/HyScribe/releases/tag/v0.2.9) | 2026-12-25 | The plugin API and admin release: HyScribe SDK 0.9 with a permission for each thing a plugin may do, approved or refused item by item (ADR 0032), and calls for post types, taxonomies, comments, users, templates, widgets, the main query (ADR 0033), headers and files; Appearance > Menus and the classic Widgets screen with their saves; Export's download and personal data requests carried out; image editing in the block editor and the media library; a theme package installed from the command line; security fixes to the grants of extensions and to the widget routes |
| [v0.2.8](https://github.com/hyscaler/HyScribe/releases/tag/v0.2.8) | 2026-12-18 | A security release: a user granted `edit_theme_options` without `switch_themes` can no longer switch the theme without the activation nonce |
| [v0.2.7](https://github.com/hyscaler/HyScribe/releases/tag/v0.2.7) | 2026-12-17 | The hosting release: uploads in an S3 or Azure bucket (ADR 0029), `CDN_CACHE_TTL`, `TRUSTED_PROXIES=private` (ADR 0031), `DATABASE_URL`, `hyscribe install`, and the search of Add Plugins that lists as you type |
| [v0.2.6](https://github.com/hyscaler/HyScribe/releases/tag/v0.2.6) | 2026-12-14 | The WordPress 7.2 release: served and checked against 7.2 with its default theme Ipsum and its About, Fonts and Connectors screens, compatible back to 7.0, with the database upgrade from `hyscribe upgrade` or hs-admin; cron events, `init` options and page context for extensions |
| [v0.2.5](https://github.com/hyscaler/HyScribe/releases/tag/v0.2.5) | 2026-12-10 | The registry release: the hosted registry at `https://registry.hyscribe.org/` for installs by name, its key list signed by one compiled-in root key that also signs the index and the packages (ADR 0024), plugin installs from hs-admin's Add Plugins behind `EXTENSION_BROWSER_INSTALL`, and fixes to the footer's compression test, Site Health, `generate-password`, a draft's comments and the Users list's author archive links |
| [v0.2.4](https://github.com/hyscaler/HyScribe/releases/tag/v0.2.4) | 2026-12-08 | The plugin API release: HyScribe SDK 0.8, save actions and content reads for extensions, the toolbar, the comment form's hooks and comment edit links on classic themes' pages, the Site Health Ajax checks, the themes list over REST, more MP4 and QuickTime uploads, and serde_json updated for two security advisories. The first signed extension packages, eleven ports, are [published beside it](https://github.com/hyscaler/HyScribe-Extensions/releases/tag/v0.2.4) |
| [v0.2.3](https://github.com/hyscaler/HyScribe/releases/tag/v0.2.3) | 2026-12-05 | The speed release: an object cache of database reads in memory (`OBJECT_CACHE`, ADR 0026), a page cache of visitors' pages on disk (`PAGE_CACHE`, ADR 0027), mimalloc in its secure mode on the Linux musl builds (ADR 0028), fewer and better indexed queries per page, static files served before the site loads, and wasmtime 50.0.4 for its security fixes |
| [v0.2.2](https://github.com/hyscaler/HyScribe/releases/tag/v0.2.2) | 2026-12-04 | The security release: served and checked against WordPress 7.1.5, with the security fixes of WordPress 7.1.4 and 7.1.5 ported, a site installed with 7.1.3 working unchanged; extensions read and write WordPress's options, meta tables and users within their grants, and the comment form greets a logged in user |
| [v0.2.1](https://github.com/hyscaler/HyScribe/releases/tag/v0.2.1) | 2026-12-03 | MySQL 8.4 supported as MariaDB's equal, with TLS to the database when offered (`DB_SSL_MODE`, `DB_SSL_CA`); the front end toolbar for a logged in user on block themes; an extension statement that uses up its call's time ends at once |
| [v0.2.0](https://github.com/hyscaler/HyScribe/releases/tag/v0.2.0) | 2026-12-02 | Windows and macOS archives beside Linux amd64 and arm64, a container image for amd64 and arm64, the extension SDK with sandboxed grants and CPU time limits, database access for extensions with their own tables, and uploads up to `UPLOAD_MAX_SIZE` |
| [v0.1.0](https://github.com/hyscaler/HyScribe/releases/tag/v0.1.0) | 2026-11-26 | The first release: the drop-in replacement for a default WordPress install, as accepted on 2026-11-20 ([ACCEPTANCE.md](ACCEPTANCE.md)) |

The MVP, a drop-in replacement for a default install, was met on 2026-11-20: HyScribe drops in against the same database, serves it from the release archive, writes to it with the same checks as PHP, and hands it back to PHP WordPress with no check failing.

## What works today

| Area | What works |
| --- | --- |
| Foundations | The workspace gates (100% coverage, mutation testing, supply chain checks, secret scanning, fuzzing), `.env` configuration, the service commands, reproducible release archives with checksums, an SBOM and build provenance, the database pool with any table prefix, the PHP serialize codec |
| Setup | The browser and terminal wizard for an existing site, the `wp-config.php` reader |
| Front end | The default install's pages match PHP byte for byte (98 of 99 whole pages; the other is a bad preview nonce), with routing, feeds, sitemaps, core blocks, global styles and shadow mode |
| Authentication and users | Passwords in every WordPress format, HyScribe's own sessions, login limits, login and logout, the lost and reset password forms, registration, roles and capabilities |
| Write path | REST writes, the admin's actions, the block editor's and site editor's saves, the media library and uploads of the types PHP allows that HyScribe reads |
| Extensions | The sandboxed WebAssembly runtime (ADR 0022), SDK 0.1 to 0.10 (admin pages and meta boxes, the settings API, REST routes, uploads, a plugin's own tables and SQL under grants, a permission for each thing a plugin may do (ADR 0032), post types, taxonomies, templates, widgets, the main query, save actions, post writes and content reads), the package format, installing, activating, deactivating, updating and deleting plugins, signed packages and the hosted registry's client (ADR 0024) |
| Themes | The block themes Ipsum and Twenty Twenty-Two to Twenty-Five as data, switching them, child block themes, installed theme packages, the classic theme model (ADR 0023) with its template tags, head, footer, comments and image editor |
| Site tools | `hyscribe upgrade`, `hyscribe search-replace`, `hyscribe cache flush` and `hyscribe storage` for uploads in a bucket |
| Scheduled jobs | WP-Cron's core jobs in the service (ADR 0017) |

## Known limits

- Multisite and XML-RPC are not supported.
- A site on a theme other than the built-in block themes is served with Ipsum, and classic themes are served only in part, the Customizer among them.
- Eleven popular plugins are ported in part, each package listing what of its plugin it covers; other plugins are not ported, and extensions' arbitrary SQL beyond their grants is not supported.
- PDF previews, some audio and video metadata and parts of the Customizer answer `501`: the full list is in [operators/not-supported.md](operators/not-supported.md).
- The macOS archives are not signed by Apple, and HyScribe has had no external security audit.
