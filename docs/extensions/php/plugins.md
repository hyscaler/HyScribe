# Writing a HyScribe plugin in PHP

This guide builds one complete plugin, `hyscribe-hello-php`, written in plain PHP: a content filter, a shortcode, a head tag, a settings page, REST routes and a small table of its own. You write `plugin.php` and a manifest, and one script, `build.sh`, turns them into a `.hyx`. PHP itself runs inside the package, compiled to WebAssembly, in the same sandbox as a Rust extension: the site needs no PHP installed.

Every step here was run: the plugin's tests passed under a local PHP 8.4, the plugin was built with the script in this guide, installed with `hyscribe plugin install --unsigned` into a HyScribe built from this repository over the default install fixture, activated on the Plugins screen, and each feature was checked over HTTP. The full source, the plugin and the runtime it is built with, is in the [appendix](#appendix-the-full-source).

**Status: experimental.** It works, and it is a good way to move PHP logic you already have, but it is not WordPress: only the functions in [section 10](#10-the-wordpress-api-the-prelude-offers) exist, and an existing plugin does not run unchanged. Read [section 16](#16-what-does-not-work) before you plan a port. The Rust SDK is the supported route; see [Writing a plugin in Rust](../rust/plugins.md).

## 1. Prerequisites

- Docker. The build runs in a container, so you need no Rust, C compiler or WebAssembly tools of your own. Rootless Docker works
- A checkout of this repository, because the runtime links `hyscribe-sdk` from it, which is not on crates.io yet. `build.sh` looks for it in `../hyscribe` beside your plugin, or in `HYSCRIBE_SRC`
- `zip`, to package the `.hyx`
- Network access for the first build: the toolchain image downloads its pinned sources once, and the first compile fetches the runtime's crates
- A HyScribe to try the plugin on: a [release archive](https://github.com/hyscaler/HyScribe/releases), or a checkout built with `cargo build --release -p hyscribe`, over a MariaDB or MySQL database, see [docs/operators/install.md](../../operators/install.md)

## 2. How it works

A HyScribe extension is a WebAssembly component that imports only the SDK's interfaces, `hyscribe:sdk/*` ([sdk.wit](../../../crates/hyscribe-ext/wit/sdk.wit), SDK 0.8). The host links no WASI, so a component that imports `wasi:*` is refused when it loads. A PHP plugin is such a component:

- **PHP 8.2.6**, its embed SAPI built as a static `libphp.a` for `wasm32-wasi` with wasi-sdk 20 and the WASI patches of VMware Wasm Labs' WebAssembly Language Runtimes. Extensions built in: standard, pcre (no JIT), json, hash, random, spl, date, reflection, mbstring (without mbregex), ctype, filter and tokenizer
- **The WASI functions are defined inside the module**, in `wasi_stubs.c`: no files, no environment, no sockets, output discarded, the clock from the SDK's `clock::time()`. wasi-libc's imports resolve to these stubs at link time, so the module imports nothing but `hyscribe:sdk`, and `wasm-tools component new` makes the component without a WASI adapter. `compile.sh` checks this on every build and stops if anything else is imported
- **A small Rust guest** on `hyscribe-sdk` exports the component's `guest` interface. It boots PHP and answers one PHP function, `hyscribe_host( $call, $json )`, with SDK calls
- **The prelude**, `prelude.php`, is PHP that runs before your file and defines `add_filter()`, `register_rest_route()`, `$wpdb` and the rest over `hyscribe_host()`
- **Pre-initialized**: PHP is booted and your `plugin.php` is run at build time, by wasmtime-wizer, and the component holds that snapshot. Each instance starts with your hooks already added, so a request does not pay for PHP's start

These pieces are the fixed runtime, the `runtime/` folder. You never edit it; you copy it once from the appendix.

**A site needs no PHP.** The interpreter is compiled to WebAssembly and travels inside each `.hyx`; HyScribe runs only WebAssembly, so a site that runs this plugin has no PHP installed and runs no PHP binary. PHP on your own machine is only for testing (section 11) and is never needed to build or run the package.

Two other routes were not used: componentizing an interpreter with a WASI-importing toolchain and then virtualizing WASI with wasi-virt would also satisfy the host, but adds a composition step and a larger component, and there is no maintained PHP component toolchain to start from. Defining the stubs in the module is simpler and was enough.

## 3. The plugin folder

```
hyscribe-hello-php/
  plugin.php               your plugin
  hyscribe.ext.toml        the manifest
  LICENSE                  your licence
  build.sh                 builds and packages the .hyx
  hyscribe-test.php        runs the plugin under your own PHP, for tests
  tests.php                the plugin's tests
  crosscheck.php           prints the filter's and shortcode's output, to compare
  public/                  files served from the package (optional)
  runtime/                 the fixed runtime, copied from the appendix
    Dockerfile  build-php.sh  compile.sh  prelude.php  NOTICE
    guest/Cargo.toml  guest/src/lib.rs  guest/c/glue.c  guest/c/wasi_stubs.c
    preinit/Cargo.toml  preinit/src/main.rs
```

Your plugin is one PHP file. There is no filesystem inside the package, so `include` and `require` of other files do not work: put everything in `plugin.php`.

The top of the file is a normal plugin header, which is only a comment here; the Plugins screen reads the manifest instead.

## 4. The manifest

`hyscribe.ext.toml` is the same file a Rust plugin has, read strictly: a key the format does not have refuses the package.

```toml
[extension]
kind = "plugin"
id = "hyscribe-hello-php"
version = "0.1.0"
sdk = "0.8"
replaces = "hyscribe-hello-php/hyscribe-hello-php.php"
replaces_versions = ">=0.1"
compatibility = "full"
license = "Apache-2.0 OR MIT"
name = "HyScribe Hello PHP"
description = "A small example plugin in PHP: a content filter, a shortcode, a head tag, a settings page, REST routes and a table."
author = "Example Author"
author_uri = "https://example.com/"
plugin_uri = "https://example.com/hyscribe-hello-php/"

[capabilities]
options = ["hello_php_greeting"]

[hooks]
actions = ["wp_head"]
filters = ["the_content"]
shortcodes = ["hello_php"]

[rest]
namespaces = ["hello-php/v1"]

[database]
own = ["hello_php_log"]
```

- `sdk = "0.8"`: the runtime is built against SDK 0.8
- `replaces` names the PHP plugin file `active_plugins` will hold, `<id>/<id>.php` for a new plugin
- Nothing is allowed unless the manifest names it, and every call is checked on every call. The keys are explained in [the Rust guide's section 3](../rust/plugins.md#3-the-manifest) and in full in [docs/EXTENSIONS.md](../../EXTENSIONS.md#manifest)
- The hooks the prelude runs itself (`init`, `rest_api_init`, `admin_menu`, `admin_init`, `plugins_loaded`, `widgets_init`, section 5) are not listed: they never reach the host
- `license` is your plugin's. The runtime and PHP add their notices to the package's `LICENSE` (section 15), and none of them requires your plugin to take a particular licence

## 5. Hooks

`add_filter()` and `add_action()` take WordPress's arguments: the hook, a callable, the priority and the number of accepted arguments.

```php
add_filter('the_content', function ($content) {
    if (!is_singular()) {
        return $content;
    }
    return $content . '<p class="hello-php-note">' . esc_html(hello_php_greeting()) . '</p>';
}, 20);

add_action('wp_head', function () {
    echo '<meta name="hello-php-plugin" content="0.1.0">';
}, 10, 0);
```

- A filter answers the new value. An action that prints (`wp_head`, `wp_footer`) prints with `echo`; what a callback prints is captured and placed where the action runs
- Closures, named functions (as strings) and `[$object, 'method']` all work. Each callable is numbered in the order your file adds it; the host calls it back by that number
- `is_singular()` and the other conditional tags ask the host about the page being served. Where no page is served, such as the content the REST API renders, they answer `false`, as PHP's do without a main query
- A callback that throws is logged with its message, and the value stays as it was (section 17)

**Registration hooks run at build time.** HyScribe registers everything when a package loads, never per request. So the prelude does not send `init`, `plugins_loaded`, `widgets_init`, `rest_api_init`, `admin_menu` and `admin_init` to the host: it runs their callbacks itself, in that order and by priority, right after your file has loaded. Your code keeps its WordPress shape, but these callbacks may only register things. Reading an option there, or anything else that asks the host, throws `get_option() is not available while the plugin file loads at build time; call it from a hook`, and the build stops.

### Page context on `template_redirect`

The page context answers on `template_redirect` as well, before any template renders, and in a REST request, over the request's main query as PHP answers there. On `template_redirect` the conditional tags (`is_embed()`, `is_singular()`, `is_404()` and the rest), the request URI, the locale and `is_user_logged_in()` are what PHP's are at that point, `get_the_ID()` is the main query's first post and `in_the_loop()` is false. In a REST request, which PHP serves before its main query runs, the conditional tags are false and `get_the_ID()` is the post being prepared. What is enqueued on `template_redirect` prints on the page that follows; nothing prints there itself, and a database read that fails there fails its call, not the request. The hook goes in the manifest's `[hooks] actions`. Not wrapped: the prelude's conditional tags do not include `is_embed()`. Call the host through `__hyscribe_is(['is_embed'])`, which answers `false` where no page is served, or add a `dispatch()` arm for `context::get` and a PHP function over `__hyscribe()`, as section 10 describes for cron.

## 6. A shortcode

`add_shortcode()` takes the tag and a callable that gets the attributes, the enclosed content and the tag. The tag must be in `[hooks] shortcodes`.

```php
add_shortcode('hello_php', function ($atts) {
    $name = is_array($atts) && isset($atts['name']) ? $atts['name'] : 'World';
    return '<span class="hello-php-shortcode">Hello, ' . esc_html($name) . '! (PHP ' . PHP_VERSION . ')</span>';
});
```

`$atts` is an array, or `''` when the tag has no attributes, as in WordPress. A post containing `[hello_php name="Ada <b>"] and [hello_php]` renders:

```html
<span class="hello-php-shortcode">Hello, Ada &lt;b&gt;! (PHP 8.2.6)</span> and <span class="hello-php-shortcode">Hello, World! (PHP 8.2.6)</span>
```

## 7. Options and a settings page

`get_option()`, `update_option()`, `add_option()` and `delete_option()` work for names in `[capabilities] options` (and the few site options any extension may read). `get_option()` answers the default when the option does not exist; arrays come back as arrays.

```php
function hello_php_greeting(): string {
    $greeting = get_option(HELLO_PHP_OPTION, '');
    return is_string($greeting) && $greeting !== '' ? $greeting : HELLO_PHP_DEFAULT;
}
```

The settings page is WordPress's settings API, registered from `admin_menu` and `admin_init`:

```php
add_action('admin_menu', function () {
    add_options_page('HyScribe Hello PHP', 'HyScribe Hello PHP', 'manage_options', HELLO_PHP_PAGE, 'hello_php_settings_page');
});

add_action('admin_init', function () {
    register_setting(HELLO_PHP_GROUP, HELLO_PHP_OPTION, [
        'type' => 'string',
        'sanitize_callback' => fn ($value) => mb_substr(trim(wp_strip_all_tags((string) $value)), 0, 200),
    ]);
    add_settings_section('hello_php_main', 'Greeting', function () {
        echo '<p>The note added after each single post.</p>';
    }, HELLO_PHP_PAGE);
    add_settings_field(HELLO_PHP_OPTION, 'Greeting', function () {
        printf(
            '<input type="text" class="regular-text" id="%1$s" name="%1$s" value="%2$s">',
            HELLO_PHP_OPTION,
            esc_attr(hello_php_greeting())
        );
    }, HELLO_PHP_PAGE, 'hello_php_main', ['label_for' => HELLO_PHP_OPTION]);
});

function hello_php_settings_page() {
    echo '<div class="wrap"><h1>HyScribe Hello PHP</h1><form method="post" action="options.php">';
    settings_fields(HELLO_PHP_GROUP);
    do_settings_sections(HELLO_PHP_PAGE);
    submit_button();
    echo '</form></div>';
}
```

- `add_options_page()`, `add_management_page()`, `add_theme_page()` and the other pages under a core menu, `add_menu_page()` and `add_submenu_page()` are there. hs-admin shows the page at `/hs-admin/options-general?page=hyscribe-hello-php` and checks the capability before your callback runs
- `settings_fields()` and `do_settings_sections()` print the host's markup, and `do_settings_sections()` runs your section and field callbacks where WordPress would. `submit_button()` prints WordPress's default button
- The sanitize callback is a filter on `sanitize_option_{$option}`

The page rendered as WordPress's does, with the group's nonce and the saved value escaped in the field. Saving: the form posts to `options.php`, and on the HyScribe this guide was tested with, the save answered "The `hello_php` options page is not in the allowed options list" (the same limit the Rust guide's section 6 describes). The example therefore also saves the option through a REST route (section 8), which works.

### Options at load and cron

Neither is available to a PHP plugin yet. The `init` callbacks run at build time (section 5), so `get_option()` there throws and the build stops; read an option in a hook that runs per request. The prelude has no cron function: `wp_schedule_event()`, `wp_schedule_single_event()`, `wp_clear_scheduled_hook()` and `wp_next_scheduled()` are not defined. `cron` in `sdk.wit` has three functions: `schedule(timestamp, recurrence, hook, args)` (`wp_schedule_event()`, or `wp_schedule_single_event()` without a recurrence), `unschedule(hook, args)` (`wp_clear_scheduled_hook()`, answering the number of events removed) and `next(hook, args)` (`wp_next_scheduled()`). To add them, give the Rust guest a `dispatch()` arm for each and a PHP function over `__hyscribe()` in `prelude.php`, as section 10 describes. The manifest side is the same for every language: the hook must be in the manifest's `[hooks] actions` and must not be a core hook. The service's cron then fires each due event of that hook to the callback registered for it, in an action with no user, with the event's arguments, and counts the run against the extension's limits. A recurrence is one `wp_get_schedules()` knows (`hourly`, `twicedaily`, `daily`, `weekly`), the timestamp is in seconds, and a duplicate single event is left out without an error, as in PHP. The events are WordPress's own `cron` option, so switching back to PHP finds them.

## 8. A REST route

`register_rest_route()` takes WordPress's arguments, one endpoint or a list of them, in a namespace from `[rest] namespaces`:

```php
add_action('rest_api_init', function () {
    $can_manage = fn () => current_user_can('manage_options');
    register_rest_route('hello-php/v1', '/greeting', [
        [
            'methods' => WP_REST_Server::READABLE,
            'callback' => fn () => ['greeting' => hello_php_greeting()],
            'permission_callback' => '__return_true',
        ],
        [
            'methods' => WP_REST_Server::CREATABLE,
            'callback' => function (WP_REST_Request $request) {
                $greeting = mb_substr(trim(wp_strip_all_tags($request['greeting'])), 0, 200);
                update_option(HELLO_PHP_OPTION, $greeting);
                return ['greeting' => hello_php_greeting()];
            },
            'permission_callback' => $can_manage,
            'args' => ['greeting' => ['type' => 'string', 'required' => true]],
        ],
    ]);
});
```

- `permission_callback` is required. WordPress only warns without one; here `register_rest_route()` throws, which fails the build. Use `'__return_true'` for a public route
- The callback gets a `WP_REST_Request`: `get_param()`, `get_params()`, `get_json_params()`, `get_body()`, `get_method()`, `get_route()` and array access, `$request['greeting']`
- Answer an array (sent as JSON with 200), a `WP_REST_Response` for another status or headers, or a `WP_Error` with `['status' => 400]`
- `args` is each argument's schema, checked by the host before your callback runs (`required`, `type`, `enum`, `minimum`, `default`), with WordPress's errors. A `validate_callback` or `sanitize_callback` in it may be a PHP callable
- Core's cookie and `wp_rest` nonce check, `_fields`, `_envelope` and the CORS headers are done by the host
- On plain permalinks, call it as `/index.php?rest_route=/hello-php/v1/greeting`

## 9. Own tables and the lifecycle

`$wpdb` is there for the plugin's own tables, checked on the host against `[database]` ([ADR 0025](../../adr/0025-database-access-for-extensions.md)). Create the table on activation with `dbDelta()`, written as `dbDelta()` expects:

```php
register_activation_hook(__FILE__, function () {
    global $wpdb;
    $table = $wpdb->prefix . HELLO_PHP_TABLE;
    $collate = $wpdb->get_charset_collate();
    dbDelta("CREATE TABLE $table (
  id bigint(20) unsigned NOT NULL AUTO_INCREMENT,
  created datetime NOT NULL DEFAULT '0000-00-00 00:00:00',
  message varchar(200) NOT NULL DEFAULT '',
  PRIMARY KEY  (id)
) $collate;");
});
```

Statements take `$wpdb->prepare()`, `get_results()`, `get_row()`, `get_var()`, `get_col()`, `query()` and `insert()`:

```php
function hello_php_log_list() {
    global $wpdb;
    $table = $wpdb->prefix . HELLO_PHP_TABLE;
    $rows = $wpdb->get_results($wpdb->prepare("SELECT id, created, message FROM $table ORDER BY id DESC LIMIT %d", 10), ARRAY_A);
    if ($rows === null) {
        return new WP_Error('hello_php_db', $wpdb->last_error, ['status' => 500]);
    }
    return array_map(fn ($row) => ['id' => (int) $row['id'], 'created' => $row['created'], 'message' => $row['message']], $rows);
}

// in hello_php_log_add:
$row = ['created' => gmdate('Y-m-d H:i:s'), 'message' => $message];
if (!$wpdb->insert($wpdb->prefix . HELLO_PHP_TABLE, $row, ['%s', '%s'])) {
    return new WP_Error('hello_php_db', $wpdb->last_error, ['status' => 500]);
}
return new WP_REST_Response(['id' => $wpdb->insert_id], 201);
```

- `$wpdb->prepare()` answers an object that keeps the query and its values apart, and the host binds the values, so a value never becomes SQL text. Pass it straight to `get_results()` and its kin; it cannot be concatenated into a string
- `insert_id`, `rows_affected`, `num_rows`, `last_error` and `last_query` are kept as `$wpdb` keeps them. A statement that names a table outside the manifest fails with `last_error` set
- Results are strings, or `null` for `NULL`, as `$wpdb` gives them. `OBJECT` (the default), `ARRAY_A`, `ARRAY_N` and `OBJECT_K` work

The lifecycle:

| PHP | When it runs | What the example does |
| --- | --- | --- |
| The top of `plugin.php` | At build time, once | Adds hooks and runs the registration hooks (section 5) |
| `register_activation_hook()` | Where PHP fires `activate_{$plugin}`, and again on the first request a new version serves (`upgrade`) | Creates the table with `dbDelta()` |
| `register_deactivation_hook()` | Where PHP fires `deactivate_{$plugin}` | Nothing |
| `register_uninstall_hook()` | Before `hyscribe plugin delete` removes the files | Deletes the option and drops the table |

```php
register_uninstall_hook(__FILE__, function () {
    global $wpdb;
    delete_option(HELLO_PHP_OPTION);
    $wpdb->query('DROP TABLE IF EXISTS ' . $wpdb->prefix . HELLO_PHP_TABLE);
});
```

`dbDelta()` runs only in activation, upgrade and uninstall; `DROP TABLE` of an own table only in uninstall.

## 10. The WordPress API the prelude offers

| Area | Functions |
| --- | --- |
| Hooks | `add_filter`, `add_action`, `add_shortcode`, `register_activation_hook`, `register_deactivation_hook`, `register_uninstall_hook` |
| Options | `get_option`, `update_option`, `add_option`, `delete_option` |
| Escaping and text | `esc_html`, `esc_attr`, `esc_url`, `wp_strip_all_tags` (the host's, so they match core's), `__`, `_e`, `esc_html__`, `esc_attr__`, `esc_html_e` (no translations are loaded), `__return_true`, `__return_false` |
| Conditional tags | `is_singular`, `is_front_page`, `is_home`, `is_single`, `is_page`, `is_archive`, `is_category`, `is_tag`, `is_author`, `is_search`, `is_404`, `is_paged`, `is_feed`, `is_attachment`, `is_admin`, `is_user_logged_in`, `wp_doing_ajax`, `wp_doing_cron` |
| Users and nonces | `current_user_can`, `get_current_user_id`, `wp_create_nonce`, `wp_verify_nonce` |
| REST | `register_rest_route`, `WP_REST_Request`, `WP_REST_Response`, `WP_Error`, `is_wp_error`, `rest_ensure_response`, `WP_REST_Server`'s method constants |
| Admin | `add_menu_page`, `add_submenu_page`, `add_options_page` and the other pages under core menus, `register_setting`, `add_settings_section`, `add_settings_field`, `settings_fields`, `do_settings_sections`, `submit_button` |
| Database | `$wpdb` (`prefix`, `prepare`, `query`, `get_results`, `get_row`, `get_var`, `get_col`, `insert`, `get_charset_collate`), `dbDelta` |

Everything else in PHP's language and its built-in extensions works: strings, arrays, closures, classes, generators, exceptions, `preg_*`, `json_*`, `mb_*`, `hash()`, `date()`, `sprintf()`, `filter_var()`. File and network functions answer failure: `file_get_contents('/etc/passwd')` and `fopen('http://...')` both return `false`.

Adding more is a matter of the prelude and the Rust guest: each SDK call is a few lines in `dispatch()` in `guest/src/lib.rs` and a PHP function over `__hyscribe()` in `prelude.php`. Scripts and styles (`wp_enqueue_*`), post meta, queries, transients, cron, mail and outbound HTTP are in the SDK but not yet in the prelude.

## 11. Test with your own PHP

The plugin is plain PHP, so its logic can be tested with any PHP 8.2 or later on your machine, before and without a build. `hyscribe-test.php` (in the appendix) loads the runtime's own `prelude.php` and answers its one host function, `hyscribe_host()`, from arrays instead of a site: options, the conditional tags that are true, the user's capabilities, and the statements the plugin sends. It then runs `plugin.php` and lets a test fire a filter, an action, a shortcode, a REST route or a lifecycle hook. Callbacks go through the prelude's dispatcher with JSON in and a tagged answer out, the path they take inside HyScribe.

```php
require __DIR__ . '/hyscribe-test.php';
HyScribeTest::load(__DIR__ . '/plugin.php');

HyScribeTest::$conditionals = ['is_singular'];
HyScribeTest::$options['hello_php_greeting'] = 'Hi & bye';
check('saved note, escaped', HyScribeTest::filter('the_content', '<p>x</p>'), '<p>x</p><p class="hello-php-note">Hi &amp; bye</p>');
check('shortcode with a name', HyScribeTest::shortcode('hello_php', ['name' => 'Ada <b>']), '<span class="hello-php-shortcode">Hello, Ada &lt;b&gt;! (PHP ' . PHP_VERSION . ')</span>');
check('GET greeting', HyScribeTest::rest('GET', '/hello-php/v1/greeting'), [200, ['greeting' => 'Hi & bye']]);
```

| `HyScribeTest::` | What it does |
| --- | --- |
| `load($file)` | Loads the prelude and the plugin and runs the registration hooks, as the build does |
| `$options`, `$conditionals`, `$caps` | The site: options by name, the conditional tags that answer true, the user's capabilities |
| `filter($hook, $value, ...$args)`, `action($hook, ...$args)` | Fire a hook by priority; `action` answers what its callbacks printed |
| `shortcode($tag, $atts, $content)` | A shortcode's output |
| `rest($method, $route, $params)` | `[status, data]` after the required arguments and the permission callback |
| `lifecycle('activate')` | Runs the activation, deactivation or uninstall hooks |
| `$hooks`, `$shortcodes`, `$routes`, `$pages`, `$settings` | What the plugin registered, with the callbacks' numbers for `call($index, $args)` |
| `$statements`, `$deltas`, `$answers` | Each statement and `dbDelta()` call, and the rows the next selects answer |

The example's `tests.php` checks the filter, the shortcode, the head tag, that every hook is in the manifest, the REST routes with their errors, the settings field and its sanitizer, `dbDelta()` on activation and the uninstall. With plain asserts and no PHPUnit:

```
$ php -v | head -1
PHP 8.4.20 (cli) (built: Apr 11 2026 07:43:26) (NTS)
$ php tests.php
ok: 22 checks passed under PHP 8.4.20
```

`HyScribeTest` wraps the same calls a PHPUnit test would make, so `tests.php` turns into a `TestCase` line for line if you prefer PHPUnit. A `hyscribe_host()` call the harness does not know throws `hyscribe-test.php has no <call> yet`.

The harness is a stand-in, not the host: `esc_html()` there is `htmlspecialchars()`, no SQL runs, and the conditional tags are what you set. Check the plugin in HyScribe too (section 13).

### The same output under PHP and in HyScribe

`crosscheck.php` prints what the shortcode, the filter and the head action answer under your PHP, with the greeting given. The same lines, read from the page HyScribe served for the post of section 13 (the plugin's PHP compiled to WebAssembly, the greeting saved through REST), match it except for `PHP_VERSION`:

```
$ php crosscheck.php 'Namaste from PHP & co'
<span class="hello-php-shortcode">Hello, Ada &lt;b&gt;! (PHP 8.4.20)</span>
<span class="hello-php-shortcode">Hello, World! (PHP 8.4.20)</span>
<p class="hello-php-note">Namaste from PHP &amp; co</p>
<meta name="hello-php-plugin" content="0.1.0">
$ curl -s "$SITE/?p=8" | grep -o '<span class="hello-php-shortcode">[^<]*</span>\|<p class="hello-php-note">[^<]*</p>\|<meta name="hello-php-plugin"[^>]*>'
<meta name="hello-php-plugin" content="0.1.0">
<span class="hello-php-shortcode">Hello, Ada &lt;b&gt;! (PHP 8.2.6)</span>
<span class="hello-php-shortcode">Hello, World! (PHP 8.2.6)</span>
<p class="hello-php-note">Namaste from PHP &amp; co</p>
$ php crosscheck.php 'Namaste from PHP & co' | sed 's/PHP 8\.4\.20/PHP X/' | sort > local.txt
$ curl -s "$SITE/?p=8" | grep -o '<span class="hello-php-shortcode">[^<]*</span>\|<p class="hello-php-note">[^<]*</p>\|<meta name="hello-php-plugin"[^>]*>' | sed 's/PHP 8\.2\.6/PHP X/' | sort > wasm.txt
$ diff local.txt wasm.txt && echo identical apart from PHP_VERSION
identical apart from PHP_VERSION
```

Your local PHP may be newer than the 8.2.6 in the package. Keep to what 8.2 has (no property hooks or other 8.3 and 8.4 syntax), or the build fails where the local tests passed.

## 12. Build and package

```
$ ./build.sh out
out/hyscribe-hello-php-0.1.0.hyx
462fc05c09cee7d9cf83b70e0a7a25a980f3bb776f0fca15208f06bcfd3744ae  out/hyscribe-hello-php-0.1.0.hyx
$ unzip -l out/hyscribe-hello-php-0.1.0.hyx
  hyscribe.ext.toml
  extension.wasm
  LICENSE
```

What `build.sh` does (shown in the appendix):

1. Builds the toolchain image `hyscribe-php-runtime:8.2.6` from `runtime/Dockerfile`, once: Ubuntu 24.04 by digest, Rust 1.100.1 through a checksummed `rustup-init`, wasi-sdk 20, PHP 8.2.6's source with the WASI patches applied and `libphp.a` built, `wasm-tools` 1.243.0 and the pre-initializer on wasmtime-wizer 50.0.4. Every download is pinned and its SHA-256 checked, except the pre-initializer's crates, which its `Cargo.toml` pins by version. This took about 3 minutes
2. Runs `runtime/compile.sh` in that image, with your folder, the runtime and the HyScribe checkout mounted read only: compiles the C glue and the WASI stubs, links them with `libphp.a` into the Rust guest for `wasm32-wasip1`, checks that the module imports only `hyscribe:sdk`, runs `plugin.php` in the pre-initializer, and makes the component with `wasm-tools component new`. Cargo's downloads and build are kept in the Docker volume `hyscribe-php-cargo`, so a rebuild after editing `plugin.php` takes about ten seconds (a minute for the first compile)
3. Zips the manifest, the component and `LICENSE` (your `LICENSE` followed by the runtime's notices, section 15), plus `public/` if you have one, as `<id>-<version>.hyx` with `zip -X -D`: no folder entries and no extra attributes. The package rules are those of the [Rust guide's section 11](../rust/plugins.md#11-build-and-package)

A mistake in `plugin.php` fails the build, not the site: a parse error, or anything your file throws while loading, stops the pre-initializer, and `build.sh` exits non-zero. The pre-initializer cannot print PHP's message (there is no output at build time), so check the file with `php -l plugin.php` on any PHP 8.2 when that happens.

## 13. Install and activate

Install and activation are the same as for any extension; the [Rust guide's section 12](../rust/plugins.md#12-install-and-activate) has the `.env` for a trial and the signing steps.

```
$ ./hyscribe plugin install --unsigned out/hyscribe-hello-php-0.1.0.hyx
Installed HyScribe Hello PHP 0.1.0 into plugins/hyscribe-hello-php/, standing in for hyscribe-hello-php/hyscribe-hello-php.php, unsigned (no signature out/hyscribe-hello-php-0.1.0.hyx.minisig beside it).
It asks for:
  hooks: Hooks, its actions, filters and shortcodes
  ...
Decide its permissions with `hyscribe plugin grants hyscribe-hello-php` or on its Permissions screen, and activate it from the Plugins screen.
```

The install loads the component and runs its `init`, which sends the registrations the snapshot holds: 2.2 to 2.3 seconds, nearly all of it compiling the component. Activate on the Plugins screen, `/hs-admin/plugins`; the activation creates `wp_hello_php_log`.

### What was checked

On the default install fixture, with a post containing `[hello_php name="Ada <b>"] and [hello_php]`:

| Feature | Result |
| --- | --- |
| `the_content` filter | `<p class="hello-php-note">Hello from PHP</p>` after the single post's content, and not on the home page's list |
| Shortcode | Escaped output as in section 6 |
| `wp_head` action | `<meta name="hello-php-plugin" content="0.1.0">` in the head |
| `GET /hello-php/v1/greeting` as a visitor | `{"greeting":"Hello from PHP"}` |
| `POST /hello-php/v1/greeting` as the administrator, with the `X-WP-Nonce` | `{"greeting":"Namaste from PHP & co"}` for `Namaste <i>from</i> PHP & co`; the note then reads `Namaste from PHP &amp; co`. As a visitor: 401 `rest_forbidden` |
| `POST /hello-php/v1/log` | 201 `{"id":1}` for `{"message":"first <b>entry</b>"}`; 400 `hello_php_empty` for a message that is empty once stripped; 400 `rest_missing_callback_param` without one |
| `GET /hello-php/v1/log` as the administrator | `[{"id":1,"created":"...","message":"first entry"}]`; as a visitor 401 |
| Activation | `wp_hello_php_log` created by `dbDelta()`, `utf8mb4_unicode_520_ci` |
| Settings page | Renders under Settings with the hidden fields, the section's text and the field holding the saved greeting, escaped (the save is the limit in section 7) |
| Deactivate, then `plugin delete` | `Deleted plugins/hyscribe-hello-php/ and 1 kept package(s).`; the uninstall hook dropped the table and deleted the option |

## 14. Size and speed

Measured on the example, with the page cache off, the plugin's callbacks on a single post (the filter, two shortcodes and the head action):

| What | PHP plugin | For comparison |
| --- | --- | --- |
| Component (`extension.wasm`) | 5.6 MiB (5,825,533 bytes) | The Rust example is about 160 KiB |
| `.hyx` | 2.0 MiB (2,099,263 bytes); its `LICENSE` with the notices is 38 KiB of that before compression | |
| Install (`plugin install`, which compiles the component) | 2.2 to 2.3 s | |
| Server start, until it answers | 3.8 to 3.9 s | 0.26 to 0.33 s with the plugin inactive: compiling the component is the difference, once per start |
| First view of the post after start | 31 to 36 ms | 29 to 73 ms with the plugin inactive: no added time is measurable |
| Each later view, median of 300 (four runs) | 4.6 to 4.9 ms, one run 7.6 ms; p90 7 to 19 ms | 3.8 to 4.3 ms, p90 3.9 to 4.5 ms with the plugin inactive |
| A request's fresh instance and one call (host test harness) | 0.095 ms | 0.048 ms for a Rust extension |
| A further call in the same instance (host test harness) | 3.3 µs | 0.58 µs for a Rust extension |

- The median grows by about 0.5 to 0.9 ms for the four callbacks, and the slow tail more: each request's instance starts from a 5.6 MiB snapshot
- The snapshot is what keeps a request cheap: the same component booting PHP on each request's first call took 2.5 ms instead of 0.095 ms
- The component's initial memory is about 3 MiB (1 MiB of stack and PHP's data), within the default limit of 16 MiB; PHP's heap grows from there
- The cost is in loading: a 5.6 MiB component takes seconds to compile where a Rust one takes a fraction of a second. On a site this is paid when the server starts and at install

## 15. Licences in each package

`build.sh` writes the package's `LICENSE` as your `LICENSE` followed by `runtime/NOTICE` and the licence texts of what was linked, copied from the PHP source in the image. A package may hold only `LICENSE` at its top, so the notices go there. Every package carries:

- **PHP 8.2.6 and the Zend Engine**: released under the PHP License 3.01 and the Zend Engine License 2.00 (both texts included). The PHP Group's [licence page](https://www.php.net/license/) lets any earlier version of PHP be used under the PHP License version 4, which is the BSD 3-Clause License, at the licensee's option. The package uses PHP under version 4 and carries its text with the PHP Group's and Zend's copyright lines
- **libmbfl** (PHP's `ext/mbstring/libmbfl`): GNU LGPL version 2.1, full text included. It is linked statically, so the notice also says where its complete source is (PHP 8.2.6's `ext/mbstring/libmbfl`) and that everything needed to relink the component with a modified libmbfl is public: the runtime's source and build script (this guide) and the plugin's `plugin.php`, which the component holds as text. If you cannot meet that, build without mbstring (drop `--enable-mbstring` in `build-php.sh` and the `mb_*` calls in your plugin)
- **timelib** (`ext/date/lib`): MIT, text included
- **PCRE2** (`ext/pcre/pcre2lib`): BSD 3-Clause, University of Cambridge
- **The WASI patches** of VMware Wasm Labs' WebAssembly Language Runtimes: Apache-2.0
- **wasi-libc** from wasi-sdk 20 (Apache-2.0 WITH LLVM-exception, Apache-2.0 or MIT; musl parts MIT) and compiler-rt's builtins (Apache-2.0 WITH LLVM-exception)
- **The HyScribe PHP runtime and hyscribe-sdk**: Apache-2.0 OR MIT

PHP 8.2.6 was used because the WASI patches exist for it. PHP 8.6, the first release under the PHP License version 4, has no WASI patch set yet; moving to it means porting the patches.

## 16. What does not work

- **Unmodified WordPress plugins.** Only the functions in section 10 exist. `WP_Query`, post and user functions, `wp_enqueue_*`, transients, cron, mail and the other SDK areas need a line in the prelude each, and some WordPress APIs have no SDK call
- **More than one file.** No `include` or `require`: there is no filesystem in the package
- **Reading the host at load time.** The top of the file and the registration hooks run at build time, without a host (section 5)
- **`exit`, `die` and fatal errors.** The WASI build of PHP cannot unwind (`zend_bailout` has no `setjmp`), so `exit()` or an engine fatal error leaves the instance in an undefined state. Exceptions and `Error`s, including a call to an undefined function, are caught and reported cleanly; the prelude turns PHP's own memory limit off, so the host's limit ends a runaway allocation as a clean fault
- **Secure randomness.** The SDK has no random source, so `random_get` is a PRNG seeded from the clock, and the seed is in the snapshot. `random_bytes()`, `random_int()`, `uniqid()` and `password_hash()` salts are NOT secure in this build. Use `wp_create_nonce()` for tokens
- **The time at load.** `time()` answers the request's time in callbacks, but 0 at build time
- **Files and the network.** Paths, sockets and `fopen('http://...')` fail; outbound HTTP is the SDK's `http::send`, not in the prelude yet
- **Scripts, styles and `public/` files** are not in the prelude
- **PHP 8.2 support ends** on 31 December 2026. A production runtime needs a current PHP with its WASI patches

## 17. Debugging and limits

The host logs an extension's trouble on its error output, one line each, as for Rust. A PHP exception, or a host call refused, shows its class and message:

```
extension hyscribe-hello-php: the_content Some(0): Guest("HyScribe_Error: is: SdkError::Failed(\"no page is being rendered\")")
```

- The number after the hook is the callback's: callables are numbered in the order your file adds them, starting at 0
- A call the manifest does not grant throws `HyScribe_Error` with `Denied` in its message; catch it if your code can go on without
- `echo` and `print` in a callback are its output: an action prints them, a filter's printed text comes before its answer. Output outside a callback is discarded
- Errors and warnings PHP raises print into the callback's output, as `display_errors` would
- The limits are the host's, `[limits]` in the manifest: by default 50 ms CPU time for a call, 250 ms for a request and 16 MiB of memory. An endless loop ends as a `Timeout` fault and a growing array as a memory fault, and the host carries on. Three faults within ten minutes disable the plugin, as described in the [Rust guide's section 13](../rust/plugins.md#13-debugging)

## 18. Security rules for authors

The rules of the [Rust guide's section 14](../rust/plugins.md#14-security-rules-for-authors) apply. In PHP:

- **Escape output you build** with `esc_html()`, `esc_attr()` and `esc_url()`, which are the host's own
- **Treat input as untrusted.** Shortcode attributes, REST parameters and the request come from visitors. Validate in the route's `args` first, then sanitize, as the example strips tags and cuts to 200 characters
- **Check capabilities** in `permission_callback`; it is required
- **Never build SQL from input.** Use `$wpdb->prepare()`, whose values the host binds, or `insert()` with formats
- **Do not rely on randomness** for anything secret (section 16)
- PHP's memory-safety bugs stay inside the sandbox, but code that subverts the interpreter can use everything the manifest grants. Ask for the least

## 19. Troubleshooting

| Symptom | Cause and fix |
| --- | --- |
| `build.sh` stops with `the module imports something other than hyscribe:sdk` | The runtime was changed so that wasi-libc's imports are no longer all defined in `wasi_stubs.c`. Add the missing function there |
| The build fails in the pre-initializer | `plugin.php` has a parse error, throws while loading, or asks the host at load time (section 5). Run `php -l plugin.php` with any PHP 8.2 |
| `register_rest_route ... a permission_callback is required` | Add one; `'__return_true'` for a public route |
| `error: the component does not load: Refused("the_content is not in the manifest")` | Add the hook to `[hooks]` in the manifest |
| A callback's change does not show | Look for its line in the log (section 17) |
| `Call to undefined function` in the log | The function is not in the prelude (section 10) |
| The settings form answers "not in the allowed options list" | A HyScribe older than v0.2.6 (section 7). Update it, or save through a REST route |
| `docker: permission denied` | Your user cannot reach the Docker daemon; set `DOCKER_HOST` for rootless Docker |

## Themes in PHP

A classic theme is untested in PHP. What it would need:

- The component must also export the `theme-guest` interface: `render(file)` answers the bytes of a template file the host picked. The runtime would export it from the Rust guest and call a PHP function that runs the template's code with output buffering
- The template files would be PHP functions in the one file (no `include`), listed with `theme::templates()` from the prelude, and `get_header()`, `get_footer()`, `get_sidebar()` and `get_template_part()` would call the matching function
- The loop and the template tags (`have_posts()`, `the_post()`, `the_title()`, `the_content()`, `body_class()`, `wp_head()`, `wp_nav_menu()` and the rest) are host calls the SDK has (`template::*` and `page::print`), each a short PHP function in the prelude
- `functions.php`'s work (`add_theme_support()`, `register_nav_menus()`, `register_sidebar()`, `wp_enqueue_style()`) runs at build time like a plugin's registration hooks

None of this was built or run. Block themes need no code at all; see [Writing a theme in Rust](../rust/themes.md#a-block-theme-step-by-step).

## Where to go next

- [Writing a plugin in Rust](../rust/plugins.md): the supported route, with the SDK's test host
- [docs/EXTENSIONS.md](../../EXTENSIONS.md): the manifest in full and every SDK call against its WordPress function
- [ADR 0022](../../adr/0022-extension-host.md) (the host and limits), [ADR 0024](../../adr/0024-registry-and-package-signing.md) (signing) and [ADR 0025](../../adr/0025-database-access-for-extensions.md) (database)

## Appendix: the full source

The plugin is `plugin.php`, `hyscribe.ext.toml` (section 4), `LICENSE`, `build.sh` and its tests, `hyscribe-test.php`, `tests.php` and `crosscheck.php`. Everything under `runtime/` is the fixed runtime, the same for every PHP plugin. The runtime is Apache-2.0 OR MIT.

<details>
<summary>plugin.php</summary>

```php
<?php
/**
 * Plugin Name: HyScribe Hello PHP
 * Description: A small example plugin in PHP: a content filter, a shortcode, a head tag, a settings page, REST routes and a table.
 * Version: 0.1.0
 * License: Apache-2.0 OR MIT
 */

const HELLO_PHP_OPTION = 'hello_php_greeting';
const HELLO_PHP_DEFAULT = 'Hello from PHP';
const HELLO_PHP_PAGE = 'hyscribe-hello-php';
const HELLO_PHP_GROUP = 'hello_php';
const HELLO_PHP_TABLE = 'hello_php_log';

function hello_php_greeting(): string {
    $greeting = get_option(HELLO_PHP_OPTION, '');
    return is_string($greeting) && $greeting !== '' ? $greeting : HELLO_PHP_DEFAULT;
}

// 1. A filter: a note after the content of a single post or page.
add_filter('the_content', function ($content) {
    if (!is_singular()) {
        return $content;
    }
    return $content . '<p class="hello-php-note">' . esc_html(hello_php_greeting()) . '</p>';
}, 20);

// 2. A shortcode: [hello_php name="Ada"].
add_shortcode('hello_php', function ($atts) {
    $name = is_array($atts) && isset($atts['name']) ? $atts['name'] : 'World';
    return '<span class="hello-php-shortcode">Hello, ' . esc_html($name) . '! (PHP ' . PHP_VERSION . ')</span>';
});

// 3. An action that prints into the head.
add_action('wp_head', function () {
    echo '<meta name="hello-php-plugin" content="0.1.0">';
}, 10, 0);

// 4. A settings page under Settings, saved through options.php.
add_action('admin_menu', function () {
    add_options_page('HyScribe Hello PHP', 'HyScribe Hello PHP', 'manage_options', HELLO_PHP_PAGE, 'hello_php_settings_page');
});

add_action('admin_init', function () {
    register_setting(HELLO_PHP_GROUP, HELLO_PHP_OPTION, [
        'type' => 'string',
        'sanitize_callback' => fn ($value) => mb_substr(trim(wp_strip_all_tags((string) $value)), 0, 200),
    ]);
    add_settings_section('hello_php_main', 'Greeting', function () {
        echo '<p>The note added after each single post.</p>';
    }, HELLO_PHP_PAGE);
    add_settings_field(HELLO_PHP_OPTION, 'Greeting', function () {
        printf(
            '<input type="text" class="regular-text" id="%1$s" name="%1$s" value="%2$s">',
            HELLO_PHP_OPTION,
            esc_attr(hello_php_greeting())
        );
    }, HELLO_PHP_PAGE, 'hello_php_main', ['label_for' => HELLO_PHP_OPTION]);
});

function hello_php_settings_page() {
    echo '<div class="wrap"><h1>HyScribe Hello PHP</h1><form method="post" action="options.php">';
    settings_fields(HELLO_PHP_GROUP);
    do_settings_sections(HELLO_PHP_PAGE);
    submit_button();
    echo '</form></div>';
}

// 5. REST routes.
add_action('rest_api_init', function () {
    $can_manage = fn () => current_user_can('manage_options');
    register_rest_route('hello-php/v1', '/greeting', [
        [
            'methods' => WP_REST_Server::READABLE,
            'callback' => fn () => ['greeting' => hello_php_greeting()],
            'permission_callback' => '__return_true',
        ],
        [
            'methods' => WP_REST_Server::CREATABLE,
            'callback' => function (WP_REST_Request $request) {
                $greeting = mb_substr(trim(wp_strip_all_tags($request['greeting'])), 0, 200);
                update_option(HELLO_PHP_OPTION, $greeting);
                return ['greeting' => hello_php_greeting()];
            },
            'permission_callback' => $can_manage,
            'args' => ['greeting' => ['type' => 'string', 'required' => true]],
        ],
    ]);
    register_rest_route('hello-php/v1', '/log', [
        [
            'methods' => WP_REST_Server::READABLE,
            'callback' => 'hello_php_log_list',
            'permission_callback' => $can_manage,
        ],
        [
            'methods' => WP_REST_Server::CREATABLE,
            'callback' => 'hello_php_log_add',
            'permission_callback' => $can_manage,
            'args' => ['message' => ['type' => 'string', 'required' => true]],
        ],
    ]);
});

// 6. A table of its own.
function hello_php_log_list() {
    global $wpdb;
    $table = $wpdb->prefix . HELLO_PHP_TABLE;
    $rows = $wpdb->get_results($wpdb->prepare("SELECT id, created, message FROM $table ORDER BY id DESC LIMIT %d", 10), ARRAY_A);
    if ($rows === null) {
        return new WP_Error('hello_php_db', $wpdb->last_error, ['status' => 500]);
    }
    return array_map(fn ($row) => ['id' => (int) $row['id'], 'created' => $row['created'], 'message' => $row['message']], $rows);
}

function hello_php_log_add(WP_REST_Request $request) {
    global $wpdb;
    $message = mb_substr(trim(wp_strip_all_tags($request->get_param('message'))), 0, 200);
    if ($message === '') {
        return new WP_Error('hello_php_empty', 'The message is empty.', ['status' => 400]);
    }
    $row = ['created' => gmdate('Y-m-d H:i:s'), 'message' => $message];
    if (!$wpdb->insert($wpdb->prefix . HELLO_PHP_TABLE, $row, ['%s', '%s'])) {
        return new WP_Error('hello_php_db', $wpdb->last_error, ['status' => 500]);
    }
    return new WP_REST_Response(['id' => $wpdb->insert_id], 201);
}

// 7. The lifecycle: the table on activation, everything removed on uninstall.
register_activation_hook(__FILE__, function () {
    global $wpdb;
    $table = $wpdb->prefix . HELLO_PHP_TABLE;
    $collate = $wpdb->get_charset_collate();
    dbDelta("CREATE TABLE $table (
  id bigint(20) unsigned NOT NULL AUTO_INCREMENT,
  created datetime NOT NULL DEFAULT '0000-00-00 00:00:00',
  message varchar(200) NOT NULL DEFAULT '',
  PRIMARY KEY  (id)
) $collate;");
});

register_uninstall_hook(__FILE__, function () {
    global $wpdb;
    delete_option(HELLO_PHP_OPTION);
    $wpdb->query('DROP TABLE IF EXISTS ' . $wpdb->prefix . HELLO_PHP_TABLE);
});
```

</details>

<details>
<summary>LICENSE</summary>

```text
Copyright (c) 2026 Example Author

This plugin is licensed under the Apache License 2.0 or the MIT License, at your option.
```

</details>

<details>
<summary>build.sh</summary>

```sh
#!/bin/sh
# Builds this PHP plugin into <id>-<version>.hyx: plugin.php, the manifest,
# LICENSE and public/ (if there is one) with the fixed runtime in runtime/.
#   ./build.sh [out folder]    (the current folder by default)
# Needs: Docker, and a HyScribe checkout in HYSCRIBE_SRC (default ../hyscribe).
set -eu
here=$(cd "$(dirname "$0")" && pwd)
out=${1:-$PWD}
src=$(cd "${HYSCRIBE_SRC:-$here/../hyscribe}" && pwd)
id=$(sed -n 's/^id = "\(.*\)"/\1/p' "$here/hyscribe.ext.toml" | head -n 1)
version=$(sed -n 's/^version = "\(.*\)"/\1/p' "$here/hyscribe.ext.toml" | head -n 1)
image=hyscribe-php-runtime:8.2.6

# The toolchain image, built once (a few minutes), then reused.
docker image inspect "$image" > /dev/null 2>&1 || docker build -q -t "$image" "$here/runtime" >&2

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
docker volume create hyscribe-php-cargo > /dev/null
docker run --rm -e CARGO_HOME=/cargo/home \
  -v hyscribe-php-cargo:/cargo -v "$here/runtime:/runtime:ro" -v "$here:/plugin:ro" \
  -v "$src:/hyscribe:ro" -v "$work:/out" "$image" sh /runtime/compile.sh >&2

cp "$here/hyscribe.ext.toml" "$work/"
# The plugin's licence, then the notices of what the runtime links in.
cat "$here/LICENSE" "$work/NOTICE" > "$work/LICENSE" && rm "$work/NOTICE"
files="hyscribe.ext.toml extension.wasm LICENSE"
if [ -d "$here/public" ]; then cp -r "$here/public" "$work/public"; files="$files public"; fi

mkdir -p "$out"
hyx="$(cd "$out" && pwd)/$id-$version.hyx"
rm -f "$hyx"
# No folder entries and no extra attributes: only the files.
(cd "$work" && zip -q -X -D -r "$hyx" $files)
echo "$hyx"
sha256sum "$hyx" >&2
```

</details>

<details>
<summary>hyscribe-test.php</summary>

```php
<?php
// SPDX-License-Identifier: Apache-2.0 OR MIT
// Runs a HyScribe PHP plugin under your own PHP, for tests: the runtime's
// prelude.php over an in-memory site in place of the host. The site is
// HyScribeTest's static arrays; the plugin's callbacks are called through
// the prelude's dispatcher, the same path HyScribe takes.
//   require 'hyscribe-test.php'; HyScribeTest::load(__DIR__ . '/plugin.php');

final class HyScribeTest {
    /** Options by name. */
    public static array $options = [];
    /** The conditional tags that answer true, such as 'is_singular'. */
    public static array $conditionals = [];
    /** The current user's capabilities. */
    public static array $caps = [];
    /** Filters and actions: hook => priority => [callback, accepted args]. */
    public static array $hooks = [];
    public static array $shortcodes = [];
    public static array $routes = [];
    public static array $pages = [];
    public static array $settings = [];
    public static array $sections = [];
    public static array $fields = [];
    /** Each statement and dbDelta() call, and the rows the next selects answer. */
    public static array $statements = [];
    public static array $deltas = [];
    public static array $answers = [];
    public static int $now = 1765432100;

    public static function load(string $plugin): void {
        require __DIR__ . '/runtime/prelude.php';
        require $plugin;
        __hyscribe_loaded();
    }

    /** Calls callback $index with $args as the host does: JSON in, a tagged answer out. */
    public static function call(int $index, array $args) {
        $answer = __hyscribe_dispatch($index, json_encode($args));
        $rest = substr($answer, 2);
        switch ($answer[0]) {
            case 'n': return null;
            case 'b': return $rest === '1';
            case 'i': return (int) $rest;
            case 'f': return (float) $rest;
            case 's': return $rest;
            case 'j': return json_decode($rest, true);
        }
        throw new RuntimeException($rest);
    }

    /** apply_filters( $hook, $value, ...$args ). */
    public static function filter(string $hook, $value, ...$args) {
        $by_priority = self::$hooks[$hook] ?? [];
        ksort($by_priority);
        foreach ($by_priority as $callbacks) {
            foreach ($callbacks as [$index, $accepted]) {
                $value = self::call($index, array_slice([$value, ...$args], 0, $accepted));
            }
        }
        return $value;
    }

    /** do_action( $hook, ...$args ): what its callbacks printed. */
    public static function action(string $hook, ...$args): string {
        $printed = '';
        $by_priority = self::$hooks[$hook] ?? [];
        ksort($by_priority);
        foreach ($by_priority as $callbacks) {
            foreach ($callbacks as [$index, $accepted]) {
                $printed .= (string) self::call($index, array_slice($args, 0, $accepted));
            }
        }
        return $printed;
    }

    /** A shortcode's output for its attributes ('' for none) and content. */
    public static function shortcode(string $tag, $atts = '', $content = null): string {
        return self::call(self::$shortcodes[$tag], [$atts, $content, $tag]);
    }

    /** A REST request: [status, data], after the permission callback, as the host answers it. */
    public static function rest(string $method, string $route, array $params = []): array {
        foreach (self::$routes as $r) {
            if (in_array($method, $r['methods'], true) && preg_match('#^/' . $r['namespace'] . $r['path'] . '$#', $route)) {
                foreach ($r['args'] as $name => $schema) {
                    if (!empty($schema['required']) && !array_key_exists($name, $params)) {
                        return [400, ['code' => 'rest_missing_callback_param']];
                    }
                }
                $request = ['method' => $method, 'route' => $route, 'params' => $params, 'content_type' => 'application/json', 'body' => json_encode($params)];
                $allowed = self::call($r['permission'], [$request]);
                if ($allowed !== true) {
                    return is_array($allowed) ? [$allowed['data']['status'], $allowed] : [401, ['code' => 'rest_forbidden']];
                }
                $answer = self::call($r['callback'], [$request]);
                return isset($answer['code'], $answer['message']) ? [$answer['data']['status'], $answer] : [$answer['status'], $answer['data']];
            }
        }
        return [404, ['code' => 'rest_no_route']];
    }

    /** A lifecycle hook: 'activate', 'deactivate' or 'uninstall'. */
    public static function lifecycle(string $which): void {
        self::call(['activate' => -1, 'deactivate' => -2, 'uninstall' => -4][$which], []);
    }

    /** What the host answers each hyscribe_host() call with. */
    public static function host(string $call, array $a) {
        switch ($call) {
            case 'add_filter':
            case 'add_action':
                self::$hooks[$a[0]][$a[2]][] = [$a[1], $a[3]];
                return true;
            case 'add_shortcode': self::$shortcodes[$a[0]] = $a[1]; return true;
            case 'register_rest_route':
                self::$routes[] = ['namespace' => $a[0], 'path' => $a[1], 'methods' => $a[2], 'callback' => $a[3], 'permission' => $a[4], 'args' => json_decode($a[5], true)];
                return true;
            case 'add_page': self::$pages[$a[4]] = ['parent' => $a[0], 'capability' => $a[3], 'callback' => $a[5]]; return true;
            case 'register_setting': self::$settings[$a[1]] = ['group' => $a[0], 'sanitize' => $a[3]]; return true;
            case 'add_settings_section': self::$sections[$a[3]][$a[0]] = ['title' => $a[1], 'callback' => $a[2]]; return true;
            case 'add_settings_field': self::$fields[$a[3]][$a[4]][$a[0]] = ['title' => $a[1], 'callback' => $a[2], 'args' => json_decode($a[5], true)]; return true;
            case 'get_option': return array_key_exists($a[0], self::$options) ? [self::$options[$a[0]]] : [];
            case 'update_option': self::$options[$a[0]] = $a[1]; return true;
            case 'add_option':
                if (array_key_exists($a[0], self::$options)) return false;
                self::$options[$a[0]] = $a[1]; return true;
            case 'delete_option':
                $had = array_key_exists($a[0], self::$options);
                unset(self::$options[$a[0]]);
                return $had;
            case 'esc_html':
            case 'esc_attr': return htmlspecialchars($a[0], ENT_QUOTES, 'UTF-8', false);
            case 'esc_url': return htmlspecialchars($a[0], ENT_QUOTES, 'UTF-8', false);
            case 'wp_strip_all_tags':
                $text = strip_tags(preg_replace('@<(script|style)[^>]*?>.*?</\\1>@si', '', $a[0]));
                return trim($a[1] ? preg_replace('/[\r\n\t ]+/', ' ', $text) : $text);
            case 'is': return in_array($a[0], self::$conditionals, true);
            case 'current_user_can': return in_array($a[0], self::$caps, true);
            case 'get_current_user_id': return self::$caps ? 1 : 0;
            case 'wp_create_nonce': return substr(md5($a[0]), 0, 10);
            case 'wp_verify_nonce': return $a[0] === substr(md5($a[1]), 0, 10) ? 1 : 0;
            case 'settings_fields': return "<input type='hidden' name='option_page' value='" . htmlspecialchars($a[0], ENT_QUOTES) . "' />";
            case 'sections':
                $pieces = [];
                foreach (self::$sections[$a[0]] ?? [] as $id => $section) {
                    $pieces[] = ['m' => '<h2>' . htmlspecialchars($section['title']) . "</h2>\n"];
                    if ($section['callback'] !== null) $pieces[] = ['c' => $section['callback'], 'a' => ['id' => $id, 'title' => $section['title']]];
                    $pieces[] = ['m' => '<table class="form-table" role="presentation">'];
                    foreach (self::$fields[$a[0]][$id] ?? [] as $field) {
                        $pieces[] = ['m' => '<tr><th scope="row">' . htmlspecialchars($field['title']) . '</th><td>'];
                        $pieces[] = ['c' => $field['callback'], 'a' => $field['args']];
                        $pieces[] = ['m' => '</td></tr>'];
                    }
                    $pieces[] = ['m' => '</table>'];
                }
                return $pieces;
            case 'time': return self::$now;
            case 'db_prefix': return 'wp_';
            case 'db_charset_collate': return 'DEFAULT CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_520_ci';
            case 'dbDelta': self::$deltas[] = $a[0]; return [];
            case 'db_drop': self::$statements[] = ['DROP', $a[0]]; return true;
            case 'db_query':
                self::$statements[] = $a;
                $rows = array_shift(self::$answers) ?? [];
                return ['rows' => $a[2] === 'query' ? count($rows) : $rows, 'insert_id' => 0, 'rows_affected' => 0, 'num_rows' => count($rows), 'last_error' => '', 'last_query' => $a[0]];
            case 'db_insert':
                self::$statements[] = ['INSERT', $a[0], $a[1], $a[2]];
                return ['rows' => 1, 'insert_id' => count(self::$statements), 'rows_affected' => 1, 'num_rows' => 0, 'last_error' => '', 'last_query' => 'INSERT'];
        }
        throw new LogicException("hyscribe-test.php has no $call yet");
    }
}

/** The host function the runtime gives PHP, answered by HyScribeTest. */
function hyscribe_host(string $call, string $json): string {
    try {
        $answer = HyScribeTest::host($call, json_decode($json, true));
    } catch (Throwable $e) {
        return 'e:' . $e->getMessage();
    }
    return 'o:' . json_encode($answer, JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE | JSON_PRESERVE_ZERO_FRACTION);
}
```

</details>

<details>
<summary>tests.php</summary>

```php
<?php
// The example's tests, under your own PHP: php tests.php
require __DIR__ . '/hyscribe-test.php';
HyScribeTest::load(__DIR__ . '/plugin.php');

$passed = 0;
function check(string $name, $got, $want): void {
    global $passed;
    if ($got !== $want) {
        fwrite(STDERR, "FAIL $name\n  got:  " . var_export($got, true) . "\n  want: " . var_export($want, true) . "\n");
        exit(1);
    }
    $passed++;
}

// The filter adds the note on a single post only, escaped.
check('no note off a single post', HyScribeTest::filter('the_content', '<p>x</p>'), '<p>x</p>');
HyScribeTest::$conditionals = ['is_singular'];
check('default note', HyScribeTest::filter('the_content', '<p>x</p>'), '<p>x</p><p class="hello-php-note">Hello from PHP</p>');
HyScribeTest::$options['hello_php_greeting'] = 'Hi & bye';
check('saved note, escaped', HyScribeTest::filter('the_content', '<p>x</p>'), '<p>x</p><p class="hello-php-note">Hi &amp; bye</p>');

// The shortcode escapes its attribute.
check('shortcode with a name', HyScribeTest::shortcode('hello_php', ['name' => 'Ada <b>']), '<span class="hello-php-shortcode">Hello, Ada &lt;b&gt;! (PHP ' . PHP_VERSION . ')</span>');
check('shortcode without one', HyScribeTest::shortcode('hello_php'), '<span class="hello-php-shortcode">Hello, World! (PHP ' . PHP_VERSION . ')</span>');

// The head action prints its meta tag.
check('wp_head', HyScribeTest::action('wp_head'), '<meta name="hello-php-plugin" content="0.1.0">');

// Every hook the plugin adds is in the manifest.
$manifest = file_get_contents(__DIR__ . '/hyscribe.ext.toml');
foreach (array_merge(array_keys(HyScribeTest::$hooks), array_keys(HyScribeTest::$shortcodes)) as $hook) {
    check("$hook in the manifest", str_contains($manifest, "\"$hook\""), true);
}

// REST: public read, guarded write with the sanitizer, the log's errors.
check('GET greeting', HyScribeTest::rest('GET', '/hello-php/v1/greeting'), [200, ['greeting' => 'Hi & bye']]);
check('POST greeting as a visitor', HyScribeTest::rest('POST', '/hello-php/v1/greeting', ['greeting' => 'x'])[0], 401);
HyScribeTest::$caps = ['manage_options'];
check('POST greeting', HyScribeTest::rest('POST', '/hello-php/v1/greeting', ['greeting' => ' Namaste <i>from</i> PHP ']), [200, ['greeting' => 'Namaste from PHP']]);
check('POST empty log message', HyScribeTest::rest('POST', '/hello-php/v1/log', ['message' => '<b></b>']), [400, ['code' => 'hello_php_empty', 'message' => 'The message is empty.', 'data' => ['status' => 400]]]);
check('POST log without a message', HyScribeTest::rest('POST', '/hello-php/v1/log')[0], 400);
check('POST log', HyScribeTest::rest('POST', '/hello-php/v1/log', ['message' => 'first <b>entry</b>'])[0], 201);
check('the insert', HyScribeTest::$statements[0][2][1], ['message', 'first entry']);
HyScribeTest::$answers[] = [['id' => '1', 'created' => '2026-12-11 05:00:00', 'message' => 'first entry']];
check('GET log', HyScribeTest::rest('GET', '/hello-php/v1/log'), [200, [['id' => 1, 'created' => '2026-12-11 05:00:00', 'message' => 'first entry']]]);

// The settings page prints the field with the saved value, escaped.
HyScribeTest::$options['hello_php_greeting'] = 'a "quoted" greeting';
$page = HyScribeTest::call(HyScribeTest::$pages['hyscribe-hello-php']['callback'], []);
check('settings field', str_contains($page, 'value="a &quot;quoted&quot; greeting"'), true);
check('settings sanitize', HyScribeTest::call(HyScribeTest::$settings['hello_php_greeting']['sanitize'], ['  <b>bold</b> ']), 'bold');

// Activation asks dbDelta() for the table; uninstall drops it and the option.
HyScribeTest::lifecycle('activate');
check('dbDelta', str_contains(HyScribeTest::$deltas[0], "CREATE TABLE wp_hello_php_log (\n  id bigint(20) unsigned NOT NULL AUTO_INCREMENT,"), true);
HyScribeTest::lifecycle('uninstall');
check('uninstall drops the table', end(HyScribeTest::$statements), ['DROP', 'hello_php_log']);
check('uninstall deletes the option', array_key_exists('hello_php_greeting', HyScribeTest::$options), false);

echo "ok: $passed checks passed under PHP " . PHP_VERSION . "\n";
```

</details>

<details>
<summary>crosscheck.php</summary>

```php
<?php
// Prints what the filter and the shortcode answer under your own PHP, to
// compare with the same plugin.php inside HyScribe: php crosscheck.php
require __DIR__ . '/hyscribe-test.php';
HyScribeTest::load(__DIR__ . '/plugin.php');
HyScribeTest::$conditionals = ['is_singular'];
HyScribeTest::$options['hello_php_greeting'] = $argv[1] ?? 'Hello from PHP';
echo HyScribeTest::shortcode('hello_php', ['name' => 'Ada <b>']), "\n";
echo HyScribeTest::shortcode('hello_php'), "\n";
echo HyScribeTest::filter('the_content', ''), "\n";
echo HyScribeTest::action('wp_head'), "\n";
```

</details>

<details>
<summary>runtime/Dockerfile</summary>

```dockerfile
# SPDX-License-Identifier: Apache-2.0 OR MIT
# The fixed toolchain of a HyScribe PHP extension: Rust, wasi-sdk 20,
# PHP 8.2.6 built as a static libphp.a for wasm32-wasi, wasm-tools and the
# pre-initializer. Every download is pinned and checked.
FROM ubuntu@sha256:168a88cc61bdd95c8f871e3903d4e0a525e340c2b28a70dadd6d1503ecc7c391
RUN apt-get update && DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends \
    autoconf automake libtool bison re2c make pkg-config ca-certificates file patch curl gcc libc6-dev zip \
  && rm -rf /var/lib/apt/lists/*

ARG RUST=1.100.1
ARG RUSTUP_SHA256=b1c8cb14e30889e7e2999e6b69e62d9e9b9ffc0f4df8180564d306d9680e6c55
ENV RUSTUP_HOME=/opt/rustup CARGO_HOME=/opt/cargo PATH=/opt/cargo/bin:/opt/wasi-sdk/bin:$PATH
RUN curl -fsSL -o /tmp/rustup-init https://static.rust-lang.org/rustup/dist/x86_64-unknown-linux-gnu/rustup-init \
  && echo "$RUSTUP_SHA256  /tmp/rustup-init" | sha256sum -c - \
  && chmod +x /tmp/rustup-init && /tmp/rustup-init -y -q --profile minimal --default-toolchain $RUST --target wasm32-wasip1 \
  && rm /tmp/rustup-init

ARG WASI_SDK_SHA256=7030139d495a19fbeccb9449150c2b1531e15d8fb74419872a719a7580aad0f9
RUN curl -fsSL -o /tmp/wasi-sdk.tar.gz https://github.com/WebAssembly/wasi-sdk/releases/download/wasi-sdk-20/wasi-sdk-20.0-linux.tar.gz \
  && echo "$WASI_SDK_SHA256  /tmp/wasi-sdk.tar.gz" | sha256sum -c - \
  && mkdir /opt/wasi-sdk && tar xzf /tmp/wasi-sdk.tar.gz -C /opt/wasi-sdk --strip-components=1 && rm /tmp/wasi-sdk.tar.gz

# PHP 8.2.6 with the WASI patches of VMware Wasm Labs' WebAssembly
# Language Runtimes (php/8.2.6+20230714-11be424).
ARG PHP_SHA256=162f020059113ec00cebdacaf2278a625d64f014bc168426e1640d4286756ab3
ARG WLR=11be424586e635f9ef4bdc7147c6d81c02b3a4ca
RUN curl -fsSL -o /tmp/php.tar.gz https://github.com/php/php-src/archive/refs/tags/php-8.2.6.tar.gz \
  && echo "$PHP_SHA256  /tmp/php.tar.gz" | sha256sum -c - \
  && mkdir /opt/php-src && tar xzf /tmp/php.tar.gz -C /opt/php-src --strip-components=1 && rm /tmp/php.tar.gz \
  && curl -fsSL -o /tmp/wlr.tar.gz https://github.com/vmware-labs/webassembly-language-runtimes/archive/$WLR.tar.gz \
  && mkdir /tmp/wlr && tar xzf /tmp/wlr.tar.gz -C /tmp/wlr --strip-components=1 \
  && cd /opt/php-src && for p in /tmp/wlr/php/v8.2.6/patches/*.patch; do patch -s -p1 < "$p"; done \
  && rm -rf /tmp/wlr /tmp/wlr.tar.gz
COPY build-php.sh /opt/build-php.sh
RUN sh /opt/build-php.sh

RUN cargo install -q --locked wasm-tools --version 1.243.0
COPY preinit /opt/preinit
RUN cargo install -q --path /opt/preinit --root /opt/cargo && rm -rf /opt/preinit/target
```

</details>

<details>
<summary>runtime/build-php.sh</summary>

```sh
#!/bin/sh
# SPDX-License-Identifier: Apache-2.0 OR MIT
# Builds PHP's embed SAPI as a static libphp.a for wasm32-wasi: no
# extensions but the always-on ones (standard, pcre without JIT, json, hash,
# random, spl, date, reflection) and mbstring, ctype, filter, tokenizer.
set -eu
SDK=/opt/wasi-sdk
SYSROOT=$SDK/share/wasi-sysroot
export CC="$SDK/bin/clang --target=wasm32-wasi" CXX="$SDK/bin/clang++ --target=wasm32-wasi"
export AR=$SDK/bin/llvm-ar RANLIB=$SDK/bin/llvm-ranlib NM=$SDK/bin/llvm-nm
EMU="-D_WASI_EMULATED_GETPID -D_WASI_EMULATED_SIGNAL -D_WASI_EMULATED_PROCESS_CLOCKS -D_WASI_EMULATED_MMAN"
export LDFLAGS="--sysroot=$SYSROOT -lwasi-emulated-getpid -lwasi-emulated-signal -lwasi-emulated-process-clocks -lwasi-emulated-mman -Wno-unused-command-line-argument -Wno-incompatible-function-pointer-types"
export CFLAGS="-Os --sysroot=$SYSROOT $EMU -D_POSIX_SOURCE=1 -D_GNU_SOURCE=1 -DHAVE_FORK=0 -DWASM_WASI -Wno-incompatible-function-pointer-types -Werror=implicit-function-declaration $LDFLAGS"
cd /opt/php-src
./buildconf --force > /dev/null
./configure -q --host=wasm32-wasi host_alias=wasm32-musl-wasi --target=wasm32-wasi target_alias=wasm32-musl-wasi \
  --disable-all --enable-embed=static --disable-cli --disable-cgi --disable-phpdbg \
  --without-iconv --without-openssl --without-pear --disable-phar --disable-opcache \
  --disable-zend-signals --without-pcre-jit --disable-fiber-asm --without-libxml \
  --enable-mbstring --disable-mbregex --enable-ctype --enable-filter --enable-tokenizer
make -s -j"$(nproc)" libphp.la > /dev/null
cp libs/libphp.a /opt/libphp.a
```

</details>

<details>
<summary>runtime/compile.sh</summary>

```sh
#!/bin/sh
# SPDX-License-Identifier: Apache-2.0 OR MIT
# Runs in the runtime image: links the plugin's PHP with libphp and the
# runtime into one component, pre-initialized. Mounts: /runtime (this
# folder), /plugin (the plugin), /hyscribe (a HyScribe checkout, for the
# SDK), /out. Writes /out/extension.wasm and /out/NOTICE.
set -eu
work=/tmp/build
rm -rf "$work" && cp -r /runtime/guest "$work" && mkdir -p "$work/php"
cp /runtime/prelude.php "$work/php/prelude.php"
cp /plugin/plugin.php "$work/php/plugin.php"
SDK=/opt/wasi-sdk
PHP=/opt/php-src
LIB=$SDK/share/wasi-sysroot/lib/wasm32-wasi
CC="$SDK/bin/clang --target=wasm32-wasi --sysroot=$SDK/share/wasi-sysroot -Os"
INC="-I$PHP -I$PHP/main -I$PHP/Zend -I$PHP/TSRM -I$PHP/ext -I$PHP/sapi/embed -DWASM_WASI -D_WASI_EMULATED_GETPID -D_WASI_EMULATED_SIGNAL -D_WASI_EMULATED_PROCESS_CLOCKS -D_WASI_EMULATED_MMAN -D_POSIX_SOURCE=1 -D_GNU_SOURCE=1"
$CC $INC -c "$work/c/glue.c" -o "$work/glue.o"
$CC -c "$work/c/wasi_stubs.c" -o "$work/wasi_stubs.o"
$SDK/bin/llvm-ar rcs "$work/libglue.a" "$work/glue.o" "$work/wasi_stubs.o"
RT=$(ls $SDK/lib/clang/*/lib/wasi/libclang_rt.builtins-wasm32.a)
L="-C link-arg"
export RUSTFLAGS="-C link-self-contained=no $L=-L$work $L=-L/opt $L=-L$LIB $L=-lglue $L=-lphp \
 $L=-lwasi-emulated-getpid $L=-lwasi-emulated-signal $L=-lwasi-emulated-process-clocks $L=-lwasi-emulated-mman \
 $L=-lc $L=-lm $L=$RT"
cd "$work"
CARGO_TARGET_DIR=/cargo/target cargo build -q --release --target wasm32-wasip1
core=/cargo/target/wasm32-wasip1/release/hyscribe_php.wasm
# The module must import nothing but the SDK: the host links no WASI.
if wasm-tools print "$core" | grep '(import ' | grep -v '"hyscribe:sdk/' ; then
  echo "error: the module imports something other than hyscribe:sdk" >&2; exit 1
fi
# PHP boots and the plugin file runs here, at build time.
preinit "$core" "$work/snapshot.wasm"
wasm-tools component new "$work/snapshot.wasm" -o /out/extension.wasm
# The licence texts of what was linked, from the sources themselves.
{
  cat /runtime/NOTICE
  for f in LICENSE Zend/LICENSE ext/mbstring/libmbfl/LICENSE ext/date/lib/LICENSE.rst; do
    printf '\n%s (from php-src 8.2.6)\n\n' "$f"
    cat "$PHP/$f"
  done
} > /out/NOTICE
```

</details>

<details>
<summary>runtime/prelude.php</summary>

```php
<?php
// SPDX-License-Identifier: Apache-2.0 OR MIT
// The WordPress API a PHP plugin sees in HyScribe, over one host function,
// hyscribe_host( $call, $json ). Callbacks are numbered in the order the
// plugin adds them; the plugin file runs once, at build time.
ini_set('display_errors', '1');
ini_set('html_errors', '0');
error_reporting(E_ALL);
// The host's memory limit ends a runaway call cleanly; PHP's own would end it
// in a fatal error, which this build cannot unwind.
ini_set('memory_limit', '-1');

const OBJECT = 'OBJECT';
const OBJECT_K = 'OBJECT_K';
const ARRAY_A = 'ARRAY_A';
const ARRAY_N = 'ARRAY_N';

$GLOBALS['__hs_callbacks'] = [];
$GLOBALS['__hs_lifecycle'] = [-1 => [], -2 => [], -4 => []];
$GLOBALS['__hs_deferred'] = [];

/** A call the host refused or that failed: the callback answers an error, which the host logs. */
class HyScribe_Error extends RuntimeException {}

function __hyscribe(string $call, array $args = []) {
    $json = json_encode($args, JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE | JSON_PRESERVE_ZERO_FRACTION);
    $answer = hyscribe_host($call, $json);
    if ($answer[0] === 'e') {
        throw new HyScribe_Error($call . ': ' . substr($answer, 2));
    }
    return json_decode(substr($answer, 2), true);
}

function __hyscribe_callback(callable $callback): int {
    $GLOBALS['__hs_callbacks'][] = $callback;
    return count($GLOBALS['__hs_callbacks']) - 1;
}

// Hooks. The registration hooks run once the plugin file has loaded, in
// WordPress's order, since HyScribe registers everything when it loads.
const __HS_REGISTRATION_HOOKS = ['plugins_loaded', 'init', 'widgets_init', 'rest_api_init', 'admin_menu', 'admin_init'];

function add_filter(string $hook, callable $callback, int $priority = 10, int $accepted_args = 1): bool {
    return __hyscribe('add_filter', [$hook, __hyscribe_callback($callback), $priority, $accepted_args]);
}

function add_action(string $hook, callable $callback, int $priority = 10, int $accepted_args = 1): bool {
    if (in_array($hook, __HS_REGISTRATION_HOOKS, true)) {
        $GLOBALS['__hs_deferred'][$hook][$priority][] = $callback;
        return true;
    }
    return __hyscribe('add_action', [$hook, __hyscribe_callback($callback), $priority, $accepted_args]);
}

function add_shortcode(string $tag, callable $callback): bool {
    return __hyscribe('add_shortcode', [$tag, __hyscribe_callback(
        fn ($atts = '', $content = null, $tag = '') => $callback(is_array($atts) ? $atts : '', $content, $tag)
    )]);
}

function register_activation_hook(string $file, callable $callback): void { $GLOBALS['__hs_lifecycle'][-1][] = $callback; }
function register_deactivation_hook(string $file, callable $callback): void { $GLOBALS['__hs_lifecycle'][-2][] = $callback; }
function register_uninstall_hook(string $file, callable $callback): void { $GLOBALS['__hs_lifecycle'][-4][] = $callback; }

function __hyscribe_loaded(): void {
    foreach (__HS_REGISTRATION_HOOKS as $hook) {
        $by_priority = $GLOBALS['__hs_deferred'][$hook] ?? [];
        ksort($by_priority);
        foreach ($by_priority as $callbacks) {
            foreach ($callbacks as $callback) {
                $callback();
            }
        }
    }
}

// Options.
function get_option(string $option, $default = false) {
    $found = __hyscribe('get_option', [$option]);
    return $found ? $found[0] : $default;
}
function update_option(string $option, $value, $autoload = null): bool { return __hyscribe('update_option', [$option, $value, $autoload]); }
function add_option(string $option, $value = '', $deprecated = '', $autoload = null): bool { return __hyscribe('add_option', [$option, $value, $autoload]); }
function delete_option(string $option): bool { return __hyscribe('delete_option', [$option]); }

// Formatting, escaping and translation (no translations are loaded).
function esc_html($text): string { return __hyscribe('esc_html', [(string) $text]); }
function esc_attr($text): string { return __hyscribe('esc_attr', [(string) $text]); }
function esc_url($url): string { return __hyscribe('esc_url', [(string) $url]); }
function wp_strip_all_tags($text, bool $remove_breaks = false): string { return __hyscribe('wp_strip_all_tags', [(string) $text, $remove_breaks]); }
function __($text, $domain = 'default') { return $text; }
function esc_html__($text, $domain = 'default') { return esc_html($text); }
function esc_attr__($text, $domain = 'default') { return esc_attr($text); }
function _e($text, $domain = 'default') { echo $text; }
function esc_html_e($text, $domain = 'default') { echo esc_html($text); }
function __return_true() { return true; }
function __return_false() { return false; }

// Conditional tags of the page being served, and the user.
foreach (['is_front_page', 'is_home', 'is_single', 'is_page', 'is_archive', 'is_category', 'is_tag', 'is_author',
    'is_search', 'is_404', 'is_paged', 'is_feed', 'is_attachment', 'is_admin', 'is_user_logged_in', 'wp_doing_ajax',
    'wp_doing_cron'] as $__hs_tag) {
    eval("function $__hs_tag(): bool { return __hyscribe_is(['$__hs_tag']); }");
}
unset($__hs_tag);
function is_singular($post_types = ''): bool {
    return __hyscribe_is($post_types === '' || $post_types === [] ? ['is_singular'] : ['is_singular', (array) $post_types]);
}
/** A conditional tag; false where no page is being served (a REST request, cron), as PHP's are without a main query. */
function __hyscribe_is(array $args): bool {
    try {
        return __hyscribe('is', $args);
    } catch (HyScribe_Error $e) {
        return false;
    }
}
function current_user_can(string $capability): bool { return __hyscribe('current_user_can', [$capability]); }
function get_current_user_id(): int { return __hyscribe('get_current_user_id'); }
function wp_create_nonce($action = -1): string { return __hyscribe('wp_create_nonce', [(string) $action]); }
function wp_verify_nonce($nonce, $action = -1) { $n = __hyscribe('wp_verify_nonce', [(string) $nonce, (string) $action]); return $n === 0 ? false : $n; }

// The REST API.
class WP_Error {
    public $code; public $message; public $data;
    public function __construct($code = '', $message = '', $data = '') { $this->code = $code; $this->message = $message; $this->data = $data; }
    public function get_error_code() { return $this->code; }
    public function get_error_message() { return $this->message; }
    public function get_error_data() { return $this->data; }
}
function is_wp_error($thing): bool { return $thing instanceof WP_Error; }

class WP_REST_Response {
    public $data; public $status; public $headers;
    public function __construct($data = null, int $status = 200, array $headers = []) { $this->data = $data; $this->status = $status; $this->headers = $headers; }
    public function get_data() { return $this->data; }
    public function set_data($data): void { $this->data = $data; }
    public function get_status(): int { return $this->status; }
    public function set_status(int $status): void { $this->status = $status; }
    public function header(string $name, string $value): void { $this->headers[$name] = $value; }
}
function rest_ensure_response($response) {
    return $response instanceof WP_REST_Response || $response instanceof WP_Error ? $response : new WP_REST_Response($response);
}

class WP_REST_Request implements ArrayAccess {
    private array $request;
    public function __construct(array $request) { $this->request = $request; }
    public function get_method(): string { return $this->request['method'] ?? 'GET'; }
    public function get_route(): string { return $this->request['route'] ?? ''; }
    public function get_params(): array { return $this->request['params'] ?? []; }
    public function get_param(string $key) { return $this->request['params'][$key] ?? null; }
    public function has_param(string $key): bool { return array_key_exists($key, $this->request['params'] ?? []); }
    public function get_body(): string { return $this->request['body'] ?? ''; }
    public function get_content_type() { return $this->request['content_type'] ?? null; }
    public function get_json_params() { return json_decode($this->get_body(), true); }
    public function offsetExists($key): bool { return $this->has_param($key); }
    public function offsetGet($key): mixed { return $this->get_param($key); }
    public function offsetSet($key, $value): void { $this->request['params'][$key] = $value; }
    public function offsetUnset($key): void { unset($this->request['params'][$key]); }
}

final class WP_REST_Server {
    const READABLE = 'GET';
    const CREATABLE = 'POST';
    const EDITABLE = 'POST, PUT, PATCH';
    const DELETABLE = 'DELETE';
    const ALLMETHODS = 'GET, POST, PUT, PATCH, DELETE';
}

function __hyscribe_request($request): WP_REST_Request {
    return new WP_REST_Request(is_array($request) ? $request : (json_decode((string) $request, true) ?: []));
}

/** What a REST callback answers, in the shape the host reads. */
function __hyscribe_rest_answer($answer) {
    if ($answer instanceof WP_Error) {
        $status = is_array($answer->data) && isset($answer->data['status']) ? (int) $answer->data['status'] : 500;
        return ['code' => (string) $answer->code, 'message' => (string) $answer->message, 'data' => ['status' => $status]];
    }
    $answer = rest_ensure_response($answer);
    return ['status' => $answer->status, 'headers' => (object) $answer->headers, 'data' => $answer->data];
}

function register_rest_route(string $namespace, string $route, array $args = [], bool $override = false): bool {
    $endpoints = isset($args['callback']) ? [$args] : $args;
    foreach ($endpoints as $endpoint) {
        if (!isset($endpoint['permission_callback'])) {
            throw new HyScribe_Error("register_rest_route $namespace$route: a permission_callback is required (use '__return_true' for a public route)");
        }
        $methods = $endpoint['methods'] ?? 'GET';
        $methods = is_array($methods) ? $methods : array_map('trim', explode(',', $methods));
        $callback = $endpoint['callback'];
        $permission = $endpoint['permission_callback'];
        $schema = [];
        foreach ($endpoint['args'] ?? [] as $name => $arg) {
            foreach (['validate_callback', 'sanitize_callback'] as $key) {
                if (isset($arg[$key]) && is_callable($arg[$key])) {
                    $fn = $arg[$key];
                    $arg[$key] = __hyscribe_callback(fn ($value, $request = null, $param = '') => $fn($value, __hyscribe_request($request), $param));
                }
            }
            $schema[$name] = $arg;
        }
        __hyscribe('register_rest_route', [
            $namespace, $route, array_values($methods),
            __hyscribe_callback(fn ($request) => __hyscribe_rest_answer($callback(__hyscribe_request($request)))),
            __hyscribe_callback(function ($request) use ($permission) {
                $allowed = $permission(__hyscribe_request($request));
                return $allowed instanceof WP_Error ? __hyscribe_rest_answer($allowed) : (bool) $allowed;
            }),
            json_encode((object) $schema),
        ]);
    }
    return true;
}

// Admin pages and the settings API.
function __hyscribe_page(?string $parent, $page_title, $menu_title, $capability, $menu_slug, $callback, $icon, $position) {
    $callback = $callback ?: '__return_false';
    return __hyscribe('add_page', [$parent, $page_title, $menu_title, $capability, $menu_slug, __hyscribe_callback($callback), $icon, $position]);
}
function add_menu_page($page_title, $menu_title, $capability, $menu_slug, $callback = '', $icon_url = '', $position = null) {
    return __hyscribe_page(null, $page_title, $menu_title, $capability, $menu_slug, $callback, $icon_url, $position);
}
function add_submenu_page($parent_slug, $page_title, $menu_title, $capability, $menu_slug, $callback = '', $position = null) {
    return __hyscribe_page($parent_slug, $page_title, $menu_title, $capability, $menu_slug, $callback, '', $position);
}
foreach (['add_dashboard_page' => 'index.php', 'add_posts_page' => 'edit.php', 'add_media_page' => 'upload.php',
    'add_pages_page' => 'edit.php?post_type=page', 'add_comments_page' => 'edit-comments.php', 'add_theme_page' => 'themes.php',
    'add_plugins_page' => 'plugins.php', 'add_management_page' => 'tools.php', 'add_options_page' => 'options-general.php'] as $__hs_fn => $__hs_parent) {
    eval("function $__hs_fn(\$page_title, \$menu_title, \$capability, \$menu_slug, \$callback = '', \$position = null) {
        return add_submenu_page('$__hs_parent', \$page_title, \$menu_title, \$capability, \$menu_slug, \$callback, \$position);
    }");
}
unset($__hs_fn, $__hs_parent);

function register_setting(string $option_group, string $option_name, array $args = []): void {
    $sanitize = isset($args['sanitize_callback']) && is_callable($args['sanitize_callback']) ? __hyscribe_callback($args['sanitize_callback']) : null;
    $schema = array_intersect_key($args, array_flip(['type', 'label', 'description', 'default', 'show_in_rest']));
    __hyscribe('register_setting', [$option_group, $option_name, json_encode((object) $schema), $sanitize]);
}
function add_settings_section(string $id, string $title, $callback, string $page, array $args = []): void {
    __hyscribe('add_settings_section', [$id, $title, is_callable($callback) ? __hyscribe_callback($callback) : null, $page]);
}
function add_settings_field(string $id, string $title, callable $callback, string $page, string $section = 'default', array $args = []): void {
    __hyscribe('add_settings_field', [$id, $title, __hyscribe_callback($callback), $page, $section, json_encode((object) $args)]);
}
function settings_fields(string $option_group): void { echo __hyscribe('settings_fields', [$option_group]); }
function do_settings_sections(string $page): void {
    foreach (__hyscribe('sections', [$page]) as $piece) {
        if (isset($piece['m'])) {
            echo $piece['m'];
        } else {
            $printed = ($GLOBALS['__hs_callbacks'][$piece['c']])($piece['a']);
            if (is_string($printed)) echo $printed;
        }
    }
}
function submit_button($text = null): void {
    $text = esc_attr($text ?? 'Save Changes');
    echo "<p class=\"submit\"><input type=\"submit\" name=\"submit\" id=\"submit\" class=\"button button-primary\" value=\"$text\"  /></p>";
}

// $wpdb, for the plugin's own tables (checked on the host against [database]).
final class HyScribe_Prepared {
    public function __construct(public string $query, public array $args) {}
}

final class HyScribe_wpdb {
    public $insert_id = 0;
    public $rows_affected = 0;
    public $num_rows = 0;
    public $last_error = '';
    public $last_query = '';
    private $prefix_cache = null;

    public function __get($name) {
        if ($name === 'prefix') {
            return $this->prefix_cache ??= __hyscribe('db_prefix');
        }
        return null;
    }
    public function get_charset_collate(): string { return __hyscribe('db_charset_collate'); }
    /** The query and its values stay apart: the host binds them, so a value never becomes SQL text. */
    public function prepare(string $query, ...$args): HyScribe_Prepared {
        if (count($args) === 1 && is_array($args[0])) {
            $args = $args[0];
        }
        return new HyScribe_Prepared($query, array_values($args));
    }
    private function keep(array $state) {
        foreach (['insert_id', 'rows_affected', 'num_rows', 'last_error', 'last_query'] as $key) {
            $this->$key = $state[$key];
        }
        return $state['rows'];
    }
    private function run($query, string $mode) {
        $args = $query instanceof HyScribe_Prepared ? [$query->query, $query->args, $mode] : [(string) $query, null, $mode];
        return $this->keep(__hyscribe('db_query', $args));
    }
    public function query($query) {
        if (is_string($query) && preg_match('/^\s*DROP\s+TABLE\s+(?:IF\s+EXISTS\s+)?`?(\w+)`?\s*;?\s*$/i', $query, $m)) {
            $name = str_starts_with($m[1], $this->prefix) ? substr($m[1], strlen($this->prefix)) : $m[1];
            return __hyscribe('db_drop', [$name]);
        }
        return $this->run($query, 'query');
    }
    public function get_results($query, $output = OBJECT) {
        $rows = $this->run($query, 'results');
        if ($rows === null) return null;
        switch ($output) {
            case ARRAY_A: return $rows;
            case ARRAY_N: return array_map('array_values', $rows);
            case OBJECT_K:
                $keyed = [];
                foreach ($rows as $row) { $key = (string) reset($row); $keyed[$key] ??= (object) $row; }
                return $keyed;
        }
        return array_map(fn ($row) => (object) $row, $rows);
    }
    public function get_row($query, $output = OBJECT, int $y = 0) {
        $rows = $this->get_results($query, $output === OBJECT ? OBJECT : $output);
        return $rows[$y] ?? null;
    }
    public function get_col($query, int $x = 0): array {
        return array_map(fn ($row) => array_values($row)[$x] ?? null, $this->get_results($query, ARRAY_A) ?? []);
    }
    public function get_var($query, int $x = 0, int $y = 0) {
        $row = $this->get_results($query, ARRAY_N)[$y] ?? null;
        return $row[$x] ?? null;
    }
    public function insert(string $table, array $data, $format = null) {
        $pairs = [];
        foreach ($data as $column => $value) $pairs[] = [$column, $value];
        $formats = $format === null ? [] : array_values((array) $format);
        return $this->keep(__hyscribe('db_insert', [$table, $pairs, $formats]));
    }
}
$GLOBALS['wpdb'] = new HyScribe_wpdb();

function dbDelta($queries = '', bool $execute = true): array {
    return __hyscribe('dbDelta', [is_array($queries) ? implode(";\n", $queries) : $queries]);
}

/** Runs a callback for the host: its answer, tagged; what it printed comes first. */
function __hyscribe_encode($value): string {
    if ($value === null) return 'n:';
    if (is_bool($value)) return 'b:' . ($value ? '1' : '0');
    if (is_int($value)) return 'i:' . $value;
    if (is_float($value)) return 'f:' . json_encode($value);
    if (is_string($value)) return 's:' . $value;
    return 'j:' . json_encode($value, JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE | JSON_PRESERVE_ZERO_FRACTION);
}

function __hyscribe_dispatch(int $index, string $args_json): string {
    $level = ob_get_level();
    try {
        $args = json_decode($args_json, true, 512, JSON_THROW_ON_ERROR);
        ob_start();
        if ($index < 0) {
            // -1 activate, -2 deactivate, -3 upgrade (the activation hooks again), -4 uninstall.
            foreach ($GLOBALS['__hs_lifecycle'][$index === -3 ? -1 : $index] as $callback) {
                $callback();
            }
            $result = null;
        } else {
            $result = ($GLOBALS['__hs_callbacks'][$index])(...$args);
        }
        $printed = ob_get_clean();
        if ($printed !== '' && (is_string($result) || $result === null)) {
            $result = $printed . (string) $result;
        }
        return __hyscribe_encode($result);
    } catch (Throwable $e) {
        while (ob_get_level() > $level) {
            ob_end_clean();
        }
        return 'e:' . get_class($e) . ': ' . $e->getMessage();
    }
}
```

</details>

<details>
<summary>runtime/guest/Cargo.toml</summary>

```toml
# SPDX-License-Identifier: Apache-2.0 OR MIT
[package]
name = "hyscribe-php"
version = "0.1.0"
edition = "2024"
publish = false

[lib]
crate-type = ["cdylib"]

[dependencies]
hyscribe-sdk = { path = "/hyscribe/crates/hyscribe-sdk" }
wit-bindgen = { version = "=0.57.1", default-features = false, features = ["macros", "realloc"] }
serde_json = { version = "1", default-features = false, features = ["alloc"] }

[profile.release]
opt-level = "s"
lto = true
codegen-units = 1
panic = "abort"
strip = true

[workspace]
```

</details>

<details>
<summary>runtime/guest/src/lib.rs</summary>

```rust
// SPDX-License-Identifier: Apache-2.0 OR MIT
//! The fixed runtime of a HyScribe extension written in PHP. PHP's embed
//! SAPI (libphp for wasm32-wasi) is booted and the plugin file run at build
//! time by the pre-initializer, so an instance starts from that snapshot.
//! PHP reaches the host through one function, `hyscribe_host( $call, $json )`,
//! which this file answers with the SDK; every hook, route and settings
//! callback is a PHP callable numbered in the order the plugin adds it.

#![no_std]
extern crate alloc;

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::alloc::{GlobalAlloc, Layout};
use core::cell::Cell;

use hyscribe_sdk::bindings::hyscribe::sdk::admin as wit_admin;
use hyscribe_sdk::db::{self, Db, Output, Results};
use hyscribe_sdk::{Plugin, SdkError, Value, admin, auth, clock, context, format as fmt, hooks, json, options, rest, shortcodes};
use serde_json::Value as Json;

static PRELUDE: &str = include_str!("../php/prelude.php");
static PLUGIN: &str = include_str!("../php/plugin.php");

unsafe extern "C" {
    fn malloc(size: usize) -> *mut u8;
    fn free(ptr: *mut u8);
    fn realloc(ptr: *mut u8, size: usize) -> *mut u8;
    fn aligned_alloc(align: usize, size: usize) -> *mut u8;
    fn hs_boot(
        host: *const Host,
        prelude: *const u8,
        prelude_len: usize,
        plugin: *const u8,
        plugin_len: usize,
        err: *mut *mut u8,
        err_len: *mut usize,
    ) -> i32;
    fn hs_call(index: i32, args: *const u8, args_len: usize, len: *mut usize) -> *mut u8;
}

/// wasi-libc's malloc, which PHP uses too, as Rust's allocator.
struct Libc;

unsafe impl GlobalAlloc for Libc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        unsafe {
            if layout.align() <= 16 {
                malloc(layout.size())
            } else {
                aligned_alloc(layout.align(), layout.size().next_multiple_of(layout.align()))
            }
        }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, _: Layout) {
        unsafe { free(ptr) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        if layout.align() <= 16 {
            unsafe { realloc(ptr, size) }
        } else {
            unsafe {
                let new = self.alloc(Layout::from_size_align_unchecked(size, layout.align()));
                if !new.is_null() {
                    core::ptr::copy_nonoverlapping(ptr, new, layout.size().min(size));
                    free(ptr);
                }
                new
            }
        }
    }
}

#[global_allocator]
static ALLOCATOR: Libc = Libc;

#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    core::arch::wasm32::unreachable()
}

#[unsafe(no_mangle)]
unsafe extern "C" fn cabi_realloc(old: *mut u8, old_len: usize, align: usize, new_len: usize) -> *mut u8 {
    if new_len == 0 {
        return align as *mut u8;
    }
    let ptr = unsafe {
        if old_len == 0 {
            ALLOCATOR.alloc(Layout::from_size_align_unchecked(new_len, align))
        } else {
            ALLOCATOR.realloc(old, Layout::from_size_align_unchecked(old_len, align), new_len)
        }
    };
    if ptr.is_null() {
        core::arch::wasm32::unreachable()
    }
    ptr
}

/// What the C glue calls back.
#[repr(C)]
struct Host {
    call: unsafe extern "C" fn(*const u8, usize, *const u8, usize, *mut usize) -> *mut u8,
    time: unsafe extern "C" fn() -> i64,
}

/// One instance, one thread.
struct Once<T>(Cell<T>);
unsafe impl<T> Sync for Once<T> {}

static BOOTED: Once<bool> = Once(Cell::new(false));
/// Set while `init` boots PHP without a snapshot: registrations go to the host.
static REGISTERING: Once<bool> = Once(Cell::new(false));
/// Set while the pre-initializer runs `boot` at build time: no host.
static WIZER: Once<bool> = Once(Cell::new(false));
static NOW: Once<Option<i64>> = Once(Cell::new(None));
/// The registrations the plugin made, in order, for `init` to replay.
static ADDED: Once<Vec<(String, String)>> = Once(Cell::new(Vec::new()));

/// The calls that register: made while the plugin file loads, kept for `init`.
const REGISTRATIONS: [&str; 8] = [
    "add_filter",
    "add_action",
    "add_shortcode",
    "register_rest_route",
    "add_page",
    "register_setting",
    "add_settings_section",
    "add_settings_field",
];

unsafe fn text<'a>(ptr: *const u8, len: usize) -> &'a str {
    unsafe { core::str::from_utf8_unchecked(core::slice::from_raw_parts(ptr, len)) }
}

/// A copy in wasi-libc's malloc, which the glue frees.
fn malloced(bytes: &[u8], len: *mut usize) -> *mut u8 {
    unsafe {
        let ptr = malloc(bytes.len() + 1);
        core::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr, bytes.len());
        *len = bytes.len();
        ptr
    }
}

unsafe extern "C" fn host_call(name: *const u8, name_len: usize, args: *const u8, args_len: usize, len: *mut usize) -> *mut u8 {
    let (name, args) = unsafe { (text(name, name_len), text(args, args_len)) };
    let answer = match dispatch(name, args) {
        Ok(json) => format!("o:{json}"),
        Err(why) => format!("e:{why}"),
    };
    malloced(answer.as_bytes(), len)
}

unsafe extern "C" fn host_time() -> i64 {
    if WIZER.0.get() {
        return 0;
    }
    if let Some(now) = NOW.0.get() {
        return now;
    }
    let now = clock::time().unwrap_or(0);
    NOW.0.set(Some(now));
    now
}

static HOST: Host = Host { call: host_call, time: host_time };

fn why(error: SdkError) -> String {
    format!("{error:?}")
}

/// A PHP value, decoded from JSON, as the SDK's.
fn value(json: &Json) -> Value {
    match json {
        Json::Null => Value::Null,
        Json::Bool(b) => Value::Bool(*b),
        Json::Number(n) => n.as_i64().map_or_else(|| Value::Float(n.as_f64().unwrap_or(0.0)), Value::Int),
        Json::String(s) => Value::Text(s.clone()),
        other => Value::Json(other.to_string()),
    }
}

/// An SDK value as JSON for PHP's `json_decode`.
fn to_json(value: &Value) -> String {
    match value {
        Value::Null => "null".into(),
        Value::Bool(b) => if *b { "true" } else { "false" }.into(),
        Value::Int(i) => i.to_string(),
        Value::Float(f) if f.is_finite() => format!("{f:?}"),
        Value::Float(_) => "null".into(),
        Value::Text(t) => json::string(t),
        Value::Json(j) => j.clone(),
    }
}

fn bytes(field: &Option<Vec<u8>>) -> String {
    field.as_ref().map_or_else(|| "null".into(), |b| json::string(&String::from_utf8_lossy(b)))
}

fn arg<'a>(args: &'a [Json], n: usize) -> &'a str {
    args.get(n).and_then(Json::as_str).unwrap_or_default()
}

fn num(args: &[Json], n: usize) -> i64 {
    args.get(n).and_then(Json::as_i64).unwrap_or_default()
}

fn opt_num(args: &[Json], n: usize) -> Option<u32> {
    args.get(n).and_then(Json::as_u64).map(|n| n as u32)
}

fn boolean(b: bool) -> String {
    if b { "true" } else { "false" }.into()
}

/// What `$wpdb` keeps after a statement, with the rows it answered.
fn db_state(wpdb: &Db, rows: &str) -> String {
    format!(
        "{{\"rows\":{rows},\"insert_id\":{},\"rows_affected\":{},\"num_rows\":{},\"last_error\":{},\"last_query\":{}}}",
        wpdb.insert_id,
        wpdb.rows_affected,
        wpdb.num_rows,
        json::string(&wpdb.last_error),
        json::string(&wpdb.last_query)
    )
}

/// Answers one `hyscribe_host()` call: JSON, or why it failed.
fn dispatch(name: &str, args: &str) -> Result<String, String> {
    let parsed: Json = serde_json::from_str(args).map_err(|e| e.to_string())?;
    let a: &[Json] = parsed.as_array().map(Vec::as_slice).unwrap_or_default();
    if REGISTRATIONS.contains(&name) {
        let mut added = ADDED.0.take();
        added.push((name.into(), args.into()));
        ADDED.0.set(added);
        if !REGISTERING.0.get() {
            return Ok("true".into());
        }
        return register(name, a).map(|()| "true".into()).map_err(why);
    }
    if WIZER.0.get() {
        return Err(format!("{name}() is not available while the plugin file loads at build time; call it from a hook"));
    }
    match name {
        "get_option" => Ok(match options::get(arg(a, 0)).map_err(why)? {
            Some(v) => format!("[{}]", to_json(&v)),
            None => "[]".into(),
        }),
        "update_option" => options::set(arg(a, 0), &value(&a[1]), a.get(2).and_then(Json::as_bool)).map(boolean).map_err(why),
        "add_option" => options::add(arg(a, 0), &value(&a[1]), a.get(2).and_then(Json::as_bool)).map(boolean).map_err(why),
        "delete_option" => options::delete(arg(a, 0)).map(boolean).map_err(why),
        "esc_html" => Ok(json::string(&fmt::esc_html(arg(a, 0)))),
        "esc_attr" => Ok(json::string(&fmt::esc_attr(arg(a, 0)))),
        "esc_url" => fmt::esc_url(arg(a, 0), None).map(|s| json::string(&s)).map_err(why),
        "wp_strip_all_tags" => fmt::wp_strip_all_tags(arg(a, 0), a.get(1).and_then(Json::as_bool).unwrap_or(false))
            .map(|s| json::string(&s))
            .map_err(why),
        "is" => {
            let rest: Vec<Value> = a.iter().skip(1).map(value).collect();
            context::is(arg(a, 0), &rest).map(boolean).map_err(why)
        }
        "current_user_can" => Ok(boolean(auth::can(arg(a, 0), &[]))),
        "get_current_user_id" => Ok(auth::current_user().to_string()),
        "wp_create_nonce" => Ok(json::string(&auth::create_nonce(arg(a, 0)))),
        "wp_verify_nonce" => Ok(auth::verify_nonce(arg(a, 0), arg(a, 1)).to_string()),
        "settings_fields" => admin::settings_fields(arg(a, 0))
            .map(|b| json::string(&String::from_utf8_lossy(&b)))
            .map_err(why),
        "sections" => {
            let pieces: Vec<String> = wit_admin::sections(arg(a, 0))
                .into_iter()
                .map(|piece| match piece {
                    wit_admin::Piece::Markup(m) => format!("{{\"m\":{}}}", json::string(&String::from_utf8_lossy(&m))),
                    wit_admin::Piece::Call((callback, arg)) => format!("{{\"c\":{callback},\"a\":{arg}}}"),
                })
                .collect();
            Ok(format!("[{}]", pieces.join(",")))
        }
        "time" => Ok(clock::time().map_err(why)?.to_string()),
        "db_prefix" => db::prefix().map(|s| json::string(&s)).map_err(why),
        "db_charset_collate" => db::charset_collate().map(|s| json::string(&s)).map_err(why),
        "dbDelta" => db::delta(arg(a, 0))
            .map(|done| format!("[{}]", done.iter().map(|s| json::string(s)).collect::<Vec<_>>().join(",")))
            .map_err(why),
        "db_drop" => db::drop(arg(a, 0)).map(|()| "true".into()).map_err(why),
        "db_query" => {
            // [query, values or null, mode]: mode "query" or "results".
            let query = match a.get(1).and_then(Json::as_array) {
                Some(values) => db::prepare(arg(a, 0), &values.iter().map(value).collect::<Vec<_>>()),
                None => arg(a, 0).into(),
            };
            let mut wpdb = Db::default();
            if arg(a, 2) == "query" {
                let n = wpdb.query(query);
                return Ok(db_state(&wpdb, &n.map_or_else(|| "false".into(), |n| n.to_string())));
            }
            let rows = match wpdb.get_results(query, Output::ArrayA) {
                Results::Rows(rows) => rows
                    .iter()
                    .map(|row| {
                        let fields: Vec<String> =
                            row.0.iter().map(|(column, field)| format!("{}:{}", json::string(column), bytes(field))).collect();
                        format!("{{{}}}", fields.join(","))
                    })
                    .collect::<Vec<_>>()
                    .join(","),
                _ => String::new(),
            };
            Ok(db_state(&wpdb, &format!("[{rows}]")))
        }
        "db_insert" => {
            // [table, [[column, value], ...], formats]
            let columns: Vec<(String, Value)> = a
                .get(1)
                .and_then(Json::as_array)
                .map(|pairs| {
                    pairs
                        .iter()
                        .filter_map(|p| Some((p.get(0)?.as_str()?.to_string(), value(p.get(1)?))))
                        .collect()
                })
                .unwrap_or_default();
            let data: Vec<(&str, Value)> = columns.iter().map(|(c, v)| (c.as_str(), v.clone())).collect();
            let formats: Vec<&str> =
                a.get(2).and_then(Json::as_array).map(|f| f.iter().filter_map(Json::as_str).collect()).unwrap_or_default();
            let mut wpdb = Db::default();
            let n = wpdb.insert(arg(a, 0), &data, &formats);
            Ok(db_state(&wpdb, &n.map_or_else(|| "false".into(), |n| n.to_string())))
        }
        _ => Err(format!("hyscribe_host: no call {name}")),
    }
}

/// Sends one registration to the host.
fn register(name: &str, a: &[Json]) -> Result<(), SdkError> {
    let index = |n| num(a, n) as u32;
    match name {
        "add_filter" => hooks::on_filter(arg(a, 0), index(1), num(a, 2) as i32, index(3)),
        "add_action" => hooks::on_action(arg(a, 0), index(1), num(a, 2) as i32, index(3)),
        "add_shortcode" => shortcodes::register(arg(a, 0), index(1)),
        "register_rest_route" => {
            let methods: Vec<&str> =
                a.get(2).and_then(Json::as_array).map(|m| m.iter().filter_map(Json::as_str).collect()).unwrap_or_default();
            rest::route(arg(a, 0), arg(a, 1), &methods, index(3), index(4), arg(a, 5))
        }
        "add_page" => {
            // [parent or null, page title, menu title, capability, slug, callback, icon, position or null]
            let position = a.get(7).and_then(Json::as_i64).map(|p| p as i32);
            match a.first().and_then(Json::as_str) {
                Some(parent) => admin::add_submenu_page(parent, arg(a, 1), arg(a, 2), arg(a, 3), arg(a, 4), index(5), position),
                None => admin::add_menu_page(arg(a, 1), arg(a, 2), arg(a, 3), arg(a, 4), index(5), arg(a, 6), position),
            }
        }
        "register_setting" => admin::register_setting(arg(a, 0), arg(a, 1), arg(a, 2), opt_num(a, 3)),
        "add_settings_section" => admin::add_settings_section(arg(a, 0), arg(a, 1), opt_num(a, 2), arg(a, 3)),
        _ => admin::add_settings_field(arg(a, 0), arg(a, 1), index(2), arg(a, 3), arg(a, 4), arg(a, 5)),
    }
}

fn boot() -> Result<(), String> {
    if BOOTED.0.get() {
        return Ok(());
    }
    let plugin = PLUGIN.trim_start().strip_prefix("<?php").unwrap_or(PLUGIN);
    let prelude = PRELUDE.trim_start().strip_prefix("<?php").unwrap_or(PRELUDE);
    let (mut err, mut err_len) = (core::ptr::null_mut(), 0usize);
    let code = unsafe {
        hs_boot(&HOST, prelude.as_ptr(), prelude.len(), plugin.as_ptr(), plugin.len(), &mut err, &mut err_len)
    };
    if code != 0 {
        let why = if err.is_null() {
            String::new()
        } else {
            let why = String::from_utf8_lossy(unsafe { core::slice::from_raw_parts(err, err_len) }).into_owned();
            unsafe { free(err) };
            why
        };
        return Err(format!("PHP did not start ({code}): {why}"));
    }
    BOOTED.0.set(true);
    Ok(())
}

/// Calls the PHP callback `index` (negative: a lifecycle hook) with `args`.
fn call(index: i32, args: &[Value]) -> Result<Value, String> {
    boot()?;
    let json = format!("[{}]", args.iter().map(to_json).collect::<Vec<_>>().join(","));
    let mut len = 0usize;
    let ptr = unsafe { hs_call(index, json.as_ptr(), json.len(), &mut len) };
    let answer = String::from_utf8_lossy(unsafe { core::slice::from_raw_parts(ptr, len) }).into_owned();
    unsafe { free(ptr) };
    let (kind, rest) = answer.split_at_checked(2).unwrap_or(("e:", "empty answer"));
    match kind {
        "n:" => Ok(Value::Null),
        "b:" => Ok(Value::Bool(rest == "1")),
        "i:" => rest.parse().map(Value::Int).map_err(|_| answer.clone()),
        "f:" => rest.parse().map(Value::Float).map_err(|_| answer.clone()),
        "s:" => Ok(Value::Text(rest.into())),
        "j:" => Ok(Value::Json(rest.into())),
        _ => Err(rest.into()),
    }
}

fn lifecycle(index: i32, args: &[Value]) -> Result<(), String> {
    call(index, args).map(drop)
}

struct PhpPlugin;

impl Plugin for PhpPlugin {
    fn init() -> Result<(), String> {
        if BOOTED.0.get() {
            // Pre-initialized: the plugin ran at build time; send its registrations now.
            let added = ADDED.0.take();
            let mut result = Ok(());
            for (name, args) in &added {
                let parsed: Json = serde_json::from_str(args).map_err(|e| e.to_string())?;
                let a = parsed.as_array().map(Vec::as_slice).unwrap_or_default();
                if let Err(e) = register(name, a) {
                    result = Err(format!("{name}: {}", why(e)));
                    break;
                }
            }
            ADDED.0.set(added);
            return result;
        }
        REGISTERING.0.set(true);
        let booted = boot();
        REGISTERING.0.set(false);
        booted
    }
    fn activate() -> Result<(), String> {
        lifecycle(-1, &[])
    }
    fn deactivate() -> Result<(), String> {
        lifecycle(-2, &[])
    }
    fn upgrade(previous: &str) -> Result<(), String> {
        lifecycle(-3, &[Value::Text(previous.into())])
    }
    fn uninstall() -> Result<(), String> {
        lifecycle(-4, &[])
    }
    fn invoke(callback: u32, args: Vec<Value>) -> Result<Value, String> {
        call(callback as i32, &args)
    }
}

/// The pre-initializer's entry: PHP booted and the plugin file run at build
/// time, so an instance starts from the snapshot.
#[unsafe(export_name = "wizer-initialize")]
extern "C" fn preinit() {
    wit_bindgen::rt::run_ctors_once();
    WIZER.0.set(true);
    if boot().is_err() {
        core::arch::wasm32::unreachable()
    }
    WIZER.0.set(false);
}

/// The component's exports, written out: `hyscribe_sdk::plugin!` would bring
/// its own allocator and panic handler, and PHP needs wasi-libc's malloc.
struct Exported;

impl hyscribe_sdk::bindings::exports::hyscribe::sdk::guest::Guest for Exported {
    fn init() -> Result<(), String> {
        PhpPlugin::init()
    }
    fn activate() -> Result<(), String> {
        PhpPlugin::activate()
    }
    fn deactivate() -> Result<(), String> {
        PhpPlugin::deactivate()
    }
    fn upgrade(previous: String) -> Result<(), String> {
        PhpPlugin::upgrade(&previous)
    }
    fn uninstall() -> Result<(), String> {
        PhpPlugin::uninstall()
    }
    fn invoke(
        callback: u32,
        args: Vec<hyscribe_sdk::bindings::hyscribe::sdk::types::Value>,
    ) -> Result<hyscribe_sdk::bindings::hyscribe::sdk::types::Value, String> {
        hyscribe_sdk::__invoke::<PhpPlugin>(callback, args)
    }
}

hyscribe_sdk::bindings::export!(Exported with_types_in hyscribe_sdk::bindings);
```

</details>

<details>
<summary>runtime/guest/c/glue.c</summary>

```c
// SPDX-License-Identifier: Apache-2.0 OR MIT
/* PHP's embed SAPI inside the extension: boots the interpreter once per
 * instance, gives PHP one function of the host, hyscribe_host( $call,
 * $json ), and calls the prelude's dispatcher for each callback. */
#include <stdlib.h>
#include <string.h>
#include <sapi/embed/php_embed.h>
#include <Zend/zend_API.h>
#include <Zend/zend_exceptions.h>

/* What the Rust guest gives the glue. */
typedef struct {
  char *(*call)(const char *name, size_t name_len, const char *json, size_t json_len, size_t *out_len);
  int64_t (*time)(void);
} hs_host;

static hs_host host;
static char *out; static size_t out_len, out_cap;

int64_t hs_glue_time(void) { return host.time ? host.time() : 0; }

static void out_append(const char *s, size_t n) {
  if (out_len + n > out_cap) {
    size_t cap = out_cap ? out_cap * 2 : 1024;
    while (cap < out_len + n) cap *= 2;
    out = realloc(out, cap); out_cap = cap;
  }
  memcpy(out + out_len, s, n); out_len += n;
}

static size_t hs_ub_write(const char *s, size_t n) { out_append(s, n); return n; }
static void hs_log(const char *msg, int type) { out_append(msg, strlen(msg)); out_append("\n", 1); }

ZEND_BEGIN_ARG_INFO_EX(arginfo_host, 0, 0, 2)
  ZEND_ARG_INFO(0, call) ZEND_ARG_INFO(0, json)
ZEND_END_ARG_INFO()

/* hyscribe_host( string $call, string $json ): string, the answer tagged
 * "o:<json>" or "e:<why>". */
PHP_FUNCTION(hyscribe_host) {
  char *name, *json; size_t name_len, json_len, len;
  ZEND_PARSE_PARAMETERS_START(2, 2) Z_PARAM_STRING(name, name_len) Z_PARAM_STRING(json, json_len) ZEND_PARSE_PARAMETERS_END();
  char *r = host.call(name, name_len, json, json_len, &len);
  RETVAL_STRINGL(r, len);
  free(r);
}

static const zend_function_entry hs_functions[] = {
  PHP_FE(hyscribe_host, arginfo_host)
  PHP_FE_END
};

static char *take_out(size_t *len) {
  char *r = malloc(out_len + 1);
  memcpy(r, out ? out : "", out_len); r[out_len] = 0;
  *len = out_len; out_len = 0;
  return r;
}

static int eval(const char *code, size_t len, const char *name) {
  int ok = zend_eval_stringl((char *)code, len, NULL, (char *)name) == SUCCESS && !EG(exception);
  if (EG(exception)) { zend_exception_error(EG(exception), E_WARNING); zend_clear_exception(); }
  return ok;
}

/* Boots PHP and runs the prelude and the plugin; 0 on success, else the
 * output so far in *err. */
int32_t hs_boot(const hs_host *h, const char *prelude, size_t prelude_len,
                const char *plugin, size_t plugin_len, char **err, size_t *err_len) {
  host = *h;
  php_embed_module.ub_write = hs_ub_write;
  php_embed_module.log_message = hs_log;
  php_embed_module.php_ini_ignore = 1;
  if (php_embed_init(0, NULL) != SUCCESS) { *err = take_out(err_len); return -1; }
  /* The embed SAPI does not register additional_functions; do it here. */
  if (zend_register_functions(NULL, hs_functions, NULL, MODULE_TEMPORARY) != SUCCESS) {
    out_append("could not register hyscribe_host", 32);
    *err = take_out(err_len); return -3;
  }
  if (!eval(prelude, prelude_len, "prelude.php") || !eval(plugin, plugin_len, "plugin.php")
      || !eval("__hyscribe_loaded();", 20, "prelude.php")) {
    *err = take_out(err_len); return -2;
  }
  out_len = 0;
  return 0;
}

/* Calls __hyscribe_dispatch( $index, $args_json ): its tagged answer. */
char *hs_call(int32_t index, const char *args, size_t args_len, size_t *len) {
  zval fn, params[2], ret;
  ZVAL_STRING(&fn, "__hyscribe_dispatch");
  ZVAL_LONG(&params[0], index);
  ZVAL_STRINGL(&params[1], args, args_len);
  ZVAL_UNDEF(&ret);
  out_len = 0;
  int ok = call_user_function(NULL, NULL, &fn, &ret, 2, params) == SUCCESS;
  zval_ptr_dtor(&fn); zval_ptr_dtor(&params[1]);
  if (EG(exception)) { zend_exception_error(EG(exception), E_WARNING); zend_clear_exception(); ok = 0; }
  if (!ok || Z_TYPE(ret) != IS_STRING) {
    zval_ptr_dtor(&ret);
    size_t n; char *o = take_out(&n);
    char *r = malloc(n + 32);
    memcpy(r, "e:dispatch failed: ", 19); memcpy(r + 19, o, n); free(o);
    *len = 19 + n; return r;
  }
  *len = Z_STRLEN(ret);
  char *r = malloc(*len + 1);
  memcpy(r, Z_STRVAL(ret), *len);
  zval_ptr_dtor(&ret);
  out_len = 0;
  return r;
}
```

</details>

<details>
<summary>runtime/guest/c/wasi_stubs.c</summary>

```c
// SPDX-License-Identifier: Apache-2.0 OR MIT
/* The WASI preview 1 functions wasi-libc imports, defined inside the module
 * so the component imports nothing from WASI (the host links no WASI).
 * No files, no sockets, no environment: output is dropped, every path is
 * refused, the clock is the host's time() through the SDK, and random_get
 * is a PRNG that is NOT cryptographically secure. */
#include <stdint.h>
#include <string.h>

#define ESUCCESS 0
#define EBADF 8
#define ENOSYS 52
#define ENOTCAPABLE 76
#define I32 int32_t
#define I64 int64_t
#define W(name) __imported_wasi_snapshot_preview1_##name

extern int64_t hs_glue_time(void);

I32 W(args_get)(I32 a, I32 b) { return ESUCCESS; }
I32 W(args_sizes_get)(I32 n, I32 size) { *(uint32_t *)n = 0; *(uint32_t *)size = 0; return ESUCCESS; }
I32 W(environ_get)(I32 a, I32 b) { return ESUCCESS; }
I32 W(environ_sizes_get)(I32 n, I32 size) { *(uint32_t *)n = 0; *(uint32_t *)size = 0; return ESUCCESS; }
I32 W(clock_res_get)(I32 id, I32 out) { *(uint64_t *)out = 1000; return ESUCCESS; }
static uint64_t mono = 1;
I32 W(clock_time_get)(I32 id, I64 precision, I32 out) {
  if (id == 0) { *(uint64_t *)out = (uint64_t)hs_glue_time() * 1000000000ull; }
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
  if (seed == 0x9E3779B97F4A7C15ull) seed ^= (uint64_t)hs_glue_time();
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

/* Zend's allocator advises the kernel about freed pages; there is none. */
int madvise(void *addr, unsigned long len, int advice) { return 0; }
```

</details>

<details>
<summary>runtime/preinit/Cargo.toml</summary>

```toml
# SPDX-License-Identifier: Apache-2.0 OR MIT
[package]
name = "preinit"
version = "0.1.0"
edition = "2024"
publish = false
[dependencies]
wasmtime-wizer = { version = "=50.0.4", features = ["wasmtime"] }
wasmtime = "=50.0.4"
anyhow = "1"
[workspace]
```

</details>

<details>
<summary>runtime/preinit/src/main.rs</summary>

```rust
// SPDX-License-Identifier: Apache-2.0 OR MIT
//! Pre-initializes the PHP extension's core module with wasmtime-wizer:
//! runs `wizer-initialize` (PHP boot and the plugin file) with every SDK
//! import a trap, and writes the snapshot. preinit <in.wasm> <out.wasm>
use std::future::Future;
use std::pin::pin;
use std::task::{Context, Poll, Waker};

use wasmtime::{Config, Engine, Linker, Store};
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

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let wasm = std::fs::read(&args[1])?;
    let mut config = Config::new();
    config.async_support(true);
    let engine = Engine::new(&config)?;
    let mut store = Store::new(&engine, ());
    let snapshot = block_on(Wizer::new().run(&mut store, &wasm, async |store, module| {
        let mut linker = Linker::new(store.engine());
        linker.define_unknown_imports_as_traps(module)?;
        linker.instantiate_async(store, module).await
    }))
    .map_err(|e| anyhow::anyhow!("{e:?}"))?;
    std::fs::write(&args[2], snapshot)?;
    Ok(())
}
```

</details>

<details>
<summary>runtime/NOTICE</summary>

```text

Third-party notices

This package's extension.wasm links the HyScribe PHP runtime with PHP 8.2.6 compiled to WebAssembly. Its parts and their licences:

- The HyScribe PHP runtime (the glue in C and Rust, the PHP prelude) and hyscribe-sdk: Apache-2.0 OR MIT.
- PHP 8.2.6 (https://www.php.net/), Copyright (c) The PHP Group, and the Zend Engine, Copyright (c) Zend Technologies Ltd. PHP 8.2.6 was released under the PHP License 3.01 and the Zend Engine License 2.00, whose texts follow. The PHP Group's licence page (https://www.php.net/license/) lets any earlier version of PHP be used under the PHP License version 4, which is the BSD 3-Clause License, at the licensee's option; this package uses PHP under version 4:

  Copyright (c) The PHP Group. Copyright (c) Zend Technologies Ltd.

  Redistribution and use in source and binary forms, with or without modification, are permitted provided that the following conditions are met:
  1. Redistributions of source code must retain the above copyright notice, this list of conditions and the following disclaimer.
  2. Redistributions in binary form must reproduce the above copyright notice, this list of conditions and the following disclaimer in the documentation and/or other materials provided with the distribution.
  3. Neither the name of the copyright holder nor the names of its contributors may be used to endorse or promote products derived from this software without specific prior written permission.

  THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS" AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT HOLDER OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.

- The WASI patches of VMware Wasm Labs' WebAssembly Language Runtimes (php/8.2.6+20230714-11be424, https://github.com/vmware-labs/webassembly-language-runtimes): Apache-2.0.
- libmbfl, by Shigeru Kanemoto and others, bundled in PHP's ext/mbstring: GNU Lesser General Public License version 2.1, whose full text follows. The library is linked statically. Its complete source is PHP 8.2.6's ext/mbstring/libmbfl (https://github.com/php/php-src/tree/php-8.2.6/ext/mbstring/libmbfl). Everything else needed to relink this component with a modified libmbfl is public: the runtime's source and its build script (the HyScribe PHP plugin guide, docs/extensions/php/plugins.md in https://github.com/hyscaler/HyScribe) and this plugin's plugin.php, which the component holds as text.
- timelib (PHP's ext/date/lib), Copyright (c) 2015-2021 Derick Rethans and (c) 2017-2019,2021 MongoDB, Inc.: MIT, text follows.
- PCRE2 (PHP's ext/pcre/pcre2lib), Copyright (c) 1997-2022 University of Cambridge and others: BSD 3-Clause, under the BSD terms above with University of Cambridge as the copyright holder.
- wasi-libc (wasi-sdk 20): Apache-2.0 WITH LLVM-exception, Apache-2.0 or MIT, with musl libc parts under MIT, Copyright (c) 2005-2020 Rich Felker and others. LLVM's compiler-rt builtins: Apache-2.0 WITH LLVM-exception.
```

</details>
