# Compatibility contract

"100% backwards compatible" is defined here so it can be tested. Each surface lists what HyScribe must guarantee.

## Core rules

1. **Read anything.** Any database produced by a supported WordPress version loads without errors or migrations.
2. **Write only what WordPress would write.** Every row HyScribe inserts or updates must be one PHP WordPress could have produced for the same action, with identical meaning.
3. **No core schema changes.** HyScribe never alters, adds columns to, or drops WordPress tables or indexes. The one exception is an index an extension declares in its manifest and the administrator approves, added beside WordPress's own as PHP plugins add theirs (ADR 0003).
4. **Reversible at any time.** Pointing PHP WordPress back at the database shows the site exactly as HyScribe left it.
5. **Files stay where they are.** `wp-content` is served as-is. New files follow WordPress paths and naming.

## Security exceptions

Security comes first ([ADR 0006](adr/0006-security-first.md)). Data compatibility is never relaxed, but WordPress behaviours that are known attack vectors are off by default:

- XML-RPC (`xmlrpc.php`) and pingbacks are not served, and a trackback is answered that trackbacks are closed. No `.env` key turns them on: XML-RPC is not supported
- User enumeration through author archives: `?author=N`, `?author_name=` and `/author/<nicename>/` answer 404 unless `AUTHOR_ARCHIVES=on`, which serves them, and the `?author=N` redirect to the author's nicename, as WordPress does. The unauthenticated users REST endpoint answers visitors as WordPress does unless `REST_PUBLIC_USERS=off`
- Redirects of embed and RSS fetches that leave the allowed hosts are not followed; a global styles value with `{` or `}` is dropped as an unsafe one
- Executing or serving uploaded files as anything other than static content (never allowed)
- Hostile input PHP's stack answers with an error, or half done, is answered or refused whole: a REST answer whose `Link` header would hold a control character taken from a query parameter's name is sent without that header, where PHP's web server answers 500 (white space in it collapses to single spaces, as in PHP)
- Custom CSS in the attributes of a block that WordPress renders but does not see as one while saving (white space other than a space before `wp:`, or a null byte that the legacy parser of kses takes out) is taken out of what a person without `edit_css` saves; PHP keeps it
- Resource limits where PHP has none of its own: block markup nested more than 128 deep, or whose unclosed blocks would copy more than 64 MiB, parses to no blocks; `wp_kses()` drops a comment or declaration whose repeated filtering runs past its depth or work limit (never allowed); a URL over 8,190 bytes is matched with no oEmbed provider; `data-wp-each` templates more than 64 deep are left as written; `WP_HTML_Processor` stops with an error on a document whose open elements were looked through more than 20 million times; the lists of one REST read hold at most 5000 items together (501 past that)
- A post a person may not read is not named to them through what is attached to it or placed under it, where PHP prints its title: the Media library, the posts and comments lists, the breadcrumbs block and the previous link of an attachment page leave the title out or say `(Private post)`. The front end still names a trashed post that was published. A file is attached only to a post its user may edit, and a post or page placed only under one its user may read; another parent is refused as a missing one is, and a parent that does not change is kept. PHP checks this only when a file is uploaded or attached from the Media library's list
- Personal data requests are read, edited and deleted by those with `manage_options`, as their screens are; PHP lets an editor's capabilities do so by the request's ID
- Content a user may not read is neither listed nor counted where WordPress counts it or matches on it:
  - A REST comment search by a user without `moderate_comments` matches the author's name, URL and the content only, never an email or IP address, and finds and counts (`X-WP-Total`) only the comments that user may read
  - A REST collection of posts, pages, patterns, navigation menus or media asked in a status that is not public (draft, pending, scheduled, trash and the like) lists and counts only the user's own posts unless they have the type's `edit_others_posts`; `private` the same without `read_private_posts`. The `core/content-query` ability does the same
  - A logged in user's search (front end, feeds, the Query Loop block, the REST posts routes and `wp/v2/search`) finds a password protected post only when they wrote it or have `edit_others_posts` for its type; hs-admin's own lists keep WordPress's behaviour
  - A REST user search by a user without `list_users` never matches a login, also when `search_columns` asks for `username`
  - A single REST post the user may not read is refused as such before any `password` sent is compared
- Admin comment edits and Quick Edit refuse what WordPress 7.2's `edit_comment()` refuses (a reaction, a reply moved away from its kept parent, a note with replies or reactions moved to another post), and take the comment's user and IP address only from a user with `moderate_comments`
- `edit-comments?p=<id>` names and links the post, and counts its pending comments, only for a user who may read it (and edit it when it has a password); others get the plain Comments heading
- Quick Edit, Bulk Edit and the media grid's save move an item to the Trash only for a user with `delete_post`, and refuse the internal statuses `auto-draft` and `request-*` (an `inherit` sent to Quick Edit or Bulk Edit is dropped and the post keeps its status, as in WordPress)

The page head names HyScribe in its generator tag (`<meta name="generator" content="HyScribe <version>" />`) instead of WordPress, and leaves out the RSD tag while XML-RPC is off. The REST API and oEmbed discovery tags and `Link` headers match PHP; the endpoints they point to arrive with the REST API (M5).

The compatibility report lists each such difference for the site being scanned.

## Database

| Area | Requirement |
| --- | --- |
| Table prefix | Any `$table_prefix`, including non-default; multisite per-site prefixes (`wp_2_`) |
| Core tables | posts, postmeta, users, usermeta, options, terms, term_taxonomy, term_relationships, termmeta, comments, commentmeta, links |
| Multisite tables | blogs, blogmeta, site, sitemeta, signups, registration_log |
| Plugin tables | Left untouched unless a port owns them; ports must use the original plugin's schema |
| Charset | utf8mb4 and legacy utf8/latin1 sites; never re-encode stored data |
| Serialized values | PHP `serialize` format read and written byte-exactly, including string byte lengths and nested objects (`O:`) preserved as opaque values |
| Schema version | Supported from WordPress 7.0: `db_version` 61833 (7.0 and 7.1) and 64486 (7.2). A 61833 database is served as PHP 7.2 serves it and upgraded to 64486 by hs-admin's Database Update Required screen or `hyscribe upgrade` (ADR 0003, 2026-12-11 amendment), after which switching back needs PHP 7.2 or later; below 7.0 the wizard asks the user to upgrade with PHP WordPress first; refuse to write to unknown other versions |
| Options | autoload semantics (`yes`/`no` and the newer `on`/`off`/`auto` values), transients, site transients |
| Dates | `post_date` and `post_date_gmt` pairs kept consistent with `gmt_offset` / `timezone_string` |
| GUIDs | `guid` column preserved and generated the WordPress way for new posts |
| Counters | `comment_count`, term `count` updated as WordPress would |

## Content rendering

| Area | Requirement |
| --- | --- |
| Blocks | Block comment grammar parser equivalent to `parse_blocks`; static blocks render from saved markup; dynamic core blocks rendered server-side |
| Classic content | `wpautop`, `wptexturize`, `convert_smilies`, `shortcode_unautop` equivalents |
| Shortcodes | Same parser semantics (nesting, attributes, escaping with `[[ ]]`); core shortcodes such as `gallery`, `caption`, `audio`, `video`, `embed` |
| Embeds | oEmbed results cached in postmeta (`_oembed_*`) reused as stored |
| Sanitization | kses-equivalent allowed HTML per role/capability |
| Excerpts | `the_excerpt` rules, `<!--more-->` and `<!--nextpage-->` |
| Abilities API | `/wp-abilities/v1` with the core abilities for the site, the current user, settings, users and content; `core/get-environment-info` answers 501, as HyScribe claims neither a PHP version nor a PHP driver's server info |

## URLs and HTTP

| Area | Requirement |
| --- | --- |
| Permalinks | Every `permalink_structure` tag; plain, date, post name, custom; category and tag bases |
| Query strings | `?p=`, `?page_id=`, `?cat=`, `?s=`, `?attachment_id=`, `?feed=` and other public query vars |
| Redirects | canonical redirects, `_wp_old_slug` and `_wp_old_date` redirects, trailing slash rules |
| Feeds | RSS2, Atom, RDF, comment feeds, per category/tag/author |
| Sitemaps | `wp-sitemap.xml` and its sub-sitemaps |
| REST API | `/wp-json/` discovery and `wp/v2` routes with matching JSON shapes, `_embed`, `_fields`, pagination headers |
| Other endpoints | `wp-admin/admin-ajax.php`, `xmlrpc.php`, `wp-cron.php`, `robots.txt`, `favicon.ico`; `wp-login.php` and `wp-admin/<screen>.php` redirect (307) to `/hs-login` and `/hs-admin/<screen>` with the query kept (ADR 0008) |
| Static files | `/wp-content/...` and `/wp-includes/...` URLs stay exactly as they are: never redirected or rewritten |

The redirect of a failed plugin activation carries two parameters more than PHP's `plugins.php?error=true&plugin=...&_error_nonce=...`: `reason`, the extension's fault in words, and `_reason_nonce`, a nonce made for that plugin and reason. The Plugins screen shows the reason, escaped, after PHP's notice only when the nonce verifies; a link without it, or with a changed reason, shows PHP's notice alone.

## Users and authentication

| Area | Requirement |
| --- | --- |
| Password hashes | Verify legacy MD5, phpass portable (`$P$`), and the bcrypt `$wp` format introduced in WordPress 6.8 (old hashes survive upgrades to 7.x until the user next logs in); new hashes in the format WordPress 7.x writes |
| Cookies | `wordpress_logged_in_*` and `wordpress_sec_*` cookies valid across PHP WordPress and HyScribe when both use the same salts |
| Sessions | `session_tokens` usermeta format |
| Roles and caps | `{prefix}user_roles` option, per-user `{prefix}capabilities` and `{prefix}user_level` meta |
| Application passwords | Stored and verified compatibly |
| Nonces | Same lifetime and tick semantics |

## Files

| Area | Requirement |
| --- | --- |
| Uploads | Existing sites: the original `wp-content/uploads` stays in place. New sites: `hyscribe/uploads`. Always served at `/wp-content/uploads/`, with `YYYY/MM/` folders (or flat when `uploads_use_yearmonth_folders` is off), `upload_path` / `upload_url_path` respected |
| Uploads in a bucket | With `STORAGE=s3` or `azure` (ADR 0029) the database is what PHP WordPress writes with Human Made's S3 Uploads plugin: `_wp_attached_file` and `_wp_attachment_metadata` keep the path relative to the uploads folder, the object key is the prefix and that path, and the URLs made are the bucket URL and the path. A site on `s3` can be switched back to PHP WordPress with that plugin and the same bucket, which the switch-back suite's bucket mode checks; one on `azure` after `storage pull`, as the plugin does not read Azure |
| Image sizes | Intermediate sizes named `name-WxH.ext`, `-scaled` big image handling, sizes from `thumbnail_size_*`, `medium_size_*` and registered sizes |
| Attachment meta | `_wp_attached_file` and `_wp_attachment_metadata` written in the WordPress structure |
| Theme and plugin assets | Served at their WordPress URLs (`/wp-content/themes/<slug>/`, `/wp-content/plugins/<slug>/`) from `hyscribe/themes` and `hyscribe/plugins`, with the original relative paths |
| Core assets | `wp-includes` scripts and styles that themes and content reference must be available (bundled in the binary, ADR 0005, from the pinned release downloaded and checked by SHA-256 at build time) |

## Explicitly out of scope

- Running PHP from plugins, themes or `mu-plugins`
- Drop-ins such as `object-cache.php` and `advanced-cache.php` (replaced by HyScribe equivalents)
- Behaviour that depends on PHP-specific bugs, unless a fixture shows real sites rely on it
