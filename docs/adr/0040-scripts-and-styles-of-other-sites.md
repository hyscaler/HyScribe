# 0040: Scripts and styles of other sites

- Status: Accepted (2026-12-25)
- Date: 2026-12-25

## Context

An extension's scripts and styles are files of its own package (`public/`). A plugin that shows a map, a payment form or a font loads code from another site instead, and PHP lets any plugin do it with one `wp_enqueue_script( 'x', 'https://...' )`. For HyScribe that is a larger grant than it looks: the code runs in every visitor's browser with the authority of the site's pages, can read what the page shows and what scripts may read of the session, and its owner can change it at any time. The site that serves it is also told who visits, from which page. Following ADR 0032 it is a permission of its own, asked for in the manifest and approved item by item.

## Decision

### The manifest (SDK 0.10)

- `[assets] remote_hosts` lists the sites an extension may load scripts and styles from on the site's pages; `[assets] remote_admin_hosts` lists them for hs-admin's screens. Each entry is an exact host name or `*.` and a domain, as `[http] redirect_hosts` takes them (two labels or more, no address, a pattern only over a domain that is no public suffix). Both need SDK 0.10; an earlier SDK is refused with the version needed
- Each host is one item on the Permissions screen, `assets.remote_hosts:<host>` ("Loads scripts and styles of other sites on its pages") or `assets.remote_admin_hosts:<host>` ("Loads scripts and styles of other sites in hs-admin"). Both are cautious: shown unchecked while pending. The words say that code of that site runs on every visitor's pages (in hs-admin: with an administrator's session, able to act as the administrator), that it is not the extension's own and can change at any time, and that the site is told who visits and which page they are on. A pattern says that the owners of the whole domain are included
- There is no WIT change: `assets.register` already takes `src` as a string, and a source that is an `https://` URL takes the new path in the host

### What the host accepts

- `src` of `assets.register` is either a file of `public/` as before or a URL read as `Grants::loads_from` reads it, as strictly as a redirect location: `https://` in lower case only, the host runs to the first `/` or `?`, and the whole URL is refused when it holds a control character, space, backslash, quote, angle bracket, backtick, `#`, a byte past ASCII, user information (`@`), a port, a `%` or `*` in the host, an address in place of a name, a last label of digits or `0x` and hex digits, or a host that is not lower case letters, digits, `-` and `.` after lower casing. Path and query are not looked at: only the host decides whose code it is
- An unapproved URL is refused at the call, before the site hears of it, and is never printed. A URL approved for pages only is refused on an hs-admin screen and the other way round, so a host approved for visitors does not run in an administrator's session
- The address is printed as given, escaped as core escapes a `src` (`esc_url`), with `ver` joined by `&` when it has a query, as `add_query_arg()` joins it. A remote style never has `path` data, so it is never inlined, and a remote file is never read by the host
- hs-admin takes the stricter rule: its own list, its own wording, its own item. There the same code can act as the signed in administrator, so approving a host for visitors never approves it there
- The login screens never load an extension's script or style, remote or not
- `integrity` and `crossorigin` attributes are not served: they would need `script_loader_tag` and `style_loader_tag` filters of extensions, which HyScribe does not run. A site that needs them keeps the file in its package

### Fuzz and tests

`loads_from` is a parser of untrusted text, so `ext_hosts` fuzzes it with the redirect check: whatever it lets through is `https://`, printable ASCII without a character that ends an attribute, and a host that is an approved name or one label under an approved pattern.

## Consequences

- Extensions that load a vendor's script keep working with one reviewed item per host, and the owner sees whose code runs where
- A compromised vendor can run code on the site's pages while approved; the unchecked default, the wording and the separate hs-admin item are the only guard, and are the reason to approve few hosts
