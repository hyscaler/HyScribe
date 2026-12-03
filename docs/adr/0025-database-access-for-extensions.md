# 0025: Database access for extensions

- Status: Accepted (owner decision 2026-12-01)
- Date: 2026-12-01

## Context

Almost every WordPress plugin of any size talks to the database through `$wpdb`: WooCommerce, Yoast SEO's indexables, Elementor's submissions and events, Redirection, Action Scheduler, form plugins' entry tables. The owner's decision (2026-12-01): "SQL Access for Plugins is required as almost all WP Plugins have SQL Access", and a security model is to be built for it.

What exists:

- Extensions reach data only through typed host calls checked against manifest grants (ADR 0022): options, meta, transients, posts through `query` and `posts::insert`, users through `[users]` with the visitor rule (ADR 0022's 2026-12-01 amendments), roles
- The manifest key `[capabilities] db_tables` is reserved and refuses the package. EXTENSIONS.md sketched declared tables with typed queries only
- `hyscribe-db` is the one layer that writes SQL (ADR 0006, ADR 0014): statements joined from `&'static str` fragments, the table prefix (`[A-Za-z0-9_]`) the one inserted name, every value bound; reads run on a read only session, as `DB_READ_USER` when it is set; an action's writes share one transaction, rolled back unless committed (ADR 0010, ADR 0012); the session's `sql_mode` is what `wpdb::set_sql_mode()` leaves
- Budgets count the extension's own CPU time; time in host calls is the host's (ADR 0022's 2026-11-30 amendment)
- MariaDB and MySQL are both supported servers (ADR 0014)

What PHP gives a plugin: one connection with the site's database account, every table of the database and of any other database the account reaches, `LOAD_FILE` and `INTO OUTFILE` when the account has `FILE`, `SLEEP` without limit, the password hashes, reset keys, session tokens and application passwords, and string escaping as the only protection against injection. Porting that as it is would make the sandbox of ADR 0022 pointless.

## Decision

Extensions get a guarded `$wpdb`: real SQL, parsed and checked on the host, rebuilt from its parse tree with every value bound, run against tables the administrator granted, with secret columns and rows out of reach, within the extension's time budget.

### The SDK surface (SDK 0.7)

The new `db` interface and the SDK's `db` module, by WordPress's names:

| WordPress | HyScribe SDK |
| --- | --- |
| `$wpdb->prefix`, `$wpdb->posts`, `$wpdb->options` and the other core table names | `db::prefix()`, `db::posts()`, `db::options()` and the rest; `db::table("cf7_log")` is `{prefix}cf7_log` |
| `$wpdb->prepare( $query, ...$args )` | `db::prepare(query, args)`, answering a `Prepared` (the query and its arguments, never a string with values in it); `Prepared` values join with `Prepared::join` and `+`, as plugins implode prepared pieces |
| `$wpdb->query`, `get_results`, `get_row`, `get_var`, `get_col` | the same names, taking a `&str` without values or a `Prepared`; `get_results` takes `OBJECT`, `OBJECT_K`, `ARRAY_A` or `ARRAY_N` as an enum; `get_row` and `get_var` take PHP's row and column offsets |
| `$wpdb->insert`, `update`, `delete`, `replace` with `$format` and `$where_format` | the same names; the host builds the statement from its own fragments as `hyscribe-db` does, so these never go through the parser |
| `$wpdb->insert_id`, `rows_affected`, `num_rows`, `last_error`, `last_query` | the same, as fields of the `Db` handle; `last_query` is the rebuilt statement with `?` markers |
| `$wpdb->get_charset_collate()` | `db::charset_collate()` |
| `$wpdb->esc_like()` | `db::esc_like()`, a pure function in the SDK, PHP's escaping of `\`, `%` and `_` |
| `dbDelta()` | `db::delta(sql)`, served in `activate`, `upgrade` and `uninstall` only (below) |
| `SHOW TABLES LIKE '{$table}'` | `db::table_exists(name)`, for tables the extension is granted; `SHOW` itself is refused |

- Values come back as PHP's `mysqli` text protocol gives them to `$wpdb`: every column a string or null, integers in decimal, dates as stored (zero dates kept), `DECIMAL` as its text, `FLOAT` and `DOUBLE` as the server prints them, binary columns as bytes. The host reads rows through the binary protocol, so its conversion to text is checked against PHP's `get_results()` over a table of every column type (golden `db-values`)
- A statement that fails answers as `$wpdb` answers it: `false` (or `null` for `get_var`) with `last_error` set to the server's code and message. That is the plugin's error, not a fault, and counts nothing

### The statements: one, of five kinds, parsed on the host

Every `query` and `get_*` call goes through the checker, a new crate `hyscribe-sqlcheck` with no I/O:

1. **Size.** The text is at most 256 KiB of UTF-8, the arguments at most 16 MiB together; anything over answers `invalid`
2. **Placeholders.** For a `Prepared`, its placeholders are turned into markers (below)
3. **Parse.** The `sqlparser` crate's MySQL dialect parses the text, with its recursion limit at 50. Exactly one statement, or `invalid`. A comment of any kind (`--`, `#`, `/* */`, and MariaDB's executable `/*! */` and `/*M! */` above all) refuses the statement: no port needs one, and a comment is where checker and server disagree most
4. **Kinds.** `SELECT` (with `UNION`, joins, subqueries at any depth, derived tables, non recursive `WITH`, `GROUP BY`, `HAVING`, `ORDER BY`, `LIMIT`, `DISTINCT`, `SQL_CALC_FOUND_ROWS`, index hints), `INSERT` (rows or `SELECT`, `IGNORE`, `ON DUPLICATE KEY UPDATE`), `UPDATE` and `DELETE` (one table or several joined, `ORDER BY` and `LIMIT` on one), `REPLACE`. Everything else is refused: `SET`, `SHOW`, `DESCRIBE`, DDL, `GRANT`, `LOCK`, `HANDLER`, `CALL`, `DO`, `PREPARE`, `EXECUTE`, `LOAD DATA`, transaction control, `TRUNCATE`
5. **Clauses refused inside them:** `INTO` of any kind (`OUTFILE`, `DUMPFILE`, variables), `FOR UPDATE`, `LOCK IN SHARE MODE`, `FOR SHARE`, `WITH RECURSIVE`, `PARTITION`, `RETURNING`, `HIGH_PRIORITY`, `LOW_PRIORITY`, `DELAYED`, `LIMIT ROWS EXAMINED`; user variables (`@v`), system variables (`@@v`), `:=`; `||` and `&&` (their meaning follows `sql_mode`; ports write `OR` and `AND`); `BINARY` as an operator; charset introducers (`_latin1'...'`), `N'...'`, and hexadecimal and bit literals (`0x41`, `X'41'`, `b'1'`), whose type depends on context
6. **Names.** Every identifier is ASCII letters, digits, `_` and `$`, at most 64 bytes, quoted or not; anything else is refused, so no confusable or case folding trick names a table. A qualified name (`db.table`) is refused, which shuts out other databases, `information_schema`, `performance_schema`, `mysql` and `sys` by construction. A `WITH` name or alias equal to a table name is refused
7. **Tables.** Every table the tree names, at any depth (joins, subqueries in any clause, derived tables, `INSERT ... SELECT`, multi table targets), must be granted (below): to read for a table read, to write for a table written. A name is compared byte for byte with `{prefix}{granted name}`
8. **Functions.** A function is allowed only if it is on the host's list, a constant reviewed like the sensitive hooks list: comparison and control (`IF`, `IFNULL`, `NULLIF`, `COALESCE`, `CASE`, `GREATEST`, `LEAST`, `FIELD`, `FIND_IN_SET`), strings (`CONCAT`, `CONCAT_WS`, `LENGTH`, `CHAR_LENGTH`, `LOWER`, `UPPER`, `SUBSTRING`, `SUBSTRING_INDEX`, `LEFT`, `RIGHT`, `TRIM`, `LTRIM`, `RTRIM`, `REPLACE`, `LOCATE`, `INSTR`, `LPAD`, `RPAD`, `REVERSE`), numbers (`ABS`, `CEIL`, `FLOOR`, `ROUND`, `TRUNCATE`, `MOD`, `RAND`), dates (`NOW`, `CURDATE`, `CURRENT_TIMESTAMP`, `UTC_TIMESTAMP`, `DATE`, `DATE_FORMAT`, `DATE_ADD`, `DATE_SUB`, `DATEDIFF`, `TIMESTAMPDIFF`, `UNIX_TIMESTAMP`, `FROM_UNIXTIME`, `YEAR`, `MONTH`, `DAY`, `DAYOFMONTH`, `HOUR`, `MINUTE`, `SECOND`, `WEEK`, `YEARWEEK`), aggregates (`COUNT`, `SUM`, `AVG`, `MIN`, `MAX`, `GROUP_CONCAT`), `CAST` and `CONVERT` to a type (never `USING`), `MD5`, `SHA1`, `SHA2`, `UUID`, `JSON_EXTRACT`, `JSON_UNQUOTE`, `JSON_CONTAINS`, `MATCH ... AGAINST`, `REGEXP`, `LIKE ... ESCAPE`, `FOUND_ROWS()`, `ROW_COUNT()` and `LAST_INSERT_ID()` without an argument. Not on it, among others: `LOAD_FILE`, `SLEEP`, `BENCHMARK`, `GET_LOCK` and the other lock functions, `MASTER_POS_WAIT`, `USER`, `CURRENT_USER`, `DATABASE`, `VERSION`, `CONNECTION_ID`, `REPEAT`, stored functions of any name. A collation (`COLLATE`) is a name from the server's own list
9. **Scopes and secrets.** The tree is rewritten for core tables that hold secrets or rows another grant governs (below)
10. **Rebuild.** HyScribe's own printer writes the statement from the checked tree, and only that text runs (below)

The checked statement is a type only the checker can make (`CheckedStatement`, its constructor private), and `hyscribe-db` runs only that type for extensions: no method takes extension text.

### Rebuilt from the tree, every value bound

The printer is the reviewed exception to "no string built SQL" and keeps its discipline: what it writes is fixed keyword and operator fragments, identifiers the checker accepted (always in backticks), canonical numbers, and `?` markers.

- **Every string literal becomes a bound parameter**, wherever the plugin wrote it, so no byte of a value is ever SQL text. Numbers are printed by the printer from their parsed value in one canonical form (`-12`, `1.5`, `1e3` as `1000`, `.5` as `0.5`); `NULL`, `TRUE` and `FALSE` as keywords. A positional `ORDER BY 2` or `GROUP BY 2` keeps its integer as text, since a bound value there would sort by a constant
- **Every compound expression is parenthesized**, function names are followed directly by `(`, and logical operators are `AND`, `OR`, `NOT`, so the text parses the same under any `sql_mode` (`PIPES_AS_CONCAT`, `HIGH_NOT_PRECEDENCE`, `IGNORE_SPACE`, `ANSI_QUOTES`, `NO_BACKSLASH_ESCAPES` change nothing in it)
- The printed text is therefore made of a closed alphabet: keywords, backticked ASCII identifiers, digits, operators, parentheses, commas and `?`. No quote character, backslash or byte above 127 ever appears in it
- **Round trip.** The printed text is parsed again by the same parser, and the tree must equal the checked tree; any difference refuses the statement and is logged as a checker bug. The printer covers only the node types the checker allows, so a node it cannot print exactly is a node the checker refused first
- The statement runs as a server side prepared statement over `sqlx` (binary protocol), which takes one statement only; the connection never enables multiple statements. The canonical text keeps `sqlx`'s statement cache effective

### `prepare` and its placeholders

`db::prepare` follows `wpdb::prepare()` as of WordPress 7.1, with values bound instead of escaped:

- `%s`, `%d`, `%f`, `%F`, `%i` and `%%`, and their numbered forms (`%1$s`), are the placeholders; each becomes a marker in the text before parsing, and the marker a `?` after it
- `%s` binds the argument as text. PHP strips quotes around `'%s'` and `"%s"` and quotes every `%s` itself, so quoted and unquoted `%s` both mean a string value, and both bind as one. A numbered `%1$s` that PHP leaves unquoted (its value would become SQL text in PHP) is refused with `invalid`
- `%d` binds PHP's `intval()` of the argument and `%f` and `%F` its `floatval()`, both through `hyscribe-phpser`'s casts already checked against PHP (`cast.tsv`)
- `%i` (an identifier, WordPress 6.2) is not bound, as identifiers cannot be: its argument must pass the identifier rule above, and when it stands where a table goes, the table rule; it is printed in backticks
- `%%` is a literal `%`; any other `%` PHP would escape as unrecognised is a literal `%` too. Flags, widths and precisions (`%5s`, `%.2f`) are refused with `invalid`
- An argument count that does not match the placeholders answers `invalid`, where PHP warns and answers an empty string; a `null` argument binds as PHP's `''` for `%s` and `0` for `%d`, as PHP's casts give
- `LIKE` patterns: a plugin writes `'%' . esc_like($term) . '%'` as the argument of a `%s`; the bound value carries `esc_like()`'s backslashes, and `\` is the `LIKE` escape character, which the extension session keeps by never setting `NO_BACKSLASH_ESCAPES` (the printed text has no backslash, so the mode only matters for the default escape character; the host removes it from extension sessions)
- A plain `&str` query with literal values in it is not an injection risk to the host, since its literals are bound too; it is the plugin's own risk, confined to its grants, as in PHP. Ports use `prepare` so that a value never changes the statement's shape

### The grant: `[database]`

```toml
[database]                              # SDK 0.7
own = ["cf7_log", "cf7_log_meta"]       # tables it creates and owns, without the prefix
read = ["posts", "postmeta"]            # tables it only reads
write = ["wc_orders"]                   # tables it reads and writes
```

- Names are without the prefix, lower case ASCII letters, digits and `_`, at most 48 bytes (so `{prefix}{name}` fits 64 with a prefix of 16). `own` implies `read` and `write`; `write` implies `read`. A name in two lists, a core table under `own`, or an `own` name of the form `<digits>_...` (a multisite site's tables) refuses the package. `*` is refused
- `own` names no other installed extension's `own` table; the second install is refused. Another extension's table, or a table a PHP plugin left, may be named under `read` or `write`
- An `own` name that would make `{prefix}{name}` another installation's core table (the database holds `{prefix}{x}options` and `{prefix}{x}posts` for its leading part `x`) refuses activation, with the reason
- The Plugins screen lists the three lists before activation, core tables in words ("Reads every post, drafts and private posts included"; "Writes comments"), and an update that adds a table or moves one from `read` to `write` needs approval again, as any capability increase does. Approval lives in `approved.ext.toml` as before
- `[capabilities] db_tables` stays refused

### Core tables, scopes and secrets

Granting a core table never reaches past what the existing grants and rules allow; otherwise SQL would undo them, as the `meta` interface once undid the visitor rule.

- **Whole tables:** `posts`, `terms`, `term_taxonomy`, `term_relationships`, `comments` and `links`, read and written as granted, as a PHP plugin reads and writes them
- **Row scoped tables:** each reference to one of these in the tree is replaced by a derived table holding only the rows another grant covers, `(SELECT <columns> FROM wp_options WHERE <scope>) AS o`, which MariaDB and MySQL merge into the outer query, so indexes still serve it:
  - `options`: the option names of `[capabilities] options` and the options readable without a grant (ADR 0022)
  - `postmeta`, `termmeta`, `commentmeta`: the keys of `[meta] keys` (read and write) and `read` (read only)
  - `usermeta`: the same keys, and only for the users the visitor rule shows the reader (ADR 0022's 2026-12-01 amendment), read only
  - `users`: read only; only `ID`, `user_login` (with `[users] logins`), `user_nicename`, `display_name`, `user_url`, `user_registered` (with `[users] profiles`), for the users the visitor rule shows
- **Writes to row scoped tables:** `UPDATE` and `DELETE` get the scope added to their `WHERE` for each scoped target; an assignment to the scope's key column (`option_name`, `meta_key`, the meta's object id) is refused; `INSERT` and `REPLACE` take only rows whose key is a literal (bound) inside the scope, and `INSERT ... SELECT` into a scoped table is refused. `users` and `usermeta` are never written by SQL; the `[users]` and `meta` interfaces stay the way
- **Secrets, never readable or writable, whatever the grants:** `user_pass`, `user_activation_key` and `user_email` of `users` (the derived table does not have them, so a select list, `*`, a `WHERE`, a join condition or an expression naming them fails as an unknown column, and is refused by the checker before it runs); the user meta keys `session_tokens`, `_application_passwords` and any key ending in `capabilities` or `user_level`; the options `secret_key`, `auth_key`, `auth_salt`, `secure_auth_key`, `secure_auth_salt`, `logged_in_key`, `logged_in_salt`, `nonce_key`, `nonce_salt`, `recovery_keys` and `{prefix}user_roles` (the last through `[roles]` only); and any table named `{prefix}hyscribe_*` (ADR 0003's HyScribe state). A manifest naming one of these refuses the package. The list is a constant of the host and grows with any new secret
- `SELECT *` and `t.*` over a scoped table expand to the derived table's columns, so the secret columns are not in the answer; over a whole or own table they are the table's columns, as in PHP

### Plugin tables: `dbDelta`

- `db::delta(sql)` is a port of `dbDelta()`: it reads `CREATE TABLE` statements (nothing else; PHP's `dbDelta()` also runs `INSERT` and `UPDATE`, which are refused here), compares each with the table's columns and indexes, and creates the table or adds and changes columns and adds indexes exactly where PHP's would, never dropping one, answering PHP's list of what it did
- Only tables under `own`. The host reads the statement with its own narrow reader, not `sqlparser`, and writes the DDL itself: column types from a list (the integer types, `DECIMAL`, `FLOAT`, `DOUBLE`, `CHAR`, `VARCHAR`, the `TEXT` and `BLOB` types, `DATE`, `TIME`, `DATETIME`, `TIMESTAMP`, `YEAR`, `ENUM` and `SET` of literals, `JSON` as MariaDB's alias), `UNSIGNED`, `NOT NULL`, `NULL`, `DEFAULT` of a literal, `CURRENT_TIMESTAMP` and `ON UPDATE CURRENT_TIMESTAMP`, `AUTO_INCREMENT`, `PRIMARY KEY`, `KEY`, `INDEX`, `UNIQUE KEY`, `FULLTEXT KEY` with prefix lengths, and the table options of `get_charset_collate()` and `ENGINE=InnoDB`. Refused: foreign keys (one onto a core table would block core's deletes), `CHECK`, generated columns, other engines (ADR 0012 writes InnoDB only), `DATA DIRECTORY`, `INDEX DIRECTORY`, partitions, `COMMENT`, triggers, temporary tables
- Matches PHP: a golden runs a list of `CREATE TABLE` statements taken from real plugins (Yoast SEO's indexables, Elementor's, WooCommerce's, Action Scheduler's, Redirection's) through PHP's `dbDelta()`, then each again with a column added, changed and an index added, recording `SHOW CREATE TABLE` and `dbDelta()`'s answer after each step; HyScribe's port must leave the same `SHOW CREATE TABLE` and give the same answer
- **Where it runs.** DDL commits a transaction implicitly, so `db::delta` runs on a connection of its own as the main account, outside the action's transaction, with `lock_wait_timeout` at 5 seconds. It is served only before the extension's first statement on any of its own tables in that action (after one it answers `invalid`), so the action never holds a lock the DDL waits on. A delta that ran stays when the action fails, as a PHP plugin's tables stay when its activation dies
- **When it runs:** in `activate`; in a new `upgrade(previous_version)` export the host runs once, in an action of its own under the extension's lock, the first time a new version of an active extension loads and before it serves a request (the version it last ran is kept in `plugins/<id>/upgraded.txt`, written whole and renamed, read strictly as `faults.txt` is); and in `uninstall`. Elsewhere it answers `failed`. Ports write the PHP plugin's own schema version option as PHP does, so a switch back sees the schema as current
- **Deactivation keeps the tables.** `hyscribe plugin delete <id>` runs the extension's `uninstall` export, where `register_uninstall_hook()` or `uninstall.php` run in PHP, in an action, before it removes the files; there `db::drop(name)` drops a table under `own` and nothing else. A plugin that drops nothing in PHP drops nothing here. `--keep-data` skips `uninstall`. This is the first database write of `plugin delete`

### Where statements run

- **Reads:** on the extension's own account when it has one (below), else on the read session (`DB_READ_USER` or the read only session)
- **Writes in a page view or a REST request:** each statement in a transaction of its own, committed at once, as the options calls are (ADR 0022's 11.3 amendment); in shadow mode they answer `failed`
- **Writes in an action** (activation, an admin save, cron): in the action's transaction, so its rollback undoes them; a deadlock that rolls the transaction back closes the action's gate as for core's statements
- The session's `sql_mode` is `wpdb::set_sql_mode()`'s, less `NO_BACKSLASH_ESCAPES`; its character set is `utf8mb4`, fixed. A bound text value must be valid UTF-8 for a text column, else the call answers `false`, as `$wpdb->insert()` refuses invalid text (`strip_invalid_text()`)

### Limits

- **Time.** Each statement runs with a server limit of what is left of the call's budget (at least 1 ms, at most the 500 ms call ceiling): MariaDB's `SET STATEMENT max_statement_time=<s> FOR <statement>`, MySQL's `MAX_EXECUTION_TIME` hint for `SELECT`. For MySQL writes, and as a backstop on both, a watchdog sends `KILL QUERY <connection id>` from another connection 50 ms after the deadline. The limit covers lock waits
- **The time counts.** The wall time of a `db` call is added to the extension's call and request budgets, as an exception to "time in host calls is the host's": the database works for the extension, and an extension that could spend unlimited database time per request would be a denial of service the budgets exist to stop. A statement cut by its limit is a timeout fault (ADR 0022: the call ends, the value stays, three in 10 minutes disable)
- **Rows and bytes.** A statement's answer is at most 10,000 rows and 8 MiB by default; the manifest's `[limits]` may ask for up to `db_rows = 100000` and `db_mib = 32`, approved like the other limits. Past the cap the host stops reading, closes that connection, and answers `false` with `last_error` saying the result was too large; logged, not counted as a fault. PHP has no such cap; a port that needs more pages its query
- **Connections.** An extension's statements use the site's pools; with per extension accounts, each account's pool holds at most 2 connections, opened on demand and closed after 60 seconds idle
- Nothing bounds how much an extension may store in its tables over time, as nothing does in PHP; the database's own disk quotas are the operator's

### Defence in depth: a database account per extension

Where the configured account may create users, each extension with a `[database]` grant gets an account of its own, so a checker bug still cannot reach an ungranted table.

- `DB_EXTENSION_USERS` in `.env`: `auto` (the default), `on` or `off`. At start, under `auto` and `on`, the host checks that the main account holds `CREATE USER` and `GRANT OPTION` with the privileges it would pass on (`information_schema.USER_PRIVILEGES` and `SCHEMA_PRIVILEGES`, `IS_GRANTABLE`); under `on` a missing privilege refuses to run extensions with a `[database]` grant, under `auto` the host logs it once, Site Health's Info tab says so, and the checker alone guards
- The account is `hsx_<12 hex of the site and extension>` at the main account's host part, created at activation, granted `SELECT` on its read tables, `SELECT`, `INSERT`, `UPDATE` and `DELETE` on its write and own tables, column level `SELECT` on the permitted `users` columns, and nothing else: no `FILE`, no `PROCESS`, no DDL (the main account runs `dbDelta`), no other database. Row scopes cannot be granted, so they stay the checker's
- Its password is 32 random bytes, held in memory only and set again (`ALTER USER`) at every start and every activation; nothing of it is written to disk. Deactivation revokes its grants; `plugin delete` drops it. The host drops accounts of its name pattern that no installed extension owns at start
- It serves reads, and writes outside actions. Writes in an action stay on the action's connection, checked by the checker only, so that the action's rollback still undoes them
- These accounts live in the server's account tables, not in WordPress's database, and PHP WordPress never sees them; a switch back leaves them unused until `plugin delete` or the next start of HyScribe removes them

### The parser: `sqlparser`, with HyScribe's own checker and printer

- `sqlparser` (Apache-2.0), the newest release when round 1 starts, pinned exactly, `default-features = false` with `std` only: no `serde`, no `visitor`, and no `recursive-protection`, which brings `stacker` and `psm` (assembly and a C build); the parser's own recursion counter, capped at 50, and the 256 KiB input cap bound its stack, checked on the smallest thread stack it runs on. cargo vet: an imported audit if one covers that version, else HyScribe audits it `safe-to-deploy` (its tokenizer, parser and the MySQL dialect read in full; the rest of the dialects for `unsafe` and panics), and deltas at each update; `cargo deny` needs no change
- Why not a narrow parser of HyScribe's own: plugins' SQL is broad (multi table updates, `ON DUPLICATE KEY UPDATE` with `VALUES()`, `INSERT ... SELECT`, `IN` subqueries, `EXISTS`, `GROUP BY ... HAVING`, `ORDER BY FIELD()`, `LIMIT x, y`, `CAST(meta_value AS UNSIGNED)`, `MATCH ... AGAINST`, date arithmetic with `INTERVAL`), and every construct a port meets would be a parser change in HyScribe. `sqlparser` covers that today and is maintained. A narrow parser would be smaller to audit and exact on its subset; it stays the fallback if the audit cannot complete or the crate's churn costs more than it saves
- **Why the choice is safe either way:** security rests on the checker and the printer, not on the parser being right. The checker allows a fixed set of node types and refuses the rest; the printer writes only those, in the closed alphabet above, and the round trip proves the text is the tree. A misparse can then only refuse a valid statement or run a statement other than the plugin meant, inside the plugin's grants; it cannot run text the checker did not see
- **Where `sqlparser` and MariaDB are known to disagree,** and how each is closed: executable comments `/*! */` and `/*M! */` (comments refused), `--` without a following space, which MariaDB reads as two minus signs (refused as a comment), backslash escapes and quote characters under `sql_mode` (no literal reaches the printed text), `||`, `&&` and `!` precedence (refused or printed as keywords with parentheses), charset introducers and hexadecimal literals (refused), identifiers beginning with digits and number forms (`1e3`, `.5`, `1.`; numbers canonicalized, identifiers backticked), keywords reserved in one and not the other (backticked identifiers), and MariaDB syntax `sqlparser` does not know (refused, which a port works around)
- **Differential tests close the rest:** every statement of the corpus (the reference plugins' queries and the attack corpus's accepted ones) runs both as the plugin wrote it, under PHP's `$wpdb` on the oracle, and as HyScribe rebuilt it, over the same fixture; the rows must be equal (golden `db-statements`)

### Switch back

- Tables stay where the PHP plugin expects them: `{prefix}{name}`, the schema PHP's `dbDelta()` makes from the same `CREATE TABLE` (ports carry the PHP plugin's statement as it is), and rows the port writes with the plugin's own statements, which a port's golden checks against PHP
- Activation over tables the PHP plugin already made is a `dbDelta()` that changes nothing, as in PHP; deactivation keeps them; nothing of the grant, the account or `upgraded.txt` is in WordPress's tables
- The switch-back suite gains the test extension's own table: HyScribe creates it, writes rows through `query` and the helpers, and PHP's plugin of the same name (`reference/plugins/hyscribe-test`) reads them back and runs its own `dbDelta()` without change

## Threat model

The attacker is a malicious extension (a hostile port that passed review, or a compromised registry key) or a buggy one (an injection in its own queries reached by a visitor's input). The checker runs on the host and trusts nothing the guest sends.

Assets: the user secrets (password hashes, reset keys, session tokens, application passwords), the keys and salts, who may do what (roles and capabilities), other plugins' data, personal data (emails, IP addresses), the database server (its files, other databases, other installations sharing the database), availability (database time, locks, connections), and switch-back fidelity.

| Attack | Stopped by |
| --- | --- |
| Stacked statements (`; DROP TABLE`) | One statement per parse; prepared statements over the binary protocol take one; multiple statements never enabled |
| Injection through a value | Every literal bound, the plugin's own or `prepare`'s; a plugin's own injection stays inside its grants |
| Comments, executable comments | Any comment refuses the statement; the printed text has none |
| Escapes, quotes, `sql_mode` tricks, multibyte charsets (`0xbf27`) | No value is ever SQL text; the printed text has no quote, backslash or byte above 127; `utf8mb4` fixed; full parentheses |
| Unicode and case tricks in names | ASCII identifiers only, byte equal comparison with the grant |
| Other tables at any depth | Every table reference in the tree checked; `WITH` names and aliases cannot shadow tables; per extension account where available |
| Secret columns, also through `*`, `WHERE`, joins, timing or boolean oracles | Derived tables without the secret columns and rows; secret names refused in manifests; column grants on the extension account |
| Undoing other grants (options, meta, the visitor rule) | Row scopes from the same grants, and the visitor rule, on reads and writes |
| Privilege escalation through data (roles, capabilities meta, `active_plugins`) | `users` and `usermeta` never written by SQL; capabilities keys and `user_roles` secret; options only as granted |
| Other databases, system schemas | Qualified names refused; the account has no other database |
| Server files (`LOAD_FILE`, `INTO OUTFILE`, `LOAD DATA`) | Not on the function list, `INTO` refused, `LOAD` not a kind; the extension account has no `FILE` |
| Session state (`SET`, variables, transactions, temporary tables) | Only five statement kinds; variables refused |
| Time (`SLEEP`, `BENCHMARK`, huge joins, `REGEXP`, lock waits, `GET_LOCK`, `FOR UPDATE`) | Function list; locking clauses refused; server statement limit and watchdog; database time counts in the budget; faults disable |
| Size (huge answers, huge inputs) | Row and byte caps; input and argument caps; instance memory limit |
| DDL abuse (foreign keys onto core, triggers, `DATA DIRECTORY`, MyISAM, others' tables) | `dbDelta` port with its own reader and type list, `own` tables only |
| Parser crashes or blowups | Input cap, recursion limit, fuzz targets |
| Parse differential between checker and server | Printer over allowed nodes only, closed alphabet, round trip, differential goldens |
| Leaks through errors | Errors name only the printed statement and the extension's own values; the secrets are not in scope to appear |

Residual: an extension granted a table can do anything to its rows that its grant allows, as a PHP plugin can; it can grow its own tables without bound; a checker bug on a site where per extension accounts are not available is caught by nothing else.

## Alternatives considered

- **No database access.** Safest, but it leaves out most plugins worth porting, and the owner's decision rules it out
- **A key and value store.** Easy to bound, but the data would live where no PHP plugin finds it, breaking switch-back (ADR 0003), and plugins' reporting queries (joins, grouping) have no equivalent
- **Declared tables with typed queries only** (EXTENSIONS.md's earlier sketch). No SQL text at all, but every one of a plugin's statements has to be translated into a builder by hand, each translation a place for a behaviour difference, and the builder would grow into a second SQL. The typed helpers (`insert`, `update`, `delete`, `replace`) keep the idea where WordPress itself has it
- **Raw SQL with only a database account to bound it.** Simple and exact, but most hosts do not let the site's account create users, row scopes and the secret rows cannot be expressed as grants, and nothing would bound time and files on a server where the site's account has `FILE`. Kept as the optional second layer
- **Raw SQL without checks.** Every secret on the site in reach of any extension, against ADR 0006

## Consequences

- Ports keep their SQL nearly as written; `prepare`, `get_results` and the helpers keep their shape, and the compatibility report lists the constructs a port had to change (`SHOW TABLES`, `TRUNCATE`, comments, `||`, user variables)
- A new crate, `hyscribe-sqlcheck`, and a new dependency, `sqlparser`, with its audit and a delta at every update; its AST changes between releases, so each update touches the checker and printer
- The printer is a second place besides `hyscribe-db`'s dialect where SQL text is assembled; review treats it as such, and the "no string built SQL" lint lists it as the one exception
- Extension SQL is MySQL by nature and outside ADR 0014's portability guard; a later engine would need a translation of the printed tree
- `hyscribe plugin delete` writes to the database when the extension exports `uninstall`
- Database time now counts in an extension's budget, so a port with heavy queries asks for more under `[limits]`
- New fuzz targets, goldens and an attack suite (below), and a new SDK minor version, 0.7

## Proof

- Fuzz targets: `ext_sql_check` (hostile text and arguments through parse, check, scope rewrite, print and round trip; any accepted statement must print in the closed alphabet and round trip), `ext_sql_prepare` (placeholders and arguments) and `ext_sql_delta` (the `CREATE TABLE` reader)
- The attack suite, each case refused or held to its scope and run against the fixture to show it: stacked statements in every position, comments of every kind, quotes and backslashes in every literal form, `0xbf27` and other multibyte sequences in arguments, Unicode and case variants of table and column names, every way to name an ungranted table (subquery in select list, `WHERE`, `HAVING`, `ORDER BY`, derived table, `WITH`, `INSERT ... SELECT`, multi table `UPDATE` and `DELETE`), secret columns through `*`, expressions, `WHERE`, joins, `GROUP_CONCAT` and `ORDER BY` timing, scoped rows through `OR` and `UNION`, qualified names and system schemas, every refused function and clause, and time and size abuse (cartesian joins, `REGEXP`, lock waits, million row answers) cut at their limits and counted
- PHP goldens: `prepare` (`reference/db/prepare-golden.php`: PHP's output for each case, and the host's tree with its bound values substituted equal to the tree of PHP's string), `dbDelta` (`reference/db/delta-golden.sh`), the helpers (`insert`, `update`, `delete`, `replace` with formats, rows as PHP leaves them), value text forms (`db-values`) and the statements corpus (`db-statements`)
- 100% line and region coverage and no surviving mutants in the new code (ADR 0007), the switch-back suite with the test extension's table, and a measured cost per statement (parse, check, print) beside ADR 0022's per call costs

## Plan

**Round 1: own tables, reads, and the checker.** SDK 0.7's `db` interface; `[database]` with `own`, `read` and `write`, the Plugins screen and approval; the checker, printer and round trip over `sqlparser` with its audit; `prepare`; the five statement kinds on own tables and reads of the whole core tables (`posts`, `terms`, `term_taxonomy`, `term_relationships`, `comments`, `links`); the helpers; `dbDelta` with `activate`, `upgrade` and `uninstall`; time and size limits with database time in the budget. It proves: every attack class above that does not need scopes is refused (attack suite), `prepare` and `dbDelta` and the value forms are PHP's (goldens), the test extension's table survives a switch back and PHP's plugin reads its rows (switch-back suite), and the fuzz targets run clean.

**Round 2: scoped core tables, writes to core tables, the account, and a real plugin.** The row scoped tables and the secrets; writes to `posts`, `comments` and the term tables; per extension accounts with detection, creation, rotation and removal, and the fallback; the statements corpus from a reference plugin's tables (Yoast SEO's indexables). It proves: a scoped read answers exactly what `options.get` and `meta.get` answer under the same grants and the visitor rule, for each role; no secret is reachable by any form of the attack suite; with accounts on, a statement the checker is made to pass in a test build still fails on the server for an ungranted table; and the reference plugin's statements give PHP's rows (`db-statements`).

## Open questions

1. `TRUNCATE` on own tables: PHP plugins use it to clear caches, and it resets `AUTO_INCREMENT`, which `DELETE` does not. Offer `db::truncate(own)` (DDL, so outside the action's transaction like `dbDelta`), or leave the difference
2. Per extension accounts in actions: writes there stay on the action's connection for its rollback. Accept that, or run an action's extension writes on the extension's account in a transaction of their own, giving up the joint rollback
3. Whole table reads of `posts` and `comments` show drafts, private posts and commenters' emails and addresses to an extension granted them, as PHP does. Keep that behind the screen's wording, or scope them like the users
4. The row and byte caps' defaults (10,000 rows, 8 MiB) and ceilings (100,000 rows, 32 MiB) await measurement on the reference plugins

## Amendment: own tables as built (round 1, 2026-12-01)

- Owner decisions after acceptance: `[database] personal = true` grants commenters' email and IP addresses in the tables read (and, by the amendment below, their browsers and posts' passwords) (the checker enforces it); `db::truncate(name)` empties an own table, run on its own connection as DDL is (open question 1)
- `db.delta` serves the forms listed above, one definition a line as `dbDelta()` reads them, with `IF NOT EXISTS`, column `CHARACTER SET` and `COLLATE`, and the table options `CHARACTER SET` and `COLLATE`; a literal holds printable ASCII without a quote or backslash. PHP's quirks are kept: a type compared as written, text and blob types never made smaller, display widths ignored on MySQL 8.0.17 or later, a quoted `DEFAULT` alone compared, an empty line taken for an index it cannot add, and the answer kept by key as PHP's array is
- Accepted differences (lead, 2026-12-02): the `dbdelta_queries`, `dbdelta_create_queries` and `dbdelta_insert_queries` filters do not fire yet; a table without `ENGINE` is made InnoDB even where the server's default engine is another (ADR 0012); a DDL statement that fails is logged and the rest run, as PHP's `dbDelta()` lets them
- `activate` writes `plugins/<id>/upgraded.txt`, so `upgrade` runs only for a version installed over an active one; one extension upgrades at a time, before the request, and nothing upgrades in shadow mode. `db.delta` is not yet refused after an extension's first statement on its own tables in an action, as no statement is served yet
- Round 1 lets `read` name only the six tables read whole and refuses WordPress's tables under `write`

## Amendment: round 1's checker, personal columns and `TRUNCATE` (2026-12-01)

The checker, the printer and `prepare` are built as the crate `hyscribe-sqlcheck` over `sqlparser` 0.64.0, with no database connection; the `db` interface, connections and limits wire them in.

### Owner decisions

- **Personal columns.** `comment_author_email`, `comment_author_IP` and `comment_agent` (the commenter's browser, which WordPress's personal data export lists and the site never shows) of `comments`, and `post_password` of `posts` (owner, 2026-12-02), need `[database] personal = true`. Without it they are treated as secret columns: a statement that reads the table and names one anywhere (select list, expression, `WHERE`, join condition, `USING`, `GROUP BY`, `ORDER BY`, `MATCH`) is refused, and `*` or `t.*` over the table lists its other columns, a `*` over several tables each table's in turn; a `*` over a join with `USING`, which moves columns, is refused. This answers open question 3 for personal data only: drafts, private posts and unapproved comments still read whole, as in PHP
- **`TRUNCATE`** is allowed on `own` tables (open question 1): one table, `TRUNCATE [TABLE] name`, reported as its own kind so the host runs it as the DDL it is, outside the action's transaction as `db::delta` runs

### Decided while building it

- **Comments** are refused by a scan of the text before tokenizing, outside quotes: the tokenizer drops MariaDB's `/*! */` markers and reads what is inside as SQL, so no token shows the comment
- **Tokens** are held to a list (names, numbers, single and double quoted strings, the allowed operators, parentheses, commas, dots, a final `;`), which refuses `||`, `&&`, `!`, `:=`, `?`, hexadecimal, bit and national literals before parsing
- **Depth.** The parser's own reading in full (the audit in `supply-chain/audits.toml`) found depth its recursion counter does not bound: binary operators, set operations and `PIVOT`s chained in a loop, joins without parentheses parsed by recursion under MySQL's dialect, and key and value options and `JSON_TABLE`'s nested columns recursing through parentheses. Every walk and drop of the tree recurses through each level; the printed text, with a parenthesis for each operator, is parsed back with a recursion limit to match. A statement of more than 1,000 chained operators, set operations, joins and pivots together, or with parentheses nested more than 50 deep, is refused before parsing, and the checker runs on a thread of its own with a 64 MiB stack (address space, used only as deep as the tree), so the caller's stack never decides; the deepest trees the caps allow are tested from a 128 KiB caller, unoptimized. A thread start costs some microseconds a statement, small beside the statement's round trip to the server; the wiring round moves the checker to a long-lived worker with the same stack (decided 2026-12-02). The host must not enable debug logging for the `sqlparser` target, which formats every operand
- **`%d` and `%F`** become numbers in the statement, printed from the cast's result in canonical form, not bound values: no byte of the argument reaches the text, and as numbers they keep the type PHP's string gives the server (`1.500000` a decimal, where a bound double compares differently with a `DECIMAL` column)
- **`%s` in the plugin's own literal** (`LIKE '%%%s%%'`, which PHP leaves unquoted inside the quotes the plugin wrote) puts the value inside that literal, which is bound whole. Outside any quotes an unquoted value is refused, as is a value right after a backslash, or a quoted one inside a literal, where PHP's quotes would end it
- **`GROUP_CONCAT(... SEPARATOR '...')` is refused**: MySQL takes only a literal there, and the closed alphabet has no quote. Ports write `REPLACE(GROUP_CONCAT(x), ',', %s)` or join in Rust
- **Writes.** Round 1 writes only `own` and `write` tables; the whole core tables are read only whatever the grant, and the row scoped and multisite network tables (`options`, the meta tables, `users`, `blogs`, `site`, `sitemeta` and the rest) are refused for any use until round 2. In a multiple-table `UPDATE` every assigned column is qualified, and the table it names must be granted for writing; a `DELETE` writes the tables it names, the others are read
- **Names.** A `WITH` name or alias that begins with the table prefix, in any case, is refused, which covers every name a granted table can have. A `WITH` name is visible only inside its own query and after its definition, so the same name outside it is a table, checked as one
- **Collations** pass the name rule and are printed backticked; an unknown one is the server's error
- One definition of the core table lists and the personal columns: the crate's `WHOLE_CORE` (with the Plugins screen's words for each), `SCOPED_CORE` and `PERSONAL`, which the `[database]` grant's checks (`hyscribe_ext::Tables`) use; `Policy` borrows that grant's `own`, `read`, `write` and `personal` rather than copying them

## Amendment: the `db` queries wired (round 1, 2026-12-02)

The rest of round 1: the SDK's statements reach the database through the checker.

### As served

- **WIT.** One function closes the `db` interface: `query(list<piece>) -> result<answer, sdk-error>`. A piece is a query with `prepare()`'s arguments, or text given as it is, so the host runs `prepare` itself; the answer carries the rebuilt statement (`last_query`), the column names, each row's values as text or `none`, `rows_affected`, `insert_id`, and the server's error when the statement failed. A refusal is `invalid` (shape, clause, function, placeholder) or `denied` (a table or a personal column the grant does not give)
- **SDK.** `db::Db` holds `insert_id`, `rows_affected`, `num_rows`, `last_error` and `last_query` and runs `query`, `get_results(query, Output)`, `get_row(query, y)`, `get_var(query, x, y)`, `get_col(query, x)`, `insert`, `replace`, `update` and `delete`; `db::prepare` answers a `Prepared` that joins with `+` and `Prepared::join`; `db::esc_like` is PHP's. Values are `Field = Option<Vec<u8>>`; a `Row` keeps its fields under their column names, a name given twice holding the later value in the first one's place, as PHP's object does; `get_results` answers `Rows` (`OBJECT`, `ARRAY_A`), `Keyed` (`OBJECT_K`, the first row of each key, `NULL` as `''`) or `Numbered` (`ARRAY_N`); `get_var` and `get_col` answer none for `NULL` and for `''`, as PHP answers `null`. `get_row` takes no `$output`: `Row::values()` is `ARRAY_N`. A refusal or a server error answers `false` (none) with `last_error` set and counts nothing
- **Helpers built as PHP builds them** (decided while building it, a change from "these never go through the parser"): `insert`, `replace`, `update` and `delete` write the text `_insert_replace_helper()`, `update()` and `delete()` write, with PHP's formats (those given in turn, the first once they run out, else `%d` for `$wpdb->field_types`' columns, else `%s`; `NULL` for a null value, `IS NULL` in a condition), and send it through `prepare()` and the checker like any statement (accepted by the lead, 2026-12-02). Why: one path runs every extension statement, so the helpers get every check a statement gets and no second SQL builder needs review, and the text is PHP's own, so the server sees what it sees from PHP
- **`process_fields()` ported** (lead, 2026-12-02: ADR 0003 forbids writing a value PHP would refuse): before a helper writes, each text value not written as `%d` or `%f` is checked against its column as `process_field_charsets()`, `process_field_lengths()` and `strip_invalid_text()` check it, from `db.columns` (the table's columns, types and collations as `SHOW FULL COLUMNS` lists them, for a table the grant names): a value longer than its `CHAR` or `VARCHAR` in characters or its text, blob and binary type in bytes, a non-ASCII value over a `latin1` column's length in bytes, or a four-byte character in a `utf8`/`utf8mb3` column answers `false` with PHP's `last_error`, naming the field or fields. Values the SDK holds are always valid UTF-8, so PHP's invalid byte case does not arise. Where PHP asks the server to convert a non-ASCII value to another character set (`ascii`, `utf16` and the rest), the helper refuses the write with a reason of its own rather than let the server convert it. Both answer `false` and write nothing, but `last_error` differs: PHP names the field in its processing message, HyScribe gives its own reason (the golden's `ascii-other`, accepted by the lead, 2026-12-02). Golden: `reference/db/fields-golden.sh`, 29 cases over a table of `utf8mb4`, `utf8mb3`, `latin1` and `ascii` columns, `CHAR`, `TINYTEXT`, `VARBINARY` and `INT`, matched for the answer, `last_error` and the rows written
- **Connections.** In an action, every statement runs on the action's connection, its rollback covering them; the server's errors are the extension's, but a deadlock, which rolled the transaction back, fails the action as a core statement's does. In a page view or REST request a `SELECT` runs on the read session, a write in a transaction of its own committed at once, and in shadow mode a write answers `failed`. A `TRUNCATE` runs on a connection of its own as DDL does (in an action after a write to the same table it waits on the action's lock and fails after 5 seconds). `db.delta` answers `invalid` after any statement of the extension in the same call, a stricter form of "before its first statement on its own tables"
- **Read committed** (found by the switch-back suite): an action's transaction read the database as of its first statement, so a table an extension's `dbDelta()` made on its own connection during the activation could not be read in it ("Table definition has changed"), and a plugin's usual activation, its tables then its first rows, failed. The writer's sessions now run at `READ COMMITTED` (accepted by the lead, 2026-12-02), each statement reading what is committed when it runs. Why it is PHP's behaviour: PHP runs in autocommit without transactions, so each of its statements already sees what other clients committed before it. What changes for core actions: a read later in an action sees another client's commit made since the action's first read, where it saw the action's first snapshot before; the action's own writes, its rollback and the last save winning (ADR 0012 amendment) are as they were, and fewer gap locks are taken. It is safe because no core action relied on a repeated read answering the same, PHP gives no such guarantee, and the writes still commit or roll back together. Not on a server that logs statements as written (`binlog_format = STATEMENT` with the binary log on), where InnoDB refuses writes below repeatable read: there the sessions stay at repeatable read, and an activation that reads a table its `dbDelta()` made fails as before
- **Sessions** (accepted by the lead, 2026-12-02). Read sessions now take `wpdb::set_sql_mode()`'s modes too: PHP reads and writes on one connection in those modes, so a plugin's `SELECT` that relies on `ONLY_FULL_GROUP_BY` being off works as it does in PHP. Every session drops `NO_BACKSLASH_ESCAPES`, so `\` stays `LIKE`'s escape character, which `esc_like()` writes; core binds every value, so the mode only ever changed what its `LIKE` patterns meant. The driver adds `PIPES_AS_CONCAT`, which the printer's text never depends on
- **Values.** Rows come over the binary protocol and are written as the text protocol writes them: integers by their signedness, `YEAR` in four digits, `DOUBLE` in its shortest digits in `my_gcvt()`'s form (an exponent when the point falls more than 15 places after the first digit and short of the last, or after 15 or more zeros), `FLOAT` to six significant digits, dates and times with zero dates kept, `TIME`'s days in its hours, everything else as its bytes. Checked against the text protocol over a table of every column type and computed values. Known differences, for want of the column's metadata the driver does not expose: fractional seconds are printed with six digits whatever the column's precision, `FLOAT(M,D)` and `DOUBLE(M,D)` lose their fixed decimals, `ZEROFILL` its padding, and a `TINYINT(1) UNSIGNED` above 127 reads negative
- **The printer keeps a number's type** (found by the differential golden): `1e0` was printed as `1`, an integer, where the plugin's text is a `DOUBLE`, and `ID * 1e0 / 7` answered `DECIMAL`'s four places instead of the double's seventeen. A number written with an exponent now keeps it (`1E+03` as `1e3`)

### Limits

- **Time.** A statement may run what is left of the call's own time, at least 1 ms and at most 500 ms. On MariaDB the session's `max_statement_time` is set to it (a bound value) before the statement and lifted after; a watchdog sends `KILL QUERY` 50 ms past the limit from another connection, the only bound on MySQL, which limits `SELECT`s only. A statement cut either way ends the call as a timeout fault (ADR 0022). The statement's wall time is charged to the call's meter, so a slow one that finishes still takes the call past its budget
- **Rows and bytes.** Past `[limits] db_rows` (default 10,000, up to 100,000) or `db_mib` (default 8, up to 32) the host stops keeping rows, kills the statement and drains what is left, so the connection serves the next; the call answers `false` with `last_error` "the result was too large", and nothing counts as a fault
- **The checker** runs on one long-lived worker thread with its 64 MiB stack, fed by a queue of 64 checks; past them a caller waits its turn, so nothing grows without bound. A panic in the checker refuses the statement and the worker lives on

### Measured (release build, the fixture's MariaDB 11.8 over its socket)

- The checker: 41 µs for a two placeholder `SELECT`, on the worker
- A statement with its limit: 222 µs, against 82 µs for the same prepared statement alone; the session's id, setting the limit and lifting it are three round trips, about 140 µs, which a later round can save by keeping the limit set on a connection of the extensions' own
- An answer at the default caps, 10,000 rows of 7.9 MB: 5 to 10 ms to read and turn into text, a tenth to a fifth of the default 50 ms call; one cut at 1,000 rows: 1.1 ms. The defaults stand: a full answer fits a call with time to use it, and 8 MiB is half the default instance memory, which the answer is copied into

### Proof

- `db-statements`: 21 statements as plugins write them (`reference/db/statements.list`: whole core tables, `prepare` with `%s`, `%d`, `%f` and `LIKE`, joins, subqueries, `EXISTS`, `UNION`, `WITH`, aggregates, `FIELD()`, intervals, casts, quoting), run under PHP's `$wpdb` (`reference/db/statements-golden.sh`) and as HyScribe rebuilt them, give the same rows and the same text for every value
- The test extension's `ext_sql` filter runs any statement through `$wpdb` and its `helpers` round each call: the host tests (refusals as `last_error`, the server's error, the caps, a cut statement and a slow one as timeouts, the `[limits]` caps, `dbDelta` after a statement) over the test site, and over the fixture through the Plugins screen and a page view: activation in the `rows` state writes the rows the plugin it stands in for writes, the whole core tables read on the read session, the personal columns refused and then served once `personal = true` is approved, a stacked statement refused
- The switch-back suite: HyScribe's extension writes its rows on activation, and PHP's plugin reads them back as its own

### Left for round 2

- The row scoped tables and the secrets, writes to core tables, per extension accounts, a real plugin's corpus
- The server's conversion of a non-ASCII value to a character set other than `utf8`, `utf8mb4` and `latin1` in the helpers, refused for now; `db::table_exists`; logging a cut answer

## Amendment: a database account per extension, as built (round 2, 2026-12-02)

The defence in depth of "Defence in depth: a database account per extension", in `hyscribe_db::Accounts`.

### As served

- **Detection.** At start in primary mode, the main account's host part (`CURRENT_USER()`) and its privileges, global and on the site's database (`information_schema.USER_PRIVILEGES` and `SCHEMA_PRIVILEGES`, a database grant's pattern matched with `LIKE`): `CREATE USER`, and `SELECT`, `INSERT`, `UPDATE` and `DELETE` with `IS_GRANTABLE`. Privileges that come only through a role are not seen. Privileges that cannot be read count as missing
- **A login probe.** Holding the privileges is not enough: MySQL 8's default `caching_sha2_password` refuses a new account's first login without TLS from a client without RSA support, as `sqlx` is built here, over TCP and over its socket alike (found on MySQL 8.4.13; MariaDB is not affected). So at start the host also makes a probe account (the empty id's name, granted `posts`), logs in as it and drops it; accounts are on only if it logged in. Since 0.2.1 HyScribe uses TLS when the server offers it (`DB_SSL_MODE`), and over TLS they work on MySQL's default authentication
- **`DB_EXTENSION_USERS`.** `auto` (default) makes accounts where the main account may, else logs once at start that the checker alone guards; `on` stops the start where it may not (the lead's brief, stricter than "refuses to run extensions with a `[database]` grant"), and in shadow mode, which makes none: shadow mode writes nothing, accounts included; `off` makes none
- **Names.** `hsx_` and the first 20 hex digits of SHA-256 of the database name, the table prefix and the extension id, at the main account's host part: 24 characters, within MySQL's 32. One hash for site and extension, so two installations on one server, or two extensions of one site, share a name with odds of one in 2^80; a name with a site part of its own would only have mattered for sweeping another installation's accounts, which the host does not do (below)
- **Grants.** `SELECT` on each `read` table, `SELECT`, `INSERT`, `UPDATE` and `DELETE` on each `write` table, and those with `CREATE` on each `own` table: the server stores a grant on a table that is not there yet only with `CREATE` (MariaDB and MySQL alike), and an own table is often made after its grant (an update's new table, made by `upgrade` once the grant is approved). `CREATE` on a table name lets the account make that table alone, never alter or drop it; the main account still runs `dbDelta`. Column grants keep the secrets and personal data out at the server too: `users` is read by `ID`, `user_login`, `user_nicename`, `user_url`, `user_registered` and `display_name` only, never `user_pass`, `user_activation_key`, `user_email` or `user_status`; without `[database] personal`, `comments` and `posts` (read or written) are read by every column but the personal ones (`comment_author_email`, `comment_author_IP`, `comment_agent`, `post_password`), listed by the server from `information_schema.COLUMNS` (accepted by the lead after the security review, 2026-12-03). A `read` or `write` table that is not there is left out and granted at the next activation or start. The row scoped tables get `SELECT` on the whole table, their rows held by the checker alone, as the ADR says
- **Statements.** Account names cannot be bound, so `DROP USER` and the grants are written by the server: `SET @hs_account = CONCAT('GRANT ...', QUOTE(?), ...)` with every name and table bound, then `PREPARE`, `EXECUTE` and `DEALLOCATE` of it, on a connection of the main account's own that is closed after; a table name is put in backticks with `REPLACE(?, '`', '``')`. `CREATE USER` alone is written by HyScribe, from the account name (hex), the main account's host part and the password, each refused unless it is letters, digits and `._%:/*-`, so the password reaches the server only inside `CREATE USER` and never sits in a variable (`performance_schema.user_variables_by_thread`)
- **Passwords.** 64 random letters and digits (`wp_generate_password( 64, false )`, about 380 bits) and `-aA1` for each making, so the password has the classes MySQL's `validate_password` (MEDIUM) and MariaDB's `simple_password_check` ask for; held in the account's pools only, never written to disk by HyScribe, never in `Accounts`' debug form, and no logger takes `sqlx`'s statement log. What the server logs: MySQL hides the password of `CREATE USER ... IDENTIFIED BY` in its general and slow logs (`log_raw` off, the default); MariaDB writes the statement as it was sent, so on MariaDB HyScribe sends only the `mysql_native_password` hash (`IDENTIFIED BY PASSWORD '*...'`, SHA-1 of SHA-1), which logs in no one, and the plaintext reaches no MariaDB log. MariaDB with a password validation plugin and `strict_password_validation` (its default) refuses a hash it cannot check: there `auto` falls back to the checker alone and `on` refuses to start. An audit plugin on either server sees what its log sees. An account is made again (dropped, created, granted) at activation, after the activation's own export and before the approval is written, so a changed grant approved at the next activation gets its new grants and password; and for every active extension at start, so every start sets a new password and the old one no longer logs in. One that cannot be made stops the activation, rolled back (`Plugin could not be activated: its database account could not be made.`); one made by an activation that then fails (its approval not written, its commit failing) is dropped again; at start a failure is logged and its extension's statements outside actions fail closed (`the extension has no database account`)
- **Removal.** Deactivation closes the account's pool and drops it (a failure leaves it to the next start); a start drops the account of every installed extension it finds inactive or unapproved; `hyscribe plugin delete` drops it, with `--keep-data` too. The host does not list the server's accounts to find others of its pattern: that needs `SELECT` on `mysql.user`, which the main account need not have, and a hash cannot tell this installation's accounts from another's. An account left by a folder removed by hand stays, unusable, as its password died with the process that set it
- **Where statements run.** Outside actions every statement of an extension, reads and writes, runs on its account, each in a transaction of its own; a `TRUNCATE` is DDL and stays the main account's. In actions every statement, reads included, stays on the action's connection: a read there must see the action's own writes, which another connection does not at `READ COMMITTED`. So open question 2 stands as accepted, for reads in actions too. An account's pool holds at most 2 connections, each closed after 60 seconds idle, in the writer's session (WordPress's SQL modes, `READ COMMITTED`). The time limit's `KILL QUERY` comes from a watchdog connection of the account's own, a pool of one apart from those two, which a user may send to its own sessions: two slow statements that fill the pool are still killed at their time, which on MySQL, where no server limit ends a statement, is the only bound (found by the security review). A kill that fails is logged
- **Shadow mode** makes no accounts: its reads stay on the read session

### Proof

- `the_server_refuses_what_the_account_was_not_granted` (`hyscribe-db`): text the checker would refuse, run as an account granted `posts` and `users` through the same runner as a checked statement, fails on the server for `user_pass`, `SELECT *` and `user_email` of `users`, `options`, a join to `usermeta`, an `UPDATE` of a table only read, `mysql.user`, `CREATE TABLE`, and `LOAD_FILE` answers `NULL`; the grants listed from `information_schema` are exactly those above
- `accounts_follow_activation_approval_deactivation_and_restarts`, `a_grant_that_fails_leaves_no_account`, `names_are_the_site_s_and_the_extension_s` and `the_main_account_must_create_users_and_grant_on_the_database` (users made with `CREATE USER` alone, grantable privileges alone, and both on the database only)
- `the_extension_s_account_holds_its_grants` (`hyscribe-http`), through the Plugins screen and the test extension: activation makes the account with its grants, a page view's statements run as it (a grant revoked by hand comes back as the server's refusal naming the account), a restart makes it again, a narrowed grant approved narrows it, deactivation and a start that finds it inactive drop it, and an account that cannot log in stops the activation and fails the statements
- `db_extension_users_decides_the_accounts` and `plugin_delete_drops_the_account` (`hyscribe`)
- The tests make their accounts as the fixture server's root and drop them; the fixture's `wordpress` user may not make them, so every other test runs the fallback
- MySQL 8.4.13 (`mysql:8.4` pinned by digest, in memory, `HYSCRIBE_DB_ENGINE=mysql`): the tests pass over TLS with the default `caching_sha2_password`; before TLS, a new account could not log in, which the probe turned into the fallback

### Left

- Site Health's Info tab does not say yet whether the accounts are on; the start log does
- `CREATE` on an own table's name would let the account make that table with any engine, `ENGINE=FEDERATED` among them (a table that reads another server), if the checker ever let a `CREATE TABLE` through; the checker refuses every DDL kind, and `dbDelta` runs as the main account
- On MySQL 8 with its default authentication and a server that offers no TLS, the probe fails and the checker alone guards
- Two extensions of one site whose names collide (one in 2^80) would share an account; not checked
