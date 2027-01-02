# 0022: The extension host

- Status: Accepted (2026-11-20)
- Date: 2026-11-20 (drafted 2026-11-18)

## Context

ADR 0002 chose WebAssembly components under wasmtime for plugins and themes; the plugin work was put on the road map on 2026-11-18 (MVP phase 11) with Elementor, Yoast SEO and Contact Form 7 as the reference plugins. This ADR is 11.1: how the host embeds wasmtime, the WIT world of SDK 0.1, how a hook crosses into a component and back in bounded time, what a capability grants, and what the three plugins need that 0.1 cannot give them. Risk R7 (the cost of a call into a component on hot filters such as `the_content`) is measured, not estimated.

The spike is `crates/hyscribe-ext`, kept as the seed of the runtime crate. It is a workspace member with its own tests but no dependency of the `hyscribe` binary yet. It loads a 39 KB guest component built from source for `wasm32-wasip2` (`crates/hyscribe-ext/guest`, built by its `build.sh` when the tests run), checks every hook the guest adds and every option and cron hook it touches against its grants, runs its `the_content` filter in a fresh instance, and shows a trap, an endless loop and a memory grab each stopped while the request keeps its value. Its options and cron are stand-ins kept in the instance, there to exercise the grant checks and the boundary, not storage.

The draft left ten questions, all decided on 2026-11-20; the decisions are written into the sections below.

## Decision

### wasmtime as a dependency

- `wasmtime = "=50.0.4"` (50.0.2, the newest release on 2026-11-16, when this was decided; 50.0.4 since 2026-12-05 for its security fixes), pinned exactly and moved to each patch release as it comes out, since wasmtime's patch releases carry its security fixes
- Features: `component-model`, `cranelift`, `runtime`, `std`, with `default-features = false`
- Off: Winch (never on by default), `async` and `component-model-async` (no fibers), `cache` (no compiled code on disk), `wat`, `gc` and its collectors, `threads`, `stack-switching`, `pooling-allocator`, `parallel-compilation`, `profiling`, `coredump`, `debug`, `debug-builtins`, `addr2line`, `demangle`, `wit-parser` and `compile-time-builtins`
- Off by leaving the crates out: `wasmtime-wasi` (no WASI preview 1 or 2 at all) and `wasmtime-wasi-http`
- `runtime` still compiles the Pulley interpreter crate, which wasmtime only selects on targets Cranelift does not support; x86_64 and aarch64 use Cranelift
- Components are compiled by Cranelift in the process when a package is loaded, and the machine code lives in memory only. No `.cwasm` is ever read back: deserialising precompiled code would be running a file from disk (SECURITY_MODEL.md)
- `hyscribe-ext` forbids `unsafe` like every crate; wasmtime's derive macros for component types compile under `forbid(unsafe_code)`, so the host side has none
- Fuzz target `ext_load` loads hostile bytes as an extension and runs what loads, so the host's own path around wasmtime's parser and compiler (refusals, linking, the grant checks of `init`, the limits) is fuzzed with them

### The supply chain

cargo deny passes without changes to `deny.toml`: every new crate is under an allowed licence (wasmtime and Cranelift are `Apache-2.0 WITH LLVM-exception`), and the multiple versions it warns about are the ones already there. For cargo vet, as ADR 0019 did for the TLS crates, no exemption is added:

- Covered by the imported Bytecode Alliance set: every `wasmtime-*`, `cranelift-*` and `pulley-*` crate, `wasmparser`, `wasm-encoder`, `wasmprinter`, `wit-parser`, `wit-component`, `wasm-metadata` and the rest of their tree that the set audits
- Trusted publishers, each trusted by the Bytecode Alliance's, Mozilla's or ISRG's imported sets (rust-lang-owner already trusted here for `cc`), ending 2027-11-18: David Tolnay (`anyhow`, `rustversion`), Nick Fitzgerald (`arbitrary`, `id-arena`), Philip Craig (`addr2line`, `gimli`, `object`), Dan Gohman (`target-lexicon`), Andrew Gallant (`termcolor`, `winapi-util`), rust-lang-owner (`libm`, `rustc-demangle`) and the `JohnTitor/mach2` team (`mach2`). `async-trait` needs no entry: lettre's audit of 0.1.92 covers it
- Audited by HyScribe rather than their publishers trusted, as no imported set trusts them: `itertools` 0.14.0 (14,505 lines, used by wasmtime's Cranelift glue; eight unsafe sites, all sound) and `cpp_demangle` 0.5.1 (about 13,200 lines, only behind wasmtime's `demangle` feature, which is off, but in the lockfile; two unsafe sites, sound, and its parsing bounded by recursion limits). The notes in `supply-chain/audits.toml` say what was read
- Also audited by HyScribe: the `memfd` 0.6.5 to 0.6.6 delta (packaging only) and the `rustc-hash` 2.1.1 to 2.1.3 delta (safe refactors)
- `regalloc2` is held at 0.15.2, in the fuzz lockfile too: 0.15.3 was published the day before the draft and no set had looked at it yet
- The guest fixture's own dependencies (`wit-bindgen`, `dlmalloc`) live in its own lockfile and are not in the binary; the SDK (11.2) brings `wit-bindgen` under cargo vet for the extensions HyScribe builds itself

### The WIT world of SDK 0.1

The interfaces are in `crates/hyscribe-ext/wit/sdk.wit`, licensed Apache-2.0 OR MIT, as the package `hyscribe:sdk@0.1.0`:

| Interface | WordPress | Calls |
| --- | --- | --- |
| `types` | PHP values | `value` (its kind, then an integer, a float and a text field, the one its kind reads; arrays and objects as JSON text), `sdk-error` (denied, invalid, failed), `object-kind` |
| `hooks` | `add_action`, `add_filter`, `remove_*`, `apply_filters`, `do_action`, `current_filter`, `did_action` | `add` (hook name, kind, callback number, priority, accepted args), `remove`, `chain` and `run-step`, `current`, `did-action` |
| `options` | `get_option` and friends | `get`, `update`, `add`, `delete` |
| `meta` | `get_metadata` and friends, `register_meta` | for posts, users, terms and comments |
| `content` | `register_post_type`, `register_taxonomy` | arguments as JSON |
| `query` | `WP_Query`, `get_post` | query variables as JSON in, typed `post` records out |
| `rest` | `register_rest_route` | a route with its callback, a required permission callback and its `args` schema |
| `shortcodes` | `add_shortcode`, `remove_shortcode` | |
| `blocks` | `register_block_type` | from the package's `block.json`, with an optional render callback |
| `assets` | `wp_register_script`, `wp_enqueue_style`, `wp_add_inline_script` | files of the package's `public/` folder |
| `cron` | `wp_schedule_event`, `wp_unschedule_hook`, `wp_next_scheduled` | |
| `mail` | `wp_mail` | attachments only from granted folders |
| `auth` | `get_current_user_id`, `current_user_can`, `wp_create_nonce`, `wp_verify_nonce` | |
| `i18n` | `__`, `_x`, `_n`, `_nx` | in the extension's own text domain, from its `languages/` folder |
| `guest` (export) | the plugin itself | `init`, `activate`, `deactivate`, `invoke( callback, args )` |

- The `plugin` world imports these interfaces and exports `guest`. It imports nothing else: no WASI, so a component has no clock, file, socket, environment or random source but what these interfaces hand it. A component that imports anything else fails to link and is refused at load
- The `theme` world is the plugin world for now; phase 10's classic theme ADR (10.4) adds what `functions.php` logic needs
- The `spike` world (hooks, options and cron) is what the spike's guest is built against
- `value` is a tuple of a kind and three fields rather than a WIT variant: one layout for every kind, so the host lowers a string where it lies without copying it, and wasmtime lifts it with its own tuple code. The SDK wraps it in a Rust enum
- `esc_html()`, `esc_attr()`, `sanitize_*()` and the other pure functions are Rust in the SDK, run inside the component, never host calls; `wp_kses()` is a host call in 11.2, since its allowed HTML depends on the site and its filters
- Versioning: the package version is the SDK version. A component names the version it was built against; the host links every 0.1.x component against its 0.1 interfaces, a new minor version only adds interfaces or functions, and a breaking change is a new major version linked beside the old one. The manifest's `sdk = "0.1"` must match the component's imports, or the package is refused
- An older major version keeps linking for 12 months after the release that ships the new one. Throughout those 12 months the Plugins screen shows a deprecation notice on each extension built against it, with the date it stops loading; after that, such a package is refused at load like any other that does not link, and the screen says why

### How a hook crosses into a component and back

- Registration: `guest.init` runs once when a package is loaded, in an instance of its own, and adds hooks with `hooks.add`. The host keeps the registrations in the extension's place in each hook's chain, by priority and order added, beside core's own callbacks and other extensions'. `hooks.add` called after `init` is refused (the spike's `adds_hooks_in_init_only`)
- Callbacks are numbers. The SDK's hook macros give each Rust function a fixed number at compile time, so a fresh instance can run any callback without running `init` again
- Firing: when core runs `apply_filters( 'the_content', $content )` and an extension has a callback there, the host lowers the value into the extension's instance and calls `guest.invoke( callback, [ value ] )`, passing at most the callback's accepted args, and lifts the answer as the new value
- An extension firing a hook (`apply_filters( 'wpcf7_form_elements', ... )`) cannot have its own callbacks called back by the host while it is running: a component instance cannot be entered twice. `hooks.chain` therefore gives it the hook's chain with its own callbacks by number and every other run of callbacks as one step; the SDK runs its own callbacks itself and hands each other step to `hooks.run-step`, so priorities interleave exactly as in WordPress
- Values: scalars and strings cross as they are (`value`); arrays and objects as JSON (`wp_json_encode()`'s shape), objects such as `WP_Post` as their fields. A string crossing is copied and checked as UTF-8 each way, which is most of the cost at large sizes (below)

### Bounded time and memory

- Epoch interruption, not fuel. A ticker thread advances the engine's epoch every millisecond, and each call into a component is given a deadline in epochs. Fuel counts instructions and costs on every block executed; epochs cost one load and compare at loop headers and function entries, and bound wall clock time, which is what a request needs
- The defaults: 50 ms a call (50 to 51 ms with the tick), 250 ms an extension a request (the sum of its calls in that request; once spent, the extension runs nothing more in the request, as after a timeout), and 16 MiB of linear memory an instance, refused past it by a resource limiter on each store; tables are capped at 10,000 elements
- Wasm stack: 512 KiB a call, wasmtime's default, set explicitly so the limits hold it in one place. The stack and the table cap cannot be asked for. Calls of extensions inside one another take theirs from the one thread, so at most 8 nest on a thread, over all extensions, and the threads that run extensions have the stack for it
- Calls are synchronous and run where the request already runs its work, on a `spawn_blocking` thread (rendering, REST and the admin already do); without the `async` feature there are no fibers. A deadline bounds how long one thread is held

### Asking for more: the manifest's `[limits]` and their ceiling

An extension that needs more than the defaults asks in its manifest, and the administrator approves the request at activation like any grant:

```toml
[limits]
call_ms = 200        # 50 (the default) to 500
request_ms = 1000    # 250 (the default) to 2000
memory_mib = 32      # 16 (the default) to 64
```

- The fixed ceiling is 500 ms a call, 2,000 ms an extension a request and 64 MiB an instance: ten, eight and four times the defaults. It is a constant of the host, not a setting
- Each value is an integer from its default to its ceiling. A value past the ceiling, under the default, not an integer, or an unknown key refuses the package at install, with the reason; nothing is clamped, so an extension never runs with less than it was built to expect without saying so
- The Plugins screen shows the requested limits beside the grants before activation; until they are approved the extension does not run at all, and an update that raises any of them needs approval again, as a capability increase does (SECURITY_MODEL.md)

Why this ceiling:

- Request time: `REQUEST_TIME_LIMIT` ends a request at 30 seconds. At 2 seconds each, the three reference plugins at their ceilings cost at most 6 seconds of a request, and even ten extensions at theirs leave a third of the limit to core; 2 seconds is also already a page a visitor sees as broken, so a port that needs more has a design problem a larger budget would hide
- A call's ceiling is a quarter of the request's, so one runaway callback cannot spend an extension's whole budget at its first hook. 500 ms is far above the measured costs below (4.4 µs for 100 KiB through `the_content`), and leaves room for work that is heavy by nature, such as building a large page's CSS on its first view
- Memory: what instances can hold is the requests in flight times the active extensions times the limit, as nothing is shared between requests. 64 MiB is the size the host already allows for one hostile input elsewhere (one entry of a `.hyx` package below, the text the block parser and the Interactivity API copy), so an extension can hold any input the host accepts at least once; a 100 KiB `_elementor_data` and its widget tree fit in the default many times over. At 64 MiB, 16 requests in flight through one such extension hold at most 1 GiB, of which only the pages touched are resident

### When an extension traps or overruns

- The call ends with a trap: the guest's own (`unreachable`, a panic, a bad memory access), the epoch deadline (`Trap::Interrupt`), the memory limit, or the extension's request budget running out
- The value stays as it was before the failing callback; the instance is dropped and the extension runs nothing more in this request; core's callbacks and other extensions' carry on, and the request answers as if the extension had no further callbacks
- The fault is logged with the extension, the hook, the callback and its kind (trap, timeout, memory), and counted. A callback that answers an error of its own (`Err` from `invoke`) is logged and keeps the value, but the instance carries on and it does not count
- After 3 counted faults within 10 minutes the extension is disabled: it is not instantiated again until an administrator re-enables it from the Plugins screen, which shows why
- The spike tests each case: `a_trap_ends_the_request_and_enough_disable`, `a_loop_is_stopped_at_its_deadline` (a 20 tick deadline on an endless loop), `memory_stops_at_its_limit` (a 64 MiB allocation against 16 MiB), `keeps_the_value_when_the_guest_answers_an_error`, and `a_guest_that_traps_while_loading_is_refused`. The spike counts faults in memory without the 10 minute window, and has no request budget or fault file; the runtime (11.2) adds the three

### Where the fault state lives: `faults.txt`

The state is kept in the extension's own folder, `hyscribe/plugins/<slug>/faults.txt` (`hyscribe/themes/<slug>/faults.txt` for a theme), never in the database: `active_plugins` is untouched, so PHP WordPress keeps the original plugin active on a switch back, and nothing PHP would not write is written (ADR 0003).

```
fault 1795161600 timeout the_content
fault 1795161642 trap wpcf7_form_elements
fault 1795161700 memory the_content
disabled 1795161700
```

- UTF-8 text, one record a line, each line ended by a line feed, fields separated by one space. `fault <unix seconds> <trap|timeout|memory> <hook>` records a counted fault; `disabled <unix seconds>` records when the extension was disabled
- It keeps only the last 3 faults, oldest first, since only they decide; `disabled` follows them when the third came within 600 seconds of the first. The file is absent while the extension has no counted fault, and re-enabling from the Plugins screen (`activate_plugins`, a nonce, a log line) deletes it
- It is at most 4 lines and 4 KiB; a hook is a name the manifest grants (printable ASCII, no space, at most 255 bytes), and a time is an integer of at most 20 digits
- Written whole, never appended: a new file in the same folder with mode `0600`, flushed and renamed over the old one, under the extension's lock, so a crash leaves the old state or the new one. The host reads it once when it loads the extension and keeps the count in memory after that
- A file that does not read as above counts as disabled: the host fails closed, logs it, and the Plugins screen says the fault record is unreadable and offers to re-enable. Its reader gets a fuzz target (`ext_faults`) when it lands in 11.2
- The package format (below) allows nothing else at the top of a package, so no package can carry a `faults.txt`; installing an update keeps the file, and a disabled extension stays disabled until an administrator re-enables it

### Instance lifetime and concurrency

- One `Engine` per process. Each package is compiled once into an `InstancePre`, linked against the host functions once
- One fresh instance per extension per request, made the first time a hook reaches that extension in the request, dropped at the end of it; no instance is pooled or reused across requests. Nothing in an instance's memory survives a request, so nothing one visitor's request leaves there can reach another's, as PHP's share nothing model behaves; state across requests goes through options, meta and the database. Making one costs 5.3 µs (below)
- Requests run concurrently, each with its own stores; an instance is never shared between threads. Memory in use is at most the requests in flight times the active extensions times their memory limits, which is why the default is small
- `init`, `activate` and `deactivate` each run in an instance of their own
- Updating a package swaps its `InstancePre`; requests in flight finish on the old one (EXTENSIONS.md)

### Capabilities

- The manifest's `[capabilities]`, `[hooks]` and `[limits]` are the grants, read when the package is installed and shown before activation; a grant the administrator has not approved does not exist
- Deny by default: every host function checks its grant in the store's state before it touches anything, and answers `sdk-error.denied` otherwise. Nothing is checked once and cached in the guest
- What each grant covers: hooks by name (`[hooks]` actions, filters, shortcodes); option names; meta keys (exact, or a prefix ending in `*` such as `_yoast_wpseo_*`); post types and taxonomies it registers, and any others it reads; its own REST namespace; cron hooks; mail; folders under `uploads/`; outbound hosts (0.2). Capability checks inside the extension (`current_user_can`) are the user's capabilities, never more
- Security sensitive hooks have a grant of their own: `authenticate`, `determine_current_user`, `user_has_cap`, `map_meta_cap`, `rest_authentication_errors`, `wp_kses_allowed_html`, `wp_kses_force_legacy_parser` (7.2, which parser sanitizes), `upload_mimes`, `wp_mail` and its filters, and `pre_option_*`, `option_*` and `pre_update_option_*` for any option outside the extension's own options grant. The host keeps this list; a manifest names them under `[hooks] sensitive`, and one named only under `actions` or `filters` refuses the package. The Plugins screen lists them apart, with a warning that the extension can change who is logged in, what they may do or what is filtered, before activation; an update that adds one needs approval again
- The spike's grants are hooks (cron hooks among them) and options by name: an empty grant refuses the guest's first `hooks.add`, a grant missing one refuses that one, and `init`'s error refuses the package (`grants_nothing_by_default`); `options.update( 'siteurl' )` and `cron.schedule` on `wp_version_check` answer `denied` (`options_are_checked_against_their_grant`, `cron_hooks_are_checked_against_their_grant`)

### The cost per call, measured (R7)

`cargo test --release -p hyscribe-ext --test cost -- --ignored --nocapture`, through the gates. The native column is the same filter (a clone and an append) as a Rust closure; the component column includes the clone, lowering and lifting the string, the epoch deadline and the type check of `invoke`:

| `the_content` input | Native, per call | Component, per call | 10,000 calls |
| --- | --- | --- | --- |
| 0 bytes | 0.01 µs | 0.18 µs | 1.8 ms |
| 1 KiB | 0.04 µs | 0.27 µs | 2.7 ms |
| 10 KiB | 0.12 µs | 0.62 µs | 6.2 ms |
| 100 KiB | 0.85 µs | 4.37 µs | 44 ms |

- A fresh instance per request: 5.3 µs
- A hook the extension has no callback on: 0.01 µs (the host's own lookup, no crossing)
- A page runs `the_content` once per post shown, a few dozen times at most: well under a millisecond with a component on it. R7 is not a risk at this size; no batching is needed for 0.1
- The cost grows with the bytes crossing (copy and UTF-8 check both ways), so the hooks that would hurt are those called thousands of times a page: `gettext` and its variants (every translated string), `esc_html` and `attribute_escape`, `option_*`, `get_*_metadata`. Translation is done by the host from the package's `languages/` (i18n), so the SDK never fires `gettext` into components unless one declares it; at 0.2 µs a call, 5,000 `gettext` calls would cost 1 ms
- Batching, if a later measurement needs it: an `invoke-many( callback, list<list<value>> )` export for filters core runs over a list in one loop (`the_title` over a query's posts), and the SDK's `chain` handing the guest a run of its own callbacks at once. Neither changes WordPress's order

### The spike's guest is built from source

- The guest is never committed as a `.wasm`. `crates/hyscribe-ext/guest/build.sh` builds it with `cargo build --release --target wasm32-wasip2 --locked` into `spike-guest/` under the target folder and prints the component's path; the host's tests run it once per test binary and read what it built, so a test always runs against the source it sits beside
- The script clears the host build's flags and wrappers (`RUSTFLAGS` and its encoded form, which carry coverage instrumentation and the host's linker) so the guest builds the same under `cargo llvm-cov`, cargo-mutants and the gate runs
- The `wasm32-wasip2` target is on every machine that runs the tests: `scripts/ci-setup.sh` adds it in CI (docs/TESTING.md)
- The guest is `no_std` with `dlmalloc` and its own `cabi_realloc`, so its component imports nothing from WASI; that one `unsafe` function is guest code, inside the sandbox and outside the workspace, under Apache-2.0 OR MIT like the SDK

### The package format `.hyx`

The parser and its fuzzing are 11.3; the format is fixed here:

- A zip archive: stored or deflate entries only, no encryption, no zip64, no symbolic links, UTF-8 names, no duplicate names, no absolute paths, no `..`, no `\`, no names differing only in case
- Limits: at most 10,000 entries, 256 MiB uncompressed in total, 64 MiB for one entry, a compression ratio of at most 100 to 1 for any entry; each checked from the central directory and again while inflating
- Layout: `hyscribe.ext.toml` (the manifest), `extension.wasm` (the component, absent for a block theme that is only data), `public/`, `languages/`, `blocks/`, `templates/`, `LICENSE`, `NOTICE` (since 2026-12-22, for the notices of a runtime a component bundles); nothing else at the top
- The manifest is TOML, read with unknown keys refused: `[extension]` (`kind`, `id` as the WordPress slug, `version`, `sdk`, `replaces`, `replaces_versions`, `compatibility`, `license`), `[capabilities]` and `[hooks]` as EXTENSIONS.md shows (with `sensitive` above), and `[limits]` as above. Its parser gets a fuzz target with the package's (11.3)
- `license` must be GPL compatible for a port (ADR 0004); a GPL-2.0-only original is refused
- Signing and where packages come from are decided separately

### The reference plugins on SDK 0.1

Read from their wordpress.org releases (Contact Form 7 6.2.5, Yoast SEO 28.9, Elementor 4.4.1). None is GPL-2.0-only: Contact Form 7 is GPLv2 or later, Yoast SEO and Elementor GPLv3 or later.

**Contact Form 7** (36k lines, 94 actions and 49 filters added, about 140 of its own `wpcf7_*` hooks fired). Its post type `wpcf7_contact_form`, its option `wpcf7`, its post meta (`_form`, `_mail`, `_messages`), its REST namespace `contact-form-7/v1` (the form's submission is `POST .../feedback`), the shortcodes `contact-form-7` and `contact-form`, its block, assets, `wp_mail` with attachments and its `wpcf7_*` meta capabilities through `map_meta_cap` (a sensitive hook, so its own grant) all map onto 0.1. Missing from 0.1:

- Uploaded files: multipart request bodies, and writing them into `uploads/wpcf7_uploads/<random>/` with cleanup
- Outbound HTTP for reCAPTCHA, Turnstile, Akismet and its mail list integrations (optional modules)
- Its admin screens (5 pages) and 3 `wp_ajax_*` handlers
- `phpmailer_init`, which hands over the PHPMailer object; its uses become `wp_mail` filters

Verdict: portable on 0.1 plus uploads, admin pages and an outbound allowlist.

**Yoast SEO** (209k lines, 415 actions and 181 filters added, about 420 hooks of its own). Its options (`wpseo`, `wpseo_titles`, `wpseo_social`), its post meta (`_yoast_wpseo_*`), 71 REST routes under `yoast/v1`, cron and its blocks map onto 0.1. Missing:

- Its own tables (`wp_yoast_indexable`, `wp_yoast_indexable_hierarchy`, `wp_yoast_migrations`, `wp_yoast_primary_term`, `wp_yoast_seo_links`), built by 27 migrations and read through an ORM; the head it prints comes from them, so they are not optional
- Rewrite rules and query variables for its sitemaps (`sitemap_index.xml`, `*-sitemap.xml`), answered from `template_redirect`
- Output buffering of the whole page (`ob_start` on `template_redirect`, rewritten on `wp_footer`) for its forced title rewrite, which HyScribe refuses (below), so that option does nothing in the port
- Removing core's `wp_head` callbacks by name (`rel_canonical`, `_wp_render_title_tag`, `noindex`), `wp_robots` and `pre_get_document_title` at extreme priorities: hooks, so 0.1, once core's callbacks are named in the chain
- Roles and capabilities it adds (`wpseo_manager`, `wpseo_editor`, `add_cap`), and `user_has_cap` filters (sensitive)
- Writing `llms.txt` into the site root; outbound HTTP to MyYoast, Wincher and Semrush; 18 admin pages and about 19 `wp_ajax_*` handlers

Verdict: not portable on 0.1. It needs plugin owned tables with typed schemas and migrations, rewrite rules and query variables, roles, and admin pages.

**Elementor** (331k lines and 69 MB of assets, 619 actions and 281 filters added, about 520 hooks of its own). Its post types (`elementor_library`, `e-landing-page`, `e-floating-buttons`), taxonomies, the page as JSON in post meta (`_elementor_data`, `_elementor_edit_mode`, `_elementor_page_settings`, `_elementor_css`), about 40 options, 58 REST routes, its `the_content` filter at priority 9 and assets map onto 0.1: the page data is ordinary meta, and a 100 KiB `_elementor_data` crosses in about 4 µs. Missing:

- The editor: a full screen at `post.php?action=elementor` (`admin_action_elementor`), which empties `wp_head` and rebuilds it, and a JavaScript app talking to `wp_ajax_elementor_ajax` and 17 other `wp_ajax_*` handlers. SDK 0.1 has no admin screen and no admin-ajax
- Widgets rendered by a PHP class hierarchy (36 classic and 24 atomic widgets) that add-ons extend by subclassing: inside one component the port can keep a Rust trait hierarchy, but third party Elementor add-ons cannot plug into it, so the add-on ecosystem does not carry over
- Generated CSS written to `uploads/elementor/css/` (avoidable: its `elementor_css_print_method` option `internal` prints the CSS in the page instead)
- Page templates through `template_include` (`elementor_canvas`, `elementor_header_footer`)
- Its table `wp_e_events`, direct SQL for its URL replacement tool, 37 `ob_start` calls, a must-use plugin written by safe mode, 255 outbound HTTP calls to its library, connect and AI services

Verdict and order: the front end comes first, rendering pages from `_elementor_data` on 0.1 plus page templates. The editor follows: its JavaScript app is served as is from the package's `public/`, and HyScribe answers its `admin-ajax.php` actions (`elementor_ajax` and the other 17) as PHP answers them, checked against PHP like every other admin action, on SDK 0.2's admin pages and admin-ajax handlers.

### SDK 0.2

What SDK 0.1 lacks across the three plugins comes in 0.2 in this order:

1. Admin pages and the settings API, with admin-ajax handlers
2. Uploads folders and multipart request bodies, writing only into granted `uploads/` folders
3. Outbound HTTP to granted hosts through `hyscribe-fetch` (ADR 0019)
4. Page templates (`template_include`)
5. Rewrite rules and query variables
6. Plugin owned tables with typed schemas and migrations (never string-built SQL)
7. Roles and capabilities (`add_role`, `add_cap`)
8. Transients

Refused rather than added: output buffering of the whole page (it turns off Yoast's forced title rewrite, the only use among the three that has no hook to replace it), `phpmailer_init`'s object, and writing outside `hyscribe/`.

## Consequences

- `hyscribe-ext` becomes the runtime of 11.2; the binary does not depend on it until then. 11.2 adds the per request budget, the 10 minute window, `faults.txt` and its fuzz target, the `[limits]` ceiling and the sensitive hooks' grant to what the spike shows
- A component can do nothing outside its grants and the SDK's interfaces, and a misbehaving one costs a request at most its deadline, its request budget and its memory limit, none of them past the fixed ceiling
- A disabled extension leaves the database as PHP WordPress expects it; switching back to PHP brings the original plugin back active
- Hooks into components are cheap enough (0.2 to 0.6 µs for common sizes) that no hook point needs a native fast path for 0.1
- WordPress semantics that rely on PHP's shared process (output buffering, globals, subclassing another plugin's classes, writing PHP files) do not carry over; ports replace them or go without, and the compatibility report says which
- The Bytecode Alliance's crates arrive under their imported audits, 13 publishers are trusted until 2027-11-18 and need renewing, `itertools` and `cpp_demangle` need a new audit (or a delta) at each version wasmtime moves them to, and every wasmtime release is followed
- An extension built against an old SDK major keeps working for 12 months after a new major ships, which bounds how long the host carries two sets of interfaces
- Building an extension, and running `hyscribe-ext`'s tests, needs the `wasm32-wasip2` target; the SDK must keep components free of WASI imports, as the spike's guest is

## Amendment: the runtime and SDK 0.1 as built (MVP 11.2, 2026-11-20)

- `Host` (the engine, the linked SDK, the ticker), `Host::load` (the grants checked, `faults.txt` read, the component compiled and its `init` run once), `Extensions` (the active set and each hook's callbacks by priority, then load order, then the order added) and `Request` (a fresh instance per extension, made at its first callback). A call's deadline is the smaller of its `call_ms` and what is left of the extension's `request_ms`; a call cut by either is a timeout, and counts
- Registrations (`hooks.add`, post types, taxonomies, `register_meta`, REST routes, shortcodes, blocks) are taken in `init` only and refused after it; every other host call answers `failed` in `init`, which has no request, and needs its grant in a request. `hooks.remove` and `shortcodes.remove` remove the extension's own for the rest of the request
- `hooks.run-step` takes the answer of a callback added as a filter and not of one added as an action, as the host cannot tell whether the extension runs `apply_filters()` or `do_action()`; an extension is never entered twice, so a chain fired while it runs skips its callbacks. Firing a sensitive hook from an extension needs its sensitive grant
- The grants carry meta keys, taxonomies, REST namespaces and the sensitive hooks beside EXTENSIONS.md's manifest keys; the manifest's names for them are the lifecycle's (11.3). A query names its post types (`post` when it names none): public ones and granted ones are read, `any` is refused. A REST route's permission callback runs first, and its callback only on `true`
- The records `rest.route`, `assets.asset`, `mail.message`, `query.post` and `query.found` cross as wasmtime `Val`s rather than through its record derives, whose error paths no WIT shape reaches and which the coverage gate would count; enums and variants keep the derives
- The spike world and its guest are gone: the test extension `crates/hyscribe-ext/guest` is built on `hyscribe-sdk` by `build.sh` in a clean environment. `plugin!` gives a component `memcmp` and `bcmp`, which `core` needs without libc
- The subsystems' hook points cross within `hyscribe_model::hooks::scoped`, the request as the dispatcher, for the values EXTENSIONS.md lists; hooks of object values (`WP_Post`, `WP_REST_Response` and the others) wait for their PHP shapes, checked against PHP

## Amendment: the lifecycle as built (MVP 11.3, 2026-11-21)

- The manifest is read by the host's own reader of a strict TOML subset (`hyscribe_ext::manifest`): tables of bare keys whose values are basic or literal strings on one line, decimal integers, booleans or arrays of strings, and comments; at most 64 KiB of UTF-8. Dotted keys, inline tables, arrays of tables, floats, dates and multi-line strings are refused with their line, as is any table or key but those below. No TOML crate is taken: `toml_edit` and its parser crates are in the tree only as build tools, audited `safe-to-run`, and a subset this small is easier to bound and fuzz than to audit them for `safe-to-deploy`
- `[extension]` also names what the Plugins screen shows of the plugin, as PHP shows its headers: `name` (required), `description`, `author`, `author_uri` and `plugin_uri`. A plugin's `replaces` is required and is a file in its own folder, `<id>/<file>.php`: the entry activation writes into `active_plugins`. `version` holds letters, digits, `.`, `+`, `_` and `-` only, as it names the package kept. A port (one that `replaces`) under `GPL-2.0-only` is refused (ADR 0004)
- The grants set: `[meta] keys`, `[taxonomies] read` and `write` (registering is `write`; SDK 0.1 has no call that reads terms, so `read` grants nothing yet) and `[rest] namespaces`, beside `[capabilities]` (`options`, `post_types`, `mail`, `filesystem`) and `[hooks]`. SDK 0.2's keys (`db_tables`, `http_outbound`) are refused until 0.2 brings them
- The package is read by the host's own zip reader (`hyscribe_ext::hyx`) over `miniz_oxide` (raw deflate) and `crc32fast`, both already in the tree and audited `safe-to-deploy`: no archive comment, no second disk, every size and count of the central directory checked against the limits above before anything is inflated, each entry checked against its local header, inflated to exactly its size and its CRC. Folder entries are allowed; a name that is both a file and a folder is refused. Fuzz targets `ext_manifest` and `ext_package`
- `hyscribe plugin install <file>` takes a local file only (distribution is open): the package is read, its component loaded once with its grants and its `init` run, so a package that does not load changes nothing; then it is kept as `packages/<id>-<version>.hyx` and unpacked into `plugins/.<id>.new`, which is swapped in for `plugins/<id>/`, keeping the older one's `faults.txt` and approval. A signature check, when one is decided, goes before the package is read
- Approval lives in the plugin's folder, never in the database (ADR 0003): `approved.ext.toml`, the manifest as the administrator approved it. Activation writes it and deletes `faults.txt` (activating again is how a disabled extension is re-enabled); deactivation deletes it. An extension whose installed grants or limits differ from those approved (an update asking for more) is listed as needing approval, and does not run until it is activated again; the package format allows nothing at the top of a package that could carry this file
- Activation and deactivation write `active_plugins` and `recently_activated` as PHP's `plugins.php` does, row for row (write oracle `admin-plugins-*`): the `replaces` file added and the list sorted, or removed with the other entries' keys kept; a view of the Plugins screen keeps `recently_activated` to the last week, as `prepare_items()` writes it. Switched back, PHP loads the plugin the extension stands in for where it is installed, skips one it does not have, and the site's own plugins stay active (switch-back suite)
- The Plugins screen lists the installed extensions as PHP lists the plugins they stand in for, with HyScribe's own part of a row, where `after_plugin_row_meta` prints, saying what an extension asks for until its activation approves it. Deleting is refused as PHP refuses it on a site where files never change from the browser (`delete_plugins` is never granted, docs/ADMIN.md); a plugin is removed from the command line, `hyscribe plugin delete <id>` (2026-11-21): refused while `active_plugins` names one of its files, otherwise its folder is renamed aside (`plugins/.<id>.deleting`, which never loads) and removed, then its kept packages (those of `packages/<id>-*.hyx` that name this id), links removed themselves and never followed; a failure is reported after the rest is done and running the command again finishes it. It only reads `active_plugins`. PHP's `delete_plugins()` writes `uninstall_plugins` and the `update_plugins` transient only for the PHP plugin it deletes, and that plugin stays in the PHP tree for the switch back, so HyScribe writes nothing, and `recently_activated` is not touched by PHP either
- The embedder enters the hook scope for each request: `hyscribe_model::hooks::within` sets the request's dispatcher on the thread for each poll of its future only, so tasks sharing a worker thread keep their own, and `hooks::carry` takes it into each blocking task the request hands work to. The request's extensions are those `active_plugins` names that are installed, approved and load, in its order, from `hyscribe_ext::Runtime`: it makes the host at the first load, loads each extension once per installed version (the device, inode, size and time of its manifest, its approval and its component, so an install or an approval is a new version) with the grants and limits of `approved.ext.toml`, never of the installed manifest, and keeps the set until one of them changes. Measured on the CI machine: about 70 ms to load the test extension, then 1.1 µs a request to find the set unchanged and make its request; nothing is compiled per request
- The runtime's `Site` over the database serves options through `hyscribe-write`'s `get_option()`, `add_option()`, `update_option()` and `delete_option()`: a page view's calls each in a transaction of their own, committed at once; an action's in the action's own transaction, the extensions running on a blocking thread while the action runs the database work they send, so the action's rollback undoes theirs too and no request waits on a lock of its own. Without a writer (shadow mode, ADR 0010) they answer `failed`. Meta, queries, cron, mail and assets answer `failed` until they are served, the current user is no one with no capabilities and no nonce, and translations are the text as given, as no `languages/` folder is loaded yet
- Activation runs PHP's `activate_plugin()` at its places: the fault record cleared (activating again enables a disabled extension), `activate_plugin`, then the extension's `activate` export where `activate_{$plugin}` fires, in a request over the active extensions with the activated one last, loaded with the grants its activation approves; then `active_plugins`, `activated_plugin`, `recently_activated` and the approval. A component that does not load, or an export that traps or answers an error, leaves the plugin inactive as a fatal error in its activation hook leaves a PHP plugin: what it wrote before stays, `active_plugins`, `recently_activated` and the approval are untouched, and the screen answers PHP's redirect to `plugins.php?error=true&plugin=...&_error_nonce=...`, whose notice it shows (the frame PHP adds to show the error is taken out by the notice's kses, so `error_scrape` is never asked for and stays 501)
- Deactivation runs `deactivate_plugin`, the `deactivate` export where `deactivate_{$plugin}` fires and `deactivated_plugin` while the plugin is still listed active, then writes `active_plugins`. A deactivate export that traps is counted and logged, and the plugin is deactivated all the same: PHP would answer the fatal error and keep the plugin active, which would leave an administrator no way to stop a broken extension from the screen, so this is a deliberate difference (confirmed 2026-11-22)
- Faults met in a request, loading included, are logged on the error output with the extension, the hook, the callback and the fault, as the database error page's errors are
- New hook points that cross: `body_class` (the escaped classes and an empty `$css_class`, the answer made unique and escaped again joined, as `body_class()` prints it) and `admin_footer_text` (hs-admin's thanks as its look words them); the test extension's filters on them are checked against the plugin it stands in for, `reference/plugins/hyscribe-test`, which does what the extension does
- Not yet: hooks of object values, the rest of the runtime's `Site` above, bulk actions and clearing the recently active list (501)

## Amendment: SDK 0.2 as built so far (MVP 11.4, 2026-11-21)

- The WIT package is `hyscribe:sdk@0.2.0`. 0.2 only adds interfaces, and the host links each 0.1 interface under both `@0.1.0` and `@0.2.0`, so a component built against 0.1 keeps linking. The manifest's `sdk` is `0.1` or `0.2`; a component whose imports name another SDK (any patch version of the right one is taken) is refused at load, and its export is `guest@<sdk>.0`
- Time inside host calls is the host's, as ADR 0023's question 5 decided: every host function is timed, the epoch deadline's callback lets a call run until its own time, host calls left out, reaches its budget, and the extension's request budget counts the same time only; `REQUEST_TIME_LIMIT` bounds the rest of a request, and no call runs past 30 seconds of wall time, its host calls included. A request of 40 ms in a call of 20 ms no longer stops it (`host_calls_are_left_out_of_the_budget`)
- New grant tables, read like the earlier grant tables and shown on the Plugins screen before activation: `[transients] names` and `site` (a name, or a prefix ending in `*`; `*` alone is refused), `[roles] names` (roles it adds and removes; one of WordPress's five refuses the package) and `capabilities` (capabilities it gives or takes from any role), and `[http] hosts` (exact host names, case ignored). `[capabilities] db_tables` stays refused until plugin owned tables come
- `transients`: `get`, `set`, `delete` of a transient or a site transient, names at most 172 and 167 characters so their timeout options fit `option_name`. Served by `hyscribe-write`'s `get_transient()` (a transient not autoloaded and past its timeout is deleted on read, as PHP deletes it), `set_transient()`, `delete_transient()` and their single site `_site_` forms, whose `update_core`, `update_plugins` and `update_themes` never expire on read (write oracle `transient-expired`, `site-transient-delete`). The `pre_transient_*`, `transient_*` and `set_transient_*` hooks are not fired into extensions yet
- `roles`: `get` (any role, no grant), `add`, `remove`, `add-cap`, `remove-cap`, written as `WP_Roles` writes `{prefix}user_roles`, and `default_role` back to `subscriber` when it named a removed role (write oracle `roles-add`, `roles-caps`, `roles-remove`). An extension may give a granted capability to any role, WordPress's included, but adds and removes only its own roles
- Meta is now served: `get_metadata()`, `add_metadata()`, `update_metadata()` and `delete_metadata()` of `hyscribe-write`, values unslashed as PHP's functions unslash them
- `http`: `send( method, url, headers, body, timeout )` to a granted host, answering the status, headers and body. The method is one of GET, POST, PUT, PATCH, DELETE, HEAD and OPTIONS; a header's name is a token and not one the client sets itself (`Host`, `Connection`, `Content-Length`, `Transfer-Encoding`, `Accept-Encoding` and the other hop headers), its value without line breaks or NUL. `hyscribe-fetch`'s `send_within` sends it under every rule of ADR 0019 (the URL checked, every address of every hop public, 30 seconds, 4 MiB), following redirects for GET and HEAD only and only to granted hosts; the user agent is WordPress's unless the extension sets one, and its own headers and body are all it adds, its headers to the origin it named only (a redirect to another host, or from HTTPS to HTTP, sends none of them): the site's cookies and credentials are never sent. With `HTTP_OUTBOUND` off, and in admin actions (activation and deactivation), it answers `failed`
- Confirmed (2026-11-22): an extension may give or take a granted capability on any role, WordPress's five included, but adds and removes only its own roles; and its requests may carry its own headers, `Authorization` and `Cookie` included, to its granted hosts, never on a redirect to another origin
- Left for the rest of 11.4: admin pages and the settings API with admin-ajax, uploads folders and multipart bodies, page templates and `template_include` (11.7, and ADR 0023's plugin rendering instance), rewrite rules and query variables, plugin owned tables and migrations, the transient hooks, and the SDK test host ADR 0023 expects for theme ports (10.5)

## Amendment: SDK 0.4, admin pages and the settings API (MVP 11.4, 2026-11-24)

- The WIT package is `hyscribe:sdk@0.4.0`: the `admin` interface is new, so the minor version moves, and the host links 0.1, 0.2 and 0.3's interfaces under 0.4 too. The `plugin` world imports it, and the `theme` world through it. The test extension's manifest says `sdk = "0.4"`
- `admin.add-page` (`add_menu_page()`, `add_submenu_page()`; the SDK adds `add_options_page()` and the other pages under a core menu) is a registration, in `init` only. A slug is lower case letters, digits, `_` and `-`, which keeps it from naming a file, a path or a query; the parent is a core menu's file or one of the extension's own top level pages; the icon a `dashicons-*` class of the same characters, which the menu prints as a class, or none; a slug added twice is refused
- No new grant: a page reaches nothing its callback could not reach through the grants it has, and it is shown only to users with its capability, which the host checks as `user_can_access_admin_page()` does before the callback runs, refusing with PHP's 403 otherwise; as in `admin.php`, the callback runs only when it is on the page's hook for the user, so a top level page asked under another menu the user may reach, without the page's capability, answers PHP's "Cannot load" 500. Its titles and output are the extension's markup, as a printing action's are (ADR 0023's amendment); the menu is built for every hs-admin screen, so an active extension's pages are in every page's menu, as in PHP
- `register_setting()` needs the option in the `options` grant, its group may not be one of core's Settings groups, and its arguments are `type`, `label` and `description`; a sanitize callback is added as a filter on `sanitize_option_{$option}` without a hook grant of its own, the option grant covering it. Sections and fields may not go on core's Settings pages, which print core's fields only
- `admin.sections` answers `do_settings_sections()` in pieces, the host's markup and the extension's own callbacks with their argument, which the SDK runs itself, as `hooks.chain` does, since a component cannot be entered twice; `wp_unique_id()`'s count is the request's. `admin.settings-fields` answers the hidden fields of a group the extension registered, with the current user's nonce, made by hs-admin for the page it serves; another extension's group is refused
- Not yet: the save through `options.php` (501), `add_users_page()`, hidden pages, other query arguments, `add_settings_error()`, a setting's `default`, other extensions' callbacks on a page's hook (`load-{$page_hook}` included), the current user and nonces through `auth` on a page, and admin-ajax handlers

## Amendment: hooks around the checks (2026-11-25)

- "A hook never skips a check" is enforced by the grants, not by which values happen to cross: a hook around a check is a sensitive hook beside `rest_authentication_errors` and the rest. These are the hooks that can answer a REST request before its permission check or replace what the checks let through (`rest_pre_dispatch`, `rest_request_before_callbacks`, `rest_dispatch_request`, `rest_request_after_callbacks`, `rest_post_dispatch`, `rest_pre_serve_request`, `rest_pre_echo_response`, and `rest_endpoints`, which holds the routes' permission callbacks), those that change a save or an upload after its checks (`rest_pre_insert_{$post_type}`, by prefix as the option filters are but with no name of the extension's own, and `wp_handle_upload`), and those whose answer decides a check (`rest_allow_anonymous_comments`, `post_password_required`, `registration_errors`, `lostpassword_errors`, `lostpassword_user_data`, `password_reset_expiration`, `user_request_key_expiration`)
- Sensitive rather than refused: plugins use these hooks for real work (REST caches, spam checks on registration, longer reset links), as they use `map_meta_cap`, and the sensitive grant is this ADR's answer to a hook that changes who may do what: the administrator approves it apart, with the Plugins screen's warning, before activation and again when an update adds one. Refusal stays for what cannot be bounded (`phpmailer_init`'s transport)
- Today no callback runs on the REST hooks among them, whose values (a response, a save, the request) do not cross yet (since the 2026-12-27 amendment below, those that decide refuse the request while an extension is on them); the grant does not depend on that, so porting a value's PHP shape opens nothing a plain filter grant could reach
- A hook newly fired before a check, or whose answer decides one, joins the list in the same change; other hooks' answers go through the checks the value they replace goes through

## Amendment: SDK 0.5, extension REST routes served (2026-11-27)

The routes `rest.register` records were held by the runtime and never served. SDK 0.5 serves them through `hyscribe-rest`'s dispatcher, as `WP_REST_Server` serves a plugin's `register_rest_route()`, checked against the plugin the test extension stands in for (`reference/rest/extension.list`, `extension.tsv`). The WIT package is `hyscribe:sdk@0.5.0`; no function is added, but the `rest` interface's contract is new, so the minor version moves, and 0.1 to 0.4 link under it.

- **Matching.** A request no core route matches is matched against the extensions' routes as `match_request_to_handler()` matches them: the namespaces that start the path, else every route, each a regex as `@^route$@i` with the bounded `preg_match()` engine, HEAD served by GET. Core's routes are tried first, so an extension never takes a path from one; PHP orders plugins' routes by registration, before core's for a plugin registering at priority 10, which differs only where a plugin's regex overlaps a core route. A namespace of core's is refused at registration, as are a namespace empty or with a slash at either end, a route the engine does not parse and a 257th route.
- **Two registrations of one route.** As `register_route()` with `$override` false, the default: the later one's endpoints are added after the earlier's, so the earlier answers a method both serve, and the route's namespace is the later one's. `override` is not exposed: an extension never replaces another's endpoint.
- **A route without a permission callback** cannot be registered: the WIT record requires one (ADR 0013's amendment), stricter than WordPress, which warns and serves the route to everyone; a public route answers `true`, as `__return_true`. A permission callback allows only when it answers `true`; `false`, null or any other value is `rest_forbidden` with `rest_authorization_required_code()`, and an error object is that error. PHP allows any other value; refusing it is the safe reading.
- **Arguments.** `required`, `default`, the schema of a `type` as `rest_parse_request_arg()` checks it unless a `sanitize_callback` is given (a keyword not ported answers 501), and `validate_callback` and `sanitize_callback` as the extension's callbacks by number (false or null for none); PHP's function names are refused at registration. Errors are PHP's `rest_missing_callback_param` and `rest_invalid_param`, an extension's errors among the schema's.
- **The request and the answer.** A callback is given the request as JSON (method, route, `get_params()` with `rest_route` only under pretty permalinks, content type, body), never the cookies or credentials; a request with parameters that are not UTF-8 answers 501. Its answer is data sent 200, an object of `status`, `headers` and `data`, or one of `code`, `message` and `data` (an error). A status outside 100 to 599 or headers that are not an object is a fatal error.
- **Headers.** `WP_REST_Response::header()` lets a PHP plugin set any header. An extension may set `Location`, `Link`, `Cache-Control`, `Expires`, `Last-Modified`, `ETag`, `Vary`, `Content-Disposition`, `Content-Language`, `Retry-After`, `WWW-Authenticate` and `X-` headers other than `X-WP-Nonce`, `X-Content-Type-Options`, `X-Frame-Options`, `X-XSS-Protection` and the `X-Accel-`, `X-Sendfile`, `X-LiteSpeed-` and `X-Forwarded-` families; the rest (`Set-Cookie`, `Content-Type`, framing and encoding, `Access-Control-*`, `Allow`, security policies) are dropped, so an extension cannot set a cookie, turn its JSON into a page, open the API to other origins or have the server in front serve a file. Names are written as `header()` writes them, and every header then goes through the REST API's sending (S-15).
- **Faults.** A callback that does not answer, at any step, is PHP's fatal error in a callback: the 500 with the headers the REST API had sent, `nocache_headers()`, and the critical error page, or `wp_die()`'s JSON for a JSON request (`internal_server_error`, without the PHP error PHP adds); a trap, timeout or memory fault is counted as any callback's, within the same per call and per request budgets. The XML and JSONP handlers PHP picks for such requests answer the page here.
- **The user.** In an extension's route, `auth.current-user` and `auth.user-can` answer for the REST API's user, after the nonce check; elsewhere they still answer no one. Nonces through `auth` are not served yet.
- **Writes.** The host's calls keep their grants and run as in a page view, each in a transaction of its own, `failed` in shadow mode.
- **Indexes.** An extension's namespace has its index, `get_namespace_index()` over its routes as `get_data_for_route()` describes them (no schema, so every context alike), and either kind of index answers the other's namespace through its `namespace` argument, as in PHP. The root index lists these routes and namespaces after core's (ADR 0013's 2026-12-16 amendment).
- Not yet: batches including an extension's route (501), a route's own `validate_callback`, `show_in_index`, `allow_batch`, a route's schema, `_embed` of an extension's links and request headers beyond the content type.

## Amendment: queries, mail and inline styles served (2026-11-28)

- The `query`, `mail` and `assets.add-inline` calls of SDK 0.1 answered `failed` on a live site. They are served without a change to the WIT: a query through `hyscribe-db`'s post query, read inside the page view's or the action's transaction, `wp_mail()` through `hyscribe-mail`'s transport, and an inline style through the classic page's style queue, each as far as docs/EXTENSIONS.md lists and the rest `failed` as not served
- A meta query reads meta values as `get_metadata()` does, so each key it names needs the `[meta] keys` grant, checked by the host before the query runs, beside the post types it names
- An action's request is the admin's (`is_admin()` true), as PHP's activation runs in `wp-admin/plugins.php`; its mail is not served, since the action sends what it mails once it commits

## Amendment: read only options and the content filter chain (2026-11-28)

- **Options read without a grant.** `options.get` of `blogname`, `blogdescription`, `home`, `siteurl`, `html_type`, `timezone_string`, `gmt_offset`, `date_format`, `time_format`, `start_of_week` and `show_avatars` answers with no grant: every one is shown to any visitor (`get_bloginfo()`, the feeds, the date and time functions) or is a display format, so the grant model protects nothing by refusing them. Writes and every other option keep the grant. `admin_email` and `disallowed_keys` stay behind the grant: the first is the owner's personal address, the second a moderation list the owner may keep private; an extension that needs them names them in the manifest and the administrator approves them on the Plugins screen.
- **`the_content`.** The front end's chain is core's callbacks and the extensions' by priority (an extension's after core's of the same priority). An extension may take off, and put back, the callbacks core adds to `the_content` (`hooks.remove-core`, `hooks.restore-core`, at their default priorities), on the hook grant `the_content` already needs; the removal lasts the request. This is not a sensitive hook: no `wpautop`, `wptexturize`, `do_shortcode` or `do_blocks` removal skips a check, and a PHP plugin may do the same.
## Amendment: SDK 0.6, page context and escaping for plugins (2026-11-28)

The conditional tags, the queried object and the escaping helpers were the `theme` world's only, through `template`, so a ported plugin (Contact Form 7, Yoast SEO) could not ask what page it runs on or escape what it prints. SDK 0.6 gives them to every extension. The WIT package is `hyscribe:sdk@0.6.0`: the `context` interface is new, the `plugin` world imports it and the `theme` world through it, and 0.1 to 0.5 link under 0.6 too. The test extension's and the test theme's manifests say `sdk = "0.6"`. The package also carries `hooks.remove-core` and `hooks.restore-core` (the content filter chain amendment above), added while 0.6 was being built, so one 0.6.0 package holds both; the host links them under the earlier names too, as it links every interface.

- **One interface by name.** `context.conditional( name, args )` and `context.get( name, args )`, as `template`'s functions, so the interface grows by name without a type change; a name or arguments the host does not serve answer `invalid`. The answers are the theme interface's: the host serves them from the same request state and the same functions (`hyscribe_render::classic`), so a plugin and a theme on one page never see two answers
- **The page.** `is_front_page`, `is_home`, `is_singular` (with post types), `is_single`, `is_page`, `is_archive`, `is_category`, `is_tag`, `is_author`, `is_search`, `is_404`, `is_paged`, `is_rtl` and `in_the_loop`; `get_queried_object_id`, `get_queried_object` (the object's identifying fields: `ID` and `post_type` of a `WP_Post`, `term_id` and `taxonomy` of a `WP_Term`, `ID` of a `WP_User`, null for none), `get_the_ID`, `$_SERVER['REQUEST_URI']` as `REQUEST_URI`, `home_url( $path )`, `get_rest_url( null, $path )` and `get_locale`. They answer on a front end page view, from the request the page renders, on a block theme's page as on a classic theme's; elsewhere (REST routes, hs-admin, cron) they answer `failed`. The conditional tags that name a post, term or taxonomy (`is_page( 'about' )`) are not ported and answer `invalid`, for themes too, where they were answered as if named none; `is_paged()` is false on a 404, as `set_404()` clears it, for themes too
- **The loop on a block theme's page.** PHP's global post moves while a block template renders its query loops, which the host does not follow for a plugin; `get_the_ID` and `in_the_loop` answer `invalid` while the template renders and the page's state after it (the head, the body class, the footer), as PHP's are once `get_the_block_template_html()` has run. On a classic theme's page they answer the theme's loop
- **Escaping in the component.** `esc_html` and `esc_attr` run inside the component: the SDK's own `esc_html()`, written for the SDK and checked against PHP (ADR 0023), now outside the `theme` feature; a host call per escape would cost more than the escaping. Neither fires its filter (`esc_html`, `attribute_escape`), as the host's own escaping fires none
- **Escaping and text by the host.** `esc_url( $url, $protocols )`, `wp_strip_all_tags( $text, $remove_breaks )` and `strip_shortcodes( $content )` (core's tags and every extension's registered ones) run the host's functions, as the SDK, Apache-2.0 OR MIT, cannot carry the host's AGPL code and copying it is refused; the first two answer anywhere, in `init` too, and `strip_shortcodes()` in any request
- **Site state.** `get_the_excerpt( $post )` of a post whose type the extension may read (a public one or one its manifest grants), `get_avatar_url( $id_or_email, array( 'size' => $size ) )` of a user id or an email, and `wp_hash( $data )`: on a page view, read only, as the theme's tags read
- **`wp_hash()` and the salts.** An extension gets the HMAC, never a key or salt, and only with the `auth` scheme, the default, which Yoast SEO signs its schema ids with. The `secure_auth`, `logged_in` and `nonce` schemes sign the login cookies and the nonces, and are refused, so no extension can make a nonce or a cookie for another user even with a session token in hand; another scheme's salt comes from the `secret_key` option, served under a grant of its own since 2026-11-30 (below). `wp_salt()` answers no salt where PHP would write a new one, and the call then answers `failed`
- **Nothing writes** but `wp_hash()` with a plugin's own scheme, which stores a missing `secret_key` (below): where PHP would write a missing salt of core's, the host refuses
- **Front end URLs.** The 0.6.0 package also carries the `rewrite` interface (docs/EXTENSIONS.md): `add_rewrite_rule()` and query vars in `init`, `get_query_var()`, and a request answered from `parse_request` or `template_redirect` with a status, headers and body (`respond`), `wp_safe_redirect()` (`redirect`) or the 404 page (`set-404`), bounded in rules, headers and body. Core's rules and routes come first: a regex of core's keeps core's query and a REST request never reaches an extension's `parse_request`, where PHP would let a plugin take them (accepted 2026-11-28), and neither hook needs the sensitive grant, as an answer carries only what the extension's own grants let it read. Checked against `reference/front-routes/golden.sh`
- **The request's superglobals.** The 0.6.0 package also carries `superglobals` (`server`, `post`, `files`, `uploaded`), linked under 0.6 only: a form posted to a page view or a REST route as PHP reads it into `$_POST` and `$_FILES` (multipart bodies as PHP's RFC 1867 reader reads them, no file written; a file's `tmp_name` names it for `uploaded` only), and `$_SERVER`'s `REMOTE_ADDR` (through `TRUSTED_PROXIES`), `HTTP_USER_AGENT` and `HTTP_REFERER`. Those three are personal data, so they need a grant of their own, `[request] client = true`, listed on the Plugins screen before activation; the form needs none, as it is the request the extension answers. `parse_request` fires on page views, where a plugin handles a form posted to the front end
- **Values that are arrays or objects** (2026-11-30) cross as `types.value` JSON, so the walker, block, image attribute and password form filters reach extensions with no WIT addition (docs/EXTENSIONS.md)
- **Classic theme tags without new WIT.** `get_search_form()` with a theme's own `searchform.php`, `comments_template()`'s file, logged in edit links and `wp_print_inline_script_tag()` are `template` calls by name (ADR 0023's 2026-11-30 amendment); the SDK adds `template::get_search_form`, which renders the theme's file and runs the `get_search_form` filter, and the WIT is unchanged
- Checked against the plugin the test extension stands in for (`reference/plugins/hyscribe-test`): its `body_class` filter in the `context` state adds what each call answers, over the front end pages of the default install, into `extension-pages.tsv`
- **Writing posts and the clock.** `posts.insert` is `wp_insert_post()` of a new post of a type the extension registered and its manifest grants, each `meta_input` key granted, through HyScribe's own save split at `wp_insert_post_data` so the filter, the status actions and `save_post` reach the extensions between its two database steps; served in the Plugins screen's actions as the user acting. `wp_insert_post_data` is a sensitive hook, as it changes a save after its checks. `clock.time` and `clock.current-time` are `time()` and `current_time()`, the only clock a component reads (docs/EXTENSIONS.md)
- **Scripts.** The 0.6.0 package also adds `assets.add-data` (`wp_script_add_data()` and `wp_style_add_data()`) and `assets.set-script-translations` at the end of `assets`, linked under 0.6 only. An extension's scripts join the page's one `WP_Scripts` queue, the port hs-admin prints with, in the head or the footer of block and classic themes' pages (docs/EXTENSIONS.md); no new grant, as a script's file is the package's own `public/`, as before, and its inline code is the extension's to print as a theme's or plugin's is in PHP. A registration that would make a script need itself is refused, so printing stays bounded
- **Links and reads** (2026-11-30). Yoast SEO's head and sitemaps need links and reads of posts, terms and users. They are `context.get` names, so the WIT is unchanged: `get_permalink`, `get_term_link`, `get_author_posts_url`, `get_search_link`, `get_post_field` (`comment_status`, `comment_count`), `get_the_author_meta`, `count_user_posts`, `get_users`, `get_the_terms`, `get_term` and `get_terms`; the served `WP_Query` variables gain `has_password`. The host answers them through its own link builders and typed queries (`hyscribe_render::permalinks`, `term_template::get_terms`, `Db::user_query`), over the request's site, so they answer before a page is rendered too, where a sitemap is served. A list names its `number`, at most 1000. Checked against `reference/reads/golden.sh`
- **Grants for the reads.** A post is read of a type the extension may read, as before. Terms need their taxonomy under `[taxonomies] read` (a grant the manifest had since 0.1, which no call used) or among those the extension registers. Users are personal data: `[users] profiles = true` grants what an author archive shows (display name, nicename, URL, published posts) and `[users] logins = true`, beside it, the sign in name; both are listed on the Plugins screen before activation. No grant serves an email address, a password hash or a key
- **Users stay unlisted where the site keeps them so.** HyScribe serves no author archives unless `AUTHOR_ARCHIVES=on` (docs/SECURITY_MODEL.md), so that visitors cannot enumerate users. An extension must not undo that: `get_users()` lists only the authors of published posts, whom the users endpoint lists to visitors, and a user's fields answer for another user only where author archives are on, as PHP's archives show every user. Elsewhere such a user reads as user 0, and with `REST_PUBLIC_USERS=off` and no author archives every user does and the list is empty. The administrator's grant lets an extension read the public profiles; it does not make more users public than the site shows
- **A plugin's own hash scheme (2026-11-30).** `wp_hash( $data, $scheme )` with a scheme that is not core's is served under a new grant, `[capabilities] hash_schemes`, which names each scheme and is listed on the Plugins screen ("Signs with its schemes"). PHP derives such a salt from the site's `secret_key` and the scheme's name, so one plugin's hashes tell nothing of another scheme's. Three checks keep the login cookies and nonces out of reach: a manifest naming `auth`, `secure_auth`, `logged_in` or `nonce` is refused before anything loads; the call is denied for those four whatever the grants hold; and `hyscribe_auth::plugin_salt` answers no salt for them. `auth`, the default scheme, stays served without a grant as before, through its own path. This is the one `context` call that writes: where `secret_key` is missing or empty the host draws it and stores it, not autoloaded, as `wp_salt()` does, since refusing would leave every such plugin unserved on a new site (ADR 0003: the row PHP writes). The call answers in any request, also where no page renders. An option grant can no longer name `secret_key` or the eight key and salt options (`auth_key` to `nonce_salt`): such a manifest is refused, so no extension reads or replaces what the hashes are signed with
- **Reads beyond the page (2026-11-30), with no WIT function added.** By name through `context`: `is_feed` (a feed now holds a page for the extensions' calls), `current_theme_supports`, `determine_locale`, `switch_to_locale` and `restore_previous_locale`; through `superglobals.server`: `SERVER_NAME`, `HTTP_HOST` and `HTTPS`, taken from the site's home URL and address, never from the `Host` header, behind `[request] client` (docs/EXTENSIONS.md says what each refuses)
- Not yet: the page context in hs-admin and cron, `get_the_ID` inside a block template's query loops, the conditional tags with an object named, `get_queried_object()`'s other fields and a post type archive's `WP_Post_Type`, a page for posts as the queried object, `wp_hash()` with another algorithm or a `SECRET_KEY` constant, `get_avatar_url()`'s other arguments, the `clean_url`, `rest_url`, `locale`, `determine_locale`, `current_theme_supports-{$feature}` and `strip_shortcodes_tagnames` filters, a locale switch that loads a language

## Amendment: budgets count the time an extension runs (2026-11-30)

The call and request budgets counted wall time: the epoch ticker's milliseconds, less the time in host calls. A thread the machine keeps waiting spends wall time without running, so on a busy machine a healthy extension that did little work ran past 50 ms in `init` and while growing its memory, was reported as a timeout and, after three, disabled. The budgets exist to bound what an extension costs, and what it costs is the time it runs.

### Decision

- **A budget is the time the extension's thread ran**, read from the thread's CPU clock (`CLOCK_THREAD_CPUTIME_ID`, the kernel's work for the thread included). `call_ms` and `request_ms` keep their names, defaults and ceilings; a millisecond is now a millisecond of running
- **The CPU clock is read only where it can differ from wall time by enough to matter.** Reading it is a system call, about 1.6 µs where it was measured against the 1 µs a call into a component took there, so reading it at every boundary (a call's start and end, each host call's entry and return) made a call four times dearer. The guest's own spans are timed on the wall clock, as before. A span of at most 50 µs is counted as run in full: the thread cannot have run longer than the span lasted. A longer span is counted as the thread's CPU time since the last reading, which is taken again when the guest takes over if it is more than 50 µs old or another thread's. What is counted is so never less than the thread ran, and at most 50 µs more a span: an extension cannot be charged less than it used, and a thread kept waiting is charged at most 50 µs of the wait
- **Epoch interruption stays the mechanism that stops a call.** The ticker still advances the epoch every millisecond of wall time (since 2027-01-02 by the milliseconds that passed, however late its sleep ended, not by one a sleep) and a call's first deadline is its budget in ticks. At a deadline the callback, which runs on the call's own thread, counts the span so far: a call with time of its own left carries on for as many ticks as it has milliseconds left, and one with none is interrupted. A thread kept waiting is only looked at more often
- **Wall time is the backstop.** A call's own wall time (host calls left out) is bounded at 10 times its budget, and an extension's in one request at 10 times its request budget: 500 ms and 2.5 seconds by default, 5 and 20 seconds at the ceiling a manifest may ask for. The factor is a constant of the host, `BACKSTOP`, neither a manifest key nor a setting. `REQUEST_TIME_LIMIT` (30 seconds, host calls included) bounds a call as before. So a hook still runs in bounded time, and the bound does not depend on the clock an extension could hope to starve: an extension has no call that waits (no WASI, no sleep, no lock), and time in host calls was already the host's
- **A stall is not a fault of the extension.** A call stopped at a wall time ceiling with time of its own left answers `Fault::Stalled`: the value stays as it was, the extension runs nothing more in the request, and the stall is logged like any fault, but it is not written to `faults.txt` and never counts towards disabling. A call that spent its own budget is a timeout and counts, as before. `faults.txt` and its format are unchanged
- **A stalled `init` runs again, alone and after a wait.** A load that fails is kept until the extension's files change, which would hold a stall against the files. A stall comes when the machine is overloaded, so loading again at every request would add the compilation of a component, its dearest step, exactly when there is least room, and anyone who can load a page could multiply it. The compiled and linked package is therefore kept, as it is for each installed version, and only instantiation and `init` are repeated. The extension is left out of requests for 1 second after a first stall and twice as long after each further one, to 30 seconds at most; the wait is held in memory only, by the host's wall clock, and a successful `init` or a new version of the files ends it. Each stall is reported once, when it happens; requests during the wait run without the extension and report nothing
- **Host calls** are left out on both clocks, as ADR 0023's question 5 decided for wall time: a span ends on entry to a host function and the next begins on its return, from a reading no older than 50 µs, so what the thread ran for the host is not counted into the guest's next span
- **Memory growth** is the extension's own running where the kernel works for its thread (page faults, zeroing): it counts, at what it cost and not at what a busy machine made it wait. The memory limit itself is unchanged

### The mechanisms weighed

| | Fuel | Epochs on wall time (before) | Thread CPU time read at epoch deadlines (chosen) |
| --- | --- | --- | --- |
| What it bounds | Instructions executed | Wall time | The time the thread ran, with wall time as a ceiling |
| A busy machine | No effect | Faults a healthy extension | No effect up to the ceiling, then a stall that does not count |
| Determinism | The same input traps at the same instruction | None | The outcome is the same on any load; the instruction it stops at is not |
| Bulk operations and memory growth | `memory.fill`, `memory.copy` and `memory.grow` cost one unit whatever their size, so a wall time bound is still needed and becomes the real limit for them | Counted as they take | Counted as they cost, kernel time included |
| Host calls | Not counted, no bookkeeping | Timed and subtracted | Timed and subtracted on both clocks |
| The manifest | `call_ms` would have to become a number of instructions, or milliseconds at a made up rate that differs by machine and by opcode | Unchanged | Unchanged |
| Cost | A counter add and check on every block executed | A load and compare at loop headers and function entries | The epoch check, plus a system call for each span or host call longer than 50 µs |
| Portability | Everywhere | Everywhere | Linux and macOS; Windows counts wall time |

- Fuel is the only deterministic choice, and it was refused for what it cannot count: a guest that copies 64 MiB in a loop spends one unit of fuel a copy, so its real bound would be the wall time backstop, the very clock this amendment moves away from. Its unit is not time either, and the manifest's limits, which administrators approve, are in milliseconds
- Measuring the thread's CPU time around calls alone (without reading it at epoch deadlines) would count correctly but could not stop a call in time: the deadline would still be wall time
- Reading the CPU clock at every boundary is the simplest correct form and was built first; the measurement below refused it
- The CPU clock is read with `rustix`, already in the tree and exempted (the service uses it), through its safe `clock_gettime`: no new crate, no `unsafe`

### Per platform

- **Linux** (glibc and musl): `CLOCK_THREAD_CPUTIME_ID` through the system call, nanosecond resolution
- **macOS**: the same clock through libc
- **Windows**: `GetThreadTimes` counts in scheduler ticks of about 16 ms, too coarse for a 50 ms budget, and calling it needs `unsafe` or a new dependency. The budgets count wall time there, exactly as before this amendment: stricter than the other two, never looser, and the ceilings hold. A finer clock on Windows is left for when one can be had without `unsafe`
- **The Intel build on Apple silicon**: under Rosetta the thread's CPU clock reads 41.7 times too low (measured 2027-01-02: 0.499 ms for 20.8 ms of work), so there a call that never ends is stopped by its wall time ceiling and counted as stalled, not as a timeout. Wall time does not stand in: a start has 50 ms, and translating an extension's code for the first time takes longer, so working extensions would be stopped. The Apple silicon build counts as Linux does, and is the one to run on such a Mac

### The cost, measured

The cost test of this ADR on one machine busy with other work, so the figures compare with each other and not with the table above. Runs of the same code differ by about 5% for the small inputs and more for the largest:

| `the_content` input | Before | Read at every boundary | As built | Before, with fuel also on |
| --- | --- | --- | --- | --- |
| 0 bytes | 0.99 and 1.04 µs | 4.28 µs | 1.20 µs | 1.12 µs |
| 1 KiB | 1.40 and 1.48 µs | 4.76 µs | 1.69 µs | 1.58 µs |
| 10 KiB | 3.04 and 3.21 µs | 6.52 µs | 3.36 µs | 2.84 µs |
| 100 KiB | 23.5 and 25.4 µs | 26.8 µs | 26.6 µs | 20.2 µs |
| A fresh instance per request | 27.9 and 29.2 µs | 29.5 µs | 32.8 µs | 31.3 µs |

- As built, a call costs about 0.2 µs more (the thread's id and the meter's arithmetic) and an instance about 3 µs more (its first reading); a page of a few dozen calls pays a few microseconds
- Reading at every boundary cost 3.3 µs a call and as much again for each host call: a classic theme's page with two thousand template tag calls would have paid about 7 ms
- The test's guest does little but copy a string, which `memory.copy` does in the host, so it cannot show what fuel costs code that computes: the fuel column is within the noise of the runs, and fuel was refused for what it cannot count, not for its cost

### Tests

- The meter is tested alone on clocks the test moves, with the readings of the CPU clock counted: `a_fine_span_costs_no_reading`, `a_longer_span_is_what_the_thread_ran`, `host_calls_are_not_the_guest_s`, `a_reading_serves_its_own_thread_only`
- The clocks are a value of the host, so the host's tests give it their own: `a_descheduled_extension_is_not_faulted` (calls that take 5 seconds of wall time each and run none of it: 20 answer under a 40 second request budget, nothing is reported or counted, and the request's wall time ceiling ends it at 80 with a stall), `a_stalled_loop_is_stopped_and_not_counted` (three requests, never disabled), `a_loop_is_stopped_at_its_budget` (a thread that runs all the time: a timeout, counted), `host_calls_are_left_out_on_both_clocks`, `a_stalled_init_waits_and_runs_again_without_compiling` (the waits of seven stalls, nothing run one millisecond before a wait ends, and `init` answering after it from the compiled package while the file on disk no longer compiles). None waits on the real clock for its outcome
- On the machine's clocks: `the_machine_s_clocks_stop_a_loop`, `a_thread_that_works_runs` and `a_thread_that_waits_does_not_run`
- The host's tests run under the real budgets again; the 30 second budgets given to tests not about time are gone

## Amendment: read only meta grants and public user meta (2026-12-01)

`[meta] keys` let an extension read and write each key it named, so a plugin that only reads a key had to be given its writes too: Yoast SEO reads a post's `_thumbnail_id` and never writes it. Yoast's Person schema and its author pages also read user meta (the biography, the social profiles and its own `wpseo_*` keys), which no call served.

### Decision

- **`[meta] read`** names keys an extension reads and never writes, a name or a prefix ending in `*` as `keys` does; `keys` keeps reading and writing. `meta.get` and the meta keys a query names take either; `meta.add`, `meta.update`, `meta.delete`, `meta.register` (a registered key can be written through REST) and `posts.insert`'s `meta_input` take `keys` only, and a write to a key under `read` alone answers `denied` ("read only in the manifest"). A key named in both is written. A grant of every key (`*`) is refused, as for `keys`. The Plugins screen lists the keys it only reads in a row of their own ("Meta keys it only reads"), beside "Meta keys"
- **User meta of public profiles.** `get_the_author_meta( $key, $user_id )` and `get_user_meta( $user_id, $key, true )` are `context.get` names, so the WIT is unchanged. `[users] profiles` now grants a public profile's meta beside its columns: `description` and the contact methods. Core adds no contact method since WordPress 3.6; Yoast SEO 28.9, the pinned version, adds `facebook`, `instagram`, `linkedin`, `myspace`, `pinterest`, `soundcloud`, `tumblr`, `twitter`, `wikipedia` and `youtube` (no `mastodon` as a user field), and other SEO plugins use the same names, so they are read as profile fields. A plugin's own user meta needs its keys under **`[users] meta`**, a name or a prefix ending in `*`, listed on the Plugins screen ("User meta it reads"); it does not need `profiles`, as it names exactly what it reads
- **The same users as the fields.** A user the site does not show its visitors (ADR 0022's links and reads) reads as a user with no meta: `''`, as a missing user's, so no answer tells a hidden user from a missing one. A value answers as `WP_User::__get()` reads it: the first row, unserialized, `false` where it does not unserialize
- **Never served:** `session_tokens`, `_application_passwords` and any key ending in `capabilities` or `user_level` (`{$prefix}capabilities` and `{$prefix}user_level` of any table prefix or site). A manifest listing one under `[users] meta` is refused before anything loads, `get_user_meta` and `get_the_author_meta` deny them whatever is listed, and the `meta` interface denies them on a user, reads and writes, whatever `[meta]` names, closing a path that had served them to a manifest naming them. A column of `wp_users` beyond the profile's (`user_email`, `user_pass` and the rest, and the short names `get_the_author_meta()` maps to them) needs `[users] logins` and is still not served but for `user_login`; the names `WP_User` maps to other keys (`user_description`, `user_firstname`, `user_lastname`, `user_level`, `id`) answer `failed`, so a column is never read as meta of the same name
- **Writes stay out**: user meta is written through the `meta` interface under `[meta] keys` as before, with the keys above refused
- Checked against `reference/reads/golden.sh`'s `profiles` group: the plugin the test extension stands in for prints each read for a visitor over `reference/reads/content.sql`, which gains a writer's and a reader's profile meta, one of them stored twice, one serialized and one that does not unserialize
- Not yet: `get_user_meta()` of every value (`$single` false), `first_name`, `last_name` and `nickname`; the `meta` interface's user reads followed the manifest's `[meta]` keys and not the visitor rule until the amendment below

## Amendment: user meta through the `meta` interface (2026-12-01)

An extension read user meta two ways. Through the `[users]` grants it got only the users a visitor can see: the authors of published posts unless author archives are on, none where the public users list is off too. Through the `meta` interface, under `[meta] keys` or `read`, it got any user's value, so the second path undid the first: a key granted under `[meta]` read the meta of users the site keeps unlisted.

### Decision

- **The same visitor rule on both paths.** `meta.get` of a user answers for the users the `[users]` reads show, on a visitor's request and a logged in user's alike. A hidden user reads as one with no meta: no values, so `''` as a single value, as a missing user reads, and no answer tells the two apart
- **A user's own meta always reads** for the current logged in user
- **Any user's meta answers as granted on hs-admin screens and in REST requests by a user with `list_users`**, who can list every user there in PHP too. The front end grants no one more than their own meta and the visitor rule, administrators included, as the front end lists users to no one
- **The current user** is the one the request knows: the user the REST API authenticated in an extension's route, an action's acting user (a plugin's activation or deactivation), or the logged in user of the hs-admin screen or the front end page. Elsewhere, and before hs-admin has checked the login, the reader is a visitor, which only narrows what reads
- **Writes stay as they are.** PHP's `add_user_meta()`, `update_user_meta()` and `delete_user_meta()` check no capability (`update_metadata()` checks none), so no write the host allows today is one PHP would refuse for the current user's capabilities. `meta.add`, `meta.update` and `meta.delete` of another user's meta keep needing the key under `[meta] keys`, and the user secrets (`session_tokens`, `_application_passwords`, any key ending in `capabilities` or `user_level`) stay refused for reads and writes
- **The rule is the host's, not the extension's.** The `meta` interface asks the embedder through a new method of the host's `Site` trait, `shows_user_meta`, before reading; the WIT is unchanged

### Tests

- PHP's answers, where the rule shows the user: `reference/rest/extension.list` reads `_ext_bio` of the administrator (an author of published posts), the editor and the subscriber of `reference/rest/users.sql` through the route `ext/v1/user-meta/<id>` of the plugin the test extension stands in for, over `extension.sql`; `user_meta_follows_the_visitor_rule` replays it as each role logged in as its own user and answers PHP's values where the reader may see the user, their own or, as the administrator, any user's
- PHP has no visitor rule, so the hidden cases are HyScribe's own and are tested directly: the same test answers no values where PHP answers the editor's and the subscriber's to the other roles, a visitor sees every user with author archives on and none with the users list off, and, while `ext_hooks` is `usermeta`, the dashboard's footer and the front page's body classes show what an administrator, the editor and the subscriber read there; `a_users_meta_shows_as_the_site_shows_its_users` checks each reader and setting on the host alone, and `meta_is_checked_against_its_grant` the call's own branch

## Amendment: SDK 0.8, the WordPress basics (2026-12-04)

The WordPress functions the most installed plugins call most, which a port could not reach, chosen from their calls (an open question's decision, OQ-67). docs/EXTENSIONS.md lists what each answers.

### Decision

- **Names before types.** The site's URLs, the plugin's own file, site information, users, the request's conditionals and the host's text helpers are `context` names, as SDK 0.6's page context is, so the WIT grows by name. New WIT functions only where a type is new: `superglobals.get`, `request` and `cookie`, and `assets.localize`, `dequeue`, `deregister` and `is`
- **Cookies by name.** `[request] cookies` names the cookies an extension reads, as `[transients]` names transients; WordPress's own cookies (the login cookies, the settings, a post's password, a commenter's details) can never be named, so no grant reaches a session
- **The current user everywhere a request knows one.** The `auth` calls answer for the REST route's user, an action's acting user, or the logged in user of an hs-admin screen or a page, with that user's capabilities and session nonces, never more; before, only the REST route's. PHP's plugins see the same user, so nothing is shown an extension that the page does not already show the user
- **User meta writes stay under `[meta] keys`**, and never reach WordPress's own user meta or a key under the table prefix, whatever the manifest names
- **The admin's hooks run where PHP fires them**, among core's in PHP's order, the plugins' callbacks after `default-filters.php` and before `admin-filters.php`; Ajax actions core answers are never an extension's
- **Pure helpers in the component, the rest through the host.** The SDK is Apache-2.0 OR MIT and HyScribe's ports of WordPress's code are AGPL, so the SDK carries only what is written for it and checked against PHP (`absint`, `sanitize_key`); `sanitize_text_field`, `sanitize_email`, `esc_js`, `wp_kses_post`, `wp_kses` and the query argument functions are the host's own ports, called by name
- **New interfaces, all in 0.8.** The host links `post-writes`, `user-options`, `dates`, `post-content`, `urls` (`url_to_postid()`), `attachments` and `widgets` under 0.8.0 alone, so an extension of 0.7 or earlier cannot import them; the rest of this release's additions are `context` names, `assets`, `auth`, `roles`, `admin` and `superglobals` functions linked from 0.8.0 on
- **Own capabilities.** A capability with the extension's own prefix maps only to core capabilities, so an extension grows no way to a capability of WordPress's that a role does not already hold; `[roles] capabilities` names own capabilities and `read` and `view_site_health_checks` alone
- **Personal data stays behind its own grants.** `user_email` needs `[database] personal` and logins need `[users] logins`; no `context` name or interface reaches them otherwise. Since 2026-12-22 a list of any user needs `[users] queries` and a person acting who may list users (ADR 0032), and searches or sorts by either column only with its grant
- **Writes stay inside what the manifest grants.** Posts of the extension's own registered types, the current user's own options for names the manifest grants, and the save actions' arguments, which never carry secrets

### Tests

- PHP's answers of the plugin the test extension stands in for: its REST route `ext/v1/basics/<group>` and its Ajax actions for a visitor and each role logged in as its own user (`reference/rest/extension.list`), its admin hooks (`reference/plugins/golden.sh`, `x28admin`), its asset helpers (`x25scripts`), its user meta writes (`reference/writes/golden.sh admin-plugins-activate-usermeta`) and the helpers (`reference/sdk/helpers-golden.php`)

## Amendment: `replaces` names the original plugin's folder (2026-12-06)

Ports are renamed for trademark reasons (owner, 2026-12-06): a port's `id` is HyScribe's own, `hyscribe-<function>`, while `active_plugins` must keep naming the original plugin's file so a site switches over and back unchanged. The 11.3 rule above, `replaces` as `<id>/<file>.php`, refused every renamed port.

### Decision

- `replaces` is `<folder>/<file>.php`, both parts slugs, the folder free. The id still names `plugins/<id>/`, the kept packages, the database account (ADR 0025) and the update checks (ADR 0024), which key on the id alone
- **URLs under the id (owner, 2026-12-06).** A renamed port's public files are served from its own folder, `/wp-content/plugins/<id>/`: `plugins_url()` and `plugin_dir_url()` build from the id, as `plugin_dir_path()` and the registered scripts and styles do, and `plugin_basename()` stays the `replaces` file. URLs stored in content under the original plugin's folder are not served by the port; EXTENSIONS.md's mapping of the original folder's URLs holds only where the id is that folder
- **One install at a time.** An install holds `plugins/.install.lock`, an exclusive file lock, from its checks of the other plugins (the folder claims below and ADR 0025's own tables) until its package is swapped in, so two installs at once cannot both pass them
- **One folder, one plugin.** A folder of `/wp-content/plugins/` belongs to one installed plugin, as its id or as the folder of its `replaces`. `hyscribe plugin install` (by file or by name) refuses a package whose `replaces` shares a folder with another installed plugin's, whose `replaces` is in the folder of another's id, or whose id is the folder of another's `replaces`, with the plugin that holds it; nothing is changed. So no two extensions stand in for one plugin file, and the folder's URLs stay one plugin's
- **Found by file, never by folder.** The extension standing in for a plugin file was read from `plugins/<folder of the file>/`; it is now the one installed plugin whose `replaces` is that file, in whatever folder, and none when two folders placed by hand claim it. The runtime keeps the claims and reads them again when the plugins folder changes (an install or a deletion renames a folder in it); an extension's version is still its own folder's files
- **Delete knows it is active.** `hyscribe plugin delete <id>` refused while `active_plugins` named a file in `<id>/`; it now refuses, before its `uninstall` runs, while it names any file in `<id>/` or in the folder of any `replaces` the plugin has had: its manifest's and the approved copy's, in its folder or in the one a crash left aside. An update to another `replaces` leaves the approved file active, where the Plugins screen finds no plugin to deactivate; without this a renamed port could have been uninstalled and deleted while active
- **HyScribe's folders (owner, 2026-12-06).** A `replaces` folder beginning with `hyscribe` is refused unless it is the extension's own id, so no other extension claims the file of a HyScribe port
- A fault met loading an extension is reported under its id, not the folder of its plugin file
- An update that changes `replaces` needs approving again, as `plugin_file` is among the grants an approval compares

### Tests

- `hyscribe-ext`: the manifest's rule and refusals, a renamed port installed, found and approved by its file, the install refusals of each kind and an update of its own, two folders claiming one file, an update to another file unapproved, delete refused while the port's file is active; the runtime running a renamed port for its file, upgrading it, seeing one installed while it runs, and stopping when a second folder claims the file
- `hyscribe-ext`: an install waiting on another's lock, then refusing the claim the other made; delete refused for any file of the plugin's folders after an update to another file; a fault reported by id; `plugins_url` asked with the package's own folder
- `hyscribe`: `plugin delete` of a renamed port refused while `active_plugins` names its file, and after an update to another file while the approved one is active, over the fixture database

## Amendment: options in `init` (2026-12-11)

- Found porting a plugin that registers post types from what it stores (CPT UI style): `options::get` refused in `init`, so such a port could not load
- `init` now reads options, each checked against the manifest's grants as anywhere else (its read grants and its own options). It reads from the site the request loads it on: a page view's options as its other calls read them, an action's (activation, deactivation, an upgrade, cron) in the action's transaction, whose database calls the action now runs while the extensions load. Where an extension loads on no site (the install check of `hyscribe plugin install`, the host's own tests), each read answers none, as on a site that never stored the option
- `init` still runs once per installed version and its registrations are kept; the options it read are kept with them. Each request reads them again (one read per option the extension's `init` read, nothing for one that read none), and when one differs the extension runs `init` again from its compiled package, its fault record going on, as PHP registers what an option holds on the next request. An extension disabled since it loaded is not loaded again
- A read that fails (a read only site in shadow mode, a database error) is the extension's to handle, as any other call's error; it is not kept, so it does not load the extension again
- The cost limits are those of any `init`: the call limit bounds it, and a reload is one `init` on the next request after the change

## Amendment: post writes in requests (2026-12-22)

- Found porting a shop plugin: its orders, products and coupons are posts saved from REST routes and admin screens, and its checkout inserts a post for the order's ID, none of which is a Plugins screen action. SDK 0.9 serves `posts::insert`, `update`, `trash`, `untrash` and `delete` and the `terms` writes in those requests too, no new function and no change to one
- **`[capabilities] post_writes`**: the kinds of request the writes are served in, `rest` (its REST routes), `page` (page views, Ajax and form posts) and `admin` (the hs-admin screens of a signed in person), each an item of the Permissions screen. A kind not approved answers `denied`; the Plugins screen's actions and the cron keep serving as before. The types, taxonomies and meta keys stay the grants they were
- **The user is the request's** (the route's, the page's or the screen's, a visitor being user 0) and the save checks no capability, as PHP's `wp_insert_post()` checks none: the extension's route does, with `auth::user_can`, as a PHP plugin's callback does.
- **Bounds**: at most 500 post and term writes in a request, and a request that wrote is never kept by the page cache. Each write is a transaction of its own unless the extension holds one open
- Left out, as it needs a decision of its own: `import_id` and `ID` for a post, and a raw `INSERT` into the posts table, which would skip the hooks and the type check
- Checked against PHP through the plugin the test extension stands in for (`reference/rest/extension.list`, a visitor and each role)

## Amendment: cookies and headers (2026-12-17)

- Shop plugins keep a visitor's cart under a cookie, answer their REST routes with a token in a header and mark pages with `X-Robots-Tag`. SDK 0.9 gains the interface `headers` (`set-cookie`, `request`, `send`, `nocache`), at the end of the WIT package
- **Four grants**, each a list of names the Plugins screen shows: `[request] set_cookies`, `[request] script_cookies`, `[headers] read` and `[headers] send`. Cookies take a prefix ending in `*`, as a plugin's cookie names often end in a hash; headers are named whole. The manifest is refused when it names one no extension may have, and the call is checked against the same rule again
- **The host writes the cookie.** An extension gives a name, a value and a time. Path, host, `SameSite=Lax`, `Secure` and `HttpOnly` are the host's, so no extension widens a cookie to other sites or drops a flag unseen: a cookie the page's scripts read is a grant of its own
- **Never granted.** To read: credentials, cookies, the `wp_rest` nonce, the host and the client's address in any proxy's spelling. To send: `Set-Cookie`, redirects, the body's type and length, CORS, framing, transport and content policies, and the headers a server or CDN in front obeys (`X-Accel-*`, `X-Sendfile`, `Surrogate-*`, `*CDN-Cache-Control`)
- **CORS stays core's.** PHP's REST API answers any `Origin` with that origin and credentials, the nonce protecting what a user may do, and HyScribe answers the same. An extension adds names to the exposed and allowed lists through core's two filters. `rest_pre_serve_request`, where a plugin may replace the origin answered, stays unserved
- **Whose grant.** A filter over headers or CORS names runs callback by callback, and each entry is credited to the extension whose callback set that value. It goes out only by that extension's own grant and within its limits, so one the administrator did not approve for a header cannot send it through another's. A value set again unchanged stays credited to the first
- **A bound on the whole answer.** Each extension has its own limits, and together they send at most 12 KiB, as a server in front answers 502 to headers past its buffer
- **Where they go.** In an activation, a deactivation or a cron job there is no answer, so the calls are `denied`. `[headers] read` answers in REST requests only
- **Differences from PHP**, all documented in docs/EXTENSIONS.md: `nocache_headers()` on an answer made for one visitor (ADR 0027's amendment of this date), one `Set-Cookie` a name where PHP sends each, and headers `wp_headers` takes away stay
- Checked against PHP through the plugin the test extension stands in for (`reference/headers/golden.sh`, 69 requests)

## Amendment: WordPress capabilities for its roles, pages and terms (2026-12-15)

- Found porting a shop plugin: its manager role holds most of an editor's capabilities, it creates its pages when it activates, and it writes the terms of its own categories. SDK 0.8 allowed an extension's roles `read` and `view_site_health_checks` alone, and inserted posts of its own types only
- **`[roles] core_capabilities`**: the WordPress capabilities the extension's own roles may hold, each listed on the Plugins screen under "WordPress capabilities its roles hold" and approved with the other grants, so an update that adds one needs activating again. `roles::add` and `roles::add_cap` give one only to a role under `[roles] names`; never to `administrator` or another WordPress role, which take only its own capabilities
- **The ceiling**: a declaration may name only the editor's capabilities without `unfiltered_html`, and `level_8`, `level_9`, `list_users`, `edit_theme_options`, `import` and `export`; anything else refuses the package at install. Left out on purpose: `unfiltered_html` and `unfiltered_upload` (stored script), every capability that installs, edits, updates or deletes plugins, themes or core, `manage_options` (which reaches every setting, the roles option among them), `edit_users`, `create_users`, `delete_users`, `promote_users` and `remove_users` (which raise a user), `edit_files`, `edit_dashboard`, `level_10`, `switch_themes` and `activate_plugins`. What a role of the ceiling can do is what an editor can, plus read the users list, change menus and widgets and import and export content; a user given it gains no way to a capability outside the ceiling, as `map_meta_cap` maps `list_users` to no write. Two reach past content and the Plugins screen says so under "Capabilities of its roles that reach past content": `edit_theme_options` changes menus and widgets and, in a block theme, opens the Site Editor, which writes the templates every page shows; `level_8` and `level_9` rank the role above an editor for plugins that test user levels
- The trade-off, for review: an administrator who approves the declaration and then gives a user the extension's role gives that user an editor's reach over content and the site's look. That is the plugin's design in PHP, and the Plugins screen names each capability before anything runs. `roles::add_from` and `roles::sync`, which copy another role's capabilities into a role of its own, are unchanged: they copy what the source role holds as stored, the administrator's included, and no call of the SDK assigns a user to a role, so only an administrator's own action gives a user what such a role holds
- **`[capabilities] core_posts = ["page"]`**: `posts::insert` of a page, in `activate` and `upgrade` only, a draft or published, with `post_author` and `meta_input` under `[meta] keys`, written by `hyscribe-write`'s `wp_insert_post()` as core writes a page, its hooks firing. No other post type of WordPress's may be named, and no page is updated, trashed or deleted through the SDK
- **The `terms` interface** (four functions, added after `widgets` in the plugin world): `wp_insert_term()`, `wp_update_term()`, `wp_delete_term()` and `wp_set_object_terms()` of a taxonomy the manifest grants under `[taxonomies] write` and the extension registered, over post types it registered, served in actions; `tax_input` of those taxonomies on `posts::insert`. A taxonomy with a default term or a count callback of its own answers `failed`, as those are not ported
- The `terms` interface is a new import in the plugin world, and no existing function changed
- Tests: each refusal of the grants and the lifecycle over the test extension (`crates/hyscribe-ext/src/tests/database.rs`), the activation's role, pages, terms, term meta and `tax_input` against PHP's rows (`reference/writes/golden.sh admin-plugins-activate-shop`)


## Amendment: background time for cron events (2026-12-22)

- `[hooks] background = true` (SDK 0.9, item `hooks.background`, decided like any item) lets the events the cron runs for the extension use a host-fixed envelope of 30 seconds a call and for the event, with a wall limit of 60 seconds, where a page request has at most the 500 ms and 2000 ms of `[limits]` at their ceiling. It is what a batch of queued actions, such as WooCommerce's Action Scheduler, runs in: its own time limit is 30 seconds. `[limits]` never raises it, the memory limit and the table, row and byte limits are the extension's own as before, and a page, a REST request or an action never has it: only the cron runner makes its request a background one. A timeout in it counts as a fault toward `faults.txt` as any other. With the item refused the extension runs its events in its page limits

## Amendment: the users an extension's staff serve (2026-12-26, accepted 2026-12-30)

- `[users] served = ["role:capability"]` (SDK 0.10) shows the users of one of the extension's own roles to whoever holds one of its own capabilities. `[users] queries` keeps its rule: it answers a person who may `list_users`
- The host decides who is such a user from the stored capabilities, byte for byte: exactly that role and nothing else. The role itself must hold only `read` and capabilities of the extension's own, so no one with power over the site is ever listed, found, counted or read
- Statements on the `users` and `usermeta` tables are not widened by it
- `[users] own_email` (SDK 0.10) is the address of the person signed in, apart from `[database] personal`, which is about everyone's

## Amendment: the range asked for and the referrer policy (2026-12-27, accepted 2026-12-30)

- `[headers] range = true` (SDK 0.10, item `headers.range`) answers the request's `Range` header on every request. `[headers] read` keeps its rule of REST requests only: a site that approved `Range` there approved no more, so the wider reading is an item of its own. The header says which bytes are wanted and nothing of who asks
- `Referrer-Policy` leaves the headers no extension sends. A page with an order's key in its address needs `no-referrer`, which protects the visitor more than the host's default. Only policies that tell another site no more than `strict-origin-when-cross-origin` are taken, checked at the call and again where the host adds its security headers. No approval before SDK 0.10 can hold the name, as a manifest with it was refused

## Amendment: a customer's account changed by staff (2026-12-27, accepted 2026-12-30)

- `[users] customers = ["role"]` (SDK 0.10) lets a signed in person give a user of that role a new address or password through the extension. It is an item for each role, apart from `[users] write`, `own` and `create`, unchecked until an administrator approves it: none of those said that another person's sign in could change
- Either field takes the account over, so the target is the narrowest one can be: their stored capabilities are exactly the one role, on, and the role gives nothing but `read` and `level_0`. An extension's own capability in the role is refused too, unlike in `[users] create`, as the host cannot tell what it opens
- The person acting needs `edit_users` as a primitive and `edit_user` of the target, never themselves. A capability of the extension's own does not stand in for it, as an extension gives its own capabilities to whom it likes
- A signed in person's browser can be made to send a request, so the host asks for a nonce it knows of: one of the acting user's that arrived in the request and that the same extension checked, or the REST API's own check. A nonce the extension made while it answers does not count, nor one checked for another user or by another extension
- `[users] delete_customers = ["role"]` deletes such a user, an item apart: a shop that corrects addresses need not be able to delete people. The checks are the same with `delete_users`, and what the person wrote goes only to another user who exists

## Amendment: default terms, and terms of taxonomies on core's types (2026-12-28, accepted 2026-12-30)

- The `default_term` of a taxonomy an extension registers is found or created by the host once the extensions' `init` has ended, on any request, as PHP creates it on any load: no permission of its own, as the taxonomy is registered only under `[taxonomies] write`, which lets the extension insert the same term. A request that finds the term and the option only reads; one at a time writes; shadow mode never does
- The `terms` interface serves a taxonomy linked to posts and pages. The link itself needs `[capabilities] post_types` to name them, so no manifest reaches more than before: inserting, renaming and deleting the terms of its own taxonomy
- `terms::set_object_terms` still refuses a post that is not of the extension's own type: naming `post` in `post_types` was never described as a permission to change the posts of the site

## Amendment: taxonomies under a prefix (2026-12-26, accepted 2026-12-30)

- `[taxonomies] write` takes a prefix ending in `_*`, for the taxonomies a site makes as it needs them. It is bounded in length, in number and by the 1024 taxonomies of an extension, and refused where a taxonomy of WordPress's starts with it. Reading or assigning another extension's terms still names each taxonomy

## Amendment: registrations made again and their filters (2026-12-26)

Status: Accepted (2026-12-30).

- A post type or taxonomy registered again follows `$wp_post_types`, `$_wp_post_type_features` and `$wp_taxonomies`: a type keeps its features and its taxonomies, a taxonomy starts anew. The registrations of all extensions are put together once a request, in load order; a type links itself only to a taxonomy its own extension's manifest grants, or to one of core's
- `register_post_type_args`, `register_taxonomy_args` and their named forms are asked once a request, after `init`, of an extension only for the types under its own `[capabilities] post_types` and the taxonomies under its `[taxonomies] write`. Such an extension could register the name itself, so the filter gives it nothing new; core's types and the names of others stay out of reach, as no item an administrator approves names them
- An answer passes the checks and bounds of a registration, and one they refuse leaves the arguments as they were
- `rest_route_for_post_type_items` and `rest_route_for_taxonomy_items` are plain filters: they change the text of links, never the routes served or their permission checks

## Amendment: a visitor's requests do not disable an extension (2026-12-26)

Status: Accepted, 2026-12-27. It changes "When an extension traps or overruns" and "Where the fault state lives" above, and nothing else.

### Context

- Three counted faults in ten minutes disable an extension for everyone, whoever sent the requests they came in. The site's visitors so decide whether an extension runs, and an extension that guards a form or the sign in is one of them
- The values a request hands to an extension are bounded by its own limits, so none of them exhausts its memory or time by itself. An extension's own code can still take longer or hold more than its author expected for some request, and the host cannot tell that from a defect

### Decision

- A trap, a timeout or a memory fault in a request of someone who may not manage plugins (`activate_plugins`, asked of the site for the request's user) ends the extension's part of that request, as before, and never disables it
- Faults in the requests of people who may manage plugins, in the cron and in `activate`, `deactivate`, `upgrade` and `uninstall` count as before. A stall counts nothing, as before
- An action's user is who the action runs for: an author's save is a visitor's request here, as an author may not manage plugins
- The faults of the first kind are counted in `visitor-faults.txt` beside `faults.txt`, one line, `visitors <count> <unix seconds> <trap|timeout|memory> <hook>`, the last three fields being the last fault's. It is read as strictly as `faults.txt`, written whole with mode `0600` in the same way, kept by an update and deleted by an activation. A file that does not read counts as none, since it decides nothing
- It is a file of its own because a version without it refuses any line of `faults.txt` it does not know and disables the extension. Such a version never opens the new file, so going back to it changes nothing: it counts every fault again
- The file is written, and the fault logged, at most once in 60 seconds for each extension. Between two writes the count is kept in memory, so a restart loses a minute of it at most. A visitor can make the log and the disk grow by one line and one small write a minute for each extension
- The Plugins screen says in the extension's row how many requests failed and when, where and how the last did; the Themes screen says it of the active theme

### What bounds the cost

- One request spends at most the extension's `request_ms`, 250 ms by default and 2 seconds at the ceiling, and one instance's memory, and its fault ends that extension's part of it. Before, the third fault also ended the cost of the requests after it; now each of them may spend that budget
- The requests served at once are bounded for the whole site. No limit on the requests of one client exists but the login's, so a site that wants one sets it in the proxy before it

### What a sensitive hook answers

Changed by the amendment "a check that did not run refuses" below, the sign in excepted.

- Unchanged: after a fault the hook's value stays as core decided, so `authenticate` goes on without the extension's refusal. What changes is that the next request is checked again. Refusing instead would lock the administrator out with a broken extension, since nobody is signed in on the login screen

### The cost of it

- An extension that fails in every request is no longer turned off by its visitors: it spends its budget in each until an administrator's visit or the cron faults three times. For the active theme, visitors see its error page until then, where the third fault used to bring the default theme

### Alternatives

- Counting a visitor's faults by address, and disabling when enough addresses report one: addresses are cheap, so it only raises the price
- Answering a client whose requests faulted three times in ten minutes with 429 for a while, before any extension runs. It bounds the cost of repeated requests and closes the way around a check for that client, and it can be added to this decision; it needs a table of addresses and a rule for the ones many people share
- Disabling only the callback or the route that faulted: a check would still be turned off for everyone

### Tests

- `a_visitor_s_faults_never_disable` and `a_visitor_s_faults_that_cannot_be_written_are_reported` over the test extension, the parser's and the clock's in `faults/tests.rs`, the fuzz target `ext_faults`, the Plugins screen's row, and `the_extension_runs_as_its_hooks_say` over HTTP, as a visitor and as the administrator

## Amendment: blocks that render their inner blocks for each item (2026-12-27)

Status: Accepted (2026-12-30).

### Context

- WooCommerce's product template renders its inner blocks once for each product with a new `WP_Block` and that product's context, and its cart and checkout blocks run `do_blocks()` over a text. In PHP the callback calls the renderer and holds the markup it answers
- An extension is one instance that is never entered while it runs. The blocks inside may be the same extension's, so a callback that waits for their markup would need its own instance again

### Decision

- The render callback names what is to be rendered (`blocks::compose`: markup, the inner blocks with a context, the blocks of a text) and ends. The renderer then renders the pieces in order and puts the callback's own answer after them. Nothing of the extension waits meanwhile, so a block inside another of the same extension runs like any other
- An inner piece is rendered as PHP renders `new WP_Block( $parsed, $context )` with `dynamic` false and the block name `core/null`, `render_block` and `render_block_core/null` included, with the item's post as the global post
- The host, not the extension, checks that the reader may see the post of a context, for these pieces and for the answers of `render_block_context`. PHP leaves both to the plugin
- `[capabilities] render_blocks` is a permission of its own, shown at approval. It is not marked as sensitive, as it shows nothing its reader may not see
- `render_block_data` is served where `render_block_context` is

### What it costs

- A callback cannot read or change the markup of its pieces; `render_block`, `render_block_core/null` and the filters of the blocks inside can
- Cookies, headers and assets of a composed block follow the order of rendering, as the callback has ended before its pieces begin

### Alternatives

- Suspending the callback in the runtime while the host renders: an instance could then be entered again halfway through a call, or a second one would be needed for each level
- A second instance of the extension for each nested callback: its memory and its state would differ from the one PHP plugins share in a request
- Marks in the answer that the host replaces: text of a visitor could hold a mark

### Tests

- `reference/plugins/compose-golden.sh` over a block that lists published, draft, private and protected posts, one inside another and the filters; `compose/tests.rs` for the bounds and the check of each post

## Amendment: a check that did not run refuses (2026-12-27)

Status: Accepted, 2026-12-27. It changes "What a sensitive hook answers" of the amendment above, and what the first decision says of a filter's value after a fault where that value decides a check.

### Context

- A callback that faulted left its hook's value as core had it. For a hook that decides, that is core's yes: a visitor who makes an extension's check trap, run out of its time or refuse to take what was sent got past the check
- Since a visitor's faults no longer disable an extension, such a request can be sent again and again

### Decision

- The runtime tells three outcomes of a callback apart: it answered; it answered nothing, which holds an error of its own; it did not run to its end. The last is a trap, a timeout, a memory fault or a stall, arguments that do not cross or are larger than the extension's room, an answer that does not decode, a call nested too deep, and each callback due after one of these ended the extension's part of the request
- The outcomes of the last kind are counted for each hook of a request. Whoever fires a hook that decides asks whether the count moved while it ran (`hooks::checked`), in place of a rule for each hook
- Where it moved, the registration, the lost password request, the comment, the upload, the REST request or the REST save is refused as WordPress refuses one, before the first write; a post asks for its password; a new comment waits for moderation, unless it is spam or trash; an option keeps its value and a missing one is not added; a Customizer value is not valid
- The refusal says that the check could not be made and nothing of the extension. The log names it, at most once in 60 seconds for each extension in visitors' requests, as their faults are
- A hook that decides and that the host cannot give a callback is a check that cannot run: the REST API's `rest_authentication_errors`, `rest_endpoints`, `rest_pre_dispatch`, `rest_request_before_callbacks` and `rest_dispatch_request` refuse every request, `rest_pre_insert_{$name}` and `rest_preprocess_comment` their saves, `registration_errors` and `lostpassword_user_data` their forms, for as long as the extension is active. `pre_update_option` and `pre_update_option_{$option}` are served since 2027-01-01: a callback that does not run to its end on one keeps the value of an option it is told of, one it may read

### What is no failure

- An extension that is not active, was disabled before the request, or removed its callback; a hook that is not granted, or that an update added and nobody approved yet
- A callback of an extension that is running already, which is never entered twice

### What stays open

- The sign in: `authenticate`, `wp_authenticate_user`, `wp_login_failed` and `login_errors` leave core's decision as it was. Nobody is signed in on the login screen, so refusing would lock the administrator out
- The capabilities (`map_meta_cap`), which every hs-admin screen asks, for the same reason
- hs-admin's screens and the deactivation of an extension ask none of the hooks above, so a failing extension can always be turned off there. The block editor needs the REST API and is closed with it

### The cost of it

- An extension that fails on every request closes what it checks until it is repaired or deactivated. In an administrator's requests its faults still count, and the third in ten minutes disables it, which opens the checks again
- An extension whose callback on `pre_update_option` fails keeps the options it may read as they are; one on the REST hooks above closes the REST API, whose callbacks were never called

### Alternatives

- Disabling the extension at its first failed check: a visitor would decide whether it runs
- Refusing the sign in too, with a way around for administrators: the way around would be the one to attack

### Tests

- `admin/saves/plugins/tests/unrun.rs` over HTTP with the test extension, whose `ext_hooks` puts a callback that traps, spins or errs on any hook; `a_callback_that_did_not_run_is_counted` and `a_visitor_s_requests_do_not_flood_the_log` over the runtime; and one test beside each place that asks

## Amendment (accepted 2026-12-30): what a user holds, and the login message (2026-12-28)

`user_has_cap` was on the list of sensitive hooks and no code fired it. `login_message` was not fired either.

### Decision

- **`user_has_cap` decides the extension's own capabilities, as `map_meta_cap` does.** `User::has_cap()` fires it with `$allcaps`, `$caps`, `$args` and `$user` after core's callbacks at 1. A callback runs only where the check asks for a capability under its `[roles] capabilities` that is not WordPress's, and only those entries of its answer are taken. The ceiling is the one of `roles::add_cap`: the extension can already give its own capabilities to any role, so the filter gives nothing it could not store
- **A role's name is not a capability of its own.** The checks that install and delete plugins from hs-admin ask for `administrator` beside `install_plugins`. A manifest that names `administrator`, or a prefix that covers it, no longer owns it, for `user_has_cap`, `auth::map_meta_cap` and `roles::add_cap` alike
- **A callback that did not run refuses**, unlike `map_meta_cap`'s: only the extension's own capabilities are asked of it, so the screens that repair and deactivate it stay open. A callback that asks for its own capability is entered again in a further instance, three deep, then refused
- **Not for a visitor.** A visitor holds nothing, so an answer could only raise one. WordPress runs the filter for user 0 too
- **Cost.** `decides_caps` looks at the names a check asks for before `$allcaps` is copied: with no extension on the hook, or for core's capabilities, a check does no more than before
- **`login_message` is sensitive, made so with SDK 0.10**, as `login_head` is: its answer is printed on the login screen as it is, where a script would read the password. The older manifests' rule applies

### Consequences

- A plugin that takes a core capability away through `user_has_cap` (read only modes, "admins may not install") has no effect here. Serving that would let a plugin lock the administrator out, and needs a decision of its own
- An extension given `user_has_cap` learns the roles and capabilities of the users its own capabilities are checked for

### Alternatives

- Firing it for every check and dropping what it may not change: hundreds of calls a page for no effect
- Leaving core's answer after a fault: a user the plugin meant to refuse would hold the capability

### Tests

- `reference/user-hooks/golden.sh` records PHP's arguments and answers; `caps/tests.rs`, `request/tests.rs`, `told/tests.rs`, and `user_hooks.rs` and `unrun.rs` over HTTP with the test extension

## Amendment: a plugin whose start fails (2026-12-29)

Status: Accepted (2026-12-30).

### Context

- The 2026-12-27 amendment ("a check that did not run refuses") closes what a deciding hook checks when an attached callback fails to run to its end
- When an active plugin's `init` traps, runs out of time or memory, stalls or returns an error in a request, it attaches no hooks at all. Its checks were therefore absent and the request passed as if the plugin were not installed, so a visitor who could trigger an `init` failure avoided every check

### Decision

- **Remember deciding hooks across requests.** For each active plugin and installed version (`Version`, which changes on update, activation or a change in `grants.txt`), the runtime remembers the deciding hooks the plugin attached when it started well (omitting `rest_prepare_user` without `[users] profiles`). If a later good start of the same version attaches additional deciding hooks, the remembered set grows by union and never shrinks, so a visitor's request cannot make the host remember fewer hooks. Updating, activating or changing a plugin's permissions starts the remembered set anew
- **Fallback before the first good start.** If an active plugin's `init` fails before it has ever started well for its current version, its remembered deciding hooks are the sensitive deciding hooks its manifest was granted (excluding sign in hooks and `map_meta_cap`). Nothing is ever taken from the failed run
- **Count remembered hooks as unrun.** A failed start carries its remembered deciding hooks into the request's `Extensions`. `Request::attached` reports them as attached, every hook dispatch and `uncrossed` count them in `Request::unrun` (`user_has_cap` only when the check asks for a capability the plugin owns), and `decides_caps` sees `user_has_cap` for the plugin's own capabilities. Callers using `hooks::checked` then refuse what each hook decides in the exact same way as an attached callback that did not run
- **Record `init` faults for the Plugins screen.** A trap, timeout or memory fault in `init` is recorded under hook `"init"` in `faults.txt` when the requester holds `activate_plugins` (disabling on the third fault in ten minutes, while still refusing the failing request) or in `visitor-faults.txt` otherwise (rate limited and never disabling). The Plugins screen shows the failure as before
- **Stay open where needed.** Sign in hooks (`authenticate`, `wp_authenticate_user`, `wp_login_failed`, `login_errors`) and `map_meta_cap` are never included in remembered deciding hooks, so a plugin whose start fails never locks an administrator out. Requests that reach none of the remembered deciding hooks are served as before. Inactive or previously disabled plugins are not asked

### Tests

- `crates/hyscribe-ext/guest` adds the `start:<trap|spin|grow|err|only>[:<hook>,...]` state; `crates/hyscribe-ext/src/request/tests.rs` tests every dispatch path and `user_has_cap` with a failed start; `crates/hyscribe-ext/src/runtime/tests.rs` tests deciding-hook selection, before-first-start grants, monotonicity across requests, resets on update/activation/permission change, fault recording and inactive plugins; `crates/hyscribe-http/src/admin/saves/plugins/tests/unrun.rs` tests refused forms, comments, REST and Plugins screen display over HTTP with sign in open

## Amendment (accepted 2026-12-30): longer calls for checked requests (2026-12-29)

A form submission can take more time than a page view. Raising the limit for the whole hook would give every visit that time, even before the plugin checked the request.

### Decision

- A plugin of SDK 0.10 or later may name handlers under `[hooks] long_calls`. Each `hooks.long_calls:<name>` needs separate approval and must be optional. It grants time only. The hook or REST namespace still needs its own grant, and all permission and capability checks still apply.
- The front controller identifies a form by an exact string in `$_POST` on `wp_loaded`, `parse_request`, `wp` or `template_redirect`. The Ajax dispatcher identifies the exact `wp_ajax_*` action it selected. Only action callbacks on that dispatch qualify. Page views, Customizer previews, filters, `init`, blocks, shortcodes and hooks fired by a guest keep their usual limits.
- A direct REST request qualifies only for the main callback of the literal registered route, after its permission callback admits the request. Validation, sanitization, permission checks, batches, embeds and preloads get no extra time.
- The plugin must have verified a nonce sent as a top-level string in `$_REQUEST` for the current user in this request. Either nonce tick counts, including for a visitor. A direct REST handler can also use the API's successful `wp_rest` or own-namespace nonce check. A client key alone does not qualify.
- The ordinary call budget applies until the check passes, with a ceiling of 500 ms of elapsed time. A checked callback can use up to 2 seconds in all, measured from entry, including host waits and time before the check, at most once per plugin in a request; later callbacks of that plugin in the same request keep the ordinary budget. The extension's remaining request budget, memory limit and individual statement limits still apply, and image edits and `ALTER TABLE` of its own tables take the smaller of their own limit and the time left. A check cannot revive an expired call.
- The site's host admits four longer calls at once, at most one per client IP address across plugins. IPv4 and its IPv4-mapped IPv6 form share a place. Without a usable address or an available place the callback goes on as an ordinary call from there. A callback gives its place back on return, error, trap or timeout, even if its instance is reused.
- The host checks the deadline before sending a database commit, rolling back on the server if it passed. Statements, `ALTER TABLE` and open transactions end on the server before the outer wait drops them. Once sent, a commit runs to its answer even if the deadline passes; after a successful commit past the deadline, a longer call gets 100 ms once to finish, with no further write or HTTP request allowed. A callback that returned its answer keeps it.
