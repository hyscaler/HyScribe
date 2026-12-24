# 0034: Host patterns, redirect hosts and the comment filters of extensions

- Status: Proposed
- Date: 2026-12-24

## Context

Three of an extension's limits kept ports of common plugins from working: `[http] hosts` named exact hosts only, so a service with a host for each account or region (`<dc>.api.mailchimp.com`, `scontent-*.cdninstagram.com`) had to list every guess; an extension could not send a visitor to another site, even one the administrator granted (a thank you page, an OAuth provider), as `wp_safe_redirect()` keeps a location on the site's host; and an anti-spam extension could neither read the commenter's IP address nor answer `pre_comment_approved` to mark a comment as spam.

Each widens what an extension may do, so each follows ADR 0032: asked for in the manifest, one item for the administrator to approve or refuse, refused until approved.

## Decision

### Host patterns in `[http] hosts` (SDK 0.10 manifests)

- An entry is an exact host name, or `*.` and a domain: `*.api.mailchimp.com` covers `us1.api.mailchimp.com` and no other depth. The star stands for exactly one label of letters, digits and `-`: `api.mailchimp.com` itself and `a.b.api.mailchimp.com` are not covered, and no other use of `*` is accepted (a manifest with one is refused at install)
- The domain must have at least two labels and must not be a public suffix. HyScribe holds no public suffix list, so the check is a rule and a short list kept by hand in `hyscribe_ext::grants`: a second level name of `co`, `com`, `net`, `org`, `gov`, `edu`, `ac`, `or`, `ne`, `go`, `me`, `ltd`, `plc`, `sch`, `mil`, `gob`, `gouv`, `gen`, `firm`, `ind` or `nic` under a two letter country code is a suffix (`*.co.uk`, `*.com.au`), and a list of hosting domains under which strangers hold names (`github.io`, `herokuapp.com`, `amazonaws.com`, `appspot.com`, `netlify.app` and the like) is refused with every name below it. A suffix this does not know, such as a new shared hosting domain, is not refused: the Permissions screen is the second check
- The item of the Permissions screen is `http.hosts:*.api.mailchimp.com`, worded as covering every host of the form `<label>.api.mailchimp.com`, the owners of that domain included. It is a cautious item, shown unchecked while pending, as every host is
- What a request may reach is unchanged: the outbound client resolves the name and refuses private and loopback addresses after DNS (ADR 0019), and each redirect hop is checked against the same patterns. A host the owner names (`[http] dynamic`) is a plain name, never a pattern
- A pattern needs SDK 0.10: an older HyScribe refuses the package with the version it needs instead of a key it does not know; the manifest rule adds no call

### Redirect hosts: `[http] redirect_hosts`

- A list of hosts an extension may send a visitor to with `rewrite::redirect`, the same exact names and `*.` patterns, each with at least two labels and none an address. It is its own item (`http.redirect_hosts:<host>`, "Sends visitors to"), cautious, and independent of `[http] hosts`: reaching a host from the server and sending a visitor there are different permissions
- A location is followed only when it is `https://` and its host, read as a browser reads it, is one approved. The host runs to the first `/`, `?` or `#`; a location holding a control character, a space, a backslash (which a browser reads as `/`), a byte past ASCII, user information (`@`), a port (`https://host:8443/` is refused, though the host is approved) or an address in place of a name is refused whole; a name whose last label is all digits, or `0x` and hex digits, is an address to a browser and refused too, as is any host not spelled in lower case letters, digits, `-` and `.`. The rest of the location is sanitized as `wp_redirect()` does
- Any other location goes through `wp_safe_redirect()`'s check of the site's host and its fallback (hs-admin) as before, so a refused item, an unapproved host or a location built from request data can never be an open redirect: the approved list is the only way off the site, and what it holds the administrator approved
- It applies wherever `redirect` is served (`parse_request`, `template_redirect`, `wp_loaded`, `wp` and an admin page's load action)

### `pre_comment_approved` and the commenter's address

- `pre_comment_approved` is a sensitive hook (a grant of its own under `[hooks] sensitive`). It runs at the end of `wp_allow_comment()` as in PHP, for the front end's form, hs-admin's replies, `comments::new` and the REST API's create, with the status PHP hands it (`0` and `1` as numbers, `spam` and `trash` as text) and the comment's data with the dates and the `filtered` mark. The answers read are `0`, `1`, `spam`, `trash`, `hold` and `approve` (as `wp_insert_comment()` reads the last two); anything else leaves the status the options decided. PHP would store any other value or stop on a `WP_Error`; a `WP_Error` does not cross to an extension, so an extension refuses a comment by giving it `spam` or `trash`, never by a fault
- `[comments] client` is the permission of its own for the commenter's IP address: `preprocess_comment` and `pre_comment_approved` carry `comment_author_IP` only for an extension that holds it, taken from `comment_post::client_ip` alone (which honours `TRUSTED_PROXIES`, never `X-Forwarded-For`). The email address stays withheld. Refused or never asked for, the key is left out, as it was
- Status changes after the fact (`wp_set_comment_status()` for a comment the acting user may moderate) are not served

### `comments.set-status` (SDK 0.10, `[comments] status`)

The call is `wp_set_comment_status()` to `hold`, `approve`, `spam` or `trash`. It is an item of its own, never part of `[comments] types`, so an extension that only inserts comments of its own cannot moderate the comments of anyone else. The host checks the acting user for that very comment (`edit_post` of the comment's post, which is how `edit_comment` maps), refuses a visitor and the cron (an action without a signed in user), a note or a reaction, and a comment that is not there. The write is the host's own `set_comment_status`, which fires `transition_comment_status` and recounts the post, as the admin and REST status changes do.

## What it exposes

- A host pattern lets an extension reach every host a stranger may own under the domain; the cure is the Permissions screen and the rule above, not the code. A site owner who approves `*.api.example.com` trusts everyone who can create a name there
- Redirect hosts let an extension send visitors to a host with a phishing page if the extension is malicious; the item says so, and its host must be approved
- An anti-spam extension with `[comments] client` and `pre_comment_approved` can read every new comment's IP address and decide its status, including approving spam
