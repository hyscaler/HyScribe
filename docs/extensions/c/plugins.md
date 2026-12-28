# Writing a HyScribe plugin in C and C++

This guide builds one complete plugin, `hyscribe-hello-c`, from an empty folder to an installed, activated and tested extension, written in C. It has a content filter, a shortcode, a `wp_head` action, an option, a settings page, REST routes and a small table of its own. A short C++ plugin shows what changes for C++, and the last section builds a minimal classic theme in C. Every command and every output below comes from a real run: the plugin was built with wasi-sdk, packaged, installed into a HyScribe built from this repository (0.2.5 plus eleven later commits, SDK 0.8) over the default install fixture, activated, and each feature was checked over HTTP. The full source is in the [appendices](#appendix-a-the-full-source-of-hyscribe-hello-c).

You should know how WordPress plugins work and a little C. There is no C SDK: you generate bindings from the SDK's WIT file, and this guide adds a small helper header of about 280 lines on top of them. Other guides are listed in [Writing extensions](../README.md). The Rust guide, [Writing a plugin in Rust](../rust/plugins.md), has the SDK's own wrappers and test host, and its sections on the manifest, grants, limits and signing apply to C unchanged. This guide points to them instead of repeating them.

## What works today

- A C or C++ plugin is a first class citizen of the host: the `.hyx` is installed, approved, activated and run exactly as a Rust one is, with the same grants, limits and fault handling
- The host links no WASI. A component may import only `hyscribe:sdk` interfaces, and a component that imports `wasi:*` is refused at load. wasi-sdk's libc imports WASI when you call stdio, clocks and a few more. [Section 4](#4-keeping-wasi-out) shows how to link the libc for `malloc` and the string functions with nothing imported, and what to do when a C++ library pulls WASI in
- The example uses every kind of call a typical plugin needs: hooks, shortcodes, options, the settings API, REST routes, `dbDelta()`, prepared statements and the lifecycle exports
- Limit of the host as of v0.2.5, lifted since v0.2.6: a settings page whose form saves through `options.php` answers "The hello_settings options page is not in the allowed options list." The example therefore also saves its option through a REST route, as the Rust guide's example does on the same build. See [section 9](#9-options-and-a-settings-page)
- Limit of this guide: C has no SDK test host, so the helpers are tested natively and the rest is tested against a running HyScribe, see [section 13](#13-testing)

## 1. Prerequisites

- A C compiler for WebAssembly: [wasi-sdk](https://github.com/WebAssembly/wasi-sdk) 34.0, a clang with the WASI sysroot. It also provides `clang++`
- [wit-bindgen](https://github.com/bytecodealliance/wit-bindgen) 0.64.0, which writes the C bindings from a WIT file
- [wasm-tools](https://github.com/bytecodealliance/wasm-tools) 1.264.0, which turns the compiled core module into a component
- `zip` to package the `.hyx`, and a `cc` for the native tests
- A HyScribe to try the plugin on: a [release archive](https://github.com/hyscaler/HyScribe/releases), or a checkout built with `cargo build --release -p hyscribe`. Its default install needs a MariaDB or MySQL database, see [docs/operators/install.md](../../operators/install.md)
- The SDK's WIT file, [crates/hyscribe-ext/wit/sdk.wit](../../../crates/hyscribe-ext/wit/sdk.wit), copied into your project. It is Apache-2.0 OR MIT, so a plugin of any license can use it

The tools are single archives for Linux on x86-64. Download each into a folder of its own, check the digest, and unpack. These are the digests of the archives this guide was run with, so compare them with the release pages before you trust a newer one:

```
sha256sum wasi-sdk-34.0-x86_64-linux.tar.gz wit-bindgen-0.64.0-x86_64-linux.tar.gz wasm-tools-1.264.0-x86_64-linux.tar.gz
b761e3a0721dbae9c09a0059e5fdb2bf917d1b4a8a7b430fb3b5aafb0984b2c4  wasi-sdk-34.0-x86_64-linux.tar.gz
ae58fb92f6ceecff1d602105f18ef6e7c4f2f9f4e27125467057e8b9fe6c22d4  wit-bindgen-0.64.0-x86_64-linux.tar.gz
cd8f0476b2cf39b5ea938b1617cfd26b288323049ba623db111b49da718fd4a1  wasm-tools-1.264.0-x86_64-linux.tar.gz
```

```sh
base=https://github.com
curl -LO $base/WebAssembly/wasi-sdk/releases/download/wasi-sdk-34/wasi-sdk-34.0-x86_64-linux.tar.gz
curl -LO $base/bytecodealliance/wit-bindgen/releases/download/v0.64.0/wit-bindgen-0.64.0-x86_64-linux.tar.gz
curl -LO $base/bytecodealliance/wasm-tools/releases/download/v1.264.0/wasm-tools-1.264.0-x86_64-linux.tar.gz
for f in *.tar.gz; do d=tools/${f%.tar.gz}; mkdir -p "$d"; tar xf "$f" -C "$d" --strip-components=1; done

export WASI_SDK=$PWD/tools/wasi-sdk-34.0-x86_64-linux
export PATH=$PWD/tools/wit-bindgen-0.64.0-x86_64-linux:$PWD/tools/wasm-tools-1.264.0-x86_64-linux:$PATH
```

The commands in the rest of the guide assume `WASI_SDK` is set and the two tools are on `PATH`.

## 2. How a C plugin becomes a component

There are three steps, and `build.sh` in [section 12](#12-build-and-package) runs all of them:

```
sdk.wit  --wit-bindgen c-->  plugin.c, plugin.h, plugin_component_type.o
hello.c + plugin.c  --clang (wasm32-wasip1)-->  core.wasm   (a core module)
core.wasm  --wasm-tools component new-->  extension.wasm    (a component)
```

- `wit-bindgen c --world plugin` writes C for the SDK's `plugin` world: a declaration for every import, a function you define for every export, and the canonical ABI glue between them. `plugin_component_type.o` carries the world's type information, which `wasm-tools` reads to build the component, so it is linked in
- The target is `wasm32-wasip1`, not `wasm32-wasip2`. With `wasm32-wasip2` wasi-sdk builds a component itself and wires in the WASI worlds, which the host refuses. With `wasm32-wasip1` you get a plain core module and `wasm-tools component new` makes the component from it, with the imports you declared and nothing else
- The link flags are `-nostartfiles -Wl,--no-entry`: the module has no `main` and no `_start`. Every export is named by an attribute in `plugin.c`, so nothing else is exported
- `wasm-tools component new` is also the safety net for WASI: if the core module still imports `wasi_snapshot_preview1`, it stops with `module requires an import interface named wasi_snapshot_preview1`

## 3. Project layout

```
hyscribe-hello-c/
  hyscribe.ext.toml        the manifest
  LICENSE
  build.sh                 builds and packages the .hyx
  wit/sdk.wit              a copy of crates/hyscribe-ext/wit/sdk.wit
  src/hs.h                 the helper layer
  src/hello.c              the plugin
  test/helpers_test.c      native tests of the helpers
```

The bindings are generated by `build.sh` into a temporary folder every time and are not kept in the project. Generated code is cheap to rebuild and wrong to review.

## 4. Keeping WASI out

The brief version: link the libc, call only what needs no WASI, and check.

What the C library needs from WASI is not what you might expect. `malloc`, `free`, `realloc`, `strlen`, `memcpy`, `strdup`, `strcmp` and the rest of `<string.h>` and `<stdlib.h>` need nothing: wasi-libc's allocator grows memory with `memory.grow`, and the linker keeps only the objects you use. Stdio is the trap. Measured with this toolchain, one call to `snprintf` brought in `fd_write`, `fd_seek`, `fd_close` and `clock_time_get`, and so does anything else that reaches stdio, such as `printf` and `fputs`. By their nature, expect the same from clocks (`time`, `clock_gettime`: `clock_time_get`), the environment (`getenv`: `environ_get`), `exit` and `abort` (`proc_exit`), and files (`fopen`: the `path_*` and `fd_*` functions).

The example calls none of them, so its core module has no import outside `hyscribe:sdk`. A first draft used `snprintf` to build a JSON string, and that single call brought in four WASI imports; the sample builds its strings with its own string builder instead.

### Check what the module imports

```
$ wasm-tools print core.wasm | grep '(import' | grep -v hyscribe
$
```

No output means no WASI. When something is listed, find the call: `wasm-tools print core.wasm | grep -n 'call \$__wasi'` shows the libc function that calls it, and the function's name leads to the C call. The finished component can also be checked, `wasm-tools component wit extension.wasm`, which lists every import as an interface: all of them start with `hyscribe:sdk/`. `build.sh` runs this check and fails the build when it finds `wasi:`.

### When you cannot avoid it: stubs

C++ is the usual case: `std::string`, `std::vector` and the exception machinery link libc++, whose error paths print and abort. The imports are then real, but never called on a happy path. Define the few WASI functions in your own module, answering "bad file" or "not implemented". The linker binds the library's calls to your definitions and imports nothing:

```c
// wasi-stubs.c: compile it as C, never as C++
#include <stdint.h>
#define STUB(name) __imported_wasi_snapshot_preview1_##name
uint16_t STUB(fd_write)(int32_t fd, const void *iovs, int32_t n, void *written) { return 8; }
uint16_t STUB(fd_seek)(int32_t fd, int64_t off, int32_t whence, void *newoff) { return 8; }
uint16_t STUB(fd_close)(int32_t fd) { return 8; }
uint16_t STUB(clock_time_get)(int32_t id, int64_t precision, void *out) { return 52; }
```

These four are exactly what libc++'s `std::string` pulled in. A different library may need others, and the error tells which. The signatures are in wasi-libc's `<wasi/api.h>` of the sysroot: the symbol for a WASI function is `__imported_wasi_snapshot_preview1_<name>`. The full file and the C++ build are in [section 11](#11-c).

Two other ways exist and were not needed here. A WASI virtualizer such as `wasi-virt`, composed over the component, can deny every WASI call from outside. And a toolchain mode that imports nothing is what the Rust SDK uses (`no_std`). The stubs are the smallest of the three and fully visible in your source.

## 5. The bindings

`wit-bindgen c --world plugin --out-dir gen wit/sdk.wit` writes `plugin.h`, `plugin.c` and `plugin_component_type.o`. How the WIT maps to C, as it applies to this SDK:

| WIT | C |
| --- | --- |
| `interface hooks`, function `add` | `hyscribe_sdk_hooks_add(...)`, declared `extern`; you call it |
| `interface guest`, function `invoke` | `exports_hyscribe_sdk_guest_invoke(...)`; you define it |
| `result<T, E>` | the function returns `bool`: `true` for ok. The ok value and the error come back through trailing pointer parameters `ret` and `err` |
| `string` | `plugin_string_t { uint8_t *ptr; size_t len; }`. It has no terminating NUL |
| `list<T>` | a struct of `ptr` and `len`, such as `plugin_list_u8_t` |
| `option<T>` | in a parameter, a pointer that is `NULL` for none (`bool *maybe_autoload`); in a result, `{ bool is_some; T val; }` |
| `record`, `tuple` | a struct with the fields by name, or `f0`, `f1`... for a tuple |
| `variant` | a struct with `tag` and a union `val` |
| `value` (the SDK's PHP value) | `hyscribe_sdk_types_value_t { kind f0; int64_t f1; double f2; plugin_string_t f3; }`: the kind (null, boolean, int, float, text, json) then the field it reads |
| `sdk-error` | `tag` (denied 0, invalid 1, failed 2) and a string in `val` |

Useful helpers the generator writes: `plugin_string_set(&s, "literal")` points a string at a C string without copying, `plugin_string_dup(&s, "text")` and `plugin_string_dup_n(&s, ptr, len)` copy into a `malloc`ed buffer, and every type has a `_free` function, for example `hyscribe_sdk_types_value_free` and `plugin_list_u8_free`.

### Who frees what

This is the rule that C costs you and Rust does not.

| Where | Rule |
| --- | --- |
| Arguments to an import | Borrowed. The host copies what it keeps, so a string literal, a stack buffer or a `malloc`ed one are all fine, and you free your own after the call |
| Results of an import (`ret` and `err`) | Yours. Free with the type's `_free` function, or with `free()` on the buffer |
| Arguments of an export (`invoke`'s `args`) | Yours. The example frees them with `exports_hyscribe_sdk_guest_list_value_free` when the callback returns |
| Results of an export (`ret`, `err`) | Handed to the host, which frees them with `free()` when the call ends. Allocate them with `malloc`, `plugin_string_dup` or `realloc`, never with a static or a stack buffer. An empty string (`len` 0) is not freed |

Two facts make this cheaper than it sounds. A fresh instance serves every request and is dropped at its end, so a leak inside one callback costs nothing afterwards. And the instance has a memory limit (`memory_mib`, 16 by default, section 13 of the Rust guide), so a loop that leaks on every pass will meet it. The example frees what it allocates in loops and lets the small one-off strings of a callback go with the instance, which keeps the code short. A fresh instance also means no state survives between requests: a C `static` is set again every time, so keep nothing in globals that you expect to find next request. Use the host (options, transients, your own table) for that.

## 6. The helper layer

`src/hs.h` is the small idiomatic layer the sample uses. It is ordinary C, in `static inline` functions so there is no second source file to link. The pieces:

- `hs_cstr` and `hs_str` convert between the bindings' strings and C strings. `hs_fail` and `hs_why` fill an export's error string from a message or an `sdk-error`
- `hs_null`, `hs_bool`, `hs_int` and `hs_text` build `value`s
- `sb`, a growable string builder: `sb_add`, `sb_addn`, `sb_esc` (the escaping of `esc_html()` and `esc_attr()`), `sb_json` (a JSON string literal), and `hs_text_of` and `hs_json_of`, which hand a builder's buffer to the host as a value
- `json_get` and `json_string`: a small reader for the request and the shortcode attributes, which arrive as JSON. `json_get(obj, "params")` finds a member without parsing the rest, and `json_string` decodes the string at that place, escapes and surrogate pairs included. It is enough for parameters; a plugin that reads real documents should bring a real JSON library, which is plain C and links the same way
- `hs_add_filter` and `hs_add_action` (`add_filter()` and `add_action()`), `hs_get_option_text` (`get_option()`), `hs_is` (a conditional tag such as `is_singular()`), `hs_can` (`current_user_can()`) and `hs_rest_response` and `hs_rest_error` (`new WP_REST_Response` and `new WP_Error`)

Its source is in [Appendix A](#appendix-a-the-full-source-of-hyscribe-hello-c). `sb_esc` always escapes an ampersand. WordPress's `esc_html()` keeps an existing entity such as `&amp;`, so for text that already holds entities the two differ. The Rust SDK's `esc_html` matches PHP's on its test cases; if you need the exact function, call the host's through `context::get`.

## 7. The manifest

`hyscribe.ext.toml` sits at the top of the package. It is the same format as for any language, read strictly:

```toml
[extension]
kind = "plugin"
id = "hyscribe-hello-c"
version = "0.1.0"
sdk = "0.9"
replaces = "hyscribe-hello-c/hyscribe-hello-c.php"
replaces_versions = ">=0.1"
compatibility = "full"
license = "AGPL-3.0-or-later"
name = "HyScribe Hello (C)"
description = "A small example plugin in C: a content filter, a shortcode, a settings page, REST routes and a table."
author = "Example Author"
author_uri = "https://example.com/"
plugin_uri = "https://example.com/hyscribe-hello-c/"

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

Every key, table and grant is described in sections 3 of the [Rust guide](../rust/plugins.md#3-the-manifest) and in [docs/EXTENSIONS.md](../../EXTENSIONS.md#manifest). Ask for the least that works: this plugin needs one option, two hooks, one shortcode, one REST namespace and one table.

## 8. Hooks and a shortcode

A plugin has two entry points. `init` runs once when the package loads and registers everything; `invoke` runs a callback by number, in a fresh instance, for every request. Numbers are an `enum` in C, the same job as the SDK's `callbacks!` macro:

```c
enum { CB_CONTENT, CB_HEAD, CB_SHORTCODE, /* ... */ CB_COUNT };

typedef bool (*callback_fn)(const hs_args *args, hs_value *ret, plugin_string_t *err);

static const callback_fn callbacks[CB_COUNT] = {
    [CB_CONTENT] = content, [CB_HEAD] = head, [CB_SHORTCODE] = shortcode, /* ... */
};

bool exports_hyscribe_sdk_guest_invoke(uint32_t callback, exports_hyscribe_sdk_guest_list_value_t *args,
                                       exports_hyscribe_sdk_guest_value_t *ret, plugin_string_t *err) {
    if (callback >= CB_COUNT || !callbacks[callback]) return hs_fail(err, "no such callback");
    bool ok = callbacks[callback](args, ret, err);
    exports_hyscribe_sdk_guest_list_value_free(args);
    return ok;
}
```

`init` adds the hooks, as `add_filter()` and `add_action()` do, with the hook, the callback number, the priority and the number of accepted arguments. A hook the manifest does not list refuses the whole component at load:

```c
bool exports_hyscribe_sdk_guest_init(plugin_string_t *err) {
    if (!hs_add_filter("the_content", CB_CONTENT, 20, 1, err)) return false;
    if (!hs_add_action("wp_head", CB_HEAD, 10, 0, err)) return false;
    /* ... */
}
```

A filter gets the value as its first argument and answers the new value. An action that prints (`wp_head`, `wp_footer`) prints the string its callback answers, where it runs:

```c
static bool content(const hs_args *args, hs_value *ret, plugin_string_t *err) {
    char *html = first_arg(args);
    if (!html) { *ret = hs_null(); return true; }
    sb out = {0};
    sb_add(&out, html);
    free(html);
    if (hs_is("is_singular")) {
        char *g = greeting();
        sb_add(&out, "<p class=\"hello-note\">");
        sb_esc(&out, g);
        sb_add(&out, "</p>");
        free(g);
    }
    *ret = hs_text_of(&out);
    return true;
}
```

- `hs_is("is_singular")` is `context::conditional`, the conditional tag of the page being rendered
- The text a builder hands over is `malloc`ed, so the host can free it
- A callback that returns `false` is logged and the value stays as it was ([section 15](#15-debugging-and-limits))
- Escape what you add: `sb_esc` for text in markup and for attribute values

The shortcode is registered in `init` with `hyscribe_sdk_shortcodes_add`, a tag the manifest lists. The callback gets the attributes as JSON, the enclosed content and the tag:

```c
static bool shortcode(const hs_args *args, hs_value *ret, plugin_string_t *err) {
    char *atts = first_arg(args);
    char *name = atts ? json_string(json_get(atts, "name")) : NULL;
    sb out = {0};
    sb_add(&out, "<span class=\"hello-shortcode\">Hello, ");
    sb_esc(&out, name ? name : "World");
    sb_add(&out, "!</span>");
    free(atts);
    free(name);
    *ret = hs_text_of(&out);
    return true;
}
```

A post containing `[hello name="Ada <b>"]` and `[hello]` renders:

```html
<span class="hello-shortcode">Hello, Ada &lt;b&gt;!</span>
<span class="hello-shortcode">Hello, World!</span>
```

When a shortcode has no attributes the host sends an empty JSON array, and `json_get` answers `NULL` for anything that is not an object, so the default name is used.

### Page context on `template_redirect`

The page context answers on `template_redirect` as well, before any template renders, and in a REST request, over the request's main query as PHP answers there. On `template_redirect` the conditional tags (`is_embed()`, `is_singular()`, `is_404()` and the rest), the request URI, the locale and `is_user_logged_in()` are what PHP's are at that point, `get_the_ID()` is the main query's first post and `in_the_loop()` is false. In a REST request, which PHP serves before its main query runs, the conditional tags are false and `get_the_ID()` is the post being prepared. What is enqueued on `template_redirect` prints on the page that follows; nothing prints there itself, and a database read that fails there fails its call, not the request. The hook goes in the manifest's `[hooks] actions`. Not wrapped beyond the conditionals: `hs_is("is_embed")` is `context::conditional`, and the values (`REQUEST_URI`, `get_locale`, `home_url`) are `hyscribe_sdk_context_get` with the name as its first argument. The `rewrite` interface that ends a request is not wrapped; call the generated `hyscribe_sdk_rewrite_respond`.

## 9. Options and a settings page

`hs_get_option_text` is `get_option()` for a name the manifest lists. It answers a new C string, or `NULL` when the option is not set or is not text:

```c
static char *greeting(void) {
    char *saved = hs_get_option_text(OPTION);
    if (saved && *saved) return saved;
    free(saved);
    return strdup(DEFAULT_GREETING);
}
```

`hyscribe_sdk_options_update` is `update_option()`. Its third parameter is the optional autoload flag, `NULL` for none.

The settings API is the SDK's `admin` interface, called in `init` with WordPress's names and argument order:

```c
hyscribe_sdk_admin_page_t page = {
    {true, hs_str("options-general.php")}, hs_str("HyScribe Hello (C)"), hs_str("HyScribe Hello (C)"),
    hs_str("manage_options"), hs_str(PAGE), CB_SETTINGS_PAGE, hs_str(""), {false, 0}
};
hyscribe_sdk_admin_add_page(&page, &ae);                              /* add_options_page() */
hyscribe_sdk_admin_register_setting(&group, &option, &type, &sanitize_cb, &ae);
hyscribe_sdk_admin_add_section(&id, &title, &section_cb, &page_slug, &ae);
hyscribe_sdk_admin_add_field(&option, &title, CB_FIELD, &page_slug, &id, &field_args, &ae);
```

- `add_page` with a `parent` is `add_submenu_page()` and with none `add_menu_page()`. The page appears where PHP would show it, here at `/hs-admin/options-general?page=hyscribe-hello-c`, and the host checks the capability before your callback runs
- The `register_setting` group is your own, never one of core's, and the option must be in the manifest's `options`. The sanitize callback gets the saved text and answers the clean text
- The page callback prints the form. `hyscribe_sdk_admin_settings_fields` answers the group's hidden fields with the nonce, and `hyscribe_sdk_admin_sections` answers the sections as pieces, which are either the host's markup or one of your own callbacks to run. The Rust SDK does the loop for you; in C it is ten lines, `settings_sections` in the sample

The page as served, after saving a greeting through the REST route of the next section:

```html
<div class="wrap"><h1>HyScribe Hello (C)</h1><form method="post" action="options"><input type='hidden' name='option_page' value='hello_settings' />...<h2 id="wp-settings-section-hello_main-1">Greeting</h2>
<p>The note added below every post.</p><table class="form-table" role="presentation"><tr><th scope="row"><label for="hello_greeting">Greeting</label></th><td><input type="text" class="regular-text" id="hello_greeting" name="hello_greeting" value="Hi i&amp; bye"></td></tr></table>...</form></div>
```

On the HyScribe this guide was run with, posting the form to `options.php` answers `Error: The hello_settings options page is not in the allowed options list.`: saving an extension's settings group works since v0.2.6, as the [Rust guide](../rust/plugins.md#6-options-and-a-settings-page) notes. The page renders and has its nonce, and the option is saved by the REST route below.

### Options in `init` and cron

Not wrapped yet: `hs.h` has no cron helper, so call the generated binding. `cron` in `sdk.wit` has three functions: `schedule(timestamp, recurrence, hook, args)` (`wp_schedule_event()`, or `wp_schedule_single_event()` without a recurrence), `unschedule(hook, args)` (`wp_clear_scheduled_hook()`, answering the number of events removed) and `next(hook, args)` (`wp_next_scheduled()`). `wit-bindgen c` writes them as `hyscribe_sdk_cron_schedule`, `hyscribe_sdk_cron_unschedule` and `hyscribe_sdk_cron_next`, with the shapes of section 5's table: the `option` recurrence is a pointer that is `NULL` for none, `args` a list of `value`s (an empty list for no arguments), `schedule` and `unschedule` return `bool` with the error through the trailing pointer, and `next` answers an `option` of the timestamp. Read their exact prototypes in `gen/plugin.h`, and free what they return as section 5 says. The hook must be in the manifest's `[hooks] actions` and must not be a core hook. The service's cron then fires each due event of that hook to the callback registered for it, in an action with no user, with the event's arguments, and counts the run against the extension's limits. A recurrence is one `wp_get_schedules()` knows (`hourly`, `twicedaily`, `daily`, `weekly`), the timestamp is in seconds, and a duplicate single event is left out without an error, as in PHP. The events are WordPress's own `cron` option, so switching back to PHP finds them.

`hs_get_option_text`, and any other call of the host, is also served in `init`, where the host loads the package again once an option read there changes.

## 10. REST routes, a table and the lifecycle

### Routes

`hyscribe_sdk_rest_register` is `register_rest_route()`, in a namespace the manifest grants. The permission callback is required and runs first. The sample registers four routes with a small `route()` helper:

```c
route("/greeting", "GET",  CB_GREETING,     CB_OPEN,       "{}", err)
route("/greeting", "POST", CB_GREETING_SET, CB_CAN_MANAGE, greeting_args, err)
route("/log",      "GET",  CB_LOG_LIST,     CB_CAN_MANAGE, "{}", err)
route("/log",      "POST", CB_LOG_ADD,      CB_CAN_MANAGE, message_args, err)
```

- The last argument is each parameter's schema as JSON, checked before your callback runs, with WordPress's error shapes (`rest_missing_callback_param`)
- A callback gets the request as one JSON value: `method`, `route`, `params`, `content_type` and `body`. The `param()` helper of the sample is `json_string(json_get(json_get(request, "params"), name))`
- A permission callback is a normal callback: `CB_OPEN` answers `true`, `CB_CAN_MANAGE` answers `hs_can("manage_options")`, which is `current_user_can()` for the REST API's user. Core's cookie and `wp_rest` nonce check is done for you
- `hs_rest_response(status, data_json)` is `new WP_REST_Response`, `hs_rest_error(code, message, status)` is `new WP_Error`

```c
static bool greeting_route(const hs_args *args, hs_value *ret, plugin_string_t *err) {
    char *g = greeting();
    sb data = {0};
    sb_add(&data, "{\"greeting\":");
    sb_json(&data, g);
    sb_add(&data, "}");
    *ret = hs_rest_response(200, data.p);
    free(g);
    free(data.p);
    return true;
}
```

`hs_rest_response` copies the data into the response it builds, so `data` is freed right after. On a site with plain permalinks, call a route as `/index.php?rest_route=/hello/v1/greeting`.

### The table

An extension keeps its own tables through the SDK's `db` interface, checked on the host against `[database]` (ADR 0025). You create the table in `activate` (and `upgrade`) with `hyscribe_sdk_db_delta`, the port of `dbDelta()`, which wants each field on a line of its own and two spaces after `PRIMARY KEY`:

```c
sb_add(&sql, "CREATE TABLE ");
sb_addn(&sql, (const char *)prefix.ptr, prefix.len);
sb_add(&sql, TABLE " (\n  id bigint(20) unsigned NOT NULL AUTO_INCREMENT,\n"
             "  created datetime NOT NULL DEFAULT '0000-00-00 00:00:00',\n"
             "  message varchar(200) NOT NULL DEFAULT '',\n  PRIMARY KEY  (id)\n) ");
sb_addn(&sql, (const char *)collate.ptr, collate.len);
sb_add(&sql, ";");
```

`hyscribe_sdk_db_prefix` is `$wpdb->prefix` and `hyscribe_sdk_db_charset_collate` is `$wpdb->get_charset_collate()`.

Statements go through `hyscribe_sdk_db_query`, which takes a statement as a list of pieces. A piece is a query with its values kept apart, as `$wpdb->prepare()` keeps them: the host rebuilds the statement with the values bound, so a value never becomes SQL text. The Rust SDK's `Db` type wraps this; in C you build the piece yourself:

```c
hs_value values[2] = {now, hs_text(message)};
hyscribe_sdk_db_piece_t piece = {hs_str(sql.p), {true, {values, 2}}};   /* "INSERT ... VALUES (%s, %s)" */
hyscribe_sdk_db_list_piece_t statement = {&piece, 1};
hyscribe_sdk_db_answer_t answer;
bool ok = hyscribe_sdk_db_query(&statement, &answer, &e);
```

The answer is `last_query`, the column names, the rows (each cell its bytes, or `is_some` false for `NULL`), `rows_affected`, `insert_id` and the server's `last_error`. The sample reads `insert_id` (`answer.f4`) for the 201 answer and the rows for the list. A statement that names a table or column outside the manifest is refused. `hyscribe_sdk_db_delta` runs only in `activate`, `upgrade` and `uninstall`, and `hyscribe_sdk_db_drop_table` only in `uninstall`.

Input to the log is cut down first: the route's schema says `message` is a required string, `wp_strip_all_tags` (the host's, through `hyscribe_sdk_context_get`) removes markup, the text is cut to 200 bytes and an empty result is answered with `hello_empty` (400).

### The lifecycle

| Export | When it runs | What the example does |
| --- | --- | --- |
| `init` | Each time the package loads, once | Registers everything |
| `activate` | Where PHP fires `activate_{$plugin}` | Creates the table with `dbDelta()` |
| `deactivate` | Where PHP fires `deactivate_{$plugin}` | Nothing. Deactivation keeps tables and options |
| `upgrade(previous)` | The first request a new version of an active plugin serves | Runs `dbDelta()` again |
| `uninstall` | Before `hyscribe plugin delete` removes the files | Deletes the option and drops the table |

All six functions must be defined, even the empty ones, or the link fails. `hyscribe plugin delete hyscribe-hello-c --keep-data` skips `uninstall`.

## 11. C++

C++ uses the same bindings. `wit-bindgen c` writes C, which is also what a C++ program calls, so the generated files stay C and your code is C++:

- Compile `plugin.c` and the stubs with `clang` as C, and your own files with `clang++`. Compiling the generated file as C++ works with a warning, but a separate step keeps it exactly as the generator wrote it
- Include `plugin.h` inside `extern "C" { }`, and define each export with C linkage: `extern "C" bool exports_hyscribe_sdk_guest_init(plugin_string_t *err) { ... }`
- Build with `-fno-exceptions -fno-rtti`. Exceptions need an unwinder the component does not carry, and a thrown exception would end as a trap, a counted fault
- Link the stubs of [section 4](#when-you-cannot-avoid-it-stubs). Without them `std::string` imports four WASI functions and `wasm-tools component new` refuses the module
- `hs.h` is written as C and does not compile as C++ (it relies on C's implicit conversion from `void *`). For C++ write the same helpers over `std::string` and RAII wrappers, which is where C++ pays off. The sample below does the minimum

The C++ plugin of [Appendix C](#appendix-c-the-c-plugin-hyscribe-hello-cpp) adds a paragraph to `the_content` with a `std::string`, and builds with:

```sh
S="--target=wasm32-wasip1 --sysroot=$WASI_SDK/share/wasi-sysroot -Os"
$WASI_SDK/bin/clang $S -c -Igen gen/plugin.c -o plugin.o
$WASI_SDK/bin/clang $S -c wasi-stubs.c -o stubs.o
$WASI_SDK/bin/clang++ $S -fno-exceptions -fno-rtti -nostartfiles -Wl,--no-entry -Wl,--strip-all \
  -Igen hello.cpp plugin.o stubs.o gen/plugin_component_type.o -o core.wasm
wasm-tools component new core.wasm -o extension.wasm
```

Installed and activated like the C plugin, a post's content gained `<p>from C++</p>`. Its component is 35,368 bytes. Libraries that need more of the C++ runtime (iostreams, locales, threads) pull in many more WASI calls; stub what a happy path touches and keep those out of the plugin.

## 12. Build and package

`build.sh` in the example runs the three steps and zips the result. A `.hyx` is a zip with the manifest, the component and the files at the top, nothing else, as in [section 11 of the Rust guide](../rust/plugins.md#11-build-and-package):

```sh
#!/bin/sh
# Builds hyscribe-hello-c and packages it as hyscribe-hello-c-<version>.hyx.
#   ./build.sh [out folder]    (the current folder by default)
# Needs: WASI_SDK (the wasi-sdk folder), wit-bindgen and wasm-tools on PATH, and zip.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
out=${1:-$PWD}
id=hyscribe-hello-c
version=$(sed -n 's/^version = "\(.*\)"/\1/p' "$here/hyscribe.ext.toml" | head -n 1)
: "${WASI_SDK:?set WASI_SDK to the wasi-sdk folder}"

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

# 1. Bindings for the plugin world. They are generated, never committed.
wit-bindgen c --world plugin --out-dir "$work/gen" "$here/wit/sdk.wit" >&2

# 2. The core module. The libc is linked for malloc and the string functions only;
#    no startup files and no entry point, so nothing imports WASI.
"$WASI_SDK/bin/clang" --target=wasm32-wasip1 --sysroot="$WASI_SDK/share/wasi-sysroot" \
  -Os -Wall -Wextra -nostartfiles -Wl,--no-entry -Wl,--strip-all \
  -I"$work/gen" -I"$here/src" \
  "$here/src/hello.c" "$work/gen/plugin.c" "$work/gen/plugin_component_type.o" \
  -o "$work/core.wasm" >&2

# 3. The component. It must import only hyscribe:sdk interfaces.
wasm-tools component new "$work/core.wasm" -o "$work/extension.wasm" >&2
if wasm-tools component wit "$work/extension.wasm" | grep -q 'wasi:'; then
  echo "the component imports WASI; the host refuses it" >&2
  exit 1
fi

cp "$here/hyscribe.ext.toml" "$here/LICENSE" "$work/"
mkdir -p "$out"
hyx="$(cd "$out" && pwd)/$id-$version.hyx"
rm -f "$hyx"
# No folder entries and no extra attributes: only the files.
(cd "$work" && zip -q -X -D "$hyx" hyscribe.ext.toml extension.wasm LICENSE)
echo "$hyx"
sha256sum "$hyx" >&2
```

- `-Os` and `--strip-all` keep the component small. `-Wall -Wextra` is on: the build has no warnings, and the helpers are `static inline` so the ones a plugin does not use cost nothing
- `mktemp -d` follows `TMPDIR`; set it to a folder in memory (`/dev/shm` on Linux) to keep intermediate files off the disk
- The zip rules are the Rust guide's: stored or deflate entries, no folder entries, no extra attributes, at most 64 MiB for one entry
- The plugin has no `public/` folder, so the example uses no stylesheet file

```
$ ./build.sh out
/path/out/hyscribe-hello-c-0.1.0.hyx
a13de2f5fb060d448749780e9f0f48e29f795e70c204c718342bc53820a4a850  /path/out/hyscribe-hello-c-0.1.0.hyx
$ unzip -l out/hyscribe-hello-c-0.1.0.hyx
      666  hyscribe.ext.toml
    44006  extension.wasm
      356  LICENSE
```

The SHA-256 changes with every build, since the zip records file times. It is what a signature binds.

## 13. Testing

C has no SDK test host, so there are two levels.

The helpers are plain C and are tested natively. `test/helpers_test.c` checks the JSON reader (nested objects, escapes, surrogate pairs, cut and wrong-typed input), `sb_esc` and `sb_json`, with AddressSanitizer and UBSan on, and needs neither WebAssembly nor a host:

```
$ mkdir gen && wit-bindgen c --world plugin --out-dir gen wit/sdk.wit
$ cc -std=c11 -Wall -Wextra -fsanitize=address,undefined -Igen -Isrc test/helpers_test.c -o helpers_test && ./helpers_test
ok
```

The bindings header is only needed for the type names, and the program does not call an import, so it links without the host. Keep your logic in functions that take plain C types and call the SDK only at the edges, and more of the plugin can be tested this way.

Everything that calls the host is tested against a running HyScribe, as in the next section. Parsers you write for input deserve a fuzzer: build the JSON reader with `clang -fsanitize=fuzzer,address` natively and feed it bytes. The project fuzzes every parser of untrusted input.

## 14. Install, activate and check

HyScribe needs a `.env` in its folder with the database and the eight keys and salts, as in [section 12 of the Rust guide](../rust/plugins.md#12-install-and-activate). Then:

```
$ ./hyscribe plugin install --unsigned out/hyscribe-hello-c-0.1.0.hyx
Installed HyScribe Hello (C) 0.1.0 into plugins/hyscribe-hello-c/, standing in for hyscribe-hello-c/hyscribe-hello-c.php, unsigned (no signature out/hyscribe-hello-c-0.1.0.hyx.minisig beside it).
It asks for:
  hooks: Hooks, its actions, filters and shortcodes
  ...
Decide its permissions with `hyscribe plugin grants hyscribe-hello-c` or on its Permissions screen, and activate it from the Plugins screen.
```

The package is read and its component loaded once, with its grants and its `init` run, so a package that does not load changes nothing. Signing for your own site and the registry are the same as for any language, see [the Rust guide](../rust/plugins.md#what-signing-means-for-you).

### Activate

Activation is on the Plugins screen, `/hs-admin/plugins`, as an administrator, after its permissions are decided on its Permissions screen, which activation opens, or with `./hyscribe plugin grants <id> --approve-all` (ADR 0032). Without a browser, decide them with that command, then log in at `/hs-login` and follow the Activate link, which carries a nonce:

```sh
B=http://127.0.0.1:18271
curl -s -o /dev/null -c jar -b 'hyscribe_test_cookie=WP%20Cookie%20check' \
  --data-urlencode log=admin --data-urlencode pwd=reference-only-password -d testcookie=1 "$B/hs-login"
url=$(curl -s -b jar "$B/hs-admin/plugins" | grep -o 'href="[^"]*action=activate[^"]*hyscribe-hello-c[^"]*"' \
  | head -1 | sed 's/href="//;s/"$//;s/&#038;/\&/g;s/&amp;/\&/g')
curl -s -o /dev/null -w '%{http_code}\n' -b jar "$B/hs-admin/$url"     # 302 to ...plugins?activate=true
```

The user and password are the default install fixture's. The administrator's REST nonce is in `wpApiSettings` on any hs-admin page: `N=$(curl -s -b jar "$B/hs-admin/" | grep -o '"nonce":"[0-9a-f]*"' | head -1 | cut -d'"' -f4)`.

### What was checked

With a post containing `[hello name="Ada <b>"] and [hello]` on a default install:

| Feature | Result |
| --- | --- |
| `the_content` filter | `<p class="hello-note">Hello from HyScribe</p>` after a single post's content, and not on the home page's list of posts |
| Shortcode | Escaped output as in section 8 |
| `wp_head` action | `<meta name="hello-plugin" content="0.1.0">` in the head |
| `GET /hello/v1/greeting` as a visitor | `{"greeting":"Hello from HyScribe"}` |
| `POST /hello/v1/greeting` as the administrator, with the `X-WP-Nonce`, body `{"greeting":"Hi <i>& bye"}` | 200 `{"greeting":"Hi i& bye"}`: the sanitizer took the angle brackets out. As a visitor 401 `rest_forbidden` |
| `POST /hello/v1/log` with `{"message":"first <b>entry</b>"}` | 201 `{"id":1}`; an empty message 400 `hello_empty`; a missing one 400 `rest_missing_callback_param` |
| `GET /hello/v1/log` as the administrator | `[{"id":1,"created":"2026-12-11 05:00:52","message":"first entry"}]`; as a visitor 401 |
| Settings page | Renders under Settings with the group's nonce and the saved value, escaped (the save through `options.php` is the limit of section 9) |
| Deactivate, then `plugin delete` | Table and option dropped by `uninstall`: `Deleted plugins/hyscribe-hello-c/ and 1 kept package(s).` |

### Size and speed

Measured on the build of this repository, over the fixture database, on one machine, with `curl` against a local server (so the figures include the HTTP round trip and are for comparison, not benchmarks):

| | C plugin | Notes |
| --- | --- | --- |
| Component (`extension.wasm`) | 44,006 bytes (43 KiB) | The Rust example is about 160 KiB according to its guide; it was not rebuilt for this comparison |
| Package (`.hyx`) | 16,567 bytes | |
| C++ plugin, one filter | 35,368 bytes | Includes libc++'s `std::string` and its allocator paths |
| Classic theme in C | 22,420 bytes | [Section 17](#17-themes-in-c) |
| First plugin request after the server starts | about 29 ms | The host compiles the component then; later requests do not |
| `GET /hello/v1/greeting`, warm | 0.6 to 0.8 ms | Core's REST index in the same run: 0.2 ms |
| 300 sequential `curl` calls to that route | 2.3 ms each | Core's `/wp/v2/types/post`: 1.9 ms each |

A call costs the host a fresh instance plus the callback, about 0.4 ms here for a route that reads an option. The per-call cost against the Rust example was not measured in this run; the instance is the same kind, so the difference should be the work the callback does.

## 15. Debugging and limits

The host logs on its error output, which a service writes to `logs/hyscribe.log`, one line for each trouble with the extension, the route or hook, the callback number and the cause. A callback that returns `false` with an error string is logged with that string, so the helpers `hs_fail` and `hs_why` are your debugging: put context into the message. The SDK errors, the faults (a trap, a timeout, a memory limit, three in ten minutes disables the plugin) and the limits (`call_ms` 50, `request_ms` 250, `memory_mib` 16 and the database ones) are the same as for Rust, see [sections 13 and 14 of the Rust guide](../rust/plugins.md#13-debugging).

What C adds:

- A write outside a buffer, a use after free or a double free corrupts the instance's memory and ends as a trap, which is a counted fault. It cannot reach the host or another request, because the sandbox holds, but the plugin is switched off after three. Run the helpers under AddressSanitizer natively (section 13) and build with `-Wall -Wextra`
- Allocation failure: `malloc` answers `NULL` when `memory_mib` is reached. The sample does not check every call; a plugin that handles large inputs should
- Integer overflow in sizes you compute from request data is the classic C hole. `sb_reserve` multiplies a length by two, which cannot overflow for strings under the 16 MiB instance
- `assert` and `abort` end in a trap; `printf` to stderr goes nowhere (no stub writes anything). Log through the error string instead

## 16. Security rules for C authors

The rules of [the Rust guide](../rust/plugins.md#14-security-rules-for-authors) apply: escape what you build, treat every input as untrusted, check capabilities in the permission callback, use nonces, never build SQL by string, and ask for the least. The ones that need care in C:

- **Escape output you build.** Use `sb_esc` for text and attribute values. The sample escapes the greeting in the filter, the shortcode's name and the settings field
- **Never build SQL by concatenating values.** Put `%s` and `%d` in the query and the values in the piece's list, as `log_add` does. The table name is the only thing concatenated, and it comes from the prefix and a constant
- **No unbounded copies.** No `strcpy`, `sprintf` or `gets`. Use the string builder, or `memcpy` with a length you checked. The bindings' strings carry lengths and no NUL, so copy with `hs_cstr` before using the C string functions on them
- **Check lengths of what you cut.** `log_add` cuts a message at 200 bytes, which can end inside a UTF-8 character. The database column refuses text it cannot store; use the host's functions for character-aware cuts when that matters
- **Validate JSON structure you rely on.** `json_get` answers `NULL` for anything that is not the object you expected; handle it
- **No `unsafe`** has no meaning in C, so the sandbox is your only one: the component has no filesystem or network, only the SDK's calls. Outbound requests go through the `http` interface to hosts in `[http]`

## 17. Themes in C

A classic theme is the same kind of component with a different world. This section builds a minimal one, `hyscribe-hello-classic-c`: one template file, `index.php`, written in C, that renders the home page, archives and single posts through the host's loop and template tags. It was built, unpacked and activated on the same HyScribe, and the front page, the post list, the body class and the stylesheet were checked. The theme's source is in [Appendix B](#appendix-b-the-classic-theme-hyscribe-hello-classic-c).

### What a classic theme needs

The Rust [theme guide](../rust/themes.md) explains the model; what changes in C is only the build:

| Piece | In C |
| --- | --- |
| World | `wit-bindgen c --world theme --rename-world plugin`. The `theme` world is the plugin's interfaces plus `template`, `theme-setup` and `customize`, and it exports `theme-guest`. `--rename-world plugin` keeps the file and type names `plugin.h` and `plugin_*_t` so `hs.h` works for both |
| Exports | Everything a plugin exports (`init`, `activate`, `deactivate`, `invoke`, `upgrade`, `uninstall`) plus `exports_hyscribe_sdk_theme_guest_render(file, ret, err)`, which answers the bytes of the template file the host picked |
| Template files | `init` lists them with `hyscribe_sdk_theme_setup_templates`. The host resolves WordPress's template hierarchy over that list, as `locate_template()` does, and calls `render` with the file it picked |
| The page | `hyscribe_sdk_template_print` answers the bytes of a template tag that prints (`wp_head`, `body_class`, `post_class`, `the_content`, `wp_footer`) and also the text of those that answer text (`get_the_title`, `get_permalink`, `get_bloginfo`). The first kind is markup the host made; the second is text you must escape |
| The loop | `hyscribe_sdk_template_have_posts()` and `hyscribe_sdk_template_the_post()` |
| Features and menus | `hyscribe_sdk_theme_setup_add_support`, `register_nav_menus` and the rest of `theme-setup`, taken in `after_setup_theme` as in the Rust guide |
| Manifest | `kind = "theme"`, no `replaces`, and a theme's name, author and description are read from `public/style.css`, not the manifest |
| Package | `hyscribe.ext.toml`, `extension.wasm`, `LICENSE` and `public/` (with `style.css`) |

### The index template

```c
static bool render_index(sb *page, plugin_string_t *err) {
    hs_value name = hs_text("name");
    sb_add(page, "<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n"
                 "<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n");
    if (!print_raw(page, "wp_head", NULL, 0, err)) return false;
    sb_add(page, "</head>\n<body ");
    if (!print_raw(page, "body_class", NULL, 0, err)) return false;
    sb_add(page, ">\n");
    if (!print_raw(page, "wp_body_open", NULL, 0, err)) return false;
    sb_add(page, "<header><h1>");
    if (!print_text(page, "get_bloginfo", &name, 1, err)) return false;
    sb_add(page, "</h1></header>\n<main>\n");
    while (hyscribe_sdk_template_have_posts()) {
        hyscribe_sdk_template_the_post();
        sb_add(page, "<article ");
        if (!print_raw(page, "post_class", NULL, 0, err)) return false;
        sb_add(page, "><h2><a href=\"");
        if (!print_text(page, "get_permalink", NULL, 0, err)) return false;
        sb_add(page, "\">");
        if (!print_text(page, "get_the_title", NULL, 0, err)) return false;
        sb_add(page, "</a></h2>\n");
        if (!print_raw(page, "the_content", NULL, 0, err)) return false;
        sb_add(page, "</article>\n");
    }
    sb_add(page, "</main>\n");
    if (!print_raw(page, "wp_footer", NULL, 0, err)) return false;
    sb_add(page, "</body>\n</html>\n");
    return true;
}
```

`print_raw` appends the bytes as they are and `print_text` escapes them first. The page is the string the export answers, `malloc`ed, with its ownership handed to the host.

### Build, install and activate

`build.sh` of the theme is the plugin's with `--world theme --rename-world plugin`. The package holds 22,420 bytes of component, plus `public/style.css`. On this HyScribe `hyscribe plugin install` refuses a theme package and the Themes screen did not list an installed theme of its own, so the steps the Rust theme guide gives for that case were used by hand, on a development site:

```
unzip -oq out/hyscribe-hello-classic-c-0.1.0.hyx -d themes/hyscribe-hello-classic-c
cp themes/hyscribe-hello-classic-c/hyscribe.ext.toml themes/hyscribe-hello-classic-c/approved.ext.toml
UPDATE wp_options SET option_value = 'hyscribe-hello-classic-c' WHERE option_name IN ('template', 'stylesheet');
hyscribe cache flush
```

### What was checked

```
$ curl -s http://127.0.0.1:18271/ | grep -E '<body|<h1|<h2'
<body class="home blog wp-theme-hyscribe-hello-classic-c">
<header><h1>HyScribe Default Install</h1></header>
<article class="post-6 post type-post status-publish format-standard hentry category-uncategorized"><h2><a href="http://127.0.0.1:18271/?p=6">C hello</a></h2>
<article class="post-1 post type-post status-publish format-standard hentry category-uncategorized"><h2><a href="http://127.0.0.1:18271/?p=1">Hello world!</a></h2>
$ curl -s -o /dev/null -w '%{http_code}\n' http://127.0.0.1:18271/wp-content/themes/hyscribe-hello-classic-c/style.css
200
```

The post pages and the home page both rendered through `index.php`, `wp_head()` printed core's head (styles, the robots meta) and a plugin's `the_content` filter ran in the theme's page.

### Not tested

- `single.php`, `page.php`, `header.php` and the rest of the hierarchy: the sample lists `index.php` only. Listing more files and picking the template parts with `hyscribe_sdk_template_part` works as in the Rust guide, but was not run in C
- Menus, widget areas, theme supports, enqueued styles and scripts, comments, the Customizer, theme mods, child themes and block themes: the calls are in the same bindings; none was exercised from C
- The theme's `functions.php` hooks (`after_setup_theme` and the others) in C: the theme registers no hooks, so the manifest has no `[hooks]`. Registering them is the plugin's `hs_add_action` and the manifest's list
- Escaping with the SDK's own escaper: the sample uses `sb_esc`, which differs from `esc_html()` for text with entities (section 6)

The path to a full theme is the Rust guide's, with each `template::print` call turned into a `hyscribe_sdk_template_print`.

## 18. Troubleshooting

| Symptom | Cause and fix |
| --- | --- |
| `module requires an import interface named wasi_snapshot_preview1` | The core module imports WASI. Find the call with `wasm-tools print core.wasm \| grep '(import' \| grep -v hyscribe`: stdio, clocks, `getenv`, `abort`. Remove it or stub it ([section 4](#4-keeping-wasi-out)) |
| `failed to resolve import wasi_snapshot_preview1::clock_time_get` | Same, as `wasm-tools` words it |
| The stubs are not used and the import stays | The stub file was compiled as C++ (the names are mangled). Compile it as C |
| `undefined symbol: exports_hyscribe_sdk_guest_...` at link | An export is missing. Define all six: `init`, `activate`, `deactivate`, `invoke`, `upgrade` and `uninstall` |
| `error: [extension] has no key ...` | The manifest is read strictly. Only the keys in [EXTENSIONS.md](../../EXTENSIONS.md#manifest) exist |
| `the component does not load: Refused("the_content is not in the manifest")` | Add the hook to `[hooks] filters` or `actions`. The same shape appears for a shortcode, a REST namespace, a table or an option |
| A call answers `denied` | The manifest lacks the grant, such as an option, a table or a transient. `hs_why` copies the host's text into the log |
| A callback's change does not show | Look for its fault in `logs/hyscribe.log`. A callback that returns `false` leaves the value as it was |
| A route answers 500 or the plugin stops running | Three faults in ten minutes disable it. Read `plugins/<id>/faults.txt` and activate it again on the Plugins screen |
| `error: no signature ... beside it` | Install with `--unsigned`, or sign the package as in [the Rust guide](../rust/plugins.md#what-signing-means-for-you) |
| A login answers a bare 500 | The eight authentication keys and salts are missing from `.env` |
| `.env has mode 664` | `chmod 600 .env`; it holds secrets |
| The options form answers `not in the allowed options list` | A HyScribe older than v0.2.6 (section 9). Update it, or save the option through a REST route |
| The `wasm32-wasip2` target of wasi-sdk | It is built to link the WASI worlds, which the host refuses, and this guide did not use it. Use `wasm32-wasip1` and `wasm-tools component new`, as in section 2 |

## 19. Where to go next

- [Writing a plugin in Rust](../rust/plugins.md) and [Writing a theme in Rust](../rust/themes.md): the SDK's own wrappers, its test host, and the model of themes in full
- [docs/EXTENSIONS.md](../../EXTENSIONS.md): the manifest, every SDK call against its WordPress function, the lifecycle and the content filters
- [crates/hyscribe-ext/wit/sdk.wit](../../../crates/hyscribe-ext/wit/sdk.wit): the interface itself, with each function's documentation. When this guide does not name a call you need, find it there and read its bindings in `plugin.h`
- [ADR 0022](../../adr/0022-extension-host.md), [ADR 0024](../../adr/0024-registry-and-package-signing.md) and [ADR 0025](../../adr/0025-database-access-for-extensions.md)

## Appendix A: the full source of hyscribe-hello-c

`hyscribe.ext.toml` is shown in full in section 7 and `build.sh` in section 12. `wit/sdk.wit` is a copy of the SDK's WIT file and `LICENSE` is the AGPL notice. The rest follows.

<details>
<summary>src/hs.h</summary>

```c
// SPDX-License-Identifier: AGPL-3.0-or-later
// A small helper layer over the bindings wit-bindgen writes: strings, values,
// a string builder, JSON in and out, and WordPress-named calls.
#ifndef HS_H
#define HS_H

#include <stdlib.h>
#include <string.h>
#include "plugin.h"

typedef hyscribe_sdk_types_value_t hs_value;
typedef hyscribe_sdk_types_sdk_error_t hs_error;
typedef exports_hyscribe_sdk_guest_list_value_t hs_args;

/* ---- strings ---- */

/* A NUL-terminated copy of a bindings string (they carry a length, not a NUL). */
static inline char *hs_cstr(plugin_string_t s) {
    char *out = malloc(s.len + 1);
    memcpy(out, s.ptr, s.len);
    out[s.len] = 0;
    return out;
}

/* A bindings string over a C string, not copied: for arguments to imports. */
static inline plugin_string_t hs_str(const char *s) {
    plugin_string_t out;
    plugin_string_set(&out, s);
    return out;
}

/* An error for `guest` functions: the host frees it. Always answers false. */
static inline bool hs_fail(plugin_string_t *err, const char *message) {
    plugin_string_dup(err, message);
    return false;
}

/* An SDK error as the text `Err` carries, so the host's log says what happened. */
static inline bool hs_why(const hs_error *e, plugin_string_t *err) {
    /* denied, invalid and failed all hold one string at the same place */
    plugin_string_dup_n(err, (const char *)e->val.denied.ptr, e->val.denied.len);
    return false;
}

/* ---- values ---- */

static inline hs_value hs_null(void) { hs_value v = {HYSCRIBE_SDK_TYPES_VALUE_KIND_NULL, 0, 0, {0, 0}}; return v; }
static inline hs_value hs_bool(bool b) { hs_value v = {HYSCRIBE_SDK_TYPES_VALUE_KIND_BOOLEAN, b, 0, {0, 0}}; return v; }
static inline hs_value hs_int(int64_t n) { hs_value v = {HYSCRIBE_SDK_TYPES_VALUE_KIND_INT, n, 0, {0, 0}}; return v; }

/* A text value over a C string, not copied. */
static inline hs_value hs_text(const char *s) {
    hs_value v = {HYSCRIBE_SDK_TYPES_VALUE_KIND_TEXT, 0, 0, {0, 0}};
    plugin_string_set(&v.f3, s);
    return v;
}

/* ---- a string builder ---- */

typedef struct { char *p; size_t len, cap; } sb;

static inline void sb_reserve(sb *b, size_t more) {
    if (b->len + more + 1 > b->cap) {
        b->cap = (b->len + more + 1) * 2;
        b->p = realloc(b->p, b->cap);
    }
}
static inline void sb_addn(sb *b, const char *s, size_t n) {
    sb_reserve(b, n);
    memcpy(b->p + b->len, s, n);
    b->len += n;
    b->p[b->len] = 0;
}
static inline void sb_add(sb *b, const char *s) { sb_addn(b, s, strlen(s)); }

/* esc_html() for text and esc_attr() for attribute values (a simpler rule
   than WordPress's: an ampersand is always escaped). */
static inline void sb_esc(sb *b, const char *s) {
    for (; *s; s++) {
        switch (*s) {
        case '&': sb_add(b, "&amp;"); break;
        case '<': sb_add(b, "&lt;"); break;
        case '>': sb_add(b, "&gt;"); break;
        case '"': sb_add(b, "&quot;"); break;
        case '\'': sb_add(b, "&#039;"); break;
        default: sb_addn(b, s, 1);
        }
    }
}

/* A JSON string literal, quotes included. */
static inline void sb_json(sb *b, const char *s) {
    sb_add(b, "\"");
    for (; *s; s++) {
        unsigned char c = (unsigned char)*s;
        if (c == '"' || c == '\\') { sb_addn(b, "\\", 1); sb_addn(b, s, 1); }
        else if (c < 0x20) { char u[8]; static const char *hex = "0123456789abcdef";
            u[0] = '\\'; u[1] = 'u'; u[2] = '0'; u[3] = '0'; u[4] = hex[c >> 4]; u[5] = hex[c & 15]; sb_addn(b, u, 6); }
        else sb_addn(b, s, 1);
    }
    sb_add(b, "\"");
}

/* The builder's text as a value the host owns and frees: the builder is spent. */
static inline hs_value hs_text_of(sb *b) {
    hs_value v = {HYSCRIBE_SDK_TYPES_VALUE_KIND_TEXT, 0, 0, {0, 0}};
    v.f3.ptr = (uint8_t *)b->p;
    v.f3.len = b->len;
    return v;
}
static inline hs_value hs_json_of(sb *b) {
    hs_value v = hs_text_of(b);
    v.f0 = HYSCRIBE_SDK_TYPES_VALUE_KIND_JSON;
    return v;
}

/* ---- JSON in: enough for a request's parameters ---- */

static inline const char *json_skip_ws(const char *p) {
    while (*p == ' ' || *p == '\t' || *p == '\n' || *p == '\r') p++;
    return p;
}

/* Past one value, or NULL when the text is not JSON. */
static inline const char *json_skip(const char *p) {
    p = json_skip_ws(p);
    if (*p == '"') {
        for (p++; *p && *p != '"'; p++) if (*p == '\\' && p[1]) p++;
        return *p ? p + 1 : NULL;
    }
    if (*p == '{' || *p == '[') {
        char close = *p == '{' ? '}' : ']';
        p = json_skip_ws(p + 1);
        if (*p == close) return p + 1;
        for (;;) {
            if (close == '}') {
                if (!(p = json_skip(p))) return NULL;          /* the key */
                p = json_skip_ws(p);
                if (*p != ':') return NULL;
                p++;
            }
            if (!(p = json_skip(p))) return NULL;
            p = json_skip_ws(p);
            if (*p == ',') { p++; continue; }
            return *p == close ? p + 1 : NULL;
        }
    }
    while (*p && *p != ',' && *p != '}' && *p != ']' && *p != ' ' && *p != '\n') p++;
    return p;
}

/* The value of `key` in the object at `obj`: where it starts, or NULL. */
static inline const char *json_get(const char *obj, const char *key) {
    if (!obj) return NULL;
    const char *p = json_skip_ws(obj);
    if (*p != '{') return NULL;
    p = json_skip_ws(p + 1);
    size_t klen = strlen(key);
    while (*p == '"') {
        const char *k = p + 1;
        const char *kend = json_skip(p);               /* past the closing quote */
        if (!kend) return NULL;
        const char *colon = json_skip_ws(kend);
        if (*colon != ':') return NULL;
        const char *value = json_skip_ws(colon + 1);
        if ((size_t)(kend - 1 - k) == klen && memcmp(k, key, klen) == 0) return value;
        if (!(p = json_skip(value))) return NULL;
        p = json_skip_ws(p);
        if (*p == ',') p = json_skip_ws(p + 1); else break;
    }
    return NULL;
}

static inline int json_hex(const char *p) {
    int n = 0;
    for (int i = 0; i < 4; i++) {
        char c = p[i];
        n <<= 4;
        if (c >= '0' && c <= '9') n |= c - '0';
        else if (c >= 'a' && c <= 'f') n |= c - 'a' + 10;
        else if (c >= 'A' && c <= 'F') n |= c - 'A' + 10;
        else return -1;
    }
    return n;
}

/* The string at `v`, decoded, as a new C string; NULL when it is not a string. */
static inline char *json_string(const char *v) {
    if (!v || *v != '"') return NULL;
    sb out = {0};
    sb_reserve(&out, 0);
    out.p[0] = 0;
    for (v++; *v && *v != '"'; v++) {
        if (*v != '\\') { sb_addn(&out, v, 1); continue; }
        v++;
        switch (*v) {
        case 'n': sb_add(&out, "\n"); break;
        case 't': sb_add(&out, "\t"); break;
        case 'r': sb_add(&out, "\r"); break;
        case 'b': sb_add(&out, "\b"); break;
        case 'f': sb_add(&out, "\f"); break;
        case 'u': {
            int c = json_hex(v + 1);
            if (c < 0) { free(out.p); return NULL; }
            v += 4;
            if (c >= 0xD800 && c < 0xDC00 && v[1] == '\\' && v[2] == 'u') {   /* a surrogate pair */
                int d = json_hex(v + 3);
                if (d >= 0xDC00 && d < 0xE000) { c = 0x10000 + ((c - 0xD800) << 10) + (d - 0xDC00); v += 6; }
            }
            char u[4]; size_t n;
            if (c < 0x80) { u[0] = (char)c; n = 1; }
            else if (c < 0x800) { u[0] = (char)(0xC0 | c >> 6); u[1] = (char)(0x80 | (c & 63)); n = 2; }
            else if (c < 0x10000) { u[0] = (char)(0xE0 | c >> 12); u[1] = (char)(0x80 | (c >> 6 & 63)); u[2] = (char)(0x80 | (c & 63)); n = 3; }
            else { u[0] = (char)(0xF0 | c >> 18); u[1] = (char)(0x80 | (c >> 12 & 63)); u[2] = (char)(0x80 | (c >> 6 & 63)); u[3] = (char)(0x80 | (c & 63)); n = 4; }
            sb_addn(&out, u, n);
            break;
        }
        case 0: free(out.p); return NULL;
        default: sb_addn(&out, v, 1);   /* \" \\ \/ */
        }
    }
    return out.p;
}

/* ---- WordPress by name ---- */

static inline bool hs_add_hook(const char *hook, hyscribe_sdk_hooks_hook_kind_t kind, uint32_t cb, int32_t priority, uint32_t accepted, plugin_string_t *err) {
    plugin_string_t name = hs_str(hook);
    hyscribe_sdk_hooks_sdk_error_t e;
    return hyscribe_sdk_hooks_add(&name, kind, cb, priority, accepted, &e) || hs_why(&e, err);
}
#define hs_add_filter(hook, cb, prio, n, err) hs_add_hook(hook, HYSCRIBE_SDK_HOOKS_HOOK_KIND_FILTER, cb, prio, n, err)
#define hs_add_action(hook, cb, prio, n, err) hs_add_hook(hook, HYSCRIBE_SDK_HOOKS_HOOK_KIND_ACTION, cb, prio, n, err)

/* get_option(): a new C string, or NULL when it is not set or not text. */
static inline char *hs_get_option_text(const char *name) {
    plugin_string_t n = hs_str(name);
    hyscribe_sdk_options_option_value_t got;
    hyscribe_sdk_options_sdk_error_t e;
    if (!hyscribe_sdk_options_get(&n, &got, &e)) { hyscribe_sdk_types_sdk_error_free(&e); return NULL; }
    char *text = NULL;
    if (got.is_some && got.val.f0 == HYSCRIBE_SDK_TYPES_VALUE_KIND_TEXT) text = hs_cstr(got.val.f3);
    if (got.is_some) hyscribe_sdk_types_value_free(&got.val);
    return text;
}

/* A conditional tag such as is_singular(), false when the host does not say. */
static inline bool hs_is(const char *tag) {
    plugin_string_t n = hs_str(tag);
    hyscribe_sdk_context_list_value_t none = {0, 0};
    hyscribe_sdk_context_sdk_error_t e;
    bool answer = false;
    if (!hyscribe_sdk_context_conditional(&n, &none, &answer, &e)) { hyscribe_sdk_types_sdk_error_free(&e); return false; }
    return answer;
}

/* current_user_can( $capability ) */
static inline bool hs_can(const char *capability) {
    plugin_string_t c = hs_str(capability);
    hyscribe_sdk_auth_list_value_t none = {0, 0};
    return hyscribe_sdk_auth_user_can(&c, &none);
}

/* The REST answers: new WP_REST_Response and new WP_Error as values. */
static inline hs_value hs_rest_response(int status, const char *data_json) {
    sb b = {0};
    char n[16];
    int i = 15; n[i] = 0;
    do { n[--i] = (char)('0' + status % 10); status /= 10; } while (status);
    sb_add(&b, "{\"status\":"); sb_add(&b, n + i); sb_add(&b, ",\"headers\":{},\"data\":"); sb_add(&b, data_json); sb_add(&b, "}");
    return hs_json_of(&b);
}
static inline hs_value hs_rest_error(const char *code, const char *message, int status) {
    sb b = {0};
    sb_add(&b, "{\"code\":"); sb_json(&b, code);
    sb_add(&b, ",\"message\":"); sb_json(&b, message);
    sb_add(&b, status == 400 ? ",\"data\":{\"status\":400}}" : ",\"data\":{\"status\":500}}");
    return hs_json_of(&b);
}

#endif
```

</details>

<details>
<summary>src/hello.c</summary>

```c
// SPDX-License-Identifier: AGPL-3.0-or-later
// HyScribe Hello (C): a content filter, a shortcode, a wp_head action, an
// option, a settings page, REST routes and a small table of its own.

#include "hs.h"

#define OPTION "hello_greeting"
#define GROUP "hello_settings"
#define PAGE "hyscribe-hello-c"
#define TABLE "hello_log"
#define DEFAULT_GREETING "Hello from HyScribe"

/* The numbers init gives the host and the host hands back to invoke. */
enum {
    CB_CONTENT, CB_HEAD, CB_SHORTCODE, CB_SETTINGS_PAGE, CB_SECTION, CB_FIELD, CB_SANITIZE,
    CB_GREETING, CB_GREETING_SET, CB_LOG_LIST, CB_LOG_ADD, CB_OPEN, CB_CAN_MANAGE, CB_COUNT
};

/* A callback: the arguments in, a value (or an error text) out. */
typedef bool (*callback_fn)(const hs_args *args, hs_value *ret, plugin_string_t *err);

/* ---- helpers of this plugin ---- */

/* The greeting the site owner saved, or the default: a new C string. */
static char *greeting(void) {
    char *saved = hs_get_option_text(OPTION);
    if (saved && *saved) return saved;
    free(saved);
    return strdup(DEFAULT_GREETING);
}

/* What the settings field saves: no angle brackets, at most 80 bytes, trimmed. */
static char *clean_greeting(const char *raw) {
    sb out = {0};
    sb_reserve(&out, 0);
    out.p[0] = 0;
    for (; *raw && out.len < 80; raw++)
        if (*raw != '<' && *raw != '>') sb_addn(&out, raw, 1);
    while (out.len && (out.p[out.len - 1] == ' ' || out.p[out.len - 1] == '\n')) out.p[--out.len] = 0;
    char *start = out.p;
    while (*start == ' ' || *start == '\n') start++;
    char *clean = strdup(start);
    free(out.p);
    return clean;
}

/* The first argument as a C string, or NULL when it is not text or JSON. */
static char *first_arg(const hs_args *args) {
    if (args->len == 0) return NULL;
    const hs_value *v = &args->ptr[0];
    if (v->f0 != HYSCRIBE_SDK_TYPES_VALUE_KIND_TEXT && v->f0 != HYSCRIBE_SDK_TYPES_VALUE_KIND_JSON) return NULL;
    return hs_cstr(v->f3);
}

/* A request parameter of a REST callback: the request arrives as JSON. */
static char *param(const hs_args *args, const char *name) {
    char *request = first_arg(args);
    char *value = request ? json_string(json_get(json_get(request, "params"), name)) : NULL;
    free(request);
    return value;
}

/* ---- hooks ---- */

static bool content(const hs_args *args, hs_value *ret, plugin_string_t *err) {
    (void)err;
    char *html = first_arg(args);
    if (!html) { *ret = hs_null(); return true; }
    sb out = {0};
    sb_add(&out, html);
    free(html);
    if (hs_is("is_singular")) {
        char *g = greeting();
        sb_add(&out, "<p class=\"hello-note\">");
        sb_esc(&out, g);
        sb_add(&out, "</p>");
        free(g);
    }
    *ret = hs_text_of(&out);
    return true;
}

static bool head(const hs_args *args, hs_value *ret, plugin_string_t *err) {
    (void)args; (void)err;
    sb out = {0};
    sb_add(&out, "<meta name=\"hello-plugin\" content=\"0.1.0\">\n");
    *ret = hs_text_of(&out);
    return true;
}

/* [hello name="World"]: the attributes arrive as JSON, the content, then the tag. */
static bool shortcode(const hs_args *args, hs_value *ret, plugin_string_t *err) {
    (void)err;
    char *atts = first_arg(args);
    char *name = atts ? json_string(json_get(atts, "name")) : NULL;
    sb out = {0};
    sb_add(&out, "<span class=\"hello-shortcode\">Hello, ");
    sb_esc(&out, name ? name : "World");
    sb_add(&out, "!</span>");
    free(atts);
    free(name);
    *ret = hs_text_of(&out);
    return true;
}

/* ---- the settings page ---- */

static bool section(const hs_args *args, hs_value *ret, plugin_string_t *err) {
    (void)args; (void)err;
    sb out = {0};
    sb_add(&out, "<p>The note added below every post.</p>");
    *ret = hs_text_of(&out);
    return true;
}

static bool field(const hs_args *args, hs_value *ret, plugin_string_t *err) {
    (void)args; (void)err;
    char *g = greeting();
    sb out = {0};
    sb_add(&out, "<input type=\"text\" class=\"regular-text\" id=\"hello_greeting\" name=\"hello_greeting\" value=\"");
    sb_esc(&out, g);
    sb_add(&out, "\">");
    free(g);
    *ret = hs_text_of(&out);
    return true;
}

/* A filter on sanitize_option_hello_greeting: the saved text in, the clean text out. */
static bool sanitize(const hs_args *args, hs_value *ret, plugin_string_t *err) {
    (void)err;
    char *raw = first_arg(args);
    char *clean = clean_greeting(raw ? raw : "");
    free(raw);
    sb out = {0};
    sb_add(&out, clean);
    free(clean);
    *ret = hs_text_of(&out);
    return true;
}

static const callback_fn callbacks[CB_COUNT];

/* do_settings_sections(): the host's markup, and our own callbacks run where PHP calls them. */
static void settings_sections(sb *page) {
    plugin_string_t name = hs_str(PAGE);
    hyscribe_sdk_admin_list_piece_t pieces;
    hyscribe_sdk_admin_sections(&name, &pieces);
    for (size_t i = 0; i < pieces.len; i++) {
        hyscribe_sdk_admin_piece_t *piece = &pieces.ptr[i];
        if (piece->tag == HYSCRIBE_SDK_ADMIN_PIECE_MARKUP) {
            sb_addn(page, (const char *)piece->val.markup.ptr, piece->val.markup.len);
            continue;
        }
        hs_value arg = {HYSCRIBE_SDK_TYPES_VALUE_KIND_JSON, 0, 0, piece->val.call.f1};
        hs_args one = {&arg, 1};
        hs_value out;
        plugin_string_t err = {0, 0};
        uint32_t id = piece->val.call.f0;
        if (id < CB_COUNT && callbacks[id](&one, &out, &err) && out.f0 == HYSCRIBE_SDK_TYPES_VALUE_KIND_TEXT)
            sb_addn(page, (const char *)out.f3.ptr, out.f3.len);
        if (err.len) free(err.ptr);
    }
}

static bool settings_page(const hs_args *args, hs_value *ret, plugin_string_t *err) {
    (void)args;
    sb page = {0};
    sb_add(&page, "<div class=\"wrap\"><h1>HyScribe Hello (C)</h1><form method=\"post\" action=\"options.php\">");
    plugin_string_t group = hs_str(GROUP);
    plugin_list_u8_t fields;
    hyscribe_sdk_admin_sdk_error_t e;
    if (!hyscribe_sdk_admin_settings_fields(&group, &fields, &e)) return hs_why(&e, err);
    sb_addn(&page, (const char *)fields.ptr, fields.len);
    settings_sections(&page);
    sb_add(&page, "<p class=\"submit\"><input type=\"submit\" name=\"submit\" id=\"submit\" class=\"button button-primary\" value=\"Save Changes\"  /></p></form></div>");
    *ret = hs_text_of(&page);
    return true;
}

/* ---- REST ---- */

static bool open_to_all(const hs_args *args, hs_value *ret, plugin_string_t *err) {
    (void)args; (void)err;
    *ret = hs_bool(true);
    return true;
}

static bool can_manage(const hs_args *args, hs_value *ret, plugin_string_t *err) {
    (void)args; (void)err;
    *ret = hs_bool(hs_can("manage_options"));
    return true;
}

static void greeting_data(sb *out, const char *g) {
    sb_add(out, "{\"greeting\":");
    sb_json(out, g);
    sb_add(out, "}");
}

static bool greeting_route(const hs_args *args, hs_value *ret, plugin_string_t *err) {
    (void)args; (void)err;
    char *g = greeting();
    sb data = {0};
    greeting_data(&data, g);
    *ret = hs_rest_response(200, data.p);
    free(g);
    free(data.p);
    return true;
}

static bool greeting_set(const hs_args *args, hs_value *ret, plugin_string_t *err) {
    char *raw = param(args, "greeting");
    char *clean = clean_greeting(raw ? raw : "");
    free(raw);
    plugin_string_t name = hs_str(OPTION);
    hs_value value = hs_text(clean);
    bool changed;
    hyscribe_sdk_options_sdk_error_t e;
    if (!hyscribe_sdk_options_update(&name, &value, NULL, &changed, &e)) { free(clean); return hs_why(&e, err); }
    sb data = {0};
    greeting_data(&data, clean);
    *ret = hs_rest_response(200, data.p);
    free(clean);
    free(data.p);
    return true;
}

static bool log_list(const hs_args *args, hs_value *ret, plugin_string_t *err) {
    (void)args;
    plugin_string_t prefix;
    hyscribe_sdk_db_sdk_error_t e;
    if (!hyscribe_sdk_db_prefix(&prefix, &e)) return hs_why(&e, err);
    sb sql = {0};
    sb_add(&sql, "SELECT id, created, message FROM ");
    sb_addn(&sql, (const char *)prefix.ptr, prefix.len);
    sb_add(&sql, TABLE " ORDER BY id DESC LIMIT %d");
    /* $wpdb->prepare( $query, 10 ): the query and its values stay apart */
    hs_value limit = hs_int(10);
    hyscribe_sdk_db_piece_t piece = {hs_str(sql.p), {true, {&limit, 1}}};
    hyscribe_sdk_db_list_piece_t statement = {&piece, 1};
    hyscribe_sdk_db_answer_t answer;
    bool ok = hyscribe_sdk_db_query(&statement, &answer, &e);
    free(sql.p);
    if (!ok) return hs_why(&e, err);
    if (answer.f5.is_some) {
        plugin_string_dup_n(err, (const char *)answer.f5.val.ptr, answer.f5.val.len);
        return false;
    }
    sb data = {0};
    sb_add(&data, "[");
    for (size_t r = 0; r < answer.f2.len; r++) {
        plugin_list_option_list_u8_t *row = &answer.f2.ptr[r];
        static const char *names[] = {"id", "created", "message"};
        sb_add(&data, r ? ",{" : "{");
        for (size_t c = 0; c < 3 && c < row->len; c++) {
            char *text = row->ptr[c].is_some ? hs_cstr((plugin_string_t){row->ptr[c].val.ptr, row->ptr[c].val.len}) : strdup("");
            if (c) sb_add(&data, ",");
            sb_json(&data, names[c]);
            sb_add(&data, ":");
            if (c == 0) sb_add(&data, *text ? text : "0"); else sb_json(&data, text);   /* id is a number */
            free(text);
        }
        sb_add(&data, "}");
    }
    sb_add(&data, "]");
    *ret = hs_rest_response(200, data.p);
    free(data.p);
    return true;
}

static bool log_add(const hs_args *args, hs_value *ret, plugin_string_t *err) {
    char *raw = param(args, "message");
    /* wp_strip_all_tags( $message, true ), the host's */
    char *message = strdup("");
    if (raw) {
        plugin_string_t fn = hs_str("wp_strip_all_tags");
        hs_value pair[2] = {hs_text(raw), hs_bool(true)};
        hyscribe_sdk_context_list_value_t list = {pair, 2};
        hyscribe_sdk_context_value_t stripped;
        hyscribe_sdk_context_sdk_error_t ce;
        if (!hyscribe_sdk_context_get(&fn, &list, &stripped, &ce)) { free(raw); free(message); return hs_why(&ce, err); }
        free(message);
        message = hs_cstr(stripped.f3);
        hyscribe_sdk_types_value_free(&stripped);
        free(raw);
    }
    if (strlen(message) > 200) message[200] = 0;   /* a cut inside a multi-byte character is for the database to refuse */
    if (!*message) {
        free(message);
        *ret = hs_rest_error("hello_empty", "The message is empty.", 400);
        return true;
    }
    plugin_string_t kind = hs_str("mysql"), prefix;
    hs_value now;
    hyscribe_sdk_clock_sdk_error_t ke;
    hyscribe_sdk_db_sdk_error_t e;
    if (!hyscribe_sdk_clock_current_time(&kind, true, &now, &ke)) { free(message); return hs_why(&ke, err); }
    if (!hyscribe_sdk_db_prefix(&prefix, &e)) { free(message); return hs_why(&e, err); }
    sb sql = {0};
    sb_add(&sql, "INSERT INTO `");
    sb_addn(&sql, (const char *)prefix.ptr, prefix.len);
    sb_add(&sql, TABLE "` (`created`, `message`) VALUES (%s, %s)");
    hs_value values[2] = {now, hs_text(message)};
    hyscribe_sdk_db_piece_t piece = {hs_str(sql.p), {true, {values, 2}}};
    hyscribe_sdk_db_list_piece_t statement = {&piece, 1};
    hyscribe_sdk_db_answer_t answer;
    bool ok = hyscribe_sdk_db_query(&statement, &answer, &e);
    free(sql.p);
    free(message);
    if (!ok) return hs_why(&e, err);
    if (answer.f5.is_some) {
        plugin_string_dup_n(err, (const char *)answer.f5.val.ptr, answer.f5.val.len);
        return false;
    }
    char id[24];
    unsigned long long n = answer.f4;   /* insert_id */
    int i = 23; id[i] = 0;
    do { id[--i] = (char)('0' + n % 10); n /= 10; } while (n);
    sb data = {0};
    sb_add(&data, "{\"id\":"); sb_add(&data, id + i); sb_add(&data, "}");
    *ret = hs_rest_response(201, data.p);
    free(data.p);
    return true;
}

/* ---- the table ---- */

static bool create_table(plugin_string_t *err) {
    plugin_string_t prefix, collate;
    hyscribe_sdk_db_sdk_error_t e;
    if (!hyscribe_sdk_db_prefix(&prefix, &e)) return hs_why(&e, err);
    if (!hyscribe_sdk_db_charset_collate(&collate, &e)) return hs_why(&e, err);
    sb sql = {0};
    sb_add(&sql, "CREATE TABLE ");
    sb_addn(&sql, (const char *)prefix.ptr, prefix.len);
    sb_add(&sql, TABLE " (\n  id bigint(20) unsigned NOT NULL AUTO_INCREMENT,\n"
                 "  created datetime NOT NULL DEFAULT '0000-00-00 00:00:00',\n"
                 "  message varchar(200) NOT NULL DEFAULT '',\n  PRIMARY KEY  (id)\n) ");
    sb_addn(&sql, (const char *)collate.ptr, collate.len);
    sb_add(&sql, ";");
    plugin_string_t queries = hs_str(sql.p);
    plugin_list_string_t done;
    bool ok = hyscribe_sdk_db_delta(&queries, &done, &e);
    free(sql.p);
    return ok || hs_why(&e, err);
}

/* ---- the exports ---- */

static const callback_fn callbacks[CB_COUNT] = {
    [CB_CONTENT] = content, [CB_HEAD] = head, [CB_SHORTCODE] = shortcode,
    [CB_SETTINGS_PAGE] = settings_page, [CB_SECTION] = section, [CB_FIELD] = field, [CB_SANITIZE] = sanitize,
    [CB_GREETING] = greeting_route, [CB_GREETING_SET] = greeting_set,
    [CB_LOG_LIST] = log_list, [CB_LOG_ADD] = log_add,
    [CB_OPEN] = open_to_all, [CB_CAN_MANAGE] = can_manage,
};

static bool route(const char *path, const char *method, uint32_t callback, uint32_t permission, const char *args, plugin_string_t *err) {
    plugin_string_t methods[1] = {hs_str(method)};
    hyscribe_sdk_rest_route_t r = {
        hs_str("hello/v1"), hs_str(path), {methods, 1}, callback, permission, hs_str(args)
    };
    hyscribe_sdk_rest_sdk_error_t e;
    return hyscribe_sdk_rest_register(&r, &e) || hs_why(&e, err);
}

bool exports_hyscribe_sdk_guest_init(plugin_string_t *err) {
    if (!hs_add_filter("the_content", CB_CONTENT, 20, 1, err)) return false;
    if (!hs_add_action("wp_head", CB_HEAD, 10, 0, err)) return false;
    plugin_string_t tag = hs_str("hello");
    hyscribe_sdk_shortcodes_sdk_error_t se;
    if (!hyscribe_sdk_shortcodes_add(&tag, CB_SHORTCODE, &se)) return hs_why(&se, err);

    hyscribe_sdk_admin_sdk_error_t ae;
    hyscribe_sdk_admin_page_t page = {
        {true, hs_str("options-general.php")}, hs_str("HyScribe Hello (C)"), hs_str("HyScribe Hello (C)"),
        hs_str("manage_options"), hs_str(PAGE), CB_SETTINGS_PAGE, hs_str(""), {false, 0}
    };
    if (!hyscribe_sdk_admin_add_page(&page, &ae)) return hs_why(&ae, err);
    plugin_string_t group = hs_str(GROUP), option = hs_str(OPTION), type = hs_str("{\"type\":\"string\"}");
    uint32_t sanitize_cb = CB_SANITIZE;
    if (!hyscribe_sdk_admin_register_setting(&group, &option, &type, &sanitize_cb, &ae)) return hs_why(&ae, err);
    plugin_string_t id = hs_str("hello_main"), title = hs_str("Greeting"), page_slug = hs_str(PAGE);
    uint32_t section_cb = CB_SECTION;
    if (!hyscribe_sdk_admin_add_section(&id, &title, &section_cb, &page_slug, &ae)) return hs_why(&ae, err);
    plugin_string_t field_args = hs_str("{\"label_for\":\"hello_greeting\"}");
    if (!hyscribe_sdk_admin_add_field(&option, &title, CB_FIELD, &page_slug, &id, &field_args, &ae)) return hs_why(&ae, err);

    const char *greeting_args = "{\"greeting\":{\"type\":\"string\",\"required\":true}}";
    const char *message_args = "{\"message\":{\"type\":\"string\",\"required\":true}}";
    return route("/greeting", "GET", CB_GREETING, CB_OPEN, "{}", err)
        && route("/greeting", "POST", CB_GREETING_SET, CB_CAN_MANAGE, greeting_args, err)
        && route("/log", "GET", CB_LOG_LIST, CB_CAN_MANAGE, "{}", err)
        && route("/log", "POST", CB_LOG_ADD, CB_CAN_MANAGE, message_args, err);
}

bool exports_hyscribe_sdk_guest_activate(plugin_string_t *err) { return create_table(err); }
bool exports_hyscribe_sdk_guest_deactivate(plugin_string_t *err) { (void)err; return true; }
bool exports_hyscribe_sdk_guest_upgrade(plugin_string_t *previous_version, plugin_string_t *err) {
    (void)previous_version;
    return create_table(err);
}

bool exports_hyscribe_sdk_guest_uninstall(plugin_string_t *err) {
    plugin_string_t name = hs_str(OPTION), table = hs_str(TABLE);
    bool deleted;
    hyscribe_sdk_options_sdk_error_t oe;
    hyscribe_sdk_db_sdk_error_t de;
    if (!hyscribe_sdk_options_delete(&name, &deleted, &oe)) return hs_why(&oe, err);
    return hyscribe_sdk_db_drop_table(&table, &de) || hs_why(&de, err);
}

bool exports_hyscribe_sdk_guest_invoke(uint32_t callback, exports_hyscribe_sdk_guest_list_value_t *args,
                                       exports_hyscribe_sdk_guest_value_t *ret, plugin_string_t *err) {
    if (callback >= CB_COUNT || !callbacks[callback]) return hs_fail(err, "no such callback");
    bool ok = callbacks[callback](args, ret, err);
    exports_hyscribe_sdk_guest_list_value_free(args);
    return ok;
}
```

</details>

<details>
<summary>test/helpers_test.c</summary>

```c
// SPDX-License-Identifier: AGPL-3.0-or-later
// Native tests of the pure helpers in src/hs.h: no WebAssembly and no host.
// The functions that call the SDK are not run here; they need the host.
//   cc -std=c11 -Wall -Wextra -fsanitize=address,undefined -Igen -Isrc test/helpers_test.c -o helpers_test && ./helpers_test
#include <assert.h>
#include <stdio.h>
#include "hs.h"

static void same(const char *got, const char *want) {
    if (!got || strcmp(got, want) != 0) {
        fprintf(stderr, "got %s, wanted %s\n", got ? got : "(null)", want);
        abort();
    }
}

int main(void) {
    const char *request = "{\"method\":\"POST\",\"params\":{\"note\":{\"greeting\":\"no\"},\"greeting\":\"Hi \\\"you\\\" \\u00e9 \\ud83d\\ude00\\n\"},\"body\":\"{}\"}";
    char *greeting = json_string(json_get(json_get(request, "params"), "greeting"));
    same(greeting, "Hi \"you\" \xc3\xa9 \xf0\x9f\x98\x80\n");
    free(greeting);
    assert(json_get(request, "missing") == NULL);
    assert(json_get("[]", "name") == NULL);
    assert(json_get("{\"name\":", "name") != NULL);       /* a cut value is found, then refused as a string */
    assert(json_string(json_get("{\"name\":5}", "name")) == NULL);
    assert(json_string("\"cut\\") == NULL);
    assert(json_string("\"\\u12\"") == NULL);

    sb out = {0};
    sb_esc(&out, "<a href=\"x\">Tom & 'Jerry'</a>");
    same(out.p, "&lt;a href=&quot;x&quot;&gt;Tom &amp; &#039;Jerry&#039;&lt;/a&gt;");
    free(out.p);

    sb quoted = {0};
    sb_json(&quoted, "line\n\"q\"\\");
    same(quoted.p, "\"line\\u000a\\\"q\\\"\\\\\"");
    free(quoted.p);
    puts("ok");
    return 0;
}
```

</details>

## Appendix B: the classic theme hyscribe-hello-classic-c

It uses the same `src/hs.h` as Appendix A, unchanged.

<details>
<summary>hyscribe.ext.toml</summary>

```toml
[extension]
kind = "theme"
id = "hyscribe-hello-classic-c"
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
Theme Name: HyScribe Hello Classic (C)
Author: Example Author
Description: A minimal classic theme for HyScribe whose index template is written in C.
Version: 0.1.0
Requires at least: 7.0
Requires PHP: 8.1
License: AGPL-3.0-or-later
Text Domain: hyscribe-hello-classic-c
*/
body { font-family: sans-serif; max-width: 40rem; margin: 2rem auto; }
```

</details>

<details>
<summary>src/theme.c</summary>

```c
// SPDX-License-Identifier: AGPL-3.0-or-later
// HyScribe Hello Classic (C): a classic theme with one template, index.php,
// written in C. It lists the posts of the page being rendered.

#include "hs.h"

/* Appends the bytes a template tag printed, as they are (markup the host made). */
static bool print_raw(sb *page, const char *tag, const hs_value *args, size_t n, plugin_string_t *err) {
    plugin_string_t name = hs_str(tag);
    hyscribe_sdk_template_list_value_t list = {(hs_value *)args, n};
    plugin_list_u8_t bytes;
    hyscribe_sdk_template_sdk_error_t e;
    if (!hyscribe_sdk_template_print(&name, &list, &bytes, &e)) return hs_why(&e, err);
    sb_addn(page, (const char *)bytes.ptr, bytes.len);
    plugin_list_u8_free(&bytes);
    return true;
}

/* Appends the bytes a template tag printed, escaped: host text is never markup. */
static bool print_text(sb *page, const char *tag, const hs_value *args, size_t n, plugin_string_t *err) {
    sb raw = {0};
    sb_reserve(&raw, 0);
    raw.p[0] = 0;
    if (!print_raw(&raw, tag, args, n, err)) { free(raw.p); return false; }
    sb_esc(page, raw.p);
    free(raw.p);
    return true;
}

static bool render_index(sb *page, plugin_string_t *err) {
    hs_value name = hs_text("name");
    sb_add(page, "<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n"
                 "<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n");
    if (!print_raw(page, "wp_head", NULL, 0, err)) return false;
    sb_add(page, "</head>\n<body ");
    if (!print_raw(page, "body_class", NULL, 0, err)) return false;
    sb_add(page, ">\n");
    if (!print_raw(page, "wp_body_open", NULL, 0, err)) return false;
    sb_add(page, "<header><h1>");
    if (!print_text(page, "get_bloginfo", &name, 1, err)) return false;
    sb_add(page, "</h1></header>\n<main>\n");
    while (hyscribe_sdk_template_have_posts()) {
        hyscribe_sdk_template_the_post();
        sb_add(page, "<article ");
        if (!print_raw(page, "post_class", NULL, 0, err)) return false;
        sb_add(page, "><h2><a href=\"");
        if (!print_text(page, "get_permalink", NULL, 0, err)) return false;
        sb_add(page, "\">");
        if (!print_text(page, "get_the_title", NULL, 0, err)) return false;
        sb_add(page, "</a></h2>\n");
        if (!print_raw(page, "the_content", NULL, 0, err)) return false;
        sb_add(page, "</article>\n");
    }
    sb_add(page, "</main>\n");
    if (!print_raw(page, "wp_footer", NULL, 0, err)) return false;
    sb_add(page, "</body>\n</html>\n");
    return true;
}

/* The theme-guest export: the bytes of the template file the host picked. */
bool exports_hyscribe_sdk_theme_guest_render(plugin_string_t *file, plugin_list_u8_t *ret, plugin_string_t *err) {
    if (file->len != 9 || memcmp(file->ptr, "index.php", 9) != 0) return hs_fail(err, "no such template");
    sb page = {0};
    sb_reserve(&page, 0);
    page.p[0] = 0;
    if (!render_index(&page, err)) { free(page.p); return false; }
    ret->ptr = (uint8_t *)page.p;   /* the host frees it */
    ret->len = page.len;
    return true;
}

bool exports_hyscribe_sdk_guest_init(plugin_string_t *err) {
    hyscribe_sdk_theme_setup_template_file_t files[1] = {{hs_str("index.php"), {false, {0, 0}}, {0, 0}}};
    hyscribe_sdk_theme_setup_list_template_file_t list = {files, 1};
    hyscribe_sdk_theme_setup_sdk_error_t e;
    return hyscribe_sdk_theme_setup_templates(&list, &e) || hs_why(&e, err);
}
bool exports_hyscribe_sdk_guest_activate(plugin_string_t *err) { (void)err; return true; }
bool exports_hyscribe_sdk_guest_deactivate(plugin_string_t *err) { (void)err; return true; }
bool exports_hyscribe_sdk_guest_upgrade(plugin_string_t *previous, plugin_string_t *err) { (void)previous; (void)err; return true; }
bool exports_hyscribe_sdk_guest_uninstall(plugin_string_t *err) { (void)err; return true; }
bool exports_hyscribe_sdk_guest_invoke(uint32_t callback, exports_hyscribe_sdk_guest_list_value_t *args,
                                       exports_hyscribe_sdk_guest_value_t *ret, plugin_string_t *err) {
    (void)callback; (void)args; (void)ret;
    return hs_fail(err, "this theme registers no callbacks");
}
```

</details>

<details>
<summary>build.sh</summary>

```sh
#!/bin/sh
# Builds hyscribe-hello-classic-c and packages it as <id>-<version>.hyx.
#   ./build.sh [out folder]    (the current folder by default)
# Needs: WASI_SDK (the wasi-sdk folder), wit-bindgen and wasm-tools on PATH, and zip.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
out=${1:-$PWD}
id=hyscribe-hello-classic-c
version=$(sed -n 's/^version = "\(.*\)"/\1/p' "$here/hyscribe.ext.toml" | head -n 1)
: "${WASI_SDK:?set WASI_SDK to the wasi-sdk folder}"
wit=${HYSCRIBE_WIT:-$here/wit/sdk.wit}

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

# The theme world: a plugin's interfaces, the loop and the template tags.
wit-bindgen c --world theme --rename-world plugin --out-dir "$work/gen" "$wit" >&2
"$WASI_SDK/bin/clang" --target=wasm32-wasip1 --sysroot="$WASI_SDK/share/wasi-sysroot" \
  -Os -Wall -Wextra -nostartfiles -Wl,--no-entry -Wl,--strip-all \
  -I"$work/gen" -I"$here/src" \
  "$here/src/theme.c" "$work/gen/plugin.c" "$work/gen/plugin_component_type.o" \
  -o "$work/core.wasm" >&2
wasm-tools component new "$work/core.wasm" -o "$work/extension.wasm" >&2
if wasm-tools component wit "$work/extension.wasm" | grep -q 'wasi:'; then
  echo "the component imports WASI; the host refuses it" >&2
  exit 1
fi

cp "$here/hyscribe.ext.toml" "$here/LICENSE" "$work/"
cp -r "$here/public" "$work/public"
mkdir -p "$out"
hyx="$(cd "$out" && pwd)/$id-$version.hyx"
rm -f "$hyx"
(cd "$work" && zip -q -X -D -r "$hyx" hyscribe.ext.toml extension.wasm LICENSE public)
echo "$hyx"
sha256sum "$hyx" >&2
```

</details>

## Appendix C: the C++ plugin hyscribe-hello-cpp

<details>
<summary>hyscribe.ext.toml</summary>

```toml
[extension]
kind = "plugin"
id = "hyscribe-hello-cpp"
version = "0.1.0"
sdk = "0.9"
replaces = "hyscribe-hello-cpp/hyscribe-hello-cpp.php"
replaces_versions = ">=0.1"
compatibility = "full"
license = "AGPL-3.0-or-later"
name = "HyScribe Hello (C++)"
description = "A minimal plugin in C++."
author = "Example Author"
author_uri = "https://example.com/"
plugin_uri = "https://example.com/hyscribe-hello-cpp/"

[hooks]
filters = ["the_content"]
```

</details>

<details>
<summary>hello.cpp</summary>

```cpp
// SPDX-License-Identifier: AGPL-3.0-or-later
// HyScribe Hello (C++): a the_content filter that appends a paragraph, in C++.
// The bindings are C, so they are included inside extern "C", and the exports
// are defined with C linkage.
#include <cstdlib>
#include <cstring>
#include <string>

extern "C" {
#include "plugin.h"
}

static const uint32_t CB_CONTENT = 0;

extern "C" bool exports_hyscribe_sdk_guest_init(plugin_string_t *err) {
    plugin_string_t hook;
    plugin_string_set(&hook, "the_content");
    hyscribe_sdk_hooks_sdk_error_t refused;
    if (!hyscribe_sdk_hooks_add(&hook, HYSCRIBE_SDK_HOOKS_HOOK_KIND_FILTER, CB_CONTENT, 20, 1, &refused)) {
        plugin_string_dup(err, "the_content was refused");
        return false;
    }
    return true;
}

extern "C" bool exports_hyscribe_sdk_guest_activate(plugin_string_t *) { return true; }
extern "C" bool exports_hyscribe_sdk_guest_deactivate(plugin_string_t *) { return true; }
extern "C" bool exports_hyscribe_sdk_guest_upgrade(plugin_string_t *, plugin_string_t *) { return true; }
extern "C" bool exports_hyscribe_sdk_guest_uninstall(plugin_string_t *) { return true; }

extern "C" bool exports_hyscribe_sdk_guest_invoke(uint32_t, exports_hyscribe_sdk_guest_list_value_t *args,
                                                  exports_hyscribe_sdk_guest_value_t *ret, plugin_string_t *err) {
    if (args->len == 0 || args->ptr[0].f0 != HYSCRIBE_SDK_TYPES_VALUE_KIND_TEXT) {
        plugin_string_dup(err, "the_content gives text");
        return false;
    }
    std::string html(reinterpret_cast<const char *>(args->ptr[0].f3.ptr), args->ptr[0].f3.len);
    html += "<p>from C++</p>";
    // The host frees the answer with free(), so it is allocated with malloc().
    char *copy = static_cast<char *>(std::malloc(html.size()));
    std::memcpy(copy, html.data(), html.size());
    ret->f0 = HYSCRIBE_SDK_TYPES_VALUE_KIND_TEXT;
    ret->f1 = 0;
    ret->f2 = 0;
    ret->f3.ptr = reinterpret_cast<uint8_t *>(copy);
    ret->f3.len = html.size();
    return true;
}
```

</details>

<details>
<summary>wasi-stubs.c</summary>

```c
// SPDX-License-Identifier: AGPL-3.0-or-later
// Stubs for the few WASI functions the C or C++ standard library links in
// (stdio's write, seek and close, the clock). Defining them here makes the
// linker bind to these instead of importing them, so the module imports
// nothing from WASI. Each answers an error: there are no files or clocks.
#include <stdint.h>

#define STUB(name) __imported_wasi_snapshot_preview1_##name
#define EBADF 8
#define ENOSYS 52

uint16_t STUB(fd_write)(int32_t fd, const void *iovs, int32_t n, void *written) { (void)fd; (void)iovs; (void)n; (void)written; return EBADF; }
uint16_t STUB(fd_seek)(int32_t fd, int64_t off, int32_t whence, void *newoff) { (void)fd; (void)off; (void)whence; (void)newoff; return EBADF; }
uint16_t STUB(fd_close)(int32_t fd) { (void)fd; return EBADF; }
uint16_t STUB(clock_time_get)(int32_t id, int64_t precision, void *out) { (void)id; (void)precision; (void)out; return ENOSYS; }
```

</details>

<details>
<summary>build.sh</summary>

```sh
#!/bin/sh
# Builds hyscribe-hello-cpp and packages it as hyscribe-hello-cpp-<version>.hyx.
#   ./build.sh [out folder]    (the current folder by default)
# Needs: WASI_SDK (the wasi-sdk folder), wit-bindgen and wasm-tools on PATH, and zip.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
out=${1:-$PWD}
id=hyscribe-hello-cpp
version=$(sed -n 's/^version = "\(.*\)"/\1/p' "$here/hyscribe.ext.toml" | head -n 1)
: "${WASI_SDK:?set WASI_SDK to the wasi-sdk folder}"
flags="--target=wasm32-wasip1 --sysroot=$WASI_SDK/share/wasi-sysroot -Os"

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

wit-bindgen c --world plugin --out-dir "$work/gen" "$here/wit/sdk.wit" >&2
# The generated bindings and the stubs are C; only hello.cpp is C++.
"$WASI_SDK/bin/clang" $flags -c -I"$work/gen" "$work/gen/plugin.c" -o "$work/plugin.o" >&2
"$WASI_SDK/bin/clang" $flags -c "$here/wasi-stubs.c" -o "$work/stubs.o" >&2
"$WASI_SDK/bin/clang++" $flags -Wall -Wextra -fno-exceptions -fno-rtti \
  -nostartfiles -Wl,--no-entry -Wl,--strip-all -I"$work/gen" \
  "$here/hello.cpp" "$work/plugin.o" "$work/stubs.o" "$work/gen/plugin_component_type.o" \
  -o "$work/core.wasm" >&2
wasm-tools component new "$work/core.wasm" -o "$work/extension.wasm" >&2
if wasm-tools component wit "$work/extension.wasm" | grep -q 'wasi:'; then
  echo "the component imports WASI; the host refuses it" >&2
  exit 1
fi

cp "$here/hyscribe.ext.toml" "$here/LICENSE" "$work/"
mkdir -p "$out"
hyx="$(cd "$out" && pwd)/$id-$version.hyx"
rm -f "$hyx"
(cd "$work" && zip -q -X -D "$hyx" hyscribe.ext.toml extension.wasm LICENSE)
echo "$hyx"
sha256sum "$hyx" >&2
```

</details>

