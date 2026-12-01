# Plugins and themes

## Requirements

- Extensions are Rust packages
- Installing or activating an extension must not require recompiling `hyscribe`
- The API should feel familiar to WordPress developers so that ports are mechanical
- A buggy or malicious extension must not be able to crash the server or read data it did not ask for
- One extension maps to one WordPress plugin or theme slug, so the `active_plugins` and `template`/`stylesheet` options keep their meaning

## Runtime options considered

| Option | Pros | Cons |
| --- | --- | --- |
| Compile-time crates (Cargo features) | Fastest, simplest | Every install needs a rebuild; breaks the single-binary promise |
| Native dynamic libraries (`cdylib`) | Fast, hot-loadable | Rust has no stable ABI; crashes take the server down; no sandbox |
| **WebAssembly components (wasmtime)** | Sandboxed, hot-loadable, portable across OS/arch, typed interfaces via WIT, still written in Rust | Call overhead per hook; host API must be designed carefully |
| Embedded scripting (Lua, Rhai) | Easy hot reload | Not Rust packages; slower |

**Proposal (ADR 0002):** extensions are Rust crates compiled to `wasm32-wasip2` components and loaded by wasmtime. First-party core features can still be compiled in natively behind the same hook API. The host's design, SDK 0.1's WIT world, limits and package format: ADR 0022.

## Package format

Source crate:

```
contact-form-7/
  Cargo.toml               package name hyscribe-plugin-contact-form-7
  hyscribe.ext.toml        manifest
  src/lib.rs
  public/                  css, js, images, at the same relative paths as the original plugin
  templates/               templates (engine chosen by the classic theme ADR, M7.2)
  languages/               .mo / .json translations
```

Built and packaged as `contact-form-7-0.1.0.hyx` (a zip of the component, manifest and folders). Installing unpacks it into `hyscribe/plugins/contact-form-7/` (themes into `hyscribe/themes/<slug>/`), the folder named after the WordPress slug. See the full layout in [DEPLOYMENT.md](DEPLOYMENT.md#folder-layout).

`public/` keeps the original plugin's relative paths, because URLs such as `/wp-content/plugins/contact-form-7/includes/css/styles.css` may already be stored in content and caches; HyScribe maps that URL to `hyscribe/plugins/contact-form-7/public/includes/css/styles.css`.

### Manifest

```toml
[extension]
kind = "plugin"                         # or "theme"
id = "contact-form-7"                  # WordPress slug; also the install folder name
version = "0.1.0"
sdk = "0.1"
replaces = "contact-form-7/wp-contact-form-7.php"   # the WordPress slug it stands in for
replaces_versions = ">=5.8"
compatibility = "partial"
license = "AGPL-3.0-or-later"          # original plugin must be GPL-2.0-or-later (ADR 0004)
name = "Contact Form 7"                 # the plugin's headers, as the Plugins screen shows them
description = "Just another contact form plugin. Simple but flexible."
author = "Takayuki Miyoshi"
author_uri = "https://ideasilo.wordpress.com/"
plugin_uri = "https://contactform7.com/"

[capabilities]
options = ["wpcf7"]                     # option names it may read and write
post_types = ["wpcf7_contact_form"]
mail = true
filesystem = ["uploads/wpcf7_uploads"]  # folders whose files mail may attach
hash_schemes = ["wpcf7_submission"]     # SDK 0.6: its own wp_hash() schemes, never WordPress's

[meta]
keys = ["_form", "_mail", "_messages"]  # a name, or a prefix ending in *

[taxonomies]
read = []                               # taxonomies whose terms it reads beyond its own (SDK 0.6)
write = []                              # taxonomies it registers

[rest]
namespaces = ["contact-form-7/v1"]

[transients]                            # SDK 0.2
names = ["wpcf7_*"]                     # a name, or a prefix ending in *
site = []                               # site transients, the same way

[roles]                                 # SDK 0.2
names = []                              # roles it adds and removes, never WordPress's own
capabilities = []                       # capabilities it gives or takes from any role

[http]                                  # SDK 0.2
hosts = ["www.google.com"]              # hosts its requests and their redirects may reach

[request]                               # SDK 0.6
client = true                           # the client's address, user agent and referer (personal data), the site's host and HTTPS

[users]                                 # SDK 0.6
profiles = true                         # display names, nicenames, URLs and published posts: personal data
logins = false                          # the names users sign in with, beside profiles

[hooks]
actions = ["init", "wp_enqueue_scripts"]
filters = ["the_content"]
shortcodes = ["contact-form-7", "contact-form"]
sensitive = ["map_meta_cap"]           # security sensitive hooks: a grant of their own, shown apart (ADR 0022)

[limits]                                # optional: more than the defaults, up to the ceiling (ADR 0022)
call_ms = 100                           # 50 to 500: the time one call runs
request_ms = 500                        # 250 to 2000: the time its calls run in one request
memory_mib = 32                         # 16 to 64
```

The host only grants what the manifest declares, and the admin shows the capability list before activation. The manifest is read strictly (ADR 0022's 11.3 amendment): a TOML subset, every table and key known, so a key this page does not show, such as `db_tables` for plugin owned tables, refuses the package until the SDK brings it. `sdk = "0.2"` brings `[transients]`, `[roles]` and `[http]` (ADR 0022's 11.4 amendment), and 0.6 `[request]` and `[users]`; a component's imports must be of the SDK its manifest names.

The time limits count the time the extension itself runs, read from its thread's CPU clock (ADR 0022's 2026-11-30 amendment): time in host calls is the host's, and time its thread waits for a busy machine is nobody's. Wall time bounds a call and a request's calls at ten times the budget (500 ms and 2.5 seconds by default), host calls left out, and `REQUEST_TIME_LIMIT` bounds everything. A call that runs past its budget is a timeout, which counts towards disabling the extension; a call stopped at the wall time ceiling with time of its own left is a stall, which ends the extension's part of the request, is logged, and counts nothing. An `init` that stalls runs again from the package already compiled, after a wait of 1 second that doubles at each further stall to 30 seconds at most; the extension is left out of requests meanwhile. On Windows the budgets count wall time.

A classic theme's manifest (ADR 0023) says `kind = "theme"`, its `id` the stylesheet slug, with `version`, `sdk` (0.3 or later, the first with the `theme` world), `replaces_versions`, `compatibility`, `license` and the same grant tables; it has no `replaces`, and no `name`, `description`, `author`, `author_uri` or `plugin_uri`, as the Themes screen reads those from the package's `public/style.css` as PHP reads a theme's headers. A component loads as the kind its manifest says: a plugin importing the theme world's interfaces is refused, and a theme without the `theme-guest` export is.

## SDK surface (WordPress equivalents)

`hyscribe-sdk` (`crates/hyscribe-sdk`, Apache-2.0 OR MIT) is a `no_std` crate over the WIT world of ADR 0022: 0.1 since MVP 11.2, 0.2 (11.4) adding transients, roles and outbound requests, 0.3 (10.5) the `theme` world of ADR 0023 for classic themes, 0.4 (11.4) admin pages and the settings API, 0.5 the REST routes served, and 0.6 the page context and escaping for every extension. A plugin implements `Plugin` (`init`, `activate`, `deactivate`, `invoke`), numbers its callbacks with `callbacks!` and exports itself with `plugin!`, which also gives the component its allocator and comparisons without `std`, so it imports nothing from WASI. The test extension in `crates/hyscribe-ext/guest` drives every call below.

| WordPress | HyScribe SDK |
| --- | --- |
| `add_action`, `add_filter`, `remove_filter`, `do_action`, `apply_filters`, `current_filter`, `did_action` | `hooks::on_action`, `hooks::on_filter` with priority and accepted args (in `init`), `hooks::remove`, `hooks::fire`, `hooks::filter`, `hooks::current`, `hooks::did_action` |
| `add_shortcode`, `remove_shortcode` | `shortcodes::register`, `shortcodes::remove` |
| `register_block_type` | `blocks::register` (a folder of the package, with an optional render callback) |
| `register_post_type`, `register_taxonomy` | `content::register_post_type`, `content::register_taxonomy` (arguments as JSON) |
| `get_option`, `update_option`, `add_option`, `delete_option` | `options::get`, `options::set`, `options::add`, `options::delete` (PHP-serialized under the hood); `options::get` of `blogname`, `blogdescription`, `home`, `siteurl`, `html_type`, `timezone_string`, `gmt_offset`, `date_format`, `time_format` and `start_of_week` needs no grant (ADR 0022's 2026-11-28 amendment) |
| `remove_filter( 'the_content', 'wpautop' )`, `remove_action( 'wp_head', 'rel_canonical' )` and `add_filter()` of the same | `hooks::remove_core`, `hooks::restore_core` for the callbacks core adds to `the_content` (`do_blocks`, `wptexturize`, `wpautop`, `shortcode_unautop`, `wp_replace_insecure_home_url`, `do_shortcode`, `capital_p_dangit`, `wp_filter_content_tags`, `convert_smilies`), and to `wp_head` (`_wp_render_title_tag` and `_block_template_render_title_tag` at 1, `rel_canonical` at 10), at their priorities; needs the hook in the manifest's filters, `wp_head` in its actions |
| `get_transient`, `set_transient`, `delete_transient` and the site forms | `transients::get`, `transients::set`, `transients::delete`, `transients::get_site`, `transients::set_site`, `transients::delete_site` (SDK 0.2) |
| `get_metadata`, `add_metadata`, `update_metadata`, `delete_metadata`, `register_meta` | `meta::get`, `meta::add`, `meta::update`, `meta::delete`, `meta::register` |
| `WP_Query`, `get_post` | `query::Query` builder, `query::get_post` |
| `$wpdb` | `db::query` limited to declared tables (SDK 0.2) |
| `register_rest_route`, `WP_REST_Response`, `WP_Error` | `rest::route` (the permission callback is required and runs first), `rest::response`, `rest::error` (SDK 0.5) |
| `add_rewrite_rule`, the `query_vars` filter, `get_query_var` | `rewrite::add_rule`, `rewrite::add_query_var` (in `init`), `rewrite::query_var` (the `rewrite` interface, SDK 0.6) |
| `status_header`, `header`, `echo` and `exit`; `wp_safe_redirect`; `$wp_query->set_404()` | `rewrite::respond`, `rewrite::redirect`, `rewrite::set_404`, from a callback on `parse_request` or `template_redirect` |
| `add_menu_page`, `add_submenu_page`, `add_options_page` and its kin, `register_setting`, `add_settings_section`, `add_settings_field`, `settings_fields`, `do_settings_sections`, `submit_button` | `admin::add_menu_page` and the rest by WordPress's names, `admin::SUBMIT_BUTTON` (SDK 0.4, in `init`) |
| `wp_schedule_event`, `wp_clear_scheduled_hook`, `wp_next_scheduled` | `cron::schedule`, `cron::unschedule`, `cron::next` |
| `wp_register_script`, `wp_enqueue_script`, `wp_add_inline_script`, `wp_script_add_data`, `wp_set_script_translations` and the styles' | `assets::register`, `assets::enqueue`, `assets::add_inline`, `assets::add_data`, `assets::set_script_translations` |
| `wp_mail` | `mail::send` |
| `wp_insert_post` of a new post of its own post type | `posts::insert` (`$postarr` as JSON, slashed; SDK 0.6) |
| `time`, `current_time` | `clock::time`, `clock::current_time` (SDK 0.6) |
| `__()`, `_x()`, `_n()`, `_nx()` | `i18n::translate`, `i18n::translate_with_context`, `i18n::plural`, `i18n::plural_with_context` in the plugin's text domain |
| `get_current_user_id`, `current_user_can`, `wp_create_nonce`, `wp_verify_nonce` | `auth::current_user`, `auth::can`, `auth::create_nonce`, `auth::verify_nonce` |
| `get_role`, `add_role`, `remove_role`, `WP_Role::add_cap`, `WP_Role::remove_cap` | `roles::get`, `roles::add`, `roles::remove`, `roles::add_cap`, `roles::remove_cap` (SDK 0.2) |
| `wp_safe_remote_request` | `http::send` to granted hosts, through the client of ADR 0019 (SDK 0.2) |
| `$_SERVER['REMOTE_ADDR']`, `HTTP_USER_AGENT`, `HTTP_REFERER`, `SERVER_NAME`, `HTTP_HOST`, `HTTPS`, `$_POST`, `$_FILES`, `file_get_contents( $tmp_name )` of an upload | `superglobals::server`, `superglobals::post`, `superglobals::files`, `superglobals::uploaded` (unslashed, read only) |
| `wp_json_encode` of query variables and arguments | `json::string`, `json::object` |
| `is_front_page`, `is_home`, `is_singular`, `is_single`, `is_page`, `is_archive`, `is_category`, `is_tag`, `is_author`, `is_search`, `is_404`, `is_paged`, `is_rtl`, `in_the_loop`, `is_feed`, `current_theme_supports`, `determine_locale`, `switch_to_locale`, `restore_previous_locale`, `get_queried_object`, `get_queried_object_id`, `get_the_ID`, `$_SERVER['REQUEST_URI']`, `home_url`, `get_rest_url`, `get_locale` | `context::is_front_page` and the rest by WordPress's names, `context::request_uri` (SDK 0.6, on a page view) |
| `esc_html`, `esc_attr`, `esc_url`, `wp_strip_all_tags`, `strip_shortcodes`, `get_the_excerpt`, `wp_hash`, `get_avatar_url` | `format::esc_html` and the rest (SDK 0.6); `format::wp_hash_scheme` for `wp_hash( $data, $scheme )` with the plugin's own scheme |
| `get_permalink`, `get_term_link`, `get_author_posts_url`, `get_search_link` | `reads::get_permalink` and the rest (SDK 0.6) |
| `get_post_field` of `comment_status` and `comment_count` | `reads::comment_status`, `reads::comment_count` (SDK 0.6) |
| `get_the_author_meta`, `count_user_posts`, `get_users` | `reads::get_the_author_meta`, `reads::count_user_posts`, `reads::get_users` (SDK 0.6, `[users]`) |
| `get_the_terms`, `get_term`, `get_terms` | `reads::get_the_terms`, `reads::get_term`, `reads::get_terms` (SDK 0.6, `[taxonomies] read`) |
| `have_posts`, `the_post`, `rewind_posts`, `wp_reset_postdata`, `in_the_loop` | `template::have_posts` and the rest (SDK 0.3, themes) |
| The conditional tags, the template tags that print and those that answer a value | `template::is`, `template::print`, `template::get`, by WordPress's name (`template::print("wp_head", &[])`) |
| `get_header`, `get_footer`, `get_sidebar`, `get_template_part` | `template::get_header` and the rest: the template file the host found, which the theme renders itself |
| `add_theme_support`, `remove_theme_support`, `register_nav_menus`, `register_sidebar`, `add_image_size`, `set_post_thumbnail_size`, `add_editor_style`, `$content_width`, `register_block_style`, `register_block_pattern` | `theme::add_support` and the rest |
| `get_theme_mod`, `set_theme_mod`, `remove_theme_mod` | `theme::get_mod`, `theme::set_mod`, `theme::remove_mod`, over its own `theme_mods_<stylesheet>` |
| `$wp_customize->add_*()` and `remove_*()` | `customize::add`, `customize::remove`, callbacks by number |
| The template files a theme has | `theme::templates`, in `init`; the host renders one through the `render` export of `Theme`, exported with `theme!` |

A classic theme takes the SDK with its `theme` feature, which builds the `theme` world's bindings in place of the plugin world's: the plugin world's interfaces plus `template`, `theme-setup` (ADR 0023's `theme` interface, named apart from the world) and `customize`, and the `theme-guest` export. Template tags are named rather than one WIT function each, so the interface grows by name without a type change; the host answers `invalid` for a name it does not serve. The test theme in `crates/hyscribe-ext/guest/theme` drives every call of the theme world.

The host answers the classic theme interface's tags as core answers them without the theme's own callbacks, which its port adds through the same hooks (`reference/theme-tags/golden.sh <slug>`, recorded for Hello Elementor and Twenty Twenty-One): beside the loop, the conditionals, titles, content, comments and site information, `has_nav_menu` over the locations `register_nav_menus` registered, `wp_nav_menu` printed or answered, `is_active_sidebar` and `dynamic_sidebar` over `sidebars_widgets` and the sidebars `register_sidebar` registered (in `widgets_init`, which the host fires after `after_setup_theme`), `get_the_date`, `get_the_author`, `get_the_author_meta` (a user's columns, names and biography), `get_author_posts_url`, `edit_post_link` and `get_edit_post_link` (for a user who may edit the post, to hs-admin's post screen), `has_category`, `get_the_category_list`, `get_the_tag_list`, `the_post_thumbnail`, `the_posts_pagination`, `the_post_navigation`, `pings_open`, `wp_unique_id` (one counter with the page's blocks), `get_template_directory_uri`, `wp_get_list_item_separator`, `comment_form` with `title_reply`, `wp_print_inline_script_tag` (JavaScript and JSON), `comments_template` answering through `get` the `comments.php` to render on a post shown on its own, and `get_search_form`: core's form, or for a theme listing `searchform.php` the arguments it renders the file with, through the SDK's `template::get_search_form`, which runs the `get_search_form` filter (ADR 0023's 2026-11-30 amendment). A tag that answers a value prints it when printed, as `echo` would. `wp_head()` serves a classic theme without a `theme.json` too: `classic-theme-styles` and the global styles its theme supports give. Of the filters and actions whose arguments are arrays or objects, `sidebars_widgets` and `wp_nav_menu()`'s (below) cross; `dynamic_sidebar_params`, `the_posts_pagination_args` and the loop's actions do not yet.

### A classic theme's templates

A port's templates are askama templates compiled into its component (ADR 0023); `hyscribe_sdk::page` ties them to WordPress's output. `page::Esc` is the escaper a port names in its `askama.toml` for `.html` templates: `esc_html()`'s behaviour, written for the SDK and checked against PHP's answers (ADR 0023's decisions), so every value prints escaped. Markup the host prints (`page::print("wp_head", &[])`) is `page::Html`, the only value that prints as it is; `page::Text` is host text, printed through the escaper and as nothing when it is not UTF-8. `page::render` renders a template into bytes: `Html`'s bytes are kept aside behind markers and spliced back (`page::splice`, fuzzed by `sdk_template_splice`), so a page is the bytes PHP prints even when they are not UTF-8. A port's tests call `page::check_port` on its folder, which refuses askama's `safe` filter and a marker character in `templates/`, and askama's `Safe`, `HtmlSafe`, `MaybeSafe` or a template's own `escape` in `src/`.

### The SDK's test host

Built natively rather than for `wasm32`, the SDK's functions answer from the test host (`hyscribe_sdk::test`, ADR 0023) instead of the bindings, so a port's own Rust code is built and tested without wasm and the coverage and mutation gates reach it (docs/TESTING.md). `test::Host::<MyPlugin>::new()` gives the thread a fresh site in memory, whose `State` a test fills and reads: options, meta, transients, roles, posts and the loop, queries' answers, theme mods, the template tags' answers, and what the code registered, enqueued, scheduled, mailed or requested. `Host::init` runs the plugin's `init`, registrations taken there only and other calls refused there, as the host does; `Host::filter` and `Host::action` fire a hook as core does, over the plugin's callbacks and those `Host::add` gives core or other extensions; `Host::render` renders a theme's template file. `get_template_part()` and the other part functions find `{slug}-{name}.php` then `{slug}.php` among the files the theme listed, as `locate_template()` does. A call named in `State::fails` answers `SdkError::Failed`, for a port's error paths. Grants are the host's to check, in the golden suites, not the test host's.

### Admin pages and the settings API (SDK 0.4)

- Pages are registered in `init`: a slug of lower case letters, digits, `_` and `-`, under a core menu's file (`options-general.php` for `add_options_page()`, `tools.php`, `themes.php` and the rest) or under one of the extension's own top level pages. hs-admin's menu shows them where PHP's `_wp_menu_output()` puts them, under the URLs PHP gives them without `.php` (`/hs-admin/options-general?page=<slug>`, `/hs-admin/admin?page=<slug>`), and the host checks the page's capability as `user_can_access_admin_page()` does before the callback runs
- The page prints the string its callback answers where PHP runs `do_action( $page_hook )`, inside hs-admin's frame, as an action that prints prints it. Titles and the page's own output are the extension's markup, as in PHP, and escaping what it prints is its own; the markup of `settings_fields()` and `do_settings_sections()` is the host's, the latter handed over in pieces so the SDK runs the extension's section and field callbacks itself
- `register_setting()` needs the option in the manifest's `options` grant, takes a group of the extension's own (none of core's Settings groups) and `type`, `label` and `description`; its sanitize callback is a filter on `sanitize_option_{$option}`. The settings page prints the group's form; its save through `options.php` (the group's nonce, `manage_options`, the sanitize filter, PHP's rows) follows in the next slice and answers 501 until then
- Not yet: `add_users_page()` (its parent depends on the user), hidden pages without a parent, query arguments beside `page`, `add_settings_error()`, a setting's `default`, sections on core's Settings screens, other extensions' callbacks on a page's hook, and the current user and nonces through `auth` on a page

### Page context and escaping (SDK 0.6)

- Every extension, not only a theme, reads the page a front end request renders through the `context` interface: the conditional tags, the queried object, `get_the_ID()`, the request URI, `home_url()`, `get_rest_url()` and the locale, answered from the same request state and functions as a theme's `template` tags, so a plugin and a theme on one page see one answer. `context::get_queried_object()` answers the object's identifying fields as JSON (`ID` and `post_type`, `term_id` and `taxonomy`, or `ID` of a user), `Value::Null` for none
- On a block theme's page, `get_the_ID()` and `in_the_loop()` answer once the template has rendered (in the head, the body class and the footer), as PHP's do after `get_the_block_template_html()`, and are refused while it renders, whose query loops move PHP's global post; on a classic theme's page they follow the theme's loop
- `format::esc_html` and `format::esc_attr` run in the component (the SDK's own `esc_html()`, as a theme's templates escape); `esc_url` with its protocol list, `wp_strip_all_tags` and `strip_shortcodes` (core's and every active extension's shortcodes) run the host's functions; `get_the_excerpt` of a post whose type the extension may read, `get_avatar_url` of a user id or an email with its `size`, and `wp_hash` with the `auth` scheme (never the salts of the login cookies or nonces; a plugin's own scheme is below) read the site on a page view. These write nothing; where PHP would write a missing salt of core's, the call fails
- Checked against PHP through the plugin the test extension stands in for, whose `body_class` filter adds every answer on nine pages of the default install (`reference/plugins/golden.sh`, `x16context`)
- Not yet: the page context in REST routes, hs-admin and cron, `get_the_ID()` inside a block template's query loops, the conditional tags naming a post or term, a page for posts as the queried object, and the `clean_url`, `rest_url` and `locale` filters

### Context reads beyond the page (SDK 0.6)

- **`wp_hash()` with a plugin's own scheme.** `format::wp_hash_scheme( data, scheme )` signs with a scheme the manifest names under `[capabilities] hash_schemes`, as Contact Form 7 signs a submission with `wpcf7_submission`. The salt is `wp_salt()`'s for a scheme that is not core's: the configured `SECRET_KEY` where `wp_salt()` takes it (set, not `0`, not the placeholder and not the value of another key or salt), else the site's `secret_key` option, then the scheme's HMAC under it. The call answers in any request (a page view, a REST route, an action). Where the option is missing or empty the host draws 64 characters and stores them, not autoloaded, as PHP does on the first such call. `auth`, `secure_auth`, `logged_in` and `nonce` can never be named: the manifest is refused, the call is denied whatever the grants hold, and the function that derives a plugin's salt answers none for them. `auth` stays served without a grant, as before, the other three never. With `SECRET_KEY` configured (copied from `wp-config.php` as the keys and salts are) the option is neither read nor stored; `SECRET_KEY` and `SECRET_SALT` also stand in for an unusable core key or salt as PHP's `wp_salt()` lets them, checked in `reference/auth/salt-golden.php`. A manifest naming `secret_key` or a key or salt option (`auth_key` to `nonce_salt`) among its options is refused
- **`is_feed()`** answers on a page view and in a feed, whose `the_content` callbacks can ask; in a feed `get_the_ID()` and `in_the_loop()` are refused, as inside a block template
- **`current_theme_supports( $feature, ...$args )`** (`context::current_theme_supports`) answers from the active theme: an embedded block theme's exported features, its post formats and the `html5` types core gives every block theme, or what a classic theme's setup added, with core's own `core-block-patterns` and `widgets-block-editor`. Refused where core decides by more than that: `block-templates` under a classic theme, an argument of a custom header or background, `html5` added without its types, an argument of a custom logo under a block theme, and in an action. The `current_theme_supports-{$feature}` filter is not fired
- **The site's address.** `superglobals::server` also answers `SERVER_NAME`, `HTTP_HOST` and `HTTPS`, from the site's home URL and, for `HTTPS`, its address as the login cookies read it (`on` for an `https` site, unset otherwise). The `Host` header is never read, so a request cannot name the site. They come with `[request] client`
- **The locale.** `context::determine_locale()` is the site's `WPLANG` or `en_US` on the front end and in a REST route, and in an action (an activation among them) the acting user's own `locale` when they have one, as `get_user_locale()` reads it in the admin. With `en_US` alone installed, `switch_to_locale()` answers false for the locale in use and for any other, and `restore_previous_locale()` false, as PHP's do. Refused: hs-admin's pages and a request with `_locale=user`, whose user the calls do not know, and a switch to `en_US` from another locale, which would load a language. The `pre_determine_locale`, `determine_locale` and `locale` filters are not fired
- Checked against PHP through the plugin the test extension stands in for: on the `x16context` pages and a feed (`reference/plugins/golden.sh`), in its REST route `ext/v1/context` (`reference/rest/extension.list`), in activations that read the locale and store the key (`reference/writes/golden.sh admin-plugins-activate-locale`, `-locale-own`, `-hash`), the salts in `reference/auth/salt-golden.php`, and every feature with and without an argument under seven themes in `reference/theme-supports/golden.sh`

### Links and reads of posts, terms and users (SDK 0.6)

- `context.get` answers these by WordPress's names, with no addition to the WIT; the SDK's `reads` module wraps them. They read the site through the code that builds the same links and lists for HyScribe's own pages, so an extension and the page around it never disagree. They answer anywhere in a request (a page, `parse_request`, `template_redirect`, a REST route), not on a page only, as a sitemap is answered before any page; in the Plugins screen's actions they answer `failed`
- Links: `get_permalink( $id )` of a post, a page or an attachment (`false` for no post; a draft, a pending or a private post has its plain link, as a visitor's), `get_term_link( $term_id, $taxonomy )` (`false` where PHP answers a `WP_Error`), `get_author_posts_url( $id )` and `get_search_link( $query )` of a search that is not empty, under plain and pretty permalinks
- Posts: `get_post_field( 'comment_status' | 'comment_count', $id )`, empty for no post. `query.post` keeps its fields, so these two are read by name; the served `WP_Query` variables gain `has_password` (true, false, or null for either)
- Terms, of a taxonomy the manifest names under `[taxonomies] read` or registers, `denied` otherwise: `get_the_terms( $post, $taxonomy )` (`false` for none), `get_term( $id, $taxonomy )` (null for none) and `get_terms( $args )` of `category`, `post_tag` or `post_format` with `taxonomy`, `hide_empty`, `number`, `offset`, `orderby`, `order` and `fields` (`all` or `ids`). A term is its `term_id`, `name`, `slug`, `taxonomy`, `description`, `parent` and `count`. A list keeps PHP's array keys, so a hierarchical list thinned by `hide_empty` or cut by `number` crosses as a JSON object, as `wp_json_encode()` writes it
- Users are personal data and need `[users] profiles = true`, which the Plugins screen lists before activation: `get_the_author_meta( $field, $user_id )` of `display_name`, `user_nicename` and `user_url`, `count_user_posts( $id, $post_types, true )` (published posts only), `get_author_posts_url()` and `get_users( $args )`. `user_login` needs `[users] logins = true` too. The address, the password hash and the keys are never served, with any grant
- Which users: `get_users()` lists only users with published posts (`has_published_posts` true for the public post types, or a list of types), by `orderby` (`login`, `ID` or `display_name`) and `order`, each user's `ID`, `display_name`, `user_nicename` and `user_url`. A user's fields answer for any user where the site serves author archives (`AUTHOR_ARCHIVES=on`), as PHP's archives show every user; without them, the default, only for the authors of published posts, whom the users endpoint lists to visitors, and any other user reads as user 0. With `REST_PUBLIC_USERS=off` and no author archives the site lists no user to visitors, and none to an extension: `get_users()` answers an empty list and every user reads as user 0. An extension shows no more users than the site shows its visitors
- Bounded: `get_terms()` and `get_users()` name their `number`, from 1 to 1000, so a port pages through a large list; a call without it answers `failed`
- A post is read only of a type the extension may read (a public one or one its manifest grants), whatever its status, as `query.get-post` reads it
- Checked against PHP through the plugin the test extension stands in for, which prints each answer for a visitor over `reference/reads/content.sql`, with plain permalinks and with `/%postname%/` (`reference/reads/golden.sh`)
- Not yet: links of other post types, `get_terms()` of other taxonomies and its other arguments (`include`, `parent`, `child_of`, `search`, `count`), a term's `term_group` and `term_taxonomy_id`, other fields of a post or a user, user meta through these calls, `count_user_posts()` with private posts, a private post's pretty link for a user who may read it outside a page, and these calls in the Plugins screen's actions and cron

### REST routes (SDK 0.5)

- An extension registers its routes in `init` with `rest::route`, in a namespace its manifest's `[rest] namespaces` grants and that is not core's (`wp/v2`, `oembed/1.0`, `batch/v1` and the others), the route a regex of the syntax WordPress's routes use, at most 256 routes an extension. The REST API serves them at `/wp-json/<namespace>/<route>` and `?rest_route=` as WordPress serves a plugin's `register_rest_route()`, after core's routes, which an extension's never take a path from; its namespace has an index (`/wp-json/<namespace>`), and `OPTIONS` describes its routes
- Every request gets what core's routes get: the logged in cookie and the `wp_rest` nonce (`rest_cookie_check_errors()`), `rest_pre_dispatch`, the body's JSON, the arguments checked: `required`, `default`, a `type` with its schema (`enum`, `minimum` and the rest, as `rest_parse_request_arg()` checks them, a keyword not ported answered 501), and a `validate_callback` or `sanitize_callback` of the extension's by number; then the permission callback, the callback only when it answered `true`, the `Allow` header from each endpoint's permission callback, `_fields`, `_envelope`, `_jsonp`, CORS and the cache headers, and `rest_no_route`, `rest_forbidden` (401 or 403), `rest_invalid_param` and `rest_missing_callback_param` as PHP shapes them
- Each callback is given the request as JSON: its `method`, `route`, `params` as `get_params()` gives them, `content_type` and `body`; a request whose parameters are not UTF-8, which cannot cross, answers 501. An argument's callbacks are given the value, the request and the name. Auth calls answer for the REST API's user: `auth::current_user` and `auth::can` are that user's
- A callback answers any value, sent as data with 200, or `rest::response( , ,  )` or `rest::error( , ,  )`. Headers an answer may set are `Location`, `Link`, `Cache-Control`, `Expires`, `Last-Modified`, `ETag`, `Vary`, `Content-Disposition`, `Content-Language`, `Retry-After`, `WWW-Authenticate` and `X-` headers but the nonce, the security ones and those asking the server in front to serve a file; the rest are dropped, and every header goes through the REST API's own sending (whitespace collapsed, one HTTP cannot carry dropped alone)
- A callback that traps or runs out of its time or memory, or answers an error of its own (`Err`), is PHP's fatal error: the critical error page, or its JSON for a JSON request, after the headers the REST API sent; a fault is counted as any other's, an error of its own only logged
- Writes go through the host's calls with their grants, each in a transaction of its own as in a page view, and fail in shadow mode
- Not yet: batches of an extension's route (501), `override`, a route's own `validate_callback`, `show_in_index`, `allow_batch`, a route's schema, `_embed` of an extension's links, headers of the request beyond its content type and those `superglobals` serves, and nonces through `auth` in a route

### Forms and the request's superglobals

- A POST's form reaches a REST route and a page view as PHP reads it: a URL-encoded body, or a `multipart/form-data` one read as PHP's RFC 1867 reader reads it into `$_POST` and `$_FILES` (each file's `name`, its base name, `full_path`, `type`, `tmp_name`, `error` and `size` under its field's name, `[...]` names nested as PHP nests them; at most 20 files sent with a name, files under a name PHP does not register dropped with every file after them, a nameless file named `0`, `1` and so on, a part with neither name ending the form). A file over `UPLOAD_MAX_SIZE` has PHP's `upload_max_filesize` error (1), one sent with no file name error 4, both with an empty `type` and `tmp_name` and a `size` of 0; a multipart body may be as long as an upload's, one of 16 read at once, and a longer one is refused with 413. Checked against PHP's own reader (`reference/multipart/golden.sh`); the reader is fuzzed (`multipart_form`)
- In a REST route the form's fields are body parameters, as `get_body_params()` gives them, and the body is empty, as `php://input` is for a multipart POST; `superglobals::files` is `get_file_params()`
- No file is written: a file's `tmp_name` names it for `superglobals::uploaded` only, which answers its bytes for this request's files and nothing for any other name, as `is_uploaded_file()` refuses one. An extension that keeps a file writes it through the host's calls
- `superglobals::server` answers `REMOTE_ADDR`, the client's address as HyScribe takes it (`X-Forwarded-For` from `TRUSTED_PROXIES` only, through the same reading as comments), `HTTP_USER_AGENT` and `HTTP_REFERER`, unslashed, none when unset, the site's own `SERVER_NAME`, `HTTP_HOST` and `HTTPS` (above), and `invalid` for any other name. The first three are personal data, so they need the manifest's `[request] client`, which the Plugins screen lists before activation as it lists every grant; without it the call answers `denied`. `superglobals::post` is `wp_unslash( $_POST )`; it, `files` and `uploaded` need no grant, as they are the request the extension is answering. Read only, in a page view or a REST request (empty in hs-admin and in actions); `superglobals` is SDK 0.6's
- A form posted to the front end is a plugin's to handle on `parse_request`, as Contact Form 7 handles its forms without JavaScript: with an extension on that action, a POST to a page is served as its GET is, after the action ran, as PHP serves it; a POST to anything else, or with no extension on `parse_request`, still answers 405. `parse_request` fires on every page view, after the REST API's routes, so a callback before `rest_api_loaded`'s priority 10 does not run for a REST request, and with no argument, as `$wp` does not cross
- The test extension's `parse_request` and `body_class` callbacks and its `/ext/v1/form` route read them as the plugin it stands in for does (`reference/plugins/golden.sh`, `reference/rest/extension.list`)

### Front end URLs (the `rewrite` interface)

- An extension adds rewrite rules (`add_rewrite_rule()`) and query vars (what a `query_vars` filter adds) in `init`: at most 64 of each, a rule's regex of the syntax core's rules use and its query `index.php?` and query vars, each at most 1024 bytes. Its top rules go after core's own top rules (the REST API's and the sitemaps') and before the term permastructs, its bottom rules after all of core's, as PHP orders a plugin's rules added on `init`; a regex core already has keeps core's query. With plain permalinks there are no rules and the query vars come from the query string, as in PHP; the request's own query wins over a rule's
- `get_query_var()` answers the request's query vars, core's public ones and those the active extensions added, from the start of every page view whatever hooks the extensions use, as PHP fills the main query's before any template hook: a head on `wp_head` reads them with no callback on `parse_request` or `template_redirect` (`x26vars` in `reference/plugins/golden.sh`). `parse_request` fires once the request is parsed, but for a REST request (which the REST API answers first; in PHP a callback below priority 10 would run before it) and the PHP files of WordPress's that never run `wp()`. `template_redirect` fires with the query made: callbacks below priority 10 before `redirect_canonical()`, the rest after it when it did not redirect, and before core's sitemaps
- From those callbacks, `respond` ends the request with a status (200 to 599, not a redirection), at most 64 headers of at most 1024 bytes and at most 8 MiB of body, `text/html; charset=UTF-8` unless a header sets the type, each header replacing core's of its name; the headers a REST answer may set are allowed, with `Content-Type` and `Pragma`, and `Location` and every other one dropped. `redirect` is `wp_safe_redirect()` and `exit`: a 3xx, the location kept on the site's host or sent to hs-admin, `X-Redirect-By` as given, nothing for a location that comes out empty. `set_404` (on `template_redirect` only) gives the theme's 404 page and lets the request carry on. The first answer that ends the request ends the hook's chain, and any later answer is refused
- The `wp_sitemaps_enabled` filter crosses, so an extension turns core's sitemaps off as Yoast SEO does; a sitemap request then gets the 404 page with `nocache_headers()`, as `WP_Sitemaps::send_404()` sends every sitemap 404
- Not yet: `pre_get_posts` and the other query hooks, the `redirect_canonical`, `x_redirect_by` and `allowed_redirect_hosts` filters, `$_POST` vars, rewrite tags and endpoints (`add_rewrite_tag()`, `add_rewrite_endpoint()`), external rules, and an extension's rules in the `rewrite_rules` option a permalink save writes (Yoast SEO's never are, as it filters them out)

### Queries, mail and inline styles

- `query::Query` and `query::get_post` are served on a live site: `new WP_Query( $args )` as `WP_Query::get_posts()` answers a query that is not singular, a search or an archive, and `get_post( $id )` of any post type and status. The query variables served are `post_type`, `post_status` (a list or a comma separated string, cleaned as `parse_query()` cleans it, `any` leaving out the trash and auto drafts), `posts_per_page`, `nopaging`, `offset`, `paged`, `orderby`, `order`, `title`, `meta_query`, `no_found_rows` and `ignore_sticky_posts`; without `post_status` a query reads the published posts, in the admin those listed under All, and for a user the private ones they may read. `found_posts` and `max_num_pages` are PHP's: none when no post is found or `no_found_rows` asks, every post found without paging. Sticky posts go first as on the home query. Empty arguments query nothing, as `new WP_Query( array() )` does
- `meta_query` takes first order clauses joined by `AND` or `OR`, each a string `key` with a `CHAR` value compared by `=`, `!=`, `LIKE`, `NOT LIKE`, `REGEXP`, `RLIKE`, `NOT REGEXP` or `EXISTS` (an unknown comparison is `=`, as in PHP), or the key alone. Every key a query names, in `meta_query` at any depth or as `meta_key`, needs the manifest's `[meta] keys` grant, as reading the meta does; a query names its post types as before
- A query naming any other variable, a nested meta query, a list value or `relation`, a cast, `compare_key` or `type_key`, `IN`, `BETWEEN`, `NOT EXISTS` and the numeric comparisons, two negative clauses on one key under `AND` (which share a join in PHP), `orderby` `none`, `false`, an empty list or a meta key, sticky posts with an extension's single post type (which may have an archive), and the global post of `get_post( 0 )` answer `failed` as not served
- `mail::send` is `wp_mail()` through the site's transport (ADR 0016), with its filters and checks, waiting for the relay as PHP waits: the recipients and headers of the lists joined as `wp_mail()` splits its text arguments. A recipient holding a comma or a header holding a line break, which PHP takes whole, attachments, which the transport does not send yet, and mail from an action (activation, deactivation), which sends its mail once it commits, are not served
- `assets::add_inline` of a style is `wp_add_inline_style()` on a style an extension registered: `<style>` tags taken out of the code as PHP takes them, empty code and `0` left out, printed after the stylesheet as `wp_print_styles()` prints it from the next time it prints (`reference/inline-styles/golden.php`). Inline styles on core's handles are not served
- The test extension's routes `/query/<case>`, `/post/<id>` and `/mail` and the plugin it stands in for run the same queries over `reference/rest/extension.sql`, and the answers are PHP's (`reference/rest/extension.list`)

### Scripts and styles (SDK 0.6)

- Scripts go through hs-admin's port of `WP_Scripts` (`hyscribe_admin::assets`), which the admin and the login page print with, so a page has one script queue: `assets::register` of a script is `wp_register_script()`, its `src` a file of the package's `public/` served from `wp-content/plugins/<id>/` or, for the active theme, `wp-content/themes/<id>/`, an empty `src` an alias, and `placement` `true` for `in_footer` (`false` or empty for the head). A handle registered already, core's included, is left as it is, as PHP leaves it, though `in_footer` still applies; a script that would need itself through its dependencies is refused, where PHP would recurse until it runs out of memory
- `assets::enqueue` of a script, an extension's or core's (`jquery`, `comment-reply`, `wp-i18n`), on a page view; `assets::add_inline` is `wp_add_inline_script()` `before` or after, its `<script>` tags taken out as PHP takes them; `assets::add_data` is `wp_script_add_data()` of `strategy` (`defer` or `async`) and `fetchpriority`, checked as `WP_Scripts::add_data()` checks them; `assets::set_script_translations` adds `wp-i18n` and loads no file on an English site, where PHP finds none either, and answers `failed` on a site in another language and for a script core registers
- They print in `wp_head` at priority 9 and `wp_footer` at 20 on block and classic themes' pages alike, in WordPress's order, dependencies first: a script that needs one missing is left out, a delayed strategy holds only while every enqueued dependent allows it and no inline script follows it (a blocking one keeps `data-wp-strategy` and moves to the footer when no dependent stays in the head), and a dependent's higher fetch priority is taken with `data-wp-fetchpriority`; the core scripts a block theme's blocks enqueued print first and once. Inline code is escaped as `WP_HTML_Tag_Processor` escapes a script's text. `wp_enqueue_scripts` now fires for the extensions on a block theme's page too. Checked against `reference/scripts/golden.php` (`crates/hyscribe-admin/tests/golden/scripts.tsv`) and, end to end, against the plugin the test extension stands in for (`x25scripts` of `reference/plugins/golden.sh`)
- A style takes its medium from `placement` (`all` when empty), and `assets::add_data` of its `rtl` or `suffix` is taken and changes nothing, as the site is left to right (`reference/inline-styles/media-golden.php`); a style with dependencies, the other data keys, and an extension's style on a block theme's page, whose head prints core's styles only, are not served
- Not yet: scripts in hs-admin's extension pages, `module_dependencies`, a logged in viewer's nonce in core script data (`wp-api-fetch`), translation files

### Writing posts and the clock (SDK 0.6)

- `posts::insert` is `wp_insert_post()` of a new post, so an activation creates its content as PHP does (Contact Form 7's first form, Elementor's default kit). The post type must be in the manifest's `post_types` and registered by the extension in its `init`, which says how the save treats it (`hierarchical`, `supports`, `query_var`, `rewrite`), and each `meta_input` key in `[meta] keys`. The keys served are the post's fields (`post_title`, `post_content`, `post_status` draft, publish or future, `post_name`, `post_parent`, `post_date` and the rest) and `meta_input`; `ID`, `post_author` (the current user's), `tax_input`, `post_category` and a key not listed answer `invalid`
- The save is HyScribe's own `wp_insert_post()` (`hyscribe-write`), sanitizing as PHP sanitizes (kses unless the user may post unfiltered HTML) and writing PHP's rows: the slug made unique, the default comment and ping statuses of its supports, the GUID `get_post_permalink()` gives with plain links, the meta. Its hooks reach every extension: `wp_insert_post_data` (sensitive, as it changes a save after its checks; its answer is taken where it reads back as a row of the same post type), then `transition_post_status`, `new_to_{$status}`, `{$status}_{$post_type}`, `save_post_{$post_type}`, `save_post`, `wp_insert_post` and `wp_after_insert_post`, the post crossing as `WP_Post`'s JSON. `wp_insert_post_data`'s `$postarr` crosses as the extension gave it, without `wp_parse_args()`'s defaults
- Served in the Plugins screen's actions (activation, deactivation), as the administrator acting, in the action's transaction; elsewhere it answers `failed`. Not yet: updates, a pretty link of the type (pretty permalinks with its rewrites on), a hierarchical post's link below a parent, `wp_insert_post_parent`, `wp_insert_post_empty_content` and `pre_post_insert`
- `clock::time` is the request's `time()`; `clock::current_time` is `current_time()`, `mysql`, `timestamp`, `U` or any `date()` format, in the site's time zone or in UTC. The SDK's test host answers from `State::now`, `gmt_offset` and `times`, so a port's tests are deterministic
- Plugin owned tables (`db_tables`) still refuse the package. They need a manifest grant naming each table and its schema, created on activation under the site's prefix and dropped only by an uninstall, typed queries against them in place of string-built SQL (ADR 0006), and a decision on what a switch back to PHP keeps

## WordPress hook points in every subsystem

Decision, 2026-11-16:

- Every subsystem exposes WordPress's filter and action points under their WordPress names, with WordPress's argument order, so an existing plugin converts to a HyScribe extension by attaching to the same hook names
- With no extension attached they are plain calls with no cost. Within `hyscribe_model::hooks::scoped`, with the runtime's request as the dispatcher (MVP 11.2), a hook an extension attached to crosses to it as PHP values; the embedder enters the scope for each request it serves, its blocking tasks included (MVP 11.3)
- Security and performance still come first: a hook can never skip a check, and hooks run in bounded time. The grants enforce the first (ADR 0022's 2026-11-25 amendment): a hook that can answer a REST request before its checks or replace what they let through (`rest_pre_dispatch` and the other REST dispatch hooks), that changes a save or an upload after its checks (`rest_pre_insert_{$post_type}`, `wp_handle_upload`), or whose answer decides a check (`registration_errors`, `lostpassword_errors`, `post_password_required` and the like) needs the sensitive grant, which the administrator approves apart; named as a plain action or filter it refuses the package. A hook newly fired before a check joins the host's list in the same change, and any other hook's answer goes through the checks the value it replaces goes through
- Decided so far: images (ADR 0015), mail (ADR 0016), cron (ADR 0017), login (ADR 0018) and REST (ADR 0013)

What crosses in 11.2: a hook whose value and arguments are booleans, integers, floats, strings, PHP values or lists of strings, which covers every `apply_filters()` and `do_action()` call of the login, lost password, registration, personal data and oEmbed paths with such values, and of the subsystems' hook traits `wp_mail_from`, `wp_mail_from_name`, `wp_mail_content_type`, `wp_mail_charset`, `wp_editor_set_quality`, `jpeg_quality`, `image_make_intermediate_size`, `wp_generate_attachment_metadata`, `add_attachment`, `oembed_fetch_url`, `embed_oembed_html`, `wp_feed_cache_transient_lifetime`, `rss_enclosure`, `atom_enclosure`, `img_caption_shortcode`, `img_caption_shortcode_width`, `post_gallery`, `use_default_gallery_style`, `gallery_style`, `wp_{$type}_shortcode_override`, `wp_{$type}_extensions`, `wp_{$type}_shortcode_library`, `wp_{$type}_shortcode_class`, `wp_mediaelement_fallback`, `wp_navigation_should_create_fallback`, `nav_menu_attr_title` and `nav_menu_description`, and since 11.3 `body_class` on the front end and `admin_footer_text` in hs-admin. A hook whose value or arguments are objects (`WP_Post`, `WP_REST_Request`, `WP_REST_Response`, `WP_User`, `WP_Error`, a query's arguments, a mail's arguments, a size list, a term, a menu item, an HTTP request's arguments, an uploaded file, the `authenticate` result) does not cross yet: its value stays as it was until its PHP shape is ported and checked against PHP, as those of the values below are.

Actions that print (SDK 0.3, ADR 0023's 2026-11-23 amendment): a callback on `wp_head`, `wp_footer` or `wp_body_open` prints the string it answers where the action fires, among core's callbacks by priority (core's first at the same priority, as core adds them first), as a PHP callback's `echo` does; any other answer prints nothing. The few core adds after plugins load come after an extension's at the same priority, as in PHP: on a block theme's `wp_head`, the viewport tag (0), the title tag (1) and the script modules (10).

The head (block themes and classic ones): `wp_head` reaches extensions on every front end page, and so do `wp_get_document_title()`'s filters, run where PHP runs them (the title tag, a feed's title, the embed page): `pre_get_document_title`, whose answer other than `''` or `'0'` is the title as it is, unescaped, as in PHP; `document_title_separator`; `document_title_parts`, an array of `title`, `page` and `tagline` or `site`, whose parts are joined as `array_filter()` and `implode()` join them; and `document_title`, among core's `wptexturize`, `convert_chars`, `esc_html` (10) and `capital_P_dangit` (11), which escape what the extensions' parts give. `wp_robots` runs among core's callbacks (`wp_robots_noindex` and the rest, at 10), a directive with a string value printed as `name:value` and any other printed by name when PHP's `empty()` says it is not, the whole content through `esc_attr()`; an answer that is not an array is not taken. An SEO port takes core's canonical link and title tags off with `hooks::remove_core` in a `wp_head` callback at 0, as Yoast SEO's `remove_action()` calls do; the embed page's canonical link, on `embed_head`, stays.

Values that are arrays or objects (2026-11-30): such a hook crosses as `types.value` JSON, an array in PHP's key order (a list as a JSON list, keys kept where `array_filter()` left gaps) and an object as its public fields, `WP_Post` as `get_post()` gives it (without `to_ping`, `pinged` and `post_content_filtered`, which the host does not read). An answer of another type than the value, or for image attributes one holding an array, leaves the value as it was. Served, with WordPress's arguments, among core's callbacks by priority:

- `render_block` and `render_block_{$name}`: the HTML and the parsed block (`parentLayout` in it below a block with a layout), after core's block supports (10) and before the directives of an interactive block are processed; the `WP_Block` instance is not handed over
- `the_password_form`: the form, the post and the message (none for a visitor)
- `wp_get_attachment_image_attributes`: the attributes (`width` and `height` as integers, printed as `absint()` reads them when numeric), the attachment and the size, before a post thumbnail's `wp-post-image` class, which core adds after the extensions' at 10
- `wp_nav_menu()` and `Walker_Nav_Menu`: `wp_nav_menu_args`, `wp_nav_menu_container_allowedtags`, `nav_menu_css_class` (core's `wp_nav_menu_remove_menu_item_has_children_class()` at 10), `nav_menu_item_id` (core's `_nav_menu_item_id_use_once()` at 10), `nav_menu_item_attributes`, `nav_menu_item_title`, `nav_menu_link_attributes`, `walker_nav_menu_start_el`, `nav_menu_submenu_css_class`, `nav_menu_submenu_attributes`, `wp_nav_menu_items`, `wp_nav_menu_{$slug}_items` and `wp_nav_menu`: the arguments as an object (`menu` the menu found, as `WP_Term` without `term_group` and `term_taxonomy_id`, when it was empty) and each item as its `WP_Post` with what `wp_setup_nav_menu_item()` and the page's context set (`type_label`, `url`, `classes`, `current`, `current_item_ancestor`, `current_item_parent` and the rest, `menu_order` counted from 1)
- `sidebars_widgets`
- Checked against the plugin the test extension stands in for in its `values` state, over `reference/plugins/values.sql`: the marks its filters leave on three block theme pages and the three menus the test theme prints (`reference/plugins/values-golden.sh`, `extension-values.tsv`)
- Not yet: `comment_form_defaults` and `comment_form()`'s other filters (the form is not built from its arguments' array), `render_block_data`, `pre_render_block`, `wp_nav_menu_objects`, `nav_menu_item_args`, `pre_wp_nav_menu`, `dynamic_sidebar_params`, `the_posts_pagination_args`, `wp_get_attachment_metadata` and the hooks handed a query, a user or a REST request

## Themes

| Theme type | HyScribe approach |
| --- | --- |
| Block theme | Mostly data: `theme.json`, `templates/*.html`, `parts/*.html`, `patterns/`. HyScribe can render many block themes directly with little or no Rust code; a component is only needed for `functions.php` logic |
| Classic theme | PHP templates are ported to templates (engine to be chosen in its own ADR) following the same template hierarchy; `functions.php` logic becomes a Rust component |
| Child theme | `stylesheet` points to the child, `template` to the parent; lookup falls back child then parent, as in WordPress |

Theme assets (`style.css`, images, fonts, JS) are copied from the original theme into the package's `public/` folder, so an installed theme is self-contained in `hyscribe/themes/<slug>/`. For existing sites, files missing from the package fall back to the original `wp-content/themes/<slug>/`.

## Lifecycle

- `hyscribe plugin install <file>`: checks the signature `<file>.minisig` beside a local `.hyx` package against the hosted registry's key list kept in `registry/` or a key in `EXTENSION_TRUSTED_KEYS` (ADR 0024; without one it needs `--unsigned`), checks the package and loads its component once, keeps the archive as `packages/<slug>-<version>.hyx` with its signature, and unpacks it into `plugins/<slug>/` with `origin.txt` (MVP 11.3). A version the registry revokes, or one signed by a revoked key, gets a `revoked` line in its `origin.txt` and stops loading. `hyscribe theme install` follows in 10.7
- `hyscribe plugin delete <id>`: removes `plugins/<id>/` (files, approval and `faults.txt`) and the plugin's kept packages; a plugin `active_plugins` names is refused with a note to deactivate it first, as the Plugins screen refuses to delete an active plugin, and nothing changes. The Plugins screen itself never deletes (`delete_plugins` is never granted). The command writes nothing to the database: PHP's `delete_plugins()` touches only the PHP plugin's own `uninstall_plugins` entry and update transient, which belong to the plugin that stays installed for a switch back
- The Plugins screen lists the installed extensions as PHP lists the plugins they stand in for, and shows what each asks for before activation, where an unsigned or operator-signed package came from, and, from the kept registry index, an update row in PHP's markup with the command that installs the update, or an error row for a revoked version (ADR 0024); activating approves it (`approved.ext.toml` in its folder), deactivating takes the approval back, and an update that asks for more needs activating again
- Activation writes to the same WordPress options (`active_plugins`, `template`, `stylesheet`) so that PHP WordPress sees the original plugin or theme as active when switched back: `active_plugins` gets the manifest's `replaces` file, as PHP writes it
- Activation and deactivation hooks map to the plugin's own `activate` / `deactivate` exports, run where PHP fires `activate_{$plugin}` and `deactivate_{$plugin}`, between `activate_plugin` and `activated_plugin` (and their deactivation pairs), their database work in the action's transaction; an activation whose component does not load or whose export fails leaves the plugin inactive, as a fatal error leaves a PHP plugin (ADR 0022's 11.3 amendment)
- Each request runs the extensions `active_plugins` names that are installed and approved, with the grants of their approval, then the active theme's component (ADR 0023): the one installed in `themes/<stylesheet>/` and approved there, a child running only with its parent (`template`) installed beside it; each is compiled once per installed version. A theme renders its templates in an instance of its own, beside the one answering its callbacks, both under its one budget
- Upgrades swap the component atomically; requests in flight finish on the old instance

## Content filters and read only options (2026-11-28)

- The front end's `the_content` runs core's callbacks and the extensions' by priority, as `apply_filters()` does: core's `autoembed` at 8 and `do_blocks` at 9, the formatting at 10, `do_shortcode` and `capital_p_dangit` at 11, `wp_filter_content_tags` at 12 and `convert_smilies` at 20, an extension's callback after core's of the same priority. An extension at 9 (a page builder) sees the rendered blocks and runs before `wpautop()` and `wptexturize()`; one that takes them off with `hooks::remove_core` changes the content after it, in the same request, until it restores them. The excerpt and the REST `content.rendered` honour a removal too, as `wp_trim_excerpt()` and `get_the_content()` run the same filter; extensions' own callbacks are not yet run on those two paths
- A callback that answers something other than a string leaves the content as it was
- A removal is the request's (the host drops everything with the request), and only the callbacks listed above, on `the_content`, can be taken off: another name or priority answers `invalid`, a hook the manifest does not list `denied`
- Reading `blogname`, `blogdescription`, `home`, `siteurl`, `html_type`, `timezone_string`, `gmt_offset`, `date_format`, `time_format` and `start_of_week` needs no `options` grant: `get_bloginfo()`, the feeds and the date functions show them to every visitor. Every other option, and every write, needs the name in the manifest; `admin_email` (the owner's address) and `disallowed_keys` (the owner's moderation list) are not in the open list, so an extension that wants them names them
- Checked against PHP by `reference/plugins/golden.sh` (the `x13hooks-content` rows of `extension-pages.tsv`: the plugin the test extension stands in for adds `the_content` filters at 9 and 10, and the page shows their order; a removal of `wpautop` or `wptexturize` does not show in a block theme's page, whose posts have no `wpautop()` and whose template is texturized as a whole, so the removals are tested at the core callbacks' own functions)
