# Writing a HyScribe plugin in Ruby

This guide builds one complete plugin, `hyscribe-hello-ruby`, from an empty folder to an installed, activated and tested extension, written in Ruby. It has a content filter, a shortcode, a `wp_head` action, an option, a settings page, REST routes and a small table of its own. The last section builds a minimal classic theme in Ruby. Every command and every output below comes from a real run: the plugin was built with ruby.wasm's libruby, packaged, installed into a HyScribe built from this repository (0.2.5 plus 31 later commits, SDK 0.8) over the default install fixture, activated, and each feature was checked over HTTP. The full source is in the [appendices](#appendix-a-the-full-source-of-hyscribe-hello-ruby).

You should know how WordPress plugins work and some Ruby. There is no Ruby SDK in this repository. The plugin author writes `plugin.rb` and a manifest and runs one build script; underneath, a small runtime folder that every Ruby plugin copies unchanged (a C bridge of about 570 lines, a Ruby prelude of about 350 lines and the WASI stubs) links the Ruby interpreter into the component. Other guides are listed in [Writing extensions](../README.md). The Rust guide, [Writing a plugin in Rust](../rust/plugins.md), has the SDK's own wrappers and test host, and its sections on the manifest, grants, limits and signing apply to Ruby unchanged. This guide points to them instead of repeating them.

## What works today

- Status: experimental. Everything listed in [section 13](#13-install-activate-and-check) works, but the runtime is new, and after each start the server answers only once it has compiled the 6 to 7 MiB component, about 8 seconds
- Pre-initialize for real use: `PREINIT=1 ./build.sh` starts Ruby and runs `plugin.rb` at build time and keeps the snapshot (section 11). A request then costs about 1.3 ms more than core's own route instead of about 15 ms (section 13)
- A Ruby plugin is a first class citizen of the host: the `.hyx` is installed, approved, activated and run exactly as a Rust one is, with the same grants, limits and fault handling. It runs within the default limits (16 MiB of memory, 50 ms a call)
- The host links no WASI. ruby.wasm's interpreter is built for WASI, so the WASI functions it calls are defined inside the module as stubs: no files, no network, no environment, output dropped. [Section 4](#4-keeping-wasi-out) shows how, and what it costs
- Ruby's core classes work (String, Hash, Array, Integer, Struct, Regexp, blocks, exceptions). The standard library does not: there is no filesystem, so `require` finds nothing, and the minimal build has no C extensions (no `json`, no `strscan`). The prelude brings its own small JSON reader and writer
- The example uses every kind of call a typical plugin needs: hooks, shortcodes, options, the settings API, REST routes, `dbDelta()`, prepared statements and the lifecycle exports. The bridge exposes those calls; the rest of `sdk.wit` (meta, transients, mail, cron and so on) is reached the same way but is not wired in the sample
- Limit of the host as of v0.2.5, lifted since v0.2.6: a settings page whose form saves through `options.php` answers "The hello_settings options page is not in the allowed options list." The example therefore also saves its option through a REST route, as the Rust and C guides do on the same build

## 1. Prerequisites

- [ruby.wasm](https://github.com/ruby/ruby.wasm) 2.7.2, the release archive `ruby-3.4-wasm32-unknown-wasip1-minimal.tar.gz`: Ruby 3.4.1 built for `wasm32-wasip1`, with `libruby-static.a` and the headers. Only the library and headers are used, not `rbwasm` or the prebuilt `ruby.wasm` module
- [wasi-sdk](https://github.com/WebAssembly/wasi-sdk) 34.0, a clang with the WASI sysroot, which compiles the bridge and links everything
- [binaryen](https://github.com/WebAssembly/binaryen) version_134.a, for `wasm-opt --asyncify`, which Ruby on WebAssembly needs (section 5)
- [wit-bindgen](https://github.com/bytecodealliance/wit-bindgen) 0.64.0, which writes the C bindings from the WIT file
- [wasm-tools](https://github.com/bytecodealliance/wasm-tools) 1.264.0, which turns the core module into a component
- For pre-initializing (section 11, recommended): Rust 1.85 or later (the guide used 1.99.1) to build the small `preinit` tool on [wasmtime-wizer](https://crates.io/crates/wasmtime-wizer) 50.0.4 once
- `zip` to package the `.hyx`, and optionally a native Ruby 3.4 (or Docker with the `ruby:3.4.1-slim` image) for the tests of section 12
- A HyScribe to try the plugin on: a [release archive](https://github.com/hyscaler/HyScribe/releases), or a checkout built with `cargo build --release -p hyscribe`. Its default install needs a MariaDB or MySQL database, see [docs/operators/install.md](../../operators/install.md)
- The SDK's WIT file, [crates/hyscribe-ext/wit/sdk.wit](../../../crates/hyscribe-ext/wit/sdk.wit), copied into your project. It is Apache-2.0 OR MIT, so a plugin of any license can use it

The tools are single archives for Linux on x86-64. Download each into a folder of its own, check the digest, and unpack. ruby.wasm publishes no digests; binaryen publishes a `.sha256` file beside its archive, which matched. These are the digests of the archives this guide was run with:

```
9009bcb387a3381bec8900c08fc438d2e2d93b8569a9426067a9d503b2298bcd  ruby-3.4-wasm32-unknown-wasip1-minimal.tar.gz
b761e3a0721dbae9c09a0059e5fdb2bf917d1b4a8a7b430fb3b5aafb0984b2c4  wasi-sdk-34.0-x86_64-linux.tar.gz
1d36402f83ccef82f7d53ed5cc4a1f55b73b4e9e141e469397cdcdc33d46f6dd  binaryen-version_134.a-x86_64-linux.tar.gz
ae58fb92f6ceecff1d602105f18ef6e7c4f2f9f4e27125467057e8b9fe6c22d4  wit-bindgen-0.64.0-x86_64-linux.tar.gz
cd8f0476b2cf39b5ea938b1617cfd26b288323049ba623db111b49da718fd4a1  wasm-tools-1.264.0-x86_64-linux.tar.gz
```

```sh
base=https://github.com
curl -LO $base/ruby/ruby.wasm/releases/download/2.7.2/ruby-3.4-wasm32-unknown-wasip1-minimal.tar.gz
curl -LO $base/WebAssembly/wasi-sdk/releases/download/wasi-sdk-34/wasi-sdk-34.0-x86_64-linux.tar.gz
curl -LO $base/WebAssembly/binaryen/releases/download/version_134.a/binaryen-version_134.a-x86_64-linux.tar.gz
curl -LO $base/bytecodealliance/wit-bindgen/releases/download/v0.64.0/wit-bindgen-0.64.0-x86_64-linux.tar.gz
curl -LO $base/bytecodealliance/wasm-tools/releases/download/v1.264.0/wasm-tools-1.264.0-x86_64-linux.tar.gz
for f in *.tar.gz; do d=tools/${f%.tar.gz}; mkdir -p "$d"; tar xf "$f" -C "$d" --strip-components=1; done

export RUBY_WASM=$PWD/tools/ruby-3.4-wasm32-unknown-wasip1-minimal
export WASI_SDK=$PWD/tools/wasi-sdk-34.0-x86_64-linux
export BINARYEN=$PWD/tools/binaryen-version_134.a-x86_64-linux
export PATH=$PWD/tools/wit-bindgen-0.64.0-x86_64-linux:$PWD/tools/wasm-tools-1.264.0-x86_64-linux:$PATH
```

The commands in the rest of the guide assume these three variables are set and the two tools are on `PATH`. The `minimal` profile is enough: the `full` profile adds C extensions linked in, but their Ruby halves (`json/common.rb` and the like) need a filesystem the component does not have.

## 2. How a Ruby plugin becomes a component

`build.sh` in [section 11](#11-build-and-package) runs four steps, five with `PREINIT=1`:

```
sdk.wit  --wit-bindgen c-->  plugin.c, plugin.h, plugin_component_type.o
hyscribe.c (#embed prelude.rb, plugin.rb) + plugin.c + wasi_stubs.c + libruby-static.a
         --clang (wasm32-wasip1)-->  linked.wasm
linked.wasm  --wasm-opt --asyncify-->  core.wasm
core.wasm  --preinit (PREINIT=1 only)-->  core.wasm with Ruby started
core.wasm  --wasm-tools component new-->  extension.wasm   (a component)
```

- The plugin's Ruby is not compiled. `hyscribe.c` embeds `prelude.rb` and `plugin.rb` as text with C23's `#embed`, and Ruby parses them when an instance starts
- `hyscribe.c` is the bridge. It defines the six exports of the `guest` interface (`init`, `activate`, `deactivate`, `invoke`, `upgrade`, `uninstall`), starts Ruby on the first of them in an instance, and defines a Ruby module, `HyScribe::Native`, whose functions call the SDK's imports. `prelude.rb` puts WordPress's names on those functions (`add_filter`, `get_option`, `register_rest_route` and so on)
- The target is `wasm32-wasip1`, linked with `-nostartfiles -Wl,--no-entry`: no `main`, no `_start`. `wasm-tools component new` makes the component with the imports the bindings declare and nothing else, and stops with `module requires an import interface named wasi_snapshot_preview1` if anything still imports WASI
- `wasm-opt --asyncify` rewrites the module so Ruby can unwind and rewind the WebAssembly stack, which is how ruby.wasm implements `setjmp`, exceptions and the garbage collector's stack scan
- With `PREINIT=1`, `preinit` runs the module's `wizer-initialize` export once at build time, which starts Ruby and runs the prelude and `plugin.rb`, and writes the module back with that memory as its starting state

## 3. Project layout

```
hyscribe-hello-ruby/
  hyscribe.ext.toml        the manifest
  plugin.rb                the plugin: all the author writes
  LICENSE
  build.sh                 builds and packages the .hyx
  wit/sdk.wit              a copy of crates/hyscribe-ext/wit/sdk.wit
  runtime/hyscribe.c       the bridge (same for every Ruby plugin)
  runtime/prelude.rb       the Ruby API (same for every Ruby plugin)
  runtime/wasi_stubs.c     WASI inside the module (same for every Ruby plugin)
  runtime/NOTICE           the licences of what the component links (section 16)
  preinit/Cargo.toml       the build-time pre-initializer (same for every Ruby plugin)
  preinit/src/main.rs
  test/plugin_test.rb      native tests with a fake host
```

The bindings are generated by `build.sh` into a temporary folder every time and are not kept in the project. Copy `runtime/`, `preinit/`, `wit/` and `build.sh` into a new plugin and write its `plugin.rb` and manifest. `preinit` is a tool for the build machine: build it once and put it on `PATH` (section 11); nothing of it goes into the package.

## 4. Keeping WASI out

ruby.wasm's `libruby-static.a` is built against wasi-libc, and an interpreter calls what a program on an operating system calls: the clock, random bytes for its hash seed, `fstat` on its standard streams, `mmap` for memory. Linked as it is, the module imports about thirty `wasi_snapshot_preview1` functions, and the host refuses any component that imports `wasi:*`. Three ways exist, as for every language:

| Way | For Ruby |
| --- | --- |
| A WASI virtualizer (`wasi-virt`) composed over the component | Not used. It works on a component that imports `wasi:*` interfaces, and the Ruby module is a core module first; the stubs are smaller and visible |
| A toolchain mode that imports nothing | Not available: libruby needs the libc's file, clock and memory functions |
| The WASI functions defined inside the module | **Used.** `runtime/wasi_stubs.c` defines each `__imported_wasi_snapshot_preview1_<name>` wasi-libc calls, so the linker binds the libc's calls to them and imports nothing |

What the stubs answer:

- Files and sockets: every path is refused (`ENOTCAPABLE`), every descriptor but 0 to 2 is bad. Standard input reads nothing; standard output and error accept and drop what is written, so `puts` and `warn` go nowhere
- The wall clock is the host's (`clock::time()` through the SDK); the monotonic clock is a counter
- `random_get` is a xorshift generator seeded from the clock. **It is not cryptographically secure.** Ruby uses it for its hash seed and for `Random`; do not make secrets with Ruby's `Random` or `SecureRandom` in a plugin. In a pre-initialized build it is worse: there is no clock at build time (the stub reads 0), the generator's state is in the snapshot and is never seeded again, so every instance on every site that runs the package starts with the same hash seed and the same generator, and `rand` answers the same numbers in every request. Ask the host instead: `wp(:wp_rand, 0, 1000)` and `wp(:wp_generate_password, 20, false)` are answered by the host (`context::get`)
- `proc_exit` traps, which the host counts as a fault

One more thing had to be replaced. wasi-libc's emulated `mmap` in wasi-sdk 34 refuses the `MAP_STACK` flag Ruby's fiber pool passes, and Ruby stopped at start with `TypeError: wrong argument type false (expected Class)` (the `FiberError` it wanted to raise did not exist yet). The stubs file therefore defines `mmap`, `munmap`, `mprotect` and `madvise` itself, from `aligned_alloc`, and the build no longer links `-lwasi-emulated-mman`. Ruby unmaps the unaligned ends of a heap mapping; those parts stay allocated until the instance ends, which is at the end of the request.

`build.sh` checks the result: `wasm-tools component wit extension.wasm` lists only `hyscribe:sdk/...` imports, and the build fails if a `wasi:` line appears:

```
import hyscribe:sdk/types@0.9.0;
import hyscribe:sdk/hooks@0.9.0;
import hyscribe:sdk/options@0.9.0;
import hyscribe:sdk/rest@0.9.0;
import hyscribe:sdk/shortcodes@0.9.0;
import hyscribe:sdk/auth@0.9.0;
import hyscribe:sdk/admin@0.9.0;
import hyscribe:sdk/clock@0.9.0;
import hyscribe:sdk/context@0.9.0;
import hyscribe:sdk/db@0.9.0;
export hyscribe:sdk/guest@0.9.0;
```

## 5. The runtime

You do not edit the runtime, but knowing what it does explains the costs and the errors.

### Starting Ruby

A fresh instance serves each request and is dropped at its end, as for every language. The first export called in an instance starts Ruby: `ruby_sysinit`, `ruby_setup`, then `rb_call_builtin_inits()`, which loads the core methods Ruby 3.4 writes in Ruby (`Kernel#loop`, `Integer#times` and others; without it they fail with an unreadable symbol name), then the prelude, then `plugin.rb`. Every later callback in the same request reuses that interpreter. Nothing survives the request: keep state in options, transients or your own table.

`plugin.rb` runs in every instance, so its `add_filter`, `add_shortcode` and other registrations run every time. They reach the host only during `init`, when the package loads; in an instance that serves a request they only number the blocks again, in the same order, so the numbers the host hands back to `invoke` find the same blocks. Keep `plugin.rb`'s top level deterministic: no registration that depends on an option or the time.

### Pre-initialized

Built with `PREINIT=1`, the bridge also exports `wizer-initialize`, and the build calls it: Ruby starts and runs the prelude and `plugin.rb` there, with no host behind it (the tool links every SDK import as a trap and caps memory at 16 MiB, as the host caps an instance). The module is written back with that memory as its starting state, so an instance starts with Ruby running and every block already numbered, and a request goes straight to its callback.

- The prelude keeps each registration `plugin.rb` made at build time. When the host calls `init` at load, the bridge hands those to the host (`HyScribe.__replay`) instead of starting Ruby again
- `plugin.rb`'s top level may not call the host: there is none at build time. A `get_option` or `wp(...)` at the top level stops the build with `unknown import: hyscribe:sdk/options@0.9.0::get has not been defined`, which is the build failing, not the site. Calls inside blocks are made at request time, as before
- What the top level computes is frozen into the package: constants, and the random state of section 4

### Asyncify and the entry loop

Ruby on WebAssembly has no native `setjmp`, and its garbage collector cannot read the WebAssembly stack. ruby.wasm solves both with Binaryen's Asyncify: a `raise` or a stack scan unwinds the stack into memory, and `rb_wasm_rt_start` catches the unwind and rewinds. Every export therefore enters Ruby through `rb_wasm_rt_start(entry, 0, NULL)`, as ruby.wasm's own `main` does, and every Ruby call inside is wrapped in `rb_protect`, so an exception becomes the export's error string. `--pass-arg=asyncify-ignore-imports` tells Asyncify that the host's functions never unwind, which keeps the rewrite small and correct.

### Values

The SDK's `value` crosses as follows:

| SDK value | Ruby |
| --- | --- |
| `null` | `nil` |
| `boolean` | `true`, `false` |
| `int` | `Integer` |
| `float` | `Float` |
| `text` | `String` (UTF-8) |
| `json` (arrays and objects) | a `Hash` or an `Array`, decoded by the prelude before your block sees it |

What a block answers goes back the same way: a `Hash` or an `Array` is sent as JSON, a `Symbol` as text, `rest_response(...)` as a REST response. The host's `sdk-error` becomes a `HyScribe::Error` with the kind in its message (`denied: the_content is not in the manifest`).

## 6. The Ruby API

`runtime/prelude.rb` defines these at the top level, under WordPress's names:

| Ruby | WordPress |
| --- | --- |
| `add_filter(hook, priority = 10, accepted_args = 1) { \|value, ...\| ... }` | `add_filter()`; the block's answer is the filtered value |
| `add_action(hook, priority = 10, accepted_args = 0) { ... }` | `add_action()`; for an action that prints (`wp_head`, `wp_footer`), the string the block answers is printed |
| `add_shortcode(tag) { \|atts, content, tag\| ... }` | `add_shortcode()`; `atts` is a `Hash`, empty when the tag has none |
| `get_option(name, default = false)`, `update_option(name, value)`, `delete_option(name)` | the same |
| `conditional(:is_singular)`, `conditional(:is_page, 2)` | a conditional tag; `false` where the host cannot answer one, as during a REST request |
| `current_user_can(capability)`, `current_time(kind, gmt = false)` | the same |
| `wp(:function, *args)` | any other function the host answers through `context::get`, such as `wp(:wp_strip_all_tags, text, true)` |
| `esc_html(text)`, `esc_attr(text)` | escape `& < > " '` always (see below) |
| `register_rest_route(ns, route, methods:, permission:, args:) { \|request\| ... }` | `register_rest_route()`; `request` is a `Hash` with `"params"` and the rest of the request |
| `rest_response(data, status = 200)`, `rest_error(code, message, status = 400)` | `new WP_REST_Response`, `new WP_Error` |
| `add_options_page`, `register_setting`, `add_settings_section`, `add_settings_field`, `settings_fields`, `do_settings_sections` | the Settings API, as in PHP |
| `DB.prefix`, `DB.charset_collate`, `DB.delta(sql)`, `DB.query(sql, *values)`, `DB.drop_table(name)` | `$wpdb->prefix`, `get_charset_collate()`, `dbDelta()`, `$wpdb->prepare()` then run, and dropping an own table |
| `on_activate`, `on_deactivate`, `on_upgrade { \|previous\| }`, `on_uninstall` | the activation, deactivation, upgrade and uninstall hooks |

`esc_html` always escapes an ampersand. WordPress's `esc_html()` keeps an existing entity such as `&amp;`; for text that already holds entities the two differ. When you need the exact function, call the host's: `wp(:esc_html, text)`.

## 7. The manifest

`hyscribe.ext.toml` sits at the top of the package. It is the same format as for any language, read strictly:

```toml
[extension]
kind = "plugin"
id = "hyscribe-hello-ruby"
version = "0.1.0"
sdk = "0.9"
replaces = "hyscribe-hello-ruby/hyscribe-hello-ruby.php"
replaces_versions = ">=0.1"
compatibility = "full"
license = "AGPL-3.0-or-later"
name = "HyScribe Hello (Ruby)"
description = "A small example plugin in Ruby: a content filter, a shortcode, a settings page, REST routes and a table."
author = "Example Author"
author_uri = "https://example.com/"
plugin_uri = "https://example.com/hyscribe-hello-ruby/"

[capabilities]
options = ["hello_greeting"]

[hooks]
actions = ["wp_head"]
filters = ["the_content"]
shortcodes = ["hello"]

[rest]
namespaces = ["hello/v1"]

[database]
own = ["hello_log"]
```

Every key, table and grant is described in section 3 of the [Rust guide](../rust/plugins.md#3-the-manifest) and in [docs/EXTENSIONS.md](../../EXTENSIONS.md#manifest). No `[limits]` table is needed: the plugin was run with the defaults (16 MiB, `call_ms` 50, `request_ms` 250). A plugin that does more work per call can raise them, up to 64 MiB, 500 ms and 2000 ms.

## 8. Hooks and a shortcode

```ruby
add_filter("the_content", 20) do |content|
  next content unless conditional(:is_singular)
  %(#{content}<p class="hello-note">#{esc_html(greeting)}</p>)
end

add_action("wp_head") do
  %(<meta name="hello-plugin" content="0.1.0">\n)
end

# [hello name="World"]
add_shortcode("hello") do |atts|
  %(<span class="hello-shortcode">Hello, #{esc_html(atts.fetch("name", "World"))}!</span>)
end
```

- A filter's block answers the new value. Use `next value` to leave early, not `return`, which would leave the method that registered the block
- The host calls `the_content` in REST requests too, where no page is being rendered. There `conditional` answers `false`, so the filter changes nothing
- A block takes the arguments it names: `|content|` gets the first, `||` none. `accepted_args` tells the host how many to send, as in PHP

### Page context on `template_redirect`

The page context answers on `template_redirect` as well, before any template renders, and in a REST request, over the request's main query as PHP answers there. On `template_redirect` the conditional tags (`is_embed()`, `is_singular()`, `is_404()` and the rest), the request URI, the locale and `is_user_logged_in()` are what PHP's are at that point, `get_the_ID()` is the main query's first post and `in_the_loop()` is false. In a REST request, which PHP serves before its main query runs, the conditional tags are false and `get_the_ID()` is the post being prepared. What is enqueued on `template_redirect` prints on the page that follows; nothing prints there itself, and a database read that fails there fails its call, not the request. The hook goes in the manifest's `[hooks] actions`. Not wrapped as a call of its own: `conditional(:is_embed)` and `conditional(:is_user_logged_in)` ask the host as they do in a filter, and `wp(:REQUEST_URI)` and `wp(:get_locale)` reach `context::get`. Ending the request from the hook (`rewrite::respond`) is not in the bridge yet; bind it as the cron note in section 9 binds `cron`.

## 9. Options and a settings page

```ruby
def greeting
  saved = get_option(OPTION, "")
  saved.to_s.empty? ? DEFAULT_GREETING : saved.to_s
end

add_options_page("HyScribe Hello (Ruby)", "HyScribe Hello (Ruby)", "manage_options", PAGE) do
  <<~HTML.delete("\n")
    <div class="wrap"><h1>HyScribe Hello (Ruby)</h1><form method="post" action="options.php">
    #{settings_fields(GROUP)}#{do_settings_sections(PAGE)}
    <p class="submit"><input type="submit" name="submit" id="submit" class="button button-primary" value="Save Changes"  /></p></form></div>
  HTML
end

register_setting(GROUP, OPTION, { "type" => "string" }) { |raw| clean_greeting(raw) }

add_settings_section("hello_main", "Greeting", PAGE) do
  "<p>The note added below every post.</p>"
end

add_settings_field(OPTION, "Greeting", PAGE, "hello_main", { "label_for" => OPTION }) do
  %(<input type="text" class="regular-text" id="#{OPTION}" name="#{OPTION}" value="#{esc_attr(greeting)}">)
end
```

- `settings_fields` answers the host's hidden fields with the group's nonce, and `do_settings_sections` the host's markup with this plugin's own section and field blocks run in place, as PHP's functions print them
- The block given to `register_setting` is the `sanitize_callback`
- The form renders under Settings with the saved value, escaped. Saving it through `options.php` answers the error of [What works today](#what-works-today) on this build, which is the host's limit and not Ruby's; the REST route of the next section saves the same option

### Options in `init` and cron

Not wrapped yet. The prelude has no cron call, and the bridge (`hyscribe.c`) binds only the interfaces its imports list in section 4 shows. `cron` in `sdk.wit` has three functions: `schedule(timestamp, recurrence, hook, args)` (`wp_schedule_event()`, or `wp_schedule_single_event()` without a recurrence), `unschedule(hook, args)` (`wp_clear_scheduled_hook()`, answering the number of events removed) and `next(hook, args)` (`wp_next_scheduled()`). To use it, add the `cron` import to the bridge beside the others, bind the three functions as methods of `HyScribe::Native` the way `option_get` is bound, and define `schedule_event`, `clear_scheduled_hook` and `next_scheduled` over them in `prelude.rb` as `get_option` is. The hook must be in the manifest's `[hooks] actions` and must not be a core hook. The service's cron then fires each due event of that hook to the callback registered for it, in an action with no user, with the event's arguments, and counts the run against the extension's limits. A recurrence is one `wp_get_schedules()` knows (`hourly`, `twicedaily`, `daily`, `weekly`), the timestamp is in seconds, and a duplicate single event is left out without an error, as in PHP. The events are WordPress's own `cron` option, so switching back to PHP finds them.

`get_option` is also served in `init`, where the host loads the package again once an option read there changes. In a pre-initialized build `plugin.rb`'s top level runs with no host (section 5), so it cannot read an option, and the registrations it makes are replayed as they were numbered at build time. This guide did not try an option read in a plain build's `init`.

## 10. REST routes, a table and the lifecycle

### Routes

```ruby
everyone = ->(_request) { true }
managers = ->(_request) { current_user_can("manage_options") }
required = ->(name) { { name => { "type" => "string", "required" => true } } }

register_rest_route("hello/v1", "/greeting", permission: everyone) do
  { "greeting" => greeting }
end

register_rest_route("hello/v1", "/greeting", methods: "POST", permission: managers, args: required.("greeting")) do |request|
  clean = clean_greeting(request["params"]["greeting"])
  update_option(OPTION, clean)
  { "greeting" => clean }
end
```

- `permission:` is required, as WordPress warns without one. It is a block like any other and answers `true`, `false` or a `rest_error`
- A block's plain answer is the response's data with status 200; `rest_response(data, 201)` sets the status, `rest_error(code, message, status)` answers an error
- `args:` is the route's argument schema. The host checks `required` before the block runs (`rest_missing_callback_param`)
- On a site with plain permalinks, call a route as `/index.php?rest_route=/hello/v1/greeting`

### The table

An extension keeps its own tables through the SDK's `db` interface, checked on the host against `[database]` (ADR 0025). `DB.delta` is the port of `dbDelta()`, which wants each field on a line of its own and two spaces after `PRIMARY KEY`. `DB.query` keeps the statement and its values apart, as `$wpdb->prepare()` does: put `%s` and `%d` in the SQL and the values after it.

```ruby
register_rest_route("hello/v1", "/log", methods: "POST", permission: managers, args: required.("message")) do |request|
  message = wp(:wp_strip_all_tags, request["params"]["message"].to_s, true)[0, 200]
  next rest_error("hello_empty", "The message is empty.", 400) if message.empty?
  done = DB.query("INSERT INTO `#{DB.prefix}#{TABLE}` (`created`, `message`) VALUES (%s, %s)",
                  current_time("mysql", true), message)
  rest_response({ "id" => done.insert_id }, 201)
end

def create_table
  DB.delta(<<~SQL)
    CREATE TABLE #{DB.prefix}#{TABLE} (
      id bigint(20) unsigned NOT NULL AUTO_INCREMENT,
      created datetime NOT NULL DEFAULT '0000-00-00 00:00:00',
      message varchar(200) NOT NULL DEFAULT '',
      PRIMARY KEY  (id)
    ) #{DB.charset_collate};
  SQL
end
```

`DB.query` answers the rows as arrays of strings (or `nil` for `NULL`) and `to_a` as hashes by column name. A failed statement raises `HyScribe::Error` with the server's error. Ruby's `[0, 200]` cuts characters, not bytes, so a cut never splits a UTF-8 character.

### The lifecycle

```ruby
on_activate { create_table }
on_upgrade { |_previous| create_table }

on_uninstall do
  delete_option(OPTION)
  DB.drop_table(TABLE)
end
```

`activate` and `upgrade` create or update the table, `uninstall` (run by `hyscribe plugin delete` unless `--keep-data`) drops it and the option. The plugin's own data is the plugin's to remove.

## 11. Build and package

`build.sh` runs the steps of section 2 and zips the result. A `.hyx` is a zip with the manifest, the component and the files at the top, nothing else, as in [section 11 of the Rust guide](../rust/plugins.md#11-build-and-package). Its full source is in [Appendix A](#appendix-a-the-full-source-of-hyscribe-hello-ruby); the core of it:

```sh
S="--target=wasm32-wasip1 --sysroot=$WASI_SDK/share/wasi-sysroot -Os"
"$WASI_SDK/bin/clang" $S $D $theme -std=c23 ... -I"$inc" -I"$inc/wasm32-wasi" -I"$work" -c "$work/hyscribe.c" -o "$work/hyscribe.o"
"$WASI_SDK/bin/clang" $S -nostartfiles -Wl,--no-entry -Wl,--stack-first -Wl,-z,stack-size=1048576 \
  "$work/hyscribe.o" "$work/bindings.o" "$work/plugin_component_type.o" "$work/wasi_stubs.o" \
  "$ruby/lib/libruby-static.a" -lwasi-emulated-signal -lwasi-emulated-getpid \
  -lwasi-emulated-process-clocks -lm -o "$work/linked.wasm"
"$BINARYEN/bin/wasm-opt" "$work/linked.wasm" --asyncify --pass-arg=asyncify-ignore-imports \
  -Os --strip-debug -o "$work/core.wasm"
preinit "$work/booting.wasm" "$work/core.wasm"     # PREINIT=1 only, on the module wasm-opt wrote
wasm-tools component new "$work/core.wasm" -o "$work/extension.wasm"
```

- The `-D_WASI_EMULATED_*` defines and the three `-lwasi-emulated-*` libraries are what ruby.wasm's own build uses (from its `rbconfig.rb`), less the `mman` one of section 4
- A 1 MiB stack is enough for the sample; ruby.wasm's own `ruby` command uses 16 MiB, which would not fit the default memory limit. How deep recursion ends with 1 MiB (a `SystemStackError` or a trap) was not tried
- `--strip-debug` keeps the component small. For a trap you cannot read, build once with `-O1 -g` in place of `-Os --strip-debug`: the host's message then names the functions of the WebAssembly backtrace
- `mktemp -d` follows `TMPDIR`; set it to a folder in memory (`/dev/shm` on Linux) to keep intermediate files off the disk. A build takes about 8 seconds, most of it in `wasm-opt`, and about 15 with `PREINIT=1`
- The package holds one licence file, so `build.sh` writes the plugin's `LICENSE` followed by `runtime/NOTICE` into it (section 16)

```
$ ./build.sh out
/path/out/hyscribe-hello-ruby-0.1.0.hyx
8e1c7d53934d9118a51164fc644861b89565def3f4c35624c61c50bee01c68a2  /path/out/hyscribe-hello-ruby-0.1.0.hyx
$ unzip -l out/hyscribe-hello-ruby-0.1.0.hyx
      684  hyscribe.ext.toml
  6529951  extension.wasm
    53728  LICENSE
```

The SHA-256 changes with every build, since the zip records file times. It is what a signature binds.

### Pre-initializing

`PREINIT=1` adds the step of [section 5](#pre-initialized): the build starts Ruby and runs `plugin.rb`, and the component starts from that state. Build the tool once, from `preinit/` ([Appendix A](#appendix-a-the-full-source-of-hyscribe-hello-ruby)), and put it on `PATH`:

```sh
cargo build --release --manifest-path preinit/Cargo.toml   # set CARGO_TARGET_DIR to a folder in memory if you like
export PATH=$PWD/preinit/target/release:$PATH
PREINIT=1 ./build.sh out
```

```
$ unzip -l out/hyscribe-hello-ruby-0.1.0.hyx
      684  hyscribe.ext.toml
  7406793  extension.wasm
    53728  LICENSE
```

- The component grows by about 0.9 MB, Ruby's started heap, and the package from 1,827,605 to 2,159,680 bytes
- Two pre-initialized builds of the same sources gave the same `extension.wasm`, byte for byte
- The tool runs the module with every SDK import a trap, so it cannot reach a site or the network; a `plugin.rb` that calls the host at its top level fails the build (section 5)
- `preinit` is the tool of the [PHP guide](../php/plugins.md), with a memory cap added. It is a build tool only: wasmtime and wasmtime-wizer are not linked into the package

## 12. Testing

There is no Ruby test host for the SDK, so there are two levels.

The plugin's Ruby is tested on a native Ruby 3.4 with a fake `HyScribe::Native`: `test/plugin_test.rb` loads `runtime/prelude.rb` and `plugin.rb` as the component does, then calls the registered blocks by their numbers as the host would, with Minitest. It checks the content filter on and off a single post, the shortcode's escaping, the greeting route's JSON, the JSON reader (escapes, surrogate pairs, cut and trailing input) and the settings sanitizer. Without a Ruby on the machine, Docker's official image works:

```
$ docker run --rm --network none -v "$PWD":/p:ro -w /p ruby:3.4.1-slim ruby test/plugin_test.rb
5 runs, 11 assertions, 0 failures, 0 errors, 0 skips
```

Keep the logic in plain methods (`clean_greeting`, `greeting`) and call the host only at the edges, and more of the plugin can be tested this way.

Everything that calls the host for real is tested against a running HyScribe, as in the next section. The JSON reader of the prelude parses what the host sends; fuzz it if you change it.

## 13. Install, activate and check

HyScribe needs a `.env` in its folder with the database and the eight keys and salts, `MODE=primary` and the site's address, as in [section 12 of the Rust guide](../rust/plugins.md#12-install-and-activate). Then:

```
$ ./hyscribe plugin install --unsigned out/hyscribe-hello-ruby-0.1.0.hyx
Installed HyScribe Hello (Ruby) 0.1.0 into plugins/hyscribe-hello-ruby/, standing in for hyscribe-hello-ruby/hyscribe-hello-ruby.php, unsigned (no signature out/hyscribe-hello-ruby-0.1.0.hyx.minisig beside it).
It asks for:
  hooks: Hooks, its actions, filters and shortcodes
  ...
Decide its permissions with `hyscribe plugin grants hyscribe-hello-ruby` or on its Permissions screen, and activate it from the Plugins screen.
```

The package is read and its component loaded once, with its grants and its `init` run, so a package whose Ruby raises at load changes nothing: the error is the Ruby exception's full message, for example `Refused("eval:201:in 'HyScribe::Native.add_hook': denied: the_content is not in the manifest (HyScribe::Error) from plugin.rb:22:in '<main>' ...")`. Signing for your own site and the registry are the same as for any language, see [the Rust guide](../rust/plugins.md#what-signing-means-for-you).

### Activate

Activation is on the Plugins screen, `/hs-admin/plugins`, as an administrator, after its permissions are decided on its Permissions screen, which activation opens, or with `./hyscribe plugin grants <id> --approve-all` (ADR 0032). Without a browser, decide them with that command, then log in at `/hs-login` and follow the Activate link, which carries a nonce:

```sh
B=http://127.0.0.1:18471
curl -s -o /dev/null -c jar -b 'hyscribe_test_cookie=WP%20Cookie%20check' \
  --data-urlencode log=admin --data-urlencode pwd=reference-only-password -d testcookie=1 "$B/hs-login"
url=$(curl -s -b jar "$B/hs-admin/plugins" | grep -o 'href="[^"]*action=activate[^"]*hyscribe-hello-ruby[^"]*"' \
  | head -1 | sed 's/href="//;s/"$//;s/&#038;/\&/g;s/&amp;/\&/g')
curl -s -o /dev/null -w '%{http_code}\n' -b jar "$B/hs-admin/$url"     # 302 to ...plugins?activate=true
```

The user and password are the default install fixture's. The administrator's REST nonce is in `wpApiSettings` on any hs-admin page: `N=$(curl -s -b jar "$B/hs-admin/" | grep -o '"nonce":"[0-9a-f]*"' | head -1 | cut -d'"' -f4)`.

Installing a new version whose manifest differs (here, a changed `[limits]`) left the plugin listed as active but not loaded, with nothing in the log, until it was deactivated and activated again, which approves the new manifest. Reactivate after such an update.

### What was checked

With a post containing `[hello name="Ada <b>"] and [hello]` on a default install, for the plain build and again for the pre-initialized one (the same results):

| Feature | Result |
| --- | --- |
| `the_content` filter | `<p class="hello-note">Hello from HyScribe</p>` after a single post's content, and not on the home page's list of posts |
| Shortcode | `<span class="hello-shortcode">Hello, Ada &lt;b&gt;!</span>` and `<span class="hello-shortcode">Hello, World!</span>` |
| `wp_head` action | `<meta name="hello-plugin" content="0.1.0">` in the head |
| `GET /hello/v1/greeting` as a visitor | `{"greeting":"Hello from HyScribe"}` |
| `POST /hello/v1/greeting` as the administrator, with the `X-WP-Nonce`, body `{"greeting":"Hi <i>& bye"}` | 200 `{"greeting":"Hi i& bye"}`: the sanitizer took the angle brackets out, and the post's note became `Hi i&amp; bye`. As a visitor 401 `rest_forbidden` |
| `POST /hello/v1/log` with `{"message":"first <b>entry</b> ünï"}` | 201 `{"id":1}`; `{"message":"<b></b>"}` 400 `hello_empty`; a missing message 400 `rest_missing_callback_param` |
| `GET /hello/v1/log` as the administrator | `[{"id":1,"created":"2026-12-11 10:25:03","message":"first entry \u00fcn\u00ef"}]`; as a visitor 401 |
| Settings page | Renders under Settings with the group's nonce, the section, the label and the saved value escaped (`value="Hi i&amp; bye"`); the save through `options.php` is the limit of section 9 |
| Default limits | The plugin ran with no `[limits]` table (16 MiB, 50 ms a call), built plain and pre-initialized |
| Deactivate, then `plugin delete` | Table and option dropped by `uninstall`: `Deleted plugins/hyscribe-hello-ruby/ and 1 kept package(s).` |
| The host's log | No line from the plugin after the conditional's fix of section 8 |

### Size and speed

Measured on the build of this repository, over the fixture database, on one machine (an AMD Ryzen 9 7950X3D, shared with other work), with `curl` against a local server, so the figures include the HTTP round trip and are for comparison, not benchmarks. Each average is of 100 sequential calls:

| | Plain build | `PREINIT=1` | Notes |
| --- | --- | --- | --- |
| Component (`extension.wasm`) | 6,529,951 bytes | 7,406,793 bytes | libruby is most of it. The C example of the same plugin is 44,006 bytes, and the Rust one about 160 KiB according to its guide |
| Package (`.hyx`) | 1,827,605 bytes | 2,159,680 bytes | |
| Build | about 8 s | about 15 s | |
| Install (`hyscribe plugin install`) | 7.6 s | 7.6 s | The host compiles the component to check it loads |
| Activation | 7.4 s | 7.3 s | Compiled again |
| Server start with the plugin active, until it answers | 7.8 s | 7.8 s | Compiled again at each start; the first request after it is as fast as the rest |
| `GET /hello/v1/greeting` | 18.6 to 18.8 ms | 4.5 to 4.7 ms | Core's `/wp/v2/types/post` in the same runs: 3.2 to 3.4 ms |
| A single post, logged in (no page cache), Twenty Twenty-Five | 23.6 ms | 8.4 to 9.0 ms | 7.9 ms with the plugin deactivated |

A plain build starts Ruby in each request's fresh instance, about 15 ms here; further callbacks in that request cost little, since the single post runs the filter, two shortcodes and the head action for one start. Pre-initialized, the instance starts from the snapshot and the route costs about 1.3 ms more than core's, the single post about 1 ms more than without the plugin. For comparison, the C plugin's route answered in 0.6 to 0.8 ms on the same kind of build. The per-call cost against the Rust example was not measured in this run. The compile at each start is the host's, the same for both builds, and caching compiled components between starts was not tried.

## 14. Debugging and limits

The host logs on its error output, which a service writes to `logs/hyscribe.log`, one line for each trouble with the extension, the route or hook, the callback number and the cause. For Ruby the cause is the exception's full message with its backtrace, `plugin.rb:<line>` for your code and `eval:<line>` for the prelude:

```
extension hyscribe-hello-ruby: the_content Some(0): Guest("eval:226:in 'HyScribe::Native.conditional': failed: no page is being rendered (HyScribe::Error)\n\tfrom eval:226:in 'Object#conditional'\n\tfrom plugin.rb:23:in 'block in <main>'\n\tfrom eval:22:in 'HyScribe.__invoke'\n")
```

That line is from a first draft, before `conditional` learned to answer `false` where the host has no page. An uncaught exception in a block is an error the host logs; it is not a fault and does not count toward switching the plugin off. A trap is: `proc_exit`, running out of memory, or a bug in the runtime. The SDK errors, the faults (three in ten minutes disables the plugin) and the limits are the same as for Rust, see [sections 13 and 14 of the Rust guide](../rust/plugins.md#13-debugging).

What Ruby adds:

- `puts`, `p` and `warn` print nothing. Put context into an exception's message instead; it reaches the log
- `require` fails: there is no load path and no filesystem. Keep the plugin in `plugin.rb`, or concatenate files into it at build time
- In a plain build, every request that runs a callback pays for starting Ruby, and `plugin.rb`'s top level runs in every instance. Pre-initialize (section 11); either way keep the top level to registrations and small constants
- Ruby's garbage collector runs inside the 16 MiB instance. A plugin that builds large strings or reads many rows should raise `memory_mib`

## 15. Security rules for Ruby authors

The rules of [the Rust guide](../rust/plugins.md#14-security-rules-for-authors) apply: escape what you build, treat every input as untrusted, check capabilities in the permission callback, use nonces, never build SQL by string, and ask for the least. The ones that need care in Ruby:

- **Escape output you build.** `esc_html` and `esc_attr` for text and attribute values; the sample escapes the greeting, the shortcode's name and the settings field. String interpolation escapes nothing
- **Never interpolate values into SQL.** `DB.query("... VALUES (%s, %s)", a, b)` sends the values apart. The table name is the only thing interpolated, and it comes from `DB.prefix` and a constant
- **No secrets from Ruby's random numbers.** The stubs' generator is not secure, and in a pre-initialized build it answers the same numbers in every request (section 4). Use `wp(:wp_rand, ...)` or `wp(:wp_generate_password, ...)`, which the host answers
- **No `eval` of input**, no `send` or `public_send` with a method name from a request, no `instance_variable_get` driven by input. The sandbox holds, but inside it Ruby can still be steered into your own data
- **Validate structure you rely on.** `request["params"]["greeting"]` is whatever the client sent that the schema allowed; the schema's `type` and `required` are checked by the host, the rest is yours
- The component has no filesystem or network, only the SDK's calls. Outbound requests go through the `http` interface to hosts in `[http]`, which this sample does not wire

## 16. Licences and notices

The component links Ruby and wasi-libc, so every package carries their notices:

- Ruby 3.4.1 is under the [Ruby licence](https://www.ruby-lang.org/en/about/license.txt) or the 2-clause BSD licence (`BSDL`), at your choice, with parts under their own licences listed in Ruby's `LEGAL` file (Onigmo's regular expressions, the parsers and others, mostly BSD and MIT style). Both choices allow linking into a plugin of any licence and require the copyright notice and conditions in the binary's documentation
- wasi-libc (from wasi-sdk 34) is under the MIT licence or Apache-2.0 WITH LLVM-exception, and its musl part under the MIT licence
- ruby.wasm's release archive carries none of these files, so `runtime/NOTICE` was made from the sources of the same versions, then kept in the project:

```sh
for f in COPYING BSDL LEGAL; do curl -sfLO https://raw.githubusercontent.com/ruby/ruby/v3_4_1/$f; done
curl -sfL -o wasi-libc-LICENSE-MIT https://raw.githubusercontent.com/WebAssembly/wasi-libc/wasi-sdk-34/LICENSE-MIT
curl -sfL -o musl-COPYRIGHT https://raw.githubusercontent.com/WebAssembly/wasi-libc/wasi-sdk-34/libc-top-half/musl/COPYRIGHT
{ printf 'Third party notices\n\n...\n'; for f in COPYING BSDL LEGAL wasi-libc-LICENSE-MIT musl-COPYRIGHT; do printf '\n==> %s <==\n\n' $f; cat $f; done; } > runtime/NOTICE
```

- When this guide was written a package could hold only `hyscribe.ext.toml`, `extension.wasm`, `LICENSE` and the folders `public`, `languages`, `blocks` and `templates`, and a `NOTICE` file at the top was refused (`NOTICE is not a name a package may hold`). `build.sh` therefore appends `runtime/NOTICE` to the plugin's `LICENSE`, which made the packaged `LICENSE` 53,728 bytes. A package may now hold a `NOTICE` at the top as well
- The runtime files (`hyscribe.c`, `prelude.rb`, `wasi_stubs.c`) carry `Apache-2.0 OR MIT`, like the SDK, so a plugin of any licence can copy them

## 17. Themes in Ruby

A classic theme is the same kind of component with a different world, and the same runtime builds it. This section builds a minimal one, `hyscribe-hello-classic-ruby`: one template file, `index.php`, written in Ruby, that renders the home page, archives and single posts through the host's loop and template tags. It was built, unpacked and activated on the same HyScribe, and the front page, a single post, the body class and the stylesheet were checked, with the Ruby plugin of this guide active in the same pages. The theme's source is in [Appendix B](#appendix-b-the-classic-theme-hyscribe-hello-classic-ruby).

### What a classic theme needs

The Rust [theme guide](../rust/themes.md) explains the model; in Ruby:

| Piece | In Ruby |
| --- | --- |
| Source | `theme.rb` in place of `plugin.rb`; `build.sh` picks it when the manifest says `kind = "theme"` |
| World | `wit-bindgen c --world theme --rename-world plugin`, and the bridge is compiled with `-DHYSCRIBE_THEME`, which adds the `render` export and the template calls. `build.sh` does both from the manifest's `kind` |
| Template files | `template "index.php" do ... end` for each file. After `theme.rb` runs, the prelude lists them to the host (`theme-setup.templates`), which resolves WordPress's template hierarchy over them, as `locate_template()` does, and calls `render` with the file it picked |
| The page | The block answers the page as a string. `tag(:wp_head)`, `tag(:body_class)`, `tag(:post_class)`, `tag(:the_content)` and `tag(:wp_footer)` answer the host's markup; `text(:get_the_title)`, `text(:get_permalink)` and `text(:get_bloginfo, "name")` answer text, escaped |
| The loop | `while have_posts` and `the_post` |
| Manifest | `kind = "theme"`, no `replaces`; a theme's name, author and description are read from `public/style.css` |
| Package | `hyscribe.ext.toml`, `extension.wasm`, `LICENSE` and `public/style.css`; `build.sh` adds `public/` when it exists |

### The index template

```ruby
template "index.php" do
  page = +<<~HTML
    <!DOCTYPE html>
    <html lang="en">
    <head>
    <meta charset="utf-8">
    <meta name="viewport" content="width=device-width, initial-scale=1">
    #{tag(:wp_head)}</head>
    <body #{tag(:body_class)}>
    #{tag(:wp_body_open)}<header><h1>#{text(:get_bloginfo, "name")}</h1></header>
    <main>
  HTML
  while have_posts
    the_post
    page << %(<article #{tag(:post_class)}><h2><a href="#{text(:get_permalink)}">#{text(:get_the_title)}</a></h2>\n)
    page << tag(:the_content) << "</article>\n"
  end
  page << "</main>\n" << tag(:wp_footer) << "</body>\n</html>\n"
end
```

### Build, install and activate

The theme folder holds `runtime/`, `wit/` and `build.sh` copied from the plugin, unchanged, and `PREINIT=1` works for it as for the plugin: `theme.rb` runs at build time and the template list is handed to the host at load. Its component is 6,531,399 bytes, 7,411,422 pre-initialized. It was tested before `hyscribe theme install` existed, so the steps below put it in place by hand, on a development site:

```
unzip -oq out/hyscribe-hello-classic-ruby-0.1.0.hyx -d themes/hyscribe-hello-classic-ruby
cp themes/hyscribe-hello-classic-ruby/hyscribe.ext.toml themes/hyscribe-hello-classic-ruby/approved.ext.toml
UPDATE wp_options SET option_value = 'hyscribe-hello-classic-ruby' WHERE option_name IN ('template', 'stylesheet');
hyscribe cache flush
```

### What was checked

```
$ curl -s http://127.0.0.1:18471/ | grep -E '<body|<h1|<h2'
<body class="home blog wp-theme-hyscribe-hello-classic-ruby">
<header><h1>HyScribe Default Install</h1></header>
<article class="post-7 post type-post status-publish format-standard hentry category-uncategorized"><h2><a href="http://127.0.0.1:18471/?p=7">Ruby test</a></h2>
<article class="post-6 post type-post status-publish format-standard hentry category-uncategorized"><h2><a href="http://127.0.0.1:18471/?p=6">Ruby test</a></h2>
<article class="post-1 post type-post status-publish format-standard hentry category-uncategorized"><h2><a href="http://127.0.0.1:18471/?p=1">Hello world!</a></h2>
$ curl -s -o /dev/null -w '%{http_code}\n' http://127.0.0.1:18471/wp-content/themes/hyscribe-hello-classic-ruby/style.css
200
```

- The home page and single posts both rendered through `index.php`; `wp_head()` printed core's head and the Ruby plugin's meta tag
- In the theme's pages the Ruby plugin's shortcodes and, on a single post, its note ran: `<p><span class="hello-shortcode">Hello, Ada &lt;b&gt;!</span> and ...</p>` and `<p class="hello-note">Hi i&amp; bye</p></article>`
- Both builds of the theme rendered the same pages. A single post, logged in, with the theme and the Ruby plugin both active (two instances), averaged over 100 calls: 36.8 ms with both plain, 21.1 ms with the plugin pre-initialized and the theme plain, 6.6 ms with both pre-initialized
- With both components active the server took about 15 s to start answering: each is compiled at start

### Not tested

- `single.php`, `page.php`, `header.php`, template parts (`template::part`) and the rest of the hierarchy: the sample lists `index.php` only. Listing more files is one `template` block each; it was not run
- Menus, widget areas, theme supports, enqueued styles and scripts, comments, the Customizer, theme mods, child themes and block themes: the calls are in the theme world's bindings, but the bridge does not wire them yet, so each needs a `HyScribe::Native` function in `hyscribe.c` first
- The theme's own hooks (`after_setup_theme` and the others): `add_action` works in a theme as in a plugin, with the manifest's `[hooks]`, but the sample registers none

## 18. Troubleshooting

| Symptom | Cause and fix |
| --- | --- |
| `module requires an import interface named wasi_snapshot_preview1` | Something still imports WASI. `wasm-tools print core.wasm \| grep '(import' \| grep -v hyscribe` names it; add a stub for it to `wasi_stubs.c` (the signature is in `<wasi/api.h>` of the sysroot) |
| `the component does not load: Trap(... proc_exit ... ruby_init ...)` | Ruby could not start and called `exit`. The bridge uses `ruby_setup`, which answers the exception instead; build with `-O1 -g` to read the backtrace |
| `TypeError: wrong argument type false (expected Class)` at load | Ruby's fiber pool could not map memory: `-lwasi-emulated-mman` is linked in place of the stubs' `mmap` (section 4) |
| `undefined method '#<Symbol:0x...>'` | A core method written in Ruby (`loop`, `times`) before `rb_call_builtin_inits()` ran. The bridge calls it; a bridge of your own must too |
| `Refused("... denied: the_content is not in the manifest ...")` | Add the hook to `[hooks] filters` or `actions`. The same shape appears for a shortcode, a REST namespace, a table or an option |
| `PREINIT=1 ./build.sh` stops with `unknown import: ... has not been defined` | `plugin.rb` calls the host at its top level, where the pre-initializer has none. Move the call into a block (section 5) |
| `preinit: not found` | Build the tool and put its folder on `PATH` (section 11) |
| `NOTICE is not a name a package may hold` | A HyScribe from before `NOTICE` was allowed at a package's top. Append notices to `LICENSE` (section 16) |
| `error: a theme package: install it with hyscribe theme install` | A theme package given to `hyscribe plugin install`; install it with `hyscribe theme install` (section 17) |
| A callback answers nothing and the log shows `failed: no page is being rendered` | A conditional tag or template call outside a page view, as `the_content` during a REST request. `conditional` answers `false` there; handle it for other calls |
| The plugin is active but its routes answer `rest_no_route` after an update | The new manifest is not approved yet. Deactivate and activate it (section 13) |
| The first request takes seconds | The host compiles the 6 MiB component at the first request after each start; later requests do not |
| `NoMethodError` for `JSON`, `require` fails | No standard library in the component. Use `HyScribe::Json.encode` and `HyScribe::Json.decode`, and keep the code in one file |
| A login answers a bare 500 | The eight authentication keys and salts are missing from `.env` |
| The options form answers `not in the allowed options list` | A HyScribe older than v0.2.6 (section 9). Update it, or save the option through a REST route |

## 19. Where to go next

- [Writing a plugin in Rust](../rust/plugins.md) and [Writing a theme in Rust](../rust/themes.md): the SDK's own wrappers, its test host, and the model of themes in full
- [Writing a plugin in C and C++](../c/plugins.md): the same bindings without an interpreter, and the reference for adding a call to `hyscribe.c`
- [docs/EXTENSIONS.md](../../EXTENSIONS.md): the manifest, every SDK call against its WordPress function, the lifecycle and the content filters
- [crates/hyscribe-ext/wit/sdk.wit](../../../crates/hyscribe-ext/wit/sdk.wit): the interface itself. To reach a call the prelude lacks, add a `HyScribe::Native` function for it in `hyscribe.c`, following the existing ones, and a Ruby method in `prelude.rb`
- [ADR 0022](../../adr/0022-extension-host.md), [ADR 0024](../../adr/0024-registry-and-package-signing.md) and [ADR 0025](../../adr/0025-database-access-for-extensions.md)

## Appendix A: the full source of hyscribe-hello-ruby

`hyscribe.ext.toml` is shown in full in section 7. `wit/sdk.wit` is a copy of the SDK's WIT file, `LICENSE` is the AGPL notice and `runtime/NOTICE` is made as in section 16. The rest follows.

<details>
<summary>plugin.rb</summary>

```ruby
# SPDX-License-Identifier: AGPL-3.0-or-later
# HyScribe Hello (Ruby): a content filter, a shortcode, a wp_head action, an
# option, a settings page, REST routes and a small table of its own.

OPTION = "hello_greeting"
GROUP = "hello_settings"
PAGE = "hyscribe-hello-ruby"
TABLE = "hello_log"
DEFAULT_GREETING = "Hello from HyScribe"

# The greeting the site owner saved, or the default.
def greeting
  saved = get_option(OPTION, "")
  saved.to_s.empty? ? DEFAULT_GREETING : saved.to_s
end

# What the settings field saves: no angle brackets, at most 80 characters, trimmed.
def clean_greeting(raw) = raw.to_s.delete("<>")[0, 80].strip

# ---- hooks ----

add_filter("the_content", 20) do |content|
  next content unless conditional(:is_singular)
  %(#{content}<p class="hello-note">#{esc_html(greeting)}</p>)
end

add_action("wp_head") do
  %(<meta name="hello-plugin" content="0.1.0">\n)
end

# [hello name="World"]
add_shortcode("hello") do |atts|
  %(<span class="hello-shortcode">Hello, #{esc_html(atts.fetch("name", "World"))}!</span>)
end

# ---- the settings page ----

add_options_page("HyScribe Hello (Ruby)", "HyScribe Hello (Ruby)", "manage_options", PAGE) do
  <<~HTML.delete("\n")
    <div class="wrap"><h1>HyScribe Hello (Ruby)</h1><form method="post" action="options.php">
    #{settings_fields(GROUP)}#{do_settings_sections(PAGE)}
    <p class="submit"><input type="submit" name="submit" id="submit" class="button button-primary" value="Save Changes"  /></p></form></div>
  HTML
end

register_setting(GROUP, OPTION, { "type" => "string" }) { |raw| clean_greeting(raw) }

add_settings_section("hello_main", "Greeting", PAGE) do
  "<p>The note added below every post.</p>"
end

add_settings_field(OPTION, "Greeting", PAGE, "hello_main", { "label_for" => OPTION }) do
  %(<input type="text" class="regular-text" id="#{OPTION}" name="#{OPTION}" value="#{esc_attr(greeting)}">)
end

# ---- REST ----

everyone = ->(_request) { true }
managers = ->(_request) { current_user_can("manage_options") }
required = ->(name) { { name => { "type" => "string", "required" => true } } }

register_rest_route("hello/v1", "/greeting", permission: everyone) do
  { "greeting" => greeting }
end

register_rest_route("hello/v1", "/greeting", methods: "POST", permission: managers, args: required.("greeting")) do |request|
  clean = clean_greeting(request["params"]["greeting"])
  update_option(OPTION, clean)
  { "greeting" => clean }
end

register_rest_route("hello/v1", "/log", permission: managers) do
  DB.query("SELECT id, created, message FROM #{DB.prefix}#{TABLE} ORDER BY id DESC LIMIT %d", 10)
    .to_a.map { |row| row.merge("id" => row["id"].to_i) }
end

register_rest_route("hello/v1", "/log", methods: "POST", permission: managers, args: required.("message")) do |request|
  message = wp(:wp_strip_all_tags, request["params"]["message"].to_s, true)[0, 200]
  next rest_error("hello_empty", "The message is empty.", 400) if message.empty?
  done = DB.query("INSERT INTO `#{DB.prefix}#{TABLE}` (`created`, `message`) VALUES (%s, %s)",
                  current_time("mysql", true), message)
  rest_response({ "id" => done.insert_id }, 201)
end

# ---- the table and the lifecycle ----

def create_table
  DB.delta(<<~SQL)
    CREATE TABLE #{DB.prefix}#{TABLE} (
      id bigint(20) unsigned NOT NULL AUTO_INCREMENT,
      created datetime NOT NULL DEFAULT '0000-00-00 00:00:00',
      message varchar(200) NOT NULL DEFAULT '',
      PRIMARY KEY  (id)
    ) #{DB.charset_collate};
  SQL
end

on_activate { create_table }
on_upgrade { |_previous| create_table }

on_uninstall do
  delete_option(OPTION)
  DB.drop_table(TABLE)
end
```

</details>

<details>
<summary>build.sh</summary>

```sh
#!/bin/sh
# Builds the Ruby plugin (or classic theme) in this folder and packages it
# as <id>-<version>.hyx.
#   ./build.sh [out folder]    (the current folder by default)
# Needs: WASI_SDK (the wasi-sdk folder), RUBY_WASM (the unpacked ruby.wasm
# release), BINARYEN (the binaryen folder), wit-bindgen and wasm-tools on
# PATH, and zip.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
out=${1:-$PWD}
field() { sed -n "s/^$1 = \"\(.*\)\"/\1/p" "$here/hyscribe.ext.toml" | head -n 1; }
id=$(field id)
version=$(field version)
# A plugin's code is plugin.rb; a classic theme's is theme.rb, built for the theme world.
world="--world plugin" source=plugin.rb theme=
if [ "$(field kind)" = theme ]; then
  world="--world theme --rename-world plugin" source=theme.rb theme=-DHYSCRIBE_THEME
fi
: "${WASI_SDK:?set WASI_SDK to the wasi-sdk folder}"
: "${RUBY_WASM:?set RUBY_WASM to the unpacked ruby.wasm release}"
: "${BINARYEN:?set BINARYEN to the binaryen folder}"
ruby=$RUBY_WASM/usr/local
inc=$(ls -d "$ruby"/include/ruby-*)

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

# 1. Bindings for the plugin (or theme) world. They are generated, never committed.
wit-bindgen c $world --out-dir "$work" "$here/wit/sdk.wit" >&2

# 2. The core module: the bridge, with prelude.rb and plugin.rb embedded,
#    libruby, and the WASI functions as stubs inside the module.
cp "$here/runtime/hyscribe.c" "$here/runtime/wasi_stubs.c" "$here/runtime/prelude.rb" "$work/"
cp "$here/$source" "$work/plugin.rb"
S="--target=wasm32-wasip1 --sysroot=$WASI_SDK/share/wasi-sysroot -Os"
D="-D_WASI_EMULATED_SIGNAL -D_WASI_EMULATED_MMAN -D_WASI_EMULATED_GETPID -D_WASI_EMULATED_PROCESS_CLOCKS"
preinit_flag=
if [ "${PREINIT:-0}" = 1 ]; then preinit_flag=-DHYSCRIBE_PREINIT; fi
"$WASI_SDK/bin/clang" $S $D $theme $preinit_flag -std=c23 -Wall -Wno-unused-parameter -Wno-default-const-init-field-unsafe -I"$inc" -I"$inc/wasm32-wasi" -I"$work" \
  -c "$work/hyscribe.c" -o "$work/hyscribe.o" >&2
"$WASI_SDK/bin/clang" $S -D_WASI_EMULATED_MMAN -c "$work/wasi_stubs.c" -o "$work/wasi_stubs.o" >&2
"$WASI_SDK/bin/clang" $S -c "$work/plugin.c" -o "$work/bindings.o" >&2
"$WASI_SDK/bin/clang" $S -nostartfiles -Wl,--no-entry -Wl,--stack-first -Wl,-z,stack-size=1048576 \
  "$work/hyscribe.o" "$work/bindings.o" "$work/plugin_component_type.o" "$work/wasi_stubs.o" \
  "$ruby/lib/libruby-static.a" -lwasi-emulated-signal -lwasi-emulated-getpid \
  -lwasi-emulated-process-clocks -lm -o "$work/linked.wasm" >&2

# 3. Asyncify: Ruby raises exceptions and scans the stack by unwinding it.
"$BINARYEN/bin/wasm-opt" "$work/linked.wasm" --asyncify --pass-arg=asyncify-ignore-imports \
  -Os --strip-debug -o "$work/core.wasm" >&2

# Optional: start Ruby and run plugin.rb now, and keep the snapshot, so a
# request does not pay for it (PREINIT=1, with the preinit tool on PATH).
if [ "${PREINIT:-0}" = 1 ]; then
  mv "$work/core.wasm" "$work/booting.wasm"
  preinit "$work/booting.wasm" "$work/core.wasm" >&2
fi

# 4. The component. It must import only hyscribe:sdk interfaces.
wasm-tools component new "$work/core.wasm" -o "$work/extension.wasm" >&2
if wasm-tools component wit "$work/extension.wasm" | grep -q 'wasi:'; then
  echo "the component imports WASI; the host refuses it" >&2
  exit 1
fi

cp "$here/hyscribe.ext.toml" "$work/"
# A package holds one licence file: the plugin's, then the notices of
# what the component links (Ruby, wasi-libc).
cat "$here/LICENSE" "$here/runtime/NOTICE" > "$work/LICENSE"
mkdir -p "$out"
hyx="$(cd "$out" && pwd)/$id-$version.hyx"
rm -f "$hyx"
# No folder entries and no extra attributes: only the files.
(cd "$work" && zip -q -X -D "$hyx" hyscribe.ext.toml extension.wasm LICENSE)
if [ -d "$here/public" ]; then (cd "$here" && zip -q -X -D -r "$hyx" public); fi
echo "$hyx"
sha256sum "$hyx" >&2
```

</details>

<details>
<summary>runtime/prelude.rb</summary>

```ruby
# SPDX-License-Identifier: Apache-2.0 OR MIT
# The Ruby side of the HyScribe SDK: WordPress's API names over the host's
# functions in HyScribe::Native. Embedded with plugin.rb and run before it.
module HyScribe
  @callbacks = []
  @lifecycle = {}
  @registered = []

  # A registration for the host, kept to be handed over again by a
  # pre-initialized module's init.
  def self.register(name, *args)
    @registered << [name, args]
    Native.public_send(name, *args)
  end

  def self.__replay
    @registered.each { |name, args| Native.public_send(name, *args) }
  end

  # A block kept for the host, which calls it back by its number.
  def self.callback(block)
    raise ArgumentError, "a block is needed" unless block
    @callbacks << block
    @callbacks.size - 1
  end

  def self.__load(source)
    TOPLEVEL_BINDING.eval(source, "plugin.rb", 1)
    register(:templates, @templates.keys) unless @templates.empty?
  end

  def self.__invoke(number, args)
    block = @callbacks[number] or raise Error, "no callback #{number}"
    args = args.map { |a| a.is_a?(Json) ? Json.decode(a) : a }
    out(block.call(*args.first(block.arity < 0 ? args.size : block.arity)))
  end

  def self.__lifecycle(event, extra)
    block = @lifecycle[event]
    block&.call(*[extra].compact)
    nil
  end

  @templates = {}

  def self.add_template(file, block)
    @templates[file] = block
  end

  def self.__render(file)
    block = @templates[file] or raise Error, "no template #{file}"
    block.call.to_s
  end

  def self.on(event, &block)
    @lifecycle[event] = block
  end

  # A value for the host: hashes and arrays travel as JSON.
  def self.out(value)
    case value
    when nil, true, false, Integer, Float, Json then value
    when String then value
    when Symbol then value.to_s
    when Hash, Array, Response then Json.new(Json.encode(value))
    else value.to_s
    end
  end

  # A REST answer: new WP_REST_Response( $data, $status ).
  Response = Struct.new(:data, :status, :headers) do
    def to_h = { "status" => status, "headers" => headers || {}, "data" => data }
  end

  class Json < String
    def self.encode(v)
      case v
      when nil then "null"
      when true then "true"
      when false then "false"
      when Integer then v.to_s
      when Float then v.finite? ? v.to_s : "null"
      when Response then encode(v.to_h)
      when Hash then "{" + v.map { |k, x| "#{encode(k.to_s)}:#{encode(x)}" }.join(",") + "}"
      when Array then "[" + v.map { |x| encode(x) }.join(",") + "]"
      when Symbol then encode(v.to_s)
      else
        s = v.to_s.encode("UTF-8")
        '"' + s.gsub(/["\\\u0000-\u001f]/) { |c|
          case c
          when '"' then '\\"'
          when "\\" then "\\\\"
          when "\n" then "\\n"
          when "\t" then "\\t"
          when "\r" then "\\r"
          else format("\\u%04x", c.ord)
          end
        } + '"'
      end
    end

    def self.decode(text)
      Parser.new(text.to_s).parse
    end

    # A small recursive descent reader: objects, arrays, strings with
    # escapes and surrogate pairs, numbers, true, false and null.
    class Parser
      WS = /[ \t\r\n]*/
      NUMBER = /-?(?:0|[1-9]\d*)(\.\d+)?([eE][-+]?\d+)?/
      STRING = /"((?:[^"\\\u0000-\u001f]|\\["\\\/bfnrt]|\\u[0-9a-fA-F]{4})*)"/

      def initialize(text)
        @s = text
        @i = 0
      end

      def parse
        v = value
        skip
        raise Error, "JSON: trailing text at #{@i}" if @i < @s.size
        v
      end

      private

      def skip
        @i = WS.match(@s, @i).end(0)
      end

      def at(re)
        m = re.match(@s, @i)
        m && m.begin(0) == @i ? m : nil
      end

      def value
        skip
        case @s[@i]
        when "{" then object
        when "[" then array
        when '"' then string
        when "t" then word("true", true)
        when "f" then word("false", false)
        when "n" then word("null", nil)
        else
          m = at(NUMBER) or raise Error, "JSON: unexpected #{@s[@i].inspect} at #{@i}"
          @i = m.end(0)
          m[1] || m[2] ? m[0].to_f : m[0].to_i
        end
      end

      def word(w, v)
        raise Error, "JSON: bad literal at #{@i}" unless @s[@i, w.size] == w
        @i += w.size
        v
      end

      def object
        @i += 1
        out = {}
        skip
        if @s[@i] == "}"
          @i += 1
          return out
        end
        loop do
          skip
          raise Error, "JSON: key expected at #{@i}" unless @s[@i] == '"'
          k = string
          skip
          raise Error, "JSON: colon expected at #{@i}" unless @s[@i] == ":"
          @i += 1
          out[k] = value
          skip
          c = @s[@i]
          @i += 1
          return out if c == "}"
          raise Error, "JSON: comma expected at #{@i - 1}" unless c == ","
        end
      end

      def array
        @i += 1
        out = []
        skip
        if @s[@i] == "]"
          @i += 1
          return out
        end
        loop do
          out << value
          skip
          c = @s[@i]
          @i += 1
          return out if c == "]"
          raise Error, "JSON: comma expected at #{@i - 1}" unless c == ","
        end
      end

      ESC = { '"' => '"', "\\" => "\\", "/" => "/", "b" => "\b", "f" => "\f", "n" => "\n", "r" => "\r", "t" => "\t" }.freeze

      def string
        m = at(STRING) or raise Error, "JSON: bad string at #{@i}"
        @i = m.end(0)
        m[1].gsub(/\\u(d[89ab][0-9a-f]{2})\\u(d[c-f][0-9a-f]{2})|\\u([0-9a-f]{4})|\\(.)/i) do
          if $1
            (((($1.hex - 0xD800) << 10) | ($2.hex - 0xDC00)) + 0x10000).chr("UTF-8")
          elsif $3
            $3.hex.chr("UTF-8")
          else
            ESC[$4]
          end
        end
      end
    end
  end
end

# ---- the API, as WordPress names it ----

ACTION = 0
FILTER = 1

def add_filter(hook, priority = 10, accepted_args = 1, &block)
  HyScribe.register(:add_hook, FILTER, hook.to_s, HyScribe.callback(block), priority, accepted_args)
end

def add_action(hook, priority = 10, accepted_args = 0, &block)
  HyScribe.register(:add_hook, ACTION, hook.to_s, HyScribe.callback(block), priority, accepted_args)
end

# The block gets the attributes as a Hash (empty when there are none),
# the enclosed content and the tag, as a PHP shortcode callback does.
def add_shortcode(tag, &block)
  wrapped = proc { |atts, content = nil, name = tag| block.call(atts.is_a?(Hash) ? atts : {}, content, name) }
  HyScribe.register(:add_shortcode, tag.to_s, HyScribe.callback(wrapped))
end

def get_option(name, default = false)
  value = HyScribe::Native.option_get(name.to_s)
  value.nil? ? default : (value.is_a?(HyScribe::Json) ? HyScribe::Json.decode(value) : value)
end

def update_option(name, value) = HyScribe::Native.option_update(name.to_s, HyScribe.out(value))
def delete_option(name) = HyScribe::Native.option_delete(name.to_s)
def current_user_can(capability) = HyScribe::Native.user_can(capability.to_s)
def current_time(kind, gmt = false) = HyScribe::Native.current_time(kind.to_s, gmt)

# A conditional tag by name: conditional(:is_singular), conditional(:is_page, 2).
# False where the host cannot answer, as when no page is being rendered.
def conditional(name, *args)
  HyScribe::Native.conditional(name.to_s, args.map { |a| HyScribe.out(a) })
rescue HyScribe::Error
  false
end

# Any other core function the host answers: wp(:wp_strip_all_tags, text, true).
def wp(name, *args)
  v = HyScribe::Native.context_get(name.to_s, args.map { |a| HyScribe.out(a) })
  v.is_a?(HyScribe::Json) ? HyScribe::Json.decode(v) : v
end

HTML_ESCAPES = { "&" => "&amp;", "<" => "&lt;", ">" => "&gt;", '"' => "&quot;", "'" => "&#039;" }.freeze

# esc_html() and esc_attr() for plain text: every special character is escaped.
def esc_html(text) = text.to_s.gsub(/[&<>"']/, HTML_ESCAPES)
alias esc_attr esc_html

# register_rest_route( $namespace, $route, $args ): the block gets the
# request as a Hash ("params", "method", "route" ...) and answers data,
# rest_response(data, status) or rest_error(code, message, status).
def register_rest_route(namespace, route, methods: "GET", permission: nil, args: {}, &block)
  raise ArgumentError, "a permission callback is required" unless permission
  HyScribe.register(:rest_register, namespace, route, Array(methods), HyScribe.callback(block),
                                 HyScribe.callback(permission), HyScribe::Json.encode(args))
end

def rest_response(data, status = 200, headers = {}) = HyScribe::Response.new(data, status, headers)

def rest_error(code, message, status = 400)
  { "code" => code, "message" => message, "data" => { "status" => status } }
end

def add_options_page(page_title, menu_title, capability, slug, &block)
  HyScribe.register(:add_page, "options-general.php", page_title, menu_title, capability, slug, HyScribe.callback(block))
end

def register_setting(group, name, args = {}, &sanitize)
  HyScribe.register(:register_setting, group, name, HyScribe::Json.encode(args), sanitize && HyScribe.callback(sanitize))
end

def add_settings_section(id, title, page, &block)
  HyScribe.register(:add_section, id, title, block && HyScribe.callback(block), page)
end

def add_settings_field(id, title, page, section, args = {}, &block)
  HyScribe.register(:add_field, id, title, HyScribe.callback(block), page, section, HyScribe::Json.encode(args))
end

def settings_fields(group) = HyScribe::Native.settings_fields(group)

# do_settings_sections( $page ): the host's markup with this plugin's own
# section and field callbacks run in place.
def do_settings_sections(page)
  HyScribe::Native.sections(page).map do |piece|
    next piece if piece.is_a?(String)
    number, json = piece
    HyScribe.__invoke(number, [HyScribe::Json.new(json)]).to_s
  end.join
end

# ---- a classic theme ----

# The template files the theme has; the host picks one by WordPress's
# template hierarchy and renders it with the block given to template().
def template(file, &block) = HyScribe.add_template(file.to_s, block)
def have_posts = HyScribe::Native.have_posts
def the_post = HyScribe::Native.the_post

# A template tag that prints: its markup as the host made it (wp_head, body_class, the_content).
def tag(name, *args) = HyScribe::Native.print(name.to_s, args.map { |a| HyScribe.out(a) })

# A template tag that answers text (get_the_title, get_permalink), escaped for HTML.
def text(name, *args) = esc_html(tag(name, *args))

def on_activate(&block) = HyScribe.on(:activate, &block)
def on_deactivate(&block) = HyScribe.on(:deactivate, &block)
def on_upgrade(&block) = HyScribe.on(:upgrade, &block)
def on_uninstall(&block) = HyScribe.on(:uninstall, &block)

# The plugin's tables, through $wpdb's rules (ADR 0025).
module DB
  Result = Struct.new(:columns, :rows, :rows_affected, :insert_id) do
    def to_a = rows.map { |r| columns.zip(r).to_h }
  end

  def self.prefix = HyScribe::Native.db_prefix
  def self.charset_collate = HyScribe::Native.db_charset_collate
  def self.delta(sql) = HyScribe::Native.db_delta(sql)
  def self.drop_table(name) = HyScribe::Native.db_drop_table(name)

  # $wpdb->prepare( $sql, ...$values ), then run: the values never enter the SQL text.
  def self.query(sql, *values)
    columns, rows, affected, insert_id, error = HyScribe::Native.db_query(sql, values.map { |v| HyScribe.out(v) })
    raise HyScribe::Error, "database: #{error}" if error
    Result.new(columns, rows, affected, insert_id)
  end
end
```

</details>

<details>
<summary>runtime/hyscribe.c</summary>

```c
/* SPDX-License-Identifier: Apache-2.0 OR MIT
 * The bridge between the SDK's bindings and Ruby: boots the interpreter
 * (libruby from ruby.wasm) once per instance, runs prelude.rb and the
 * plugin's plugin.rb, both embedded at build time, and turns every export
 * into a call of HyScribe.__invoke or HyScribe.__lifecycle. The host's
 * functions are the module functions of HyScribe::Native. */
#include <stdlib.h>
#include <string.h>
#include <ruby.h>
#include "plugin.h"

static const char PRELUDE[] = {
#embed "prelude.rb"
    , 0};
static const char PLUGIN[] = {
#embed "plugin.rb"
    , 0};

typedef hyscribe_sdk_types_value_t hs_value;
typedef hyscribe_sdk_types_sdk_error_t hs_error;
typedef struct { hs_value *ptr; size_t len; } hs_values;

/* Ruby on WebAssembly runs each entry under this loop: it catches the
 * Asyncify unwinds Ruby uses for exceptions (setjmp) and the GC's scan. */
extern int rb_wasm_rt_start(int (*main)(int, char **), int, char **);
extern void rb_call_builtin_inits(void);

static int booted, registering;
static int wizer;   /* set while a build-time pre-initializer runs: no host */
static VALUE mHyScribe, mNative, cJson, eError;

/* ---- values ---- */

static plugin_string_t borrow(VALUE s) {
    return (plugin_string_t){(uint8_t *)RSTRING_PTR(s), (size_t)RSTRING_LEN(s)};
}

static plugin_string_t str_arg(VALUE v) {
    StringValue(v);
    return borrow(v);
}

static VALUE str_out(plugin_string_t s) {
    VALUE out = rb_utf8_str_new((const char *)s.ptr, (long)s.len);
    if (s.len) free(s.ptr);
    return out;
}

/* A Ruby value as an SDK value, borrowing its string. The prelude turns
 * hashes and arrays into HyScribe::Json first. */
static hs_value to_value(VALUE v) {
    hs_value out = {0};
    switch (TYPE(v)) {
    case T_NIL: out.f0 = HYSCRIBE_SDK_TYPES_VALUE_KIND_NULL; break;
    case T_TRUE: out.f0 = HYSCRIBE_SDK_TYPES_VALUE_KIND_BOOLEAN; out.f1 = 1; break;
    case T_FALSE: out.f0 = HYSCRIBE_SDK_TYPES_VALUE_KIND_BOOLEAN; break;
    case T_FIXNUM:
    case T_BIGNUM: out.f0 = HYSCRIBE_SDK_TYPES_VALUE_KIND_INT; out.f1 = NUM2LL(v); break;
    case T_FLOAT: out.f0 = HYSCRIBE_SDK_TYPES_VALUE_KIND_FLOAT; out.f2 = RFLOAT_VALUE(v); break;
    case T_STRING:
        out.f0 = rb_obj_is_kind_of(v, cJson) ? HYSCRIBE_SDK_TYPES_VALUE_KIND_JSON : HYSCRIBE_SDK_TYPES_VALUE_KIND_TEXT;
        out.f3 = borrow(v);
        break;
    default: rb_raise(rb_eTypeError, "a %s cannot cross to the host", rb_obj_classname(v));
    }
    return out;
}

static VALUE from_value(const hs_value *v) {
    switch (v->f0) {
    case HYSCRIBE_SDK_TYPES_VALUE_KIND_BOOLEAN: return v->f1 ? Qtrue : Qfalse;
    case HYSCRIBE_SDK_TYPES_VALUE_KIND_INT: return LL2NUM(v->f1);
    case HYSCRIBE_SDK_TYPES_VALUE_KIND_FLOAT: return DBL2NUM(v->f2);
    case HYSCRIBE_SDK_TYPES_VALUE_KIND_TEXT: return rb_utf8_str_new((const char *)v->f3.ptr, (long)v->f3.len);
    case HYSCRIBE_SDK_TYPES_VALUE_KIND_JSON: {
        VALUE s = rb_utf8_str_new((const char *)v->f3.ptr, (long)v->f3.len);
        return rb_class_new_instance(1, &s, cJson);
    }
    default: return Qnil;
    }
}

/* The values of a Ruby array, borrowed; the caller frees the list. */
static hs_values to_values(VALUE list) {
    list = rb_Array(list);
    long n = RARRAY_LEN(list);
    hs_values out = {n ? calloc((size_t)n, sizeof(hs_value)) : NULL, (size_t)n};
    for (long i = 0; i < n; i++) out.ptr[i] = to_value(RARRAY_AREF(list, i));
    return out;
}

static void raise_sdk(hs_error *e) {
    static const char *kinds[] = {"denied", "invalid", "failed"};
    VALUE message = str_out(e->val.denied);
    rb_raise(eError, "%s: %s", kinds[e->tag < 3 ? e->tag : 2], StringValueCStr(message));
}

/* Registrations reach the host only while init runs; in an instance that
 * serves a call they are replayed in the same order, for the numbers. */
#define ONLY_IN_INIT() do { if (!registering) return Qnil; } while (0)

/* ---- HyScribe::Native ---- */

static VALUE n_add_hook(VALUE self, VALUE kind, VALUE hook, VALUE cb, VALUE priority, VALUE args) {
    ONLY_IN_INIT();
    plugin_string_t h = str_arg(hook);
    hs_error e;
    if (!hyscribe_sdk_hooks_add(&h, (uint8_t)NUM2INT(kind), NUM2UINT(cb), NUM2INT(priority), NUM2UINT(args), &e)) raise_sdk(&e);
    return Qnil;
}

static VALUE n_add_shortcode(VALUE self, VALUE tag, VALUE cb) {
    ONLY_IN_INIT();
    plugin_string_t t = str_arg(tag);
    hs_error e;
    if (!hyscribe_sdk_shortcodes_add(&t, NUM2UINT(cb), &e)) raise_sdk(&e);
    return Qnil;
}

static VALUE n_option_get(VALUE self, VALUE name) {
    plugin_string_t n = str_arg(name);
    hyscribe_sdk_options_option_value_t got;
    hs_error e;
    if (!hyscribe_sdk_options_get(&n, &got, &e)) raise_sdk(&e);
    if (!got.is_some) return Qnil;
    VALUE out = from_value(&got.val);
    hyscribe_sdk_types_value_free(&got.val);
    return out;
}

static VALUE n_option_update(VALUE self, VALUE name, VALUE value) {
    plugin_string_t n = str_arg(name);
    hs_value v = to_value(value);
    bool changed;
    hs_error e;
    if (!hyscribe_sdk_options_update(&n, &v, NULL, &changed, &e)) raise_sdk(&e);
    return changed ? Qtrue : Qfalse;
}

static VALUE n_option_delete(VALUE self, VALUE name) {
    plugin_string_t n = str_arg(name);
    bool deleted;
    hs_error e;
    if (!hyscribe_sdk_options_delete(&n, &deleted, &e)) raise_sdk(&e);
    return deleted ? Qtrue : Qfalse;
}

static VALUE n_conditional(VALUE self, VALUE name, VALUE args) {
    plugin_string_t n = str_arg(name);
    hs_values list = to_values(args);
    bool answer;
    hs_error e;
    bool ok = hyscribe_sdk_context_conditional(&n, (hyscribe_sdk_context_list_value_t *)&list, &answer, &e);
    free(list.ptr);
    if (!ok) raise_sdk(&e);
    return answer ? Qtrue : Qfalse;
}

static VALUE n_context_get(VALUE self, VALUE name, VALUE args) {
    plugin_string_t n = str_arg(name);
    hs_values list = to_values(args);
    hs_value got;
    hs_error e;
    bool ok = hyscribe_sdk_context_get(&n, (hyscribe_sdk_context_list_value_t *)&list, &got, &e);
    free(list.ptr);
    if (!ok) raise_sdk(&e);
    VALUE out = from_value(&got);
    hyscribe_sdk_types_value_free(&got);
    return out;
}

static VALUE n_user_can(VALUE self, VALUE capability) {
    plugin_string_t c = str_arg(capability);
    hyscribe_sdk_auth_list_value_t none = {0, 0};
    return hyscribe_sdk_auth_user_can(&c, &none) ? Qtrue : Qfalse;
}

static VALUE n_current_time(VALUE self, VALUE kind, VALUE gmt) {
    plugin_string_t k = str_arg(kind);
    hs_value got;
    hs_error e;
    if (!hyscribe_sdk_clock_current_time(&k, RTEST(gmt), &got, &e)) raise_sdk(&e);
    VALUE out = from_value(&got);
    hyscribe_sdk_types_value_free(&got);
    return out;
}

static VALUE n_rest_register(VALUE self, VALUE ns, VALUE path, VALUE methods, VALUE cb, VALUE permission, VALUE args) {
    ONLY_IN_INIT();
    methods = rb_Array(methods);
    long n = RARRAY_LEN(methods);
    plugin_string_t m[8];
    if (n < 1 || n > 8) rb_raise(rb_eArgError, "one to eight methods");
    for (long i = 0; i < n; i++) m[i] = str_arg(RARRAY_AREF(methods, i));
    hyscribe_sdk_rest_route_t r = {str_arg(ns), str_arg(path), {m, (size_t)n}, NUM2UINT(cb), NUM2UINT(permission), str_arg(args)};
    hs_error e;
    if (!hyscribe_sdk_rest_register(&r, &e)) raise_sdk(&e);
    return Qnil;
}

static VALUE n_add_page(VALUE self, VALUE parent, VALUE page_title, VALUE menu_title, VALUE capability, VALUE slug, VALUE cb) {
    ONLY_IN_INIT();
    hyscribe_sdk_admin_page_t p = {
        {!NIL_P(parent), NIL_P(parent) ? (plugin_string_t){0, 0} : str_arg(parent)},
        str_arg(page_title), str_arg(menu_title), str_arg(capability), str_arg(slug), NUM2UINT(cb),
        {(uint8_t *)"", 0}, {false, 0}};
    hs_error e;
    if (!hyscribe_sdk_admin_add_page(&p, &e)) raise_sdk(&e);
    return Qnil;
}

static VALUE n_register_setting(VALUE self, VALUE group, VALUE name, VALUE args, VALUE sanitize) {
    ONLY_IN_INIT();
    plugin_string_t g = str_arg(group), n = str_arg(name), a = str_arg(args);
    uint32_t cb = NIL_P(sanitize) ? 0 : NUM2UINT(sanitize);
    hs_error e;
    if (!hyscribe_sdk_admin_register_setting(&g, &n, &a, NIL_P(sanitize) ? NULL : &cb, &e)) raise_sdk(&e);
    return Qnil;
}

static VALUE n_add_section(VALUE self, VALUE id, VALUE title, VALUE cb, VALUE page) {
    ONLY_IN_INIT();
    plugin_string_t i = str_arg(id), t = str_arg(title), p = str_arg(page);
    uint32_t c = NIL_P(cb) ? 0 : NUM2UINT(cb);
    hs_error e;
    if (!hyscribe_sdk_admin_add_section(&i, &t, NIL_P(cb) ? NULL : &c, &p, &e)) raise_sdk(&e);
    return Qnil;
}

static VALUE n_add_field(VALUE self, VALUE id, VALUE title, VALUE cb, VALUE page, VALUE section, VALUE args) {
    ONLY_IN_INIT();
    plugin_string_t i = str_arg(id), t = str_arg(title), p = str_arg(page), s = str_arg(section), a = str_arg(args);
    hs_error e;
    if (!hyscribe_sdk_admin_add_field(&i, &t, NUM2UINT(cb), &p, &s, &a, &e)) raise_sdk(&e);
    return Qnil;
}

static VALUE n_settings_fields(VALUE self, VALUE group) {
    plugin_string_t g = str_arg(group);
    plugin_list_u8_t out;
    hs_error e;
    if (!hyscribe_sdk_admin_settings_fields(&g, &out, &e)) raise_sdk(&e);
    return str_out((plugin_string_t){out.ptr, out.len});
}

/* do_settings_sections(): markup as a String, a callback as [number, json]. */
static VALUE n_sections(VALUE self, VALUE page) {
    plugin_string_t p = str_arg(page);
    hyscribe_sdk_admin_list_piece_t pieces;
    hyscribe_sdk_admin_sections(&p, &pieces);
    VALUE out = rb_ary_new_capa((long)pieces.len);
    for (size_t i = 0; i < pieces.len; i++) {
        hyscribe_sdk_admin_piece_t *piece = &pieces.ptr[i];
        if (piece->tag == HYSCRIBE_SDK_ADMIN_PIECE_MARKUP)
            rb_ary_push(out, rb_utf8_str_new((const char *)piece->val.markup.ptr, (long)piece->val.markup.len));
        else
            rb_ary_push(out, rb_assoc_new(UINT2NUM(piece->val.call.f0),
                                          rb_utf8_str_new((const char *)piece->val.call.f1.ptr, (long)piece->val.call.f1.len)));
    }
    hyscribe_sdk_admin_list_piece_free(&pieces);
    return out;
}

static VALUE n_db_prefix(VALUE self) {
    plugin_string_t out;
    hs_error e;
    if (!hyscribe_sdk_db_prefix(&out, &e)) raise_sdk(&e);
    return str_out(out);
}

static VALUE n_db_charset_collate(VALUE self) {
    plugin_string_t out;
    hs_error e;
    if (!hyscribe_sdk_db_charset_collate(&out, &e)) raise_sdk(&e);
    return str_out(out);
}

static VALUE n_db_delta(VALUE self, VALUE sql) {
    plugin_string_t q = str_arg(sql);
    plugin_list_string_t done;
    hs_error e;
    if (!hyscribe_sdk_db_delta(&q, &done, &e)) raise_sdk(&e);
    VALUE out = rb_ary_new_capa((long)done.len);
    for (size_t i = 0; i < done.len; i++) rb_ary_push(out, rb_utf8_str_new((const char *)done.ptr[i].ptr, (long)done.ptr[i].len));
    plugin_list_string_free(&done);
    return out;
}

static VALUE n_db_drop_table(VALUE self, VALUE name) {
    plugin_string_t n = str_arg(name);
    hs_error e;
    if (!hyscribe_sdk_db_drop_table(&n, &e)) raise_sdk(&e);
    return Qnil;
}

/* $wpdb->prepare( $sql, ...$values ) run: [columns, rows, rows_affected,
 * insert_id, last_error]; each row an Array of String or nil. */
static VALUE n_db_query(VALUE self, VALUE sql, VALUE values) {
    hs_values list = to_values(values);
    hyscribe_sdk_db_piece_t piece = {str_arg(sql), {list.len > 0, {list.ptr, list.len}}};
    hyscribe_sdk_db_list_piece_t statement = {&piece, 1};
    hyscribe_sdk_db_answer_t a;
    hs_error e;
    bool ok = hyscribe_sdk_db_query(&statement, &a, &e);
    free(list.ptr);
    if (!ok) raise_sdk(&e);
    VALUE columns = rb_ary_new_capa((long)a.f1.len), rows = rb_ary_new_capa((long)a.f2.len);
    for (size_t i = 0; i < a.f1.len; i++) rb_ary_push(columns, rb_utf8_str_new((const char *)a.f1.ptr[i].ptr, (long)a.f1.ptr[i].len));
    for (size_t r = 0; r < a.f2.len; r++) {
        VALUE row = rb_ary_new_capa((long)a.f2.ptr[r].len);
        for (size_t c = 0; c < a.f2.ptr[r].len; c++) {
            plugin_option_list_u8_t *cell = &a.f2.ptr[r].ptr[c];
            rb_ary_push(row, cell->is_some ? rb_utf8_str_new((const char *)cell->val.ptr, (long)cell->val.len) : Qnil);
        }
        rb_ary_push(rows, row);
    }
    VALUE error = a.f5.is_some ? rb_utf8_str_new((const char *)a.f5.val.ptr, (long)a.f5.val.len) : Qnil;
    VALUE out = rb_ary_new_from_args(5, columns, rows, ULL2NUM(a.f3), ULL2NUM(a.f4), error);
    hyscribe_sdk_db_answer_free(&a);
    return out;
}

#ifdef HYSCRIBE_THEME
/* ---- a classic theme's template tags and its template files ---- */

static VALUE n_templates(VALUE self, VALUE files) {
    ONLY_IN_INIT();
    files = rb_Array(files);
    long n = RARRAY_LEN(files);
    hyscribe_sdk_theme_setup_template_file_t *list = calloc((size_t)(n ? n : 1), sizeof *list);
    for (long i = 0; i < n; i++) list[i].file = str_arg(RARRAY_AREF(files, i));
    hyscribe_sdk_theme_setup_list_template_file_t all = {list, (size_t)n};
    hs_error e;
    bool ok = hyscribe_sdk_theme_setup_templates(&all, &e);
    free(list);
    if (!ok) raise_sdk(&e);
    return Qnil;
}

/* A template tag's output: markup the host made, or the text of a get_ tag. */
static VALUE n_print(VALUE self, VALUE name, VALUE args) {
    plugin_string_t n = str_arg(name);
    hs_values list = to_values(args);
    plugin_list_u8_t out;
    hs_error e;
    bool ok = hyscribe_sdk_template_print(&n, (hyscribe_sdk_template_list_value_t *)&list, &out, &e);
    free(list.ptr);
    if (!ok) raise_sdk(&e);
    return str_out((plugin_string_t){out.ptr, out.len});
}

static VALUE n_have_posts(VALUE self) { return hyscribe_sdk_template_have_posts() ? Qtrue : Qfalse; }
static VALUE n_the_post(VALUE self) { hyscribe_sdk_template_the_post(); return Qnil; }
#endif

static void define_native(void) {
    mHyScribe = rb_define_module("HyScribe");
    mNative = rb_define_module_under(mHyScribe, "Native");
    cJson = rb_define_class_under(mHyScribe, "Json", rb_cString);
    eError = rb_define_class_under(mHyScribe, "Error", rb_eStandardError);
    rb_define_module_function(mNative, "add_hook", n_add_hook, 5);
    rb_define_module_function(mNative, "add_shortcode", n_add_shortcode, 2);
    rb_define_module_function(mNative, "option_get", n_option_get, 1);
    rb_define_module_function(mNative, "option_update", n_option_update, 2);
    rb_define_module_function(mNative, "option_delete", n_option_delete, 1);
    rb_define_module_function(mNative, "conditional", n_conditional, 2);
    rb_define_module_function(mNative, "context_get", n_context_get, 2);
    rb_define_module_function(mNative, "user_can", n_user_can, 1);
    rb_define_module_function(mNative, "current_time", n_current_time, 2);
    rb_define_module_function(mNative, "rest_register", n_rest_register, 6);
    rb_define_module_function(mNative, "add_page", n_add_page, 6);
    rb_define_module_function(mNative, "register_setting", n_register_setting, 4);
    rb_define_module_function(mNative, "add_section", n_add_section, 4);
    rb_define_module_function(mNative, "add_field", n_add_field, 6);
    rb_define_module_function(mNative, "settings_fields", n_settings_fields, 1);
    rb_define_module_function(mNative, "sections", n_sections, 1);
    rb_define_module_function(mNative, "db_prefix", n_db_prefix, 0);
    rb_define_module_function(mNative, "db_charset_collate", n_db_charset_collate, 0);
    rb_define_module_function(mNative, "db_delta", n_db_delta, 1);
    rb_define_module_function(mNative, "db_drop_table", n_db_drop_table, 1);
    rb_define_module_function(mNative, "db_query", n_db_query, 2);
#ifdef HYSCRIBE_THEME
    rb_define_module_function(mNative, "templates", n_templates, 1);
    rb_define_module_function(mNative, "print", n_print, 2);
    rb_define_module_function(mNative, "have_posts", n_have_posts, 0);
    rb_define_module_function(mNative, "the_post", n_the_post, 0);
#endif
}

/* ---- the time stub of wasi_stubs.c ---- */

int64_t hs_ruby_time(void) {
    int64_t now = 0;
    if (wizer) return 0;
    hs_error e;
    if (!hyscribe_sdk_clock_time(&now, &e)) { hyscribe_sdk_types_sdk_error_free(&e); return 0; }
    return now;
}

/* ---- entries ---- */

enum { OP_BOOT, OP_INVOKE, OP_LIFECYCLE, OP_RENDER, OP_REPLAY };
static int op;
static uint32_t op_callback;
static exports_hyscribe_sdk_guest_list_value_t *op_args;
static const char *op_event;
static plugin_string_t op_previous;   /* upgrade's previous version */
static hs_value op_result;
static char *op_error;

static VALUE load(VALUE unused) {
    (void)unused;
    define_native();
    rb_eval_string(PRELUDE);
    rb_funcall(mHyScribe, rb_intern("__load"), 1, rb_utf8_str_new(PLUGIN, (long)strlen(PLUGIN)));
    return Qnil;
}

static VALUE call_invoke(VALUE unused) {
    (void)unused;
    VALUE args = rb_ary_new_capa((long)op_args->len);
    for (size_t i = 0; i < op_args->len; i++) rb_ary_push(args, from_value(&op_args->ptr[i]));
    VALUE out = rb_funcall(mHyScribe, rb_intern("__invoke"), 2, UINT2NUM(op_callback), args);
    hs_value v = to_value(out);
    if (v.f3.len) {   /* the host frees what it is handed */
        uint8_t *copy = malloc(v.f3.len);
        memcpy(copy, v.f3.ptr, v.f3.len);
        v.f3.ptr = copy;
    }
    op_result = v;
    return Qnil;
}

static plugin_string_t op_file;
static plugin_list_u8_t op_page;

static VALUE call_render(VALUE unused) {
    (void)unused;
    VALUE file = rb_utf8_str_new((const char *)op_file.ptr, (long)op_file.len);
    VALUE page = rb_funcall(mHyScribe, rb_intern("__render"), 1, file);
    StringValue(page);
    size_t len = (size_t)RSTRING_LEN(page);
    op_page.ptr = len ? malloc(len) : NULL;
    if (len) memcpy(op_page.ptr, RSTRING_PTR(page), len);
    op_page.len = len;
    return Qnil;
}

/* A pre-initialized module started Ruby and ran plugin.rb at build time,
 * without a host: init hands the host what plugin.rb registered then. */
static VALUE call_replay(VALUE unused) {
    (void)unused;
    rb_funcall(mHyScribe, rb_intern("__replay"), 0);
    return Qnil;
}

static VALUE call_lifecycle(VALUE unused) {
    (void)unused;
    VALUE previous = op_previous.ptr ? rb_utf8_str_new((const char *)op_previous.ptr, (long)op_previous.len) : Qnil;
    rb_funcall(mHyScribe, rb_intern("__lifecycle"), 2, ID2SYM(rb_intern(op_event)), previous);
    return Qnil;
}

static void keep_error(void) {
    VALUE err = rb_errinfo();
    rb_set_errinfo(Qnil);
    VALUE text = rb_funcall(err, rb_intern("full_message"), 0);
    op_error = strdup(StringValueCStr(text));
}

static int entry(int argc, char **argv) {
    (void)argc; (void)argv;
    int state = 0;
    if (!booted) {
        static char *args[] = {"ruby", NULL};
        static char **argvp = args;
        static int one = 1;
        VALUE base;
        ruby_init_stack(&base);
        ruby_sysinit(&one, &argvp);
        if ((state = ruby_setup()) != 0) {   /* ruby_init() would exit */
            VALUE err = rb_errinfo();
            VALUE text = NIL_P(err) ? rb_str_new_cstr("Ruby did not start") : rb_inspect(err);
            op_error = strdup(StringValueCStr(text));
            return 1;
        }
        /* What ruby_options() would do: the core methods written in Ruby
         * (Kernel#loop, Integer#times ...). No gems, no load path. */
        rb_call_builtin_inits();
        rb_protect(load, Qnil, &state);
        if (state) { keep_error(); return 1; }
        booted = 1;
    }
    if (op == OP_INVOKE) rb_protect(call_invoke, Qnil, &state);
    else if (op == OP_LIFECYCLE) rb_protect(call_lifecycle, Qnil, &state);
    else if (op == OP_RENDER) rb_protect(call_render, Qnil, &state);
    else if (op == OP_REPLAY) rb_protect(call_replay, Qnil, &state);
    if (state) keep_error();
    return 0;
}

static bool run(int what, plugin_string_t *err) {
    op = what;
    op_error = NULL;
    op_result = (hs_value){0};
    rb_wasm_rt_start(entry, 0, NULL);
    if (op_error) {
        err->ptr = (uint8_t *)op_error;
        err->len = strlen(op_error);
        return false;
    }
    return true;
}

bool exports_hyscribe_sdk_guest_init(plugin_string_t *err) {
    registering = 1;
    bool ok = run(booted ? OP_REPLAY : OP_BOOT, err);
    registering = 0;
    return ok;
}

static bool lifecycle(const char *event, plugin_string_t previous, plugin_string_t *err) {
    op_event = event;
    op_previous = previous;
    return run(OP_LIFECYCLE, err);
}

static const plugin_string_t NONE = {0, 0};
bool exports_hyscribe_sdk_guest_activate(plugin_string_t *err) { return lifecycle("activate", NONE, err); }
bool exports_hyscribe_sdk_guest_deactivate(plugin_string_t *err) { return lifecycle("deactivate", NONE, err); }
bool exports_hyscribe_sdk_guest_uninstall(plugin_string_t *err) { return lifecycle("uninstall", NONE, err); }

bool exports_hyscribe_sdk_guest_upgrade(plugin_string_t *previous, plugin_string_t *err) {
    bool ok = lifecycle("upgrade", *previous, err);
    plugin_string_free(previous);
    return ok;
}

bool exports_hyscribe_sdk_guest_invoke(uint32_t callback, exports_hyscribe_sdk_guest_list_value_t *args,
                                       exports_hyscribe_sdk_guest_value_t *ret, plugin_string_t *err) {
    op_callback = callback;
    op_args = args;
    bool ok = run(OP_INVOKE, err);
    exports_hyscribe_sdk_guest_list_value_free(args);
    if (ok) *ret = op_result;
    return ok;
}

#ifdef HYSCRIBE_THEME
bool exports_hyscribe_sdk_theme_guest_render(plugin_string_t *file, plugin_list_u8_t *ret, plugin_string_t *err) {
    op_file = *file;
    op_page = (plugin_list_u8_t){0};
    bool ok = run(OP_RENDER, err);
    plugin_string_free(file);
    if (ok) *ret = op_page;
    return ok;
}
#endif

#ifdef HYSCRIBE_PREINIT
/* The pre-initializer's entry (wasmtime-wizer, build.sh PREINIT=1): Ruby
 * started and plugin.rb run at build time, so an instance starts from the
 * snapshot. */
__attribute__((export_name("wizer-initialize"))) void hs_preinit(void) {
    plugin_string_t err = {0, 0};
    wizer = 1;
    if (!run(OP_BOOT, &err)) __builtin_trap();
    wizer = 0;
}
#endif
```

</details>

<details>
<summary>runtime/wasi_stubs.c</summary>

```c
/* SPDX-License-Identifier: Apache-2.0 OR MIT
 * The WASI preview 1 functions wasi-libc and Ruby import, defined inside
 * the module so the component imports nothing from WASI (the host links
 * none). No files, no sockets, no environment: output is dropped, every
 * path is refused, the wall clock is the host's, and random_get is a
 * PRNG seeded from the clock, NOT cryptographically secure. */
#include <stdint.h>
#include <string.h>

#define ESUCCESS 0
#define EBADF 8
#define ENOSYS 52
#define ENOTCAPABLE 76
#define I32 int32_t
#define I64 int64_t
#define W(name) __imported_wasi_snapshot_preview1_##name

extern int64_t hs_ruby_time(void);

I32 W(args_get)(I32 a, I32 b) { return ESUCCESS; }
I32 W(args_sizes_get)(I32 n, I32 size) { *(uint32_t *)n = 0; *(uint32_t *)size = 0; return ESUCCESS; }
I32 W(environ_get)(I32 a, I32 b) { return ESUCCESS; }
I32 W(environ_sizes_get)(I32 n, I32 size) { *(uint32_t *)n = 0; *(uint32_t *)size = 0; return ESUCCESS; }
I32 W(clock_res_get)(I32 id, I32 out) { *(uint64_t *)out = 1000; return ESUCCESS; }
static uint64_t mono = 1;
I32 W(clock_time_get)(I32 id, I64 precision, I32 out) {
  if (id == 0) { *(uint64_t *)out = (uint64_t)hs_ruby_time() * 1000000000ull; }
  else { mono += 1000; *(uint64_t *)out = mono; }
  return ESUCCESS;
}
I32 W(fd_advise)(I32 fd, I64 o, I64 l, I32 a) { return EBADF; }
I32 W(fd_allocate)(I32 fd, I64 o, I64 l) { return EBADF; }
I32 W(fd_close)(I32 fd) { return EBADF; }
I32 W(fd_datasync)(I32 fd) { return EBADF; }
I32 W(fd_fdstat_get)(I32 fd, I32 out) {
  if (fd < 0 || fd > 2) return EBADF;
  uint8_t *p = (uint8_t *)out;
  memset(p, 0, 24);
  p[0] = 2; /* character device */
  memset(p + 8, 0xff, 16); /* rights */
  return ESUCCESS;
}
I32 W(fd_fdstat_set_flags)(I32 fd, I32 f) { return EBADF; }
I32 W(fd_fdstat_set_rights)(I32 fd, I64 a, I64 b) { return EBADF; }
I32 W(fd_filestat_get)(I32 fd, I32 out) { return EBADF; }
I32 W(fd_filestat_set_size)(I32 fd, I64 s) { return EBADF; }
I32 W(fd_filestat_set_times)(I32 fd, I64 a, I64 m, I32 f) { return EBADF; }
I32 W(fd_pread)(I32 fd, I32 iov, I32 n, I64 off, I32 out) { return EBADF; }
I32 W(fd_prestat_get)(I32 fd, I32 out) { return EBADF; }
I32 W(fd_prestat_dir_name)(I32 fd, I32 p, I32 l) { return EBADF; }
I32 W(fd_pwrite)(I32 fd, I32 iov, I32 n, I64 off, I32 out) { return EBADF; }
I32 W(fd_read)(I32 fd, I32 iov, I32 n, I32 out) { if (fd == 0) { *(uint32_t *)out = 0; return ESUCCESS; } return EBADF; }
I32 W(fd_readdir)(I32 fd, I32 b, I32 l, I64 c, I32 out) { return EBADF; }
I32 W(fd_renumber)(I32 a, I32 b) { return EBADF; }
I32 W(fd_seek)(I32 fd, I64 off, I32 wh, I32 out) { return EBADF; }
I32 W(fd_sync)(I32 fd) { return EBADF; }
I32 W(fd_tell)(I32 fd, I32 out) { return EBADF; }
I32 W(fd_write)(I32 fd, I32 iovs, I32 n, I32 out) {
  if (fd < 1 || fd > 2) return EBADF;
  uint32_t total = 0;
  const uint32_t *iov = (const uint32_t *)iovs;
  for (I32 i = 0; i < n; i++) total += iov[2 * i + 1];
  *(uint32_t *)out = total; /* stdout and stderr are dropped */
  return ESUCCESS;
}
I32 W(path_create_directory)(I32 fd, I32 p, I32 l) { return ENOTCAPABLE; }
I32 W(path_filestat_get)(I32 fd, I32 f, I32 p, I32 l, I32 out) { return ENOTCAPABLE; }
I32 W(path_filestat_set_times)(I32 fd, I32 f, I32 p, I32 l, I64 a, I64 m, I32 fl) { return ENOTCAPABLE; }
I32 W(path_link)(I32 a, I32 b, I32 c, I32 d, I32 e, I32 f, I32 g) { return ENOTCAPABLE; }
I32 W(path_open)(I32 fd, I32 df, I32 p, I32 l, I32 o, I64 rb, I64 ri, I32 ff, I32 out) { return ENOTCAPABLE; }
I32 W(path_readlink)(I32 fd, I32 p, I32 l, I32 b, I32 bl, I32 out) { return ENOTCAPABLE; }
I32 W(path_remove_directory)(I32 fd, I32 p, I32 l) { return ENOTCAPABLE; }
I32 W(path_rename)(I32 a, I32 b, I32 c, I32 d, I32 e, I32 f) { return ENOTCAPABLE; }
I32 W(path_symlink)(I32 a, I32 b, I32 c, I32 d, I32 e) { return ENOTCAPABLE; }
I32 W(path_unlink_file)(I32 fd, I32 p, I32 l) { return ENOTCAPABLE; }
I32 W(poll_oneoff)(I32 i, I32 o, I32 n, I32 out) { return ENOSYS; }
_Noreturn void W(proc_exit)(I32 code) { __builtin_trap(); }
static uint64_t seed = 0x9E3779B97F4A7C15ull;
I32 W(random_get)(I32 buf, I32 len) {
  uint8_t *p = (uint8_t *)buf;
  if (seed == 0x9E3779B97F4A7C15ull) seed ^= (uint64_t)hs_ruby_time();
  for (I32 i = 0; i < len; i++) {
    seed ^= seed << 13; seed ^= seed >> 7; seed ^= seed << 17;
    p[i] = (uint8_t)(seed >> 24);
  }
  return ESUCCESS;
}
I32 W(sched_yield)(void) { return ESUCCESS; }
I32 W(sock_accept)(I32 fd, I32 f, I32 out) { return ENOSYS; }
I32 W(sock_recv)(I32 fd, I32 a, I32 b, I32 c, I32 d, I32 e) { return ENOSYS; }
I32 W(sock_send)(I32 fd, I32 a, I32 b, I32 c, I32 d) { return ENOSYS; }
I32 W(sock_shutdown)(I32 fd, I32 h) { return ENOSYS; }


/* mmap for Ruby's fiber pool and heap pages, from malloc: anonymous private
 * memory only, which is all Ruby asks for. wasi-libc's emulated mmap refuses
 * the MAP_STACK flag Ruby's fiber pool passes. Protection is not enforced.
 * Ruby may unmap part of a mapping (to align a heap page); a part is left
 * as it is, and only a whole mapping goes back to malloc. */
#include <stdlib.h>
#include <sys/mman.h>
#define MAPS 256
static struct { void *base; size_t len; } maps[MAPS];
void *mmap(void *addr, size_t len, int prot, int flags, int fd, off_t off) {
  if (fd != -1 || !(flags & MAP_ANONYMOUS) || (flags & MAP_FIXED) || len == 0) return MAP_FAILED;
  void *p = aligned_alloc(65536, (len + 65535) & ~(size_t)65535);
  if (!p) return MAP_FAILED;
  memset(p, 0, len);
  for (int i = 0; i < MAPS; i++)
    if (!maps[i].base) { maps[i].base = p; maps[i].len = len; break; }
  return p;
}
int munmap(void *addr, size_t len) {
  for (int i = 0; i < MAPS; i++)
    if (maps[i].base == addr && maps[i].len <= len) { free(addr); maps[i].base = 0; return 0; }
  return 0;
}
int mprotect(void *addr, size_t len, int prot) { return 0; }
int madvise(void *addr, size_t len, int advice) { return 0; }
```

</details>

<details>
<summary>test/plugin_test.rb</summary>

```ruby
# SPDX-License-Identifier: AGPL-3.0-or-later
# Runs prelude.rb and plugin.rb on a native Ruby with a fake host in place
# of the C bridge, then calls the plugin's callbacks as the host would.
#   ruby test/plugin_test.rb
require "minitest/autorun"

module HyScribe
  class Json < String; end
  class Error < StandardError; end

  # The fake host: what HyScribe::Native does in the component.
  module Native
    @calls = []
    @options = {}
    @conditionals = {}
    class << self
      attr_reader :calls, :options, :conditionals

      def method_missing(name, *args)
        @calls << [name, *args]
        nil
      end

      def respond_to_missing?(*) = true
      def option_get(name) = @options[name]
      def option_update(name, value) = (@options[name] = value; true)
      def conditional(name, _args) = @conditionals.fetch(name) { raise Error, "failed: no page is being rendered" }
      def user_can(_capability) = true
      def db_prefix = "wp_"
    end
  end
end

here = File.expand_path("..", __dir__)
TOPLEVEL_BINDING.eval(File.read("#{here}/runtime/prelude.rb"), "prelude.rb")
HyScribe.__load(File.read("#{here}/plugin.rb"))

class PluginTest < Minitest::Test
  def number(kind, name)
    call = HyScribe::Native.calls.find { |c| c[0] == kind && c.include?(name) }
    kind == :add_hook ? call[3] : call[2]
  end

  def test_the_content_adds_the_note_on_a_single_post_only
    HyScribe::Native.conditionals["is_singular"] = true
    assert_equal %(<p>Hi</p><p class="hello-note">Hello from HyScribe</p>),
                 HyScribe.__invoke(number(:add_hook, "the_content"), ["<p>Hi</p>"])
    HyScribe::Native.conditionals.delete("is_singular")
    assert_equal "<p>Hi</p>", HyScribe.__invoke(number(:add_hook, "the_content"), ["<p>Hi</p>"])
  end

  def test_the_shortcode_escapes_its_attribute
    atts = HyScribe::Json.new('{"name":"Ada <b>"}')
    assert_equal %(<span class="hello-shortcode">Hello, Ada &lt;b&gt;!</span>),
                 HyScribe.__invoke(number(:add_shortcode, "hello"), [atts, "", "hello"])
    assert_includes HyScribe.__invoke(number(:add_shortcode, "hello"), ["", "", "hello"]), "Hello, World!"
  end

  def test_the_greeting_route_answers_json
    route = HyScribe::Native.calls.find { |c| c[0] == :rest_register && c[2] == "/greeting" }
    assert_equal '{"greeting":"Hello from HyScribe"}', HyScribe.__invoke(route[4], [HyScribe::Json.new("{}")])
  end

  def test_json_reads_what_the_host_sends
    v = HyScribe::Json.decode('{"a":[1,2.5,true,null,"x\\u00e9\\ud83d\\ude00\\n"],"b":{}}')
    assert_equal({ "a" => [1, 2.5, true, nil, "xé\u{1F600}\n"], "b" => {} }, v)
    assert_raises(HyScribe::Error) { HyScribe::Json.decode('{"a":1') }
    assert_raises(HyScribe::Error) { HyScribe::Json.decode("[1] x") }
    assert_equal '{"k":["a\\"b",1,null]}', HyScribe::Json.encode({ k: ["a\"b", 1, nil] })
  end

  def test_the_settings_field_cleans_the_greeting
    assert_equal "Hi i& bye", clean_greeting(" Hi <i>& bye ")
  end
end
```

</details>

<details>
<summary>preinit/Cargo.toml</summary>

```toml
# SPDX-License-Identifier: Apache-2.0 OR MIT
[package]
name = "preinit"
version = "0.1.0"
edition = "2024"
publish = false

[dependencies]
wasmtime = { version = "=50.0.4", default-features = false, features = ["cranelift", "async", "runtime"] }
wasmtime-wizer = { version = "=50.0.4", features = ["wasmtime"] }

[workspace]
```

</details>

<details>
<summary>preinit/src/main.rs</summary>

```rust
// SPDX-License-Identifier: Apache-2.0 OR MIT
//! Pre-initializes a Ruby extension's core module with wasmtime-wizer:
//! runs `wizer-initialize` (Ruby started and plugin.rb run) with every SDK
//! import a trap, and writes the snapshot. preinit <in.wasm> <out.wasm> [MiB]
//! The memory is capped as the host caps an instance's (16 MiB unless
//! given), so Ruby collects garbage at start as it would there and the
//! snapshot's memory fits the manifest's `memory_mib`.
use std::future::Future;
use std::pin::pin;
use std::task::{Context, Poll, Waker};

use wasmtime::{Config, Engine, Linker, Store, StoreLimits, StoreLimitsBuilder};
use wasmtime_wizer::Wizer;

fn block_on<F: Future>(future: F) -> F::Output {
    let mut future = pin!(future);
    let mut cx = Context::from_waker(Waker::noop());
    loop {
        if let Poll::Ready(out) = future.as_mut().poll(&mut cx) {
            return out;
        }
    }
}

fn main() -> wasmtime::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let wasm = std::fs::read(&args[1])?;
    let config = Config::new();
    let engine = Engine::new(&config)?;
    let mib: usize = args.get(3).map_or(Ok(16), |n| n.parse())?;
    let limits = StoreLimitsBuilder::new().memory_size(mib << 20).build();
    let mut store: Store<StoreLimits> = Store::new(&engine, limits);
    store.limiter(|limits| limits);
    let snapshot = block_on(Wizer::new().run(&mut store, &wasm, async |store, module| {
        let mut linker = Linker::new(store.engine());
        linker.define_unknown_imports_as_traps(module)?;
        linker.instantiate_async(store, module).await
    }))?;
    std::fs::write(&args[2], snapshot)?;
    Ok(())
}
```

</details>

## Appendix B: the classic theme hyscribe-hello-classic-ruby

It uses `runtime/`, `wit/sdk.wit` and `build.sh` of Appendix A, unchanged. `LICENSE` is the AGPL notice.

<details>
<summary>hyscribe.ext.toml</summary>

```toml
[extension]
kind = "theme"
id = "hyscribe-hello-classic-ruby"
version = "0.1.0"
sdk = "0.9"
compatibility = "full"
license = "AGPL-3.0-or-later"
```

</details>

<details>
<summary>public/style.css</summary>

```css
/*
Theme Name: HyScribe Hello Classic (Ruby)
Author: Example Author
Description: A minimal classic theme for HyScribe whose index template is written in Ruby.
Version: 0.1.0
Requires at least: 7.0
Requires PHP: 8.1
License: AGPL-3.0-or-later
Text Domain: hyscribe-hello-classic-ruby
*/
body { font-family: system-ui, sans-serif; max-width: 42rem; margin: 2rem auto; padding: 0 1rem; }
```

</details>

<details>
<summary>theme.rb</summary>

```ruby
# SPDX-License-Identifier: AGPL-3.0-or-later
# HyScribe Hello Classic (Ruby): one template file, index.php, in Ruby.

template "index.php" do
  page = +<<~HTML
    <!DOCTYPE html>
    <html lang="en">
    <head>
    <meta charset="utf-8">
    <meta name="viewport" content="width=device-width, initial-scale=1">
    #{tag(:wp_head)}</head>
    <body #{tag(:body_class)}>
    #{tag(:wp_body_open)}<header><h1>#{text(:get_bloginfo, "name")}</h1></header>
    <main>
  HTML
  while have_posts
    the_post
    page << %(<article #{tag(:post_class)}><h2><a href="#{text(:get_permalink)}">#{text(:get_the_title)}</a></h2>\n)
    page << tag(:the_content) << "</article>\n"
  end
  page << "</main>\n" << tag(:wp_footer) << "</body>\n</html>\n"
end
```

</details>
