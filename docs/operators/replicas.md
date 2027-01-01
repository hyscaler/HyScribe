# A CDN, replicas and schedulers

HyScribe is built to run as one service on one `hyscribe/` folder. This page says what changes when a CDN sits in front of it, when several copies of it serve one database (replicas of a container, each with a folder of its own), when a scheduler runs its jobs, and how it treats its database connections.

## A CDN in front

Set `CDN_CACHE_TTL` to the seconds a CDN may keep a page. HyScribe then sends, on exactly the answers its page cache would keep (ADR 0027), with `PAGE_CACHE` on or off:

```
Cache-Control: public, max-age=0, s-maxage=N
CDN-Cache-Control: max-age=N
```

Shared caches keep the page for N seconds; browsers ask again each time, so a visitor who logs in later never sees their own copy of the visitor's page.

Those answers are a visitor's `GET` or `HEAD` of a rendered page, a posts feed or a sitemap, answered 200, setting no cookie, with only the query vars that select content. These never get the headers:

- A request with a cookie whose name starts with `wordpress`, `hyscribe`, `wp-`, `wp_` or `comment_author` (logins, post passwords, settings, a commenter's details), or any cookie whose name is percent or plus encoded. Analytics cookies do not count
- A request with `Authorization`, `If-Modified-Since`, `If-None-Match`, `If-Match`, `If-Unmodified-Since`, `If-Range` or `Range`
- Searches, previews, nonces, `replytocom`, `unapproved` and `moderation-hash`, `rest_route`, `error`, an extension's own query vars, and a number written with a leading zero or twice
- An answer that sets a cookie or says `private`, `no-store` or `no-cache`, and every logged in user's view, which says `no-store, private`
- Every status but 200: redirects, 404s and errors
- Comment feeds, `robots.txt`, the REST API, hs-admin, the login screens, `wp-comments-post.php`, trackbacks, `wp-cron.php`, theme files and uploads, and pages an extension keeps out of the cache (`donotcachepage`)

Three things stay with the CDN's own settings:

- **Bypass for logged in users.** The headers say which answers may be kept, but a CDN serving from its cache does not look at the cookies of the request unless told to. Make it pass every request with a cookie of the names above, and every request under `/hs-admin/`, `/hs-login`, `/wp-admin/`, `/wp-login.php` and `/wp-json/`, to HyScribe. Without that rule, logged in users get visitors' pages: no toolbar, no drafts, never another user's data, since only visitors' pages are kept
- **No purge.** HyScribe never calls a CDN. A change shows there at most N seconds later, whatever the page cache does; choose N for how stale a page may be
- **The client's address.** Behind a CDN and a proxy, see [service.md](service.md): the last proxy must name the client in `X-Forwarded-For`, or login limits count the CDN's addresses

## Several replicas

Replicas of HyScribe on one database share the database and nothing else, unless they share one `hyscribe/` folder. Each keeps its own:

- **Object cache** (ADR 0026), in memory: a write through one replica empties that replica's cache only, so another replica can answer from rows older than the write until `OBJECT_CACHE_TTL` passes (60 seconds by default). Credentials, sessions, roles and capabilities are never cached, so a changed password or a removed role counts at once everywhere. Set `OBJECT_CACHE=off` on every replica where no stale answer is acceptable
- **Page cache** (ADR 0027), in `cache/pages/`: the same, bounded by `PAGE_CACHE_TTL` (600 seconds by default); `PAGE_CACHE=off` on every replica avoids it
- **Login sessions** (ADR 0011), in `sessions/`: a replica knows only the logins made through it, so a logged in user must keep reaching the same replica
- **Login limits**, in memory: each replica counts failed logins on its own
- **Uploads**: give every replica the same `UPLOADS_DIR`, or each serves only what was uploaded through it
- **Extensions**, in `plugins/`: install the same ones on every replica

## Cron from a scheduler

`hyscribe cron run` runs the due events of WordPress's core jobs and of the active extensions once and exits, as a system cron calling `wp-cron.php` does. To run it from a scheduler instead of the service:

- Set `DISABLE_WP_CRON=true` for the services, so no replica runs its own once a minute task, and schedule `hyscribe cron run` every minute. A scheduled post is published by the first run after its time
- Give it the services' configuration (the same `.env` or environment, in primary mode) and the same `hyscribe/` folder where it can: it reads `plugins/` for the extensions' events and the uploads folder for old personal data exports, and its writes reach a service's caches through the stamp file in `cache/`. Run in a folder of its own, its writes show on the services within their caches' time to live
- It takes the same `doing_cron` lock as the service and PHP WordPress. When a service or another run holds it, it prints `cron: another process holds the lock; waiting` and exits 0 having run nothing; a lock its holder left over a minute ago is taken over
- It exits 1 with an `error:` line when it cannot run at all: no configuration, shadow mode, run as root, an `object-cache.php` above `UPLOADS_DIR`, or a database it cannot reach. A job that fails prints `cron: <hook> failed ...`, keeps its event and is tried again by the next run; the exit code is still 0, so read the output
- `/wp-cron.php` over HTTP answers 501 and runs nothing. There is no HTTP trigger for cron
- The service's task reads the `cron` option every minute, which keeps a database that sleeps when idle awake. `DISABLE_WP_CRON=true` stops it; the scheduled runs then wake the database only as often as they are scheduled

## Database connections

- **Per process.** A service opens a read pool of up to twice its CPUs, from 8 to 32 connections, whose reads the server stops at `REQUEST_TIME_LIMIT`, up to 2 more for the reads that outlive a request (an export), in primary mode a writer pool of up to 8, and for each extension database account (`DB_EXTENSION_USERS`) up to 2 and 1 for stopping its slow statements. Connections are opened when needed and closed after ten minutes unused (an extension account's after one). Each `hyscribe` command that reads the database, `cron run` included, opens its own while it runs. Allow the database at least 18 connections per replica in primary mode on up to 4 CPUs, 42 on 16 CPUs or more, 3 more per extension account, and room for the scheduled commands; a server's default `max_connections` of 151 holds two such processes with four extension accounts each
- **TLS.** A database reached over a network should use `DB_SSL_MODE=verify-identity`, which checks that the server's certificate was issued for `DB_HOST` by an authority you trust: the public ones, or those in `DB_SSL_CA` for a provider with its own. `preferred`, the default, sends plain text to a server that offers no TLS and checks no certificate
- **A database that is down, asleep or slow to wake.** A request waits at most 5 seconds for a connection, connecting included. Past that, or when the database refuses or drops the connection, the page answers status 500 with WordPress's `Error establishing a database connection`, the log gets a `database error:` line, and any write the request had begun rolls back. The service keeps running; the next request connects again and is served once the database answers. A connection the database closed while idle is noticed before it is used and replaced. Pages in the page cache are still served while the database is away
- **At start.** The service connects before it listens. A database that does not answer stops the start with `cannot connect to the database:` and exit code 1, so start the service once the database is up, or let the platform restart it until it is
