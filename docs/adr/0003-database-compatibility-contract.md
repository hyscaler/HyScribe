# 0003: Database compatibility contract

- Status: Accepted (2026-10-26, accepted 2026-11-10)
- Date: 2026-10-26

## Context

The core promise is that an existing WordPress database works unchanged and remains usable by PHP WordPress at any time.

## Decision

- HyScribe never alters WordPress core tables or indexes (one exception since 2026-12-17, below)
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

## Amendment (2026-12-17): indexes an extension declares

PHP plugins add indexes to WordPress's tables where their queries need one. WooCommerce adds three to `wp_comments` when it is installed, each once `SHOW INDEX` finds none of its name, keeps them when it is deactivated, and drops them in `uninstall.php` only where the site asks for all its data to be removed (`WC_REMOVE_ALL_DATA`). An index changes no row and no answer, PHP WordPress works over it unchanged, and its own `dbDelta()` leaves it alone.

- An extension may add indexes to WordPress's tables when its manifest declares each one, table, name and columns, under `[database] indexes`. The Plugins screen lists them apart ("Indexes it adds to WordPress's tables") before the administrator activates the extension, and an update that asks for another is approved again, as for every grant
- Indexes only. No column, key, engine, charset or other property of a core table is ever changed, and nothing here makes or drops one of WordPress's own indexes: a declaration that takes a core index's name refuses the package
- A declared index is plain. `UNIQUE` is refused, as it could refuse rows WordPress writes; so are `FULLTEXT`, `SPATIAL`, expressions and prefix lengths
- The extension sends no DDL. It names an index its manifest declares, and the host writes the `ALTER TABLE` from the declaration, whose every name is letters, digits and `_`
- Added in `activate` and `upgrade` only, before the extension's first statement and before its first write to WordPress's tables in that action (a post, a page, a term or a user option): those writes sit in the action's open transaction, whose locks the build, on a connection of its own, would wait on, so an add after one is refused with an error naming that. Left alone when the table has it, whoever made it. Names stay as the PHP plugin writes them, so two extensions can meet on one: an index of that name on other columns, or of another kind, is an error that names it, where PHP takes the name for the index, and a package that declares one beside an installed plugin's is refused
- Deactivation keeps it, as PHP does. The extension's `uninstall` may drop it, only where its columns are the declared ones and no other active plugin declares the name. A plugin that is installed but not active keeps none, as it may never run its own `uninstall`, and adds its index again in `activate`; `hyscribe plugin delete --keep-data` runs no `uninstall`, so it stays
- Bounded: 8 indexes to an extension, 8 columns to an index, 5 seconds to wait for another's lock and 30 seconds to build, after which the server's work is killed and the table is as it was. The build is not charged to the extension's own call time, at most half a second for a lifecycle call, which an index on a large table outruns: the host's bound holds instead, as for `dbDelta()`, and the call as a whole still ends at its 30 second wall ceiling
- Proof: `reference/db/indexes-golden.sh` records what PHP leaves of WooCommerce's three indexes and another, added, asked for again and dropped (`indexes_are_added_and_dropped_as_php_does`, on MariaDB and MySQL); the refusals are `nothing_but_a_plain_index_is_read`, `no_index_of_wordpress_s_is_taken`, `declared_indexes_follow_the_lifecycle`, `an_index_of_the_same_name_is_not_taken_for_ours`, `refuses_a_plugin_taking_anothers_index` and `uninstalling_keeps_an_index_another_declares` and, for the refusal after a write, `declared_indexes_follow_the_lifecycle`
