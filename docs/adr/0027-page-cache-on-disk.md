# 0027: The page cache on disk

- Status: Proposed
- Date: 2026-12-04

## Context

Every front end request renders its page from the database: the autoloaded options, the main query, the template's blocks and the reads they make. WordPress sites put a page cache plugin in front of that (WP Super Cache, W3 Total Cache and the like), which keeps the finished HTML of visitors' pages and serves it again without loading WordPress. HyScribe has no plugin of that kind to run, so it builds the cache in, as it builds login limits in (ADR 0018).

A page cache is a classic source of security bugs: one user's page served to another, a poisoned entry served to everyone, file names built from the request, a disk filled by an attacker. ADR 0006 puts security first, so the design starts from what must never be cached and caches only what is shown to be safe.

Constraints:

- ADR 0003: nothing is written to the database; the cache lives in `hyscribe/cache/pages/` (docs/DEPLOYMENT.md), safe to delete
- A hit is byte for byte the response the same request would get without the cache, status and headers included, so every golden holds with the cache on or off
- A hit is served before any database work, so it costs no query
- Writes made by HyScribe invalidate what they change; writes made elsewhere (PHP WordPress in shadow mode, a database client) cannot be seen and need a bound

## Decision

### What is cached

Only full responses to visitors' `GET` requests, stored when every one of these holds, and served to `GET` and `HEAD`:

- The request carries no cookie of a login, HyScribe's or WordPress's: none whose name starts with `hyscribe` or `wordpress` (the auth, logged in and test cookies), `wp-` or `wp_` (post passwords, settings, language), or `comment_author` (the comment form fills it). Other cookies (analytics) are not read by rendering and do not stop caching
- The request has no `If-Modified-Since`, `If-None-Match` or `Range` header (feeds answer those themselves), and no `Authorization` header
- Every query argument's name is one of a fixed list of WordPress's public query vars that only select content (`p`, `page_id`, `cat`, `tag`, `paged`, `page`, `cpage`, `m`, `year`, `monthnum`, `day`, `w`, `name`, `pagename`, `category_name`, `author`, `author_name`, `attachment`, `attachment_id`, `post_type`, `taxonomy`, `term`, `feed`, `embed`, `sitemap`, `sitemap-subtype`, `sitemap-stylesheet`). Anything else (search `s`, previews, nonces, `replytocom`, `unapproved` and `moderation-hash`, `rest_route`, `error`, an extension's own vars) is never cached, so a request cannot grow the key space beyond the site's content and the cache cannot be filled with junk variants
- The route marks the response as cacheable: only a rendered front end page, a posts feed, a sitemap or `robots.txt`, answered to a visitor; never a comment feed, the REST API, the admin, login, uploads or theme files, `wp-comments-post.php`, a trackback, a redirect or an extension's own answer on `template_redirect`
- The status is 200; a 404 is not stored, as any path makes one and the cache would fill with them
- The response sets no cookie and has no `Cache-Control` with `private`, `no-store` or `no-cache`
- No extension asked not to cache the page: the filter `donotcachepage` (WordPress's `DONOTCACHEPAGE` constant, as a filter since extensions define no constants) answered true, or an extension read the request's superglobals (`$_SERVER`'s address, user agent and referer), which a page may vary on
- The body, with its compressed copy, is at most 8 MiB

### The key

The key is the site's own home URL (as configured, never the request's `Host` header, which rendering does not read either), the path and the raw query string byte for byte, with a format version. Headers such as `Host` and `X-Forwarded-*` are not part of the key and are not read by rendering, so they cannot poison an entry; the client's address comes only through `TRUSTED_PROXIES` and is never part of a cached page. `HEAD` is answered from the `GET` entry and never fills one.

The file name is the SHA-256 of the key in hex, under a folder of its first two digits: `cache/pages/ab/cdef...`. No part of the request reaches a file name, so path traversal is impossible.

### Compressed copies

A stored page keeps the body as rendered and a gzip copy. A client whose `Accept-Encoding` takes gzip gets the gzip copy with `Content-Encoding: gzip` and `Vary: Accept-Encoding`, on the miss that fills the entry as on every hit, so a hit still equals a miss.

### Storage and limits

- Each entry is written to a temporary file in `cache/pages/tmp/` and renamed into place, so a reader sees a whole entry or none
- One fill per key: a second miss for a key being filled waits for the first (at most 10 seconds), then is served the stored entry, or renders on its own if none was stored. A key whose answer was not kept (a 404, a route that does not mark its answer) is then rendered without waiting until the time to live passes or a purge comes, so concurrent requests for it are not serialized
- The process keeps an index of the entries, their sizes and last use. Past `PAGE_CACHE_MAX_SIZE` the least recently used entries are removed. New entries are filled at most 100 a second, so no request pattern turns into unbounded disk writes
- An entry older than `PAGE_CACHE_TTL` is a miss
- The service purges the whole cache when it starts: whatever changed while it was down is not served

### Invalidation

The gated writer (`hyscribe-db`, ADRs 0010 and 0012) is the only path HyScribe writes through. Each committed action reports what it wrote through ADR 0026's change events (`Db::on_change`): the tables, and the option names and meta keys of the statements that name them. The page cache listens to them, as the object cache does.

A committed write purges the whole page cache, unless everything it wrote is one of the writes no page shows: transients and site transients, the `cron` option, the post edit lock (`_edit_lock`), and a user's own screen settings (`{prefix}user-settings`, `{prefix}user-settings-time`, `{prefix}persisted_preferences`, `{prefix}dashboard_quick_press_last_post_id`, `session_tokens`). The page cache plugins clear a post's page, the home page, its archives and feeds; HyScribe clears everything, because a block theme shows other posts on every page (post navigation, query loops, the page list, latest posts and comments), and a narrower purge would serve stale pages. Writes are rare next to reads, and refilling is a render.

A purge is a generation number: the purge raises it in memory, empties the index and removes the files in the background. A fill remembers the generation it started under and stores nothing if it changed before its rename, so a render that read the database before a write is never stored after it. A change purges again two seconds later, for a commit still finishing when it was announced (a request cut by its time limit mid-commit).

Writes from another HyScribe process (`hyscribe cron run`, `hyscribe plugin delete`) replace the object cache's stamp file (ADR 0026); the service asks the database layer on every lookup and fill whether the stamp changed (one look at the file's identity), which then announces a change of everything and purges, so no hit is older than the last change any HyScribe process announced. `hyscribe cache flush` does the same.

Writes made outside HyScribe cannot be seen. The safe default: the cache is on by default only in primary mode, where HyScribe makes the writes; in shadow mode, where PHP WordPress writes, it is off unless `PAGE_CACHE=on`, and then `PAGE_CACHE_TTL` bounds how long a page stays stale. After editing the database by hand, run `hyscribe cache flush`.

### Configuration and tools

- `PAGE_CACHE`: `on` or `off`; unset, on in primary mode and off in shadow mode
- `PAGE_CACHE_TTL`: seconds an entry is served, default 600, at most a day
- `PAGE_CACHE_MAX_SIZE`: bytes the entries may take on disk, default 256 MiB
- `hyscribe cache flush` (ADR 0026's) empties this cache too, also while the service runs
- Site Health's Info tab shows the cache in HyScribe's own section: on or off, the time to live, the size limit and what it holds now

### Hooks

`donotcachepage` (a filter, false by default) lets an extension keep a page out of the cache, as `define( 'DONOTCACHEPAGE', true )` does for WordPress's cache plugins.

## Consequences

- Visitors' pages cost a file read instead of a render; logged in users, commenters and searches are rendered as before
- A page that shows the time (a calendar's today, a relative date) or random order (a random gallery) is the same for every hit until a write or the time to live passes, as with WordPress's cache plugins
- Every write purges the whole cache, so a busy site with many writes gets fewer hits than with a narrower purge; correctness comes first
- Extensions that vary a page on something the host cannot see must use `donotcachepage`
- The index lives in memory, so a restart starts empty (the start purges anyway)
- A cached page is served without the database being up; once a write or the time to live clears it, the next request sees the database as it is
