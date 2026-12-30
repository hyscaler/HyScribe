# 0026: The object cache

- Status: Accepted (2026-12-05)
- Date: 2026-12-05

## Context

Every page view reads the same rows again: the autoloaded options, the queried posts, their meta and terms, their authors, comment counts. PHP WordPress with a persistent object cache (`object-cache.php` with Redis or Memcached) answers most of these reads from memory, in groups (`options`, `posts`, `post_meta`, `terms`, `users`, `user_meta`, `comment`, ...), and invalidates them from its write functions (`clean_post_cache()`, `clean_term_cache()`, `wp_cache_delete()`), with a `last_changed` value per group for the cached query results. HyScribe reads through one layer, `hyscribe-db`, which is the only code that writes SQL (ADR 0014), and writes through one gated writer, one transaction per action (ADRs 0010 and 0012). A cache that is wrong is worse than none: a stale read can show a deleted post, an old password reset state or another user's data, and writes made outside HyScribe (PHP WordPress in shadow mode or after a switch back, WP-CLI, a second HyScribe process, a manual SQL edit) never pass through HyScribe's writer.

## Decision

An in-process cache of database reads inside `hyscribe-db`, shared across requests, bounded in memory, invalidated by table generations, with external writes handled by a stamp file and a time to live.

### What is cached

- **Result sets of the read pool, keyed by statement.** `Db`'s read methods run through one fetch path; the key is the statement's text after the table prefix is put in, and its bound values. The entry is an owned copy of the rows (the rows sqlx returns hold on to the connection's read buffer, so their size could not be bounded). Every reader in `hyscribe-render`, `hyscribe-http`, `hyscribe-rest` and `hyscribe-admin` reads through `Db`, so all of them use the cache without change, and a cached answer is the same bytes the database gave
- **Groups as tables.** WordPress's groups map onto the tables they cache: `options` (`alloptions`, `notoptions`, single options), `posts` and `post_meta` (`posts`, `postmeta`), `terms`, `term_relationships` and `term_meta` (`terms`, `term_taxonomy`, `term_relationships`, `termmeta`), `users` and `user_meta` (`users`, `usermeta`), `comment` and `comment_meta` (`comments`, `commentmeta`), `bookmark` (`links`). A statement depends on the tables its `{prefix}name` fragments name, which the fixed SQL of `hyscribe-db` always spells out
- **Query results where safe.** A list, count or archive statement is cached like a single row, under its tables' generations, as WordPress's query caches are under `last_changed`
- **Never cached:** a statement that names no core table or any other table (an extension's own tables, `information_schema`, the server's version and privileges); a statement whose answer changes with the clock, by chance or with the server (`NOW()`, `CURRENT_*`, `CURDATE()`, `CURTIME()`, `LOCALTIME`, `UTC_*`, `SYSDATE()`, `UNIX_TIMESTAMP()`, `RAND()`, `UUID()`, `CONNECTION_ID()`, `USER()`, `@@` variables) or reads `information_schema` or `mysql`; the reads of secrets: credentials (`user_pass`, `user_activation_key`), the `session_tokens` and `_application_passwords` user meta; and the reads of a user's role, the `{prefix}capabilities` and `{prefix}user_level` user meta, so a user demoted by PHP WordPress or WP-CLI loses the role at once. Both are judged on the statement and its bound values and again on the answer (a column so named, or a row whose `meta_key` or `option_name` is one), by stems compared without ASCII case, which also catches trailing spaces and `LIKE` patterns that name them; that is enough because the secret and role keys are fixed in WordPress's code and HyScribe's, not chosen by requests. The role definitions, the `{prefix}user_roles` option, are read apart from the other autoloaded options on every request, so a capability taken from a role by PHP WordPress or WP-CLI is gone at once These always go to the database. The keys and salts some sites keep in options are cached with the autoloaded options, as PHP's `alloptions` keeps them; the cache is never shown, logged or written to disk
- **Not shared across sites.** One cache per site, keyed by the database's address, name and table prefix; one database reached in one process both by socket and by host and port would have two, which HyScribe never does

### Invalidation

- **Table generations.** Each table has a generation counter. Every statement of the writer already passes through one function that names its table (`Write::run`), which now marks the table in the action. `Write::commit` bumps the generation of every marked table once the commit has returned, whether it succeeded or failed (a commit that reached the server may still report an error). A rolled back or dropped action bumps nothing, as nothing changed. The commit runs to its end in a task of its own, so its end is seen even when its caller stops waiting; until then, the caller having left, the bump is made at once and no answer is kept, by this cache or the page cache, and its end bumps again. One that lost its connection may still land, so the same holds for a minute after it. A commit still without an answer after a minute stops holding answers back, but its end is awaited and bumps again, so what was kept meanwhile goes when it lands. An extension's write statement in an action marks every core table. A new site install bumps every table
- **A superset of PHP's invalidation.** PHP deletes the cache keys of the objects a write touched and bumps the group's `last_changed`; HyScribe invalidates every cached read of a written table. That is more than PHP invalidates, never less, and it covers every write path by construction, including ones added later, at the cost of some misses after writes, which are rare next to reads
- **Nothing cached from an uncommitted write, no stale entry from a race.** Reads run on the read pool, at `READ COMMITTED`, so they never see an uncommitted write. An entry records the sum of its tables' generations taken before its statement ran, and is answered only while that sum is still the current one: a read that started before a commit and finished after it is never answered from the cache. A request's own reads after its commit always miss and read the committed rows
- **Change events.** `Db::on_change` registers a callback for the site, called with the set of tables after each commit's bump and with every table on a flush. A page cache or any other layer keeps its own state right from these events. Callbacks run on the committing task, outside every lock of the cache, and must return quickly

### Writes made outside HyScribe

- **A switch back** stops HyScribe: the cache lives in the process and is gone with it, and a new start begins empty. Nothing persists between runs
- **Other HyScribe processes of the same installation** (`hyscribe cron run` from the system's cron, `hyscribe plugin` commands, a second service on the same `hyscribe/` folder): every process that commits a write replaces the file `cache/object-cache.stamp` in the `hyscribe/` folder (written beside it, dated past the last version by at least a nanosecond whatever the file system's clock says, and renamed, so its time and inode change), holding the lock file `cache/object-cache.lock` while it checks the stamp and replaces it, so that it empties its own cache when another process wrote first and never replaces another process's stamp unseen. Each cache lookup checks the file's metadata (one `stat`, no read and no database query) and empties the cache when another process changed it
- **The stamp with the cache off.** The stamp file is replaced after every commit and checked by `Db::outside_writes` whether `OBJECT_CACHE` is on or off (a command that serves nothing keeps no answers but still writes it), and each sight of another process's stamp is counted; an extension that read its own tables while it loaded (`[init] reads`, ADR 0022) is loaded again by that count, so a write of `hyscribe cron run` or any other command shows at its next request (2026-12-22)
- **Shadow mode** answers while PHP WordPress writes: the cache is off unless `OBJECT_CACHE=on` asks for it, and then only the time to live bounds how stale an answer can be
- **PHP WordPress, WP-CLI or a manual SQL edit while HyScribe is the primary site** cannot be seen: no value in a WordPress database changes on every write, and reading `information_schema`'s update times is neither cheap nor reliable on both engines. The time to live (`OBJECT_CACHE_TTL`, 60 seconds by default, counted from before the statement ran) bounds how long an answer can be stale; `hyscribe cache flush` replaces the stamp file, so the running service empties its cache at once. An operator who writes to the database by other means as a habit sets `OBJECT_CACHE=off`
- **Several hosts on one database** do not share the stamp file: run them with `OBJECT_CACHE=off`, or accept the time to live

### Configuration

- `OBJECT_CACHE`: `on` or `off`; unset, on in primary mode and off in shadow mode
- `OBJECT_CACHE_SIZE`: the most memory the cache holds, in MiB, 64 by default, 1 to 65536
- `OBJECT_CACHE_TTL`: how long an entry is answered, in seconds, 60 by default, 1 to 86400

### Security

- Bounded memory: entries are weighed by their bytes (the key's text, every value, a fixed overhead per entry, row and value) and the least recently used are evicted past `OBJECT_CACHE_SIZE`; an entry heavier than a sixteenth of the size is not stored, so one crafted request cannot empty the cache or grow it. Requests can fill the cache with their own keys (searches, unknown slugs), which only evicts other entries
- No user's answer for another: the key holds every bound value, so a statement that depends on the user (private posts, own posts, capabilities) is cached under that user's values only. Each lookup hands out a shared, read only copy, which no request can change
- Secrets stay out of the cache, as listed above, and the cache is never written to disk, logged or shown: Site Health shows whether it is on, its size, its time to live and its counts only
- Known limits: a process that stops between a commit and the replacement of the stamp file leaves the other processes' caches stale for at most the time to live; a database reached in one process both by socket and by host and port would have two caches, which HyScribe never does

## Consequences

- Reads of unchanged rows answer from memory; the first read after a write to a table misses for every statement of that table
- Every golden passes with the cache on and off, on MariaDB and MySQL: the tests run with `OBJECT_CACHE=on` as well, and a test that writes to the database without the writer empties the cache of that database, as an operator would
- A write made outside HyScribe by anything but a HyScribe process shows within the time to live, not at once
- `hyscribe/cache/` holds the stamp file; it is safe to delete

## Amendment (2026-12-05): no round trip on a warm page

With the result cache warm, a visitor's page still sent one statement, the role definitions, which are read on every request and never kept; an admin screen sent 11 to 21, most of them the reads this ADR never keeps (the logged in user's password hash and role, the role definitions) and an action that every admin view opens to schedule core's cron events, whose reads run in the transaction. Posts, terms, users, meta and the other options already answered from the cache, so a second cache of the same objects, as WordPress's `get_post()` or `get_term()` caches keep them, would save no round trip; decoding a kept answer costs a few microseconds of a page's milliseconds.

- **The autoloaded options without their secrets.** The autoloaded options are read in one statement that names no secret, and the rows whose option name is a secret or a role (the stems listed above, so `{prefix}user_roles` among them) are dropped from the answer before it is kept or handed out, whether the cache is on or off. Such an option is read by name when something asks for it, as `get_option()` reads an option missing from `alloptions`, and that read is never kept: the role definitions are now read only when a capability is checked, still from the database every time. A visitor's page needs no statement once the cache is warm
- **`alloptions` decoded once.** The options map every request starts from is built from that answer and kept beside it, for as long as the cache hands out the same answer (the same shared copy): it is rebuilt exactly when the answer is read again, so it follows the answer's generations, time to live and stamp file with no rule of its own, and it holds nothing the answer does not
- **Read before opening an action.** An admin view schedules core's cron events only when the autoloaded `cron` option, as the request read it, lacks one of them; the action then checks again in its transaction, as before. PHP decides the same from its `alloptions` cache. A `cron` option changed outside HyScribe is seen within the time to live, as every other read
- **Still never kept:** credentials, sessions, a user's role and level and the role definitions, as above, and every read made inside a write action, which reads the transaction's own view of the rows

## Amendment (2026-12-23): the mark of a commit in the stamp file

A commit marks its tables in the stamp file before it is sent, and its answer clears the mark, so another process holds no answer of those tables while the commit may land.

- **The mark and its end.** The stamp holds, for each core table, a count of the commits marked and not answered and the wall clock time their hold ends, the time of the last mark plus a minute. A table is held only while its count is over 0 and that time is ahead, and never for longer than a minute from the moment a process first looks, so a clock set back holds no longer. A process killed mid-commit leaves no table held past the minute. A mark made after the hold ran out starts the count again at 1
- **When a hold runs out.** The first look of a process past the end forgets everything it kept, as an answer does, so a commit that lands late leaves nothing stale beyond the limit this design already accepts. An answer that finds the count at 0, as when the stamp was deleted meanwhile, still writes a new stamp, so the other processes forget
- **A stamp of an unknown length** (cut short, or written by an earlier version) is read as every table held for a minute. The next commit replaces it with a valid stamp in which every table is held for a minute, besides its own mark, so a site never stays read only; `hyscribe cache flush` replaces it at once
- **Flush** writes an empty stamp, which clears every mark as well as emptying the caches of every process
- A commit that fails to mark its tables is not sent, and announces nothing. A stamp of the right length that cannot be read is read again at the next look. While a commit may still land, a page that misses goes straight to the route: it is neither held for a single fill nor compressed

## Amendment (2026-12-26, accepted 2026-12-30): what a request keeps for its extensions

An extension's read of an option, a transient, a post or its metadata keeps its answer for the rest of the request, whether `OBJECT_CACHE` is on or off, as PHP's object cache does within one request.

- **What is kept.** The autoloaded options, read together once; an option, a transient with its timeout, or a post read by name, once each, a missing one too; an object's metadata, with that of the posts of the same query read together, as `update_meta_cache()` does. At most 16 MiB a request
- **A table's columns.** What `$wpdb->insert()` and `update()` check their values against is read once a request, as `$wpdb` keeps it. Only an activation, an upgrade or a removal changes an extension's tables, and those read them each time
- **Reads start no action.** An extension's reads outside a transaction run on the read connection. Before, each opened an action of its own on the write connection, which checked the database's version again
- **Writes.** Each answer is kept under its table's generation, which every committed write in this process moves, so a request reads its own writes and those of other requests at once. Inside a transaction an extension reads a table the transaction wrote through the transaction, and nothing of that is kept; an option, a post or metadata of a table it did not write is answered from what the request keeps, as PHP's cache answers it. A statement on a table of the extension's own writes no core table; one that writes a core table counts as a write of all of them. A write of another process is seen by the next request
- **Secrets.** Rows that hold keys, sessions or roles are never kept, by the same list as the object cache
- **Permissions.** The check of an extension's permission runs before each read, kept or not
- **Extensions' own SQL.** A statement an extension writes a core table with moves the generation of every table, so nothing kept outlives it

## Amendment (2026-12-28, accepted 2026-12-30): a request reads each row once, on the page too

- **Every read.** What the amendment of 2026-12-26 keeps for options, posts and metadata is now kept for every selection of core tables a request's extensions make through the host: terms, a post's terms (all its taxonomies at once, with those of the posts of the same query), counts and lists. The page's own reads and the `context` calls of extensions share a second store of the same kind, over the object cache when it is on. At most 16 MiB each
- **Fresh.** The rules are those of the first amendment: an answer is kept under the generations of the tables it read, which every committed write moves, by the core, by an extension's calls or by its SQL on core tables. A table an open transaction wrote is read in it and not kept. While a commit may still land nothing kept of its tables is answered. The stamp file is now looked at before each use, so a write of another process is seen within the request too
- **Never kept:** rows with secrets, sessions or roles, by the same list; and the users read with their credentials, which `get_user_by` and the profile calls use
- **Whose.** The store belongs to one request and ends with it. A permission is checked before the read, kept or not
- **Parents.** The terms and pages above another, which its link names, are kept by ID with their slug and parent only. A link of a category 1,000 levels deep reads each parent once in the request, however many links there are, and a loop in the parents ends the walk
