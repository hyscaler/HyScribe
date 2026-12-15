# 0003: Database compatibility contract

- Status: Accepted (2026-10-26, accepted 2026-11-10)
- Date: 2026-10-26

## Context

The core promise is that an existing WordPress database works unchanged and remains usable by PHP WordPress at any time.

## Decision

- HyScribe never alters WordPress core tables or indexes
- All writes must be values PHP WordPress could have written for the same action, including PHP-serialized formats byte for byte
- HyScribe-only state goes in tables named `{prefix}hyscribe_*`, created only when needed and safe to drop
- Writes are refused when `db_version` is newer than the newest supported version
- First run defaults to shadow (read-only) mode

## Consequences

- Some data structures will be less convenient than a native Rust design would choose
- Every write path needs a write-compatibility test against PHP WordPress
- Switching back to PHP WordPress stays a supported, tested operation

## Amendment (2026-12-11): the database upgrade

WordPress 7.2 raises `db_version` from 61833 (every 7.0 and 7.1 release) to 64486. Its schema is unchanged; its upgrade adds the option `wp_random_base`, deletes the options WordPress no longer uses (`can_compress_scripts` among them), sets `db_version` and `db_upgraded`, and the next admin page flushes the rewrite rules and sets `db_upgraded` back.

- HyScribe now writes that upgrade, the rows PHP 7.2's `wp_upgrade()` writes and nothing else (no table or column is touched, and `dbDelta()` is never run over core's tables)
- It runs only when an administrator asks: hs-admin's Database Update Required screen, which PHP shows to anyone and which runs the same upgrade for any caller, or `hyscribe upgrade`; the service never upgrades on its own at start
- Until then a database at 61833 is served as PHP 7.2 serves it: the front end works, and every hs-admin screen that posts nothing redirects to the update screen
- HyScribe writes to databases at 61833 and at 64486, and refuses any other `db_version`
- After the upgrade the site's database is at 7.2's version: switching back to PHP WordPress needs 7.2 or later (PHP 7.1 and older would ask to downgrade or refuse). The README and docs/operators say so
- "Switching back to PHP WordPress stays a supported, tested operation" holds for PHP 7.2 and later once a site was upgraded, and for any PHP 7.0 or later while it was not

## Amendment (2026-12-15): declared indexes of an extension on core tables

Plugins that keep a lot of their data in core tables add indexes to them: a shop plugin adds three indexes on `wp_comments`, over `comment_type`, `comment_approved`, `comment_date_gmt` and `comment_post_ID`, because it stores its order notes and reviews as comments and reads them by type. Without the indexes a port reads those comments by scanning the table.

- An extension may add an index to a WordPress core table, and only an index: never a column, a change to a column, a key that constrains data (`UNIQUE`, `PRIMARY`, `FULLTEXT`), a table option, or any other statement on a core table
- Each index is declared in the manifest (`[database] core_indexes`, `table.name (column, ...)`): a WordPress table, a name of lower case letters, digits and `_` that is not one of WordPress's own indexes, and 1 to 16 of the table's columns. The Plugins screen lists them, and the administrator approves them with the other grants before activation
- It is added only in the extension's `activate` or `upgrade`, as PHP's plugin adds it: `ALTER TABLE ... ADD INDEX` when no index of that name is there, on a connection of its own, the statement written from the checked declaration; and dropped only in its `uninstall`, which the plugin does in PHP when the site asks it to remove its data
- Why this stays within the contract: an index holds no data and changes no row, PHP WordPress reads and writes the table the same with or without it, and core's own `dbDelta()` leaves an index it does not know in place. A site switched back to PHP WordPress with the PHP plugin finds the indexes it would have added itself. Data stays what PHP WordPress could have written, and HyScribe itself still never alters a core table
- Checked against PHP: `reference/db/core-index-golden.sh` records `SHOW CREATE TABLE wp_comments` before, after the plugin's `ALTER TABLE`, after a second activation and after the drops, on MariaDB and MySQL, and the port leaves the same table at each step

