# Roadmap

This page is the status of HyScribe: the releases, what works today by area and the known limits. It records what is built. Every release is not production ready and supports only a standard WordPress database with no plugins: no plugin installed, and no tables or data a plugin added.

Security is the first priority ([ADR 0006](adr/0006-security-first.md)), and every change ships with full test coverage and no surviving mutants ([ADR 0007](adr/0007-full-test-coverage.md)). The live checklist is [PROGRESS.md](../PROGRESS.md), the dated decisions are in [HISTORY.md](../HISTORY.md), and the acceptance runs are in [ACCEPTANCE.md](ACCEPTANCE.md).

## Releases

| Release | Date | What shipped |
| --- | --- | --- |
| [v0.2.1](https://github.com/hyscaler/HyScribe/releases/tag/v0.2.1) | 2026-12-03 | MySQL 8.4 supported as MariaDB's equal, with TLS to the database when offered (`DB_SSL_MODE`, `DB_SSL_CA`); the front end toolbar for a logged in user on block themes; an extension statement that uses up its call's time ends at once |
| [v0.2.0](https://github.com/hyscaler/HyScribe/releases/tag/v0.2.0) | 2026-12-02 | Windows and macOS archives beside Linux amd64 and arm64, a container image for amd64 and arm64, the extension SDK with sandboxed grants and CPU time limits, database access for extensions with their own tables, and uploads up to `UPLOAD_MAX_SIZE` |
| [v0.1.0](https://github.com/hyscaler/HyScribe/releases/tag/v0.1.0) | 2026-11-26 | The first release: the drop-in replacement for a default WordPress install, as accepted on 2026-11-20 ([ACCEPTANCE.md](ACCEPTANCE.md)) |

The MVP, a drop-in replacement for a default install, was met on 2026-11-20: HyScribe drops in against the same database, serves it from the release archive, writes to it with the same checks as PHP, and hands it back to PHP WordPress with no check failing.

On the development branch since v0.2.1: extensions read and write WordPress's options, meta tables and users limited to the rows their grants allow, with secrets never served, and the comment form greets a logged in user.

## What works today

| Area | What works |
| --- | --- |
| Foundations | The workspace gates (100% coverage, mutation testing, supply chain checks, secret scanning, fuzzing), `.env` configuration, the service commands, reproducible release archives with checksums, an SBOM and build provenance, the database pool with any table prefix, the PHP serialize codec |
| Setup | The browser and terminal wizard for an existing site, the `wp-config.php` reader |
| Front end | The default install's pages match PHP byte for byte (98 of 99 whole pages; the other is a bad preview nonce), with routing, feeds, sitemaps, core blocks, global styles and shadow mode |
| Authentication and users | Passwords in every WordPress format, HyScribe's own sessions, login limits, login and logout, the lost and reset password forms, registration, roles and capabilities |
| Write path | REST writes, the admin's actions, the block editor's and site editor's saves, the media library and uploads of the types PHP allows that HyScribe reads |
| Extensions | The sandboxed WebAssembly runtime (ADR 0022), SDK 0.1 to 0.8 (admin pages, the settings API, REST routes, uploads, a plugin's own tables and SQL under grants run as a database account per extension, the WordPress basics, save actions, post writes and content reads), the package format, installing, activating, deactivating and deleting plugins, signed packages and the hosted registry's client (ADR 0024) |
| Themes | The block themes Twenty Twenty-Two to Twenty-Five as data, switching them, child block themes, the classic theme model (ADR 0023), Hello Elementor's template tags and head |
| Scheduled jobs | WP-Cron's core jobs in the service (ADR 0017) |

## Known limits

- Multisite and XML-RPC are not supported.
- A site on a theme other than the built-in block themes is served with Twenty Twenty-Five, and classic themes are served only in part.
- No popular plugin is ported, and extensions' arbitrary SQL beyond their grants is not supported.
- Comment edit links for logged in editors and the `comment_form` hooks are not there.
- PDF previews, some audio and video metadata, media trash and the theme and plugin actions answer `501`: the full list is in [operators/not-supported.md](operators/not-supported.md).
- The macOS archives are not signed by Apple, and HyScribe has had no external security audit.
