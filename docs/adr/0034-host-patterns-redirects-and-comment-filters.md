# 0034: Host patterns, redirect hosts and the comment filters of extensions

- Status: Accepted (2026-12-30)
- Date: 2026-12-24

## Context

Three of an extension's limits kept ports of common plugins from working: `[http] hosts` named exact hosts only, so a service with a host for each account or region (`<dc>.api.mailchimp.com`, `scontent-*.cdninstagram.com`) had to list every guess; an extension could not send a visitor to another site, even one the administrator granted (a thank you page, an OAuth provider), as `wp_safe_redirect()` keeps a location on the site's host; and an anti-spam extension could neither read the commenter's IP address nor answer `pre_comment_approved` to mark a comment as spam.

Each widens what an extension may do, so each follows ADR 0032: asked for in the manifest, one item for the administrator to approve or refuse, refused until approved.

## Decision

### Host patterns in `[http] hosts` (SDK 0.10 manifests)

- An entry is an exact host name, or `*.` and a domain: `*.api.mailchimp.com` covers `us1.api.mailchimp.com` and no other depth. The star stands for exactly one label of letters, digits and `-`: `api.mailchimp.com` itself and `a.b.api.mailchimp.com` are not covered, and no other use of `*` is accepted (a manifest with one is refused at install)
- The domain must have at least two labels and must not be a public suffix. HyScribe holds no public suffix list, so the check is a rule and a short list kept by hand in `hyscribe_ext::grants`: a second level name of `co`, `com`, `net`, `org`, `gov`, `edu`, `ac`, `or`, `ne`, `go`, `me`, `ltd`, `plc`, `sch`, `mil`, `gob`, `gouv`, `gen`, `firm`, `ind` or `nic` under a two letter country code is a suffix (`*.co.uk`, `*.com.au`), and a list of hosting domains under which strangers hold names (`github.io`, `herokuapp.com`, `amazonaws.com`, `appspot.com`, `netlify.app`, `b-cdn.net`, `supabase.co`, `uk.com`, `eu.org` and the like) is refused with every name below it. A suffix this does not know, such as a new shared hosting domain, is not refused: the Permissions screen is the second check
- The item of the Permissions screen is `http.hosts:*.api.mailchimp.com`, worded as covering every host of the form `<label>.api.mailchimp.com`, the owners of that domain included. It is a cautious item, shown unchecked while pending, as every host is
- What a request may reach is unchanged: the outbound client resolves the name and refuses private and loopback addresses after DNS (ADR 0019), and each redirect hop is checked against the same patterns. A host the owner names (`[http] dynamic`) is a plain name, never a pattern
- A pattern needs SDK 0.10: an older HyScribe refuses the package with the version it needs instead of a key it does not know; the manifest rule adds no call

### Redirect hosts: `[http] redirect_hosts`

- A list of hosts an extension may send a visitor to with `rewrite::redirect`, the same exact names and `*.` patterns, each with at least two labels and none an address. It is its own item (`http.redirect_hosts:<host>`, "Sends visitors to"), cautious, and independent of `[http] hosts`: reaching a host from the server and sending a visitor there are different permissions
- A location is followed only when it is `https://` and its host, read as a browser reads it, is one approved. The host runs to the first `/`, `?` or `#`; a location holding a control character, a space, a backslash (which a browser reads as `/`), a byte past ASCII, user information (`@`), a port (`https://host:8443/` is refused, though the host is approved) or an address in place of a name is refused whole; a name whose last label is all digits, or `0x` and hex digits, is an address to a browser and refused too, as is any host not spelled in lower case letters, digits, `-` and `.`. The rest of the location is sanitized as `wp_redirect()` does
- Any other location goes through `wp_safe_redirect()`'s check of the site's host and its fallback (hs-admin) as before, so a refused item, an unapproved host or a location built from request data can never be an open redirect: the approved list is the only way off the site, and what it holds the administrator approved
- It applies wherever `redirect` is served (`parse_request`, `template_redirect`, `wp_loaded`, `wp` and an admin page's load action)

### `pre_comment_approved` and the commenter's address

- `pre_comment_approved` is a sensitive hook (a grant of its own under `[hooks] sensitive`). It runs at the end of `wp_allow_comment()` as in PHP, and again on the cleaned text of a comment `wp_new_comment()` makes unless the first answer was `spam` or `trash`, for the front end's form, hs-admin's replies, `comments::new` and the REST API's create, with the status PHP hands it (`0` and `1` as numbers, `spam` and `trash` as text) and the comment's data with the dates and the `filtered` mark. The answers read are `0`, `1`, `spam`, `trash`, `hold` and `approve`, the last two stored as `0` and `1` (PHP stores the words `hold` and `approve` as they are, which no query lists, as recorded in `reference/pre-comment-approved/golden.sh`); anything else leaves the status the options decided (PHP stores it as it is, a boolean true as `1` and `null` as `1`). PHP would stop on a `WP_Error`; a `WP_Error` does not cross to an extension, so an extension refuses a comment by giving it `spam` or `trash`, never by a fault
- `[comments] client` is the permission of its own for the commenter's IP address: `preprocess_comment` and `pre_comment_approved` carry `comment_author_IP` only for an extension that holds it, taken from `comment_post::client_ip` alone (which honours `TRUSTED_PROXIES`, never `X-Forwarded-For`). The email address stays withheld. Refused or never asked for, the key is left out, and the address the host holds is put back into what such an extension answers `preprocess_comment` with, so it neither erases nor replaces it for the checks and the stored comment
- Status changes after the fact (`wp_set_comment_status()` for a comment the acting user may moderate) are not served

### `comments.set-status` (SDK 0.10, `[comments] status`)

The call is `wp_set_comment_status()` to `hold`, `approve`, `spam` or `trash`. It is an item of its own, never part of `[comments] types`, so an extension that only inserts comments of its own cannot moderate the comments of anyone else. The host checks the acting user for that very comment (`edit_post` of the comment's post, which is how `edit_comment` maps), refuses a visitor and the cron (an action without a signed in user), a note or a reaction, and a comment that is not there. The write is the host's own `set_comment_status`, which fires `transition_comment_status` and recounts the post, as the admin and REST status changes do.

### `uploads.sideload` (SDK 0.10, `[uploads] sideload`)

The call is `wp_handle_sideload()` of bytes the extension holds, into one of its `[uploads] folders`. It is an item of its own ("Files it writes from bytes") and asks for approval unchecked. The host runs the path of an upload: the size is bounded by `UPLOAD_MAX_SIZE` and by the call's memory (the bytes crossed the guest boundary and count against the request's 16 MiB of written bytes), the name is sanitized and made unique as PHP does, the type is decided from the bytes as for an upload, whoever is acting the file is held to what a user without `unfiltered_html` and `unfiltered_upload` may send (the bytes are the extension's, so an administrator's right to upload a page or a script does not pass to it, where PHP's call would take it), `wp_handle_sideload_prefilter` runs on the file array, and the file is written below the granted folder by the same checked write as an upload (no link is followed). The prefilter receives the name, type and size, never the contents, so a filter cannot be handed megabytes. In a request the call answers `denied` unless the person acting holds `upload_files` or `uploads.handle:visitors` is approved, so an extension's form or route writes no file for a visitor the administrator did not let send one; PHP's `wp_handle_sideload()` leaves that check to its caller. An action (an activation, an update) and the cron have no person to ask and are not held to it.

### `uploads.put-file` and `uploads.delete-file` (SDK 0.10, `[uploads] write`, issue 83)

An extension that makes its own style sheet, script or data file for the web writes it through `put-file`, never through a path of its own (it has no filesystem). The call is checked in this order and refused whole at the first failure:

- The folder is one of `[uploads] folders` (one step, no year, no reserved folder) and the file name passes `kept_name` (ASCII letters, digits, `.`, `_`, `-`, not starting with a dot, no `..`)
- The name ends in one of `css`, `js`, `json`, `txt`, `csv`, `map`, and the manifest's `write` lists that type. Each type is an item of its own that the administrator approves or refuses ("Public files it writes"); `js` is shown unchecked and in words that say a script runs with the authority of the site, so a style sheet can be approved without it. HTML, SVG, XML, PHP and every other name are never written: SVG stays out (see issue 89 below) and so do the types a browser runs as markup
- A file is at most 4 MiB. An extension keeps at most 256 files of these types and 32 MiB in all its folders, counted by looking at the folders (a link, a folder and other types are not counted), and a request writes at most 16 MiB with every other write of its own
- The file is written under a temporary name and renamed over the old one, so a reader sees the old or the new bytes; a file with the same bytes is left alone and the call says it wrote nothing. No hook runs and no attachment is made: the file is not in the media library
- With a bucket for the uploads the call fails, as the bucket has no folder for the web server to read

The host serves these files with their own type (`text/css`, `text/javascript`, `application/json`, `text/csv`; `.txt` as `text/plain`) and `X-Content-Type-Options: nosniff`, and never as a download. That is a change for every file of those types in the uploads folder, which until now were sent as downloads; HTML, SVG and the rest still are.

`delete-file` removes a plain file of the same names (never a link or a folder). Nothing is removed when the extension is deleted: the files are the site's, and an extension that wants its files gone deletes them from its `uninstall` (SDK 0.7 or later runs it), as it drops its tables.

### `upload_mimes` and `wp_check_filetype_and_ext` (issue 89)

Both filters are applied on every upload path of the host (the media library, the REST API, the Ajax and classic uploads, an extension's kept uploads and sideloads), behind the hook grant they already had (`[hooks] sensitive`; `wp_check_filetype_and_ext` is now one of the sensitive hooks, as `upload_mimes` was). They can narrow an upload and cannot widen it past what the host can check from the file's bytes:

- `upload_mimes` is given WordPress's table (without `swf` and `exe`, and with `htm|html` and `js` only for a user with `unfiltered_html`) and the answer is read pair by pair: a pair of the table stays, a pair of the fixed list below is added, every other pair, a changed type among them, is left out. A type taken out is not allowed, as in PHP
- The fixed list of types that may be added holds `epub` as `application/epub+zip` alone. A type belongs on it only if `wp_check_filetype_and_ext()` can decide from the bytes that the file is of it, today and in the host's port of libmagic, and if the host sends it as a download whatever it is. The check is PHP's: a file named `.epub` must be a ZIP (an EPUB or any archive, as in PHP), and a text file named `.epub` is refused
- `wp_check_filetype_and_ext` is given PHP's array (`ext`, `type`, `proper_filename`) and the table, with an empty `tmp_name` and no real type: the host does not hand out the contents. An answer that gives `false`, nothing or an empty text for the extension or the type refuses the file; any other answer leaves the check's result as it was, so a filter cannot confirm a type the check refused or give a file another type or name
- SVG is not on the list and cannot be let in by either filter. A vector picture is a page that runs script when it is opened from the site's own address, which no check of its type can make safe; allowing it needs a sanitizer the host runs on the bytes, with a list of the elements, attributes and URL schemes it keeps (as `wp_kses` does for markup), fuzzed and proven against a corpus of known SVG attacks, and an extension cannot be that sanitizer, because the prefilter does not give it the file's contents. That work is not part of this change
- The prefilters see the name, type and size and never the contents, so a file is neither read nor rewritten by an extension before it reaches the uploads folder

### `wp_handle_upload` and `[uploads] contents` (SDK 0.10, issue 89)

`wp_handle_upload` stays a sensitive hook and runs once the host wrote the file, with PHP's array (`file`, `url`, `type`) and context. In PHP a callback may do anything to the file and answer anything; here the file stays the host's, and only what it can check again counts:

- An `error` that is a text refuses the upload with that message, and the host deletes the file. PHP leaves the file unless the callback deleted it, which such callbacks do
- A `file` in the same folder with another name asks for that name. The host sanitizes it, numbers it past the files there and checks its type against the bytes it holds as it checked the first name; it then writes the same bytes under the new name and takes the old file away. A name the bytes may not have, one in another folder or one that cannot be written leaves the file as it was. So a picture is never renamed to a page, a script or an SVG, whoever uploads it
- The `url` always follows the file and the `type` is always the one the check found: what the answer says of them is not read (a deliberate difference from PHP, where a filter can store any URL and type for a file)
- `uploads.read-handled` reads the file's bytes in such a callback, for a scanner or a check of the contents. It needs `[uploads] contents = true`, an item of its own (`uploads.contents`, "Files it reads as they are uploaded"), careful and shown unchecked while pending, as the files are other people's: private photos and documents among them. A read is at most 1 MiB, the extensions of a request read at most 64 MiB, and outside the callback the call is `denied`. The bytes cannot be changed

## What it exposes

- A script written through `put-file` runs in every page that loads it with the full authority of the site (a visitor's session, an administrator's nonces). The `js` item says so and is the one to refuse for an extension whose code is not trusted; a style sheet can still exfiltrate what it can select through requests for images, which is why it is not shown as harmless either
- `sideload` and `put-file` write files to the disk the uploads share, bounded in size, count and request bytes, and never outside a folder the administrator approved
- A host pattern lets an extension reach every host a stranger may own under the domain; the cure is the Permissions screen and the rule above, not the code. A site owner who approves `*.api.example.com` trusts everyone who can create a name there
- Redirect hosts let an extension send visitors to a host with a phishing page if the extension is malicious; the item says so, and its host must be approved
- An anti-spam extension with `[comments] client` and `pre_comment_approved` can read every new comment's IP address and decide its status, including approving spam

### `comments.delete` (SDK 0.10, `[comments] delete`, 2026-12-26, accepted 2026-12-30)

The call is `wp_delete_comment()` of a comment of a type the manifest names under `[comments] types`, never `comment`, `pingback` or `trackback`. It is an item of its own, so an extension that keeps notes cannot delete them before the administrator approves it. The host checks the acting user as `comments.set-status` does and refuses a visitor and the cron, although PHP's function checks nothing: a plugin's background cleanup of its notes is not served.

### `comments.spam`, `unspam`, `trash` and `untrash` (SDK 0.10, `[comments] status`, 2026-12-27, accepted 2026-12-30)

The calls are `wp_spam_comment()`, `wp_unspam_comment()`, `wp_trash_comment()` and `wp_untrash_comment()` of a comment of a type the manifest names under `[comments] types`, checked for the acting user as `comments.delete` is. They are no item of their own: `comments.set-status` under the same approval already gives a comment each of these statuses, and the calls add only WordPress's record of the status to go back to. Trashing deletes on a site without a trash, which `comments.status` never said, so there the call needs `[comments] delete` as well.

### Redirect hosts the site's owner names: `[http] redirect_dynamic` (SDK 0.10, 2026-12-27, accepted 2026-12-30)

A shop's owner decides after install which hosts its downloads are kept on, so no manifest can name them. In PHP a plugin adds them through `allowed_redirect_hosts` from an option of its own; here the option would let whatever writes it open a redirect, so the host keeps the list with the other permissions:

- `redirect_dynamic = true` is an item of its own (`http.dynamic-redirect-hosts`), cautious and off until approved. Under it the owner names hosts on the Permissions screen, with their password, or with `hyscribe plugin grants <id> --approve http.redirect_hosts:<host>`; each is kept as a decision in `grants.txt`, as the hosts of `[http] dynamic` are (ADR 0019), and counted with them towards the 64 a plugin may have
- A host is a plain name of two labels or more, never a pattern, an address or one with a port. What a location must look like is unchanged
- Approving a host for requests sends no visitor there, and the other way round. Withholding the item withholds every host named under it, and a version that no longer asks for it drops them
- `rewrite.redirect-approved` answers whether a URL is one `redirect` would follow off the site. No call approves a host
