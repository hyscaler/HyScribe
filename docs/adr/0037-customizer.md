# 0037: The Customizer

- Status: Accepted (2026-12-30). All four stages are built, but for what [not-supported.md](../operators/not-supported.md) lists
- Date: 2026-12-24

## Context

ADR 0023 decided that the Customizer is ported (screen, preview, publish) and left drafts, scheduling, theme previews, lock takeover, shared preview links and starter content out. When this was written nothing of it was built: every Customizer request answered 501, hs-admin linked to none of it, and the admin actions refused its flags (`wp_customize`, `customize_changeset_uuid`). Issue 48 is what is left of the missing classic screens (classic menus and widgets are served), and issue 79 reports that a theme's `customize_register` callbacks are never called, so the SDK's `customize` interface has no host behind it.

### What WordPress does

- `wp-admin/customize.php` needs the `customize` capability (`edit_theme_options`, and `unfiltered_html` or `edit_css` for Additional CSS), refuses a theme that is not the active one (a theme preview is left out), and prints the controls frame: the panels, sections and controls the manager collected, with their JSON settings, as `_wpCustomizeSettings` for `customize-controls.js`. The site itself loads in an iframe whose URL carries `customize_changeset_uuid`, `customize_theme` and `customize_messenger_channel`, and the two frames talk over `postMessage`
- `WP_Customize_Manager` is made early (`plugins_loaded`, `_wp_customize_include()`) when the request is `customize.php`, a preview (a changeset UUID or `customize_theme` in the query or the posted `customized`), or the Ajax actions `customize_save`, `customize_trash`, `customize_refresh_nonces`, `customize_dismiss_autosave_or_lock`, `customize_load_themes`, `customize_override_changeset_lock`, `customize_loaded_components`, `update-widget` and the menu actions. `wp_loaded` fires `customize_register`, where core registers its own panels, sections, settings and controls (`register_controls()`: Site Identity, Colors, Header Image, Background Image, Menus, Widgets, Homepage Settings, Additional CSS, Themes) and the theme's `functions.php` callbacks add theirs
- A setting (`WP_Customize_Setting`) has an id, a `type` (`theme_mod`, `option`, or a custom type that a plugin saves), a `capability`, `theme_supports`, a `default`, a `transport` (`refresh` or `postMessage`) and `sanitize_callback`, `sanitize_js_callback` and `validate_callback`, which its constructor attaches to `customize_sanitize_{id}`, `customize_sanitize_js_{id}` and `customize_validate_{id}`. `get_theme_mod()` does not read a setting's default: only the second argument of the call is its default. The registered default is the Customizer's own, for what the control shows and for a setting the changeset leaves unset
- The preview is the site's page, answered by the same request path with each setting's `preview()` attached: a `theme_mod` setting filters `theme_mod_{name}`, an `option` setting filters `pre_option_{name}` and `default_option_{name}`, and the values come from the changeset (`customize_changeset_uuid`) plus the posted `customized` JSON of a refresh, each through `sanitize()`. Nothing is written. The preview needs a nonce (`preview-customize_{stylesheet}`) and the `customize` capability, and marks its pages `noindex` and no-cache
- Saving (`customize_save`, nonce `save-customize_{stylesheet}`) writes a `customize_changeset` post (`post_name` the UUID, JSON `post_content` of each setting's `value`, `type`, `user_id` and date, status `auto-draft` while editing, `publish` when saved), checks each setting's own capability, validates and sanitizes each value, and on publish applies the values through `WP_Customize_Setting::save()` (`update_theme_mod()`, `update_option()`, the `custom_css` post and `custom_css_post_id` mod, `nav_menu` and `nav_menu_item` terms and posts, `widget_*` options and `sidebars_widgets`), firing `customize_save_{id}` and `customize_save_after`. Drafts, scheduling, the lock and autosaves belong to the same code

## Decision

The Customizer is served in four stages, each complete, tested against PHP and committed by itself. A stage that is not built answers 501.

### Stage 1: this ADR

The decision, the stages and the preview's security rules below.

### Stage 2: registration (issue 79)

- The host fires `customize_register` where PHP's manager does, on the Customizer's own requests only (the screen, a preview, `customize_save`), never on an ordinary page, so a site that does not use the Customizer pays nothing
- The theme extension's `customize` calls (`add` and `remove` of a panel, section, setting, control or partial) are collected in the request's registry in the order PHP keeps them: a later `add` of an id replaces the earlier in its place, a `remove` takes it out. Arguments are checked as the other theme calls' are (a JSON object, bounded in size and number); callbacks are kept by number with the extension that registered them
- A setting answers its type, default, capability and transport as `WP_Customize_Setting`'s properties do (an argument given as null is not given, as PHP's `isset()` takes it), and its `sanitize()` and `validate()`. `sanitize()` is `apply_filters( "customize_sanitize_{id}", $value )` with the setting's `sanitize_callback` among the extensions' filters at priority 10, where the constructor adds it, called with the value and the setting's id; a callback that does not answer gives null, which is invalid and never applied. `validate()` is the same over `customize_validate_{id}` with the `validate_callback` and an empty list of messages for a `WP_Error`: a callback or filter answers the messages so far as a list of texts or one text, and a value is valid when none remain; a null value, or a callback that does not answer, is invalid with `Invalid value.`. A setting's id is kept as `WP_Customize_Setting` rebuilds it from its base and the keys between brackets
- `value()` reads the stored mod or option and belongs with the screen of stage 3, as does the option type's `sanitize_option()` step and `sanitize_js_callback`
- This stage ships with no screen: it is the part of the Customizer that issue 79 asks for, a place where a theme's settings, their defaults and their sanitizing are taken, and stage 3's saves and preview are its first readers. It changes no page and writes nothing. `get_theme_mod()` is unchanged, as PHP's is

### Stage 3: the screen for the active theme's core sections

- `/hs-admin/customize` (PHP's `customize.php`) for the active theme, with core's own sections: Site Identity (site title, tagline, site icon, custom logo), Homepage Settings (`show_on_front`, `page_on_front`, `page_for_posts`), Additional CSS (the `custom_css` post and its `custom_css_post_id` mod, for a user with `edit_css`), Colors and Header and Background Image where the theme supports `custom-background`, `custom-header` or its own colour settings. The controls scripts and styles of WordPress 7.2 (`customize-controls`, `customize-preview`, `customize-base`, `customize-views`, `customize-selective-refresh` and the controls' dependencies) are served as they are, from the same embedded WordPress assets as the rest of hs-admin; no script is rewritten
- `customize_save` through `admin-ajax.php` writes the changeset as PHP writes it (the `customize_changeset` post, `post_name` the UUID, the same JSON, `auto-draft` then `publish`, the same post meta and the same `customize_save_{id}` and `customize_save_after` actions), and applies each setting as `WP_Customize_Setting::save()` does, each a write oracle action recorded from PHP. Starter content is skipped (ADR 0023, question 9), a listed difference
- The preview is a page of the site, answered by the ordinary front end with the changeset's values laid over `get_theme_mod()` and `get_option()` for that request alone: see below. The selective refresh partials of core's own settings (site title, tagline, custom logo, header and background) are served with it
- Out: drafts and scheduling, the lock and its takeover, autosaves, the theme browser panel and theme previews (`customize_theme` other than the active theme refuses), preview links shared with other people, and the starter content

### Stage 4: the Menus and Widgets panels and the theme's own controls

- The Menus panel (the nav menu settings, items and locations over the classic menus HyScribe already writes) and the Widgets panel (the sidebars and widget settings over the classic widgets it already reads and writes), each saved as PHP saves it
- A theme's own panels, sections, settings, controls and partials from stage 2's registry, including a custom control's markup from its render callback and its `active_callback`s, and selective refresh for a theme's `postMessage` settings. A control's markup is the extension's own, escaped by it, as an admin page's is (ADR 0023 and docs/EXTENSIONS.md)

### The preview's security

- Previewed values never reach another visitor or a cache. A preview request carries the user's login cookie and a nonce, and is answered only to the user it was made for: it is never stored by the page cache (ADR 0027), never given a public `Cache-Control` and never served from one, it answers `Cache-Control: no-store` with `X-Robots-Tag: noindex` and the `noindex` robots meta, and the value overlay lives in the request's own state, which no other request can read. The overlay is not written to the object cache, the options cache or the transient store: it is applied as a filter above them
- Who may load it: a request with a `customize_changeset_uuid` or posted `customized` is refused with 403 unless it carries a valid login and the `customize` capability, and each setting applies only if its own capability passes for that user (the `edit_theme_options` default, `edit_css` for the CSS, a plugin's own for a custom setting); a setting the user may not change is dropped from the overlay, never applied. The changeset's author must be the user, or the changeset is another's and is refused
- Nonces: `preview-customize_{stylesheet}` for the preview frame, `save-customize_{stylesheet}` for saves, the nonces PHP defines for each Ajax action and `customize_refresh_nonces` to renew them; each is checked before a value is read, with the 403 and `-1` answers PHP gives. A nonce is per user and stylesheet, so one made for another theme or user fails. A GET that names only a changeset UUID carries no nonce, as in PHP: it shows the author's own stored changeset to that logged-in author, nothing posted counts without a nonce, and an answer is never cached or framed by another site
- Framing: the preview frame is a page of this site only. The controls frame answers `X-Frame-Options: SAMEORIGIN` and `Content-Security-Policy: frame-ancestors 'self'` (PHP sends `SAMEORIGIN` from `send_frame_options_header()`), and the `postMessage` channel is checked against the site's own origin and the `customize_messenger_channel` of the request, which the host only echoes after validating it as a short token. A preview of an address that is not the site's own (another host, a scheme or port that differs from `home`) is refused
- Values: every posted value passes the setting's `sanitize()` and `validate()` before it is overlaid or saved; a value that fails is not applied. The overlay is bounded (at most 1,000 settings and 1 MiB of JSON a request), the JSON is parsed with the bounds of the other REST bodies, and it has a fuzz target
- Writes keep ADR 0003: only what PHP writes. A setting of type `option` writes only an option the theme's grants name, so a theme cannot write `siteurl` through the Customizer (ADR 0023)

### What stays out

A menu item's setting set to `false` deletes a menu item only: PHP deletes whatever post has the ID, without that post's own capability.

Scheduled changesets, a changeset of another user (PHP lets anyone who may customize go on from and publish it; here only its author does) and its takeover, autosaves and a changeset that holds them, previewing another theme (and `customize_stashed_theme_mods`), the Themes panel, preview links for other people, starter content, `customize_load_themes`, and Customizer controls that load external services. Each answers 501 or is absent, and is listed in docs/operators/not-supported.md when its stage ships.

### Size of each stage

- Stage 1: one document
- Stage 2: small. A registry in `hyscribe-http`'s theme state, one request method in `hyscribe-ext` to call an extension's callback by number, the test theme's registration callbacks, and tests with no new golden
- Stage 3: large. A new admin screen and its Ajax actions in `hyscribe-http` and `hyscribe-admin`, the changeset and settings writers in `hyscribe-write` with a write oracle action for each save kind, the preview overlay in the front end, embedding WordPress's controls scripts and styles in `hyscribe-assets`, and goldens of the screen, the preview and the saves from PHP
- Stage 4: large. The menus and widgets panels and a theme's controls and partials, each with its saves and goldens

## Consequences

- Stage 2 closes issue 79's question of where a theme's registrations are taken: in the registry that `customize_register` fills on the Customizer's requests. Core's own registrations arrive with stage 3, so a theme's `get_theme_mod()` reads need nothing from it
- A theme author can test a theme's registrations and sanitizing with the SDK's test host before the screen exists
- Stage 3 touches the front end's request path for the preview; its overlay is the one place where a stored value is replaced for a request, and a reviewer reads it with SECURITY_MODEL.md
- No SDK 0.9 interface changes: stages 2 to 4 use the `customize` interface as it ships

## Amendment, 2026-12-25: selective refresh

- The preview tells its frame the partials the user may refresh (`_customizePartialRefreshExports`) and answers `wp_customize_render_partials` with PHP's JSON: the partials core registers (the custom logo and the custom header; core has none for the title, tagline or Additional CSS, which themes add), those a theme or extension adds through `customize`, and those `customize_dynamic_partial_args` answers for. A partial needs its own capability and every one of its settings to be one the user may change, as in PHP
- The nonce is checked where the partials render: PHP renders the stored values without one, HyScribe answers 403 `expected_customize_preview`, as it does for a changeset of another author. The answer is never cached, and one request renders at most 100 partials into 200 containers and 4 MiB; a partial past the last limit answers `false`, for which the frame reloads the page
- A render callback runs as any callback of its extension, under its grants and limits; one that fails answers `false`
- The header image's data (`header_image_data`) is previewed as an array, which no other core setting is

## Amendment, 2026-12-25: the Menus panel, active panels and two hooks

- The screen prints the Menus panel of WordPress 7.2 for a theme with menus: its sections, controls, templates and data, after the panels and sections the theme's own `customize_register` callbacks added at the default priority. Its three Ajax actions each check `edit_theme_options` (`customize` for a new page or post, with the type's own capability to publish) and PHP's nonce for that action. The panel's pages and posts are drafts of the changeset: they are published with it, become drafts when it does, and go to the trash with it
- The preview tells its frame which panels, sections and controls are active, as the script hides what it does not name. Core's own are named whether the theme has them or not
- A previewed menu carries the arguments it was printed with and their HMAC, and a widget its ID, so that the frame asks for that one part again. Arguments whose HMAC does not match, or a menu call the frame may not repeat, render nothing. A widget's partial renders in its sidebar only when that sidebar lists it, and its setting's capability is checked as any partial's
- `customize_controls_enqueue_scripts` fires on the Customizer's screen and `customize_preview_init` in its preview, both without PHP's manager, under the extension's own grants. `is_customize_preview()` is true for a classic theme in a preview and nowhere else
- A widget of an extension keeps its place in a sidebar's setting and is rendered and refreshed in the preview. One registered with its form is edited in the panel as core's are: `update-widget` runs its `update()` and `form()` under its own grants and limits and signs the instance they make. One without a form is left out of the panel, as a widget no class registers is

## Amendment, 2026-12-28 (accepted 2026-12-30): settings inside an option

- A theme's setting may be one key of an array, of an option its manifest owns or of a theme mod. The ownership is judged on the option itself, so no key reaches an option of WordPress's
- The settings of one save that share an array are laid over the stored one in turn and it is written once for each, as PHP does; an array nothing has is made, and a value that is no array becomes one

## Amendment, 2026-12-28 (accepted 2026-12-30): own types and core's entries

- A theme's own type of panel, section or control is data: its JSON and its JavaScript templates, which the browser renders. The host refuses a template with a `<script`, `</script` or `<!--` in it, so it stays inside its element, and runs none of it
- `customize.change` takes only what presents an entry. A capability, a callback, a default or a type stays core's, so a theme never widens who may change a setting of WordPress's nor how it is checked. On the screen, core's id added again counts as such a change; a save keeps using the theme's setting for a theme mod added again, never for an option of WordPress's
- An entry that cannot be shown is left out alone: one theme's control never takes the Customizer away
- No new permission: the interface is the theme world's, and an option still needs to be the extension's own
