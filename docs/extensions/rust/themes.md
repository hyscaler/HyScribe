# Writing a HyScribe theme in Rust

This guide takes you from an empty folder to a theme running on a HyScribe site. It builds two small themes that you can read in full in the appendices: `hyscribe-hello-classic`, a classic theme whose templates are written in Rust, and `hyscribe-hello-block`, a block theme made of files. A child of the classic one, `hyscribe-hello-classic-child`, shows how a child theme works. Every command and every output below comes from a real run of these themes over the default install fixture, on HyScribe 0.2.5 (SDK 0.9).

You should know how a WordPress theme is laid out and have read a little Rust. For the extension model, the manifest and the whole SDK, see [EXTENSIONS.md](../../EXTENSIONS.md). The index of extension guides, by language, is [docs/extensions/README.md](../README.md). To write a plugin instead, see the [plugin guide](plugins.md).

## What works today

Read this first, because a theme is the part of HyScribe that is furthest from "install and activate".

- A classic theme is a package (`.hyx`) holding a WebAssembly component and its `public/` files. It is unpacked into `hyscribe/themes/<slug>/` and activated, and it renders the front end.
- `hyscribe theme install <file>` unpacks a theme package into `hyscribe/themes/<id>/` and keeps it under `hyscribe/packages/themes/`. Its signature `<file>.minisig` must verify against the registry's key list or a key in `EXTENSION_TRUSTED_KEYS`, the same rule a plugin's install follows; without one it installs only with `--unsigned`. Installing never activates, see [Installing, activating and switching](#installing-activating-and-switching).
- A block theme is only files, but HyScribe serves a block theme only when it is built into the binary: Ipsum and the four default themes are. A block theme of your own can run today only in a HyScribe you build from source, see [A block theme, step by step](#a-block-theme-step-by-step).
- The host serves the calls a classic theme needs for pages: the loop, the conditional tags, template tags, menus, widget areas, theme supports, styles and scripts. It serves theme mods, image sizes, block styles, block patterns and their categories too. It does not yet serve all of the Customizer. [Limits and what is not served](#limits-and-what-is-not-served) lists them.

## Theme kinds

| Kind | Rust needed | What it is | How it runs today |
| --- | --- | --- | --- |
| Block theme | No | `style.css`, `theme.json`, `templates/*.html`, `parts/*.html`, `patterns/*.php`, assets | Embedded in the binary at build time; served as data, never as PHP |
| Classic theme | Yes | A component with the theme's `functions.php` logic and its templates, plus `public/` | A package in `hyscribe/themes/<slug>/`, loaded by the host and run in the sandbox |
| Child classic theme | Yes | A component built with the parent's crate, plus its own `public/style.css` naming the parent | Installed beside its parent, which must be installed too |
| Child block theme | No | Only its own files; `Template:` names the parent | Embedded like any block theme, with the parent's files behind its own |

## Prerequisites

- Rust 1.99 or later with the `wasm32-wasip2` target: `rustup target add wasm32-wasip2`
- `zip`, `unzip` and `sha256sum`
- A checkout of the HyScribe repository beside your theme, until `hyscribe-sdk` is published: the crates here depend on `../HyScribe/crates/hyscribe-sdk`
- A HyScribe site to try the theme on, and its database. The fixture of the repository works: `reference/default-install/db.sh up`
- For a block theme of your own, Docker and a build of HyScribe from source, see below

The guide uses these folders:

```
work/
  HyScribe/                      the repository checkout
  hyscribe-hello-classic/        the classic theme (Appendix A)
  hyscribe-hello-classic-child/  its child (Appendix B)
  hyscribe-hello-block/          the block theme (Appendix C)
```

## What a package holds

A package is a zip archive, `<slug>-<version>.hyx`, read strictly: stored or deflate entries only, UTF-8 names, no duplicate names (also by case), no absolute paths, no `..`, no links, no zip64, at most 10,000 entries, 256 MiB in total, 64 MiB per entry and a compression ratio of at most 100 to 1. At the top there are only these names:

| Name | Needed | What it is |
| --- | --- | --- |
| `hyscribe.ext.toml` | Yes | The manifest |
| `extension.wasm` | For a classic theme | The component, built for `wasm32-wasip2` |
| `LICENSE` | Should | The licence text |
| `public/` | Yes in practice | Files served at `/wp-content/themes/<slug>/`: `style.css`, `screenshot.png`, scripts, fonts, images, an optional `theme.json` |
| `languages/`, `blocks/`, `templates/` | Optional | Translations, blocks and template folders the format allows |

The package of the classic theme, as `unzip -l` lists it:

```
      408  hyscribe.ext.toml
   122374  extension.wasm
      102  LICENSE
       46  public/hello.js
     4476  public/screenshot.png
      782  public/style.css
```

Rules to remember:

- The templates of a classic theme are compiled into `extension.wasm`. There is no `templates/` folder in its package.
- Everything in `public/` is served to anyone as a static file, as a web server serves a theme folder. Put no secrets there. No PHP runs, and nothing outside `public/` is served.
- A theme's name, author, description, version and `Template:` are read from `public/style.css`, as PHP reads a theme's headers. The manifest has no `name`, `description`, `author`, `author_uri` or `plugin_uri` for a theme, and a package that has them is refused.

### `style.css`

`public/style.css` carries the theme's headers in its first comment, which the Themes screen reads (the classic sample's):

```css
/*
Theme Name: HyScribe Hello Classic
Theme URI: https://hyscribe.org/
Author: NetTantra Technologies
Description: A small classic theme for HyScribe, with its templates written in Rust.
Version: 0.1.0
Requires at least: 7.0
Requires PHP: 8.1
License: AGPL-3.0-or-later
Text Domain: hyscribe-hello-classic
*/
```

A child adds `Template: <parent's id>`. `public/screenshot.png` is the theme's picture on the Themes screen, 1200 by 900.

### The manifest

The manifest of the classic theme is short:

```toml
[extension]
kind = "theme"
id = "hyscribe-hello-classic"
version = "0.1.0"
sdk = "0.10"
compatibility = "full"
license = "AGPL-3.0-or-later"

[capabilities]
options = ["hyscribe_hello_classic_accent"]

[hooks]
actions = ["after_setup_theme", "widgets_init", "wp_enqueue_scripts", "wp_head"]
```

- `kind = "theme"` and `id`, the stylesheet slug, which is also the folder name and the value of the `stylesheet` option. A theme has no `replaces`
- `sdk` is 0.3 or later for a theme; this guide uses 0.10, the `hyscribe-sdk` crate's. The component's imports must be of that SDK version
- `[capabilities] options` lists the options the theme may read and write. A theme's own theme mods need no grant, but any other option does
- `[hooks]` lists every action and filter the theme adds. A hook that is not listed is refused when the component loads: the log says `Refused("SdkError::Denied(\"wp_head is not in the manifest\")")` and the site falls back to the default theme
- A theme owns no table: `[database] own` is refused for a theme, as it has no activate, upgrade or uninstall to make or drop one. It may name tables under `read` and `write`
- The manifest is read strictly: a key it does not know refuses the package. Other tables (`[meta]`, `[rest]`, `[http]`, `[database]`, `[limits]` and the rest) are the same as a plugin's, see [EXTENSIONS.md](../../EXTENSIONS.md#manifest)
- `compatibility` says how much of the original a port covers (`full`, `partial` or `experimental`); for a theme of your own, `full`
- `license` must be one the project accepts for what you ship; a theme that ports GPL code keeps the original's licence terms

## A classic theme, step by step

### 1. Create the crate

```
hyscribe-hello-classic/
  Cargo.toml
  askama.toml
  hyscribe.ext.toml
  build.sh
  LICENSE
  src/lib.rs          hooks, setup, styles, the component's exports
  src/templates.rs    one function per template file
  src/tests.rs        tests on the SDK's test host
  templates/          askama templates: header.html, footer.html, index.html, single.html, 404.html
  public/             style.css, hello.js, screenshot.png
```

`Cargo.toml` depends on the SDK with its `theme` feature, which builds the `theme` world's bindings in place of a plugin's, and on askama for the templates:

```toml
[features]
default = ["component"]
component = []

[dependencies]
askama = { version = "=0.16.1", default-features = false, features = ["alloc", "derive", "config"] }
hyscribe-sdk = { path = "../HyScribe/crates/hyscribe-sdk", features = ["theme"] }
```

- The crate has no `[lib] crate-type`, so it is a plain library. A child theme can then depend on it (see [Child themes](#a-child-theme)); `build.sh` makes the component with `cargo rustc --crate-type cdylib`. A theme nobody will extend can set `crate-type = ["cdylib", "rlib"]` and use `cargo build` instead
- The `component` feature gates the component's exports, which a child leaves out
- Run `cargo generate-lockfile` once and keep `Cargo.lock`: `build.sh` builds with `--locked`
- `askama.toml` names the SDK's escaper for `.html` templates. Without it a template would print values unescaped, see [Security](#security-and-escaping):

```toml
[general]
dirs = ["templates"]

[[escaper]]
path = "::hyscribe_sdk::page::Esc"
extensions = ["html"]
```

### 2. The theme and its entry points

A classic theme implements two traits. `Plugin` is the lifecycle every extension has: `init` runs once when the component loads and adds hooks and lists the template files; `invoke` runs a callback by number. `Theme` adds `render`, which returns the bytes of a template file the host picked. The `callbacks!` macro numbers the callbacks at compile time, so a fresh instance can run any of them without running `init` again.

```rust
hyscribe_sdk::callbacks! {
    enum Cb {
        Setup => setup,
        Widgets => widgets,
        Styles => styles,
        Accent => accent,
    }
}

pub struct Hello;

impl Plugin for Hello {
    fn init() -> Result<(), String> {
        hooks::on_action("after_setup_theme", Cb::Setup, 10, 0).map_err(why)?;
        hooks::on_action("widgets_init", Cb::Widgets, 10, 0).map_err(why)?;
        hooks::on_action("wp_enqueue_scripts", Cb::Styles, 10, 0).map_err(why)?;
        hooks::on_action("wp_head", Cb::Accent, 10, 0).map_err(why)?;
        let files: Vec<TemplateFile> = FILES
            .iter()
            .map(|file| TemplateFile {
                file: (*file).into(),
                name: None,
                post_types: Vec::new(),
            })
            .collect();
        theme::templates(&files).map_err(why)
    }
    // activate, deactivate and invoke: see Appendix A
}

impl Theme for Hello {
    fn render(file: &str) -> Result<Vec<u8>, String> {
        templates::render(file)
    }
}
```

- `hooks::on_action( hook, callback, priority, accepted_args )` is `add_action()`; `on_filter` is `add_filter()`. Callbacks run in the theme's other instance, one per request
- `theme::templates()` lists the template files the theme has, in `init`. The host resolves WordPress's template hierarchy over this list, as `locate_template()` does over files, and calls `render` with the one it picks. A page template takes a `name` (its `Template Name`) and the post types it applies to
- The component's exports are written by `hyscribe_sdk::theme!( Hello )`, for `wasm32` only:

```rust
#[cfg(all(target_arch = "wasm32", feature = "component"))]
#[allow(unsafe_code)]
mod component {
    hyscribe_sdk::theme!(super::Hello);
}
```

The crate is `no_std` when built for wasm (`#![cfg_attr(target_arch = "wasm32", no_std)]` and `extern crate alloc;`). The macro supplies the allocator and the panic handler, and the component imports nothing from WASI.

### 3. Setup: `functions.php` in Rust

`after_setup_theme` is where a theme adds its features, menu locations and image sizes. The host fires it on every request, once the request's extensions are loaded, and the features are request state: they are dropped at the end of the request.

```rust
fn setup(_: Vec<Value>) -> Answer {
    let html5 = r#"["search-form","comment-form","comment-list","gallery","caption","style","script"]"#;
    theme::add_support("title-tag", &[]).map_err(why)?;
    theme::add_support("post-thumbnails", &[]).map_err(why)?;
    theme::add_support("automatic-feed-links", &[]).map_err(why)?;
    theme::add_support("html5", &[Value::Json(html5.into())]).map_err(why)?;
    theme::register_nav_menus(&[("primary", "Primary menu")]).map_err(why)?;
    Ok(Value::Null)
}
```

- Arguments that PHP takes as arrays or objects cross as `Value::Json`
- `theme::add_support( feature, args )` is `add_theme_support()`. The features the host ports and checks against PHP include `title-tag`, `automatic-feed-links`, `custom-logo`, `custom-background`, `post-thumbnails`, `html5`, `responsive-embeds`, `align-wide`, `editor-styles`, `wp-block-styles` and `classic-theme-styles`
- `theme::register_nav_menus` is `register_nav_menus()`: each location and its description
- `theme::add_editor_style( &["assets/css/editor.css"] )` names files of `public/`; `theme::set_content_width( 800 )` is `$content_width`

### 4. Widget areas

`register_sidebar()` takes PHP's arguments as JSON and runs on `widgets_init`, which the host fires after `after_setup_theme`:

```rust
fn widgets(_: Vec<Value>) -> Answer {
    let args = r#"{"name":"Sidebar","id":"sidebar-1","before_widget":"<section id=\"%1$s\" class=\"widget %2$s\">","after_widget":"</section>","before_title":"<h2 class=\"widget-title\">","after_title":"</h2>"}"#;
    theme::register_sidebar(args).map(|_| Value::Null).map_err(why)
}
```

A template prints the area with the host's `is_active_sidebar` and `dynamic_sidebar`, which read `sidebars_widgets`. On the fixture, whose `sidebar-1` holds the default block widgets, the footer template prints this:

```rust
let sidebar = [text("sidebar-1")];
let active = is("is_active_sidebar", &sidebar)?;
// ... in the Footer struct: Some(html("dynamic_sidebar", &sidebar)?) when active
```

### 5. Styles and scripts

Enqueueing is the SDK's `assets` module. A file of the package's `public/` is served at `/wp-content/themes/<slug>/`, so `src: "style.css"` is the URL of `public/style.css`:

```rust
fn styles(_: Vec<Value>) -> Answer {
    let asset = |kind, src: &str, placement: &str| Asset {
        kind,
        handle: "hyscribe-hello-classic".into(),
        src: src.into(),
        deps: Vec::new(),
        version: Some(VERSION.into()),
        placement: placement.into(),
    };
    assets::register(&asset(AssetKind::Style, "style.css", "all")).map_err(why)?;
    assets::enqueue(AssetKind::Style, "hyscribe-hello-classic").map_err(why)?;
    // A script's placement is `true` for the footer.
    assets::register(&asset(AssetKind::Script, "hello.js", "true")).map_err(why)?;
    assets::enqueue(AssetKind::Script, "hyscribe-hello-classic").map_err(why)?;
    Ok(Value::Null)
}
```

On the front page these print as WordPress prints them, a style in the head and a script in the footer:

```
<link rel='stylesheet' id='hyscribe-hello-classic-css' href='http://default-install.test/wp-content/themes/hyscribe-hello-classic/style.css?ver=0.1.0' media='all' />
<script id="hyscribe-hello-classic-js" src="http://default-install.test/wp-content/themes/hyscribe-hello-classic/hello.js?ver=0.1.0"></script>
```

- A style's `placement` is its medium (`all` when empty); a script's is `true` for the footer, `false` or empty for the head, and the call refuses any other
- `assets::enqueue( AssetKind::Script, "comment-reply" )` and `jquery` enqueue core's scripts. `assets::add_inline`, `add_data` (`strategy` and `fetchpriority`), `localize` and `set_script_translations` are `wp_add_inline_script()`, `wp_script_add_data()`, `wp_localize_script()` and `wp_set_script_translations()`
- A script that needs a dependency the page does not have is left out, as in WordPress
- `public/theme.json` is optional for a classic theme: without one, `wp_head()` still prints `classic-theme-styles` and the global styles the theme's supports give

### 6. Printing into `wp_head` and `wp_footer`

An action callback may answer a string, and the host prints it where the action fires: `wp_head`, `wp_footer` and `wp_body_open` print what their callbacks answer, among core's callbacks by priority. The sample reads the accent colour and prints it as a custom property:

```rust
fn accent(_: Vec<Value>) -> Answer {
    let chosen = options::get(ACCENT_OPTION).map_err(why)?;
    let chosen = chosen.as_ref().and_then(Value::text).unwrap_or(ACCENT);
    let colour = if is_colour(chosen) { chosen } else { ACCENT };
    Ok(Value::Text(format!(
        "<style id=\"hello-accent\">:root{{--accent:{colour}}}</style>\n"
    )))
}
```

`is_colour` accepts only `#` and three or six hexadecimal digits. A stored value of `red;}</style><script>x</script>` prints the default colour. A theme prints stored values into a page, and a value is checked before it goes into CSS or HTML.

The sample reads an option, `hyscribe_hello_classic_accent`, which the manifest grants, rather than a theme mod, as it registers no Customizer setting that would set one.

### 7. Templates

A template file is two parts. A Rust function asks the host for the page's pieces, in the order PHP's file would call them. An askama template of the same name prints them. The host's tags answer markup and text as bytes:

- `page::print( name, args )` answers markup the host printed, as `Html`: `wp_head`, `wp_footer`, `body_class`, `post_class`, `the_content`, `the_excerpt`, `wp_nav_menu`, `dynamic_sidebar`, `get_search_form`. `Html` is the only value a template prints as it is
- `template::print( name, args )` answers bytes, which you wrap in `Text` (host text): `get_the_title`, `get_permalink`, `get_the_date`, `get_the_author`, `home_url`, `get_bloginfo`. A template prints `Text` escaped
- `template::is( name, args )` is a conditional tag: `is_search`, `is_page`, `is_singular`, `is_front_page`, `is_active_sidebar`
- `template::get( name, args )` answers a value
- `template::have_posts()` and `template::the_post()` are the loop. `rewind_posts()`, `wp_reset_postdata()` and `in_the_loop()` are there too
- `template::get_header( None, &[] )`, `get_footer`, `get_sidebar` and `get_template_part( slug, name, &[] )` fire their actions and answer the file to render, found among the files the theme listed: `{slug}-{name}.php`, then `{slug}.php`. You render it and append it where PHP would include it

The index template: it runs the loop, collects what each post prints, then renders and wraps the page.

```rust
struct Entry {
    class: Html,
    url: Text,
    title: Text,
    date: Text,
    excerpt: Html,
}

fn index() -> Made {
    let mut posts = Vec::new();
    while template::have_posts() {
        template::the_post();
        posts.push(Entry {
            class: html("post_class", &[])?,
            url: plain("get_permalink", &[])?,
            title: plain("get_the_title", &[])?,
            date: plain("get_the_date", &[])?,
            excerpt: html("the_excerpt", &[])?,
        });
    }
    let heading = match is("is_search", &[])? {
        true => Some(plain("get_search_query", &[])?),
        false => None,
    };
    let nothing = String::from("Nothing here yet.");
    framed(page::render(&Index { heading, posts, nothing }))
}
```

and `templates/index.html`:

```html
{% if let Some(heading) = heading %}<h1 class="page-title">{{ heading }}</h1>
{% endif %}{% for post in posts %}<article {{ post.class }}>
	<h2 class="entry-title"><a href="{{ post.url }}">{{ post.title }}</a></h2>
	<div class="entry-meta">{{ post.date }}</div>
	<div class="entry-summary">{{ post.excerpt }}</div>
</article>
{% else %}<p>{{ nothing }}</p>
{% endfor %}
```

- `header.php` prints the head with `html("wp_head", &[])` and the body's start with `body_class` and `wp_body_open`; `footer.php` prints `html("wp_footer", &[])`. The host answers them as WordPress would: core's callbacks, the styles and scripts enqueued, and what the theme's own `wp_head` callbacks answered, in priority order
- `framed` is the sample's `get_header()` plus the body plus `get_footer()`: it renders the file each call answers (`header.php`, `footer.php`) around the body
- The sample lists `index.php`, `header.php`, `footer.php`, `single.php`, `page.php` and `404.php`. The host picked `single.php` for a post, `page.php` for a page, `404.php` for a miss and `index.php` for the front page, archives and search, as the hierarchy says
- askama drops the last newline of a template. A page that must match PHP byte for byte accounts for it
- `page::render( &template )` splices the host's `Html` back in as raw bytes, so a page is the bytes PHP prints even when they are not UTF-8

### 8. Menus

`register_nav_menus` (above) declares the location. `header.html` prints it with the host's `wp_nav_menu`, given PHP's arguments as JSON:

```rust
let menu = r#"{"theme_location":"primary","container":false,"fallback_cb":false,"echo":false}"#;
let nav = html("wp_nav_menu", &[Value::Json(menu.into())])?;
// ... nav: (!nav.0.is_empty()).then_some(nav)
```

With a menu assigned to `primary`, the front page prints:

```
<nav class="site-nav" aria-label="Primary"><ul id="menu-main" class="menu"><li id="menu-item-5" class="menu-item menu-item-type-post_type menu-item-object-page menu-item-5"><a href="http://default-install.test/?page_id=2">Sample Page</a></li>
</ul></nav>
```

With no menu assigned, `fallback_cb: false` prints nothing and `nav` is `None`. `wp_nav_menu()` runs its filters (`nav_menu_css_class`, `wp_nav_menu_items` and the rest). A custom walker class does not carry over: build the menu from the filters, or from `wp_get_nav_menu_items()`'s data. Assigning a menu to a location of a classic theme is done in the database for now, see [Installing, activating and switching](#installing-activating-and-switching).

### 9. Theme mods and the Customizer

The SDK has `theme::get_mod`, `set_mod` and `remove_mod`, and a `customize` module (`customize::add( kind, id, args_json, callbacks )` for panels, sections, settings, controls and partials). The running host serves them, and keeps what `customize::add` and `customize::remove` register (ADR 0037) for `customize_register`, with each setting's `sanitize_callback` and `validate_callback` among the `customize_sanitize_{id}` and `customize_validate_{id}` filters. `/hs-admin/customize` shows the theme's own panels, sections and controls, previews their values and saves them as mods or as the options the manifest grants. A setting changed elsewhere stays in an option, as in the sample, set with the Settings API of a plugin, the REST API or the database. [Limits and what is not served](#limits-and-what-is-not-served) lists what else is open.

Theme mods that WordPress itself writes for a classic theme, such as `nav_menu_locations`, are in `theme_mods_<stylesheet>`, and the host reads them for `wp_nav_menu()`.

### 10. Comments

On a post shown on its own, the host's `comments_template` sets up the post's comments and answers the `comments.php` to render, and prints nothing itself. The theme renders its own `comments.php` from the tags `have_comments`, `get_comments_number`, `wp_list_comments`, `the_comments_navigation` and `comment_form`, and a theme that lists no `comments.php` gets "not served". A theme that lists its comments with a callback of its own gives `wp_list_comments` the callback's number in its arguments (`"callback"` and `"end-callback"`, as integers, the discriminant of a `callbacks!` enum variant, so `Callback::Comment as i64`). The host runs it for each comment the visitor sees, with the comment (an array of `comment_ID`, `comment_post_ID`, `comment_author`, `comment_author_url`, `comment_date`, `comment_date_gmt`, `comment_content`, `comment_approved`, `comment_type`, `comment_parent` and `user_id`, never the address, IP or agent), the arguments in the order PHP's `Walker_Comment` parses them (with `has_children`) and the depth, prints the text it answers, and closes the item with `</li>` (or `</div>`) unless the end callback prints it. While it runs, `comment_ID`, `comment_author`, `comment_author_link`, `comment_author_url`, `comment_date`, `comment_time`, `comment_text`, `comment_class`, `edit_comment_link`, `comment_reply_link` (and their `get_` forms) and `get_avatar` of the comment answer for that comment, and the comment before is put back after. A callback that faults leaves core's markup for the rest of the list. The other arguments are served with a callback or without: `style`, `type`, `format`, `short_ping`, `avatar_size`, `max_depth`, `page`, `per_page`, `reverse_top_level`, `reverse_children` and `echo`; a callback that links to its comment hands its arguments on as `get_comment_link`'s second one, so the link names the right page of comments. The sample theme leaves comments out to stay small. The Twenty Twenty-One and Hello Elementor ports in the HyScribe-Extensions repository (`ports/rust/themes/`) are complete examples with comments, search forms and archives.

## A block theme, step by step

A block theme has no Rust. It is the files WordPress reads, and HyScribe reads them as data. Its templates, parts and patterns are block markup, and `theme.json` drives the global styles.

### 1. Write the files

```
hyscribe-hello-block/
  style.css           the theme's headers
  theme.json          settings and styles
  screenshot.png      1200 x 900
  templates/          index.html, single.html, page.html, 404.html
  parts/              header.html, footer.html
  patterns/           banner.php
```

- `style.css` holds only the header comment: `Theme Name`, `Author`, `Description`, `Version`, `Requires at least`, `License` and `Text Domain`. For a child, `Template:` names the parent
- `theme.json` is version 3 here: a palette, a layout width, a font family, element styles and the template parts' areas:

```json
"settings": {
	"appearanceTools": true,
	"color": { "palette": [ { "slug": "accent", "name": "Accent", "color": "#0b5cad" } ] },
	"layout": { "contentSize": "40rem", "wideSize": "64rem" }
},
"styles": {
	"elements": { "link": { "color": { "text": "var(--wp--preset--color--accent)" } } }
}
```
- `templates/*.html` are block markup and the template hierarchy applies: `index`, `single`, `page`, `404`, and the rest of WordPress's names
- `parts/header.html` and `parts/footer.html` are used with `<!-- wp:template-part {"slug":"header"} /-->`
- `patterns/*.php` are PHP files with a header comment (`Title`, `Slug`, `Categories`, `Description`) followed by block markup. HyScribe never runs PHP, so each pattern is run once, when the theme is exported, into block markup in `patterns.json`

The complete files are in Appendix C. Here is the part that matters, the index template's loop:

```html
<!-- wp:query {"queryId":0,"query":{"perPage":10,"pages":0,"offset":0,"postType":"post","order":"desc","orderBy":"date","inherit":true}} -->
<div class="wp-block-query"><!-- wp:post-template -->
<!-- wp:post-title {"isLink":true} /-->

<!-- wp:post-date /-->

<!-- wp:post-excerpt /-->
<!-- /wp:post-template -->
```

### 2. Export it

HyScribe serves a block theme from data it builds into the binary: the theme's files, and three files an export adds, `patterns.json` (the patterns, run), `styles.json` (the style partials that name block types) and `registered.json` (the block styles, pattern categories and other registrations that PHP made with the theme active). The export runs the theme in the PHP oracle, so it needs Docker and a fixture database. The steps, from the repository checkout:

```
reference/default-install/db.sh up
cp -r ../hyscribe-hello-block reference/themes/fixtures/
reference/default-install/php.sh up
reference/themes/export.sh hyscribe-hello-block
```

`php.sh` mounts each folder of `reference/themes/fixtures/` into PHP's `wp-content/themes/`, and `export.sh` writes `fixtures/themes/hyscribe-hello-block/`: the theme's files without its PHP, and the three exported files. For the sample it printed `wrote .../fixtures/themes/hyscribe-hello-block (4 templates, 2 parts)`, and `patterns.json` held the one pattern:

```json
{
    "hyscribe-hello-block/banner": {
        "title": "Hello banner",
        "content": "<!-- wp:group {\"layout\":{\"type\":\"constrained\"}} -->\n<div class=\"wp-block-group\"><!-- wp:heading -->\n<h2 class=\"wp-block-heading\">Hello from a pattern</h2> ...",
        "description": "A heading and a line under it.",
        "categories": ["banner"]
    }
}
```

Remove `php.sh` when you are done: `reference/default-install/php.sh down`.

### 3. Build it into HyScribe

The binary embeds the themes of `themes/` and, with the `fixture-themes` feature of `hyscribe-render`, those of `fixtures/themes/`. That is how HyScribe's own test child theme runs. A theme of your own goes in `fixtures/themes/`, and the feature is switched on for the build:

```
cargo build --release -p hyscribe --features hyscribe-render/fixture-themes
```

The binary now holds `hyscribe-hello-block`. Not in `themes/`: a folder there must be a theme bundled with WordPress 7.2 or pinned in `themes/pinned.tsv`, and any other stops the `hyscribe-assets` build.

### 4. Activate and check

The block theme is the active theme when the `template` and `stylesheet` options are its slug. On the fixture:

```
UPDATE wp_options SET option_value = 'hyscribe-hello-block' WHERE option_name IN ('template', 'stylesheet');
```

then `hyscribe cache flush` (the running service empties its object cache on its next read). The front page now answers with the theme's templates, parts and styles:

```
<body class="home blog wp-embed-responsive wp-theme-hyscribe-hello-block">
...
<h2 class="wp-block-post-title"><a href="http://default-install.test/?p=1" target="_self" >Hello world!</a></h2>
<div class="wp-block-post-date"><time datetime="2026-10-27T08:08:15+00:00">October 27, 2026</time></div>
...
<p class="has-text-align-center has-small-font-size wp-block-paragraph">A HyScribe Hello Block site.</p>
```

and the global styles carry the theme's `theme.json`: `--wp--preset--color--accent: #0b5cad`, `--wp--preset--font-family--serif: Georgia, 'Times New Roman', serif` and `--wp--style--global--content-size: 40rem`. A single post, a page and a 404 use `single.html`, `page.html` and `404.html`. The theme's files are served as a web server serves a theme folder: `style.css`, `theme.json`, `screenshot.png` and `templates/index.html` answer 200 and `patterns/banner.php` answers 404, as PHP is never served.

A block theme is not a package yet: HyScribe reads a block theme only when it is built in. `hyscribe theme install` refuses a `.hyx` without a component (`hyscribe-hello-block has no extension.wasm: a theme package runs its component, and block themes are served only when built into HyScribe`). A folder unpacked into `themes/` by hand without one cannot be loaded either: once activated, the site falls back to the default theme and the log says `load None: Refused(".../extension.wasm: No such file or directory")`; switch to another theme on the Themes screen.

## A child theme

A child classic theme is one component that holds the parent's code and the child's. The child crate depends on the parent's crate as a library and overrides what it needs, as PHP loads the child's `functions.php` and templates over the parent's.

```toml
[dependencies]
askama = { version = "=0.16.1", default-features = false, features = ["alloc", "derive", "config"] }
hyscribe-sdk = { path = "../HyScribe/crates/hyscribe-sdk", features = ["theme"] }
# The parent as a library: its templates and callbacks, not its exports.
hyscribe-hello-classic = { path = "../hyscribe-hello-classic", default-features = false }
```

- `default-features = false` leaves out the parent's `component` feature, so only the child exports the component. A dependency that is a `cdylib` would also need an allocator of its own, which is why the parent has no `crate-type`
- The child's `public/style.css` names the parent: `Template: hyscribe-hello-classic`. The package of the parent must be installed too, as the parent's files are served at the parent's URL. A child does not run without it, nor over a parent the registry revoked
- The child has its own `theme_mods_<child>`, never the parent's
- The manifest names the child's id and lists the hooks and options of both, since one component runs both:

```toml
[extension]
kind = "theme"
id = "hyscribe-hello-classic-child"
version = "0.1.0"
sdk = "0.10"
compatibility = "full"
license = "AGPL-3.0-or-later"

[capabilities]
options = ["hyscribe_hello_classic_accent"]

[hooks]
actions = ["after_setup_theme", "widgets_init", "wp_enqueue_scripts", "wp_head"]
filters = ["body_class"]
```

The child runs the parent's `init`, adds a callback of its own, and renders its own `404.php`. Callback numbers are one space for the component, so the child's start past the parent's:

```rust
const CHILD: u32 = 1000;

impl Plugin for Child {
    fn init() -> Result<(), String> {
        Hello::init()?;
        hooks::on_filter("body_class", Cb::BodyClass as u32 + CHILD, 10, 1).map_err(why)
    }

    fn invoke(callback: u32, args: Vec<Value>) -> Result<Value, String> {
        match callback.checked_sub(CHILD) {
            Some(own) => Cb::invoke(own, args),
            None => Hello::invoke(callback, args),
        }
    }
    // activate and deactivate: see Appendix B
}

impl Theme for Child {
    fn render(file: &str) -> Result<Vec<u8>, String> {
        match file {
            "404.php" => { /* the child's own page */ }
            _ => Hello::render(file),
        }
    }
}
```

Activated, the child changes the body class and the 404 page, and keeps everything else of the parent:

```
<body class="home blog wp-theme-hyscribe-hello-classic wp-child-theme-hyscribe-hello-classic-child hello-child">
<p class="child-note">The child theme says: try a search.</p>
```

What a child cannot do today:

- A style or script the parent enqueues is looked up in the active theme's `public/`, which is the child's. The parent's `style.css` and `hello.js` print with the child's URL (`.../hyscribe-hello-classic-child/hello.js`), and the child has no `hello.js`, so it answers 404. A child ships its own `style.css` (the parent's files are still served at the parent's URL, so the child's stylesheet can `@import` them) and its own copy of a script, or enqueues its own
- A template part the parent renders inline, such as `header.php` called from `index.php`, is the parent's unless the parent renders its parts through the theme the component exports. A parent written for a child does so by taking that theme as a type parameter, and the child overrides any part by its file name:

```rust
// The parent crate: a part is rendered by `T`, the child where there is one.
pub fn render_as<T: Theme>(file: &str) -> Result<Vec<u8>, String> {
    match file {
        "index.php" => {
            let mut page = Vec::new();
            if let Some(header) = template::get_header(None, &[]) {
                page.extend(T::render(&header)?);
            }
            page.extend(loop_html()?);
            Ok(page)
        }
        "header.php" => header(),
        other => Err(format!("{other} is not a template of the theme")),
    }
}

impl Theme for Hello {
    fn render(file: &str) -> Result<Vec<u8>, String> {
        render_as::<Hello>(file)
    }
}

// The child crate: its own header, the parent's everything else.
impl Theme for Child {
    fn render(file: &str) -> Result<Vec<u8>, String> {
        match file {
            "header.php" => child_header(),
            _ => hello::render_as::<Child>(file),
        }
    }
}
```

  A parent that calls its own functions for its parts keeps them; the child then overrides only the files the host picks from the hierarchy (`404.php`, `single.php`, `page.php`, `index.php`)
- A child block theme is files only: `Template:` names the parent and a lookup tries the child's file first and then the parent's. It runs only as an embedded theme, see above

## Supports and what the host answers

| What | In Rust | Notes |
| --- | --- | --- |
| Theme support | `theme::add_support( feature, args )`, `remove_support` | `remove_support` of `custom-header`, `custom-header-uploads` and `custom-background` is not served |
| Menu locations | `theme::register_nav_menus` | `wp_nav_menu` and `has_nav_menu` read them |
| Widget areas | `theme::register_sidebar( json )` | `is_active_sidebar` and `dynamic_sidebar` read them |
| Editor styles | `theme::add_editor_style( files )` | Files of `public/`; the block editor loads them where the theme supports `editor-styles`, at most 256 files and 4 MiB together |
| Content width | `theme::set_content_width` | Read back by `context::content_width` |
| Styles and scripts | `assets::register`, `assets::enqueue`, `add_inline`, `add_data`, `localize` | Printed in WordPress's order |
| Image sizes | `theme::add_image_size`, `set_post_thumbnail_size` | Used by uploads, the REST media routes and the media screen |
| Block styles | `theme::register_block_style` | `wp/v2/block-types` and the block editor's script list them, at most 256 a request. Under a theme package `inline_style` prints with the block's stylesheet and `style_handle` loads with the block (SDK 0.10); `style_data` is refused |
| Block patterns and their categories (SDK 0.10) | `theme::register_block_pattern`, `theme::register_block_pattern_category` | In a callback of `init` only. The markup goes in `content`; a `filePath` is refused. At most 256 of each, and 4 MiB with the block styles |
| Theme mods | `theme::get_mod`, `set_mod`, `remove_mod` | Served: `theme_mods_<stylesheet>`, as `get_theme_mod()` and its siblings read and write it |
| Customizer | `customize::add`, `customize::remove` | Served (ADR 0037): the Customizer's screen, preview and saves read what the `customize_register` callbacks add; [not supported](../../operators/not-supported.md) lists what still answers 501 |

The test host refuses the calls that are not served yet as the running host does, so a test of code that needs one fails as the page would.

Template tags the host serves by name include the loop and the conditionals, `the_title`, `the_content`, `the_excerpt`, `the_permalink`, `the_post_thumbnail`, `post_class`, `body_class`, `language_attributes`, `bloginfo`, `home_url`, `wp_head`, `wp_footer`, `wp_body_open`, `wp_nav_menu`, `has_nav_menu`, `dynamic_sidebar`, `is_active_sidebar`, `get_the_date`, `get_the_time`, `get_the_modified_date`, `get_post_class`, `previous_post_link`, `next_post_link`, `get_adjacent_post`, `get_previous_post`, `get_next_post`, `get_the_category`, `wp_get_object_terms`, `wp_get_post_terms`, `wp_get_post_categories`, `get_the_content`, `get_post_field`, `get_trackback_url`, `wp_attachment_is_image`, `get_previous_image_link`, `get_next_image_link`, `get_post_gallery`, `get_custom_header`, `get_header_image`, `the_custom_header_markup`, `get_header_video_settings`, `register_default_headers`, `unregister_default_headers`, `get_the_author`, `get_the_author_meta`, `get_author_posts_url`, `edit_post_link`, `has_category`, `get_the_category_list`, `get_the_tag_list`, `the_posts_pagination`, `the_post_navigation`, `pings_open`, `wp_unique_id`, `get_template_directory_uri`, `comment_form`, `comments_template`, `wp_link_pages`, `wp_print_inline_script_tag` and `get_search_form`. A name the host does not serve answers `SdkError::Invalid`. `wp_get_current_commenter` is one of them on purpose: it would hand a theme the commenter's name and email address from WordPress's own cookies. Call `comment_form`, which fills its fields for the visitor who sent them. The escaping functions (`esc_url`, `wp_strip_all_tags`) are host tags too, so a theme escapes host values with core's own ports.

## Testing

The SDK builds natively too, and its calls then answer from `hyscribe_sdk::test::Host`, a fresh site in memory. A theme's own Rust code is built and tested without wasm, which is how the ports reach full coverage and mutation testing.

```rust
let host = Host::<Hello>::new();
host.init().unwrap();
host.state(|state| {
    state.printed = tags.map(|(k, v)| (k.to_string(), v.as_bytes().to_vec())).into();
    state.posts = vec![Post::default()];
});
let html = String::from_utf8(host.render("index.php").unwrap()).unwrap();
```

- `Host::init()` runs the theme's `init`; registrations are taken there only, as the host takes them
- `host.state( |state| ... )` reads and fills the site: `printed` (what each template tag prints, by name, or by name and arguments), `conditionals`, `values`, `posts` (the loop), `options`, `mods`, and what the code registered: `supports`, `nav_menus`, `sidebars`, `assets`, `enqueued`, `templates`
- `host.action( "wp_head", &[] )` fires an action and answers what its callbacks print; `host.filter( hook, value, &args )` runs a filter; `host.add( hook, priority, closure )` stands in for core's or another extension's callback
- `host.render( file )` renders a template file
- `state.fails` names a call (`options.get`, `theme-setup.add-support`) that must answer `SdkError::Failed`, for the error paths; `state.unserved` holds the calls the running host does not serve yet (`hyscribe_sdk::test::UNSERVED`), refused as it refuses them
- `hyscribe_sdk::page::check_port( root )` reads the theme's folder and refuses markup that would print unescaped (see [Security](#security-and-escaping)). Call it from a test, as the sample does

The sample has ten tests and its child three:

```
running 10 tests
test tests::an_unknown_file_is_an_error ... ok
test tests::an_empty_loop_says_so ... ok
test tests::setup_adds_features_and_the_menu ... ok
test tests::init_lists_its_templates_and_hooks ... ok
test tests::a_post_shows_its_author_and_a_page_does_not ... ok
test tests::the_stylesheet_and_the_script_are_enqueued ... ok
test tests::the_accent_is_a_colour_or_the_default ... ok
test tests::the_loop_prints_each_post_escaped ... ok
test tests::the_widget_area_prints_only_when_active ... ok
test tests::the_theme_prints_no_markup_unescaped ... ok

test result: ok. 10 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out
```

The test host does not check the manifest, and it answers calls the running host does not serve. Passing tests do not prove that a call works on a site. After the tests, run the theme on a real HyScribe, as below, and look at the log.

## Building and packaging

`build.sh` builds the component, then zips the manifest, component, licence and `public/` with fixed file times, and writes the checksum beside the package:

```
cd hyscribe-hello-classic
cargo test
./build.sh dist
1f44a5f6e2c6bd461c8c3f3206d59b42f34842260bfc3b0620642ad287070d60  hyscribe-hello-classic-0.1.0.hyx
```

and for the child:

```
cd ../hyscribe-hello-classic-child
./build.sh dist
9e0bd43118790ff287bacee42c28d9062e51c269c4090006e969ea0961917283  hyscribe-hello-classic-child-0.1.0.hyx
```

- The build: `cargo rustc --release --locked --target wasm32-wasip2 --lib --crate-type cdylib` (the child: `cargo build --release --locked --target wasm32-wasip2`). The component is `target/wasm32-wasip2/release/hyscribe_hello_classic.wasm`, copied into the package as `extension.wasm`
- The zip is made with `zip -X -D -r`: no extra attributes and no folder entries. Every file has the same time, set from `SOURCE_DATE_EPOCH` (1700000000 when unset)
- The `.sha256` file is what `sha256sum` prints. Check a package with `sha256sum -c hyscribe-hello-classic-0.1.0.hyx.sha256`
- Building the same sources twice, with the same toolchain and from the same folder, gives the same bytes; the checksums above were reproduced that way. A different folder or toolchain gives other bytes (the component carries paths and compiler-assigned names), so record the checksum of the package you ship rather than expecting to rebuild it elsewhere
- A package is signed with minisign: `minisign -S -m hyscribe-hello-classic-0.1.0.hyx` writes `hyscribe-hello-classic-0.1.0.hyx.minisig` beside it. `hyscribe plugin install` and `hyscribe theme install` verify that signature against the registry's keys or `EXTENSION_TRUSTED_KEYS`; without one they install only with `--unsigned`, and say so in the line they print. Sign what you publish all the same (ADR 0024)

## Installing, activating and switching

### Install the package

`hyscribe theme install` unpacks a theme package into `themes/<id>/` of the installation (the folder `HYSCRIBE_HOME` names, or the binary's own) and keeps it in `packages/themes/<id>-<version>.hyx`, checking the checksum first:

```
$ cd dist && sha256sum -c hyscribe-hello-classic-0.1.0.hyx.sha256
$ cd .. && hyscribe theme install dist/hyscribe-hello-classic-0.1.0.hyx --unsigned
Installed theme hyscribe-hello-classic 0.1.0 into themes/hyscribe-hello-classic/, unsigned (no signature dist/hyscribe-hello-classic-0.1.0.hyx.minisig beside it).
It asks for:
  Options: hyscribe_hello_classic_accent
  Actions: after_setup_theme, widgets_init, wp_enqueue_scripts, wp_head
  limits of 50 ms a call, 250 ms a request and 16 MiB
Activate it from the Themes screen, which approves what it asks for.
```

Without a signature this site trusts, `--unsigned` installs and the line says so; with one, it names the key. A signature whose id, version or SDK is not the manifest's is refused. The command refuses a plugin package, telling you to use `hyscribe plugin install`, and refuses the id of a theme built into the binary. Installing an update of an installed theme keeps its decisions and its fault record, as a plugin's does. The lines under `It asks for:` are the grants, security sensitive hooks and limits that activating it approves; the Themes screen lists them again for a theme not yet approved. Installing never activates the theme and writes nothing to the database. A revoked version or signing key (ADR 0024) stops an installed theme loading as it does a plugin, and the site is served with Twenty Twenty-Five.

For a child, unpack the parent's package beside it. The theme loads when it is the active one, with the grants of its approval. A theme's folder must hold `approved.ext.toml`, the manifest as an administrator approved it, which the first activation on the Themes screen writes, or `grants.txt`, the decisions made since. What a new version adds, a hook included, waits until it is approved on the theme's Permissions screen, which the Themes screen links, or with `hyscribe theme grants <id>`; the theme runs on without it, unless the manifest requires it or raises its limits. A theme never approved is not served: the site is served with Twenty Twenty-Five, the Themes screen shows what waits with a link to activate the theme again, and the log says so once for each change of the theme's files: `extension <id>: load None: Refused("not approved: the site is served with Twenty Twenty-Five until the theme is activated on hs-admin's Themes screen")`.

### Activate

On the Themes screen (Appearance > Themes), the installed themes are listed from their `style.css` headers and screenshots, a theme waiting for approval shows a link to activate it, and Activate writes the approval and the `template` and `stylesheet` options as PHP's `switch_theme()` does, mapping menu locations and widget areas for a theme that registers them. Activating the child above wrote `template` = `hyscribe-hello-classic` and `stylesheet` = `hyscribe-hello-classic-child`. Switching back to Twenty Twenty-Five is the same link on its card.

HyScribe 0.2.5's Themes screen lists only the built-in themes and answers 501 to a switch away from an installed theme. On that release, do what the screen does by hand, on a development site:

```
cp hyscribe.ext.toml approved.ext.toml        # in themes/hyscribe-hello-classic/
UPDATE wp_options SET option_value = 'hyscribe-hello-classic' WHERE option_name IN ('template', 'stylesheet');
```

then `hyscribe cache flush`. HyScribe keeps an object cache of database reads and, in primary mode, a page cache (`PAGE_CACHE`, 600 seconds by default), so a change made in the database shows after a flush and the page cache's `cache/pages/` emptied, or with `PAGE_CACHE=off` while you develop.

### Check

```
$ curl -s http://127.0.0.1:8080/ | grep -E "<body|hello-accent|hello.js"
<style id="hello-accent">:root{--accent:#0b5cad}</style>
<body class="home blog wp-theme-hyscribe-hello-classic">
<script id="hyscribe-hello-classic-js" src="http://default-install.test/wp-content/themes/hyscribe-hello-classic/hello.js?ver=0.1.0"></script>

$ curl -s "http://127.0.0.1:8080/?p=1" | sed -n '/<h1/,/<\/article/p'
	<h1 class="entry-title">Hello world!</h1>
	<div class="entry-meta">October 27, 2026 / admin</div>
	<div class="entry-content">
```

A page answered 200, an unknown post answered 404 with the 404 template, `?s=hello` printed the search results through `index.php`, and the accent colour followed its option: `#c0392b` printed as it is, and a stored `red;}</style><script>x</script>` printed `#0b5cad`. Menus and widgets showed up as above.

### Remove

Switch to another theme on the Themes screen, then:

```
$ hyscribe theme delete hyscribe-hello-classic
Deleted themes/hyscribe-hello-classic/ and 2 kept package(s).
```

The command removes the theme's folder and its kept packages under `packages/themes/`, and writes nothing to the database. It refuses the active theme and its parent, naming the Themes screen, so `template` and `stylesheet` never point at a theme the site has lost, and it refuses an id that is not installed. A theme that is active when its folder goes by other means leaves the site served with Twenty Twenty-Five, with one line in the log naming the theme and saying it is not installed, until `template` and `stylesheet` name a theme the site has.

## Debugging

- The server logs to its standard output (and to `logs/` as a service). A theme that fails to load, a hook callback that fails and a fault of the theme while it renders each log a line that names the theme
- `extension <id>: load None: Refused("...")` is the component not loading: a bad or missing `extension.wasm`, a hook the manifest does not list (`Refused("SdkError::Denied(\"wp_head is not in the manifest\")")`), or imports of a newer SDK than the manifest names. The site is served by the default theme in the meantime
- `extension <id>: wp_head Some(3): Guest("...")` is a callback that answered an error. The number is the callback's place in `callbacks!` (here `Accent`, the fourth, is 3). The page still prints without what it would have printed. A call the host does not serve, such as `register_block_style`, shows as `Guest("SdkError::Failed(\"not served by this host yet\")")`
- `the theme failed: Guest("boom")` is a template's `render` answering an error: the visitor gets PHP's critical error page ("There has been a critical error on this website."), status 500
- A trap (a panic, `unreachable`, an out of bounds access) is counted: `themes/<id>/faults.txt` holds the last three faults, with the time and the call that trapped (`fault 1796964214 trap page.php`). Three within ten minutes write `disabled <time>`, when they came in the requests of people who may manage plugins; a visitor's are counted in `visitor-faults.txt` and disable nothing, so a broken theme answers its error page until an administrator has looked at the site. The request whose fault is the third still answers the error page; from the next request the site is served with Twenty Twenty-Five, with one line in the log naming the theme, saying it was disabled after three faults and that activating it again enables it. Fix the theme and activate it on the Themes screen: activation deletes `faults.txt` and approves the theme again, which enables it
- A trap's log line carries the component's backtrace, with function names while the component is not stripped
- A theme that falls back to Twenty Twenty-Five says why in one line, repeated only when the reason changes. `Refused("not approved: ...")` is a theme with neither `approved.ext.toml` nor `grants.txt`; activate it on the Themes screen. `Refused("... is required: ...")` names a permission it requires that is not approved; approve it on its Permissions screen. `Refused("not installed: the site is served with Twenty Twenty-Five")` is a folder that is gone, or a child whose parent is
- Test the failure paths natively with `state.fails`, and each template with `host.render`

## Limits and what is not served

- Time: one call 50 ms and one request's calls 250 ms of the theme's own CPU time, by default; the manifest's `[limits]` can raise `call_ms` to 500 and `request_ms` to 2,000. Time spent in host calls (`the_content` of ten posts) is the host's, not the theme's. A call that overruns is a timeout, which counts towards disabling the theme
- Memory: 16 MiB for an instance, up to 64 with `memory_mib`
- A theme gets two instances per request: one runs `render`, the other answers the hooks the templates fire. State shared between a template and a callback goes through the host (options, the loop), not through memory of the instance
- Not served by the running host: `remove_theme_support` of `custom-header`, `custom-header-uploads` and `custom-background`; a block style's `style_data`; a custom `Walker`; `register_widget()` classes. Each answers `Failed("not served by this host yet")` and logs it
- Not covered by the guide's themes: comments, archive titles and pagination, and a `theme.json` for a classic theme
- A block theme of your own needs a build of HyScribe, and a package without a component cannot be loaded
- The Customizer's theme browser, selective refresh, scheduled changesets and the preview of another theme (Appearance > Customize, Menus and Widgets are served)

## Security and escaping

- A template prints host text through `Esc`, which is `esc_html()`: `get_the_title` of `<script>alert(1)</script> & "q"` prints as `&lt;script&gt;alert(1)&lt;/script&gt; &#038; &#8220;q&#8221;`. The block theme's `post-title` block prints the title as WordPress's block does, without escaping, because WordPress sanitises a title when it is saved. A title written straight into the database, as the test did, shows the difference
- `page::Html` is the only value a template prints raw, and only the SDK makes one (from a host tag, `page::print`). Do not turn your own strings into `Html`
- `check_port` refuses, in `templates/`, askama's `safe` filter and the marker characters the SDK uses, and in `src/`, `Safe`, `HtmlSafe`, `MaybeSafe` and a template's own `escape=`. Keep it in your tests
- Validate what you take from the database before it goes into a page: the accent colour above is `#` and 3 or 6 hexadecimal digits or the default
- Ask for the least in the manifest: only the options and hooks the theme uses. The Themes screen shows the grants before activation, and a new version that asks for more needs activating again
- No `unsafe`: the sample sets `unsafe_code = "deny"`, allowing it only in the component module the `theme!` macro writes for wasm
- `public/` is public: scripts and styles only, no keys and no private data. The host serves no PHP and nothing outside `public/`
- A theme cannot reach files, the network or other tables. It reads the page through the host's tags, and an `[http]` or `[database]` grant, where it needs one, is shown to the administrator
- Security comes first in HyScribe; see [SECURITY_MODEL.md](../../SECURITY_MODEL.md)

## Troubleshooting

| Symptom | Cause | Fix |
| --- | --- | --- |
| `error: a theme package: install it with hyscribe theme install` (0.2.5: `error: not a plugin package`) | `hyscribe plugin install` takes plugins only | Install the theme package with `hyscribe theme install <file>` |
| `error: ... is the active theme or its parent: switch to another theme on the Themes screen first; nothing was changed` | `hyscribe theme delete` refuses what the site serves | Switch to another theme on the Themes screen, then delete |
| The site shows Twenty Twenty-Five after activating | The component did not load or the theme is not approved | Read the log; check `extension.wasm` and the manifest's hooks; activate the theme again on the Themes screen if it waits for approval |
| The active theme's pages are served by Twenty Twenty-Five, the log says it was disabled after three faults | Three traps within ten minutes | Fix the theme and activate it on the Themes screen, which deletes `themes/<id>/faults.txt` and approves it again |
| The Themes screen answers 501 to every switch | The active theme's folder is gone, or on 0.2.5 the active theme is an installed one | Set `template` and `stylesheet` to a theme the site has, in the database |
| A database change does not show | The object cache and the page cache | `hyscribe cache flush`, empty `cache/pages/`, or `PAGE_CACHE=off` |
| `Refused("SdkError::Denied(...)")` naming a hook | The theme adds a hook the manifest does not list | Add it under `[hooks]` and package again |
| The child's CSS or script from the parent is a 404 | A parent's assets resolve under the child's URL | Ship the file in the child's `public/` |
| A build fails with `no global memory allocator found` | A dependency built as a `cdylib` | Give the parent no `crate-type` and build its component with `cargo rustc --crate-type cdylib` |
| Login answers 500 with an empty body | `.env` has no `AUTH_KEY`, `SECURE_AUTH_KEY`, `LOGGED_IN_KEY`, `NONCE_KEY` or the four salts | Give the keys values, see [configuration.md](../../operators/configuration.md) |
| The page ends a newline short of PHP's | askama drops the last newline of a template | Account for it where the template is rendered |

## Where to go next

- [EXTENSIONS.md](../../EXTENSIONS.md): the extension model, the manifest and the SDK surface
- [docs/extensions/README.md](../README.md): the index of extension guides by language
- [Plugin guide](plugins.md): writing a plugin, the same SDK without the `theme` world
- ADR 0023 ([classic themes](../../adr/0023-classic-themes.md)), ADR 0022 ([the extension host](../../adr/0022-extension-host.md)) and ADR 0024 ([registry and package signing](../../adr/0024-registry-and-package-signing.md))
- The Twenty Twenty-One and Hello Elementor ports, in the HyScribe-Extensions repository under `ports/rust/themes/`, are complete classic themes with comments, archives, search and a build script that packages the original's files

## Appendix A: hyscribe-hello-classic

The full source of the classic theme, as built, tested and run for this guide. `Cargo.lock` is made by `cargo generate-lockfile`; `dist/` and `target/` are build output.

#### Cargo.toml

```toml
# SPDX-License-Identifier: AGPL-3.0-or-later
[package]
name = "hyscribe-hello-classic"
description = "A small classic theme for HyScribe, with its templates in Rust"
version = "0.1.0"
edition = "2024"
license = "AGPL-3.0-or-later"
publish = false

[features]
# The component's exports. A child theme builds this crate as a library
# without them, and exports its own.
default = ["component"]
component = []

# No `[lib] crate-type`: a child theme depends on this crate, and a dependency
# built as a cdylib too would need an allocator of its own. build.sh makes the
# component with `cargo rustc --crate-type cdylib`.

[dependencies]
# `config` reads askama.toml, where the SDK's escaper is named.
askama = { version = "=0.16.1", default-features = false, features = ["alloc", "derive", "config"] }
# Until the SDK is published: a checkout of HyScribe beside this folder.
hyscribe-sdk = { path = "../HyScribe/crates/hyscribe-sdk", features = ["theme"] }

[lints.rust]
unsafe_code = "deny"
```

#### askama.toml

```toml
# SPDX-License-Identifier: AGPL-3.0-or-later
# Every value a template prints goes through the SDK's esc_html().
[general]
dirs = ["templates"]

[[escaper]]
path = "::hyscribe_sdk::page::Esc"
extensions = ["html"]
```

#### hyscribe.ext.toml

```toml
# SPDX-License-Identifier: AGPL-3.0-or-later
# A theme's name, author and description are read from public/style.css.
[extension]
kind = "theme"
id = "hyscribe-hello-classic"
version = "0.1.0"
sdk = "0.10"
compatibility = "full"
license = "AGPL-3.0-or-later"

[capabilities]
options = ["hyscribe_hello_classic_accent"]

[hooks]
actions = ["after_setup_theme", "widgets_init", "wp_enqueue_scripts", "wp_head"]
```

#### build.sh

```sh
#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Builds the theme into hyscribe-hello-classic-<version>.hyx and its
# .sha256 file. Needs the wasm32-wasip2 target (rustup target add
# wasm32-wasip2), zip and sha256sum:
#   build.sh [out folder]   (dist/ by default)
# The same sources, toolchain and folder give the same package: every file in
# it gets the same time. The checksum is written beside it.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
out=${1:-$here/dist}
slug=hyscribe-hello-classic
version=$(sed -n 's/^version = "\(.*\)"/\1/p' "$here/hyscribe.ext.toml" | head -n 1)
cd "$here"
# `cargo rustc`, because the crate is a library a child theme can depend on:
# only here is it built as a component.
cargo rustc --quiet --release --locked --target wasm32-wasip2 --lib --crate-type cdylib
target=${CARGO_TARGET_DIR:-$here/target}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cp hyscribe.ext.toml LICENSE "$work/"
cp "$target/wasm32-wasip2/release/hyscribe_hello_classic.wasm" "$work/extension.wasm"
cp -r public "$work/public"
# A fixed time on every file, so the same sources give the same package.
find "$work" -exec touch -h -d "@${SOURCE_DATE_EPOCH:-1700000000}" {} +
mkdir -p "$out"
hyx="$(cd "$out" && pwd)/$slug-$version.hyx"
rm -f "$hyx"
# No folder entries and no extra attributes: only the files.
(cd "$work" && zip -q -X -D -r "$hyx" hyscribe.ext.toml extension.wasm LICENSE public)
(cd "$out" && sha256sum "$(basename "$hyx")" | tee "$(basename "$hyx").sha256")
```

#### LICENSE

```
GNU AFFERO GENERAL PUBLIC LICENSE, version 3 or later. See https://www.gnu.org/licenses/agpl-3.0.html
```

#### src/lib.rs

```rust
// SPDX-License-Identifier: AGPL-3.0-or-later

//! HyScribe Hello Classic: a small classic theme. `functions.php` is the
//! callbacks below, and its template files are askama templates rendered
//! by `templates`.

#![cfg_attr(target_arch = "wasm32", no_std)]

extern crate alloc;

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use hyscribe_sdk::assets::{self, Asset, AssetKind};
use hyscribe_sdk::theme::{self, TemplateFile};
use hyscribe_sdk::{Plugin, SdkError, Theme, Value, hooks, options};

mod templates;

/// The theme's version, which versions its stylesheet's URL.
pub const VERSION: &str = "0.1.0";

/// The accent colour the theme uses until its option says one.
const ACCENT: &str = "#0b5cad";

/// The option that holds the accent colour; the manifest grants it.
const ACCENT_OPTION: &str = "hyscribe_hello_classic_accent";

/// The PHP files the host's template hierarchy picks from.
const FILES: [&str; 6] = [
    "index.php",
    "header.php",
    "footer.php",
    "single.php",
    "page.php",
    "404.php",
];

hyscribe_sdk::callbacks! {
    enum Cb {
        Setup => setup,
        Widgets => widgets,
        Styles => styles,
        Accent => accent,
    }
}

/// The theme.
pub struct Hello;

type Answer = Result<Value, String>;

pub fn why(error: SdkError) -> String {
    format!("{error:?}")
}

/// `after_setup_theme`: the features and the menu location.
fn setup(_: Vec<Value>) -> Answer {
    let html5 = r#"["search-form","comment-form","comment-list","gallery","caption","style","script"]"#;
    theme::add_support("title-tag", &[]).map_err(why)?;
    theme::add_support("post-thumbnails", &[]).map_err(why)?;
    theme::add_support("automatic-feed-links", &[]).map_err(why)?;
    theme::add_support("html5", &[Value::Json(html5.into())]).map_err(why)?;
    theme::register_nav_menus(&[("primary", "Primary menu")]).map_err(why)?;
    Ok(Value::Null)
}

/// `widgets_init`: the one widget area, printed after the main column.
fn widgets(_: Vec<Value>) -> Answer {
    let args = r#"{"name":"Sidebar","id":"sidebar-1","before_widget":"<section id=\"%1$s\" class=\"widget %2$s\">","after_widget":"</section>","before_title":"<h2 class=\"widget-title\">","after_title":"</h2>"}"#;
    theme::register_sidebar(args).map(|_| Value::Null).map_err(why)
}

/// `wp_enqueue_scripts`: `public/style.css` in the head and `public/hello.js`
/// in the footer, served at `/wp-content/themes/hyscribe-hello-classic/`.
fn styles(_: Vec<Value>) -> Answer {
    let asset = |kind, src: &str, placement: &str| Asset {
        kind,
        handle: "hyscribe-hello-classic".into(),
        src: src.into(),
        deps: Vec::new(),
        version: Some(VERSION.into()),
        placement: placement.into(),
    };
    assets::register(&asset(AssetKind::Style, "style.css", "all")).map_err(why)?;
    assets::enqueue(AssetKind::Style, "hyscribe-hello-classic").map_err(why)?;
    // A script's placement is `true` for the footer.
    assets::register(&asset(AssetKind::Script, "hello.js", "true")).map_err(why)?;
    assets::enqueue(AssetKind::Script, "hyscribe-hello-classic").map_err(why)?;
    Ok(Value::Null)
}

/// Whether `colour` is `#` and three or six hexadecimal digits: the only
/// shape that goes into the stylesheet.
pub(crate) fn is_colour(colour: &str) -> bool {
    let digits = colour.strip_prefix('#').unwrap_or_default();
    matches!(digits.len(), 3 | 6) && digits.bytes().all(|b| b.is_ascii_hexdigit())
}

/// `wp_head`: the accent colour, from the theme's option.
fn accent(_: Vec<Value>) -> Answer {
    let chosen = options::get(ACCENT_OPTION).map_err(why)?;
    let chosen = chosen.as_ref().and_then(Value::text).unwrap_or(ACCENT);
    let colour = if is_colour(chosen) { chosen } else { ACCENT };
    Ok(Value::Text(format!(
        "<style id=\"hello-accent\">:root{{--accent:{colour}}}</style>\n"
    )))
}

impl Plugin for Hello {
    fn init() -> Result<(), String> {
        hooks::on_action("after_setup_theme", Cb::Setup, 10, 0).map_err(why)?;
        hooks::on_action("widgets_init", Cb::Widgets, 10, 0).map_err(why)?;
        hooks::on_action("wp_enqueue_scripts", Cb::Styles, 10, 0).map_err(why)?;
        hooks::on_action("wp_head", Cb::Accent, 10, 0).map_err(why)?;
        let files: Vec<TemplateFile> = FILES
            .iter()
            .map(|file| TemplateFile {
                file: (*file).into(),
                name: None,
                post_types: Vec::new(),
            })
            .collect();
        theme::templates(&files).map_err(why)
    }

    fn activate() -> Result<(), String> {
        Ok(())
    }

    fn deactivate() -> Result<(), String> {
        Ok(())
    }

    fn invoke(callback: u32, args: Vec<Value>) -> Result<Value, String> {
        Cb::invoke(callback, args)
    }
}

impl Theme for Hello {
    fn render(file: &str) -> Result<Vec<u8>, String> {
        templates::render(file)
    }
}

/// The component's exports, written by the SDK for wasm32 only.
#[cfg(all(target_arch = "wasm32", feature = "component"))]
#[allow(unsafe_code)]
mod component {
    hyscribe_sdk::theme!(super::Hello);
}

#[cfg(test)]
mod tests;
```

#### src/templates.rs

```rust
// SPDX-License-Identifier: AGPL-3.0-or-later

//! The theme's template files. Each function does what the PHP file would
//! do: it asks the host for the page's pieces in order, then renders the
//! askama template of the same name. The host picks the file, by WordPress's
//! template hierarchy over the files `Hello::init` listed, and calls `render`.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use askama::Template;
use hyscribe_sdk::page::{self, Html, Text};
use hyscribe_sdk::{Value, template};

use crate::why;

type Made = Result<Vec<u8>, String>;

/// Renders the template file `file`.
pub(crate) fn render(file: &str) -> Made {
    match file {
        "index.php" => index(),
        "single.php" | "page.php" => single(),
        "404.php" => not_found(),
        "header.php" => header(),
        "footer.php" => footer(),
        _ => Err(format!("no template {file}")),
    }
}

fn text(text: &str) -> Value {
    Value::Text(text.into())
}

/// A tag that prints markup: `Html` is the only value a template prints
/// unescaped.
fn html(name: &str, args: &[Value]) -> Result<Html, String> {
    page::print(name, args).map_err(why)
}

/// A tag that answers text, which the template escapes.
fn plain(name: &str, args: &[Value]) -> Result<Text, String> {
    template::print(name, args).map(Text).map_err(why)
}

fn is(name: &str, args: &[Value]) -> Result<bool, String> {
    template::is(name, args).map_err(why)
}

/// The file `get_header()` or `get_footer()` found,
/// rendered; nothing when the theme has none.
fn part(found: Option<String>) -> Made {
    found.map_or(Ok(Vec::new()), |file| render(&file))
}

/// The page around `body`: header, body, footer.
fn framed(body: Made) -> Made {
    let mut page = part(template::get_header(None, &[]))?;
    page.extend(body?);
    page.extend(part(template::get_footer(None, &[]))?);
    Ok(page)
}

struct Entry {
    class: Html,
    url: Text,
    title: Text,
    date: Text,
    excerpt: Html,
}

#[derive(Template)]
#[template(path = "index.html")]
struct Index {
    heading: Option<Text>,
    posts: Vec<Entry>,
    nothing: String,
}

/// `index.php`: the loop, for the posts page, archives and search results.
fn index() -> Made {
    let mut posts = Vec::new();
    while template::have_posts() {
        template::the_post();
        posts.push(Entry {
            class: html("post_class", &[])?,
            url: plain("get_permalink", &[])?,
            title: plain("get_the_title", &[])?,
            date: plain("get_the_date", &[])?,
            excerpt: html("the_excerpt", &[])?,
        });
    }
    let heading = match is("is_search", &[])? {
        true => Some(plain("get_search_query", &[])?),
        false => None,
    };
    let nothing = String::from("Nothing here yet.");
    framed(page::render(&Index { heading, posts, nothing }))
}

struct Meta {
    date: Text,
    author: Text,
}

#[derive(Template)]
#[template(path = "single.html")]
struct Single {
    class: Html,
    title: Text,
    meta: Option<Meta>,
    content: Html,
    link_pages: Html,
}

/// `single.php` and `page.php`: one post, with its date and author unless it
/// is a page.
fn single() -> Made {
    let mut body = Vec::new();
    while template::have_posts() {
        template::the_post();
        let meta = match is("is_page", &[])? {
            true => None,
            false => Some(Meta {
                date: plain("get_the_date", &[])?,
                author: plain("get_the_author", &[])?,
            }),
        };
        let post = Single {
            class: html("post_class", &[])?,
            title: plain("get_the_title", &[])?,
            meta,
            content: html("the_content", &[])?,
            link_pages: html("wp_link_pages", &[])?,
        };
        body.extend(page::render(&post)?);
    }
    framed(Ok(body))
}

#[derive(Template)]
#[template(path = "404.html")]
struct NotFound {
    title: String,
    text: String,
    form: Html,
}

/// `404.php`.
fn not_found() -> Made {
    let page = NotFound {
        title: "Nothing was found".into(),
        text: "Try a search.".into(),
        form: html("get_search_form", &[])?,
    };
    framed(page::render(&page))
}

#[derive(Template)]
#[template(path = "header.html")]
struct Header {
    language: Html,
    charset: Html,
    head: Html,
    body_class: Html,
    body_open: Html,
    home: Text,
    name: Text,
    nav: Option<Html>,
}

/// `header.php`: the document's start, `wp_head()` and the primary menu.
fn header() -> Made {
    let menu = r#"{"theme_location":"primary","container":false,"fallback_cb":false,"echo":false}"#;
    let nav = html("wp_nav_menu", &[Value::Json(menu.into())])?;
    let page = Header {
        language: html("language_attributes", &[])?,
        charset: html("bloginfo", &[text("charset")])?,
        head: html("wp_head", &[])?,
        body_class: html("body_class", &[])?,
        body_open: html("wp_body_open", &[])?,
        home: plain("home_url", &[text("/")])?,
        name: plain("get_bloginfo", &[text("name")])?,
        nav: (!nav.0.is_empty()).then_some(nav),
    };
    page::render(&page)
}

#[derive(Template)]
#[template(path = "footer.html")]
struct Footer {
    sidebar: Option<Html>,
    name: Text,
    footer: Html,
}

/// `footer.php`: the widget area, the footer line and `wp_footer()`.
fn footer() -> Made {
    let sidebar = [text("sidebar-1")];
    let active = is("is_active_sidebar", &sidebar)?;
    let page = Footer {
        sidebar: if active { Some(html("dynamic_sidebar", &sidebar)?) } else { None },
        name: plain("get_bloginfo", &[text("name")])?,
        footer: html("wp_footer", &[])?,
    };
    page::render(&page)
}
```

#### src/tests.rs

```rust
// SPDX-License-Identifier: AGPL-3.0-or-later

//! The theme against the SDK's test host: what its callbacks register and
//! what its templates print, given what the host's tags answer.

use hyscribe_sdk::query::Post;
use hyscribe_sdk::test::Host;

use super::*;

fn text(s: &str) -> Value {
    Value::Text(s.into())
}

/// A host with the theme initialised and a page's tags answered.
fn fresh() -> Host<Hello> {
    let host = Host::<Hello>::new();
    host.init().unwrap();
    host.state(|state| {
        let tags = [
            ("language_attributes", "lang=\"en-US\""),
            ("bloginfo", "UTF-8"),
            ("wp_head", "<meta name=\"head\">\n"),
            ("body_class", "class=\"home\""),
            ("wp_body_open", ""),
            ("home_url", "http://x.test/"),
            ("get_bloginfo", "Tom & Jerry"),
            ("wp_nav_menu", "<ul><li>Home</li></ul>"),
            ("wp_footer", "<script></script>\n"),
            ("post_class", "class=\"post-1\""),
            ("get_permalink", "http://x.test/?p=1"),
            ("get_the_title", "<b>Hi</b>"),
            ("get_the_date", "December 11, 2026"),
            ("get_the_author", "Ada"),
            ("the_excerpt", "<p>Short</p>\n"),
            ("the_content", "<p>Long</p>\n"),
            ("wp_link_pages", ""),
            ("get_search_form", "<form role=\"search\"></form>"),
        ];
        state.printed = tags.map(|(k, v)| (k.to_string(), v.as_bytes().to_vec())).into();
        state.posts = vec![Post::default()];
    });
    host
}

fn page(host: &Host<Hello>, file: &str) -> String {
    String::from_utf8(host.render(file).unwrap()).unwrap()
}

#[test]
fn init_lists_its_templates_and_hooks() {
    let host = fresh();
    let files = host.state(|state| state.templates.len());
    assert_eq!(files, FILES.len());
    let hooks = host.state(|state| state.hooks());
    let names: Vec<&str> = hooks.iter().map(|h| h.hook.as_str()).collect();
    assert_eq!(
        names,
        ["after_setup_theme", "widgets_init", "wp_enqueue_scripts", "wp_head"]
    );
}

#[test]
fn setup_adds_features_and_the_menu() {
    let host = fresh();
    host.action("after_setup_theme", &[]);
    host.state(|state| {
        let features: Vec<&str> = state.supports.iter().map(|(f, _)| f.as_str()).collect();
        assert_eq!(features, ["title-tag", "post-thumbnails", "automatic-feed-links", "html5"]);
        assert_eq!(state.nav_menus, [("primary".into(), "Primary menu".into())]);
    });
    host.action("widgets_init", &[]);
    host.state(|state| assert!(state.sidebars[0].contains("sidebar-1")));
}

#[test]
fn the_stylesheet_and_the_script_are_enqueued() {
    let host = fresh();
    host.action("wp_enqueue_scripts", &[]);
    host.state(|state| {
        let srcs: Vec<&str> = state.assets.iter().map(|a| a.src.as_str()).collect();
        assert_eq!(srcs, ["style.css", "hello.js"]);
        assert_eq!(state.assets[1].placement, "true");
        assert_eq!(state.enqueued.len(), 2);
    });
}

#[test]
fn the_accent_is_a_colour_or_the_default() {
    for (stored, printed) in [
        (None, "#0b5cad"),
        (Some("#c0392b"), "#c0392b"),
        (Some("#fff"), "#fff"),
        (Some("red;}</style><script>"), "#0b5cad"),
        (Some("#12"), "#0b5cad"),
    ] {
        let host = fresh();
        if let Some(colour) = stored {
            host.state(|state| state.options.insert(ACCENT_OPTION.into(), text(colour)));
        }
        let head = host.action("wp_head", &[]);
        assert!(head.contains(&format!("--accent:{printed}}}")), "{stored:?}: {head}");
    }
}

#[test]
fn the_loop_prints_each_post_escaped() {
    let host = fresh();
    let html = page(&host, "index.php");
    assert!(html.starts_with("<!doctype html>\n<html lang=\"en-US\">"));
    assert!(html.contains("<meta name=\"head\">"));
    assert!(html.contains("<a href=\"http://x.test/?p=1\">&lt;b&gt;Hi&lt;/b&gt;</a>"), "{html}");
    assert!(html.contains("<p>Short</p>"));
    assert!(html.contains("Tom &amp; Jerry"));
    assert!(html.ends_with("</html>"));
}

#[test]
fn an_empty_loop_says_so() {
    let host = fresh();
    host.state(|state| state.posts.clear());
    assert!(page(&host, "index.php").contains("Nothing here yet."));
}

#[test]
fn a_post_shows_its_author_and_a_page_does_not() {
    let host = fresh();
    assert!(page(&host, "single.php").contains("December 11, 2026 / Ada"));
    let host = fresh();
    host.state(|state| state.conditionals.insert("is_page".into()));
    let html = page(&host, "page.php");
    assert!(!html.contains("Ada") && html.contains("<p>Long</p>"));
}

#[test]
fn the_widget_area_prints_only_when_active() {
    let host = fresh();
    assert!(!page(&host, "index.php").contains("widget-area"));
    let host = fresh();
    host.state(|state| {
        state.conditionals.insert("is_active_sidebar".into());
        state.printed.insert("dynamic_sidebar".into(), b"<section>W</section>".to_vec());
    });
    assert!(page(&host, "index.php").contains("<aside class=\"widget-area\">\n<section>W</section></aside>"));
}

#[test]
fn an_unknown_file_is_an_error() {
    assert!(fresh().render("nope.php").is_err());
}

#[test]
fn the_theme_prints_no_markup_unescaped() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    assert_eq!(hyscribe_sdk::page::check_port(root), Ok(()));
}
```

#### templates/header.html

```html
<!doctype html>
<html {{ language }}>
<head>
<meta charset="{{ charset }}">
<meta name="viewport" content="width=device-width, initial-scale=1">
{{ head }}</head>
<body {{ body_class }}>
{{ body_open }}<header class="site-header">
	<p class="site-title"><a href="{{ home }}" rel="home">{{ name }}</a></p>
{% if let Some(nav) = nav %}	<nav class="site-nav" aria-label="Primary">{{ nav }}</nav>
{% endif %}</header>
<main class="site-main">
```

#### templates/footer.html

```html
</main>
{% if let Some(sidebar) = sidebar %}<aside class="widget-area">
{{ sidebar }}</aside>
{% endif %}<footer class="site-footer">
	<p>{{ name }}</p>
</footer>
{{ footer }}</body>
</html>
```

#### templates/index.html

```html
{% if let Some(heading) = heading %}<h1 class="page-title">{{ heading }}</h1>
{% endif %}{% for post in posts %}<article {{ post.class }}>
	<h2 class="entry-title"><a href="{{ post.url }}">{{ post.title }}</a></h2>
	<div class="entry-meta">{{ post.date }}</div>
	<div class="entry-summary">{{ post.excerpt }}</div>
</article>
{% else %}<p>{{ nothing }}</p>
{% endfor %}
```

#### templates/single.html

```html
<article {{ class }}>
	<h1 class="entry-title">{{ title }}</h1>
{% if let Some(meta) = meta %}	<div class="entry-meta">{{ meta.date }} / {{ meta.author }}</div>
{% endif %}	<div class="entry-content">
{{ content }}{{ link_pages }}	</div>
</article>
```

#### templates/404.html

```html
<h1 class="page-title">{{ title }}</h1>
<p>{{ text }}</p>
{{ form }}
```

#### public/style.css

```css
/*
Theme Name: HyScribe Hello Classic
Theme URI: https://hyscribe.org/
Author: NetTantra Technologies
Description: A small classic theme for HyScribe, with its templates written in Rust.
Version: 0.1.0
Requires at least: 7.0
Requires PHP: 8.1
License: AGPL-3.0-or-later
Text Domain: hyscribe-hello-classic
*/

:root { --accent: #0b5cad; }
body { margin: 0; font: 18px/1.6 Georgia, serif; color: #222; background: #fff; }
a { color: var(--accent); }
.site-header, .site-footer, .site-main { max-width: 42rem; margin: 0 auto; padding: 1rem; }
.site-title { margin: 0; font-size: 1.6rem; }
.site-nav ul { display: flex; gap: 1rem; list-style: none; padding: 0; }
.entry-title { margin-bottom: .2rem; }
.entry-meta { color: #666; font-size: .85rem; }
.widget-title { font-size: 1rem; }
```

#### public/hello.js

```js
document.documentElement.classList.add('js');
```

`public/screenshot.png` is a 1200 by 900 image. The one used here is a flat blue field, made with Python:

```python
import struct, zlib
w, h = 1200, 900
raw = b''.join(b'\x00' + bytes([11, 92, 173]) * w for _ in range(h))
def chunk(kind, data):
    body = struct.pack('>I', len(data)) + kind + data
    return body + struct.pack('>I', zlib.crc32(kind + data))
header = struct.pack('>IIBBBBB', w, h, 8, 2, 0, 0, 0)
png = b'\x89PNG\r\n\x1a\n' + chunk(b'IHDR', header) + chunk(b'IDAT', zlib.compress(raw, 9)) + chunk(b'IEND', b'')
open('public/screenshot.png', 'wb').write(png)
```

## Appendix B: hyscribe-hello-classic-child

The child theme. It has the parent's `LICENSE`, and its `build.sh` is the parent's with the child's names.

#### Cargo.toml

```toml
# SPDX-License-Identifier: AGPL-3.0-or-later
[package]
name = "hyscribe-hello-classic-child"
description = "A child of HyScribe Hello Classic"
version = "0.1.0"
edition = "2024"
license = "AGPL-3.0-or-later"
publish = false

[lib]
crate-type = ["cdylib", "rlib"]

[dependencies]
askama = { version = "=0.16.1", default-features = false, features = ["alloc", "derive", "config"] }
hyscribe-sdk = { path = "../HyScribe/crates/hyscribe-sdk", features = ["theme"] }
# The parent as a library: its templates and callbacks, not its exports.
hyscribe-hello-classic = { path = "../hyscribe-hello-classic", default-features = false }

[lints.rust]
unsafe_code = "deny"
```

#### askama.toml

```toml
# SPDX-License-Identifier: AGPL-3.0-or-later
# Every value a template prints goes through the SDK's esc_html().
[general]
dirs = ["templates"]

[[escaper]]
path = "::hyscribe_sdk::page::Esc"
extensions = ["html"]
```

#### hyscribe.ext.toml

```toml
# SPDX-License-Identifier: AGPL-3.0-or-later
# The child declares what the parent and the child both use.
[extension]
kind = "theme"
id = "hyscribe-hello-classic-child"
version = "0.1.0"
sdk = "0.10"
compatibility = "full"
license = "AGPL-3.0-or-later"

[capabilities]
options = ["hyscribe_hello_classic_accent"]

[hooks]
actions = ["after_setup_theme", "widgets_init", "wp_enqueue_scripts", "wp_head"]
filters = ["body_class"]
```

#### build.sh

```sh
#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Builds the child theme into hyscribe-hello-classic-child-<version>.hyx and
# its .sha256 file, as the parent's build.sh does. Needs the wasm32-wasip2
# target, zip and sha256sum:
#   build.sh [out folder]   (dist/ by default)
set -eu
here=$(cd "$(dirname "$0")" && pwd)
out=${1:-$here/dist}
slug=hyscribe-hello-classic-child
version=$(sed -n 's/^version = "\(.*\)"/\1/p' "$here/hyscribe.ext.toml" | head -n 1)
cd "$here"
cargo build --quiet --release --locked --target wasm32-wasip2
target=${CARGO_TARGET_DIR:-$here/target}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cp hyscribe.ext.toml LICENSE "$work/"
cp "$target/wasm32-wasip2/release/hyscribe_hello_classic_child.wasm" "$work/extension.wasm"
cp -r public "$work/public"
find "$work" -exec touch -h -d "@${SOURCE_DATE_EPOCH:-1700000000}" {} +
mkdir -p "$out"
hyx="$(cd "$out" && pwd)/$slug-$version.hyx"
rm -f "$hyx"
(cd "$work" && zip -q -X -D -r "$hyx" hyscribe.ext.toml extension.wasm LICENSE public)
(cd "$out" && sha256sum "$(basename "$hyx")" | tee "$(basename "$hyx").sha256")
```

#### src/lib.rs

```rust
// SPDX-License-Identifier: AGPL-3.0-or-later

//! A child of HyScribe Hello Classic, built into one component with its
//! parent: the parent's hooks and templates, and the child's own over them.

#![cfg_attr(target_arch = "wasm32", no_std)]

extern crate alloc;

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use hyscribe_hello_classic::{Hello, why};
use hyscribe_sdk::page::{self, Html};
use hyscribe_sdk::{Plugin, Theme, Value, hooks};

use askama::Template;

hyscribe_sdk::callbacks! {
    enum Cb {
        BodyClass => body_class,
    }
}

/// The child's callback numbers start here, past the parent's.
const CHILD: u32 = 1000;

/// `body_class`: the child's class after the parent's and core's.
fn body_class(args: Vec<Value>) -> Result<Value, String> {
    let classes = args.into_iter().next().unwrap_or(Value::Null);
    Ok(match classes {
        Value::Json(list) if list.ends_with(']') => {
            let open = list.strip_suffix(']').unwrap_or_default();
            let comma = if open.ends_with('[') { "" } else { "," };
            Value::Json(format!("{open}{comma}\"hello-child\"]"))
        }
        other => other,
    })
}

/// The theme: the parent's, extended.
pub struct Child;

impl Plugin for Child {
    fn init() -> Result<(), String> {
        Hello::init()?;
        hooks::on_filter("body_class", Cb::BodyClass as u32 + CHILD, 10, 1).map_err(why)
    }

    fn activate() -> Result<(), String> {
        Hello::activate()
    }

    fn deactivate() -> Result<(), String> {
        Hello::deactivate()
    }

    fn invoke(callback: u32, args: Vec<Value>) -> Result<Value, String> {
        match callback.checked_sub(CHILD) {
            Some(own) => Cb::invoke(own, args),
            None => Hello::invoke(callback, args),
        }
    }
}

#[derive(Template)]
#[template(path = "404.html")]
struct NotFound {
    title: String,
    text: String,
    form: Html,
}

impl Theme for Child {
    fn render(file: &str) -> Result<Vec<u8>, String> {
        match file {
            "404.php" => {
                let page = NotFound {
                    title: "Nothing was found".into(),
                    text: "The child theme says: try a search.".into(),
                    form: page::print("get_search_form", &[]).map_err(why)?,
                };
                let mut out = Vec::new();
                out.extend(Hello::render("header.php")?);
                out.extend(page::render(&page)?);
                out.extend(Hello::render("footer.php")?);
                Ok(out)
            }
            _ => Hello::render(file),
        }
    }
}

#[cfg(target_arch = "wasm32")]
#[allow(unsafe_code)]
mod component {
    hyscribe_sdk::theme!(super::Child);
}

#[cfg(test)]
mod tests {
    use hyscribe_sdk::test::Host;

    use super::*;

    fn fresh() -> Host<Child> {
        let host = Host::<Child>::new();
        host.init().unwrap();
        host.state(|state| {
            let tags = [
                ("language_attributes", ""),
                ("bloginfo", "UTF-8"),
                ("wp_head", ""),
                ("body_class", ""),
                ("wp_body_open", ""),
                ("home_url", "http://x.test/"),
                ("get_bloginfo", "Site"),
                ("wp_nav_menu", ""),
                ("wp_footer", ""),
                ("get_search_form", "<form></form>"),
            ];
            state.printed = tags.map(|(k, v)| (k.to_string(), v.as_bytes().to_vec())).into();
        });
        host
    }

    #[test]
    fn the_child_runs_the_parent_s_hooks_and_adds_its_own() {
        let host = fresh();
        let hooks = host.state(|state| state.hooks());
        assert_eq!(hooks.len(), 5);
        let classes = host.filter("body_class", Value::Json("[\"home\"]".into()), &[]);
        assert_eq!(classes, Value::Json("[\"home\",\"hello-child\"]".into()));
        host.action("wp_enqueue_scripts", &[]);
        host.state(|state| assert_eq!(state.enqueued.len(), 2));
    }

    #[test]
    fn the_child_overrides_the_404_page_and_leaves_the_rest() {
        let host = fresh();
        let page = String::from_utf8(host.render("404.php").unwrap()).unwrap();
        assert!(page.contains("class=\"child-note\">The child theme says"));
        assert!(page.starts_with("<!doctype html>") && page.ends_with("</html>"));
        assert!(host.render("index.php").is_ok());
        assert!(host.render("nope.php").is_err());
    }

    #[test]
    fn the_child_prints_no_markup_unescaped() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        assert_eq!(hyscribe_sdk::page::check_port(root), Ok(()));
    }
}
```

#### templates/404.html

```html
<h1 class="page-title">{{ title }}</h1>
<p class="child-note">{{ text }}</p>
{{ form }}
```

#### public/style.css

```css
/*
Theme Name: HyScribe Hello Classic Child
Template: hyscribe-hello-classic
Author: NetTantra Technologies
Description: A child of HyScribe Hello Classic that changes the 404 page and adds a body class.
Version: 0.1.0
License: AGPL-3.0-or-later
Text Domain: hyscribe-hello-classic-child
*/

.child-note { color: #666; font-style: italic; }
```

## Appendix C: hyscribe-hello-block

The block theme's files. `screenshot.png` is made as above. The exported `patterns.json`, `registered.json` and `styles.json` are made by `reference/themes/export.sh`.

#### style.css

```css
/*
Theme Name: HyScribe Hello Block
Theme URI: https://hyscribe.org/
Author: NetTantra Technologies
Description: A small block theme for HyScribe: theme.json, templates, parts and one pattern.
Version: 0.1.0
Requires at least: 7.0
Requires PHP: 8.1
License: GPL-2.0-or-later
License URI: https://www.gnu.org/licenses/gpl-2.0.html
Text Domain: hyscribe-hello-block
*/
```

#### theme.json

```json
{
	"$schema": "https://schemas.wp.org/wp/7.0/theme.json",
	"version": 3,
	"settings": {
		"appearanceTools": true,
		"color": {
			"palette": [
				{ "slug": "base", "name": "Base", "color": "#ffffff" },
				{ "slug": "contrast", "name": "Contrast", "color": "#1b1b1b" },
				{ "slug": "accent", "name": "Accent", "color": "#0b5cad" }
			]
		},
		"layout": { "contentSize": "40rem", "wideSize": "64rem" },
		"typography": {
			"fontFamilies": [
				{ "slug": "serif", "name": "Serif", "fontFamily": "Georgia, 'Times New Roman', serif" }
			],
			"fluid": true
		}
	},
	"styles": {
		"color": { "background": "var(--wp--preset--color--base)", "text": "var(--wp--preset--color--contrast)" },
		"typography": { "fontFamily": "var(--wp--preset--font-family--serif)", "lineHeight": "1.6" },
		"elements": { "link": { "color": { "text": "var(--wp--preset--color--accent)" } } },
		"spacing": { "padding": { "left": "1rem", "right": "1rem" } }
	},
	"templateParts": [
		{ "name": "header", "title": "Header", "area": "header" },
		{ "name": "footer", "title": "Footer", "area": "footer" }
	]
}
```

#### parts/header.html

```html
<!-- wp:group {"layout":{"type":"flex","justifyContent":"space-between"},"style":{"spacing":{"padding":{"top":"1rem","bottom":"1rem"}}}} -->
<div class="wp-block-group" style="padding-top:1rem;padding-bottom:1rem"><!-- wp:site-title {"level":0} /-->

<!-- wp:page-list /--></div>
<!-- /wp:group -->
```

#### parts/footer.html

```html
<!-- wp:group {"layout":{"type":"constrained"},"style":{"spacing":{"padding":{"top":"2rem","bottom":"2rem"}}}} -->
<div class="wp-block-group" style="padding-top:2rem;padding-bottom:2rem"><!-- wp:paragraph {"align":"center","fontSize":"small"} -->
<p class="has-text-align-center has-small-font-size">A HyScribe Hello Block site.</p>
<!-- /wp:paragraph --></div>
<!-- /wp:group -->
```

#### templates/index.html

```html
<!-- wp:template-part {"slug":"header","area":"header","tagName":"header"} /-->

<!-- wp:group {"tagName":"main","layout":{"type":"constrained"}} -->
<main class="wp-block-group"><!-- wp:query {"queryId":0,"query":{"perPage":10,"pages":0,"offset":0,"postType":"post","order":"desc","orderBy":"date","inherit":true}} -->
<div class="wp-block-query"><!-- wp:post-template -->
<!-- wp:post-title {"isLink":true} /-->

<!-- wp:post-date /-->

<!-- wp:post-excerpt /-->
<!-- /wp:post-template -->

<!-- wp:query-pagination -->
<!-- wp:query-pagination-previous /-->

<!-- wp:query-pagination-next /-->
<!-- /wp:query-pagination --></div>
<!-- /wp:query --></main>
<!-- /wp:group -->

<!-- wp:template-part {"slug":"footer","area":"footer","tagName":"footer"} /-->
```

#### templates/single.html

```html
<!-- wp:template-part {"slug":"header","area":"header","tagName":"header"} /-->

<!-- wp:group {"tagName":"main","layout":{"type":"constrained"}} -->
<main class="wp-block-group"><!-- wp:post-title {"level":1} /-->

<!-- wp:post-date /-->

<!-- wp:post-content {"layout":{"type":"constrained"}} /--></main>
<!-- /wp:group -->

<!-- wp:template-part {"slug":"footer","area":"footer","tagName":"footer"} /-->
```

#### templates/page.html

```html
<!-- wp:template-part {"slug":"header","area":"header","tagName":"header"} /-->

<!-- wp:group {"tagName":"main","layout":{"type":"constrained"}} -->
<main class="wp-block-group"><!-- wp:post-title {"level":1} /-->

<!-- wp:post-content {"layout":{"type":"constrained"}} /--></main>
<!-- /wp:group -->

<!-- wp:template-part {"slug":"footer","area":"footer","tagName":"footer"} /-->
```

#### templates/404.html

```html
<!-- wp:template-part {"slug":"header","area":"header","tagName":"header"} /-->

<!-- wp:group {"tagName":"main","layout":{"type":"constrained"}} -->
<main class="wp-block-group"><!-- wp:heading {"level":1} -->
<h1 class="wp-block-heading">Nothing was found</h1>
<!-- /wp:heading -->

<!-- wp:search {"label":"Search","buttonText":"Search"} /--></main>
<!-- /wp:group -->

<!-- wp:template-part {"slug":"footer","area":"footer","tagName":"footer"} /-->
```

#### patterns/banner.php

```php
<?php
/**
 * Title: Hello banner
 * Slug: hyscribe-hello-block/banner
 * Categories: banner
 * Description: A heading and a line under it.
 */
?>
<!-- wp:group {"layout":{"type":"constrained"}} -->
<div class="wp-block-group"><!-- wp:heading -->
<h2 class="wp-block-heading"><?php echo esc_html__( 'Hello from a pattern', 'hyscribe-hello-block' ); ?></h2>
<!-- /wp:heading -->

<!-- wp:paragraph -->
<p><?php echo esc_html__( 'This pattern is a PHP file that runs once, when the theme is exported.', 'hyscribe-hello-block' ); ?></p>
<!-- /wp:paragraph --></div>
<!-- /wp:group -->
```

