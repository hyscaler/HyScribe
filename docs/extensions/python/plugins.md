# Writing a HyScribe plugin in Python

This guide builds one complete plugin, `hyscribe-hello-python`, from an empty folder to an installed, activated and tested extension. It is the Python counterpart of the Rust guide's example: a content filter, a shortcode, a `wp_head` action, an option, a settings page, REST routes and a small table of its own. Every step was run: the plugin was built with componentize-py, packaged, installed into a HyScribe built from this repository over the default install fixture, activated, and each feature was checked over HTTP. The full source is in the [appendix](#appendix-the-full-source).

**Status: experimental.** It works end to end, with costs a Rust plugin does not have: an 18 MB component, about five seconds of compilation on the first request after each start, about 1 ms more per request that runs it, and about 290 MB more server memory (see [Size and speed](#16-size-and-speed)). Use Rust for anything a busy site runs; Python suits a small plugin, a prototype or a team that only writes Python.

You should know how WordPress plugins work and some Python. The [Rust guide](../rust/plugins.md) explains the host's rules in more depth; this guide repeats what a Python author needs and points there for the rest.

## How it works

- [componentize-py](https://github.com/bytecodealliance/componentize-py) (Bytecode Alliance) generates Python bindings from [sdk.wit](../../../crates/hyscribe-ext/wit/sdk.wit) and builds a WebAssembly component holding CPython 3.14, your code and the bindings
- It imports your app at build time and snapshots the result, so every instance starts with your modules already loaded
- The host links only the `hyscribe:sdk` interfaces and refuses a component that imports anything else, WASI included. componentize-py's `--stub-wasi` replaces every WASI import with a stub that traps, which leaves only `hyscribe:sdk` (section 11)
- A thin helper module, `hyscribe.py`, gives the bindings WordPress's names (`add_filter`, `add_shortcode`, `get_option`, `register_rest_route`) and turns PHP values into Python values and back

## 1. Prerequisites

- componentize-py **0.25.1**, exactly. 0.26.0 builds a component that imports a type interface of its own (`componentize-py:init/types`), which the host refuses (section 15). It is on PyPI as a wheel with the tool inside; Python 3.9 or later runs it:
  ```
  pip download --no-deps -d dl componentize-py==0.25.1
  sha256sum dl/componentize_py-0.25.1-cp39-abi3-manylinux_2_28_x86_64.whl
  # 8623cd8cab8453cb0cd8bf03f3c7103420d06f2f3d360186a280a70a1ca5e89f, as PyPI lists it
  pip install --no-deps --target cpy dl/componentize_py-0.25.1-*.whl
  export PATH=$PWD/cpy/bin:$PATH PYTHONPATH=$PWD/cpy
  ```
- `zip`, to package the `.hyx`
- `sdk.wit` from a checkout of this repository: `crates/hyscribe-ext/wit/sdk.wit` (SDK 0.10 in a current checkout; this guide was run against 0.9, see the note in [the guides' index](../README.md)). The SDK has no Python package; the bindings are generated from this file
- A HyScribe to try the plugin on: a [release archive](https://github.com/hyscaler/HyScribe/releases), or a checkout built with `cargo build --release -p hyscribe`, and a MariaDB or MySQL database, see [docs/operators/install.md](../../operators/install.md)
- Optional: [wasm-tools](https://github.com/bytecodealliance/wasm-tools) (1.264.0 was used) to list a component's imports

No Rust toolchain is needed for the plugin itself.

## 2. Create the project

```
hyscribe-hello-python/
  hyscribe.ext.toml        the manifest
  LICENSE
  build.sh                 builds and packages the .hyx
  app.py                   the plugin
  hyscribe.py              WordPress names over the generated bindings
  wit/sdk.wit              copied from crates/hyscribe-ext/wit/sdk.wit
  public/css/hello.css     files served from the package
  tests/fakehost.py        an in-memory host for unit tests
  tests/test_app.py
```

Copy the interface in: `mkdir wit && cp ../HyScribe/crates/hyscribe-ext/wit/sdk.wit wit/`.

To read the generated API, write the bindings out once. `build.sh` does not need them on disk, since componentize-py generates them again on each build:

```
componentize-py -d wit -w plugin bindings bindings
```

This writes `bindings/wit_world/`: `imports/` has one module per SDK interface (`hooks.py`, `options.py`, `rest.py`, `db.py` and the rest), with a typed function for each WIT function and a docstring from the WIT, and `exports/__init__.py` has the `Guest` protocol the plugin implements. The mapping is mechanical:

| WIT | Python |
| --- | --- |
| `func add(hook: string, ...)` in `interface hooks` | `wit_world.imports.hooks.add(hook, ...)` |
| `result<T, sdk-error>` | returns `T`; the error is raised as `componentize_py_types.Err`, its `.value` an `SdkError_Denied`, `SdkError_Invalid` or `SdkError_Failed` |
| `option<T>` | `T` or `None` |
| `record route { ... }` | a dataclass, `rest.Route(namespace, path, methods, callback, permission, args)` |
| `enum value-kind` | `types.ValueKind.TEXT` and so on |
| `list<u8>` | `bytes` |
| `type value = tuple<value-kind, s64, f64, string>` | a 4-tuple `(kind, int, float, str)` |

The smallest plugin that loads is a module with a `Guest` class:

```python
from wit_world import exports


class Guest(exports.Guest):
    def init(self): ...          # register hooks, shortcodes, routes, pages
    def activate(self): ...
    def deactivate(self): ...
    def upgrade(self, previous_version): ...
    def uninstall(self): ...
    def invoke(self, n, args): ...   # run callback number n
```

- componentize-py finds the class by its name, `Guest`, after the WIT interface `guest`
- `init` runs once, when the package loads, and is the only place to register things. It never runs per request
- A fresh instance serves every request and never runs `init` again, so the host calls a callback by its number. The numbers must not depend on `init` having run: `hyscribe.py` numbers callbacks when the module is imported (section 4), and the build-time snapshot keeps that list
- A method fails by raising `Err("why")`; the host logs the text

## 3. The manifest

`hyscribe.ext.toml` is the same format as a Rust plugin's, read strictly:

```toml
[extension]
kind = "plugin"
id = "hyscribe-hello-python"
version = "0.1.0"
sdk = "0.9"
replaces = "hyscribe-hello-python/hyscribe-hello-python.php"
replaces_versions = ">=0.1"
compatibility = "full"
license = "AGPL-3.0-or-later"
name = "HyScribe Hello (Python)"
description = "The example plugin written in Python: a content filter, a shortcode, a settings page, REST routes and a table."
author = "Example Author"
author_uri = "https://example.com/"
plugin_uri = "https://example.com/hyscribe-hello-python/"

[capabilities]
options = ["hello_greeting"]

[hooks]
actions = ["wp_head", "wp_enqueue_scripts"]
filters = ["the_content"]
shortcodes = ["hello"]

[rest]
namespaces = ["hello-py/v1"]

[database]
own = ["hello_py_log"]
```

- `sdk = "0.9"`: the bindings come from SDK 0.9's WIT, so every import is `hyscribe:sdk/...@0.9.0`
- The default limits are enough. The Python instance fits in the default 16 MiB of memory, and its callbacks run well inside 50 ms; `[limits]` is not needed
- Every key, grant and limit is explained in the [Rust guide's section 3](../rust/plugins.md#3-the-manifest) and in [EXTENSIONS.md](../../EXTENSIONS.md#manifest)

## 4. Hooks

`hyscribe.py` numbers callbacks with a decorator. The number is the function's position among the decorated functions of the module, fixed when the module is imported:

```python
_callbacks = []
_numbers = {}


def callback(fn):
    """Gives a function its number, in the order the module defines them."""
    _numbers[fn] = len(_callbacks)
    _callbacks.append(fn)
    return fn
```

`add_filter` and `add_action` take the function, and pass its number to `hooks.add`:

```python
def add_filter(hook, fn, priority=10, accepted_args=1):
    _call(_hooks.add, hook, _hooks.HookKind.FILTER, number(fn), priority, accepted_args)
```

In `app.py`, `register()` runs from `Guest.init`:

```python
wp.add_filter("the_content", content, 20, 1)
wp.add_action("wp_head", head, 10, 0)
wp.add_action("wp_enqueue_scripts", enqueue, 10, 0)
```

A callback gets the hook's arguments as Python values and answers one. `Guest.invoke` calls `hyscribe.invoke`, which lifts each argument and lowers the answer:

| PHP | Python |
| --- | --- |
| `null` | `None` |
| `true`, `false` | `bool` |
| integer, float | `int`, `float` |
| string | `str` |
| array, object | `dict` or `list` (crossing as JSON) |

The filter:

```python
@callback
def content(html):
    if not isinstance(html, str):
        return None
    try:
        singular = wp.is_singular()
    except wp.SdkError:
        # Content rendered outside a page view, such as in a REST answer.
        singular = False
    return html + note(greeting()) if singular else html
```

- `is_singular()` is `context.conditional("is_singular", [])`. When the host renders a post's content for a REST answer there is no page, and the call raises; the filter then leaves the content alone
- An action that prints (`wp_head`, `wp_footer`, `wp_body_open`) prints the string its callback answers. `head` answers `<meta name="hello-plugin" content="python 0.1.0">`
- A callback that raises is logged and the hook's value stays as it was. `Guest.invoke` turns any Python exception into an `Err` whose text names the exception, so the log says what happened

Escape what you add. `esc_html` in `hyscribe.py` is WordPress's: it escapes `&`, `<`, `>` and both quotes, and leaves valid entities as they are. Python's `html.escape` double-encodes entities and is not the same function.

```python
def note(text):
    return f'<p class="hello-note">{wp.esc_html(text)}</p>'
```

### Page context on `template_redirect`

The page context answers on `template_redirect` as well, before any template renders, and in a REST request, over the request's main query as PHP answers there. On `template_redirect` the conditional tags (`is_embed()`, `is_singular()`, `is_404()` and the rest), the request URI, the locale and `is_user_logged_in()` are what PHP's are at that point, `get_the_ID()` is the main query's first post and `in_the_loop()` is false. In a REST request, which PHP serves before its main query runs, the conditional tags are false and `get_the_ID()` is the post being prepared. What is enqueued on `template_redirect` prints on the page that follows; nothing prints there itself, and a database read that fails there fails its call, not the request. The hook goes in the manifest's `[hooks] actions`. Not wrapped as a call of its own: `context.conditional("is_embed", [])` and `context.get("REQUEST_URI", [])` are the WIT imports, as the helper's `is_singular()` uses them. Ending the request is `wit_world.imports.rewrite.respond`, which `hyscribe.py` does not wrap.

## 5. A shortcode

`add_shortcode` registers a tag the manifest lists. The callback gets the attributes (a `dict`, or an empty `list` when there are none, as PHP's empty array), the enclosed content and the tag:

```python
wp.add_shortcode("hello", shortcode)


@callback
def shortcode(atts, content=None, tag=None):
    name = atts.get("name") if isinstance(atts, dict) else None
    name = name if isinstance(name, str) else "World"
    return f'<span class="hello-shortcode">Hello, {wp.esc_html(name)}!</span>'
```

A post containing `[hello name="Ada <b>"] and [hello]` rendered:

```html
<span class="hello-shortcode">Hello, Ada &lt;b&gt;!</span> and <span class="hello-shortcode">Hello, World!</span>
```

## 6. Options and a settings page

`get_option`, `update_option` and `delete_option` work on names in `[capabilities] options`. `get_option` answers the default for an option that does not exist:

```python
def greeting():
    saved = wp.get_option(OPTION)
    return saved if isinstance(saved, str) and saved else DEFAULT_GREETING
```

The settings API, registered in `register()` with WordPress's names:

```python
wp.add_options_page("HyScribe Hello (Python)", "HyScribe Hello (Python)", "manage_options", PAGE, settings_page)
wp.register_setting(GROUP, OPTION, {"type": "string"}, sanitize)
wp.add_settings_section("hello_main", "Greeting", section, PAGE)
wp.add_settings_field(OPTION, "Greeting", field, PAGE, "hello_main", {"label_for": "hello_greeting"})
```

- `add_options_page` is `admin.add_page` with `parent = "options-general.php"`. hs-admin shows it at `/hs-admin/options-general?page=hyscribe-hello-python` and checks the capability before the callback runs
- The page callback answers the markup. `settings_fields(group)` answers the host's hidden fields with the group's nonce. `do_settings_sections(page)` walks `admin.sections(page)`: a `Piece_Markup` is the host's markup, a `Piece_Call` names one of your callbacks and its argument as JSON, which the helper runs in place. A component cannot be entered while it runs, so the SDK side runs its own callbacks, as the Rust SDK does
- The page callback is called with one argument; accept it (`def settings_page(*_)`), or the call fails with a `TypeError` in the log

```python
@callback
def settings_page(*_):
    return (
        '<div class="wrap"><h1>HyScribe Hello (Python)</h1><form method="post" action="options.php">'
        + wp.settings_fields(GROUP)
        + wp.do_settings_sections(PAGE)
        + wp.SUBMIT_BUTTON
        + "</form></div>"
    )
```

The page rendered with its heading, the section text, the field with the saved value escaped, and the hidden `option_page`, `action`, `_wpnonce` and `_wp_http_referer` fields. Saving through `options.php` answered "The hello_settings options page is not in the allowed options list" on the build tested, as the Rust guide's section 6 describes for v0.2.5; the example's REST route saves the option instead (section 7).

### Options in `init` and cron

`get_option` is also served in `init`, where the host loads the package again once an option read there changes. Read it inside `Guest.init`, not at import time, which the build snapshots.

`hyscribe.py` has no cron helpers; the bindings have `wit_world.imports.cron`. `cron` in `sdk.wit` has three functions: `schedule(timestamp, recurrence, hook, args)` (`wp_schedule_event()`, or `wp_schedule_single_event()` without a recurrence), `unschedule(hook, args)` (`wp_clear_scheduled_hook()`, answering the number of events removed) and `next(hook, args)` (`wp_next_scheduled()`). Wrappers in the style of the module's other calls, with `_call` raising on an error:

```python
from wit_world.imports import cron as _cron


def schedule_event(timestamp, recurrence, hook, args=()):
    return _call(_cron.schedule, timestamp, recurrence, hook, [lower(a) for a in args])


def next_scheduled(hook, args=()):
    return _cron.next(hook, [lower(a) for a in args])
```

The hook must be in the manifest's `[hooks] actions` and must not be a core hook. The service's cron then fires each due event of that hook to the callback registered for it, in an action with no user, with the event's arguments, and counts the run against the extension's limits. A recurrence is one `wp_get_schedules()` knows (`hourly`, `twicedaily`, `daily`, `weekly`), the timestamp is in seconds, and a duplicate single event is left out without an error, as in PHP. The events are WordPress's own `cron` option, so switching back to PHP finds them. The `fakehost` of section 10 answers only what it implements, so a test of cron code adds `cron` to it.

## 7. A REST route

`register_rest_route` takes the namespace, the path, the methods, the callback, the permission callback and the `args` schema as a Python dict:

```python
wp.register_rest_route(NAMESPACE, "/greeting", ["GET"], greeting_route, open_route)
wp.register_rest_route(NAMESPACE, "/greeting", ["POST"], greeting_set, can_manage,
                       {"greeting": {"type": "string", "required": True}})
wp.register_rest_route(NAMESPACE, "/log", ["GET"], log_list, can_manage)
wp.register_rest_route(NAMESPACE, "/log", ["POST"], log_add, can_manage,
                       {"message": {"type": "string", "required": True}})
```

- A callback gets the request as a dict: `method`, `route`, `params` (as `get_params()` gives them), `content_type` and `body`
- The permission callback runs first and answers `True` or `False`. `can_manage` is `auth.user_can("manage_options", [])`, which answers for the REST API's user
- `rest_response(data, status)` builds the `WP_REST_Response` shape (`status`, `headers`, `data`) and `rest_error(code, message, status)` the `WP_Error` shape. A plain value answers 200 with that value as data
- The schema is checked before your callback, with WordPress's errors (`rest_missing_callback_param`, `rest_invalid_param`); cookie and nonce checks, `_fields` and `_envelope` are done for you

```python
@callback
def greeting_set(request):
    clean = clean_greeting(str(request["params"].get("greeting", "")))
    wp.update_option(OPTION, clean)
    return wp.rest_response({"greeting": clean})
```

On plain permalinks call it as `/index.php?rest_route=/hello-py/v1/greeting`.

## 8. Own tables, statements and the lifecycle

The table is created with `dbDelta()` in `activate` and `upgrade`, written as `dbDelta()` expects:

```python
def create_table():
    wp.db_delta(
        f"CREATE TABLE {wp.table(TABLE)} (\n"
        "  id bigint(20) unsigned NOT NULL AUTO_INCREMENT,\n"
        "  created datetime NOT NULL DEFAULT '0000-00-00 00:00:00',\n"
        "  message varchar(200) NOT NULL DEFAULT '',\n"
        "  PRIMARY KEY  (id)\n"
        f") {wp.charset_collate()};"
    )
```

Statements go through `db.query`, which takes a statement as pieces: each piece is a query with `%s`, `%d` and `%f` placeholders and its values, as `$wpdb->prepare()` takes them. The values never become SQL text. `hyscribe.query(sql, *args)` sends one piece and answers what `$wpdb` keeps: `rows` (dicts of text, `None` for `NULL`), `insert_id`, `rows_affected` and `last_query`. A refused or failed statement raises `SdkError` with `last_error`.

```python
@callback
def log_add(request):
    message = wp.wp_strip_all_tags(str(request["params"].get("message", "")), True)[:200]
    if not message:
        return wp.rest_error("hello_empty", "The message is empty.", 400)
    now = wp.current_time("mysql", True)
    done = wp.query(f"INSERT INTO {wp.table(TABLE)} (created, message) VALUES (%s, %s)", now, message)
    return wp.rest_response({"id": done.insert_id}, 201)
```

- Table names come from `wp.table()` (the prefix and your own table's name), never from input
- The Rust SDK's `insert`, `update`, `get_results` and the other `$wpdb` helpers are built on the same `db.query`; the Python helper has only `query`. Write `INSERT`, `UPDATE` and `SELECT` with placeholders
- `db_delta` runs only in `activate`, `upgrade` and `uninstall`; `drop_table` only in `uninstall`

The lifecycle methods turn an `SdkError` into the `Err` the host reads:

| Method | When it runs | What the example does |
| --- | --- | --- |
| `init` | Each time the package loads, once | Registers everything |
| `activate` | Where PHP fires `activate_{$plugin}` | Creates the table |
| `deactivate` | Where PHP fires `deactivate_{$plugin}` | Nothing |
| `upgrade(previous_version)` | The first request a new version of an active plugin serves | Creates the table again |
| `uninstall` | Before `hyscribe plugin delete` removes the files | Deletes the option and drops the table |

## 9. Scripts and styles

`wp_enqueue_style` in the helper registers and enqueues in one call, from a `wp_enqueue_scripts` callback:

```python
@callback
def enqueue():
    wp.wp_enqueue_style("hello-py-style", "css/hello.css", "0.1.0")
    wp.wp_add_inline_style("hello-py-style", INLINE_CSS)
```

The head got `<link rel='stylesheet' id='hello-py-style-css' href='.../wp-content/plugins/hyscribe-hello-python/css/hello.css?ver=0.1.0' media='all' />` and `<style id="hello-py-style-inline-css">` with the rule.

## 10. Testing

componentize-py builds against the generated bindings, which only exist inside the component. To test the plugin with plain CPython, `tests/fakehost.py` puts small fakes of `wit_world.imports.*` and `componentize_py_types` into `sys.modules` before `app` is imported: options in a dict, conditional tags in a set, registrations and SQL kept in lists. It checks behavior, not grants.

```python
fakehost.install()
import app
import hyscribe as wp
from fakehost import ValueKind, state


class HelloTests(unittest.TestCase):
    def setUp(self):
        state.__init__()
        app.Guest().init()

    def call(self, fn, *args):
        """What the host does: the callback by its number, values crossing as the WIT tuple."""
        return wp.lift(app.Guest().invoke(wp.number(fn), [wp.lower(a) for a in args]))

    def test_the_content_gains_the_note_on_a_single_post_only(self):
        state.options[app.OPTION] = (ValueKind.TEXT, 0, 0.0, "Hi & bye")
        self.assertEqual(self.call(app.content, "<p>x</p>"), "<p>x</p>")
        state.conditionals.add("is_singular")
        self.assertEqual(self.call(app.content, "<p>x</p>"), '<p>x</p><p class="hello-note">Hi &amp; bye</p>')
```

```
$ python3 -m unittest discover -s tests
........
Ran 8 tests in 0.000s
OK
```

The fakes stand in for the calls the example makes only. A hook missing from the manifest passes here and is refused when the component loads, so install the package on a real site as well (section 12).

## 11. Build and package

### Getting rid of WASI

componentize-py targets `wasm32-wasip2`, and its components import 26 WASI interfaces (`wasi:cli/*`, `wasi:filesystem/*`, `wasi:sockets/*`, `wasi:clocks/*`, `wasi:random/*`, `wasi:io/*`). The host links none of them. What was tried:

| Approach | Result |
| --- | --- |
| `componentize-py componentize --stub-wasi` (0.25.1) | **Works.** Every WASI import becomes a stub inside the component that traps if called. The component imports only `hyscribe:sdk` |
| The same with 0.26.0 | Refused: the component still imports `componentize-py:init/types`, a type-only interface of the build tool, and exports its `init` function |
| 0.26.0 plus a component exporting `componentize-py:init/types`, composed with `wac` 0.12.1 to export only `guest` | `wac compose` fails: "type not valid to be used as import" |
| No stubs, then [WASI-Virt](https://github.com/bytecodealliance/WASI-Virt) (commit `bca61c2`) with `--stdout=ignore --stderr=ignore --stdin=ignore`, denying the rest | Composes, and no WASI import is left, but `init` traps in `wasi:cli/environment.get-arguments`, so the package does not load |

With `--stub-wasi`, anything that reaches WASI at run time traps, and a trap is a counted fault (section 13). In practice:

- `print()` and anything else writing to standard output or error traps. This was tested: a `print` in the `wp_head` callback logged `Trap(... libc.so!stdout_get_stdout ... builtin_print ...)` and a fault. Return text instead, or raise `Err` with what you would have printed
- An exception that escapes to the interpreter would print a traceback and trap. `Guest.invoke` catches every exception and raises `Err` with its type and message, which the host logs without a fault
- No files, sockets, environment or clock: use the SDK's `clock`, `http`, `options` and `transients`
- The `random` module is seeded once at build time, so every instance gives the same sequence. Never use it for anything secret; ask the host (`wp_generate_password` and nonces live there)

### build.sh

`build.sh` builds the component and zips the `.hyx` as the Rust guide's does: the manifest, `extension.wasm`, `LICENSE` and `public/`, no folder entries, no extra attributes.

```sh
#!/bin/sh
# Builds hyscribe-hello-python and packages it as hyscribe-hello-python-<version>.hyx.
#   ./build.sh [out folder]    (the current folder by default)
# Needs: componentize-py 0.25.1 and zip.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
out=${1:-$PWD}
id=hyscribe-hello-python
version=$(sed -n 's/^version = "\(.*\)"/\1/p' "$here/hyscribe.ext.toml" | head -n 1)

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

# The component: CPython, the app and its bindings, every WASI import
# replaced by a stub that traps, so it imports only hyscribe:sdk.
(cd "$here" && componentize-py -d wit -w plugin componentize --stub-wasi app -o "$work/extension.wasm") >&2

cp "$here/hyscribe.ext.toml" "$here/LICENSE" "$work/"
cp -r "$here/public" "$work/public"

mkdir -p "$out"
hyx="$(cd "$out" && pwd)/$id-$version.hyx"
rm -f "$hyx"
# No folder entries and no extra attributes: only the files.
(cd "$work" && zip -q -X -D -r "$hyx" hyscribe.ext.toml extension.wasm LICENSE public)
echo "$hyx"
sha256sum "$hyx" >&2
```

- `-d wit -w plugin` picks the `plugin` world of `wit/sdk.wit`; `app` is the module holding `Guest`. componentize-py looks for it, and for `hyscribe.py`, in the current folder
- The build took under two seconds

```
$ ./build.sh out
Component built successfully
out/hyscribe-hello-python-0.1.0.hyx
$ unzip -l out/hyscribe-hello-python-0.1.0.hyx
      728  hyscribe.ext.toml
 18461683  extension.wasm
    34780  LICENSE
       39  public/css/hello.css
```

Check what the component imports before installing:

```
$ unzip -o -q out/hyscribe-hello-python-0.1.0.hyx extension.wasm -d check
$ wasm-tools component wit check/extension.wasm | awk '/^world/,/^}/' | grep '^  import' | grep -v hyscribe:sdk
$
```

Nothing printed: only `hyscribe:sdk` interfaces. The world also exports an `exports` instance with componentize-py's `init` function beside `hyscribe:sdk/guest`; the host ignores exports it does not call.

## 12. Install and activate

The `.env`, the install command, activation and signing are exactly as in the [Rust guide's section 12](../rust/plugins.md#12-install-and-activate). In short:

```
$ ./hyscribe plugin install --unsigned out/hyscribe-hello-python-0.1.0.hyx
Installed HyScribe Hello (Python) 0.1.0 into plugins/hyscribe-hello-python/, standing in for hyscribe-hello-python/hyscribe-hello-python.php, unsigned (no signature out/hyscribe-hello-python-0.1.0.hyx.minisig beside it).
It asks for:
  hooks: Hooks, its actions, filters and shortcodes
  ...
Decide its permissions with `hyscribe plugin grants hyscribe-hello-python` or on its Permissions screen, and activate it from the Plugins screen.
```

The install took five seconds, nearly all of it compiling the component to check that it loads and to run `init`. Then activate it on `/hs-admin/plugins`, which creates `wp_hello_py_log`.

### What was checked

With a post containing `[hello name="Ada <b>"] and [hello]` on the default install fixture:

| Feature | Result |
| --- | --- |
| `the_content` filter | `<p class="hello-note">...</p>` after a single post's content, and not on the home page's list |
| Shortcode | Escaped output as in section 5 |
| `wp_head` action | `<meta name="hello-plugin" content="python 0.1.0">` in the head |
| Style | The link tag and the inline rule (the file itself 404, as in section 9) |
| `GET /hello-py/v1/greeting` as a visitor | `{"greeting":"Hello from HyScribe"}` |
| `POST /hello-py/v1/greeting` | As the administrator with the `X-WP-Nonce`: 200, the option saved through `clean_greeting`; as a visitor 401 `rest_forbidden` |
| `POST /hello-py/v1/log` with `{"message":"first <b>entry</b>"}` | 201 `{"id":1}`; a message empty after stripping tags 400 `hello_empty`; none at all 400 `rest_missing_callback_param` |
| `GET /hello-py/v1/log` | As the administrator `[{"id":1,"created":"...","message":"first entry"}]`; as a visitor 401 |
| Settings page | Renders under Settings with the group's fields and the saved value escaped; the save is the limit in section 6 |
| Deactivate, then `hyscribe plugin delete hyscribe-hello-python` | `uninstall` dropped the table and deleted the option |

## 13. Debugging

The host's log is the same as for any extension, one line per problem:

```
extension hyscribe-hello-python: the_content Some(0): Guest("SdkError: no page is being rendered")
extension hyscribe-hello-python: hyscribe-hello-python Some(4): Guest("TypeError: settings_page() takes 0 positional arguments but 1 was given")
```

- `Some(n)` is the callback's number: its position among the `@callback` functions in `app.py`, counting from 0
- A `Guest(...)` line is an `Err` your code raised, or an exception `Guest.invoke` caught. It is logged, the hook's value is kept, and it is not a fault
- A `Trap(...)` line is a fault, with a WebAssembly backtrace through `libpython3.14.so`. The usual cause is reaching WASI (`print`, `open`, `os.environ`). Three faults in ten minutes disable the plugin until it is activated again
- Since `print` traps, debug by raising: `raise Err(f"state: {value!r}")` puts the text in the log for one call

Limits and their defaults are in the [Rust guide's section 13](../rust/plugins.md#limits).

## 14. Security rules for authors

The [Rust guide's rules](../rust/plugins.md#14-security-rules-for-authors) all apply. For Python in particular:

- Escape with the helper's `esc_html` and `esc_attr`, which are WordPress's, and `esc_url` through the host (`context.get("esc_url", ...)`)
- Never build SQL with f-strings from input. Only the table name, from `wp.table()`, goes into the text; every value goes in as a placeholder's argument
- Validate in the route's `args` schema, then sanitize: `log_add` strips tags through the host's `wp_strip_all_tags` and cuts to 200 characters
- Do not rely on `random`, `secrets` or `uuid` for anything secret: their seed is fixed at build time
- Only the modules your app imports are reachable, and with stubbed WASI none of them can reach a file, a socket or the environment. Everything goes through the grants of the manifest

## 15. Troubleshooting

| Symptom | Cause and fix |
| --- | --- |
| `the component does not load: Refused("componentize-py:init/types is not of SDK 0.9, which its manifest names")` | Built with componentize-py 0.26.0. Use 0.25.1 |
| `Refused("wasi:cli/environment@0.2.x is not of SDK 0.9 ...")` or another `wasi:` name | Built without `--stub-wasi` |
| `ModuleNotFoundError: No module named 'wit.exports'` during the build | Code written for 0.26's bindings (`wit`, decorators). 0.25.1 names the package `wit_world` and finds the `Guest` class by name |
| `ModuleNotFoundError: No module named 'wit_world.imports.hyscribe'` | In 0.25.1 the interfaces are directly under `wit_world.imports` (`wit_world.imports.hooks`) |
| `Trap(... builtin_print ...)` in the log | `print` reaches stubbed WASI. Remove it |
| A callback's `TypeError: ... positional arguments` | The host passed more arguments than the function takes. Match `accepted_args`, or take `*_` |
| The plugin shows Deactivate but does nothing after an update | The manifest's grants or limits changed. Deactivate and activate it again to approve them |
| The first page after a restart takes seconds | The component is compiled on first use after each start (section 16) |

Everything in the [Rust guide's troubleshooting](../rust/plugins.md#15-troubleshooting) about manifests, signing and logins applies as well.

## 16. Size and speed

Measured on the same machine and server, against the Rust guide's `hyscribe-hello` built with its own `build.sh` settings. Times are medians of 40 to 60 requests with curl on 127.0.0.1, the page cache bypassed:

| | Python | Rust |
| --- | --- | --- |
| `extension.wasm` | 18,461,683 bytes (17.6 MiB) | 161,782 bytes |
| `.hyx` | 6,272,255 bytes (6.0 MiB) | 74,837 bytes |
| `hyscribe plugin install` | 5.1 s | 0.18 s |
| First request after a server start | 5.2 to 6.4 s | 0.16 s (0.09 s with no plugin) |
| `GET` of the plugin's greeting route | 1.48 ms | 0.50 ms |
| A single post with the filter, shortcode, head and style | 3.66 ms | 2.70 ms (2.29 ms with no plugin) |
| Server memory after ten page views | about 320 MB | about 31 MB (31 MB with no plugin) |

- The first request after each start compiles the 18 MB component with Cranelift; the build tested keeps no compiled code between starts
- After that, each request that runs the plugin creates a fresh instance from the snapshot, about 1 ms more than a Rust instance
- The memory is the compiled CPython and its instances; it is paid once per Python plugin

## Themes in Python

A classic theme is a component of the `theme` world: it exports `guest`, as a plugin does, and `theme-guest`, whose `render(file)` answers the bytes of a template file the host picked. This was built and tested as `hyscribe-hello-python-theme`, a minimal theme with one template file, `index.php`, printed from Python. Its source is in the [appendix](#appendix-the-full-source).

What it needs:

- `componentize-py -d wit -w theme componentize --stub-wasi theme -o extension.wasm`: the `theme` world, and the module `theme.py`
- Two classes in that module, found by name: `Guest` (as for a plugin) and `ThemeGuest` with `render(self, file) -> bytes`
- In `init`, `theme_setup.templates([...])` lists the template files, as `TemplateFile(file, name, post_types)`. The host resolves the template hierarchy over this list and calls `render` with the file it picked
- `template.print(name, args)` answers the bytes of a template tag (`wp_head`, `body_class`, `post_class`, `the_content`, `get_the_title`, `get_permalink`, `wp_footer`); `template.have_posts()` and `template.the_post()` are the loop; `template.conditional` is a conditional tag. Text tags are escaped by the theme, as in PHP
- A manifest with `kind = "theme"`, no `replaces` and no name or author keys; the theme's headers are in `public/style.css`, as the [Rust theme guide](../rust/themes.md#what-a-package-holds) describes

The loop of `index.php`:

```python
while template.have_posts():
    template.the_post()
    page += [b"<article ", tag("post_class"), b'>\n<h2><a href="', text("get_permalink"), b'">',
             text("get_the_title"), b"</a></h2>\n"]
    page.append(tag("the_content") if template.conditional("is_singular", []) else tag("the_excerpt"))
    page.append(b"</article>\n")
```

It was installed as the Rust theme guide describes (`hyscribe plugin install` refuses a theme): unzipped into `themes/hyscribe-hello-python-theme/`, its manifest copied to `approved.ext.toml`, `template` and `stylesheet` set to its id, and the cache flushed. What was checked:

| Page | Result |
| --- | --- |
| Front page | 200 with core's head, `<body class="home blog wp-theme-hyscribe-hello-python-theme">`, the site name linked to `home_url`, and one article per post with `post_class` |
| Single post | The post's content with the Python plugin's shortcode and note in it, and the plugin's meta tag in the head |
| Unknown post | 404 |
| Page time | 3.29 ms median for the single post, with the Python plugin also active |

Untested in Python: a theme with several template files, `get_header` and `get_template_part` (`template.part`), menus, widget areas, the Customizer and child themes. They are the same WIT calls the Rust theme makes, so they should work the same way, but they were not run. The same costs as a plugin apply: 18 MB, seconds of compilation at the first request, and about 290 MB of server memory.

## Where to go next

- [Writing a plugin in Rust](../rust/plugins.md): the same example with the full SDK, its test host and the host's rules in more depth
- [Writing a theme in Rust](../rust/themes.md): classic, block and child themes
- [docs/EXTENSIONS.md](../../EXTENSIONS.md): the manifest in full and every SDK call against its WordPress function
- [sdk.wit](../../../crates/hyscribe-ext/wit/sdk.wit): the interface the bindings come from; each function's docstring is in the generated modules

## Appendix: the full source

The plugin's `hyscribe.ext.toml` and `build.sh` are shown in full in sections 3 and 11. `wit/sdk.wit` is a copy of [crates/hyscribe-ext/wit/sdk.wit](../../../crates/hyscribe-ext/wit/sdk.wit) and `LICENSE` the AGPL text. The theme uses the same `hyscribe.py`.

<details>
<summary>hyscribe-hello-python/app.py</summary>

```python
"""HyScribe Hello for Python: a content filter, a shortcode, a head tag, a
settings page, REST routes and a small table, as one example plugin."""

from componentize_py_types import Err
from wit_world import exports

import hyscribe as wp
from hyscribe import callback

OPTION = "hello_greeting"
GROUP = "hello_settings"
PAGE = "hyscribe-hello-python"
TABLE = "hello_py_log"
NAMESPACE = "hello-py/v1"
DEFAULT_GREETING = "Hello from HyScribe"
INLINE_CSS = ".hello-note { border-left: 4px solid #2271b1; padding: 0.5em 1em; }"


def greeting():
    """The greeting the site owner saved, or the default."""
    saved = wp.get_option(OPTION)
    return saved if isinstance(saved, str) and saved else DEFAULT_GREETING


def clean_greeting(raw):
    """What the settings field saves: no angle brackets, at most 80 characters."""
    plain = raw.replace("<", "").replace(">", "")
    return plain.strip()[:80]


def note(text):
    """The note the_content gains, escaped."""
    return f'<p class="hello-note">{wp.esc_html(text)}</p>'


# Callbacks: each gets the hook's arguments as Python values and answers one.


@callback
def content(html):
    if not isinstance(html, str):
        return None
    try:
        singular = wp.is_singular()
    except wp.SdkError:
        # Content rendered outside a page view, such as in a REST answer.
        singular = False
    return html + note(greeting()) if singular else html


@callback
def head():
    return '<meta name="hello-plugin" content="python 0.1.0">\n'


@callback
def enqueue():
    wp.wp_enqueue_style("hello-py-style", "css/hello.css", "0.1.0")
    wp.wp_add_inline_style("hello-py-style", INLINE_CSS)


@callback
def shortcode(atts, content=None, tag=None):
    name = atts.get("name") if isinstance(atts, dict) else None
    name = name if isinstance(name, str) else "World"
    return f'<span class="hello-shortcode">Hello, {wp.esc_html(name)}!</span>'


@callback
def settings_page(*_):
    return (
        '<div class="wrap"><h1>HyScribe Hello (Python)</h1><form method="post" action="options.php">'
        + wp.settings_fields(GROUP)
        + wp.do_settings_sections(PAGE)
        + wp.SUBMIT_BUTTON
        + "</form></div>"
    )


@callback
def section(_section):
    return "<p>The note added below every post.</p>"


@callback
def field(_args):
    value = wp.esc_attr(greeting())
    return f'<input type="text" class="regular-text" id="hello_greeting" name="hello_greeting" value="{value}">'


@callback
def sanitize(raw, *_):
    return clean_greeting(raw) if isinstance(raw, str) else ""


@callback
def open_route(_request):
    return True


@callback
def can_manage(_request):
    return wp.current_user_can("manage_options")


@callback
def greeting_route(_request):
    return wp.rest_response({"greeting": greeting()})


@callback
def greeting_set(request):
    clean = clean_greeting(str(request["params"].get("greeting", "")))
    wp.update_option(OPTION, clean)
    return wp.rest_response({"greeting": clean})


@callback
def log_list(_request):
    rows = wp.query(f"SELECT id, created, message FROM {wp.table(TABLE)} ORDER BY id DESC LIMIT %d", 10).rows
    items = [{"id": int(r["id"]), "created": r["created"], "message": r["message"]} for r in rows]
    return wp.rest_response(items)


@callback
def log_add(request):
    message = wp.wp_strip_all_tags(str(request["params"].get("message", "")), True)[:200]
    if not message:
        return wp.rest_error("hello_empty", "The message is empty.", 400)
    now = wp.current_time("mysql", True)
    done = wp.query(f"INSERT INTO {wp.table(TABLE)} (created, message) VALUES (%s, %s)", now, message)
    return wp.rest_response({"id": done.insert_id}, 201)


def create_table():
    wp.db_delta(
        f"CREATE TABLE {wp.table(TABLE)} (\n"
        "  id bigint(20) unsigned NOT NULL AUTO_INCREMENT,\n"
        "  created datetime NOT NULL DEFAULT '0000-00-00 00:00:00',\n"
        "  message varchar(200) NOT NULL DEFAULT '',\n"
        "  PRIMARY KEY  (id)\n"
        f") {wp.charset_collate()};"
    )


def register():
    wp.add_filter("the_content", content, 20, 1)
    wp.add_action("wp_head", head, 10, 0)
    wp.add_action("wp_enqueue_scripts", enqueue, 10, 0)
    wp.add_shortcode("hello", shortcode)

    wp.add_options_page("HyScribe Hello (Python)", "HyScribe Hello (Python)", "manage_options", PAGE, settings_page)
    wp.register_setting(GROUP, OPTION, {"type": "string"}, sanitize)
    wp.add_settings_section("hello_main", "Greeting", section, PAGE)
    wp.add_settings_field(OPTION, "Greeting", field, PAGE, "hello_main", {"label_for": "hello_greeting"})

    wp.register_rest_route(NAMESPACE, "/greeting", ["GET"], greeting_route, open_route)
    wp.register_rest_route(NAMESPACE, "/greeting", ["POST"], greeting_set, can_manage,
                           {"greeting": {"type": "string", "required": True}})
    wp.register_rest_route(NAMESPACE, "/log", ["GET"], log_list, can_manage)
    wp.register_rest_route(NAMESPACE, "/log", ["POST"], log_add, can_manage,
                           {"message": {"type": "string", "required": True}})


def _lifecycle(step):
    """Runs a lifecycle step, turning an SdkError into the Err the host reads."""
    try:
        step()
    except wp.SdkError as error:
        raise Err(str(error)) from None


class Guest(exports.Guest):
    def init(self):
        _lifecycle(register)

    def activate(self):
        _lifecycle(create_table)

    def deactivate(self):
        pass

    def upgrade(self, previous_version):
        _lifecycle(create_table)

    def uninstall(self):
        def drop():
            wp.delete_option(OPTION)
            wp.drop_table(TABLE)
        _lifecycle(drop)

    def invoke(self, n, args):
        try:
            return wp.invoke(n, args)
        except Err:
            raise
        except Exception as error:
            # The host logs the text and keeps the hook's value, as for any Err.
            raise Err(f"{type(error).__name__}: {error}") from None
```

</details>

<details>
<summary>hyscribe-hello-python/hyscribe.py</summary>

```python
"""A thin Python layer over the bindings componentize-py generates from
sdk.wit: WordPress's function names, Python values for PHP values, and
callbacks numbered when the module is imported."""

import json
import re

from componentize_py_types import Err
from wit_world.imports import (
    admin as _admin,
    assets as _assets,
    auth as _auth,
    clock as _clock,
    context as _context,
    db as _db,
    hooks as _hooks,
    options as _options,
    rest as _rest,
    shortcodes as _shortcodes,
)
from wit_world.imports.types import ValueKind

# Callbacks by number. componentize-py imports the app when it builds the
# component and snapshots the result, so every instance starts with this
# list as it was then: numbers never depend on init having run.
_callbacks = []
_numbers = {}


def callback(fn):
    """Gives a function its number, in the order the module defines them."""
    _numbers[fn] = len(_callbacks)
    _callbacks.append(fn)
    return fn


def number(fn):
    return _numbers[fn]


def invoke(n, args):
    """What guest.invoke runs: the callback, Python values in and out."""
    if n >= len(_callbacks):
        raise Err(f"no callback {n}")
    return lower(_callbacks[n](*[lift(a) for a in args]))


class SdkError(Exception):
    """A call the host refused: denied, invalid or failed."""


def why(error):
    """The text of an SdkError or of the Err a binding raises."""
    if isinstance(error, Err):
        error = error.value
    return getattr(error, "value", str(error))


def _call(fn, *args):
    try:
        return fn(*args)
    except Err as error:
        raise SdkError(why(error)) from None


# A PHP value crosses as (kind, int, float, text); arrays and objects as JSON.
def lower(value):
    if value is None:
        return (ValueKind.NULL, 0, 0.0, "")
    if isinstance(value, bool):
        return (ValueKind.BOOLEAN, int(value), 0.0, "")
    if isinstance(value, int):
        return (ValueKind.INT, value, 0.0, "")
    if isinstance(value, float):
        return (ValueKind.FLOAT, 0, value, "")
    if isinstance(value, str):
        return (ValueKind.TEXT, 0, 0.0, value)
    return (ValueKind.JSON, 0, 0.0, json.dumps(value, separators=(",", ":")))


def lift(value):
    kind, n, f, text = value
    if kind == ValueKind.NULL:
        return None
    if kind == ValueKind.BOOLEAN:
        return n != 0
    if kind == ValueKind.INT:
        return n
    if kind == ValueKind.FLOAT:
        return f
    if kind == ValueKind.TEXT:
        return text
    return json.loads(text)


# Hooks and shortcodes: add_filter(), add_action(), add_shortcode().
def add_filter(hook, fn, priority=10, accepted_args=1):
    _call(_hooks.add, hook, _hooks.HookKind.FILTER, number(fn), priority, accepted_args)


def add_action(hook, fn, priority=10, accepted_args=1):
    _call(_hooks.add, hook, _hooks.HookKind.ACTION, number(fn), priority, accepted_args)


def add_shortcode(tag, fn):
    _call(_shortcodes.add, tag, number(fn))


# Options.
def get_option(name, default=None):
    value = _call(_options.get, name)
    return default if value is None else lift(value)


def update_option(name, value):
    return _call(_options.update, name, lower(value), None)


def delete_option(name):
    return _call(_options.delete, name)


# The page being rendered, escaping and the clock.
def is_singular():
    return _call(_context.conditional, "is_singular", [])


def wp_strip_all_tags(text, remove_breaks=False):
    return lift(_call(_context.get, "wp_strip_all_tags", [lower(text), lower(remove_breaks)]))


def current_time(kind, gmt=False):
    return lift(_call(_clock.current_time, kind, gmt))


_ENTITY = re.compile(r"&(?!(?:[A-Za-z][A-Za-z0-9]*|#[0-9]+|#[xX][0-9A-Fa-f]+);)")


def esc_html(text):
    """esc_html(): escapes markup, leaving valid entities as they are."""
    text = _ENTITY.sub("&amp;", text)
    return text.replace("<", "&lt;").replace(">", "&gt;").replace('"', "&quot;").replace("'", "&#039;")


esc_attr = esc_html


def current_user_can(capability):
    return _auth.user_can(capability, [])


# Scripts and styles.
def wp_enqueue_style(handle, src, version=None, media="all", deps=()):
    style = _assets.Asset(_assets.AssetKind.STYLE, handle, src, list(deps), version, media)
    _call(_assets.register, style)
    _call(_assets.enqueue, _assets.AssetKind.STYLE, handle)


def wp_add_inline_style(handle, css):
    _call(_assets.add_inline, _assets.AssetKind.STYLE, handle, css, False)


# REST: register_rest_route(), WP_REST_Response and WP_Error.
def register_rest_route(namespace, path, methods, fn, permission, args=None):
    route = _rest.Route(namespace, path, list(methods), number(fn), number(permission), json.dumps(args or {}))
    _call(_rest.register, route)


def rest_response(data, status=200, headers=None):
    return {"status": status, "headers": headers or {}, "data": data}


def rest_error(code, message, status):
    return {"code": code, "message": message, "data": {"status": status}}


# Admin pages and the settings API.
SUBMIT_BUTTON = (
    '<p class="submit"><input type="submit" name="submit" id="submit" '
    'class="button button-primary" value="Save Changes"  /></p>'
)


def add_options_page(page_title, menu_title, capability, slug, fn):
    page = _admin.Page("options-general.php", page_title, menu_title, capability, slug, number(fn), "", None)
    _call(_admin.add_page, page)


def register_setting(group, option, args, sanitize=None):
    _call(_admin.register_setting, group, option, json.dumps(args), None if sanitize is None else number(sanitize))


def add_settings_section(id, title, fn, page):
    _call(_admin.add_section, id, title, None if fn is None else number(fn), page)


def add_settings_field(id, title, fn, page, section, args=None):
    _call(_admin.add_field, id, title, number(fn), page, section, json.dumps(args or {}))


def settings_fields(group):
    return _call(_admin.settings_fields, group).decode("utf-8", "replace")


def do_settings_sections(page):
    """The host's markup, with this extension's section and field callbacks run in place."""
    out = []
    for piece in _admin.sections(page):
        if isinstance(piece, _admin.Piece_Markup):
            out.append(piece.value.decode("utf-8", "replace"))
        else:
            n, arg = piece.value
            printed = _callbacks[n](json.loads(arg) if arg else None)
            if isinstance(printed, str):
                out.append(printed)
    return "".join(out)


# The extension's own tables: $wpdb.
def table(name):
    return _call(_db.prefix) + name


def charset_collate():
    return _call(_db.charset_collate)


def db_delta(queries):
    return _call(_db.delta, queries)


def drop_table(name):
    _call(_db.drop_table, name)


class Result:
    """What $wpdb keeps of a statement."""

    def __init__(self, answer):
        self.last_query, self.columns, rows, self.rows_affected, self.insert_id, self.last_error = answer
        self.rows = [
            {c: (None if v is None else v.decode("utf-8", "replace")) for c, v in zip(self.columns, row)}
            for row in rows
        ]


def query(sql, *args):
    """$wpdb->query( $wpdb->prepare( $sql, ...$args ) ): values stay apart from the SQL."""
    piece = (sql, [lower(a) for a in args] if args else None)
    answer = Result(_call(_db.query, [piece]))
    if answer.last_error:
        raise SdkError(answer.last_error)
    return answer
```

</details>

<details>
<summary>hyscribe-hello-python/tests/fakehost.py</summary>

```python
"""An in-memory stand-in for the generated bindings, so app.py runs under
plain CPython: `python3 -m unittest discover -s tests`. It checks behavior,
not grants; the host checks the manifest when the component loads."""

import enum
import sys
import types


class Err(Exception):
    def __init__(self, value):
        super().__init__(value)
        self.value = value


class ValueKind(enum.Enum):
    NULL = 0
    BOOLEAN = 1
    INT = 2
    FLOAT = 3
    TEXT = 4
    JSON = 5


class Record:
    """Stands in for every record the bindings define."""

    def __init__(self, *fields):
        self.fields = fields


class State:
    def __init__(self):
        self.options = {}
        self.conditionals = set()
        self.hooks = []
        self.shortcodes = {}
        self.routes = []
        self.statements = []


state = State()


def module(name, **attrs):
    mod = types.ModuleType(name)
    mod.__dict__.update(attrs)
    sys.modules[name] = mod
    return mod


def install():
    module("componentize_py_types", Err=Err)
    imports = {
        "types": module("wit_world.imports.types", ValueKind=ValueKind),
        "hooks": module(
            "wit_world.imports.hooks",
            HookKind=enum.Enum("HookKind", "ACTION FILTER"),
            add=lambda hook, kind, n, priority, accepted: state.hooks.append((hook, n)),
        ),
        "shortcodes": module("wit_world.imports.shortcodes", add=lambda tag, n: state.shortcodes.__setitem__(tag, n)),
        "options": module(
            "wit_world.imports.options",
            get=lambda name: state.options.get(name),
            update=lambda name, value, autoload: state.options.__setitem__(name, value) or True,
            delete=lambda name: state.options.pop(name, None) is not None,
        ),
        "context": module(
            "wit_world.imports.context",
            conditional=lambda name, args: name in state.conditionals,
            get=lambda name, args: args[0],
        ),
        "auth": module("wit_world.imports.auth", user_can=lambda cap, args: cap in state.conditionals),
        "clock": module("wit_world.imports.clock", current_time=lambda kind, gmt: (ValueKind.TEXT, 0, 0.0, "2026-12-11 00:00:00")),
        "rest": module("wit_world.imports.rest", Route=Record, register=lambda route: state.routes.append(route.fields)),
        "admin": module(
            "wit_world.imports.admin",
            Page=Record,
            Piece_Markup=Record,
            add_page=lambda page: None,
            register_setting=lambda *a: None,
            add_section=lambda *a: None,
            add_field=lambda *a: None,
            sections=lambda page: [],
            settings_fields=lambda group: b"",
        ),
        "assets": module(
            "wit_world.imports.assets",
            Asset=Record,
            AssetKind=enum.Enum("AssetKind", "SCRIPT STYLE"),
            register=lambda asset: None,
            enqueue=lambda kind, handle: None,
            add_inline=lambda *a: None,
        ),
        "db": module(
            "wit_world.imports.db",
            prefix=lambda: "wp_",
            charset_collate=lambda: "",
            delta=lambda queries: state.statements.append(queries) or [],
            drop_table=lambda name: None,
            query=lambda pieces: state.statements.append(pieces) or ("", [], [], 1, 1, None),
        ),
    }
    module("wit_world.imports", **imports)
    module("wit_world.exports", Guest=object)
    module("wit_world", imports=sys.modules["wit_world.imports"], exports=sys.modules["wit_world.exports"])
```

</details>

<details>
<summary>hyscribe-hello-python/tests/test_app.py</summary>

```python
import os
import sys
import unittest

sys.path[:0] = [os.path.dirname(__file__), os.path.join(os.path.dirname(__file__), "..")]
import fakehost

fakehost.install()
import app  # noqa: E402
import hyscribe as wp  # noqa: E402
from fakehost import ValueKind, state  # noqa: E402


def text(value):
    return (ValueKind.TEXT, 0, 0.0, value)


class HelloTests(unittest.TestCase):
    def setUp(self):
        state.__init__()
        app.Guest().init()

    def call(self, fn, *args):
        """What the host does: the callback by its number, values crossing as the WIT tuple."""
        return wp.lift(app.Guest().invoke(wp.number(fn), [wp.lower(a) for a in args]))

    def test_init_registers_hooks_shortcode_and_routes(self):
        self.assertEqual([h for h, _ in state.hooks], ["the_content", "wp_head", "wp_enqueue_scripts"])
        self.assertIn("hello", state.shortcodes)
        self.assertEqual(len(state.routes), 4)

    def test_greeting_defaults_and_follows_the_option(self):
        self.assertEqual(app.greeting(), app.DEFAULT_GREETING)
        state.options[app.OPTION] = text("Hi")
        self.assertEqual(app.greeting(), "Hi")

    def test_clean_greeting_drops_angle_brackets_and_truncates(self):
        self.assertEqual(app.clean_greeting("  <b>Hi</b>  "), "bHi/b")
        self.assertEqual(len(app.clean_greeting("x" * 200)), 80)

    def test_the_content_gains_the_note_on_a_single_post_only(self):
        state.options[app.OPTION] = text("Hi & bye")
        self.assertEqual(self.call(app.content, "<p>x</p>"), "<p>x</p>")
        state.conditionals.add("is_singular")
        self.assertEqual(self.call(app.content, "<p>x</p>"), '<p>x</p><p class="hello-note">Hi &amp; bye</p>')

    def test_the_shortcode_escapes_its_attribute(self):
        out = self.call(app.shortcode, {"name": "<i>"}, "", "hello")
        self.assertEqual(out, '<span class="hello-shortcode">Hello, &lt;i&gt;!</span>')
        self.assertEqual(self.call(app.shortcode, [], "", "hello"), '<span class="hello-shortcode">Hello, World!</span>')

    def test_an_empty_log_message_is_refused(self):
        out = self.call(app.log_add, {"params": {"message": ""}})
        self.assertEqual(out["code"], "hello_empty")

    def test_activation_asks_dbdelta_for_the_table(self):
        app.Guest().activate()
        self.assertIn("CREATE TABLE wp_hello_py_log (", state.statements[-1])

    def test_esc_html_keeps_entities(self):
        self.assertEqual(wp.esc_html("a &amp; b & <c> \"'"), "a &amp; b &amp; &lt;c&gt; &quot;&#039;")


if __name__ == "__main__":
    unittest.main()
```

</details>

<details>
<summary>hyscribe-hello-python/public/css/hello.css</summary>

```css
.hello-shortcode { font-weight: 600; }
```

</details>

<details>
<summary>hyscribe-hello-python-theme/theme.py</summary>

```python
"""HyScribe Hello Theme for Python: a classic theme with one template file,
index.php, printed from Python."""

from componentize_py_types import Err
from wit_world import exports
from wit_world.imports import template, theme_setup

import hyscribe as wp
from hyscribe import callback

FILES = ["index.php"]


def tag(name, *args):
    """A template tag that prints, such as wp_head or the_content: its bytes."""
    return template.print(name, [wp.lower(a) for a in args])


def text(name, *args):
    """A template tag that answers text, such as get_the_title, escaped for HTML."""
    return wp.esc_html(tag(name, *args).decode("utf-8", "replace")).encode()


@callback
def setup():
    theme_setup.add_support("title-tag", [])
    theme_setup.add_support("automatic-feed-links", [])


def index():
    page = [b"<!DOCTYPE html>\n<html ", tag("language_attributes"), b">\n<head>\n",
            b'<meta charset="UTF-8">\n', tag("wp_head"), b"</head>\n<body ", tag("body_class"), b">\n",
            tag("wp_body_open"),
            b'<header><a href="', text("home_url", "/"), b'">', text("get_bloginfo", "name"), b"</a></header>\n<main>\n"]
    if not template.have_posts():
        page.append(b"<p>Nothing here yet.</p>\n")
    while template.have_posts():
        template.the_post()
        page += [b"<article ", tag("post_class"), b'>\n<h2><a href="', text("get_permalink"), b'">',
                 text("get_the_title"), b"</a></h2>\n"]
        page.append(tag("the_content") if template.conditional("is_singular", []) else tag("the_excerpt"))
        page.append(b"</article>\n")
    page += [b"</main>\n", tag("wp_footer"), b"</body>\n</html>\n"]
    return b"".join(page)


class Guest(exports.Guest):
    def init(self):
        try:
            wp.add_action("after_setup_theme", setup, 10, 0)
            theme_setup.templates([theme_setup.TemplateFile(f, None, []) for f in FILES])
        except (Err, wp.SdkError) as error:
            raise Err(wp.why(error)) from None

    def activate(self):
        pass

    def deactivate(self):
        pass

    def upgrade(self, previous_version):
        pass

    def uninstall(self):
        pass

    def invoke(self, n, args):
        try:
            return wp.invoke(n, args)
        except Err:
            raise
        except Exception as error:
            raise Err(f"{type(error).__name__}: {error}") from None


class ThemeGuest(exports.ThemeGuest):
    def render(self, file):
        try:
            if file == "index.php":
                return index()
        except Err as error:
            raise Err(wp.why(error)) from None
        raise Err(f"no template {file}")
```

</details>

<details>
<summary>hyscribe-hello-python-theme/hyscribe.ext.toml</summary>

```toml
[extension]
kind = "theme"
id = "hyscribe-hello-python-theme"
version = "0.1.0"
sdk = "0.9"
compatibility = "full"
license = "AGPL-3.0-or-later"

[hooks]
actions = ["after_setup_theme"]
```

</details>

<details>
<summary>hyscribe-hello-python-theme/public/style.css</summary>

```css
/*
Theme Name: HyScribe Hello Python Theme
Author: Example Author
Description: A small classic theme for HyScribe, with its template written in Python.
Version: 0.1.0
Requires at least: 7.0
License: AGPL-3.0-or-later
Text Domain: hyscribe-hello-python-theme
*/
body { max-width: 40em; margin: 2em auto; font-family: sans-serif; }
```

</details>

<details>
<summary>hyscribe-hello-python-theme/build.sh</summary>

```sh
#!/bin/sh
# Builds hyscribe-hello-python-theme and packages it as hyscribe-hello-python-theme-<version>.hyx.
#   ./build.sh [out folder]    (needs componentize-py 0.25.1 and zip)
set -eu
here=$(cd "$(dirname "$0")" && pwd)
out=${1:-$PWD}
id=hyscribe-hello-python-theme
version=$(sed -n 's/^version = "\(.*\)"/\1/p' "$here/hyscribe.ext.toml" | head -n 1)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
(cd "$here" && componentize-py -d wit -w theme componentize --stub-wasi theme -o "$work/extension.wasm") >&2
cp "$here/hyscribe.ext.toml" "$here/LICENSE" "$work/"
cp -r "$here/public" "$work/public"
mkdir -p "$out"
hyx="$(cd "$out" && pwd)/$id-$version.hyx"
rm -f "$hyx"
(cd "$work" && zip -q -X -D -r "$hyx" hyscribe.ext.toml extension.wasm LICENSE public)
echo "$hyx"
```

</details>
