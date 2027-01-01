# 0027: The page cache on disk

- Status: Accepted (2026-12-05)
- Date: 2026-12-05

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

- The request carries no cookie of a login, HyScribe's or WordPress's, its name read as rendering reads it (percent and plus decoded), and no cookie whose name is written encoded at all: none whose name starts with `hyscribe` or `wordpress` (the auth, logged in and test cookies), `wp-` or `wp_` (post passwords, settings, language), or `comment_author` (the comment form fills it). Other cookies (analytics) are not read by rendering and do not stop caching
- The request has no `If-Modified-Since`, `If-None-Match` or `Range` header (feeds answer those themselves), and no `Authorization` header
- Every query argument's name is one of a fixed list of WordPress's public query vars that only select content (`p`, `page_id`, `cat`, `tag`, `paged`, `page`, `cpage`, `m`, `year`, `monthnum`, `day`, `w`, `name`, `pagename`, `category_name`, `author`, `author_name`, `attachment`, `attachment_id`, `post_type`, `taxonomy`, `term`, `feed`, `embed`, `sitemap`, `sitemap-subtype`, `sitemap-stylesheet`). Anything else (search `s`, previews, nonces, `replytocom`, `unapproved` and `moderation-hash`, `rest_route`, `error`, an extension's own vars) is never cached. A var may appear once, and a var whose value is a number (`p`, `page_id`, `cat`, `paged`, `page`, `cpage`, `m`, `year`, `monthnum`, `day`, `w`, `author`, `attachment_id`) must be written as WordPress writes it: digits without a leading zero, at most 14. This narrows the variants a request can make, but does not bound them: slugs and the allowed vars together still make many keys, which the limits below bound
- The route marks the response as cacheable: only a rendered front end page, a posts feed or a sitemap, answered to a visitor with none of the cookies above (checked again as the page is rendered, so a commenter's view is never kept); never `robots.txt`, a comment feed, the REST API, the admin, login, uploads or theme files, `wp-comments-post.php`, a trackback, a redirect or an extension's own answer on `template_redirect`
- The status is 200; a 404 is not stored, as any path makes one and the cache would fill with them
- The response sets no cookie, carries no `Cache-Control`, `Expires` or `Pragma` (an extension's, or `nocache_headers()`) and varies on nothing but the encoding
- No extension asked not to cache the page: the filter `donotcachepage` (WordPress's `DONOTCACHEPAGE` constant, as a filter since extensions define no constants) answered true, or an extension read a superglobal a page may vary on (`$_SERVER`'s address, user agent, referer and the like, `$_GET`, `$_REQUEST`, a cookie). `$_SERVER['REQUEST_URI']`, which the key holds, and `$_POST` and `$_FILES`, which are empty but in a `POST`, are alike in every request the cache takes as one, so reading them keeps no page out
- The body, with its compressed copy, is at most 8 MiB

### The key

The key is the site's own home URL (as configured, never the request's `Host` header, which rendering does not read either), the path and the raw query string byte for byte, with a format version. Headers such as `Host` and `X-Forwarded-*` are not part of the key and are not read by rendering, so they cannot poison an entry; the client's address comes only through `TRUSTED_PROXIES` and is never part of a cached page. `HEAD` is answered from the `GET` entry and never fills one.

The file name is the SHA-256 of the key in hex, under a folder of its first two digits: `cache/pages/ab/cdef...`. No part of the request reaches a file name, so path traversal is impossible.

### Compressed copies

A stored page keeps the body as rendered and a gzip copy. A client whose `Accept-Encoding` takes gzip gets the gzip copy with `Content-Encoding: gzip`; every answer from the cache says `Vary: Accept-Encoding`, on the miss that fills the entry as on every hit, so a hit still equals a miss.

### Storage and limits

- `cache/` and `cache/pages/` are the service's alone (mode 0700 on Unix). Each entry is written to a temporary file in `cache/pages/tmp/`, made new (never written through anything left in its place) and renamed into place, so a reader sees a whole entry or none
- One fill per key: a second miss for a key being filled waits for the first (at most 10 seconds), then is served the stored entry, or renders on its own if none was stored. A key whose answer was not kept (a 404, a route that does not mark its answer) is then rendered without waiting until the time to live passes or a purge comes, so concurrent requests for it are not serialized
- The process keeps an index of the entries, their sizes and last use. Each entry weighs its bytes, at least 4,096 (a disk block), and past `PAGE_CACHE_MAX_SIZE` or 65,536 entries the least recently used are removed, so the cache cannot run out the disk's space or inodes. A flood of variants can still push real pages out, at most 100 new entries a second. New entries are filled at most 100 a second, so no request pattern turns into unbounded disk writes
- An entry older than `PAGE_CACHE_TTL` is a miss
- The service purges the whole cache when it starts: whatever changed while it was down is not served

### Invalidation

The gated writer (`hyscribe-db`, ADRs 0010 and 0012) is the only path HyScribe writes through. Each committed action reports what it wrote through ADR 0026's change events (`Db::on_change`): the tables, and the option names and meta keys of the statements that name them. The page cache listens to them, as the object cache does.

A committed write purges the whole page cache, unless everything it wrote is one of the writes no page shows: transients and site transients, the `cron` option, the post edit lock (`_edit_lock`), and a user's own screen settings (`{prefix}user-settings`, `{prefix}user-settings-time`, `{prefix}persisted_preferences`, `{prefix}dashboard_quick_press_last_post_id`, `session_tokens`). The page cache plugins clear a post's page, the home page, its archives and feeds; HyScribe clears everything, because a block theme shows other posts on every page (post navigation, query loops, the page list, latest posts and comments), and a narrower purge would serve stale pages. Writes are rare next to reads, and refilling is a render. Visitors can make writes too (a held comment, a lost password request, a registration), and each empties the whole cache: a known availability trade-off, as a flood of them keeps the cache empty and every page rendered, which is HyScribe without the cache.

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

- Visitors' pages cost a file read instead of a render; logged in users and commenters are rendered as before, and searches too unless the amendment below is accepted
- A page that shows the time (a calendar's today, a relative date) or random order (a random gallery) is the same for every hit until a write or the time to live passes, as with WordPress's cache plugins
- Every write purges the whole cache, so a busy site with many writes gets fewer hits than with a narrower purge; correctness comes first
- Extensions that vary a page on something the host cannot see must use `donotcachepage`
- The index lives in memory, so a restart starts empty (the start purges anyway)
- A cached page is served without the database being up; once a write or the time to live clears it, the next request sees the database as it is

## Amendment (2026-12-14): telling a CDN in front

- `CDN_CACHE_TTL` (seconds, 1 to a year, unset by default) adds `Cache-Control: public, max-age=0, s-maxage=N` and `CDN-Cache-Control: max-age=N` to exactly the answers this cache keeps, with the cache on or off: one decision, the request's (`GET` or `HEAD`, no cookie or header listed above, only the content query vars) and the answer's (marked by its route, 200, no `Set-Cookie`, no private `Cache-Control`), which the cache and the headers both call. Every other answer is left as it was
- The headers are added inside the cache, so a stored entry holds them and a hit equals its miss; the service purges the cache at start, so a changed key never serves old headers
- `max-age=0` keeps browsers asking, so a visitor who logs in never sees a copy kept by their own browser
- HyScribe purges no CDN: the time to live bounds how stale a page is there. A CDN that answers from its cache does not read the request's cookies by itself; its operator must pass requests with the cookies listed above, the admin and the login to HyScribe, as with any WordPress cache in front (docs/operators/replicas.md)

## Amendment: what extensions send (2026-12-17)

- Extensions set cookies and send headers from SDK 0.9 (ADR 0022's amendment of this date), so an answer may now be one visitor's without WordPress knowing. Two checks keep it out of this cache and of a shared one, each enough alone
- The request remembers that an extension read a cookie, a request header or the client's address, or set a cookie. Such an answer leaves with `Cache-Control: no-cache, must-revalidate, max-age=0, no-store, private`, whatever the extension said about caching, unless it already is `private` or `no-store` with nothing for shared caches beside it
- The cache keeps an answer only without `Set-Cookie`, without a caching header of its own and without a `Vary` other than the encoding. Before, only `private`, `no-store` and `no-cache` kept one out; an extension's `public, max-age=600` is now passed on and not kept, as keeping it would serve it longer or shorter than it says
- This is wider than it must be: a page whose extension asks for a cookie the visitor does not have is not cached either, since the next visitor may have it. The key holds no cookies, and adding granted ones to it would let a visitor fill the disk with variants
- A page with only other headers of an extension's (`X-Robots-Tag` from `wp_headers`) is kept, and a hit sends them as the miss did
- Tested with two visitors and a third without a cookie, one after another and at once, over pages, feeds, 404s, redirects, an extension's own answers, `HEAD`, REST and Ajax

## Amendment: searches (2026-12-24, accepted 2026-12-30)

- Status: Accepted (2026-12-30)
- A visitor's search page (`?s=` alone, at most 200 bytes, and `/search/<term>/`) may be kept, in a share of the cache of its own: 5 percent of its size and of its entry count, the first page of results only (`paged` other than 1 is never kept), and only for a search asked twice within a minute, so a bot asking endless different searches never pushes out the real pages and never grows memory
- The first ask is remembered as the key's hash and the time in a table of at most 4096 keys: expired asks are dropped first, and a table still full is emptied, so the table is bounded too. A write purges it with the cache
- Searches are evicted among themselves, oldest hit first, down to nine tenths of their share; pages are evicted in the rest and never by a search
- Every rule that keeps a page private or drops it on a write applies as to other pages: the same request checks (no cookie, no `Authorization`, no preview or nonce), the same answer checks, the same purge on any write and the same generation check against a fill that overlaps a write
- A shared cache (`CDN_CACHE_TTL`) is never told to keep a search: its operator would have no bound on the number of different searches it holds, and HyScribe cannot purge it
- A search with any other query var (`/?s=a&p=1`), a second `s`, a longer term or a later page is rendered as before
- Measured with the ignored test `search_cost`: see HISTORY.md of this date

## Amendment: a visitor's own copy (2026-12-28, accepted 2026-12-30)

- An answer for which an extension read a cookie, a request header or the client's address, and on which it sends `Cache-Control: max-age=N` alone, leaves with `private, max-age=N` instead of `nocache_headers()`. The visitor's own browser keeps it for as long as the extension says, and nothing shared does
- It holds for a visitor with no login or commenter's cookie only, so what a person signed in sees is never kept past their logout. Any other directive beside `max-age`, or a second `Cache-Control`, is answered with `nocache_headers()` as before
- This cache and `CDN_CACHE_TTL` keep no such answer, as it carries a caching header of its own
