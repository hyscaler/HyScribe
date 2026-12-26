# Backups and upgrades

## What to back up

| What | Where | Why |
| --- | --- | --- |
| The database | MySQL or MariaDB | All content, users and settings. HyScribe keeps none of these anywhere else |
| `.env` | `hyscribe/.env` | Database credentials, keys and salts. Losing the keys and salts logs everyone out. Keep the copy as private as the file (mode `0600`) |
| Uploads | the site's `wp-content/uploads` (`UPLOADS_DIR`), or `hyscribe/uploads/` when that is not set | Media files, as for any WordPress site. Scheduled jobs delete personal data exports older than three days from its `wp-personal-data-exports` folder |
| `sessions/` | `hyscribe/sessions/` | Optional: without it users log in again |
| Extensions | `hyscribe/plugins/`, `hyscribe/packages/` and `hyscribe/registry/` | Only when extensions are installed: their folders with their approvals and fault counts, the kept packages, and the registry's verified key list and index. Reinstalling the packages also brings them back |
| `logs/` | `hyscribe/logs/` | Optional |

Not needed: the binary, `LICENSE`, `THIRD-PARTY-NOTICES`, `README.txt`, `.env.example` and `docs/` (all in the archive), and `run/`.

## Database

HyScribe writes each action in one InnoDB transaction, so a consistent dump needs no downtime:

```
mysqldump --single-transaction --default-character-set=utf8mb4 -u USER -p DBNAME > site.sql
```

Use `mariadb-dump` on MariaDB. A dump taken while HyScribe runs in primary mode is as valid for PHP WordPress as one taken under PHP WordPress.

## The `hyscribe/` folder

From the folder holding `hyscribe/`:

```
tar -czf hyscribe-backup.tar.gz hyscribe/.env hyscribe/sessions hyscribe/logs
```

Add `hyscribe/uploads` when the site's uploads live there, and `hyscribe/plugins hyscribe/packages` (with `hyscribe/registry` when it exists) when extensions are installed. Back up an `UPLOADS_DIR` outside `hyscribe/` as you did under PHP WordPress.

## Restore

1. `./hyscribe service stop`
2. Restore the database: `mysql -u USER -p DBNAME < site.sql` (`mariadb` on MariaDB)
3. Restore the files from the folder holding `hyscribe/`: `tar -xzf hyscribe-backup.tar.gz`, and the uploads folder
4. `chmod 600 hyscribe/.env` if the restore changed its mode: HyScribe refuses to start otherwise
5. `./hyscribe config check`, then `./hyscribe service start`

A database restored from a dump taken under PHP WordPress works the same way. Restoring `sessions/` from an older backup brings back sessions that have since been logged out; leave it out to make everyone log in again.

## Upgrades

An upgrade replaces the files the archive ships and keeps everything else (`.env`, `sessions/`, `logs/`, `uploads/`, and the extensions' `plugins/`, `packages/` and `registry/`).

1. Download and verify the new archive ([install.md](install.md))
2. Back up as above
3. From the folder holding `hyscribe/`:

```
hyscribe/hyscribe service stop
tar -xzf hyscribe_<version>_linux_amd64.tar.gz
hyscribe/hyscribe version
hyscribe/hyscribe config check
hyscribe/hyscribe service start
```

4. Read the log (`./hyscribe service log`) for the new version and any `writes refused:` or `cron:` line

HyScribe never alters WordPress tables on start, so there is no migration to run, and rolling back is extracting the old archive the same way. Below v0.2.9, a plugin whose permissions were decided on v0.2.9 or later does not run until its approval is back: with the service stopped, put back the `hyscribe/plugins/` folder of a backup made before the update, or deactivate and activate the plugin on the old version, which approves everything it asks for. Its settings and data stay in both cases. A version below v0.2.5 cannot use the plugin registry: v0.2.5 changed the registry's key list to a single root key, so the older binary does not verify it. Install plugins from local signed files there, and keep `registry/` out of the way (it is safe to delete) until you are back on v0.2.5 or later.

A built in `hyscribe update` command does not exist yet.

## When WordPress itself changes

- Each HyScribe release supports a fixed set of WordPress database versions (`db_version`), today WordPress 7.0, 7.1 and 7.2
- If the database is upgraded by a newer PHP WordPress, HyScribe refuses every write until a release that supports it, and logs `writes refused:` at start. Reads go on
- Upgrade HyScribe before or together with PHP WordPress, never after a schema change it does not know

## Scheduled jobs

In primary mode the service runs WordPress's scheduled core jobs and the events of active HyScribe extensions once a minute, taking the same `doing_cron` lock PHP WordPress takes, so the two never run them at once. The weekly Site Health check is one of them: it runs HyScribe's own Status tab checks and stores their counts, so the Dashboard widget has an answer before anyone opens Site Health. Events of PHP plugins and of WordPress's update checks stay in the `cron` option for PHP WordPress. To run them from the system's cron instead, set `DISABLE_WP_CRON=true` and add a line such as:

```
* * * * * /srv/hyscribe/hyscribe cron run
```

Cron does not run in shadow mode, nor when an `object-cache.php` sits in the `wp-content` folder above `UPLOADS_DIR`, since a persistent object cache keeps PHP's lock out of the database. `cron run` refuses to run in either case.

A failing job is logged (`cron: <hook> failed and is tried again in the next run`), keeps its event, and its hook is not tried again in the same run but in the next.

To keep PHP plugins' events and the update checks running, call PHP's `wp-cron.php` from the system's cron as well, as before (see [switching.md](switching.md)).

## Moving a site to a new address

`./hyscribe search-replace <old> <new>` replaces an address in the core tables, as `wp search-replace` does, when a site moves to a new domain or from `http` to `https`: the content, titles, excerpts, comments, meta, options (widgets and menus among them), term descriptions, user websites and links. `WP_HOME` and `WP_SITEURL` change where the site answers; this command changes the addresses saved in its content.

- It makes no backup. Dump the database first (see above)
- Without `--apply` it only reads: it prints the rows and replacements per column and writes nothing. Run it first, then run it again with `--apply`
- PHP serialized values are unpacked, replaced in every string and packed again with the right lengths, also those nested in serialized strings; array keys are not replaced. The address is replaced in its JSON escaped form (`http:\/\/example.com`) too. A serialized value that does not decode, or holds the address where it cannot be rewritten safely, or would not fit its column once rewritten (a user's website keeps 100 characters), is left as it is and counted, with its row IDs, in the report
- The match is exact, upper and lower case apart, as `wp search-replace`'s is
- `guid` is left alone, as WordPress says it should be; `--include-guid` replaces in it too. Email addresses, names, slugs and passwords are never searched
- `--tables posts,postmeta` limits the run to some tables (with or without the prefix) and `--skip-columns meta_value` leaves columns out. Without `--tables` only the core tables are searched
- A plugin's own table is searched when `--tables` names it, for example `--tables wp_actionscheduler_actions,wp_wc_orders_meta`: every `VARCHAR` and `TEXT` column of it, as `wp search-replace` takes them, with serialized values and values that would not fit handled as in the core tables. Look at the dry run first, as such a table may hold names or keys with the address in them, and leave columns out with `--skip-columns`. Not searched and refused by name: a table without a primary key of one integer column, with a key below 1, or of an engine that cannot roll back (MyISAM)
- It writes in transactions of 500 rows, so a stop in the middle leaves the rows written so far replaced and the rest as they were, and the command says so. Running it again finishes the work, unless the new address holds the old one (`http://a.test` to `http://a.test/blog`): the rows already written would be replaced twice, so restore the dump first
- Primary mode only: in shadow mode it refuses, as it would write. It empties the running service's object cache and page cache, as `cache flush` does
- Run it from the command line as the site's user, never as root. Neither a request nor an extension can start it
