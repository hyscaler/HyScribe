# Testing strategy

Compatibility and security claims are only as good as the tests behind them. PHP WordPress is the oracle, and the whole application is held to full test coverage ([ADR 0007](adr/0007-full-test-coverage.md)).

## Coverage policy

Full coverage applies to everything that ships: every crate in the workspace, the binary, the wizard, the admin UI, the SDK, every first-party plugin and theme port, and the porting tools.

| Measure | Requirement | Tool |
| --- | --- | --- |
| Line coverage | 100% | `cargo-llvm-cov` |
| Region coverage | 100% | `cargo-llvm-cov` |
| Branch coverage | Tracked and reported; 100% target, enforced as soon as the stable toolchain supports it | `cargo-llvm-cov` (nightly job until then) |
| Mutation score | No surviving mutants in changed code; 100% target on security-critical crates | `cargo-mutants` |
| Admin UI (TypeScript) | 100% lines, branches, functions, statements | Vitest coverage, Playwright for flows |
| Every public HTTP route | At least one test per route, method and auth state | Integration suite |
| Every core hook HyScribe fires | At least one test asserting it fires with the WordPress arguments | Hook catalogue tests |
| Every parser | Unit, golden and fuzz tests | `cargo-fuzz` |

Coverage is a floor, not the goal. Mutation testing is what proves the tests would catch a real bug.

### Rules

- **CI gate.** A pull request that lowers any coverage figure, or leaves a surviving mutant in the code it changes, fails
- **Tests with the change.** Every change, including bug fixes, comes with tests in the same pull request; a bug fix starts with a failing test that reproduces it
- **Exclusions are rare and reviewed.** Code can be excluded from coverage only with `#[cfg_attr(coverage_nightly, coverage(off))]` plus a one-line reason, and only for: generated bindings, code that is unreachable by construction, and process-level glue covered by end-to-end tests instead. Every exclusion is listed in `coverage-exclusions.md` and reviewed in the pull request that adds it
- **No test-only behaviour in production code.** Testability comes from dependency injection and traits, not `cfg(test)` branches in shipped logic
- **Deterministic.** No sleeps, no network to the internet, fixed seeds and clocks; flaky tests are fixed or removed within a day, never retried into passing

### Extensions and WebAssembly

Coverage tools cannot instrument code running inside the WebAssembly sandbox well. Ports are therefore built twice in CI:

- **Natively**, against a test host provided by `hyscribe-sdk`, where coverage is measured and must be 100%
- **As components**, loaded by the real runtime in the differential and integration suites, to prove the shipped artifact behaves the same

### How coverage is measured

- Command: `cargo llvm-cov --workspace --ignore-filename-regex '/tests/' --fail-under-lines 100 --fail-under-regions 100` (CI runs the same tests in six shards and applies the gate to their merged profiles, which gives the same figure)
- Measured: everything under `crates/*/src/`, including the binary's `main.rs` (covered by running the real binary from integration tests)
- Not measured: `crates/*/tests/` (integration tests, whose only unexecuted code is failure reporting) and `fuzz/`
- Each crate's own unit tests must cover that crate fully. llvm-cov rates a function by its best compiled copy rather than merging copies, so coverage reached only through another crate's tests does not count
- Child processes started by tests keep `LLVM_PROFILE_FILE`, or their coverage is lost
- Property tests use a fixed seed (`RngSeed::Fixed`), so coverage is the same on every run

### Reporting

- Coverage and mutation reports are published as CI artifacts for every pull request
- `PROGRESS.md` shows the current coverage per crate once code exists

## First test target: default install

The first fixture, and the first thing every layer is tested against, is a plain WordPress install with nothing changed: what `wp-admin/install.php` produces for a site title, an admin user and an email, with the bundled default theme, the sample post, the sample page, the sample comment and the bundled plugins left inactive.

- Built by `reference/default-install/build.sh` for each pinned WordPress version, dumped to `fixtures/default-install/<version>/`: 7.0.0, 7.0.7, 7.1.3, 7.1.5 and 7.2. The dates a build writes are moved to a fixed install time by `reference/default-install/pin-time.php` (the 7.1.3 fixture's, 2026-10-27 08:08:15 UTC, and the 7.1.3 Theme Test Data's, 2026-11-11 05:09:42, for the Theme Test Data), so the tests' clocks and the goldens' dates hold over every fixture; rebuilding a fixture still changes its hashes, so the script is given only the versions to build
- The PHP oracle is WordPress 7.2 (`wordpress:7.2-php8.4-apache`). A new 7.2 install activates Ipsum, while a site upgraded from 7.0 or 7.1 keeps Twenty Twenty-Five, so there are two 7.2 fixtures with the same content:
  - `7.2-twentytwentyfive`, the default of `db.sh up` and the fixture of every golden that is not about a new install or Ipsum: the 7.2 dump with Twenty Twenty-Five active and its pattern cache in place of Ipsum's. `build.sh <version>-<theme>` makes such a fixture from the committed `<version>` dump, and `reference/theme-test-data/build.sh 7.2-twentytwentyfive` the Theme Test Data's from the built 7.2 one, with the same uploads
  - `7.2`, the install as PHP's installer leaves it (`db_version` 64486, Ipsum active), for the install goldens and Ipsum's: `db.sh up 7.2`
- `db.sh up <version>` loads an older install instead (7.0.0, 7.0.7, 7.1.3, 7.1.5), for the tests of sites that have not been upgraded, with that version's Theme Test Data when it has been built
- `fixtures/default-install/7.1.3-upgraded-7.2` is the committed 7.1.3 dump after WordPress 7.2's database upgrade: `wp_upgrade()` as `upgrade.php?step=1` runs it, then the `db_upgraded` step of the next admin page (`wp-admin/admin.php`: rewrite rules flushed, `db_upgraded` cleared, `after_db_upgrade`). `build.sh <old>-upgraded-<new>` builds such a fixture from the committed `<old>` dump. Every 7.0.x and 7.1.x release has `db_version` 61833, so a 7.0 site takes the same upgrade
- **Read:** HyScribe reads every row of the dump; every serialized option and meta value round trips byte for byte (M1 exit)
- **Install:** HyScribe's new-site install, given the same answers, produces the same database as WordPress's installer, ignoring only values WordPress randomizes (salts, password hashes, timestamps, the cron schedule) (M2 exit)
- **Serve:** the front page, the sample post, the sample page, archives, feeds and `wp-login.php` match PHP WordPress (M3 exit)
- **Admin:** every hs-admin screen matches `wp-admin` on this database ([ADMIN.md](ADMIN.md)) (M5 exit)

Further fixtures are added only after the default install passes at the current milestone.

## Reference environment

- Containers: PHP WordPress 7.0 and later (pinned versions), MariaDB and MySQL (both pinned by digest), WP-CLI
- One golden stays on an older oracle image: `reference/date/zones-golden.sh` records on WordPress 7.1.3's, whose PHP carries tzdata 2026e as `jiff-tzdb` does (the images of 7.1.5 and 7.2 carry 2026f); it moves when `jiff-tzdb` does
- Fixture sites built by scripts, never by hand:
  - default install
  - Theme Unit Test data imported
  - non-default table prefix, latin1 legacy charset, multisite subdomain and subdirectory
  - sites with each pilot plugin active
- Database snapshots versioned so tests are reproducible
- The `wasm32-wasip2` Rust target on every machine that runs the tests (`rustup target add wasm32-wasip2`; `scripts/ci-setup.sh` adds it in CI): `hyscribe-ext`'s tests build their test extension (`crates/hyscribe-ext/guest`, on `hyscribe-sdk`) and test theme (`guest/theme`, ADR 0023) from source with `crates/hyscribe-ext/guest/build.sh` (`build.sh theme` for the theme, `build.sh events` for the plugin of docs/extensions/rust/first-plugin.md, whose code blocks `crates/hyscribe-ext/tests/events.rs` holds to its source); a port's own code is tested natively against the SDK's test host (`hyscribe_sdk::test`, ADR 0023), at 100% coverage with no surviving mutants like the host's, in a clean environment so coverage and mutation flags stay the host's, and no compiled `.wasm` is committed (ADR 0022); `scripts/sdk-permissions.py` writes docs/extensions/permissions.md after a change to the SDK or its permission checks, and CI runs it with `--check`; a mutant of `hyscribe-sdk` is caught by `hyscribe-ext`'s tests, which build the extension from the mutated source, so mutation runs over the SDK take `--test-package hyscribe-ext`

## Test layers

| Layer | What it checks |
| --- | --- |
| Unit | Every function and module, starting with parsers and codecs: PHP serialize, block grammar, shortcodes, wpautop, `wp-config.php` |
| Property | Invariants with `proptest`: round trips, parser totality, escaping never emits raw input |
| Integration | Every HTTP route, CLI command, service verb and wizard step against a real database |
| End to end | Extract the release archive, `service start`, complete the browser wizard, serve the fixture site (Playwright) |
| Mutation | `cargo-mutants` on changed code per pull request, full run nightly |
| Security | Regression test per fixed vulnerability, attack payloads per route, capability denial tests per extension API |
| Golden | Rust implementations of WordPress functions against outputs captured from PHP for thousands of inputs (wpautop, wptexturize, sanitize_title, kses) |
| Round trip | Read every value from fixture DBs, re-serialize, assert byte equality |
| Differential HTTP | Same request to PHP WordPress and HyScribe on the same DB snapshot; compare status, key headers, and normalized HTML or JSON |
| Write compatibility | Perform an action in HyScribe, then verify with PHP WordPress (WP-CLI and HTTP) that the result is correct; and the reverse |
| Write layer | Every `hyscribe-db` write method against the fixture database inside a transaction that is rolled back, so read tests always see the fixture as built; write tests take one lock so no two wait on each other's rows; a row a method inserts is compared with the fixture row PHP wrote for the same values |
| Auth | Cross-login, cookie reuse between both systems |
| Fuzz | cargo-fuzz targets for every parser |
| Performance | Benchmarks of key pages against PHP WordPress |

### Running it on the default install

```
reference/default-install/db.sh up      # MariaDB with the fixture (HYSCRIBE_DB_ENGINE=mysql: MySQL 8.4)
reference/default-install/php.sh up     # PHP WordPress on http://127.0.0.1:8081, same database
# start HyScribe on 8080 with WP_HOME and WP_SITEURL set to http://127.0.0.1:8081, as the PHP side has them, then:
reference/diff/compare.sh http://127.0.0.1:8081 http://127.0.0.1:8080 /tmp/diff
```

`reference/diff/default-install.urls` lists the URLs; an intended difference carries the status HyScribe gives instead. The report compares status codes and titles today; body comparison follows the HTML normalizer.

## Write oracle

Every write HyScribe makes is checked against the rows PHP WordPress writes for the same action on the same fixture ([ADR 0012](adr/0012-admin-writes.md), MVP 2.3).

### Recording

- `reference/writes/actions.php` lists the actions: each has an `action` closure and an optional `setup` that makes the state it starts from and returns what the action needs (the ID of the post to publish, for example)
- `reference/writes/golden.sh [action ...]` runs each action with `reference/writes/run.php` in the PHP container, one PHP process per action, as user 1, with `DISABLE_WP_CRON` and `DISALLOW_UNFILTERED_HTML` (HyScribe's default, the safer value of the capability constants' `.env` key); an action whose name ends in `-unfiltered-html` runs without that constant, as a site whose owner allows unfiltered HTML. Admin screen goldens get the same through the `hyscribe_unfiltered_html` cookie of `reference/admin-menu/as-role.php`
- The runner calls the core functions (`wp_insert_post()`, `wp_set_comment_status()` and so on) inside a transaction it rolls back. The actions are the functions MVP 2.4 ports; an admin action (phase 3) is the screen's own `switch` case, run from WordPress's source by `reference/writes/actions-admin.php` (docs/ADMIN.md, "Actions")
- It takes every row of the twelve core tables before the setup, before the action and after it, and writes the rows the action added (`+`), changed (`~`, only the changed columns) and deleted (`-`) to `crates/hyscribe-testkit/tests/golden/writes/<action>.tsv`
- Record from a fresh `db.sh up` with `php.sh up`, and take both down after: the rollback leaves the rows as they were, but not the auto increment counters

### The golden format

- One line per column: `table<TAB>key<TAB>op<TAB>column<TAB>value`, with a second value after the first for `~` (before, after). PHP writes the lines sorted bytewise; the comparison does not depend on their order
- The key is the masked primary key (`option_name` for `wp_options`, `object_id,term_taxonomy_id` for `wp_term_relationships`)
- Values are escaped so a line stays a line: `\N` for NULL, and `\\`, `\t`, `\n`, `\r`
- Lines starting with `#` are comments: what each token stood for in the recorded run, so a golden can be read back to the real values

### What is masked and why

The masks hide what differs between two correct runs and nothing else. They are applied the same way on both sides, before rows are compared, so a column whose only change is a masked value is not listed.

- `%now%`: a whole value shaped `YYYY-MM-DD HH:MM:SS` between the clock before the setup and after the action (PHP's clock in PHP, the database server's in Rust, both the host's; UTC; the fixture's `gmt_offset` is 0, so local dates are the same). Post, comment and user dates
- `%unix%`: any run of exactly ten digits whose value is a Unix time in that span, inside any value. `_wp_trash_meta_time`, `_edit_lock`'s time, the `cron` option's event keys
- `%<table>:<n>%`: the n-th new auto increment ID of a table, in the order of the IDs, counting rows the setup added. New means absent before the setup, so the masks do not depend on the counters (which the rolled back runs advance) or on another test's rows. The ID is masked in its own column and in the columns known to hold it: `post_parent`, `post_id`, `object_id`, `comment_post_ID`, `term_id`, `term_taxonomy_id` and the other links between the core tables, as a whole term `slug` (a name of punctuation only gets its term's ID), as a digit run in `guid` (`?p=12`) and `post_name` (`12-revision-v1`), and as the parents and children of a `{$taxonomy}_children` option (`a:1:{i:12;a:1:{i:0;i:13;}}`, an `option_value` of that shape only, so its list positions are kept)

- `%password%`: a whole value shaped as WordPress 7's password hash (`$wp$2y$12$` and 53 characters of salt and hash), whose bcrypt salt is random: `user_pass` of new users and new passwords. HyScribe's tests check the stored hash against the password instead
- `%fasthash%`: `$generic$` and the 40 characters after it, `wp_fast_hash()` of a random password reset key, in `user_activation_key` after its time (`%unix%`)
- `%expiry%`: the `option_value` of a transient's timeout (`_transient_timeout_*` and `_site_transient_timeout_*` options), the time plus the transient's lifetime, which falls after the run. HyScribe's tests check it against the clock instead
- `%hash%`: a serialized 32 digit hexadecimal string in the `adminhash` option or a user's `_new_email` meta, the random key `update_option_new_admin_email()` or `send_confirmation_on_profile_email()` makes for confirming a new email
- `wp_page_for_privacy_policy` set to a new post's ID gets that post's `%wp_posts:<n>%` mask as its whole value

Values that are generated but have no mask yet (session tokens, salted hashes, GUIDs of uploads) get one, documented here, with the first action that writes them.

### Checking HyScribe

`hyscribe_testkit::writes::check_writes(&fixture_database(), "<action>", setup, action)` runs the setup and the action, as async closures over a `&mut MySqlConnection`, inside a transaction on the fixture database that is never committed, takes the same diff with the same masks, and returns the differences by table, column and key. HyScribe's write functions run on that connection and must open their transaction with sqlx's `begin()` on it, which nests as a savepoint (a raw `START TRANSACTION` or `COMMIT` would commit the test's rows). The setup must leave the same rows as PHP's setup: their IDs count towards the masks, and the action's before values are theirs.

Error paths: `Write::fail_after(n)` lets `n` more statements run and fails each one after, so a test runs an action under every budget from 0 up until it succeeds and each `?` on its way returns the database's error once (`fails_at_each_step` in hyscribe-write's tests).

### Adding an action

1. Add it to `reference/writes/actions.php`
2. Record it with `reference/writes/golden.sh <action>` over a fresh `db.sh up` and `php.sh up`, then take both down and start a fresh `db.sh up` (the masks in `reference/writes/run.php` and `crates/hyscribe-testkit/src/writes.rs` must stay alike)
3. Read the golden: every line should be a write PHP makes for that action
4. Add the test that runs HyScribe's port through `check_writes`

## Object cache

The object cache (ADR 0026) answers database reads from memory, so the whole suite runs twice: as is, with the cache off in a process that never configured it, and with it on.

```
cargo test --workspace --config 'env.OBJECT_CACHE="on"'
```

- **Both ways, both engines.** Every test and golden passes with the cache on and off, over MariaDB and over MySQL (`HYSCRIBE_DB_ENGINE=mysql`). Cargo's `[env]` reaches the compiler and the test processes alike; `the_environment_of_the_build_reaches_the_tests` fails when a test process does not see what the build saw
- **Writes without the writer.** A test that changes the database without HyScribe's writer (raw SQL, a fixture reload) empties that database's cache with `hyscribe_db::cache::flush`, as an operator runs `hyscribe cache flush`; the testkit's loaders do so
- **The cache's own checks** (`hyscribe-db`'s `cache::checks`, over `wordpress_saves`): readers racing committing writers, writers that roll back and flushes, where no read started after a commit returned sees an older value and nothing a rolled back action wrote is ever answered; a read overtaken by a commit is never kept; credentials, reset keys, session tokens and application passwords never enter the cache, checked on its contents; a private post answers its author only, and each database, prefix and server address keeps its own answers; crafted keys, long bound values and large answers keep it within its size, each entry weighed at least by its bytes; a write made by SQL shows once the time to live has passed or at once after a flush; hostile statement text is checked for secrets, the clock and other tables
- **Across processes** (`hyscribe`'s `tests::cache`): a primary service with a day's time to live, a post published by `hyscribe cron run` and a title changed by SQL; the service shows the cron's write once the other process replaced the stamp file, and the SQL change after `hyscribe cache flush`

## Switching back

The switch-back suite (MVP 8.5) checks S7: a database HyScribe has written is served by PHP WordPress with nothing lost or broken. It is slow and writes to the fixture, so it is not part of `cargo test`; the release workflow runs it, and it runs locally with Docker:

```
reference/switch-back/run.sh [log folder]      # default target/switch-back
```

- **HyScribe writes.** Over a fresh `db.sh up`, the ignored test `crates/hyscribe/tests/switch_back.rs` starts the release binary in primary mode and sends it the requests of `reference/switch-back/actions.list` over HTTP, logged in through `/hs-login` with HyScribe's sessions: the dashboard's Quick Draft and screen state, Quick Edit and Bulk Edit, trash and the emptied trash, categories and tags, comments posted from the front end and moderated, replied to and edited, users added, edited, promoted and deleted, the profile and every Settings screen with the permalinks. Each answer must have its status and no error
- **Visitors, headers and restarts.** The user `visitor:<name>` of `actions.list` keeps the cookies its answers set; each column after the status is a request header (`Cart-Token: %cart:Cart-Token%` takes the header the case `cart` was answered with), and a status may be followed by a header the answer must have (`200 X-Ext-Visit: new`). `RESTART` writes HyScribe's `.env` anew and starts it in the same folder, so installed packages and their permissions stay
- **PHP checks the data.** `php.sh up` on the same database, with WP_DEBUG and WP_DEBUG_LOG on (set in the container's `wp-config.php`, since WordPress defines WP_DEBUG before plugins load) and `reference/switch-back/plugin.php` as a must-use plugin (no cron, update checks or outbound requests). `reference/switch-back/check.php` runs in the container: every option and meta value unserializes, `wp_load_alloptions()`, `get_userdata()` and a known role for every user, `wp_count_posts()` and `wp_count_comments()`, every post's `comment_count` and every term's `count` recomputed by WordPress (in a transaction rolled back) against what is stored, what `sticky_posts`, the privacy page and `default_category` name exists, and the `rewrite_rules` HyScribe left either empty or what PHP generates
- **PHP serves the screens and pages.** It logs in through `wp-login.php` as the administrator and as the user HyScribe added (so HyScribe's password hash is checked by PHP), and asks for each screen and page of `reference/switch-back/pages.list`: each must have its status and show its text
- **Fails** on any check, any page showing a PHP error or a database error, and any line in PHP's `debug.log`. Logs, PHP's pages and a dump of the database HyScribe wrote stay in the log folder
- The database is reset with a fresh `db.sh up` after. `HYSCRIBE_ORACLE_LOCK` names a lock file the PHP part waits for (`flock`) when the oracle container is shared; the `HYSCRIBE_DB_*` variables pick the fixture as for `db.sh`
- A new write action joins the suite: its request in `actions.list`, and what it shows in PHP in `pages.list`
- **For an extension.** `HYSCRIBE_SWITCH_BACK_EXT=<folder> reference/switch-back/run.sh` runs the same proof over the default install for any extension, from a folder the caller names, so a port in another repository brings its own lists. HyScribe installs the extension, with the test extension left out, and PHP loads the plugin it stands for beside the same checks. The folder holds `actions.list` and `pages.list` (the same columns; its `INSTALL` line names the built `.hyx` as a path in the folder, which the test signs with a test key the site trusts and installs through `hyscribe plugin install`, approving every permission), `plugins/` (the original plugin's own files, as `plugins/<slug>/`, copied into the PHP container), `active.txt` (the plugin files `active_plugins` must hold after the actions, one a line) and, if wanted, `check.php` (more checks run by PHP once the core ones are done, with the plugins loaded, adding a message to `$failures` for each fault). Anything HyScribe writes that PHP cannot read fails the run, as in the core suite. Without the variable the suite is unchanged

## Screenshot comparison

GOALS S8 asks for rendered pixels as well as markup: CSS, scripts and assets matter too. `reference/screenshots/golden.sh` photographs each screen of `reference/screenshots/screens.list` (as administrator, editor, subscriber and visitor) with a headless Chromium in Docker (Playwright's image, pinned by digest in the `Dockerfile`), first from PHP WordPress and then from HyScribe's release binary, each on a fresh `db.sh up` with `seed.sql` added, both answering as `http://wp.test` on one Docker network so every URL on the page is the same and only the prefix differs (`/wp-admin/<file>.php`, `/hs-admin/<file>`).

- **Fixed conditions:** viewport 1280 pixels wide, full page, UTC, en-US, light colour scheme, animations and carets off, one Chromium and its fonts. PHP runs with HyScribe's constants (`DISALLOW_FILE_MODS`, `DISALLOW_UNFILTERED_HTML`), no cron, no outbound requests (the dashboard's Events and News answers as PHP answers with them refused, on both sides), and `mu-plugin.php` for what hs-admin shows differently on purpose (no update offers, no plugins, one theme)
- **Masks:** what legitimately differs is painted over on both sides, named per screen in `screens.list` (the maximum upload size, the generated password, the server's time)
- **Tolerance:** a pixel differs when a colour channel is more than 16 of 255 apart; a screen matches at the same size with at most 0.01 percent of its pixels different and the same requests (status, method, path and query, the prefix and nonces normalized)
- **Report:** `target/screenshots/report.tsv` and `report.html`, a `diff-<screen>.png` for each difference (red over the dimmed PHP picture). Exit 0 when every screen matches or differs as listed in `expected.list` (screen and reason); a listed screen that matches is stale and fails
- **In CI:** the self-hosted runners need Docker and the release binary (`HYSCRIBE_BIN`); one run takes about 15 minutes. It is not a workspace test: the lists are the contract

## HTML normalization

Differential tests normalize before comparing: attribute order, whitespace between tags, nonce values, timestamps, asset version query strings. The normalizer is itself tested so that it cannot hide real differences.

## CI gates

- `cargo fmt --check`, `cargo clippy -D warnings`, unit, property, golden and integration tests before every merge, and in CI for every release tag and when run by hand
- CI's Linux jobs run on the self-hosted runners, each job on its own, none waiting for another except where stated. The coverage gate is four shard jobs (each builds the whole workspace and runs a quarter of its tests, dealt out by sorted test name, keeping its profiles) and a report job that merges every shard's profiles, checks that the shares add up to every test and every workspace crate, and applies the gate over the merged figure (`scripts/ci-coverage.sh`). For a release tag the release builds (`release.yml`) start with the gates and the publication (`release-publish.yml`) is called from CI only once every gate and the builds have passed (`.github/workflows/ci.yml`, its `release-build` and `release` jobs); run by hand with `release_dry_run`, the same calls are a rehearsal that publishes nothing
- Coverage gate (100% lines and regions, no decrease anywhere) and mutation testing of changed code on every pull request
- Differential and write-compatibility suites on every pull request to `development`
- Full matrix (all WordPress versions in range, MySQL and MariaDB) nightly

### What runs on macOS

The macOS jobs run on a GitHub-hosted macOS runner, which has no Docker and so no PHP oracle and no fixture containers.

- **CI (`macos` job):** `cargo clippy --workspace --all-targets -- -D warnings` and a build of the binary for `aarch64-apple-darwin` and `x86_64-apple-darwin`, and the tests of the crates that need neither the fixture database nor the Theme Test Data: `hyscribe-assets`, `hyscribe-auth`, `hyscribe-config`, `hyscribe-ext`, `hyscribe-fetch`, `hyscribe-html`, `hyscribe-image`, `hyscribe-kses`, `hyscribe-mail`, `hyscribe-model`, `hyscribe-phpser`, `hyscribe-registry`, `hyscribe-sdk`, `hyscribe-service` and `hyscribe-theme-json`, run natively for Apple Silicon and, for the Intel build, under Rosetta
- **Release (`build-macos` job):** each archive is built twice and compared, then installed and run by `scripts/smoke-test.sh` against the default install fixture in a MariaDB installed on the runner (`reference/default-install/db-native.sh`): `service start`, `status`, a page, `stop`. The Intel archive runs under Rosetta
- **Linux only:** the tests of `hyscribe`, `hyscribe-db`, `hyscribe-http`, `hyscribe-testkit` and `hyscribe-write` (the fixture database) and of `hyscribe-admin`, `hyscribe-render` and `hyscribe-rest` (the Theme Test Data), every PHP and MariaDB oracle, the coverage gate, mutation testing, the switch-back suite, the screenshot comparison and fuzzing
- **MySQL (`mysql` jobs):** the whole suite again over MySQL 8.4 (`HYSCRIBE_DB_ENGINE=mysql`), split four ways by `scripts/ci-mysql.sh <k> <n>` as the coverage shards are, in parallel with coverage over MariaDB 11.8, but for the tests of `reference/default-install/mysql-skip.list`, whose PHP goldens were recorded over MariaDB and list rows of equal sort keys in MariaDB's order
- Code that compiles only for macOS cannot count towards the coverage gate, which runs on Linux. There is one such item, a constant ([coverage-exclusions.md](../coverage-exclusions.md)); what macOS needs otherwise goes through code that Linux runs and covers too

### What runs on Windows

The Windows jobs run on a GitHub-hosted Windows runner (`windows-2025`), which has no Docker either.

- **CI (`windows` job):** `cargo clippy --workspace --all-targets -- -D warnings` and a build of the binary for `x86_64-pc-windows-msvc`, the tests of the same fifteen crates as on macOS, and `windows_names` of `hyscribe-http` (the upload names Windows refuses). The service's tests run there too: the lifecycle with the test binary as a server, stop requests through the named pipe, a server that ignores them and is killed, and the lock beside the pid file
- **Release (`build-windows` job):** the zip is built twice and compared, checked for a C runtime it would need installed, then unzipped and run by `scripts/smoke-test.sh` in Git for Windows's bash against the default install fixture in MariaDB's own zip for Windows (`reference/default-install/db-native.sh`): `service start`, `status`, a page, `stop`, the stopped status
- **Unix only:** tests that change file modes, make symbolic links where Windows needs a privilege, use a pseudo terminal or a Unix socket, or run Unix tools are compiled for Unix only (`#[cfg(unix)]`), as are the `hyscribe` crate's own tests, which need the fixture database. Everything listed as Linux only above is Linux only for Windows too
- Code that compiles only for Windows cannot count towards the coverage gate either. Each such item is the Windows side of a Unix item the gate covers, listed in [coverage-exclusions.md](../coverage-exclusions.md) and tested on the Windows runner where a test can reach it
