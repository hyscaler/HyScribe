# Writing a HyScribe plugin in Rust

New to HyScribe? [Your first plugin](first-plugin.md) is shorter.

This guide builds one complete plugin, `hyscribe-hello`, from an empty folder to an installed, activated and tested extension. It has a content filter, a shortcode, a settings page, REST routes and a small table of its own. Every code sample here is from that plugin, and every step was run: the plugin was built for `wasm32-wasip2`, packaged, installed into a HyScribe built from this repository over the default install fixture, activated, and each feature was checked over HTTP. The full source is in the [appendix](#appendix-the-full-source-of-hyscribe-hello).

You should know how WordPress plugins work and a little Rust. The SDK keeps WordPress's function names and argument order, so most calls will look familiar. Other guides are listed in [Writing extensions](../README.md); a theme is written the same way with the SDK's `theme` feature, see [Writing a theme in Rust](themes.md).

## 1. Prerequisites

- A recent stable Rust toolchain. HyScribe itself builds with Rust 1.99, and the example uses edition 2024
- The WebAssembly target: `rustup target add wasm32-wasip2`
- `zip`, to package the `.hyx`
- A HyScribe to try the plugin on: a [release archive](https://github.com/hyscaler/HyScribe/releases), or a checkout built with `cargo build --release -p hyscribe`. Its default install needs a MariaDB or MySQL database, see [docs/operators/install.md](../../operators/install.md)
- A checkout of this repository beside your plugin, because `hyscribe-sdk` is not on crates.io yet. The crate is Apache-2.0 OR MIT, so a plugin of any license can depend on it

## 2. Create the crate

```
hyscribe-hello/
  Cargo.toml
  hyscribe.ext.toml        the manifest
  LICENSE
  build.sh                 builds and packages the .hyx
  public/css/hello.css     files served from the package
  src/lib.rs
  src/tests.rs
```

`Cargo.toml`:

```toml
[package]
name = "hyscribe-plugin-hello"
version = "0.1.0"
edition = "2024"
license = "AGPL-3.0-or-later"
publish = false

[lib]
# cdylib is the component; rlib lets `cargo test` build the same code natively.
crate-type = ["cdylib", "rlib"]

[dependencies]
# Until the SDK is published, a path to a HyScribe checkout.
hyscribe-sdk = { path = "../src/crates/hyscribe-sdk" }
serde_json = { version = "1", default-features = false, features = ["alloc"] }

[profile.release]
opt-level = "s"
lto = true
codegen-units = 1
panic = "abort"
strip = true

# Keeps this crate out of any workspace above it.
[workspace]
```

- `crate-type = ["cdylib", "rlib"]`: the `cdylib` is the WebAssembly component, the `rlib` lets `cargo test` build the same code natively against the SDK's test host (section 10)
- `panic = "abort"`, `lto` and `opt-level = "s"` keep the component small; the example comes to about 160 KiB
- The empty `[workspace]` table keeps the crate out of any workspace above it, as the SDK's own test extension does

The smallest plugin that loads is a type that implements `Plugin` and an export macro. The top of `src/lib.rs` is the same shape as the test extension in `crates/hyscribe-ext/guest`:

```rust
#![cfg_attr(target_arch = "wasm32", no_std)]

extern crate alloc;

hyscribe_sdk::callbacks! {
    pub enum Callback {
        Content => content,
        // one variant for every function the host may call back
    }
}

pub struct Hello;

impl Plugin for Hello {
    fn init() -> Result<(), String> { /* register hooks, shortcodes, routes, pages */ Ok(()) }
    fn activate() -> Result<(), String> { Ok(()) }
    fn deactivate() -> Result<(), String> { Ok(()) }
    fn invoke(callback: u32, args: Vec<Value>) -> Result<Value, String> {
        Callback::invoke(callback, args)
    }
}

/// The component's exports, written by the SDK for wasm32 only.
#[cfg(target_arch = "wasm32")]
#[allow(unsafe_code)]
mod component {
    hyscribe_sdk::plugin!(super::Hello);
}
```

- On `wasm32` the crate is `no_std`: `plugin!` supplies the allocator and panic handler, so the component imports nothing from WASI and only the SDK's interfaces
- `callbacks!` numbers your callbacks at compile time. A fresh instance serves every request and never runs `init` again, so the host calls a callback by its number, not by a pointer
- `init` runs once, when the package loads, and is the only place to register things. It never runs per request
- `plugin!` is behind `cfg(target_arch = "wasm32")` so the native test build does not export anything

The remaining optional exports are `upgrade(previous)` and `uninstall()` (section 8).

## 3. The manifest

`hyscribe.ext.toml` sits at the top of the package. The host reads it strictly: every table and key must be known, so a key the format does not have refuses the package.

```toml
[extension]
kind = "plugin"
id = "hyscribe-hello"
version = "0.1.0"
sdk = "0.10"
replaces = "hyscribe-hello/hyscribe-hello.php"
replaces_versions = ">=0.1"
compatibility = "full"
license = "AGPL-3.0-or-later"
name = "HyScribe Hello"
description = "A small example plugin: a content filter, a shortcode, a settings page, a REST route and a table."
author = "Example Author"
author_uri = "https://example.com/"
plugin_uri = "https://example.com/hyscribe-hello/"

[capabilities]
options = ["hello_greeting"]

[hooks]
actions = ["wp_head", "wp_enqueue_scripts"]
filters = ["the_content"]
shortcodes = ["hello"]

[rest]
namespaces = ["hello/v1"]

[database]
own = ["hello_log"]
```

### `[extension]`

| Key | Meaning |
| --- | --- |
| `kind` | `plugin` (or `theme`) |
| `id` | Lowercase letters, digits, `-` and `_`, at most 100. It is the install folder, `plugins/<id>/`, and the id the registry and `hyscribe plugin delete` use. Ports are named `hyscribe-<function>`; pick a name of your own that does not clash with a real WordPress plugin slug you are not replacing |
| `version` | Your plugin's version. Installing a new version over an active one is an update |
| `sdk` | The SDK version the component was built against, `0.10` here, the `hyscribe-sdk` crate's version. A component's imports must be of that version. The host links 0.1 to 0.10 |
| `replaces` | Required for a plugin: the PHP plugin file `active_plugins` will name, as `<folder>/<file>.php`, both slugs. Activation writes it, so PHP WordPress sees a plugin of that name as active if the site switches back. For a new plugin, use `<id>/<id>.php` |
| `replaces_versions` | The versions of the original it stands in for. `>=0.1` for a new plugin |
| `compatibility` | `full` or `partial` |
| `license` | Your license. A port of a WordPress plugin must be GPL compatible |
| `name`, `description`, `author`, `author_uri`, `plugin_uri` | What the Plugins screen shows, as a PHP plugin's header would |

There is no `requires_hyscribe` key in a manifest: the registry records the oldest HyScribe an SDK version needs, and `sdk` is what you set. The package is refused if you add one.

### Grants

Nothing is allowed unless the manifest names it, and every SDK call is checked on every call. The administrator approves or refuses each permission on the plugin's Permissions screen. One that is refused or not decided yet, as a new one after an update, is withheld and the rest of the plugin runs.

| Table and key | What it allows |
| --- | --- |
| `[capabilities] options` | Option names it may read and write with `options::*` and `register_setting`. [Some options](../permissions.md#options), such as `blogname` and `home`, are read without a grant |
| `[capabilities] post_types`, `mail`, `filesystem`, `hash_schemes` | Post types it registers and writes, `mail::send`, upload folders of its own mail may attach files from, and its own `wp_hash()` schemes |
| `[hooks] actions`, `filters`, `shortcodes` | The hooks it may add callbacks to and the shortcodes it may register. Adding a hook the manifest does not list refuses the whole component at load |
| `[hooks] sensitive` | Security sensitive hooks (logins, passwords, mail, uploads, what a user may do; [Hooks](../../EXTENSIONS.md) lists them), a grant of their own, shown apart |
| `[rest] namespaces` | The REST namespaces it may register routes in, never core's (`wp/v2` and the rest) |
| `[meta] keys`, `read` | Meta keys it may write and read, a name or a prefix ending in `*` |
| `[taxonomies] read`, `write` | Taxonomies whose terms it reads, and ones it registers |
| `[transients]`, `[roles]` | Transient names, and roles and capabilities of its own |
| `[http] hosts` | Hosts its outbound requests and their redirects may reach |
| `[request]` | `client` for the visitor's address, user agent and referer, `cookies` for cookies it reads |
| `[options] read` | Options it only reads |
| `[users]` | Personal data about users, their accounts, sessions and capabilities, a key for each |
| `[database] own`, `read`, `write`, `personal` | Tables it creates and drops (without the prefix), tables it only reads, tables it reads and writes, and whether it may read commenters' personal data |
| `[limits]` | More time or memory than the defaults, up to the ceiling (section 13) |

Ask for the least that works. The example needs one option, three hooks, one shortcode, one REST namespace and one own table. The table shows the common keys. Every key is in [docs/EXTENSIONS.md](../../EXTENSIONS.md#manifest), and [permissions.md](../permissions.md) says which one each call needs.

## 4. Hooks

`hooks::on_filter` is `add_filter` and `hooks::on_action` is `add_action`, called in `init` with the hook name, the callback, the priority and the number of accepted arguments:

```rust
hooks::on_filter("the_content", Callback::Content, 20, 1)?;
hooks::on_action("wp_head", Callback::Head, 10, 0)?;
hooks::on_action("wp_enqueue_scripts", Callback::Enqueue, 10, 0)?;
```

A callback is `fn(Vec<Value>) -> Result<Value, String>`. A `Value` is a PHP value: `Null`, `Bool`, `Int`, `Float`, `Text` or `Json` for arrays and objects.

A filter gets the value as its first argument and answers the new value:

```rust
fn content(args: Vec<Value>) -> Answer {
    let html = match args.first() {
        Some(Value::Text(html)) => html.clone(),
        _ => return Ok(Value::Null),
    };
    if !context::is_singular(&[]).map_err(why)? {
        return Ok(Value::Text(html));
    }
    Ok(Value::Text(html + &note(&greeting())))
}
```

- `context::is_singular(&[])` is `is_singular()` on the page being rendered; the rest of the conditional tags are in `context` too
- An action that prints (`wp_head`, `wp_footer`, `wp_body_open`) prints the string its callback answers, where it runs. `head` answers `<meta name="hello-plugin" content="0.1.0">`
- A callback that answers `Err` is logged and the value stays as it was (section 13)
- `hooks::remove`, `hooks::fire` and `hooks::filter` are `remove_filter`, `do_action` and `apply_filters`. Removing core's own callbacks is `hooks::remove_core`

Escape what you add. `note` runs the saved text through `format::esc_html`, the SDK's `esc_html()`:

```rust
pub fn note(greeting: &str) -> String {
    format!("<p class=\"hello-note\">{}</p>", fmt::esc_html(greeting))
}
```

### Page context on `template_redirect`

The page context answers on `template_redirect` as well, before any template renders, and in a REST request, over the request's main query as PHP answers there. On `template_redirect` the conditional tags (`is_embed()`, `is_singular()`, `is_404()` and the rest), the request URI, the locale and `is_user_logged_in()` are what PHP's are at that point, `get_the_ID()` is the main query's first post and `in_the_loop()` is false. In a REST request, which PHP serves before its main query runs, the conditional tags are false and `get_the_ID()` is the post being prepared. What is enqueued on `template_redirect` prints on the page that follows; nothing prints there itself, and a database read that fails there fails its call, not the request. The hook goes in the manifest's `[hooks] actions`. A maintenance page for visitors, leaving embeds and logged in users alone, answers through `rewrite::respond`:

```rust
hooks::on_action("template_redirect", Callback::Maintenance, 1, 0)?;

fn maintenance(_args: Vec<Value>) -> Answer {
    if context::is_embed().map_err(why)? || context::is_user_logged_in().map_err(why)? {
        return Ok(Value::Null);
    }
    let uri = context::request_uri().map_err(why)?;
    let body = format!("<h1>Back soon</h1><p>{}</p>", fmt::esc_html(&uri));
    rewrite::respond(503, &[], body.as_bytes()).map_err(why)?;
    Ok(Value::Null)
}
```

`rewrite` is imported from `hyscribe_sdk` beside `context`. `request_uri()` is `wp_unslash( $_SERVER['REQUEST_URI'] )`, and `context::get_locale()` and `context::home_url()` answer there too.

## 5. A shortcode

`shortcodes::register` is `add_shortcode`. The tag must be in the manifest's `[hooks] shortcodes`. The callback gets the attributes as JSON, the enclosed content and the tag:

```rust
shortcodes::register("hello", Callback::Shortcode)?;

fn shortcode(args: Vec<Value>) -> Answer {
    let name = match args.first() {
        Some(Value::Json(atts)) => name_of(atts),
        _ => None,
    };
    let name = name.unwrap_or_else(|| "World".to_string());
    Ok(Value::Text(format!("<span class=\"hello-shortcode\">Hello, {}!</span>", fmt::esc_html(&name))))
}

pub fn name_of(atts: &str) -> Option<String> {
    let parsed: serde_json::Value = serde_json::from_str(atts).ok()?;
    parsed.get("name")?.as_str().map(ToString::to_string)
}
```

`serde_json` with `default-features = false` and the `alloc` feature works under `no_std`. A post containing `[hello name="Ada <b>"]` and `[hello]` renders:

```html
<span class="hello-shortcode">Hello, Ada &lt;b&gt;!</span>
<span class="hello-shortcode">Hello, World!</span>
```

## 6. Options and a settings page

Options are `options::get`, `set`, `add` and `delete`, for names in `[capabilities] options`. `get` answers `Ok(None)` for an option that does not exist:

```rust
pub fn greeting() -> String {
    match options::get(OPTION) {
        Ok(Some(Value::Text(text))) if !text.is_empty() => text,
        _ => DEFAULT_GREETING.to_string(),
    }
}
```

The settings API is registered in `init` with WordPress's names:

```rust
admin::add_options_page("HyScribe Hello", "HyScribe Hello", "manage_options", PAGE, Callback::SettingsPage)?;
admin::register_setting(GROUP, OPTION, "{\"type\":\"string\"}", Some(Callback::Sanitize.into()))?;
admin::add_settings_section("hello_main", "Greeting", Some(Callback::Section.into()), PAGE)?;
admin::add_settings_field(OPTION, "Greeting", Callback::Field, PAGE, "hello_main", "{\"label_for\":\"hello_greeting\"}")?;
```

- `add_options_page` and its kin (`add_management_page`, `add_theme_page` and the rest) put a page under a core menu; `add_menu_page` and `add_submenu_page` make top level pages of your own. hs-admin shows it where PHP would, here at `/hs-admin/options-general?page=hyscribe-hello`, and checks the capability before your callback runs
- The `register_setting` group is your own, never one of core's, and the option must be in the manifest's `options`. Its sanitize callback is a filter on `sanitize_option_{$option}`
- The page callback answers the markup. `admin::settings_fields` and `admin::do_settings_sections::<Plugin>` give the host's markup for the hidden fields and the sections, and run your section and field callbacks:

```rust
fn settings_page(_: Vec<Value>) -> Answer {
    let mut page = String::from("<div class=\"wrap\"><h1>HyScribe Hello</h1><form method=\"post\" action=\"options.php\">");
    let bytes = |result: Result<Vec<u8>, SdkError>| result.map(|b| String::from_utf8_lossy(&b).into_owned());
    page += &bytes(admin::settings_fields(GROUP)).map_err(why)?;
    page += &String::from_utf8_lossy(&admin::do_settings_sections::<Hello>(PAGE));
    page += admin::SUBMIT_BUTTON;
    page += "</form></div>";
    Ok(Value::Text(page))
}

fn field(_: Vec<Value>) -> Answer {
    let value = fmt::esc_attr(&greeting());
    Ok(Value::Text(format!(
        "<input type=\"text\" class=\"regular-text\" id=\"hello_greeting\" name=\"hello_greeting\" value=\"{value}\">"
    )))
}
```

The markup of the host's pieces is the host's; the markup your callbacks print is yours to escape, as in PHP.

Saving: the form posts to `options.php`, which saves the group as PHP saves a `register_setting()` group: the group's capability and nonce are checked, only the group's registered options are written, each through `sanitize_option()` and then the extension's sanitize callback, and the page comes back with its notice. An option the manifest does not grant is never saved. This needs a HyScribe since v0.2.6; on v0.2.5 the save answers "not in the allowed options list", so the example also has a REST route that saves the option (section 7).

### Options in `init`

`options::get` also answers in `init`, so a plugin can register something that depends on an option, such as a post type whose name is stored. The host keeps what `init` read and loads the package again once one of those options changes, so the registration follows the option without a restart. The option must be granted like any other. Where a package loads on no site, as at install, the read answers `Ok(None)`. Keep what `init` does with the answer deterministic: the same option values give the same registrations.

### Cron

`cron::schedule`, `cron::unschedule` and `cron::next` are `wp_schedule_event()` (or `wp_schedule_single_event()` when the recurrence is `None`), `wp_clear_scheduled_hook()` and `wp_next_scheduled()`. They write and read WordPress's `cron` option as PHP does, so switching back to PHP finds the same events. The hook must be in the manifest's `[hooks] actions` and must not be a core hook; the service's cron then fires each due event of that hook to your callback, in an action with no user, with the event's arguments, and counts it against your limits. A recurrence is one `wp_get_schedules()` knows (`hourly`, `twicedaily`, `daily`, `weekly` and any a plugin adds), a timestamp is in seconds, and a duplicate single event is left out without an error, as in PHP.

```rust
// init
hooks::on_action("hello_prune", Callback::Prune, 10, 0)?;

fn activate() -> Result<(), String> {
    if cron::next("hello_prune", &[]).is_none() {
        let now = clock::time().map_err(why)?;
        cron::schedule(now + 3600, Some("daily"), "hello_prune", &[]).map_err(why)?;
    }
    Ok(())
}

fn deactivate() -> Result<(), String> {
    cron::unschedule("hello_prune", &[]).map(drop).map_err(why)
}
```

`unschedule` answers the number of events removed. The native test host records the events a test schedules, in `events` of the state `Host::state` hands out, so this code is tested with plain `cargo test`.

## 7. A REST route

`rest::route` is `register_rest_route`, in a namespace the manifest grants. The permission callback is required and runs first; the callback runs only when it answers `true`:

```rust
let ns = "hello/v1";
rest::route(ns, "/greeting", &["GET"], Callback::Greeting, Callback::Open, "{}")?;
let args = "{\"greeting\":{\"type\":\"string\",\"required\":true}}";
rest::route(ns, "/greeting", &["POST"], Callback::GreetingSet, Callback::CanManage, args)?;
rest::route(ns, "/log", &["GET"], Callback::LogList, Callback::CanManage, "{}")?;
let args = "{\"message\":{\"type\":\"string\",\"required\":true}}";
rest::route(ns, "/log", &["POST"], Callback::LogAdd, Callback::CanManage, args)
```

- The path is a regex as in WordPress. The last argument is each argument's schema as JSON: `required`, `default`, `type`, `enum`, `minimum` and so on, checked before your callback is called, with WordPress's error shapes (`rest_missing_callback_param`, `rest_invalid_param`)
- Core's cookie and `wp_rest` nonce check, `rest_pre_dispatch`, `_fields`, `_envelope` and the CORS headers are done for you
- A callback is given the request as JSON: `method`, `route`, `params` (as `get_params()` gives them), `content_type` and `body`
- A permission callback is a normal callback. `Open` answers `Ok(Value::Bool(true))`, `CanManage` is `auth::can("manage_options", &[])`, which answers for the REST API's user
- Answer with `rest::response(status, headers, data_json)` for `new WP_REST_Response`, and `rest::error(code, message, status)` for `new WP_Error`. `json::string` and `json::object` build JSON without a dependency

```rust
fn greeting_route(_: Vec<Value>) -> Answer {
    let data = json::object(&[("greeting", &json::string(&greeting()))]);
    Ok(rest::response(200, &[], &data))
}
```

On a site with plain permalinks, call it as `/index.php?rest_route=/hello/v1/greeting`.

## 8. Own tables, statements and the lifecycle

An extension keeps its own tables through `$wpdb`'s API, checked on the host against `[database]` (ADR 0025). The manifest says `own = ["hello_log"]`, the table name without the prefix. You create it in `activate` (and `upgrade`) with `db::delta`, the port of `dbDelta()`, which takes `CREATE TABLE` statements written as `dbDelta()` expects, each field on a line of its own and two spaces after `PRIMARY KEY`:

```rust
fn create_table() -> Result<(), SdkError> {
    let table = db::table(TABLE)?;
    let collate = db::charset_collate()?;
    db::delta(&format!(
        "CREATE TABLE {table} (\n  id bigint(20) unsigned NOT NULL AUTO_INCREMENT,\n  \
         created datetime NOT NULL DEFAULT '0000-00-00 00:00:00',\n  \
         message varchar(200) NOT NULL DEFAULT '',\n  PRIMARY KEY  (id)\n) {collate};"
    ))
    .map(drop)
}
```

Statements go through a `db::Db`, the `$wpdb` object, with `insert`, `update`, `delete`, `replace`, `query`, `get_results`, `get_row`, `get_var` and `get_col`. `db::prepare` is `$wpdb->prepare()`: the query and its values stay apart, so a value never becomes SQL text.

```rust
fn log_list(_: Vec<Value>) -> Answer {
    let table = db::table(TABLE).map_err(why)?;
    let mut wpdb = Db::default();
    let query = db::prepare(&format!("SELECT id, created, message FROM {table} ORDER BY id DESC LIMIT %d"), &[Value::Int(10)]);
    let Results::Rows(rows) = wpdb.get_results(query, Output::ArrayA) else {
        return Err(wpdb.last_error);
    };
    // each row: row.text("id"), row.text("created"), row.text("message")
}

// in log_add:
let row = [("created", now), ("message", Value::Text(message))];
match wpdb.insert(&table, &row, &["%s", "%s"]) {
    Some(_) => Ok(rest::response(201, &[], &format!("{{\"id\":{}}}", wpdb.insert_id))),
    None => Err(wpdb.last_error),
}
```

Rules worth knowing: a statement that names a table or column outside the manifest is refused with `last_error` set; `db::delta` runs only in `activate`, `upgrade` and `uninstall`; `db::drop` only in `uninstall`. The cap on rows and bytes a statement may answer is in `[limits]`.

### The lifecycle

| Export | When it runs | What the example does |
| --- | --- | --- |
| `init` | Each time the package loads, once | Registers everything |
| `activate` | Where PHP fires `activate_{$plugin}` | Creates the table with `dbDelta()` |
| `deactivate` | Where PHP fires `deactivate_{$plugin}` | Nothing. Deactivation keeps tables and options |
| `upgrade(previous)` | The first request a new version of an active plugin serves | Runs `dbDelta()` again |
| `uninstall` | Before `hyscribe plugin delete` removes the files | Deletes the option and drops the table |

```rust
fn uninstall() -> Result<(), String> {
    options::delete(OPTION).map_err(why)?;
    db::drop(TABLE).map_err(why)
}
```

`hyscribe plugin delete hyscribe-hello --keep-data` skips `uninstall`. An activation whose export fails leaves the plugin inactive.

## 9. Scripts and styles

`assets::register` is `wp_register_script` and `wp_register_style`, `assets::enqueue` is `wp_enqueue_*`, and `add_inline`, `add_data`, `localize` and `set_script_translations` are the rest. Register in a `wp_enqueue_scripts` callback, as in PHP:

```rust
fn enqueue(_: Vec<Value>) -> Answer {
    let style = Asset {
        kind: AssetKind::Style,
        handle: "hello-style".into(),
        src: "css/hello.css".into(),
        deps: Vec::new(),
        version: Some("0.1.0".into()),
        placement: "all".into(),
    };
    assets::register(&style).map_err(why)?;
    assets::enqueue(AssetKind::Style, "hello-style").map_err(why)?;
    assets::add_inline(AssetKind::Style, "hello-style", INLINE_CSS, false).map_err(why)?;
    Ok(Value::Null)
}
```

- `src` is a file of the package's `public/` folder. The tag's URL is `/wp-content/plugins/<id>/css/hello.css?ver=0.1.0`, under the plugin's own id
- `placement` is the style's media, or for a script `"true"` for the footer and `"false"` or empty for the head; the call refuses a script with any other placement
- `add_inline` printed `<style id="hello-style-inline-css">` with the rule after the link tag

Admin pages enqueue on `admin_enqueue_scripts`, which needs to be in the manifest's actions.

## 10. Testing

Built natively, the SDK's functions answer from an in-memory site instead of the host, so your own Rust code is tested with plain `cargo test` and no WebAssembly. `hyscribe_sdk::test::Host::<Hello>` gives the thread a fresh site. Its `State` is filled and read by the test: options, meta, posts, conditional tags, what the code registered, enqueued, scheduled or sent. `Host::init` runs your `init` as the host does, with registrations allowed only there. `Host::filter` and `Host::action` fire a hook as core does.

```rust
fn host() -> Host<Hello> {
    let host = Host::<Hello>::new();
    host.init().expect("init");
    host
}

#[test]
fn the_content_gains_the_note_on_a_single_post_only() {
    let host = host();
    host.state(|s| s.options.insert(OPTION.into(), Value::Text("Hi & bye".into())));
    let post = || host.filter("the_content", Value::Text("<p>x</p>".into()), &[]);
    assert_eq!(post(), Value::Text("<p>x</p>".into()));
    host.state(|s| s.conditionals.insert("is_singular".into()));
    assert_eq!(post(), Value::Text("<p>x</p><p class=\"hello-note\">Hi &amp; bye</p>".into()));
}

#[test]
fn the_shortcode_escapes_its_attribute() {
    let host = host();
    let tag = host.state(|s| s.shortcodes[0].1);
    let out = Hello::invoke(tag, vec![Value::Json("{\"name\":\"<i>\"}".into())]).expect("shortcode");
    assert_eq!(out, Value::Text("<span class=\"hello-shortcode\">Hello, &lt;i&gt;!</span>".into()));
}

#[test]
fn the_head_action_prints_its_meta_tag() {
    let host = host();
    assert!(host.action("wp_head", &[]).contains("hello-plugin"));
}
```

- Conditional tags are on when named in `State::conditionals` (`is_singular`, `is_home`, and the rest)
- `State::routes`, `shortcodes`, `assets`, `enqueued` and `hooks()` show what `init` registered, and `Hello::invoke(number, args)` calls a callback directly
- `State::fails` names calls that answer `SdkError::Failed`, to test error paths
- The test host checks behavior, not grants: a hook missing from the manifest passes here and is refused on load (section 15). The example's `every_hook_is_in_the_manifest` reads `hyscribe.ext.toml` against the hooks `init` added, which catches that in `cargo test`
- The test host does not run SQL. It keeps each statement and each `dbDelta()` call in `State::statements` and `State::deltas`, and answers what a test queues in `State::answers`. `activation_asks_dbdelta_for_the_table` in the example checks the `CREATE TABLE` text; exercise the queries against a real site, as in section 12

```
cd hyscribe-hello && cargo test
test result: ok. 16 passed; 0 failed
```

HyScribe's own ports hold 100% line coverage and no surviving mutants (`cargo llvm-cov`, `cargo mutants`) over this test host; see [docs/TESTING.md](../../TESTING.md).

## 11. Build and package

`build.sh` in the example builds the component and zips it. A `.hyx` is a zip with the manifest, the component and the files at the top, nothing else:

```
hyscribe.ext.toml      the manifest
extension.wasm         the component
LICENSE
NOTICE                 notices of what the component bundles (optional)
public/                css, js and images (optional)
languages/  blocks/  templates/    (optional)
```

```sh
#!/bin/sh
# Builds hyscribe-hello and packages it as hyscribe-hello-<version>.hyx.
#   ./build.sh [out folder]    (the current folder by default)
# Needs: rustup target add wasm32-wasip2, and zip.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
out=${1:-$PWD}
id=hyscribe-hello
version=$(sed -n 's/^version = "\(.*\)"/\1/p' "$here/hyscribe.ext.toml" | head -n 1)
target=${CARGO_TARGET_DIR:-$here/target}

# A clean environment, so the caller's flags and wrappers are not the component's.
env -i PATH="$PATH" HOME="$HOME" TMPDIR="${TMPDIR:-/tmp}" \
  ${RUSTUP_HOME:+RUSTUP_HOME="$RUSTUP_HOME"} ${CARGO_HOME:+CARGO_HOME="$CARGO_HOME"} \
  cargo build --quiet --release --locked --target wasm32-wasip2 \
  --manifest-path "$here/Cargo.toml" --target-dir "$target" >&2

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cp "$here/hyscribe.ext.toml" "$work/"
cp "$target/wasm32-wasip2/release/hyscribe_plugin_hello.wasm" "$work/extension.wasm"
cp "$here/LICENSE" "$work/LICENSE"
cp -r "$here/public" "$work/public"

mkdir -p "$out"
hyx="$(cd "$out" && pwd)/$id-$version.hyx"
rm -f "$hyx"
# No folder entries and no extra attributes: only the files.
(cd "$work" && zip -q -X -D -r "$hyx" hyscribe.ext.toml extension.wasm LICENSE public)
echo "$hyx"
sha256sum "$hyx" >&2
```

- The component is built in a clean environment (`env -i`), so the caller's flags, wrappers and coverage instrumentation are not the component's
- `zip -X -D` leaves no folder entries and no extra attributes. The format allows stored or deflate entries only: no encryption, no zip64, no symbolic links, UTF-8 names without `..`, absolute paths or backslashes, at most 10,000 entries, 256 MiB in all, 64 MiB for one entry and a compression ratio of at most 100 to 1
- The file name is `<id>-<version>.hyx`
- Run it with `./build.sh out`. It prints the package's path and, on stderr, its SHA-256:

```
$ ./build.sh out
out/hyscribe-hello-0.1.0.hyx
08757a73cee0a35545f32e9f54ebb0bf64064cd9e5cb22fe8b56ef73595d2941  out/hyscribe-hello-0.1.0.hyx
$ unzip -l out/hyscribe-hello-0.1.0.hyx
  hyscribe.ext.toml
  extension.wasm
  LICENSE
  public/css/hello.css
```

The SHA-256 is what a signature binds (section 12) and what `origin.txt` records after an install. It changes with every build, since the zip records file times.

## 12. Install and activate

HyScribe needs a `.env` in its folder with the database and, for a login to work on a database that has no `wp-config.php` beside it, the eight keys and salts. A minimal one for a trial against the fixture database:

```
DB_HOST=127.0.0.1
DB_PORT=33191
DB_NAME=wordpress
DB_USER=wordpress
DB_PASSWORD=reference-only
PORT=18391
MODE=primary
WP_HOME=http://127.0.0.1:18391
WP_SITEURL=http://127.0.0.1:18391
AUTH_KEY=...          the eight keys and salts, each 64 random characters
```

`openssl rand -hex 32` makes one. A site set up through the wizard has all of this already.

### Install from the command line

```
$ ./hyscribe plugin install --unsigned out/hyscribe-hello-0.1.0.hyx
Installed HyScribe Hello 0.1.0 into plugins/hyscribe-hello/, standing in for hyscribe-hello/hyscribe-hello.php, unsigned (no signature out/hyscribe-hello-0.1.0.hyx.minisig beside it).
It asks for:
  hooks: Hooks, its actions, filters and shortcodes
  ...
Decide its permissions with `hyscribe plugin grants hyscribe-hello` or on its Permissions screen, and activate it from the Plugins screen.
```

- The package is read and its component loaded once with its grants and its `init` run, so a package that does not load changes nothing. It is kept as `packages/hyscribe-hello-0.1.0.hyx` and unpacked into `plugins/hyscribe-hello/` with an `origin.txt` (`unsigned <sha256>`)
- It runs nothing yet. Installing again over an installed version updates it
- To remove it: `./hyscribe plugin delete hyscribe-hello`, which is refused while the plugin is active (`error: hyscribe-hello is active: deactivate it from the Plugins screen first; nothing was changed`)

### Activate

Activation is on the Plugins screen, `/hs-admin/plugins`, as an administrator. The row has the note "Unsigned package, installed from a local file by the server's operator" and a link to the plugin's Permissions screen. Activating opens that screen first, one checkbox per permission the manifest asks for; saving it with your password records the decisions in `grants.txt` in the plugin's folder (ADR 0032), then the host writes `hyscribe-hello/hyscribe-hello.php` to `active_plugins` as PHP would, and runs your `activate` export. Without a browser, decide the permissions with `./hyscribe plugin grants hyscribe-hello --approve-all`, then follow the Activate link, which carries a nonce: fetch the Plugins page while logged in. A refused permission is withheld: the calls it gates answer `denied`, and what `init` registers with it is left out.

After activation the table `wp_hello_log` exists. Deactivating keeps the decisions and leaves the table and the option in place.

### What was checked

With a post containing `[hello name="Ada <b>"] and [hello]` on a default install:

| Feature | Result |
| --- | --- |
| `the_content` filter | `<p class="hello-note">Hello from HyScribe</p>` after a single post's content, and not on the home page's list of posts |
| Shortcode | Escaped output as in section 5 |
| `wp_head` action | `<meta name="hello-plugin" content="0.1.0">` in the head |
| Style | `<link rel='stylesheet' id='hello-style-css' ...>` and the inline rule |
| `GET /hello/v1/greeting` as a visitor | `{"greeting":"Hello from HyScribe"}` |
| `POST /hello/v1/greeting` as the administrator, with the `X-WP-Nonce` | 200, saves the option; as a visitor 401 `rest_forbidden` |
| `POST /hello/v1/log` with `{"message":"first <b>entry</b>"}` | 201 `{"id":1}`; an empty message 400 `hello_empty`; a missing one 400 `rest_missing_callback_param` |
| `GET /hello/v1/log` as the administrator | `[{"id":1,"created":"...","message":"first entry"}]`; as a visitor 401 |
| Settings page | Renders under Settings, with the group's nonce |
| Deactivate, then `plugin delete` | Table and option dropped by `uninstall`; with `--keep-data` both stay |

The administrator's REST nonce is in `wpApiSettings` on any hs-admin page, and a script logs in at `/hs-login`.

### Install from the browser

With `EXTENSION_BROWSER_INSTALL=on` in `.env` (off by default), Plugins, Add Plugin, Upload Plugin takes a `.hyx` and its `.minisig`. The next page shows who signed it and what it asks for, and installs once the administrator confirms with their password. A browser install never takes an unsigned package. A later version signed by the same key replaces the installed plugin, after a page that compares the two; themes are updated the same way from Update Theme on the Themes screen. An older or equal version, another signer, or a new required permission of a running plugin is refused there and stays on the command line.

### What signing means for you

- **Unsigned** (`--unsigned`): the operator's own override, for a package you built. It passes every other check. The Plugins screen says where it came from, and the registry never offers it updates
- **Signed with a key the site trusts**: a minisign signature `<file>.minisig` beside the package, made by a key listed in the site's `EXTENSION_TRUSTED_KEYS`. This is the route for your own packages without `--unsigned`, and the only one for a browser upload
- **From the registry** (`hyscribe plugin install <name>`): signed by the registry's keys after review. The key list and index are checked against root keys compiled into the binary

To sign for your own site with [minisign](https://jedisct1.github.io/minisign/) (0.10 or later, whose signatures are prehashed) or a compatible tool that makes Ed25519 keys:

1. Make a key pair, keep the secret key, and put the public key (the line starting `RW`) in `.env` as `EXTENSION_TRUSTED_KEYS=<key>` (comma separated for more)
2. Sign the package as `<id>-<version>.hyx.minisig`, in the prehashed form, with a trusted comment that binds the signature to this package: `hyscribe-package id=<id> version=<version> sdk=<sdk> sha256=<sha256 of the .hyx> signed=<unix time>`
   ```
   minisign -G -p hello.pub -s hello.key
   minisign -S -s hello.key -m out/hyscribe-hello-0.1.0.hyx \
     -t "hyscribe-package id=hyscribe-hello version=0.1.0 sdk=0.10 sha256=$(sha256sum out/hyscribe-hello-0.1.0.hyx | cut -d' ' -f1) signed=$(date +%s)"
   ```
3. Install with the signature beside the package: no `--unsigned` needed, and `origin.txt` says `trusted <key id> <sha256>`

```
$ ./hyscribe plugin install out/hyscribe-hello-0.1.0.hyx
Installed HyScribe Hello 0.1.0 into plugins/hyscribe-hello/, standing in for hyscribe-hello/hyscribe-hello.php, signed by key 81C67F3DA68BA993, which EXTENSION_TRUSTED_KEYS trusts.
It asks for:
  hooks: Hooks, its actions, filters and shortcodes
  ...
Decide its permissions with `hyscribe plugin grants hyscribe-hello` or on its Permissions screen, and activate it from the Plugins screen.
```

Without the key trusted and no key list kept, the command says no key list is kept in `registry/` and that an unsigned package installs only with `--unsigned`. Publishing to the hosted registry is a separate process, outside this guide. The rules are in [ADR 0024](../../adr/0024-registry-and-package-signing.md).

## 13. Debugging

### Where errors show up

The host logs on its error output, which a service writes to `logs/hyscribe.log`. An extension's trouble is one line each, with the extension, the route or hook, the callback number and the cause:

```
extension hyscribe-hello: /hello/v1/boom Some(13): Guest("option blog_charset_not_granted is not in the manifest")
extension hyscribe-hello: /hello/v1/spin Some(14): Timeout
fault 1796963641 timeout /hello/v1/spin
```

- The first is an SDK call that was `Denied` (here an option outside the grant), returned by the plugin as `Err`. The host logs it and keeps the value, the instance carries on, and it does not count as a fault. Over REST such a callback ends in the critical error page with a 500, as a PHP fatal error would
- The second is a callback that ran past its budget. It is a counted fault: the instance is dropped, the extension runs nothing more in that request, and the line is kept in `plugins/<id>/faults.txt` (the last three, never in the database)
- Three counted faults within ten minutes disable the extension until an administrator activates it again on the Plugins screen, which clears the file. Only faults in the requests of people who may manage plugins, in the cron and in the lifecycle exports count: a visitor's are kept apart in `visitor-faults.txt` and logged once a minute, so open the page signed in as an administrator, or read the first line, when a fault seems missing from the log
- A fault is a trap (`unreachable`, a panic, a bad memory access), a timeout or a memory limit

`SdkError` has three cases, `Denied` (not granted), `Invalid` (bad arguments) and `Failed` (the operation failed). The example's `why` helper turns any of them into the string `Err` carries, so the log says what happened. Logging the SDK's own error text is the best debugging you have; add `format!` context to it.

### Limits

Time is CPU time of the extension's own thread, read from its thread's clock, not fuel and not wall time: host calls are the host's, except a database statement, which counts as yours. The defaults and ceilings, set under `[limits]`:

| Limit | Default | Ceiling |
| --- | --- | --- |
| `call_ms`, the time one call runs | 50 | 500 |
| `request_ms`, the time all its calls run in one request | 250 | 2000 |
| `memory_mib` | 16 | 64 |
| `db_rows`, the rows a statement may answer | 10000 | 100000 |
| `db_mib`, the bytes of its values | 8 | 32 |

Wall time bounds a call and a request at ten times the budget, so a call a busy machine keeps waiting ends too, and `REQUEST_TIME_LIMIT` bounds everything. The Plugins screen shows the limits you ask for. Ask for more only for work that is heavy by nature.

## 14. Security rules for authors

- **Escape output you build.** `format::esc_html` for text in markup, `format::esc_attr` for attribute values, `format::esc_url` (it runs the host's protocol list) for URLs. The host escapes only its own markup. The example escapes the greeting in the filter, the shortcode's attribute and the settings field
- **Treat every input as untrusted.** Shortcode attributes, REST parameters and `superglobals::*` come from visitors. Validate in the route's `args` schema first (`type`, `enum`, `minimum`), then sanitize in the callback, as `log_add` strips tags (`format::wp_strip_all_tags`) and cuts to 200 characters
- **Check capabilities in the permission callback.** `auth::can("manage_options", &[])` answers for the REST API's user. A route with a public permission callback is public; the host does not guess
- **Nonces.** A REST route called with the logged in cookie needs the `wp_rest` nonce, which the host checks. For your own forms and admin requests use `auth::create_nonce(action)` and `auth::verify_nonce(nonce, action)`, and verify before you write
- **Never build SQL by string.** Use `db::prepare` with placeholders, or `insert`, `update` and `delete` with their format arrays. A value never becomes SQL text. Table names come from `db::table`, never from input
- **Ask for the least.** A smaller manifest is a smaller attack surface and an easier approval. Do not request `sensitive` hooks, `[users]` or `[database] personal` unless the plugin cannot work without them
- **No `unsafe`** in plugin code; the component has no filesystem or network of its own, only the SDK's calls. Outbound requests go through `http::send` to hosts in `[http]`
- Fuzz parsers you write for input. The HyScribe project fuzzes every parser of untrusted input, and ports keep known vulnerabilities of the original out with regression tests, see [SECURITY_MODEL.md](../../SECURITY_MODEL.md)

## 15. Troubleshooting

| Symptom | Cause and fix |
| --- | --- |
| `error: [extension] has no key requires_hyscribe` (or another key) | The manifest is read strictly. Only the keys in [EXTENSIONS.md](../../EXTENSIONS.md#manifest) exist |
| `error: [extension] replaces must be a plugin file <folder>/<file>.php, both slugs` | A plugin must have `replaces`. Use `<id>/<id>.php` for a new one |
| `error: [extension] id must be a slug` | Lowercase letters, digits, `-` and `_` only |
| `error: [extension] sdk must be a valid value` | `sdk` must be one of 0.1 to 0.10 |
| `error: the component does not load: Refused("the_content is not in the manifest")` | Add the hook to `[hooks] filters` or `actions`. The same message shape appears for a REST namespace, a shortcode, a table or an option |
| `error: no signature ... beside it; a package without a signature this site trusts installs only with --unsigned` | Install with `--unsigned`, or sign the package (section 12) |
| `no key list is kept in registry/` | No trusted key matched. Put your public key in `EXTENSION_TRUSTED_KEYS` and restart |
| `hyscribe-hello is active: deactivate it from the Plugins screen first` | Deactivate before `plugin delete` |
| A login answers a bare 500 with nothing in the log | The eight authentication keys and salts are missing from `.env`. Add them |
| The login redirects to another host | The site's stored `home` and `siteurl` name a host you are not on. Set `WP_HOME` and `WP_SITEURL` for the trial |
| The plugin is installed but nothing changes | It must be activated on the Plugins screen, and what it requires approved: `./hyscribe plugin grants <id>` lists each permission |
| A callback's change does not show | Look for its fault in `logs/hyscribe.log`; three faults in ten minutes disable the plugin until it is activated again |
| A call answers `Denied` | The manifest lacks the grant for it, such as an option, a table or a transient |
| `/wp-json/...` answers a redirect | On plain permalinks use `/index.php?rest_route=/ns/route` |
| `cargo build` for `wasm32-wasip2` fails to find the target | `rustup target add wasm32-wasip2` |

## 16. Where to go next

- [docs/EXTENSIONS.md](../../EXTENSIONS.md): the manifest in full, every SDK call against its WordPress function, the lifecycle and the content filters
- [docs/PORTING.md](../../PORTING.md): how existing WordPress plugins are ported, and what a reviewed port must prove
- [Writing a theme in Rust](themes.md): the same SDK with its `theme` feature, for classic themes
- The SDK's own test extension, [crates/hyscribe-ext/guest](../../../crates/hyscribe-ext/guest), drives every call of the SDK
- [ADR 0022](../../adr/0022-extension-host.md) (host, limits, package format), [ADR 0024](../../adr/0024-registry-and-package-signing.md) (signing) and [ADR 0025](../../adr/0025-database-access-for-extensions.md) (database)

## Appendix: the full source of hyscribe-hello

`Cargo.toml`, `hyscribe.ext.toml` and `build.sh` are shown in full in sections 2, 3 and 11. The rest follows.

<details>
<summary>src/lib.rs</summary>

```rust
//! HyScribe Hello: a content filter, a shortcode, a settings page, a REST
//! route and a small table, as one example plugin.

#![cfg_attr(target_arch = "wasm32", no_std)]

extern crate alloc;

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use hyscribe_sdk::assets::{self, Asset, AssetKind};
use hyscribe_sdk::db::{self, Db, Output, Results};
use hyscribe_sdk::{Plugin, SdkError, Value, admin, auth, clock, context, format as fmt, hooks, json, options, rest, shortcodes};

const OPTION: &str = "hello_greeting";
const GROUP: &str = "hello_settings";
const PAGE: &str = "hyscribe-hello";
const TABLE: &str = "hello_log";
const INLINE_CSS: &str = ".hello-note { border-left: 4px solid #2271b1; padding: 0.5em 1em; }";
const DEFAULT_GREETING: &str = "Hello from HyScribe";

hyscribe_sdk::callbacks! {
    pub enum Callback {
        Content => content,
        Head => head,
        Enqueue => enqueue,
        Shortcode => shortcode,
        SettingsPage => settings_page,
        Section => section,
        Field => field,
        Sanitize => sanitize,
        Greeting => greeting_route,
        GreetingSet => greeting_set,
        LogList => log_list,
        LogAdd => log_add,
        Open => open,
        CanManage => can_manage,
    }
}

type Answer = Result<Value, String>;

fn why(error: SdkError) -> String {
    match error {
        SdkError::Denied(why) | SdkError::Invalid(why) | SdkError::Failed(why) => why,
    }
}

/// The greeting the site owner saved, or the default.
pub fn greeting() -> String {
    match options::get(OPTION) {
        Ok(Some(Value::Text(text))) if !text.is_empty() => text,
        _ => DEFAULT_GREETING.to_string(),
    }
}

/// What the settings field saves: no angle brackets, at most 80 characters.
pub fn clean_greeting(raw: &str) -> String {
    let plain: String = raw.chars().filter(|c| !matches!(c, '<' | '>')).collect();
    plain.trim().chars().take(80).collect()
}

/// The note `the_content` gains, escaped.
pub fn note(greeting: &str) -> String {
    format!("<p class=\"hello-note\">{}</p>", fmt::esc_html(greeting))
}

pub struct Hello;

impl Plugin for Hello {
    fn init() -> Result<(), String> {
        let run = || -> Result<(), SdkError> {
            hooks::on_filter("the_content", Callback::Content, 20, 1)?;
            hooks::on_action("wp_head", Callback::Head, 10, 0)?;
            hooks::on_action("wp_enqueue_scripts", Callback::Enqueue, 10, 0)?;
            shortcodes::register("hello", Callback::Shortcode)?;

            admin::add_options_page("HyScribe Hello", "HyScribe Hello", "manage_options", PAGE, Callback::SettingsPage)?;
            admin::register_setting(GROUP, OPTION, "{\"type\":\"string\"}", Some(Callback::Sanitize.into()))?;
            admin::add_settings_section("hello_main", "Greeting", Some(Callback::Section.into()), PAGE)?;
            admin::add_settings_field(OPTION, "Greeting", Callback::Field, PAGE, "hello_main", "{\"label_for\":\"hello_greeting\"}")?;

            let ns = "hello/v1";
            rest::route(ns, "/greeting", &["GET"], Callback::Greeting, Callback::Open, "{}")?;
            let args = "{\"greeting\":{\"type\":\"string\",\"required\":true}}";
            rest::route(ns, "/greeting", &["POST"], Callback::GreetingSet, Callback::CanManage, args)?;
            rest::route(ns, "/log", &["GET"], Callback::LogList, Callback::CanManage, "{}")?;
            let args = "{\"message\":{\"type\":\"string\",\"required\":true}}";
            rest::route(ns, "/log", &["POST"], Callback::LogAdd, Callback::CanManage, args)
        };
        run().map_err(why)
    }

    fn activate() -> Result<(), String> {
        create_table().map_err(why)
    }

    fn deactivate() -> Result<(), String> {
        Ok(())
    }

    fn upgrade(_previous: &str) -> Result<(), String> {
        create_table().map_err(why)
    }

    fn uninstall() -> Result<(), String> {
        options::delete(OPTION).map_err(why)?;
        db::drop(TABLE).map_err(why)
    }

    fn invoke(callback: u32, args: Vec<Value>) -> Answer {
        Callback::invoke(callback, args)
    }
}

fn create_table() -> Result<(), SdkError> {
    let table = db::table(TABLE)?;
    let collate = db::charset_collate()?;
    db::delta(&format!(
        "CREATE TABLE {table} (\n  id bigint(20) unsigned NOT NULL AUTO_INCREMENT,\n  \
         created datetime NOT NULL DEFAULT '0000-00-00 00:00:00',\n  \
         message varchar(200) NOT NULL DEFAULT '',\n  PRIMARY KEY  (id)\n) {collate};"
    ))
    .map(drop)
}

fn content(args: Vec<Value>) -> Answer {
    let html = match args.first() {
        Some(Value::Text(html)) => html.clone(),
        _ => return Ok(Value::Null),
    };
    if !context::is_singular(&[]).map_err(why)? {
        return Ok(Value::Text(html));
    }
    Ok(Value::Text(html + &note(&greeting())))
}

fn head(_: Vec<Value>) -> Answer {
    Ok(Value::Text("<meta name=\"hello-plugin\" content=\"0.1.0\">\n".to_string()))
}

fn enqueue(_: Vec<Value>) -> Answer {
    let style = Asset {
        kind: AssetKind::Style,
        handle: "hello-style".into(),
        src: "css/hello.css".into(),
        deps: Vec::new(),
        version: Some("0.1.0".into()),
        placement: "all".into(),
    };
    assets::register(&style).map_err(why)?;
    assets::enqueue(AssetKind::Style, "hello-style").map_err(why)?;
    assets::add_inline(AssetKind::Style, "hello-style", INLINE_CSS, false).map_err(why)?;
    Ok(Value::Null)
}

/// `[hello name="World"]`: the attributes arrive as JSON.
fn shortcode(args: Vec<Value>) -> Answer {
    let name = match args.first() {
        Some(Value::Json(atts)) => name_of(atts),
        _ => None,
    };
    let name = name.unwrap_or_else(|| "World".to_string());
    Ok(Value::Text(format!("<span class=\"hello-shortcode\">Hello, {}!</span>", fmt::esc_html(&name))))
}

/// The `name` attribute of a shortcode's attributes, as JSON.
pub fn name_of(atts: &str) -> Option<String> {
    let parsed: serde_json::Value = serde_json::from_str(atts).ok()?;
    parsed.get("name")?.as_str().map(ToString::to_string)
}

fn settings_page(_: Vec<Value>) -> Answer {
    let mut page = String::from("<div class=\"wrap\"><h1>HyScribe Hello</h1><form method=\"post\" action=\"options.php\">");
    let bytes = |result: Result<Vec<u8>, SdkError>| result.map(|b| String::from_utf8_lossy(&b).into_owned());
    page += &bytes(admin::settings_fields(GROUP)).map_err(why)?;
    page += &String::from_utf8_lossy(&admin::do_settings_sections::<Hello>(PAGE));
    page += admin::SUBMIT_BUTTON;
    page += "</form></div>";
    Ok(Value::Text(page))
}

fn section(_: Vec<Value>) -> Answer {
    Ok(Value::Text("<p>The note added below every post.</p>".to_string()))
}

fn field(_: Vec<Value>) -> Answer {
    let value = fmt::esc_attr(&greeting());
    Ok(Value::Text(format!(
        "<input type=\"text\" class=\"regular-text\" id=\"hello_greeting\" name=\"hello_greeting\" value=\"{value}\">"
    )))
}

fn sanitize(args: Vec<Value>) -> Answer {
    match args.first() {
        Some(Value::Text(raw)) => Ok(Value::Text(clean_greeting(raw))),
        _ => Ok(Value::Text(String::new())),
    }
}

fn open(_: Vec<Value>) -> Answer {
    Ok(Value::Bool(true))
}

fn can_manage(_: Vec<Value>) -> Answer {
    Ok(Value::Bool(auth::can("manage_options", &[])))
}

fn greeting_route(_: Vec<Value>) -> Answer {
    let data = json::object(&[("greeting", &json::string(&greeting()))]);
    Ok(rest::response(200, &[], &data))
}

fn greeting_set(args: Vec<Value>) -> Answer {
    let Some(Value::Json(request)) = args.first() else {
        return Err("a request is JSON".into());
    };
    let parsed: serde_json::Value = serde_json::from_str(request).map_err(|e| e.to_string())?;
    let clean = clean_greeting(parsed["params"]["greeting"].as_str().unwrap_or_default());
    options::set(OPTION, &Value::Text(clean.clone()), None).map_err(why)?;
    let data = json::object(&[("greeting", &json::string(&clean))]);
    Ok(rest::response(200, &[], &data))
}

fn log_list(_: Vec<Value>) -> Answer {
    let table = db::table(TABLE).map_err(why)?;
    let mut wpdb = Db::default();
    let query = db::prepare(&format!("SELECT id, created, message FROM {table} ORDER BY id DESC LIMIT %d"), &[Value::Int(10)]);
    let Results::Rows(rows) = wpdb.get_results(query, Output::ArrayA) else {
        return Err(wpdb.last_error);
    };
    let items: Vec<String> = rows
        .iter()
        .map(|row| {
            let id = row.text("id").unwrap_or("0");
            let created = json::string(row.text("created").unwrap_or(""));
            let message = json::string(row.text("message").unwrap_or(""));
            json::object(&[("id", id), ("created", &created), ("message", &message)])
        })
        .collect();
    Ok(rest::response(200, &[], &format!("[{}]", items.join(","))))
}

fn log_add(args: Vec<Value>) -> Answer {
    let Some(Value::Json(request)) = args.first() else {
        return Err("a request is JSON".into());
    };
    let parsed: serde_json::Value = serde_json::from_str(request).map_err(|e| e.to_string())?;
    let message = parsed["params"]["message"].as_str().unwrap_or_default();
    let message = fmt::wp_strip_all_tags(message, true).map_err(why)?;
    let message: String = message.chars().take(200).collect();
    if message.is_empty() {
        return Ok(rest::error("hello_empty", "The message is empty.", 400));
    }
    let table = db::table(TABLE).map_err(why)?;
    let now = clock::current_time("mysql", true).map_err(why)?;
    let mut wpdb = Db::default();
    let row = [("created", now), ("message", Value::Text(message))];
    match wpdb.insert(&table, &row, &["%s", "%s"]) {
        Some(_) => Ok(rest::response(201, &[], &format!("{{\"id\":{}}}", wpdb.insert_id))),
        None => Err(wpdb.last_error),
    }
}

/// The component's exports, written by the SDK for wasm32 only.
#[cfg(target_arch = "wasm32")]
#[allow(unsafe_code)]
mod component {
    hyscribe_sdk::plugin!(super::Hello);
}

#[cfg(test)]
mod tests;
```

</details>

<details>
<summary>src/tests.rs</summary>

```rust
use hyscribe_sdk::test::Host;
use hyscribe_sdk::{Value, db};

use super::*;

fn host() -> Host<Hello> {
    let host = Host::<Hello>::new();
    host.init().expect("init");
    host
}

#[test]
fn greeting_defaults_and_follows_the_option() {
    let host = host();
    assert_eq!(greeting(), DEFAULT_GREETING);
    host.state(|s| s.options.insert(OPTION.into(), Value::Text("Hi".into())));
    assert_eq!(greeting(), "Hi");
}

#[test]
fn clean_greeting_drops_angle_brackets_and_truncates() {
    assert_eq!(clean_greeting("  <b>Hi</b>  "), "bHi/b");
    assert_eq!(clean_greeting(&"x".repeat(200)).len(), 80);
}

#[test]
fn note_escapes_the_greeting() {
    assert_eq!(note("<script>"), "<p class=\"hello-note\">&lt;script&gt;</p>");
}

#[test]
fn name_of_reads_the_attribute() {
    assert_eq!(name_of("{\"name\":\"Ada\"}").as_deref(), Some("Ada"));
    assert_eq!(name_of("[]"), None);
}

#[test]
fn init_registers_what_the_manifest_grants() {
    let host = host();
    host.state(|s| {
        assert_eq!(s.shortcodes.len(), 1);
        assert_eq!(s.routes.len(), 4);
    });
    let hooks = host.state(|s| s.hooks());
    assert!(hooks.iter().any(|h| h.hook == "the_content" && h.priority == 20 && !h.action));
    assert!(hooks.iter().any(|h| h.hook == "wp_head" && h.action));
}

#[test]
fn the_shortcode_escapes_its_attribute() {
    let host = host();
    let tag = host.state(|s| s.shortcodes[0].1);
    let out = Hello::invoke(tag, vec![Value::Json("{\"name\":\"<i>\"}".into())]).expect("shortcode");
    assert_eq!(out, Value::Text("<span class=\"hello-shortcode\">Hello, &lt;i&gt;!</span>".into()));
}

#[test]
fn the_head_action_prints_its_meta_tag() {
    let host = host();
    assert!(host.action("wp_head", &[]).contains("hello-plugin"));
}

#[test]
fn the_enqueue_action_registers_and_enqueues_the_style() {
    let host = host();
    host.action("wp_enqueue_scripts", &[]);
    host.state(|s| {
        assert_eq!(s.assets[0].handle, "hello-style");
        assert_eq!(s.enqueued.len(), 1);
        assert_eq!(s.inline[0].1, "hello-style");
    });
}

#[test]
fn the_content_gains_the_note_on_a_single_post_only() {
    let host = host();
    host.state(|s| s.options.insert(OPTION.into(), Value::Text("Hi & bye".into())));
    let post = || host.filter("the_content", Value::Text("<p>x</p>".into()), &[]);
    assert_eq!(post(), Value::Text("<p>x</p>".into()));
    host.state(|s| s.conditionals.insert("is_singular".into()));
    assert_eq!(post(), Value::Text("<p>x</p><p class=\"hello-note\">Hi &amp; bye</p>".into()));
}

#[test]
fn the_greeting_route_answers_the_option() {
    let host = host();
    let route = host.state(|s| s.routes[0].callback);
    let answer = Hello::invoke(route, Vec::new()).expect("route");
    let Value::Json(json) = answer else { panic!("a response is JSON") };
    assert!(json.contains("\"data\":{\"greeting\":\"Hello from HyScribe\"}"));
}

#[test]
fn the_sanitize_callback_cleans_the_value() {
    let out = Hello::invoke(Callback::Sanitize.into(), vec![Value::Text("  <b>Hi</b> ".into())]);
    assert_eq!(out, Ok(Value::Text("bHi/b".into())));
}

#[test]
fn the_table_name_has_the_prefix() {
    host();
    assert!(db::table(TABLE).expect("table").ends_with("hello_log"));
}

#[test]
fn the_greeting_setter_saves_a_clean_value() {
    let host = host();
    let route = host.state(|s| s.routes.iter().find(|r| r.methods == ["POST"] && r.path == "/greeting").map(|r| r.callback));
    let request = Value::Json("{\"params\":{\"greeting\":\"  <b>Hi</b> \"}}".into());
    let out = Hello::invoke(route.expect("route"), vec![request]).expect("answer");
    let Value::Json(json) = out else { panic!("a response is JSON") };
    assert!(json.contains("\"greeting\":\"bHi/b\""));
    assert_eq!(host.state(|s| s.options[OPTION].clone()), Value::Text("bHi/b".into()));
}

#[test]
fn activation_asks_dbdelta_for_the_table() {
    let host = host();
    host.state(|s| s.prefix = "wp_".into());
    host.activate().expect("activate");
    let deltas = host.state(|s| s.deltas.clone());
    assert_eq!(deltas.len(), 1);
    assert!(deltas[0].starts_with("CREATE TABLE wp_hello_log ("));
    assert!(deltas[0].contains("PRIMARY KEY  (id)"));
}

#[test]
fn uninstall_removes_the_option() {
    let host = host();
    host.state(|s| s.options.insert(OPTION.into(), Value::Text("Hi".into())));
    host.uninstall().expect("uninstall");
    assert!(host.state(|s| s.options.is_empty()));
}

#[test]
fn every_hook_is_in_the_manifest() {
    let manifest = include_str!("../hyscribe.ext.toml");
    let host = host();
    for hook in host.state(|s| s.hooks()) {
        assert!(manifest.contains(&format!("\"{}\"", hook.hook)), "{} is not in the manifest", hook.hook);
    }
}
```

</details>

<details>
<summary>public/css/hello.css</summary>

```css
.hello-note { border-left: 4px solid #2271b1; padding: 0.5em 1em; background: #f6f7f7; }
.hello-shortcode { font-weight: 600; }
```

</details>

<details>
<summary>build.sh</summary>

```sh
#!/bin/sh
# Builds hyscribe-hello and packages it as hyscribe-hello-<version>.hyx.
#   ./build.sh [out folder]    (the current folder by default)
# Needs: rustup target add wasm32-wasip2, and zip.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
out=${1:-$PWD}
id=hyscribe-hello
version=$(sed -n 's/^version = "\(.*\)"/\1/p' "$here/hyscribe.ext.toml" | head -n 1)
target=${CARGO_TARGET_DIR:-$here/target}

# A clean environment, so the caller's flags and wrappers are not the component's.
env -i PATH="$PATH" HOME="$HOME" TMPDIR="${TMPDIR:-/tmp}" \
  ${RUSTUP_HOME:+RUSTUP_HOME="$RUSTUP_HOME"} ${CARGO_HOME:+CARGO_HOME="$CARGO_HOME"} \
  cargo build --quiet --release --locked --target wasm32-wasip2 \
  --manifest-path "$here/Cargo.toml" --target-dir "$target" >&2

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cp "$here/hyscribe.ext.toml" "$work/"
cp "$target/wasm32-wasip2/release/hyscribe_plugin_hello.wasm" "$work/extension.wasm"
cp "$here/LICENSE" "$work/LICENSE"
cp -r "$here/public" "$work/public"

mkdir -p "$out"
hyx="$(cd "$out" && pwd)/$id-$version.hyx"
rm -f "$hyx"
# No folder entries and no extra attributes: only the files.
(cd "$work" && zip -q -X -D -r "$hyx" hyscribe.ext.toml extension.wasm LICENSE public)
echo "$hyx"
sha256sum "$hyx" >&2
```

</details>
