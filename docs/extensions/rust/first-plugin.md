# Your first plugin, start to finish

This guide builds a small plugin in Rust: events people sign up for. It uses one of each thing most plugins need, in the order you would write them. The code is [crates/hyscribe-sdk/examples/hyscribe-events](../../../crates/hyscribe-sdk/examples/hyscribe-events/), which HyScribe's own tests build and load, so what you read here compiles.

- [Writing a plugin in Rust](plugins.md) goes further into each part
- [The permission each SDK call needs](../permissions.md) lists every call
- [Plugins and themes](../../EXTENSIONS.md) is the reference

## 1. Start the project

You need Rust, its WebAssembly target (`rustup target add wasm32-wasip2`), `zip`, `minisign`, a checkout of HyScribe and a HyScribe site to try the plugin on.

`Cargo.toml`, with the path of your checkout:

```toml
[package]
name = "hyscribe-events"
version = "0.1.0"
edition = "2024"
license = "Apache-2.0 OR MIT"

[lib]
crate-type = ["cdylib"]

[dependencies]
hyscribe-sdk = { path = "../HyScribe/crates/hyscribe-sdk" }
serde_json = { version = "1", default-features = false, features = ["alloc"] }

[profile.release]
opt-level = "s"
lto = true
panic = "abort"
strip = true

[workspace]
```

Copy the example's `src` folder and its `hyscribe.ext.toml` beside it. The sections below explain them part by part.

## 2. The manifest and its permissions

`hyscribe.ext.toml` says what the plugin is and what it may do:

```toml
[extension]
kind = "plugin"
id = "hyscribe-events"
version = "0.1.0"
sdk = "0.10"
replaces = "hyscribe-events/hyscribe-events.php"
license = "Apache-2.0 OR MIT"
name = "HyScribe Events"
description = "Events people sign up for, and a daily mail that counts the sign ups."
author = "Example Author"

[capabilities]
options = ["hs_events_note"]
post_types = ["hs_event"]
mail = true

[options]
read = ["admin_email"]

[hooks]
actions = ["load-toplevel_page_hs-events-signups", "hs_events_daily"]
filters = ["the_content"]
sensitive = ["wp_mail_from_name"]

[rest]
namespaces = ["hs-events/v1"]

[database]
own = ["hs_event_signups"]
```

Each line below `[extension]` is a permission. The administrator sees the list and approves or refuses each item. Ask only for what the plugin uses, and say why in your readme:

| Permission | Why this plugin asks |
| --- | --- |
| `[capabilities] options` | To keep its own setting |
| `[capabilities] post_types` | To register events and read them |
| `[capabilities] mail` | To mail the owner once a day |
| `[options] read` | `admin_email` is the owner's address, so reading it is asked for. The site's name is on every page and needs no permission |
| `[hooks] actions` and `filters` | One for each hook it adds a callback to |
| `[hooks] sensitive` | `wp_mail_from_name` changes the sender's name on every mail the site sends, not only this plugin's |
| `[rest] namespaces` | To serve routes under `hs-events/v1` |
| `[database] own` | To make its table and read and write it. Other tables stay closed |

A call the manifest does not cover answers `SdkError::Denied`. Admin pages and scheduled events need no key of their own, only the hooks they run on.

## 3. The plugin itself

The host calls the plugin by number, so its callbacks are listed once:

```rust
hyscribe_sdk::callbacks! {
    pub enum Callback {
        Content => content_note,
        FromName => from_name,
        SettingsPage => settings_page,
        NoteField => note_field,
        CleanNote => clean_note,
        SignupsPage => signups_page,
        SignupsLoad => signups_load,
        SignUp => sign_up,
        MaySignUp => may_sign_up,
        Daily => daily,
    }
}
```

`Plugin` is what the host runs. `init` registers things when the package loads and never sees a request. `activate`, `deactivate`, `upgrade` and `uninstall` do what a PHP plugin does in its hooks of those names:

```rust
impl Plugin for Events {
    fn init() -> Result<(), String> {
        register().map_err(why)
    }

    fn activate() -> Result<(), String> {
        let ready = || {
            create_table()?;
            if cron::next(DAILY, &[]).is_none() {
                cron::schedule(clock::time()? + DAY, Some("daily"), DAILY, &[])?;
            }
            Ok(())
        };
        ready().map_err(why)
    }

    fn deactivate() -> Result<(), String> {
        cron::unschedule(DAILY, &[]).map(drop).map_err(why)
    }

    fn upgrade(_previous: &str) -> Result<(), String> {
        create_table().map_err(why)
    }

    fn uninstall() -> Result<(), String> {
        options::delete(NOTE).map_err(why)?;
        db::drop(TABLE).map_err(why)
    }

    fn invoke(callback: u32, args: Vec<Value>) -> Answer {
        Callback::invoke(callback, args)
    }
}
```

One macro exports it from the WebAssembly build:

```rust
#[cfg(target_arch = "wasm32")]
#[allow(unsafe_code)]
mod component {
    hyscribe_sdk::plugin!(super::Events);
}
```

The next sections show the lines of `register()`, which `init` calls, and the callbacks they name.

## 4. A post type

```rust
    content::register_post_type(
        POST_TYPE,
        r#"{"label":"Events","public":true,"has_archive":true,"show_in_rest":true,"supports":["title","editor"]}"#,
    )?;
```

The arguments are those of `register_post_type()`, as JSON. `has_archive` gives the archive, `show_in_rest` the REST route `wp/v2/hs_event`, and hs-admin lists the events with Quick Edit and the Trash. The block editor does not open for a plugin's own type yet, so events are written over REST. The name must be in `post_types` and may not be one of WordPress's own.

## 5. Hooks, plain and sensitive

```rust
    hooks::on_filter("the_content", Callback::Content, 10, 1)?;
    hooks::on_filter("wp_mail_from_name", Callback::FromName, 10, 1)?;
    hooks::on_action(DAILY, Callback::Daily, 10, 0)?;
```

A plain hook changes what the plugin shows. A filter gets the value and must give one back:

```rust
/// `the_content`: an event's page ends with the note.
fn content_note(args: Vec<Value>) -> Answer {
    let Some(Value::Text(html)) = args.into_iter().next() else {
        return Ok(Value::Null);
    };
    if !context::is_singular(&[POST_TYPE]).map_err(why)? {
        return Ok(Value::Text(html));
    }
    let note = fmt::esc_html(&note());
    Ok(format!("{html}<p class=\"hs-events-note\">{note}</p>").into())
}
```

`esc_html` is yours to call: the host escapes its own markup, not what you build.

A sensitive hook can touch logins, passwords, mail, uploads or what a request may do. It is registered the same way but goes under `sensitive` in the manifest, and the administrator is told what it can do. If they refuse it, the callback is left out and the rest of the plugin works. Change only what you came for:

```rust
/// `wp_mail_from_name`: core's "WordPress" becomes the site's name.
fn from_name(args: Vec<Value>) -> Answer {
    let given = args.into_iter().next().unwrap_or(Value::Null);
    if given.text() != Some("WordPress") {
        return Ok(given);
    }
    let name = options::get("blogname").map_err(why)?;
    Ok(name.unwrap_or(given))
}
```

## 6. Settings

```rust
    admin::add_options_page(
        "Events",
        "Events",
        "manage_options",
        SETTINGS,
        Callback::SettingsPage,
    )?;
    let clean = Some(Callback::CleanNote.into());
    admin::register_setting(GROUP, NOTE, r#"{"type":"string"}"#, clean)?;
    admin::add_settings_section("hs_events_main", "", None, SETTINGS)?;
    admin::add_settings_field(
        NOTE,
        "Note",
        Callback::NoteField,
        SETTINGS,
        "hs_events_main",
        "{}",
    )?;
```

The page posts to `options.php`, as in WordPress. The host makes the nonce, checks it and the user's capability, and saves:

```rust
fn settings_page(_: Vec<Value>) -> Answer {
    let fields = admin::settings_fields(GROUP).map_err(why)?;
    let sections = admin::do_settings_sections::<Events>(SETTINGS);
    Ok(format!(
        "<div class=\"wrap\"><h1>Events</h1><form method=\"post\" action=\"options.php\">{}{}{}</form></div>",
        String::from_utf8_lossy(&fields),
        String::from_utf8_lossy(&sections),
        admin::SUBMIT_BUTTON,
    )
    .into())
}
```

The plugin cleans the value before it is saved:

```rust
/// The setting's `sanitize_callback`: plain text of at most 200 characters.
fn clean_note(args: Vec<Value>) -> Answer {
    let raw = args.first().and_then(Value::text).unwrap_or_default();
    let plain = fmt::wp_strip_all_tags(raw, true).map_err(why)?;
    Ok(plain.chars().take(200).collect::<String>().into())
}
```

## 7. An admin page with its own form

A form that does something other than save settings needs a nonce of its own:

```rust
    let (title, icon) = ("Sign ups", "dashicons-groups");
    admin::add_menu_page(
        title,
        title,
        "manage_options",
        SIGNUPS,
        Callback::SignupsPage,
        icon,
        None,
    )?;
    hooks::on_action(
        "load-toplevel_page_hs-events-signups",
        Callback::SignupsLoad,
        10,
        0,
    )?;
```

```rust
/// The Sign ups page: a form that clears an event's, with its own nonce.
fn signups_page(_: Vec<Value>) -> Answer {
    let nonce = wp::wp_nonce_field(CLEAR, "_wpnonce", false).map_err(why)?;
    Ok(format!(
        "<div class=\"wrap\"><h1>Sign ups</h1><form method=\"post\">{nonce}\
         <label>Event ID <input type=\"number\" name=\"event\" min=\"1\"></label> \
         <button class=\"button\">Clear its sign ups</button></form></div>"
    )
    .into())
}
```

The form is handled in `load-{$page_hook}`, before anything prints, so it can still redirect. Check the nonce and the capability first, then act:

```rust
/// `load-{$page_hook}`: runs before the page prints, so it can still redirect.
fn signups_load(_: Vec<Value>) -> Answer {
    let post = superglobals::post().map_err(why)?;
    let Some(event) = number(&post, "/event") else {
        return Ok(Value::Null);
    };
    let nonce = wp::check_admin_referer(CLEAR, "_wpnonce").map_err(why)?;
    if nonce.is_none() || !auth::can("manage_options", &[]) {
        admin::wp_die("This form has expired. Go back and try again.", "", 403).map_err(why)?;
        return Ok(Value::Null);
    }
    let table = db::table(TABLE).map_err(why)?;
    let mut wpdb = Db::default();
    if wpdb
        .delete(&table, &[("event_id", event.into())], &["%d"])
        .is_none()
    {
        return Err(wpdb.last_error);
    }
    admin::wp_safe_redirect("admin.php?page=hs-events-signups", 302).map_err(why)?;
    Ok(Value::Null)
}
```

A nonce shows that the user meant to send the form. The capability shows that they may. You need both.

## 8. A REST route

```rust
    rest::route(
        "hs-events/v1",
        "/signups",
        &["POST"],
        Callback::SignUp,
        Callback::MaySignUp,
        r#"{"event":{"type":"integer","minimum":1,"required":true}}"#,
    )
```

The host checks the arguments against the schema, then asks the permission callback, then runs the route:

```rust
/// The route's `permission_callback`: anyone signed in.
fn may_sign_up(_: Vec<Value>) -> Answer {
    Ok(auth::can("read", &[]).into())
}
```

```rust
/// `POST /wp-json/hs-events/v1/signups`.
fn sign_up(args: Vec<Value>) -> Answer {
    let Some(Value::Json(request)) = args.first() else {
        return Err("a request is JSON".into());
    };
    let event = number(request, "/params/event").unwrap_or_default();
    let found = query::get_post(event.unsigned_abs()).map_err(why)?;
    if !found.is_some_and(|post| post.post_type == POST_TYPE && post.status == "publish") {
        return Ok(rest::error(
            "hs_events_none",
            "There is no such event.",
            404,
        ));
    }
    let table = db::table(TABLE).map_err(why)?;
    let user = i64::try_from(auth::current_user()).unwrap_or_default();
    let now = clock::time().map_err(why)?;
    let row = [
        ("event_id", event.into()),
        ("user_id", user.into()),
        ("created", now.into()),
    ];
    let mut wpdb = Db::default();
    match wpdb.replace(&table, &row, &["%d"]) {
        Some(_) => Ok(rest::response(201, &[], "{\"signed_up\":true}")),
        None => Err(wpdb.last_error),
    }
}
```

A browser that is signed in sends its cookie and the `wp_rest` nonce in `X-WP-Nonce`, as for any WordPress route.

## 9. A table

`activate` and `upgrade` make the table with `dbDelta()`, which adds what is missing and leaves the rest:

```rust
fn create_table() -> Result<(), SdkError> {
    let table = db::table(TABLE)?;
    let collate = db::charset_collate()?;
    db::delta(&format!(
        "CREATE TABLE {table} (
  id bigint(20) unsigned NOT NULL AUTO_INCREMENT,
  event_id bigint(20) unsigned NOT NULL,
  user_id bigint(20) unsigned NOT NULL,
  created bigint(20) NOT NULL,
  PRIMARY KEY  (id),
  UNIQUE KEY event_user (event_id,user_id)
) {collate};"
    ))
    .map(drop)
}
```

After that, `Db` has the methods of `$wpdb`. Values go through `db::prepare` or the `insert`, `replace`, `update` and `delete` helpers, never into the SQL text. `uninstall` drops the table.

## 10. A scheduled job

`activate` schedules the event `hs_events_daily` and `deactivate` takes it off. The callback runs with no user:

```rust
/// The daily event: mails the owner how many signed up since yesterday.
fn daily(_: Vec<Value>) -> Answer {
    let table = db::table(TABLE).map_err(why)?;
    let since = clock::time().map_err(why)? - DAY;
    let count = db::prepare(
        &format!("SELECT COUNT(*) FROM {table} WHERE created >= %d"),
        &[since.into()],
    );
    let count = Db::default().get_var(count, 0, 0).unwrap_or_default();
    let Some(Value::Text(to)) = options::get("admin_email").map_err(why)? else {
        return Ok(Value::Null);
    };
    let message = Message {
        to: [to].into(),
        subject: "Event sign ups".into(),
        body: format!(
            "Sign ups since yesterday: {}",
            String::from_utf8_lossy(&count)
        ),
        headers: Vec::new(),
        attachments: Vec::new(),
    };
    mail::send(&message).map(Value::Bool).map_err(why)
}
```

## 11. Tests

Built for your own machine, the SDK answers from a site in memory, so `cargo test` needs no server:

```rust
fn host() -> Host<Events> {
    let host = Host::<Events>::new();
    host.init().expect("init");
    host
}
```

```rust
#[test]
fn clearing_needs_the_nonce_and_the_capability() {
    let host = host();
    let nonce = format!("check_admin_referer[Text(\"{CLEAR}\"), Text(\"_wpnonce\")]");
    let load = || host.action("load-toplevel_page_hs-events-signups", &[]);
    load();
    assert_eq!(host.state(|s| s.answer.clone()), None);

    host.state(|s| {
        s.post = r#"{"event":"7"}"#.into();
        s.caps.insert("manage_options".into());
        s.values.insert(nonce.clone(), Value::Bool(false));
    });
    load();
    assert!(matches!(
        host.state(|s| s.answer.clone()),
        Some(Sent::Died(_, _, 403))
    ));
    assert!(host.state(|s| s.statements.is_empty()));

    host.state(|s| s.values.insert(nonce, Value::Int(1)));
    load();
    let deleted = host.state(|s| format!("{:?}", s.statements));
    assert!(deleted.contains("DELETE FROM"), "{deleted}");
    assert!(matches!(
        host.state(|s| s.answer.clone()),
        Some(Sent::Redirect(..))
    ));
}
```

This site does not check permissions or run SQL: it keeps the statements for you to read. A permission missing from the manifest shows when the package is installed or the call is made, so try each part on a real site too.

## 12. Package it

A package is a zip file named `<id>-<version>.hyx` with the manifest, the component and your licence at the top. Files the browser loads go in `public/`.

```sh
cargo build --release --target wasm32-wasip2
cp target/wasm32-wasip2/release/hyscribe_events.wasm extension.wasm
zip -X -D hyscribe-events-0.1.0.hyx hyscribe.ext.toml extension.wasm LICENSE
```

## 13. Sign it with your own key

Make a key once. Keep `events.key` secret and off the server:

```sh
minisign -G -p events.pub -s events.key
```

Sign each package. The trusted comment ties the signature to this file and version:

```sh
file=hyscribe-events-0.1.0.hyx
minisign -S -s events.key -m $file -t "hyscribe-package id=hyscribe-events version=0.1.0 sdk=0.10 sha256=$(sha256sum $file | cut -d' ' -f1) signed=$(date +%s)"
```

This writes `hyscribe-events-0.1.0.hyx.minisig`. Give people the package, that file and your public key, the line of `events.pub` that starts with `RW`.

## 14. Install it

On the server, put your public key in HyScribe's `.env` and restart:

```
EXTENSION_TRUSTED_KEYS=RW...
```

Then install, approve and activate:

```sh
./hyscribe plugin install hyscribe-events-0.1.0.hyx
./hyscribe plugin grants hyscribe-events
./hyscribe plugin grants hyscribe-events --approve-all
```

`grants` alone lists each permission. Activate the plugin on the Plugins screen, where its Permissions screen shows the same list. While you are still writing it, `plugin install --unsigned` skips the signature on your own site.
