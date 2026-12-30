# Architecture decision records

One file per decision, numbered, never renumbered. Status is one of: Proposed, Accepted, Superseded by NNNN, Rejected.

| ADR | Title | Status |
| --- | --- | --- |
| [0001](0001-rust-stack.md) | Rust stack | Accepted |
| [0002](0002-wasm-extension-runtime.md) | WebAssembly components as the extension runtime | Accepted |
| [0003](0003-database-compatibility-contract.md) | Database compatibility contract | Accepted |
| [0004](0004-licensing.md) | Licensing (AGPL-3.0-or-later) | Accepted |
| [0005](0005-single-binary-distribution.md) | Single binary distribution | Accepted |
| [0006](0006-security-first.md) | Security is the first priority | Accepted |
| [0007](0007-full-test-coverage.md) | Full test coverage | Accepted |
| [0008](0008-hs-admin-emulates-wp-admin.md) | hs-admin emulates wp-admin | Accepted |
| [0009](0009-rendering-reads-through-a-site-trait.md) | Rendering reads site data through a trait | Accepted |
| [0010](0010-front-end-writes.md) | Front end writes go through a separate, gated writer | Accepted |
| [0011](0011-login-sessions-in-files.md) | Login sessions in files | Accepted |
| [0012](0012-admin-writes.md) | The admin's writes | Accepted |
| [0013](0013-rest-server.md) | The REST server | Accepted (2026-11-16) |
| [0014](0014-portable-sql.md) | Portable SQL behind a database layer | Accepted in principle |
| [0015](0015-image-decoding-and-resizing.md) | Image decoding and resizing for uploads | Accepted (2026-11-16) |
| [0016](0016-mail-transport.md) | The mail transport | Accepted (2026-11-16) |
| [0017](0017-cron-in-the-service.md) | WP-Cron in the service | Accepted (2026-11-16) |
| [0018](0018-login-rate-limits.md) | Login rate limits in memory | Accepted (2026-11-16) |
| [0019](0019-outbound-http-client.md) | The outbound HTTP client | Accepted |
| [0020](0020-non-image-uploads.md) | Non-image uploads | Proposed (scope accepted) |
| [0021](0021-new-site-install.md) | The new site install | Accepted |
| [0022](0022-extension-host.md) | The extension host | Accepted (2026-11-20) |
| [0023](0023-classic-themes.md) | The classic theme model | Accepted |
| [0024](0024-registry-and-package-signing.md) | The hosted registry and package signing | Accepted |
| [0025](0025-database-access-for-extensions.md) | Database access for extensions | Accepted (2026-12-01) |
| [0026](0026-object-cache.md) | The object cache | Accepted (2026-12-05) |
| [0027](0027-page-cache-on-disk.md) | The page cache on disk | Accepted (2026-12-05) |
| [0028](0028-allocator-on-musl.md) | mimalloc as the allocator of the musl builds | Accepted (2026-12-04) |
| [0029](0029-object-storage-for-uploads.md) | Object storage for uploads | Accepted (2026-12-14) |
| [0031](0031-trusted-proxies-on-managed-platforms.md) | Trusted proxies on managed platforms | Accepted (2026-12-14) |
| [0032](0032-capability-assignment.md) | Capability assignment for extensions | Accepted (2026-12-15) |
| [0033](0033-main-query-hooks.md) | The main query's hooks for extensions, through typed clauses | Proposed (2026-12-15) |
| [0034](0034-host-patterns-redirects-and-comment-filters.md) | Host patterns, redirect hosts and the comment filters of extensions | Accepted (2026-12-30) |
| [0035](0035-extensions-extending-extensions.md) | Extensions that extend extensions, through the hooks that cross | Accepted (2026-12-30) |
| [0036](0036-posts-of-other-types.md) | Posts of other types, written for the person using an extension | Accepted (2026-12-30) |
| [0037](0037-customizer.md) | The Customizer: registration, screen, preview and saves | Accepted (2026-12-30) |
| [0040](0040-scripts-and-styles-of-other-sites.md) | Scripts and styles of other sites | Accepted (2026-12-30) |
| [0041](0041-meta-boxes-and-help-for-extensions.md) | Meta boxes and help tabs for extensions | Accepted (2026-12-24) |
| [0042](0042-user-switching.md) | User switching | Accepted (2026-12-30) |

## Template

```markdown
# NNNN: Title

- Status: Proposed
- Date: YYYY-MM-DD

## Context

## Decision

## Consequences
```
