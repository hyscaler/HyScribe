# History

Dated log of project events and decisions, newest first. Add an entry whenever a decision is made, a milestone changes state, or direction shifts. Link ADRs where they exist.

## 2027-01-02: Searches and stores without conditional writes

- A list that is a search reads its matching posts once: one statement gives the IDs in order (up to 10,000 matches), the page's posts are then read by ID, and the count comes from the same answer. Before, the page and the count each scanned every post. More matches than that are read as before
- `STORAGE_CONDITIONAL_PUT=no` keeps uploads in S3 stores that refuse `If-None-Match: *`, such as Backblaze B2: HyScribe asks whether the name is free and lets only one put of a name run at a time, which holds for one writing instance ([ADR 0029](docs/adr/0029-object-storage-for-uploads.md), amendment of 2027-01-02)

## 2027-01-02: v0.2.18

- The largest release since v0.2.9: v0.2.17 with everything built since v0.2.9 that no release held yet. It is described in the entries below, dated 2026-12-24 to 2026-12-31, among the entries of the releases up to v0.2.17, which held single fixes only
- HyScribe SDK 0.10. Packages built for SDK 0.1 to 0.9 still load, and v0.2.17 does not load a package built for 0.10
- The Customizer for the active theme, the classic editor where a plugin turns the block editor off, updating and deleting plugins and themes from hs-admin, the classic image editor, `hyscribe search-replace`, user switching (off by default) and the forms of personal data requests
- Fixed: an extension's time limits stretched where the machine wakes a sleeping thread late, as macOS and Windows do. The thread that counts a call's milliseconds counted its own sleeps of one millisecond, so a call that never ends ran about seven times its limit on a loaded Mac and about four times on Windows; on Linux it kept its limit. It now counts the time that passed (ADR 0022)
- An extension's reads start no write action, so a page under a theme package asks the database for much less, and the page cache keeps more of the pages an extension took part in

## 2027-01-01: v0.2.17

- A security release: v0.2.16 with the fixes below
- Fixed: the front end printed no Site Icon, and `/favicon.ico` always redirected to WordPress's grey logo. Every page's head now prints the four icon tags at `wp_head` priority 99 as `wp_site_icon()` does, for block themes and theme packages alike, sharing one builder with hs-admin and the login screen, and `/favicon.ico` redirects to the 32 pixel icon, or to the grey logo when the site has none, with PHP's headers. The `get_site_icon_url`, `site_icon_meta_tags` and `do_faviconico` hooks are honoured, and an extension may take `wp_site_icon` off `wp_head` at 99. A site without an icon reads nothing more from the database, and a cached page is dropped when the icon changes
- Fixed: Appearance, Themes printed a Live Preview button with an empty link for a classic theme that is not active, which only reloaded the screen. The button is now left out of the grid, its JSON and both templates wherever its link would be empty
- Fixed: a message whose `Reply-To` header, or one of whose recipients, is no address was refused whole. That address is now left out and the message sent, as `wp_mail()` does; a contact form whose mail template names a field the form lacks sends its mail again
- Security: a contributor or an author could learn the title of a post they may not read, and an author or an editor that of a personal data request. The breadcrumbs block also named a draft or private page above a published one to visitors. Titles are now shown, and parents set, only where the reader has the right to that post. Reported by Ugur Celik (ucsurf)
- Security: a large request body could take many times its size in memory before any login was checked, so a visitor could have the service stopped on a machine with little memory. Every release up to v0.2.16 is affected, with or without extensions. A body is now held once and read once, and what is copied out of it is bounded (docs/SECURITY_MODEL.md). Reported by boy00720
- Comment authors' email and IP addresses are kept from REST comment searches by users who do not moderate comments, and comments such users may not read are kept out of their search totals
- Drafts, pending, scheduled and trashed posts of others are kept from authors and contributors in REST lists and their totals, and private ones from users who may not read them; the same in the content query ability
- Password protected posts are kept out of the searches of logged in users who may not edit them, on the front end and in the REST API
- User logins are kept from REST user searches by users who may not list users
- A post's password is no longer compared for a user who may not read the post
- A post a user may not read is no longer named on the comments screen filtered to it
- Admin comment edits refuse what WordPress 7.2 refuses, and only moderators set a comment's user and IP address
- Quick Edit, Bulk Edit and the media grid move items to the Trash only for users who may delete them, and refuse internal statuses
- Each of these is listed among the deliberate differences in docs/COMPATIBILITY.md
- Fixed: a core option stored with autoload off, no or auto-off (by an import tool, a plugin or SQL) read as empty on the front end, so a static front page showed the latest posts. The statement that loads the autoloaded options now also takes the rows of the options the host reads under a fixed name (`READ_WHEN_OFF`, kept complete by a test) and of the `widget_` and `theme_mods_` options, so a page view sends no further query and no unrelated off row is held in memory. A taxonomy's `_children` option is read by name when not loaded. PHP's pages over such rows are recorded in `reference/pages/golden.sh autoload-off`
- Fixed: a style an extension registers with no source (`wp_register_style( $handle, false )`, only inline CSS) printed a `<link>` to the package's folder, which answered 404, beside its inline style. It now prints its inline style alone, as PHP does, whether it is enqueued on its own or reached as another style's dependency. A script with no source and a screen of hs-admin already did
- Fixed: an extension's own admin page answered 501 after an `options.php` save when it is not under Settings, as `settings-updated` was taken only there. A page under any menu is now served with `settings-updated` and any other argument. WordPress prints "Settings saved." itself only under Settings, so a page elsewhere calls `admin::settings-errors( "" )`, which then gives it the saved group's notice: to the extension that registered the group, for the user who saved it, once
- Fixed: Site Health answered 501, on both tabs, while an installed theme package was active (a classic or block theme, a child theme included). Both tabs open with any theme the site has. The Info tab's Active Theme section lists the package's name, version, author, author website, features and folder, and a child theme's Parent Theme section lists its parent, read from `style.css` as the Themes screen reads them, checked against recordings from WordPress 7.2 for a classic theme, a block theme and a child theme. The Info tab does not list inactive themes, and the Status tab runs HyScribe's own checks, not all of WordPress's
- The database server now stops each read of a request at `REQUEST_TIME_LIMIT`; writes, exports, upgrades, cron jobs, the installer and the command line keep reading without that limit
- The read connections follow the requests served at once: twice the CPUs, from 8 to 32, opened as needed, which leaves room under a server's default of 151 for two processes
- A connection whose client takes nothing of its answer for 60 seconds is closed, and one public address holds at most 128 connections at once; loopback, private addresses and trusted proxies are not counted
- A lost password request whose mail the reset limits would refuse now writes no key, and a reset key written alone no longer empties the page cache
- A classic theme's `post_class()` checks the password cookie within the request's 32 passwords
- The locks of random content lookups are bounded as their pools are, without dropping a pool kept
- A dotted `_fields` path is read 64 levels deep

## 2026-12-31: A menu under the mark

- The page cache keeps a page whose extension read only `$_POST`, `$_FILES` or `$_SERVER['REQUEST_URI']`, which no two requests for that page differ in. Before, a form plugin that looks for a posted form on every page kept every page out of the cache
- Extensions hear `pre_update_option_{$option}` and `pre_update_option` at every option save, after `sanitize_option()`, for options their grants let them read (never a secret one); an answer is stored only where they may write the option, and a filter that fails keeps the value the save had
- An extension's own post type takes the status `private` in `posts::insert` and `posts::update`, its password emptied as `wp_insert_post()` empties it; visitors and users without the type's `read_private_posts` never see such a post
- `posts::insert` and `posts::update` take `to_ping`, cleaned as `sanitize_trackback_urls()` cleans it
- An extension's kept files may lie one sub folder down, `<folder>/<sub>/<name>`, made with the first file and deleted with the last; names are plain ASCII as before or any UTF-8 `sanitize_file_name()` leaves, and a folder's 512 files and 512 sub folders count its sub folders together
- The HyScribe mark in the toolbar, on admin screens and on pages of the site, opens a menu as the WordPress logo does: About HyScribe and Get Involved (for who may read), and links to the site, the documentation and the issue tracker. The mark still links to the Dashboard ([ADR 0008](docs/adr/0008-hs-admin-emulates-wp-admin.md), amendment of 2026-12-31)
- Fixed: a block theme that replaced a classic one dropped the classic theme's sidebars on its first load, moving the widgets placed under the classic theme back to the block theme's old layout or to Inactive Widgets. As WordPress does, a block theme now registers again the sidebars it keeps in `wp_classic_sidebars`, and passes them on to the next block theme. The trip through a block theme and back is recorded from PHP 7.2
- Extensions hear `display_post_states` wherever `get_post_states()` runs (the posts lists, the Menus screen and the Customizer's Menus panel), with PHP's keys and the post, the answer bounded as `display_media_states`'s
- Site Health's Info tab reads `active_plugins` as `is_plugin_active()` does, so an empty or odd entry no longer lists every plugin as inactive; the Plugins screen still leaves such an option to PHP, which writes it back
- A switch away from an active theme whose `style.css` cannot be read completes, the old theme named by its stylesheet as `WP_Theme` names a theme with errors
- A script registered with a placement other than `true`, `false` or empty is refused by the call itself, on every kind of page, with an error that names the placements taken
- docs/operators/not-supported.md says that no update service ping is sent and what becomes of the scheduled `do_pings` event

## 2026-12-31: Fixes after v0.2.15

- In a Customizer preview the front pages show the previewed Site Icon, and the favicon redirect uses the filtered icon URL
- Export Personal Data and Erase Personal Data now accept requests by username or email address, send or resend confirmation links, and mark requests complete or delete them individually or in bulk

## 2026-12-31: v0.2.16

- v0.2.15 with the two fixes below and nothing else
- Fixed: saving the Menus screen under an installed theme answered 500 and wrote nothing, since v0.2.14. The theme's name was read in a way the save does not allow. Every action of the screen is now tested under an installed theme
- Fixed: a view of the Plugins screen deactivated each active plugin no installed extension stands in for, so PHP WordPress ran without it after a switch back. WordPress deactivates a plugin only when its file is gone, which HyScribe cannot see, so such a plugin now stays active and the screen names it as one HyScribe does not run. A path that climbs out of the plugins folder is still deactivated, as in WordPress
- Fixed: an extension's callbacks on `get_the_guid`, `the_title`, `rest_prepare_{$post_type}` and the excerpt hooks could not ask which post the REST API was preparing, nor in a feed item, a revision or the content abilities. Each now finds its post as `get_the_ID()` answers, as in PHP, the post it replaced put back afterwards, recorded from PHP 7.2 for posts, pages, media and the feeds
- An extension reads `$_SERVER['REQUEST_METHOD']` (HEAD and PUT as sent), with `[request] client`; an answer that read it is not kept by the page cache
- A script registered with a placement other than `true`, `false` or empty is refused with an error that names the placements taken
- A style given the `conditional` data prints nothing and loses its dependencies, as `WP_Styles` has done since WordPress 6.9
- An extension may take `block_core_image_render_lightbox` off `render_block_core/image` at priority 15; the image block then renders without the lightbox
- A submenu page whose slug is its own menu's is accepted as that menu's first entry, with its own title, and both callbacks print on the page
- An extension's SQL over the posts table never reads, writes or makes a privacy request's post (type `user_request`), whatever its `[database]` grant. The Permissions screen now says that writing `posts` or `comments` changes any of them without markup filtering
- Transient grants of SDK 0.10 follow the options rules: a prefix needs at least 4 characters before its `*`, no name or prefix may reach a transient of WordPress or HyScribe, and an install whose transient prefix covers another extension's transients is refused. Calls never reach a core transient, whatever the SDK
- An extension serves a download from an admin page only after checking a nonce the request itself sent. A nonce it made and checked itself no longer counts
- The REST API writes classic menu items: `wp/v2/menu-items` creates, updates and deletes (forced only, as in WordPress) through the same `wp_update_nav_menu_item()` rows as the Menus screen, with the controller's validation and error codes. An item may not link to a post its user cannot read
- Fixed: the REST API's menu item of a post type archive whose type is no longer registered answered `title.raw` as null; WordPress gives an empty string
- Decided by the owner: an extension's own scripts on hs-admin screens need the permission `[admin] scripts` from SDK 0.10, as they run with the session of whoever looks; without it its markup there passes the admin's kses list, and earlier SDKs keep them with a note on the Permissions screen ([ADR 0032](docs/adr/0032-capability-assignment.md))
- The `rewrite_rules` option now holds the post types, taxonomies, rules, endpoints and tags the extensions registered, in PHP's order. A write with no extension answering, from the command line or the cron, deletes the option while a plugin is active, so PHP builds it again with its plugins
- The block editors apply `block_categories_all` to the categories they start with, and the answer is checked for its shape
- Several `wp_add_inline_style()` calls on one handle in hs-admin are all kept, in order, where the last one replaced the others
- Extensions can read `wp_get_global_stylesheet( $types )`, with no permission key
- `get_post_field` of an extension answers `ping_status`, `to_ping` and `pinged`, by the rule of its neighbours
- `get_the_excerpt` answers in an extension's REST route for a post the acting user may read, a protected post as WordPress shows it
- User meta an extension registers with `show_in_rest` is in the `meta` of the users' REST routes, only for keys under its `[users] meta`. A write naming such a key is answered 501

## 2026-12-31: v0.2.15

- v0.2.14 with the two fixes below and nothing else, each checked against screens and answers recorded from PHP 7.2
- Fixed: Settings, General answered 501 on a site with a Site Icon. Its row is shown to those who may upload files, as in PHP
- Fixed: the edit screen of an attachment whose metadata has no file size answered 501, and so did the REST API's media item and every media list it was in. The size is the file's own; one that cannot be read is left out
- Accepted: ADR 0023's amendment on the block editor and the themes route under a theme package, which v0.2.14 follows

## 2026-12-31: v0.2.14

- v0.2.13 with the fixes below and nothing else, each checked against pages and answers recorded from PHP 7.2
- Fixed: the block editor answered 501 while a theme package was active. The editor, the themes route and what they read (`theme.json`, style variations, page templates, `add_editor_style()`) now follow the package. The Site Editor still answers 501 under a classic theme (docs/operators/not-supported.md)
- The editor now loads the site's Additional CSS, as WordPress does, and an administrator's first view of it stores the theme's global styles post
- Fixed: the Navigation Menu widget printed nothing on the front end
- Fixed: under a classic theme, blocks in posts took the built-in block theme's layout and styles, and the page did not print the blocks' own (`core-block-supports`). Both are as in WordPress now, so a classic theme's pages can look slightly different: columns, gaps and link colours in blocks follow the theme, and a theme that turns layout styles off (`disable-layout-styles`) has none
- Fixed: the block types a plugin registers were missing from the block types route, the block renderer and the editors

## 2026-12-30: Request lists, export dates and image filters

- Site Health Info lists inactive themes and active and inactive plugins on screen and in the copied text.
- REST comment writes ask `allow_empty_comment`, as `check_is_comment_content_allowed()` does, so an extension can allow an empty comment over the REST API as at the front end
- A package is compiled once while its bytes stay the same: a changed permission or a recorded fault loads it again without compiling it anew, with every check of a load still made
- Sites with theme settings saved under the theme name can switch themes. The admin moves the settings to the stylesheet option
- Theme switches finish with Links widgets enabled or a malformed sidebar
- The Media Library list shows Site Icon before Logo. Both views pass the labels and attachment to `display_media_states`
- Audio and video overrides can suppress the player with `false` or print `"0"`. The Image lightbox uses `none` for null dimensions
- REST menu items: an archive's item takes its title from the labels of its type and its link from the type's archive, and an item of a type or taxonomy WordPress or an extension registers without showing it in REST names its labels, where each answered 501; an item of an unregistered type is invalid and still listed, and a custom link keeps its own empty title
- REST term lists build the hierarchy of a taxonomy from its terms where `{taxonomy}_children` is not stored or not an array, as `_get_term_hierarchy()` does, in the one function the post filters by terms use as well; the option is not written
- REST posts, media, revisions and abilities serve the rendered content of a post holding the address of one of the site's own pages, as the front end shows it, in reads and in the answer after a save
- The version-history link of a post reads the newest revision and the count of them in one query, not every revision ID
- A Delete in the terms list without a term does nothing and sends the list back where it was when the request names that, else the list is shown
- Export Personal Data and Erase Personal Data fail the pending requests past `user_request_key_expiration` before they show, as WordPress does, where the site can be written; a site that cannot be written shows the list as it is
- The cleanup of expired requests reads the site's zone as WordPress does. The export mail dates the deletion in UTC whatever the site's zone, as `date_i18n()` does with that moment, and `wp_privacy_export_expiration` is served there and in the cleanup of old export files. `wp_privacy_personal_data_export_page` and `wp_privacy_personal_data_erasure_page` are served and are sensitive hooks
- Site Health recommends MySQL 8.4, and says in plain words which HyScribe version it is and which WordPress it stands in for
- Edit Media uses `_fix_attachment_links()` to give matching links in the description their attachment-page permalinks, then saves the rewrite through the attachment update path
- `wp_get_attachment_image()` keeps a numeric `width` or `height` it is given. The filters `wp_get_attachment_image_src`, `wp_calculate_image_srcset_meta`, `max_srcset_image_width`, `wp_calculate_image_srcset`, `wp_calculate_image_sizes` and `wp_img_tag_add_auto_sizes` are served on the images HyScribe builds
- Classic themes can print `the_category()` and name a visible post in the category and tag lists. `the_tags` receives the original post argument.
- `the_title()` and `the_modified_date()` honor the display argument and return their result through the getter when display is false.
- Navigation block links and submenus no longer mark a post active on an author archive whose user ID equals the post's, and on a post type archive mark links whose URL matches `get_post_type_archive_link()` along with their ancestor submenus
- Classic menus whose stored term count is 0 still print and convert their published items, while empty menus keep their fallback
- `POST wp/v2/widgets` with an `id` saves and assigns that widget instead of creating a new one, firing `rest_after_save_widget` with `creating` false
- Held comment preview pages (`?unapproved=<id>&moderation-hash=<hash>`) send `Expires` and `Cache-Control: private, max-age=600, must-revalidate`, pass them to `wp_headers`, and stay out of the page cache and shared caches
- Canonical `?cpage=N` redirects cover static front pages and PATHINFO (`/index.php/`) permalinks as WordPress does, leaving plain permalinks unchanged
- Feed `If-Modified-Since` accepts RFC 1123, RFC 850 and asctime HTTP dates in any case with `GMT`, `UTC` or numeric offsets within a 64-byte bound, and page cache responses list `Accept-Encoding` once in `Vary` alongside any other names
- Bulk Trash and Delete on `edit.php` handle attachments named among posts through `wp_trash_post()` and `wp_delete_attachment()`, respecting `MEDIA_TRASH`, `EMPTY_TRASH_DAYS` and each ID's `delete_post` capability

## 2026-12-30: Front end requests and editing

- Canonical redirects handle the home's `www.` spelling and trailing encoded nonbreaking spaces. The favicon uses the site icon
- Extensions can print before `robots.txt` and filter the login destination. Sitemap requests check the page count before reading rows
- The editor and autosaves share the post lock reader. Bulk menu deletion accepts slugs and names
## 2026-12-30: The designs of SDK 0.10 are accepted

- Reading corrects an empty static homepage selection, Media saves editable upload paths and users can confirm or dismiss a pending email change
- Quick Edit filters taxonomies on display and save. Moving a post to the trash and restoring it fire the comment actions and restore saved comment statuses
- Feeds and REST responses filter rendered GUIDs. A REST request's excerpt length takes precedence over extension callbacks
- Latest Posts shows featured images with the selected size, alignment, maximum dimensions and optional link
- Extensions can filter image and iframe loading, content images and comment excerpts. Modified date and time filters also run for a missing post
- The Themes screen and both REST theme routes include child packages of built-in themes
- ADRs [0034](docs/adr/0034-host-patterns-redirects-and-comment-filters.md), [0035](docs/adr/0035-extensions-extending-extensions.md), [0036](docs/adr/0036-posts-of-other-types.md), [0037](docs/adr/0037-customizer.md), [0040](docs/adr/0040-scripts-and-styles-of-other-sites.md) and [0042](docs/adr/0042-user-switching.md) are accepted, with the amendments of ADRs 0013, 0016, 0022 to 0027, 0032 and 0033 made for the same work
- Settings, Privacy: "Use This Page" saves the chosen page as `wp_page_for_privacy_policy` and answers with the Privacy screen and PHP's notice, as PHP does, with no redirect and no kept notice (updated, with the link to update the menus where the page is published, the user may edit theme options and the theme has menus; removed; or none is set)
- Settings, Discussion: `thread_comments_depth_max`, `avatar_defaults` and `default_avatar_select` reach extensions, bounded; the avatar names print as PHP prints them
- Media and the Customizer: an attachment whose file is gone, unreadable or outside the uploads folder leaves `filesizeInBytes` and `filesizeHumanReadable` out of its model, as `wp_prepare_attachment_for_js()` does, instead of answering 501 for the Customizer screen, `get-attachment` and the whole of `query-attachments`
- An extension that changes keys or drops tables of its own asks for `[database] alter`, a permission apart from `own`
- An extension replaces or takes out its own block patterns and HyScribe's built-in ones, not a theme's or another extension's
- `wp_insert_post_data` runs for posts, pages and extensions' types, not for templates, revisions, menu items or privacy requests
- Extensions' blocks appear in the REST block registry and all three block editors, with previews for dynamic blocks
- The Customizer pane's Ajax actions `customize_refresh_nonces`, `customize_trash` (for the user's own unlocked draft, pending or auto-draft changeset while trash is kept) and `customize_dismiss_autosave_or_lock` (for the user's own lock and auto-drafts) are served with PHP's nonce, capability and preview checks; lock takeover (`customize_override_changeset_lock`) stays 501 per [ADR 0037](docs/adr/0037-customizer.md)
- `the_excerpt` runs `shortcode_unautop` between `wpautop` and `wp_replace_insecure_home_url`, as WordPress 7.2 does
- The filters `sanitize_title`, `wp_trim_words`, `get_usernumposts` (deciding) and `customize_refresh_nonces` fire where WordPress fires them, at no cost when no callback is attached, and a slug from `sanitize_title` goes through UTF-8 and column-length checks before it is stored
- `PUT wp/v2/users/<id>` with only `id` and `roles` asks `promote_user` alone, while any other field keeps asking `edit_user`
- A plugin's `date_query` accepts week 53 with no year or in a 53-week ISO year, and takes `month` over `monthnum` and `week` over `w` instead of refusing both
- In the Customizer's selective refresh answer, `nav_menu_instance_args` is added by a core filter of `customize_render_partials_response` at its WordPress priority rather than after all filters
- Fixed: an `editable_roles` filter now limits the roles given in Edit User, the Users list's role change and the REST API's user writes; a filter that fails gives no role
- Fixed: oEmbed answers an attachment (its own image as the thumbnail, a video with its poster) and a post with a featured image, and a post whose `/embed/` path a page named `embed` below it takes gets the query form of the frame's URL; the embed's answer loses its line breaks outside `<pre>` as `WP_oEmbed` does, and the default embed size follows the theme's content width
- Fixed: a day archive's title is always "F j, Y"; a plugin's post type with a null `can_export` is not exported; the theme's global styles read with `edit_theme_options` alone; a template already on its theme file, reverted, answers the template
- Comments: the duplicate, flood, empty-comment, redirect and cookie filters and actions of the front end's form, hs-admin's replies and the REST API's create fire as PHP fires them, `image_size_names_choose` chooses the media library's sizes, and a multipart comment form with line feeds alone, a last part left open or a part with no `Content-Disposition` is read as PHP reads it
- Meta and transient writes fire the actions PHP does: `add_`, `update_` and `delete_` before the row, `updated_` only when a row changed, the older post meta actions, `set_transient`, `delete_transient_{name}` and their kin, none of them with a secret value
- REST media: a `url` to sideload answers 501 and fetches nothing, and a `url` sent with a file answers PHP's 400; an `async-upload` without a file answers `_wp_handle_upload()`'s text after the capability checks
- REST revisions: deleting a revision checks the parent, the right to delete it and the revision before it refuses, and an `offset` of 0 wins over `page`. An autosave is found with one query, not by reading every revision
- Blocks: the Site Logo block labels only a first link whose `rel` is "home", and a Page List inside a navigation submenu prints no list of its own and gives each item the overlay colours
- Uploads: audio and video uploads now read FLAC, Ogg Vorbis, Ogg Opus, WebM and Matroska metadata (including embedded cover pictures and Matroska creation timestamps) instead of answering 501; WAVE files now accept unknown chunks, `LIST INFO`, embedded ID3v2 chunks, non-PCM formats and more than two channels. What getID3 hands to its readers of other formats (AC-3, DTS or MPEG audio inside Matroska or WAVE, Speex and Theora in Ogg) still answers 501
- Uploads: QuickTime files starting with an atom other than `ftyp` of any size are now read, and tag detection checks PHP's fixed offsets (ID3v2 at the start, ID3v1, APE and Lyrics3 at the end) instead of refusing any file whose last 512 bytes contain `TAG`
- Uploads: a JPEG's EXIF is read as PHP's `exif_read_data()` reads it: the Windows comment and author, every `UserComment` code, values of each type and the dates of the usual shapes. A damaged block gives the fields read before the damage and no longer refuses the upload; what stays 501 is a date of a shape not ported and an EXIF text field of several values, which stops WordPress too. An IPTC time with a zone is read. An image's own alternative text (`Iptc4xmpCore:AltTextAccessibility`, for the site's locale) is read and saved as the alt text; PHP's XPath takes the prefixes the document binds over its own, and so does the reader. Dates with dashes, slashes or dots read as no date, as PHP reads them
- Uploads: the alternative text a photo tool wrote into a picture's XMP becomes its alt text, chosen by the site's language as `wp_get_image_alttext()` does; such pictures were refused
- Media: a numeric `width` or `height` in the attributes of `wp_get_attachment_image()` is the one printed, and the old `thumb` key of an attachment's metadata is its `thumbnail` size
- Widgets: `widget_title`, `widget_text`, `widget_text_content`, `widget_block_content`, the media widgets' instance filters, `widget_meta_poweredby` and the query arguments filters of the Recent Posts, Recent Comments, Pages, Archives and Categories widgets reach extensions at PHP's places and priorities, bounded and over what the visitor may see; the Text widget runs `shortcode_unautop()` and `do_shortcode()`
- Layout: block gaps are sanitized and chosen as `wp_render_layout_support_flag()` does, including the active style variation's; grid numbers are whole numbers or absent; sizes and justification count only as strings; an empty `supports.layout.default` falls through to `__experimentalLayout.default`
- An extension's `wp_kses()` lists are parsed once for a request: up to four lists of 64 KiB at most, each found by its whole text, so a changed list is never taken for another
- Activating a theme works when the active theme's folder is gone: `theme_switched` holds its stylesheet, as `switch_theme()` stores it, and the next load runs `after_switch_theme` with that name
- Deactivating a plugin finds it by `plugin_basename( trim() )`, so a name with spaces around it no longer leaves it active, and `recently_activated` keeps the name as the request wrote it
- Blocks hidden for a viewport in the editor (`metadata.blockVisibility.viewport`) are hidden there: a class `wp-block-hidden-<size>`, its `display: none !important` rule in that viewport's media query and `fetchpriority="auto"` on their images, for block and classic themes
- A custom font size in saved markup becomes the theme's fluid size as `wp_render_typography_support()` makes it, and a block with fit text keeps its static size
- Bindings: the Icon block's `icon` can be bound, and `core/term-data` reads the terms of every publicly queryable taxonomy, and those of others for a logged in user
- Sitemaps list the public, viewable post types and taxonomies of extensions, and `wp_sitemaps_max_urls`, `wp_sitemaps_post_types`, `wp_sitemaps_taxonomies` and `wp_sitemaps_add_provider` reach extensions within bounds
- The posts page's feed (`page_id` or `pagename`) takes the last comment's change into its `Last-Modified` and `ETag` unless `withoutcomments` is set
- `get_previous_comments_link()` and `get_next_comments_link()` take the `$page` argument
- A preset slug of `0` gets its variable but no class, as in PHP
- Blocks: the background support prints a block's background image, gradient, size, position, repeat, attachment and clip on its first tag with `has-background`, as `wp_render_background_support()` does; the Calendar block tells a logged in viewer when it is hidden for lack of posts, and honours `get_calendar_args` for the weekday names and the post type; the post comments form and comments blocks keep `comment_form()`'s own submit button under a classic theme
- Image filters `editor_max_image_size`, `wp_constrain_dimensions`, `image_get_intermediate_size` and `max_srcset_image_width` are applied, and an hs-admin screen constrains an added size to the content width as PHP's edit context does; `wp_get_typography_font_size_value()` takes a boolean second argument
- A theme's `get_template_part` action is given `''` for no name, `wp_print_styles( $handles )` leaves out a style the head printed, and a script a callback registers while the scripts print stays queued
- Blocks: a classic theme's pages print the layout and other block supports rules of their content in `core-block-supports`, and the content an extension asks for as REST renders it (`the_content`, `do_shortcode`) follows the active classic theme's global styles
- Extensions: the `operator` of a `tax_query` is read in any case; `meta_compare_key` and `meta_type_key` are served where they only name the key, two clauses of one name are told apart as PHP does, and toolbar items of a plugin at core's priority come before core's
- REST media: `image_quality`, `image_output_format` and `image_save_progressive` follow their filters, and empty metadata counts as none in `missing_image_sizes`; the playlist shortcode takes the theme's content width; theme.json keeps `styles.variations` where no block has variations

## 2026-12-29: Longer calls for a form, an Ajax action or a REST route

- An extension of SDK 0.10 may ask for up to 2 seconds for a front end form, an Ajax action or a REST route it names in `[hooks] long_calls`, such as a shop's checkout, where a call had 500 ms at most. The administrator approves each by name ([ADR 0022](docs/adr/0022-extension-host.md))
- The extra time starts only once the extension has checked a nonce sent for the current user. A site runs four such calls at once, one for a client address, and a call that finds no place goes on within its ordinary time
- A call that runs out of time leaves no lock and no half finished change in the database: its statements and its open transaction end on the server before it returns. No email starts once the time is over
- Term counts of taxonomies that include `attachment` count inherited attachments by their parent's status, `wp_update_term_count_now()` takes the generic count whenever a taxonomy's object types are not all registered post types, and the media modal's `save-attachment-compat` saves terms of extension taxonomies registered for the attachment
- `retrieve_password()` runs `send_retrieve_password_email` before `get_password_reset_key()` (returning false stores no key and sends no mail), and `get_password_reset_key()` refuses a missing user with `invalidcombo` before any hook
- The owner's `posts_per_page` and `posts_per_rss` settings apply up to 1,000 posts per query (`-1` as 1,000), and `GET wp/v2/comments` no longer reads a negative `post` as its positive
- `edit-tags.php` actions and `term.php` refuse extension taxonomies without `show_ui` as WordPress does, `edit.php` redirects `?p=`, `?attachment_id=` and `?page_id=` to `edit-comments` without a bulk action, moving a comment to another post checks its kept parent on the destination post, Bulk Edit stops its parent walk at 50 ancestors, and `users.php` deletion with no option chosen redirects back to the confirmation screen with its error and nonce

## 2026-12-29: User switching

- `USER_SWITCHING=on` lets a person act as a user they may edit and who holds no right they lack, from "Switch To" on the Users list and Edit User, and come back from the toolbar or the notice on every hs-admin screen, as WordPress's plugin User Switching does (GitHub 126, [ADR 0042](docs/adr/0042-user-switching.md)). It is off by default. The host does it, as no extension may start a session for another user
- Only an administrator may act as an administrator. The rights are checked at the switch and again on every request, so a switch ends with the person's own session, password or role. The user's password, email address, sessions and personal data exports stay closed to them
- Extensions can neither make nor verify a switching nonce, nor rename the user someone acts as. `logs/hyscribe.log` names both users for each switch, return and refusal, and the person behind a change on the Permissions screen

## 2026-12-29: Lists that filters narrow, and deleted users' posts

- Approving a comment in hs-admin, over REST or through an extension mails the post author once the write commits, subject to the site's notification settings
- Extensions hear the actions before a post is written, when its type is edited or its sticky status changes, and when a comment changes status, goes to spam or the trash, returns or is deleted
- On a site with no published posts the calendar block tells signed in users why it is hidden
- A REST list whose query filter fails in an extension (it traps, runs out of time, returns an error or no array) ends the request with the extension's 500, an embedded list too, and an editor's preload of it is left out. The list was shown as if the filter had not been there
- A user deleted without someone to pass their posts to takes along their posts of an extension's types as PHP does, by `delete_with_user` and the support for authors, after the filter `post_types_to_delete_with_user`, and their links. An account with links was answered 501
- Fixed: Trash, Restore and Delete Permanently on several files at once did nothing in the media library's list, as its form names the view and the check took that for the grid's. The library also keeps the view a person chooses as their own (`media_library_mode`), and every list table names the view chosen for the posts list
- Fixed: a feed of an https site gave its own address as http; a comment page number past every integer lists no comments; a Query Title block of an empty type prints nothing
- Fixed: a user who had uploaded a file could not be deleted together with what they wrote, from the Users list, the REST API or an extension. Their media now goes with them as in WordPress, the files once the deletion is stored, and `delete_attachment` and the post actions tell extensions of each
- Fixed: the author blocks print the author of an extension's post type that supports authors, where they printed nothing
- The confirmation of a deletion asks `users_have_additional_content`
- `GET wp/v2/posts`, `wp/v2/pages` and the items of an extension's type take `after`, `before`, `modified_after` and `modified_before`, which were answered 501
- `?p=`, `?page_id=` and `?attachment_id=` of an attachment redirect or answer as PHP's do, for a visitor and for a person who may read a private one, its parent's status and the attachment pages' setting included
- Add-ons (GitHub 128): an extension adds pages under another extension's top level page whichever loads first, a page opens with `settings-updated` in its address, its notice kept for the plugin whose settings were saved, and an Ajax action may answer with a redirect
- Fixed: what a plugin decides is refused in a request where the plugin fails to start, as where its callback fails. Before, such a request went on as if the plugin were not there. The sign in and the Plugins screen stay open
- The settings of a widget are read over the REST API (`context=edit`) only with `edit_theme_options`, also where a theme shows its sidebar there, which PHP leaves open to visitors
- A style or script an extension registers with no source now prints its inline code alone, on a page of the front end and on a screen of hs-admin, as `wp_register_style( $handle, false )` does, without a tag of its handle or an address of the package's folder, which fetched a 404 (GitHub 129)
- A `date_query` an extension hands back now takes the date forms the REST schema takes (`2026-11-01T00:00:00Z` with a fraction or an offset among them), which a filtered REST list hands back, read in the site's zone unless they name one, as `build_mysql_datetime()` does; a list of parts with no year takes the year that zone sees at the request's time
- Recorded from PHP: 228 requests of `reference/rest/post-dates.list`, two deletions of `reference/shop-staff/registered.list`, and 155 requests for attachments by ID of `reference/attachment-page/golden.sh` and `reference/private-views/views.list`

## 2026-12-29: v0.2.13

- Security release: v0.2.12 with the fix below and nothing else
- Fixed: a read of the REST API whose body lists very many items, which any visitor could send, kept a processor busy for most of a minute. The lists of one read hold at most 5,000 items together, 501 past that, and are read in a time that grows with their length. It shows nothing private and changes nothing

## 2026-12-29: v0.2.12

- Security release: v0.2.11 with the fixes below and nothing else. Each fault was confirmed on v0.2.11 by a test first
- Fixed: a contributor or author could put custom CSS on a page through a block's attributes. No plugin is needed for it. CSS already saved stays until the post is saved again
- Fixed: a custom field stored through PHP WordPress could be read as a field of WordPress's own whose name the database takes for the same
- Fixed: a plugin approved to run in hs-admin could read a post's password from Quick Edit and Bulk Edit
- Fixed: a plugin's permission to write posts covers the kinds of request it names, as its words say. A plugin that writes posts from Ajax or `admin-post` needs `page`
- Fixed: the login limit of an account holds for guesses sent at the same time, the limit of password reset mails counts an IPv6 client by its network, and the login form ends the cookies PHP's ends
- Fixed: a page stops rendering at the request's time limit, and a long post crafted to be slow is read in a time that grows with its length

## 2026-12-28: A shop's lists, setup pages and mail attachments

- On the list of its own post type an extension answers the search itself: `main_query::set( "s", "" )` takes the words out and `post__in` gives what it found, as WooCommerce finds products by SKU. `default_hidden_columns`, `hidden_columns` and `get_search_query` run there
- SDK 0.10 gains `main_query::add_where_children`: the posts that match a condition on a granted table, or whose published children do, so a filter by stock or shipping class needs no list of products first
- A join over a table an extension reads by its granted rows, as `postmeta`, keeps the bound meta keys: the page answered 500 before
- `mail::send` attaches files the extension keeps, under the permission mail attachments already had and only from the extension's own folders, at most 10 files and 10 MiB a message
- An extension with `page` in `other_posts` makes pages in a person's own form post, now only after it checked the nonce they sent
- Recorded from PHP: 32 list screens (`reference/admin-lists/golden.sh`), the attachments of 8 messages and the types of 119 file names (`reference/mail`), and a setup form's page (`reference/setup-pages/golden.sh`)
## 2026-12-28: Extensions that take over an existing site's tables

- An error an extension's activation returns is shown to the administrator on the Plugins screen, escaped and cut at 1,000 characters. An upgrade that fails keeps its reason for that screen and waits before the next attempt, from 5 minutes to a day, instead of running again on every request. A visitor sees neither
- `[database] alter`, a permission of its own, lets an extension change the keys and columns of its own tables and drop them in its activation, its upgrade and an action whose checks passed ([ADR 0025](docs/adr/0025-database-access-for-extensions.md), accepted amendment)
- `wp_style_is()` and `wp_script_is()` answer on hs-admin's screens, `get_current_screen()` is served, and `load-{$pagenow}` fires on core's screens
- The switch-back suite sends a visitor's cookies and headers, and a restart in it keeps the installed packages
- Recorded from PHP: 19 `ALTER TABLE` cases on MariaDB and on MySQL (`reference/db/alter-golden.sh`), and the screens of `reference/shop-admin/golden.sh`

## 2026-12-28: What a new post starts with

- The block editor opens for an extension's post type that has a `template` and a `template_lock`, with the blocks and the lock its type gives. It was answered 501
- Where `use_block_editor_for_post` gives the block editor to a type without REST items or without `editor`, it opens as WordPress opens it. For a type without REST items the page has no route to load the post from, in WordPress as here, so the editor stays empty
- `post-new` starts a post with the `post_title`, `content` and `excerpt` of its address, in both editors, as WordPress does for a "share this" link, and ignores the arguments WordPress ignores. Any argument but `post_type` was answered 501
- An auto-draft opened again in the block editor starts with its own title and text, as in WordPress, where it started empty
- A form of the classic editor, Quick Edit and Bulk Edit may send the terms of core's other taxonomies in `tax_input` (menus, link categories, post formats, themes, template part areas and pattern categories): the terms are set where the taxonomy is registered for the post's type and the user may assign them, else left out. The save was answered 501
- Recorded from PHP: 16 pages of `reference/post-edit/templates.list`, and four pages and 13 saves added to `reference/classic-editor/posts.list`

## 2026-12-28: Posts by several terms over REST

- `GET wp/v2/posts`, `wp/v2/pages` and the items of an extension's type take `include_children` and `operator=AND` in the filters by categories, tags and the taxonomies of extensions, and `tax_relation=OR` between them; they were answered 501. As in WordPress a term asked for beside its parent with both of the first two finds nothing, and a post format joins the clauses under `OR`
- A request reads at most 5000 terms with those under them, `operator=AND` takes at most 256, the lists of any REST read hold at most 5000 items together, and 501 is answered past that. Where the hierarchy of a taxonomy is not stored yet it is read from the terms; WordPress also stores it then
- Recorded from PHP: 390 requests of `reference/rest/term-filters.list`

## 2026-12-28: Default terms of extensions' taxonomies

- The `default_term` of a taxonomy an extension registers is created as WordPress creates it: on any request that does not find it, by its slug and then its name, and its ID kept in `default_term_{$taxonomy}`. Before, only one that was there already was given to posts. A second request writes nothing, whatever the name, and one request creates at most ten
- Posts of an extension's type that uses such a taxonomy are written over REST; they were answered 501
- `terms::insert`, `terms::update` and `terms::delete` serve an extension's taxonomy that is registered for posts or pages, alone or with a type of its own; they answered `failed`
- Recorded from PHP: 44 requests of `reference/default-terms/golden.sh`, each sent twice, and 156 of `reference/rest/default-terms.list`
## 2026-12-28: What a shop's owner does in hs-admin

- Fixed: an upload from the form of an extension's own post type answered 501 after the file and its attachment were written. The answer names where the post is edited, as `get_edit_post_link()` does for every type, and no refusal follows a write
- Fixed: `wp/v2/media` answered 501 for an attachment whose metadata lacks its size, one just uploaded included: the size is read from its file, null where that is gone
- Fixed: the bulk actions of a page an extension adds under a post type's menu (a shop's product reviews under `edit?post_type=...&page=...`) answered 403, as they were taken for the list's own. They reach the page's `load-{$page_hook}` action
- Fixed: `get_the_ID()` answers on the editing screens from `admin_enqueue_scripts` on, a new post's draft included
- Fixed: an extension's stylesheet on hs-admin prints the media it was registered for, and may need another
- Fixed: the callback of an extension's admin page runs after `admin_enqueue_scripts` and the head, so what it enqueues prints in the footer, `wp_enqueue_media()` included
- `admin_init` takes a redirect to the own site or `wp_die()`, so a shop keeps its customers out of the dashboard. HyScribe differs from PHP on purpose in one place: Plugins, Themes and their Permissions screens stay open for who may turn the extension off
- `wp_max_upload_size()`, and `name__like` in `get_terms()`, for extensions
- Recorded from PHP: 106 requests of `reference/shop-admin/golden.sh`
## 2026-12-28: Fewer database calls for extensions, and styles in WordPress's order

- A statement of an extension takes one round trip on MariaDB, where it took four and two pings on a page view: its time limit goes with it, and a request holds its read connection between statements ([ADR 0025](docs/adr/0025-database-access-for-extensions.md), accepted amendment). The limit, the read only session, the bounds on an answer and the separate accounts are as before
- What the host reads for an extension or its page (options, posts, terms, metadata, lists and counts) is read once a request and again once a write changes it, whoever writes it ([ADR 0026](docs/adr/0026-object-cache.md), accepted amendment)
- A category's or a page's link reads each parent once in a request. Links under a chain of 1,000 categories took a statement for each parent of each link
- A stylesheet an extension enqueues while a block theme's template renders prints among the blocks' styles, before core's, as WordPress prints it (`render-styles` rows of `reference/plugins/content-golden.sh`)
- Measured in a release build over the fixture databases, before and after. A statement on a page view: 140 µs and 34 µs on MariaDB 11.8, 147 µs and 30 µs on MySQL 8.4, with 4 questions and 2 pings (2 questions, 2 failed prepares and 2 pings on MySQL) before and 1 question after. The host's reads for a product list of 60: 720 statements before and 121 after, 115 ms and 16 ms on MariaDB, 97 ms and 15 ms on MySQL. The links of 1,000 categories in one chain: 500,500 statements in 46 s before and 1,000 in 0.15 s after on MariaDB, 37 s and 0.16 s on MySQL
## 2026-12-28: A theme package registers in any order

- Fixed: a template tag that a theme package called on `init` (`esc_url`, `wp_kses_post`, `get_template_directory_uri`) made the host read the theme before it had registered everything, so the block patterns, pattern categories, block styles and theme supports added after that tag never showed, with no error. Everything a theme registers before its start ends now counts, whatever it calls in between
- Such a tag no longer makes the host build the theme's styles and templates at all; one that renders blocks on `init` finds what was registered before it
## 2026-12-28: Conditions another extension set

- An extension that changes a meta argument or the order of the main query needs the grant of every meta key the query then names, those another extension set included. It could test the values of a key it may not read by setting `meta_value`, `meta_compare` or `orderby` over it ([ADR 0033](docs/adr/0033-main-query-hooks.md), accepted amendment)
- An answer to `wp_link_query_args` names only meta keys the extension may read
- An extension whose page has the name of a file of WordPress's admin no longer hides WordPress's entry of that name without `[admin] hidden_items`
- A clause of a main query's `tax_query` by `term_taxonomy_id` finds terms of the taxonomy it names only, as the `query` call does. WordPress takes an ID of any taxonomy, which no grant would cover
- A `rest_{$type}_query` callback follows the same rule: it could test the values of a meta key another extension's callback asked for
- `rest_prepare_user` is told to an extension with `[users] profiles` only, without the user's roles, nickname, language and meta
- An extension's `comments_clauses` applies to the lists of comments it renders itself while it runs; they showed what it keeps from visitors
- Styles read with their variables resolved are bounded: values naming one another could use up the memory

## 2026-12-28: What extensions change around hs-admin's screens

- `in_admin_header` prints at the top of every screen, `block_editor_settings_all` filters the block editor's settings, and `get_the_ID()` answers for the post being edited in callbacks that run while its page is made. A stylesheet of an extension may need one of core's on an admin screen. In the Customizer of a theme with widgets, `admin_enqueue_scripts` fires with `widgets.php`, as PHP's Widgets panel fires it
- SDK 0.10 gains `admin::add_menu_page_at`, whose position may be a fraction, and `admin::remove_submenu_page`, which hides an entry and never changes who may open its page; WordPress's own entries need the new permission `[admin] hidden_items`, never the Plugins menu's
- `register_setting()` takes `default` and `show_in_rest`: `get_option()` answers the default of an option not stored, and `/wp/v2/settings` reads and writes the setting by its schema
- Fixed: menus at fractional positions sort as PHP sorts them, 58.5 before 58.25
- Fixed: a `post_class` callback that asks for the post (`get_post_type()`) failed in the REST API and the admin's lists, where PHP has set the global post
- Recorded from PHP: 14 admin screens (`reference/plugins/frame-golden.sh`), 78 requests of `reference/rest/own-settings.list` and the writes of a setting with a default

## 2026-12-28: A theme's own Customizer controls

- A theme's controls with several named settings, with none or without a `default` one are shown as PHP shows them, with their own types, the data their `to_json()` adds and the JavaScript templates of their types; so are own types of panels and sections, controls made of core's colour, media, upload, image and cropped image controls, and sections in core's panels. One such control, or a setting of the theme's own type, made the whole Customizer answer 501; now only an entry PHP would hide, or one that takes the place of core's, is left out
- `customize::change` presents core's entries otherwise (a title, a priority, a transport, a section), never their capability or checks. SDK 0.10 gains it with `register_type`, `register_panel_type` and `register_type_like`
- Recorded from PHP: the screen of a theme that registers and changes all of these, and its types' templates

## 2026-12-28: A theme's settings inside an option

- A Customizer setting whose id is a key of an array (`generate_settings[container_width]`, of an option the extension owns or a theme mod) is shown, previewed, checked and saved as `WP_Customize_Setting` does with it: the settings of one save share the array, an option that is no array becomes one, the `sanitize_option_{$option}` filters are asked about the whole option before the save, and the option keeps the `autoload` its setting names. Saving or previewing one answered 501
- Fixed: the Customizer showed such a setting's default where its option was stored
- Recorded from PHP: 13 saves of `reference/writes/actions-customize.php` and the screen of a changeset that holds such values
## 2026-12-28: A plugin that keeps things from visitors

- A plugin with a closed shop can keep its products out of the REST API: `rest_{$type}_query` and `rest_prepare_{$type}` run for posts, pages, attachments, extensions' types, terms, comments, users and revisions. Before, a closed shop's product pictures still showed by title in `wp/v2/media`
- Comments are left out one by one with `comments::add_where` on `comments_clauses` and `comment_feed_where`: in a post's comments, the comment feeds, the latest comments block, the recent comments widget and the REST API, each list still as long as it may be
- Both fail closed. An argument or column the host does not serve, or a callback that does not run to its end, shows nothing rather than everything, and no callback is handed email addresses, login names or passwords. No permission was added for them: they only narrow, and what a callback reads keeps its own permission
- A page's context answers on `template_redirect` when core is about to redirect, addresses answer in `init` and in `wp_theme_json_data_theme`, and `max-age` on a page that asked who visits is kept by that visitor's browser as `private`
- What other extensions print on an action a plugin fires comes back in place with `hooks::print`
- Added to the SDK: `site::wp_get_global_styles_resolved`, `is_comment_feed`, `do_blocks` outside a render callback, a class on a toolbar item, the `get_block_templates` filter and the removal of `feed_links_extra`. A theme's font faces print under classic themes, and a child theme's filter is handed its parent's `theme.json`
- Recorded from PHP: `reference/keeps/golden.sh` and the values of `reference/theme-json/variables-golden.php`

## 2026-12-28: Gaps in the host for extensions and installed themes

- The block widgets editor shows the preview of a legacy widget, core's or an extension's (`POST wp/v2/widget-types/<id>/render`), to a user who may edit the theme's options, as WordPress 7.2 draws it: a page of its own with the theme's head and footer. It answered 501. A preview past 8 MiB answers an error instead of the page
- A plugin or theme reads the active theme's settings and styles with `site::wp_get_global_settings` and `site::wp_get_global_styles`, the site's own global styles over the theme's. No page shows less, so neither needs a permission
- A plugin or theme registers template part areas with `default_wp_template_part_areas`: the editors, the REST API and the markup of a part follow it. The part block's own list of variations names the theme's parts and not those saved on the site, as before
- The Customizer shows the Widgets panel for a theme whose sidebars the block editor edits, a block editor in each sidebar, and opens a changeset with their settings; it left the panel out and answered 501 for the changeset
- A list widget (archives, categories, pages, meta, recent posts, recent comments, tag cloud) is wrapped in a named `nav` where the theme supports `navigation-widgets`, as Ipsum does, and the meta widget offers a logged in user the admin and logging out
- A page of a classic theme with a `theme.json` no longer prints that file's `styles.css`, which WordPress 7.2 prints for a block theme only
- Recorded from PHP: the Customizer's page over three states of the widgets (`reference/package-themes/customize-widgets.sh`), 27 requests of `reference/rest/widget-render.list` under six themes, 40 answers of `reference/global-styles/golden.sh` and 15 requests of `reference/rest/part-areas.list` and `part-areas-unsaved.list`
## 2026-12-28: Bounds and grants of a query loop's filter

- An answer to `query_loop_block_query_vars` leaves the conditions on meta and terms as it was handed them, or names only meta keys and taxonomies the plugin may read, as in the main query's hooks. A taxonomy the block or another plugin had named could be asked about with other terms, and a plugin that left another's meta condition alone had its whole answer dropped. A plugin that adds a clause beside the block's categories now needs `category` under `[taxonomies] read`
- A meta query of a plugin, and of core's custom header, matches its key exactly where the database's collation takes another key for it (docs/COMPATIBILITY.md)
- The Interactivity API's state is shared with the directives of a page instead of copied for each derived state and block, and the element handed to a derived state counts against the bytes a block may copy
- The extension docs say which capability a new term needs: `edit_terms` for a hierarchical taxonomy, `assign_terms` for a flat one's in `tax_input` and the REST API

## 2026-12-28: Plugins on a user's capabilities and screens

- `user_has_cap` fires where WordPress checks a user's capabilities, for the plugin's own capabilities: it gives and takes those and no other, runs only where one is asked for, never for a visitor, and refuses the check when it does not run to its end ([ADR 0022](docs/adr/0022-extension-host.md), accepted amendment). WordPress takes its answer for every capability
- `login_message` (sensitive), `personal_options`, `wp_meta`, `clear_auth_cookie` and `removable_query_args` fire as in WordPress 7.2
- The name of a WordPress role is no longer a capability a plugin can own, map or give, whatever its manifest names
- Fixed: the posts and pages lists answered 501 with a notice's argument in the address, such as `message` or one a plugin names in `removable_query_args`
- Fixed: `network_admin_email_updated` and `translation_updates` stayed in hs-admin's canonical addresses, and `wp_logout` fired before the login cookies were cleared
- Recorded from PHP: 42 pages and answers and 45 capability checks of `reference/user-hooks/golden.sh`

## 2026-12-28: A review of the release: exact meta keys, forms and an admin action's own checks

- A meta key is read exactly, as `get_metadata()` does: a key the database's collation takes for another is no longer read as it
- `[capabilities] post_writes` follows its words on the Permissions screen: `page` covers page views, Ajax and form posts, and `admin` the hs-admin screens of a signed in person. A plugin that writes posts from Ajax or `admin-post` needs `page`
- `[admin] meta_boxes` says on the Permissions screen that it reads what the editor's form sends. The classic editor's form of a post or page, its preview and its autosave reach only the plugins that have it, and a post's password no plugin through the request's fields
- Text the classic editor puts in the `footnotes` custom field is filtered as WordPress filters it, for people without `unfiltered_html`
- A Customizer changeset keeps and publishes only the new menu posts of the person saving it
- `admin_action_{$action}` (SDK 0.10): the nonce and the capability a plugin checked let that plugin write and no other on the same action. Mails, files, accounts and sessions, its rows on its own database account, and HTTP requests other than `GET`, `HEAD` and `OPTIONS` wait for those checks too

## 2026-12-28: Rendering stops with its request

- Fixed: a page, a feed, a classic theme's tags and a REST answer went on rendering and reading after `REQUEST_TIME_LIMIT` had passed. They stop there now. What was cut short is never served or cached, and nothing is written from it: no navigation menu, embed or feed cache, and no database call of an extension on the page
- Fixed: embeds, shortcodes, "Read more" blocks, images, iframes, links, classes and text with null bytes in a long post are read in a time that grows with the post's length, with the same output as before
- Limits PHP does not have: a URL over 8,190 bytes is not matched with the oEmbed providers, `data-wp-each` templates run at most 64 deep, and the HTML processor stops a document of thousands of open elements with as many closing tags of none (docs/COMPATIBILITY.md)
- A category named several times in one address is asked for once, and the calendar shows a month for any number given as a month or year

## 2026-12-28: Login limits and the reset password cookie

- Fixed: the login limits are asked again when a password check's wait for its turn ends, so guesses sent at the same time from many addresses cannot pass an account's limit together
- Fixed: the limit of 10 password reset mails an hour counts an IPv6 client by its /64, as the login limits do
- Fixed: the login form ends the reset password cookie, and with `reauth` the login's cookies, as PHP's does. With WordPress in a folder of its own a reset link did not work, as its cookie went to another path; it works there now

## 2026-12-28: The requests a plugin writes its posts in

- Fixed: `[capabilities] post_writes` follows its words. `page` covers page views, Ajax and form posts, a visitor's too, and `admin` the hs-admin screens of a signed in person. Before, `admin` also covered Ajax and `admin-post`, a visitor's requests among them, and `page` did not. The Permissions screen says what each covers
- A plugin that writes posts from Ajax or `admin-post` needs `page` in its manifest. HyScribe Contact Forms, which names `admin` alone, writes its posts on its own screens and goes on as before

## 2026-12-28: A post's password stays with core's forms

- Fixed: a plugin approved to run in hs-admin could read the password a person gave a post in Quick Edit or Bulk Edit, in the request's fields. No plugin reads it there now; a form of the plugin's own keeps its fields

## 2026-12-28: A meta key is read exactly

- Fixed: a key the database's collation takes for another, such as one of another case, was read as that one. A custom field an author stored through PHP WordPress on the same database could so stand for a field of WordPress's own, the cached markup of an embed among them. A meta key is read exactly now, as `get_metadata()` does. HyScribe itself lets nobody without a plugin store such a field

## 2026-12-28: Custom CSS in blocks needs the right to edit CSS

- Fixed: a contributor or author could save custom CSS in a block's attributes (`style.css`, also of a state or a viewport) and have it printed on the page. It is taken out of the content of whoever lacks `edit_css` (with `DISALLOW_UNFILTERED_HTML` on, administrators too), as WordPress 7.0 and later do, and also out of two kinds of block WordPress misses (docs/COMPATIBILITY.md). CSS already saved stays until the post is saved again
- The name a plugin files a personal data exporter under is escaped in the error the export screen shows
- Recorded from PHP: 34 contents of `reference/custom-css/golden.sh`

## 2026-12-27: Admin screens under an installed theme

- Appearance > Widgets opens for a classic theme installed from a package: the block widgets editor, as WordPress 7.2 shows it, reading and saving the theme's sidebars through the REST API (`wp/v2/sidebars`, `wp/v2/widgets` and `wp/v2/widget-types/<id>/encode`). It answered 501 (ADR 0023's amendment, accepted)
- Site Health's Info tab is served with an installed theme, its features, folder and parent listed
- Fixed: a theme's Customizer callback that escapes a text or asks for an address failed with "no page is being rendered", so its controls were missing. The same holds for the other tags that read no query: formatting, the login, archive and author links, and a post named by its ID
- Fixed: a theme's `excerpt_more` and `body_class` callbacks answer in the REST API, the feeds and embeds, where they failed: the tags of the post (`get_the_ID()`, `get_permalink()`, `get_the_title()` and their kin) read the post being rendered, and an embed's conditional tags its query. An embed's `body_class` names the installed theme
- Fixed: under a theme without a `theme.json`, the content the REST API renders keeps the group block's inner container, and the Search widget prints the older form for a theme without `html5` support for `search-form`, as PHP does
- Fixed: the Customizer's preview frame has no toolbar and no edit links, and a preview opened outside the frame drops the frame's channel from its address; the block editor has the block styles sheet of a theme that supports `wp-block-styles`
- Admin pages nothing registered answer 404 as in WordPress, and `media`, `moderation`, `my-sites` and `ms-delete-site` answer as WordPress's files do. They answered 501
- Recorded from PHP: the excerpts Twenty Twenty-One ends outside its templates, the editor's page as each role, 256 requests of `reference/rest/block-widgets.list` with the options each write leaves, Site Health with three package themes, and nine paths of `reference/admin-page/plain.sh`

## 2026-12-28: Extensions in the cron, in titles and in personal data requests

- A cron event of an extension reads the site as PHP's does, so the mail of an order cancelled by the cron goes out. It was made without the site: the site's name, links, text helpers and the user were refused, `wp_doing_cron()` was false and `is_admin()` true
- An `UPDATE` or `DELETE` by condition on `wp_options` and the meta tables reads the rows its condition names, not the whole table (ADR 0025's amendment, accepted)
- `the_title` reaches extensions, with the title and the post's ID, wherever WordPress shows a title
- Extensions add exporters and erasers of personal data (SDK 0.10), which the Export and Erase Personal Data screens call page by page beside WordPress's own. Both filters are sensitive hooks (ADR 0032's amendment, accepted). `privacy::add_policy_content` adds a section to the privacy policy guide
- `sanitize_title`, `remove_accents`, `sanitize_user` and `wp_privacy_anonymize_data` (SDK 0.10)
- In `pre_get_posts` and the main query's other hooks, `wp_hash()`, the request's address and the conditional tags answer. `current_theme_supports( 'block-templates' )` answers for every theme before the head
- Recorded from PHP: 33 requests of `reference/privacy/golden.sh extension`, 17 pages of `reference/plugins/titles-golden.sh`, one cron event, and the main query's hooks again
## 2026-12-27: Plugins that decide who needs a post's password

- Fixed: a plugin's `post_password_required` was asked where a page shows a post, but not where a comment is posted, so a post it had ask for a password still took comments, nor where the REST API gives a post's content and excerpt, its classes and its comments. It is asked in each, in the content abilities, in the embed's classes, before a post is made sticky, and in hs-admin's comment counts, comments list, dashboard and excerpts, as in WordPress
- The answer counts both ways, as in WordPress: a plugin may ask for a password where the post has none, and may let one go without. The REST API's own exception, for the password sent with the request or the `edit` context, comes after a plugin's callback at 10 and before one at 11 or later. A filter that does not run to its end has the post ask for its password everywhere
- A refused comment fires `comment_closed`, `comment_on_trash`, `comment_on_draft` or `comment_on_password_protected`
- Fixed: the content abilities said `protected` is false of a post whose password the visitor had given
- Recorded from PHP: 104 answers of `reference/password-required/golden.sh`

## 2026-12-27: Plugins that close comments

- Fixed: `comments_open`, `pings_open` and `get_comments_number` reached a plugin only from a classic theme's template tags, so with HyScribe Comment Control set to close comments everywhere a block theme showed the form and took the comment. They fire wherever WordPress asks: the comment blocks, the head, the embed, the feeds, a comment posted with the form or through the REST API, and hs-admin
- Fixed: with "Automatically close comments on old posts" on, a comment through the REST API answered 501. It is refused once the post is that old and taken before, as in WordPress, and old posts close to pings as well
- Fixed: a count a plugin answers as a number shows as WordPress shows it, `1 response` rather than `One response`
- A callback that does not run to its end closes the post to comments and pings; one that ends with an error of its own leaves the site's own setting in force
- Recorded from PHP: 42 answers of `reference/discussion/golden.sh`

## 2026-12-27: Extensions in hs-admin and the REST API

- Fixed: `determine_locale()` was refused on hs-admin's screens, in its Ajax and for a request with `_locale=user`. It answers the user's own locale there, else the site's, and `_locale=user` counts only for a JSON request, as in WordPress
- Fixed: an extension's admin page whose callback failed was an empty page. It shows WordPress's critical error message after the admin's header
- Fixed: a block or a content filter that enqueues a script module, uses the interactivity stores or calls `have_posts()` or `wp_reset_postdata()` failed while the REST API rendered it
- Recorded from PHP: 16 requests of `reference/admin-callbacks/golden.sh` and 8 of `reference/rest-content/golden.sh`

## 2026-12-27: Requests for robots.txt, the favicon and trackbacks

- A plugin reads `is_robots()`, `is_favicon()` and `is_trackback()` (`context::is_robots` and the others), true where WordPress answers true. HyScribe Maintenance Mode asks them on every page and logged an error each time
- Fixed: on such a request `is_home()` and `is_front_page()` answered true and a missing post made `is_404()` true, and `template_redirect` callbacks after `redirect_canonical()` were told nothing of the request
- `wp-trackback.php` fires `wp`, as in WordPress
- Fixed: robots.txt was served for a query WordPress makes a 404 of its own (`?p=-1&robots=1`, `?monthnum=13&robots=1`), where it shows the page
- Recorded from PHP: 35 requests of `reference/query-kinds/golden.sh`

## 2026-12-28: Query loops, patterns and live state of an extension's blocks

- An extension's block gives core's query loop blocks their query (SDK 0.10): the post template, the pagination, the total and the text for no results read the context it provides, as in WordPress. `query_loop_block_query_vars` runs with WordPress's arguments; its answer is held to what the visitor may see
- A plugin registers block patterns and their categories, and takes out its own and core's (`block_patterns`, SDK 0.10). The names of the theme and of other extensions are refused, where PHP lets the last one win
- Block types of extensions have their layout, position, state styles, duotone, custom CSS and dimensions applied as core's have
- State derived for each element (`interactivity::derive`, SDK 0.10), as a PHP plugin does with a closure, and `{}` in a store stays an object
- The variations of `core/post-terms` and `core/navigation-link` for an extension's taxonomies and post types are on `wp/v2/block-types`
- Fixed: a page with core's accordion lists its derived state for the browser (`derivedStateClosures`), as WordPress 7.2 does
- Fixed: `render_block` filters see the items of core's post and term templates, and `get_avatar_url()` of a user who does not exist answers the default avatar
- Recorded from PHP: 12 pages of `reference/plugins/loops-golden.sh`, 54 requests of `reference/rest/own-patterns.list` and `own-variations.list`, and 2 more pages of `reference/plugins/interactivity-golden.sh`

## 2026-12-27: What a save's hooks read, a plugin's own admin actions, and lists of users by column

- WordPress's functions answer an extension inside the hooks of a save as PHP does: from what the save has written so far. They answered from before it. Nothing read there is kept by a cache
- `admin_action_{$action}` (SDK 0.10) serves an extension's own link in the admin, such as the Duplicate row action of a shop's products, which answered 403. It is a sensitive hook with its own line on the Permissions screen, asked for again where an earlier manifest named it. The host refuses its writes and redirects until the extension has checked a nonce the request sent and a capability
- The actions of a term's life fire for the extensions that list them, in PHP's order and with its arguments: `create_term`, `create_{$taxonomy}`, `saved_term`, `saved_{$taxonomy}`, `pre_delete_term`, `delete_term_taxonomy`, `deleted_term_taxonomy`, and those of a term's relationships
- `date_i18n()` and `wp_date()` answer on a site in another language, with English names, as WordPress does without that language's files. They were refused
- A list of users takes `fields`: a column's name or a list of them, `ID` among them, each within what the grants already show. A password hash and an activation key are never told
- Recorded from PHP: 22 lists of users, four cases of terms and their save actions, one write action, 17 row actions and three saves

## 2026-12-28: Taxonomies of extensions on posts and pages

- A taxonomy an extension registers for `post` or `page` is served as WordPress serves it: its box in the classic editor with Add New and the most used terms, its column, Quick Edit and Bulk Edit in the lists, and its field, filters, links and description in the REST API, where the block editor's panel reads and saves it. Assigning a term needs the taxonomy's `assign_terms`, adding one its `edit_terms`. Before, its terms were left out of all of these, and a form that sent them was answered 501 or lost them
- A saved post without a term is given the taxonomy's `default_term` where that term exists
- The block editor opens for a post another person is editing and says who, leaving them the lock, and for the address with a `message` that an action sends back to; both were answered 501
- A form may send `tags_input` and the fields of the old post formats (`_format_url`, `_format_quote` and others), each cleaned as WordPress cleans it; they were answered 501. A user who may not edit posts sets no tags by `tags_input`, which WordPress does not check
- Fixed: deleting a post without a title or any content over REST says that it cannot be deleted, no longer that the database failed
- Recorded from PHP: 96 requests of `reference/classic-editor/golden.sh posts`, 354 of `reference/rest/core-taxes.list` and 8 of `reference/post-edit/editor-golden.sh states`

## 2026-12-27: Posts and pages in the classic editor

- A plugin that turns the block editor off for posts and pages (`use_block_editor_for_post_type`, `use_block_editor_for_post`) gives them WordPress's classic editor: new and existing ones, with categories, tags, formats, the sticky checkbox, page templates, the notices of the posts page and the privacy policy page, a draft of the Customizer's, and the help tabs. v0.2.11 opened the block editor in spite of the filter
- Its form, preview, autosave, lock, trash and Ajax actions check each field's capability as WordPress does, and content made of blocks is stored as PHP stores it
- Fixed: a new post under a `default_post_format` opens, in either editor, with that format; it was answered 501
- Fixed: a featured file that is not an image, a PDF for one, no longer keeps a post's or a song's edit screen from opening; its preview image is shown where it has one
- Fixed: trashing a post without a title or any content says that it could not be trashed, no longer that the database failed
- Fixed: saving a post whose revisions are from before WordPress 3.6 (the classic form, Quick Edit and the block editor's meta boxes) upgrades them as PHP does; it was answered 501
- Fixed: leaving an editor lets go of its lock. The browser sends that request as `multipart/form-data`, which Ajax actions answered 501, so the next person was told for two and a half minutes that the post was being edited
- `replace_editor` true is still answered 501
- Recorded from PHP: 337 requests of `reference/classic-editor/golden.sh posts`

## 2026-12-27: Redirect hosts the site's owner names

- `[http] redirect_dynamic` (SDK 0.10) lets the owner name hosts a plugin may send visitors to, such as the one a shop keeps its downloads on: on the Permissions screen with their password, or with `hyscribe plugin grants`. They are kept with the plugin's other decisions, apart from the hosts it sends requests to (ADR 0034's amendment, accepted)
- `rewrite::redirect_approved` tells a plugin whether a URL's host is approved

## 2026-12-27: The range of a download and a page's referrer policy

- `headers::get_header( "Range" )` answers in any request under the new permission `[headers] range` (SDK 0.10), for a plugin that counts downloads by the part asked for
- A plugin may send `Referrer-Policy` (SDK 0.10) under `[headers] send`, as one of the four policies no laxer than HyScribe's own, which it then replaces
- Recorded from PHP: 7 more requests of `reference/headers/golden.sh`

## 2026-12-27: A customer deleted by staff

- `users::delete_customer` (SDK 0.10) is `wp_delete_user()` under its own permission, `[users] delete_customers`, with the checks of `users::update_customer` and `delete_users` for the person acting. What the customer wrote goes to another user who exists, or to the trash
- Recorded from PHP: 26 requests of `reference/shop-staff/golden.sh deletes`

## 2026-12-27: A customer's address and password changed by staff

- `users::update_customer` (SDK 0.10) is `wp_update_user()` of another person's address and password, under the new permission `[users] customers`, a role at a time. The person acting must be signed in with `edit_users` and have sent a nonce of their own; the customer must hold that role and nothing else, a role that gives only `read` (ADR 0022's amendment, accepted)
- WordPress's notices go to the address before the change, and a new password ends the customer's sessions
- Recorded from PHP: 31 requests of `reference/shop-staff/golden.sh customers`

## 2026-12-27: Reviews spammed, trashed and put back by a plugin

- `comments::spam`, `unspam`, `trash` and `untrash` (SDK 0.10) do of a comment of the plugin's own types what WordPress's functions do, with the status it had kept in `_wp_trash_meta_status` and put back. The person who acts must be signed in and may edit the comment
- On a site without a trash, trashing deletes and needs the approval for deleting comments too
- Recorded from PHP: 28 requests of `reference/shop-staff/golden.sh comments`
## 2026-12-27: Blocks rendered for each item

- An extension's block can have its inner blocks rendered once for each item it lists, each with a context of its own, and the blocks of a text it holds (`blocks::compose`, SDK 0.10, the new permission `[capabilities] render_blocks`), as WooCommerce's product template, cart and checkout blocks do. The host prints a post only to a reader who may see it and bounds what a page composes (ADR 0022's amendment, accepted)
- `render_block_data` reaches extensions, and `get_block_wrapper_attributes()`, `safecss_filter_attr()`, `wp_get_typography_font_size_value()` and `post_password_required()` answer in a render callback
- `pre_get_posts` takes a `tax_query` with `OR` and nested clauses, as the `query` call does (ADR 0033's amendment, accepted)
- Fixed: the link, button and heading colours of an extension's block with `color.link` support are printed, as for core's blocks
- Fixed: a `render_block_context` callback that answered the ID of a draft or private post had core's blocks show it to anyone. The reader must be allowed to read the post
- Recorded from PHP: five answers of `reference/plugins/compose-golden.sh` and six of `reference/main-query/golden.sh`

## 2026-12-27: v0.2.11

- Security release: v0.2.10 with the fixes below and nothing else. The faults were confirmed on v0.2.10, and the code of earlier releases has the first two as well: metadata whose value is NULL, and a visitor's request that turned a plugin off
- Fixed: one row of metadata with NULL for its value, which WordPress's tables allow and plugins store, failed every page that read it. It reads as in PHP now
- Fixed: a new user whose address or display name is longer than its column is refused, as WordPress does, and no longer stored cut. A plugin's check of a registration, such as a captcha, could be skipped with a very long address
- Fixed: a plugin that asks for the site's address while it is activated, such as HyScribe SEO Suite, can be activated from the Plugins screen
- Fixed: markup that repeats an attribute hundreds of times in one tag no longer makes a page grow to gigabytes
## 2026-12-27: A visitor's session in an extension's Ajax action

- Fixed: `wp_hash()` failed in an extension's `admin-ajax.php` action, for a visitor and a user alike, though it answers on a page and in a REST route: a shop could not read or sign a visitor's session there. It answers with the same salt, bounds and permissions, and so do the conditional tags, the request's address, `get_the_excerpt()` and `get_avatar_url()`
- An extension's Ajax action can redirect, as `wp_safe_redirect()` and `exit` do, to the site or a host the site's owner approved
- Fixed: `wp_doing_ajax()` was false on `init` and `admin_init` of an Ajax request, and `determine_locale()` failed in one, where it is the user's own language, else the site's
- Recorded from PHP: `reference/rest/ajax.list`, for a visitor and five roles
## 2026-12-27: The Site Editor with an installed classic theme

- Fixed: Appearance > Editor answered 501 while a classic theme installed from a package was active, and the menu had no link to it. It opens as in WordPress 7.2, for patterns, styles and, where the theme supports them, template parts, and the menu has WordPress's Design or Patterns entry
- Added to SDK 0.10: `theme::register_block_pattern_category`. `theme::register_block_pattern` is served, and a block style may carry `inline_style` or `style_handle`. The patterns show in the inserter and the patterns screen, and a style's CSS prints on the pages with its block (ADR 0023's amendment, accepted)
- A post's pattern and template part blocks are the active package's on the site too. They rendered with the built-in theme's before
- Recorded from PHP with six classic themes: the editor's pages, the menu, what each role is answered, 38 REST requests for three of them, and a post's page

## 2026-12-27: Site Health with an installed theme

- Fixed: Tools > Site Health answered 501 while a theme installed from a package was active. Its Status tab is served with any theme; the Info tab, which lists the active theme's features, with the built in ones

## 2026-12-27: Long texts and rounded numbers in an extension's SQL

- Fixed: on MySQL a text over 64 KB in a `UNION` or a derived table of an extension's statement was cut, and nothing said so. It comes back whole, its value bound as before (ADR 0025's amendment, accepted). The one case left, such a text beside a `latin1` column, answers the server's error
- Fixed: on MariaDB `ROUND(n / '3', 2)` answered `3` where WordPress answers `3.00`. A rounded number has the digits it was rounded to
- Recorded from PHP on MariaDB and MySQL: eight statements of `reference/db/literals.list`

## 2026-12-27: Every date a feed can hold

- The RSS block reads a feed's dates as WordPress's feed reader does: its 199 time zone names (`CET`, `MSK`, `IST` and the others), the names of days and months in its nine other languages, comments, and the RFC 850, `asctime()` and W3C forms. An entry dated `Tue, 24 Nov 2026 11:00:00 CET` was shown without its date
- Recorded from PHP: the dates of `reference/rss/dates-golden.php`

## 2026-12-27: Searches asked for by relevance

- Fixed: a visitor's `?s=x&orderby=relevance` was sorted by date. It is ranked as a plain search is, then by date in the order asked for, in feeds too, as in WordPress. Where the search has no word to rank by (`exact`, or only words left out with `-`) WordPress lists nothing, and so does HyScribe
- Fixed: a search for `0` listed every post. It is searched for, and its posts are in date order
- Recorded from PHP: 32 requests of `reference/search-order/golden.sh`

## 2026-12-27: What a request keeps of the database

- Fixed: the bound of 16 MiB on what a request keeps of the database now counts a transient's timeout too

## 2026-12-27: A plugin's check that did not run refuses

- Changed: when a plugin's check of a registration, a lost password request, a comment, an upload, a REST request or a post's password traps, runs out of time or memory, or cannot be given what was sent, the request is refused and nothing is written. It counted as passed (ADR 0022's amendment of this date)
- A new comment whose approval a plugin could not decide waits for moderation, and a setting whose check did not run keeps its value, in the Settings screens, the REST API, the Customizer and a plugin's own writes
- The sign in is unchanged, so a broken plugin locks no administrator out of hs-admin or of deactivating it
- A plugin on a REST hook or an option filter that HyScribe does not call (`rest_pre_dispatch` and four others, `rest_pre_insert_`, `registration_errors`, `lostpassword_user_data`, `pre_update_option`) closes what the hook decides while it is active
- What a visitor's requests make a plugin fail at without a fault is logged once a minute for each plugin

## 2026-12-27: The limit of new accounts is shown and documented

- Three new accounts an hour for each client address stays the default. `REGISTRATION_LIMIT_ADDRESS` in `.env` raises it, up to 1000, and `-1` turns it off, as since 0.1.0. The documentation now says that it also counts the accounts an extension's form makes, such as a shop's checkout, and when to raise it
- Site Health's HyScribe section lists it with the login limits

## 2026-12-27: An image is kept without the sizes that fail

- Fixed: an uploaded image one of whose smaller sizes could not be written was answered with an error, in REST, `async-upload` and Add New Media, though its attachment was stored. As in WordPress it is kept without that size and the upload is answered as any other, with `X-WP-Upload-Attachment-ID`. So is one whose `-scaled` copy fails, which keeps its original, and one where making the sizes stops, which has none (ADR 0015's amendment)
- What refuses an upload before it is stored is unchanged
- Recorded from PHP: 42 answers, seven uploads as a visitor and each role (`reference/upload-routes/cases-unwritten.list`)

## 2026-12-27: A warning for options that control the site

- The Permissions screen, `hyscribe plugin grants` and the list an install or an update prints now warn of a permission to write a core option that gives control over the site, such as `default_role`, `active_plugins`, `siteurl` or the active theme, and say what writing it allows (ADR 0032's amendment)
- Decisions already made stand: no plugin is asked again because of the warning

## 2026-12-27: Registration dates with the sign in names

- When a user registered is told to an extension only with the user logins permission (`[users] logins`), in every call that can tell it: `get_the_author_meta()`, `get_users()` and `WP_User_Query`, also as their order, the hooks of users and logins, and SQL over the `users` table. The profiles permission no longer names it (ADR 0025's amendment)
- An extension with the profiles permission alone, which read the date in a user list, a hook or its own SQL before, needs `logins = true` in its manifest and the owner's approval for it

## 2026-12-27: Repeated attributes in markup

- Fixed: markup that repeats an attribute hundreds of times in one tag, where the attribute is removed more than once, could make the page grow to gigabytes. The text copied there, as WordPress copies it, now stops at 1 MiB a document

## 2026-12-27: Overlong numbers in a feed's dates

- Fixed: a feed whose date has a number of many digits was shown with a wrong date by the RSS block. Its numbers are read at the lengths WordPress's feed reader takes, so the day of `104 Nov 2026` is the 4th
- Recorded from PHP: 18 dates of `reference/rss/dates-golden.php`

## 2026-12-27: The site's addresses in a plugin's activation

- Fixed: a plugin that asks for the site's address while it is activated or deactivated could not be: `home_url()`, `site_url()`, `admin_url()`, `rest_url()` and the others were refused there. They are answered as on a page, as PHP does. HyScribe SEO Suite could not be activated from the Plugins screen for this reason
- Recorded from PHP: one write action

## 2026-12-27: Literals on MySQL, who comments, and terms in Bulk Edit

- Fixed: on MySQL a quoted literal of an extension's SQL took the type of what stood beside it, so `IF(x = '', '', 12)` stored 0. The literal is bound as before and keeps its type (ADR 0025's amendment, accepted)
- Fixed: an extension's hooks of a comment posted with the form ran as no one, and so did those of a write of WordPress's own REST routes where the extension hooks neither `wp_loaded`, `parse_request` nor `rest_api_init`. They run as the person who sent it, with that person's capabilities and no more
- Fixed: Bulk Edit of an extension's post type that has taxonomies of its own answered 501. The terms chosen are added to those each post has, as in WordPress, and so are the categories and tags of such a type, which were left out
## 2026-12-27: An upload's other fields

- `POST /wp/v2/media` takes the fields WordPress takes besides the texts: `date`, `date_gmt`, `slug`, `status`, `author`, `comment_status`, `ping_status`, `featured_media` of an audio or video file, and the meta an extension registered for attachments, with the same checks. They were ignored under a 201. The terms of a taxonomy an extension registers for attachments are refused (501) before the file is stored
- As in WordPress, an author that does not exist leaves the file without an attachment, and a meta or featured image that is refused leaves the attachment without its sizes
- Core registers no `footnotes` meta for attachments, so the media routes drop it as WordPress does
- Recorded from PHP: 366 answers of `HYSCRIBE_UPLOAD_CASES=fields reference/upload-routes/golden.sh`, 12 of `reference/rest/media-writes.list` and five write actions

## 2026-12-27: Footnotes copied for a restricted user

- The footnotes copied to a revision, an autosave or a restored post are filtered as WordPress filters them when the user may not post unfiltered HTML. They were copied as stored
- Recorded from PHP: five write actions
## 2026-12-27: An empty feed in an address that matches nothing

- Fixed: an address that matches nothing answered with an ordinary page when its query named an empty `feed`. It answers the 404 page, as PHP does
## 2026-12-27: A direction or a column a plugin sets alone

- Fixed: where an extension's `pre_get_posts` set only the direction of the main query (`order`), the column the visitor or the list screen asked for was dropped and a search lost its relevance order; where it set only `orderby`, the asked direction was dropped. Each is kept, as in WordPress (`reference/main-query/golden.sh` and `reference/admin-lists/golden.sh`, six more requests)
- An extension's callback on a classic theme's `theme.json` filters no longer runs while other requests of the site wait for the theme's styles
- The classic editor prepares a post with many `</textarea` in it in one pass

## 2026-12-27: Texts longer than a user's columns, and a post's attachment links

- A new user whose address or display name is longer than its column is refused, as WordPress does, and no longer stored cut
- The classic editor's save changes a post's attachment links in one pass

## 2026-12-27: Block styles and open image sizes of classic themes

- Fixed: a theme that gives 9999 for the height of an image size, as WordPress does to leave a side open, was refused the size. Each side may now be up to 99999 pixels; a size is still never made larger than its image, and at most 32 are added
- A theme's `register_block_style()` is served: `wp/v2/block-types` and the block editor's script list its styles as PHP does, in place of the built in theme's, at most 256 a request. The name of a block is held to letters, digits, `/`, `-` and `_`, since PHP prints it as it is inside a script. A style that carries CSS (`inline_style`, `style_handle`, `style_data`) is refused
- Fixed: the layouts of blocks in a classic theme's posts followed the global styles of the built in block theme, so a constrained group got the class `has-global-padding` and the columns another gap, and a wide separator got the class of a style's instance (`is-style-wide--1`). They follow the classic theme's own
- The SDK's test host takes `theme::register_block_style()` as the running host does

## 2026-12-27: An extension ends with its page, and approvals with what was shown

- An extension stops with the page it runs for: once the page's time is up it reads and writes nothing more, and its open transaction rolls back. No fault is counted
- A theme's first activation, and the permissions decided on the command line, cover exactly the manifest that was shown
- An update's added actions and filters are approved apart, and a shortcode is never covered by a hook of its name. When earlier decisions no longer read, the Permissions screen says what approving the hooks covers
- Theme mods are not kept from a failed read, and a query's first reads end with the request
- A feed that failed is asked for once a page, and a page makes at most 50 outbound fetches
- Fixed: `the_posts_pagination()` prints nothing where a theme's own `total` leaves one page, as WordPress does. It printed an empty `<nav>`
- Fixed: an extension's post query is charged only the time its statements ran, as its other statements are. The wait for a database connection and the lookup of a query's terms counted too, so a busy site could answer 500 for a query that took a few milliseconds ([ADR 0025](docs/adr/0025-database-access-for-extensions.md), amendment, accepted)

## 2026-12-26: The hooks of the classic editor and of TinyMCE

- The classic editor of an extension's post type runs the hooks of its boxes, dropdowns, redirect, preview, link dialog and tag search, and shows the post formats box, the shortlink button and the box a taxonomy's own callback prints. A custom field may be saved with an array as its value
- `wp_revisions_to_keep` and `wp_{$post_type}_revisions_to_keep` turn revisions off or keep the latest few, in saves, on the screens and in the REST API
- The filters of `wp_editor()`, TinyMCE and Quicktags run. A setting an extension gives them is read as data before it reaches the page's script: functions, and settings that load or let in a script, are not taken. A TinyMCE plugin comes from an extension's own files alone
- `redirect_post_location`, `preview_post_link`, `page_attributes_dropdown_pages_args`, `wp_link_query_args` and the revisions filters are sensitive hooks, approved apart: a redirect stays on the site, and no answer lists a post the person could not already see there
- A restored revision of an extension's post type runs `wp_insert_post_data`, with a test of it
- Recorded from PHP: 110 more cases of `reference/classic-editor/golden.sh`

## 2026-12-26: Post types registered again, and the filters of registrations

- A post type an extension registers again keeps its features and taxonomies, as in PHP. A taxonomy registered again starts anew. An extension may register again and change features at most 256 times together
- `register_post_type_args`, `register_{$post_type}_post_type_args`, `register_taxonomy_args` and `register_{$taxonomy}_taxonomy_args` are asked, of an extension only for the names it may register itself; core's types and those of others stay out of reach ([ADR 0022](docs/adr/0022-extension-host.md), amendment, accepted). `rest_route_for_post_type_items` and `rest_route_for_taxonomy_items` change the links to a type's REST routes, never the routes
- A query by a status an extension registered finds its posts, and a post in a registered public status has the GUID PHP gives it
- `update_post_term_count_statuses`, `update_term_count`, `edit_term_taxonomy` and `edited_term_taxonomy` run where terms are counted, `pre_untrash_post` and `wp_untrash_post_status` where the Trash restores, and `wp_insert_attachment_data` where an attachment is saved. The last two filters are sensitive hooks: a plugin on SDK 0.10 that names them as plain filters names them as sensitive instead
- `wp_after_insert_post` fires twice where the REST API saves a template or a template part, as in PHP
- Fixed: an image whose sizes cannot be made keeps the metadata PHP saves before it makes them. The upload answers as before

## 2026-12-26: The block editor under an installed classic theme

- Fixed: with a theme package active, Add Post, Add Page and the block editor's edit screens answered 501, because the themes route they preload knew the built-in themes only. They open, save, autosave and preview now
- `wp/v2/themes` lists the installed theme packages beside the built-in themes and answers each on its own, active or not: the headers of its `style.css`, its screenshot, its template and, for the active one, the features its setup registers, core's template types and part areas and its global styles post. An unknown theme is 404, as in PHP
- The editor's settings, styles, page templates, post formats, featured image, block variations and global styles are the active theme's. Before, several routes answered with the default block theme's under a theme package
- `wp/v2/menu-locations` answers the locations the theme registers, each with its menu; it was always empty
- `disable-layout-styles` and `wp-block-styles` of a theme reach the editor and the admin's stylesheets
- A post saved under a classic theme takes the page templates the theme's files name
- PHP 7.2's answers are recorded with three small classic themes of our own (without a `theme.json`, with one, and a child of it) and with Twenty Twenty-One (`reference/package-themes/golden.sh`)
- Not served: the Site Editor under a classic theme, and the patterns and pattern categories such a theme registers in PHP

## 2026-12-26: What a request may hand to an extension

- Decided (ADR 0022, 2026-12-27): the faults of an extension in the requests of people who may not manage plugins end its part of the request and never disable it. The Plugins and Themes screens count them
- The values the host hands to an extension from a request (the form, the query, the list of files, a file's bytes, the arguments of a callback) are bounded by the extension's own memory and time limits. Past the bound a call answers an error and a callback is not called, neither of which is a fault. With the default limits a form may come to about 2.6 MiB of JSON, a JSON body sent to a REST route to about 1.3 MiB, and a file to 4 MiB (docs/EXTENSIONS.md)
- A callback of a sensitive hook, `preprocess_comment` and `pre_comment_approved` among them, is called also when a text it is handed holds bytes that are not UTF-8: it is handed the text without them
- The sketch of a form check in docs/EXTENSIONS.md treats a form that cannot be read as a missing answer, and refuses it

## 2026-12-26: One click unsubscribe for a plugin's mail

- Fixed: a plugin's message lost its `List-Unsubscribe` and `List-Unsubscribe-Post` headers, so mail apps showed no unsubscribe button. Both now reach the relay, from `mail::send` and from a `wp_mail` filter on a plugin's message ([ADR 0016](docs/adr/0016-mail-transport.md), amendment, accepted)
- They are stricter than PHP's: https and mailto addresses only, at most 4, and `List-Unsubscribe=One-Click` only beside exactly one https address. Anything else is dropped and counted in the log, as every other custom header is
- The relay must sign both headers with DKIM for one click unsubscribe to work; [the operators' guide](docs/operators/configuration.md#one-click-unsubscribe) says what to check

## 2026-12-26: Metadata whose value is NULL

- Fixed: one row of metadata with NULL for its value, which the database allows and plugins such as WooCommerce store, failed every page that read it with a 500. It reads as in PHP now: a single value is like one that is not set, a list of values keeps it
- The REST API shows such a value as `null` and writes over it as WordPress does, down to the 500 PHP answers when a list's NULL is taken off before another of its values
- An export holds the metadata rows without a key too, and a personal data export has the group of a location stored as NULL, as PHP writes them
- The REST API answers the editor for an attachment without a file, with `null` for its size as PHP does; it answered 501
- A revision and an autosave copy NULL `footnotes` as an empty text for a user who may not post unfiltered HTML

## 2026-12-26: Fewer database calls for extensions, and the tags a plugin's template uses

- What an extension reads of options, transients, posts and metadata is read once a request, as PHP's object cache keeps it, and starts no action of its own ([ADR 0026](docs/adr/0026-object-cache.md), amendment, accepted). Writes are seen at once
- An extension's own statement that writes a core table empties what the site keeps of it: before, a page could show the row as it was
- On a test shop, a page of 16 products went from 6,357 statements to 728, and a product with variations from 3,069 to 225
- Over TCP, a connection that had run more than 100 different statements waited about 40 ms for each new one, because the driver closed an old statement in a packet of its own. Connections keep more statements and are emptied between requests
- A table's columns are read once a request, and inside a transaction the options, posts and metadata it did not write are not read again. A list of users inside a transaction shows what the transaction wrote
- A statement counts in an extension's time budget with the time it ran, without the wait for a connection and the host's own round trips ([ADR 0025](docs/adr/0025-database-access-for-extensions.md), amendment, accepted)
- An extension's mail in a request is queued and the visitor's answer does not wait for the relay. Past the limit of 60 messages a minute an order no longer answers 503 ([ADR 0016](docs/adr/0016-mail-transport.md), amendment, accepted). A password reset leaves before queued notices
- `comments::insert` and `comments::new` are served in page views and REST routes, as documented. They answered "not served" there
- In a REST namespace with a nonce of its own, only the site's own origins get an answer with credentials, as WooCommerce answers for its Store API. Core's routes answer as WordPress does
- A classic theme may call `post_password_required`, `get_the_password_form`, `has_block`, `wp_get_attachment_caption`, `wp_get_post_parent_id`, `wp_get_attachment_metadata`, `get_query_var( 'order' )`, `get_the_archive_title`, `get_the_archive_description`, `wptexturize`, `make_clickable`, `wp_kses`, `wp_is_json_request` and `$is_IE`. A page asked for as JSON or by Internet Explorer is never a shared copy. `add_editor_style()` takes a file named from `./`
- A plugin's page template runs the main query's loop and prints its paging, a password form, a post's comments and the comment form, and the theme's sidebar (SDK 0.10). Comments need the new permission `[comments] display`
- The `{$type}_template_hierarchy` filters run, so a plugin names its own template for a search
## 2026-12-26: What a shop's staff, notes, lists and attributes need of the host

- An extension trashes and deletes comments of its own types, for a signed in user who may edit them, under the new permission `[comments] delete` ([ADR 0034](docs/adr/0034-host-patterns-redirects-and-comment-filters.md))
- A shop's staff see the customers they serve without the right to list the site's users: `[users] served` names a role and a capability of the extension's own, and no administrator, editor or member of staff is ever shown ([ADR 0022](docs/adr/0022-extension-host.md), amendment, accepted). User lists compare the meta an extension is granted
- `[users] own_email` gives an extension the address of the person signed in, and `get_user_by( 'id', 0 )` answers false
- Inside an extension's open transaction WordPress's own functions see what it wrote ([ADR 0025](docs/adr/0025-database-access-for-extensions.md), amendment, accepted)
- The filters an extension prints over the list of its own post type change the list ([ADR 0033](docs/adr/0033-main-query-hooks.md), amendment, accepted). Before, a list asked with an argument of a plugin's own answered 501
- `[taxonomies] write` takes a prefix such as `pa_*` for the taxonomies a shop makes for its attributes, never one that reaches a taxonomy of WordPress's
- `format::wptexturize` and `format::make_clickable` are functions of the SDK

## 2026-12-26: Comment lists by their arguments, and queries by a custom field, a slug or an author

- `wp_list_comments()` of a classic theme is served with every argument but a walker of its own and other reply texts, with a callback or without: the style, type, format, short pings, avatar size, depth, page, comments a page and both reversals (`reference/comment-callback/golden.sh arguments`, 63 lists over 15 pages of comments)
- Fixed: a classic theme that does not declare HTML5 comment lists gets WordPress's XHTML markup for them, where it got the HTML5 one
- `body_class()` takes classes, a text or an array, and `is_author()` an ID, a nicename, a nickname or a list, only where author archives are on; PHP compares the nickname, not the display name
- `WP_Query` of a theme or an extension takes `meta_key` with its value, comparison and type, every comparison, nested clauses and an order by a clause's value, `category_name`, `tag`, the lists of slugs, terms a post must all have, `author`, categories left out and `showposts`; the main query takes the same meta variables in `pre_get_posts`. Each meta key needs the grant that reading it needs

## 2026-12-26: The order of a Customizer setting's own checks, and a query's time

- Fixed: an extension's query is timed from its own statements, so a busy site no longer answers 500 for a query that had not run
- Fixed: a Customizer setting's own sanitize or validate callback runs after a plugin's filters of the same priority, as in PHP; it ran before them. A recording of PHP covers the order
- Fixed: the REST API's `edit` context leaves the raw content of attachments and of an extension's own post types as it is stored. It ran the block hooks over it, which WordPress does for posts, pages, patterns and navigation menus only, so an editor could be given a changed text to save
- Fixed: `get_avatar()` with `force_display` in a classic theme prints the avatar where the site shows none

## 2026-12-25: The Customizer's Menus panel and the refresh of menus and widgets

- The Customizer offers the Menus panel of WordPress 7.2, with its search, its lists of items and its new pages and posts, which follow their changeset (ADR 0037's amendment)
- The preview names what is active, refreshes a single menu or widget, and fires `customize_preview_init`; the screen fires `customize_controls_enqueue_scripts`
- An extension's widget registered with its form has its control, its settings and its `update-widget` answer in the Widgets panel, as PHP gives the plugin the test extension stands in for
- Not offered: the Widgets panel over the block widgets editor, and new posts of an extension's type (docs/operators/not-supported.md)

## 2026-12-25: The hooks an update adds wait for approval, and a theme's permissions

- Decided by the owner: when a plugin's update adds hooks it did not have, an administrator approves them again. Each added action, filter or shortcode is a permission of its own, pending from the update on; the plugin runs without it until it is approved on the Permissions screen or with `hyscribe plugin grants`. Before, an update only named them (ADR 0032, amended)
- The hooks of the versions installed now count as approved, so updating HyScribe stops and asks nothing. A hook decided once is not asked again; one that an update drops and a later one brings back is
- An installed theme's permissions are decided as a plugin's after its activation: on `/hs-admin/theme-permissions`, linked from the Themes screen, or with `hyscribe theme grants`. A hook that became sensitive can be approved for a theme, and a theme's update that asks for something it can do without no longer stops it (ADR 0032)
- Fixed: the update of a plugin approved whole by an earlier version wrote down the hooks made sensitive since as approved; they stay undecided
- `grants.txt` is never written larger than it is read
- Fixed: activating a plugin whose `grants.txt` does not read opens its Permissions screen and leaves the file as it is, as for a theme; it could run with everything refused, its earlier approvals written over

## 2026-12-26: Attachment pages, searches and first writes as PHP has them

- The page of a file follows the status of the post it is attached to: who may read that private post or edit that draft sees it, by `attachment_id`, by its path and by `pagename`, and everyone else gets the 404. Under pretty permalinks a request by ID goes to the file's own link, and with attachment pages off the redirect to the file goes only to a reader who may see its post
- A search on the front end covers attachments beside posts and pages, as `post_type=any` does in PHP, so a private file is found by who may read private posts. Files with the status `inherit`, which are nearly all of them, stay out
- An action whose first write the server ends with a deadlock runs that write again, at most five times. One that had written or locked a row before fails as a whole, as it did
- `pre_get_avatar_data` and the avatar filters are given what PHP gives them, and a comment type without avatars has `false` for its URLs
- `_delete_option_fresh_site()`, the pings and the scheduled publication run at WordPress's priorities among an extension's callbacks of `publish_post`, `publish_page` and `future_post`
- A file an extension keeps is moved, so a second call finds none, and each file of a field such as `photos[]` can be kept. A batch sent to the REST API as any JSON media type is read as JSON

## 2026-12-26: Rendering stops with its request

- A page, a feed, a classic theme's tags and a REST answer stop rendering and reading once `REQUEST_TIME_LIMIT` has passed. What was cut short is never served or cached, and nothing is written from it: no navigation menu, embed or feed cache, and no database call of an extension on the page
- Embeds, `[embed]` and `[caption]` attributes, "Read more" blocks, images, iframes and bare `www.` addresses are found in a time that grows with the length of the post, with the same output as before. Adding many classes to one tag does too
- Limits PHP does not have: a URL over 8,190 bytes is not matched with the oEmbed providers, `data-wp-each` templates run at most 64 deep, and the HTML processor stops a document of thousands of open elements with as many closing tags of none
- A category named several times in one address is asked for once, and the calendar shows a month for any number given as a month or year

## 2026-12-26: The REST API's saves end with their after hooks

- A save through the REST API fires `wp_after_insert_post` once the terms, the featured image, the template and the meta are written, as WordPress's controllers do, so a callback finds the whole post. A create fired it too early, and so did an update without meta, whose revision was made then too. A media upload and a media update, which never fired it, now do

## 2026-12-25: The cron reaches the posts of extensions' types

- The old posts in the trash and the old auto-drafts of a type an active extension registers are deleted with their terms, checked against PHP's rows. Before, one such post stopped the job, so core's own trash waited with it
- An event that fails no longer holds back the other events of its hook in the same run. A post of a type no active extension registers is left as it is, a deliberate difference from PHP, as what its extension keeps with it is not known
- The scheduled posts of extensions' types are checked against PHP in the lists' Trash, restore, delete, bulk edit and Quick Edit

## 2026-12-25: The Site Logo goes with a theme's last mod

- Deleting the attachment behind a header or background image that is the last mod of a theme that supports a custom logo deletes the Site Logo option too, as PHP does

## 2026-12-25: Paged lists redirect as PHP's

- `/index.php?paged=1`, `/?paged=2` and the like go to the list's own address on a site whose address names no port. With a port PHP's guard against a chain of redirects turns them down, and so does HyScribe
- Comment pages follow the same rules: `/a-post/comment-page-2/` goes to the post on a site that does not page its comments, and `?paged=2` on a comment page goes to the comment page

## 2026-12-25: Comments the database refuses are stripped and tried again

- A comment with invalid UTF-8 or a text longer than its column is stripped, filtered and allowed once more, with `pre_comment_approved` told again, then stored, as `wp_new_comment()` does. One that still does not fit is answered as not saved, and nothing is written

## 2026-12-25: Private posts of extensions' types in the front end's lists

- Searches cover the types not excluded from them, and a query block lists any viewable type. Before, a search held posts and pages only and such a block listed the site's posts
- Archives, searches, feeds and query blocks show a type's private posts to the users who may read them, as PHP does

## 2026-12-25: Extensions change the posts the site saves

- `wp_insert_post_data`, a sensitive hook, runs for every save of a post, a page or a post of an extension's type, not only for the extension's own `posts::insert` and `posts::update`: Quick Edit, Bulk Edit, Quick Draft, the auto-draft of a new post, the REST API, the Trash and back, checked against PHP's rows
- It stays off for the types core keeps for itself (menu items, privacy requests, revisions, templates, custom CSS), whose rows an extension would otherwise read and change without a permission that names them

## 2026-12-26: No delay after a connection's hundredth statement

- A database connection keeps 256 statements prepared instead of 100. Past its limit each new statement first closes an old one, and over TCP the statement after waited about 40 ms, which could end an extension's `WP_Query` at its time limit

## 2026-12-26: A post's GUID after a save in hs-admin

- A post saved in hs-admin keeps its GUID as PHP's admin writes it: `is_admin()` strips the tags of `post_guid` and passes it through kses, so an ampersand is stored as `&#38;`, where a save elsewhere stores `&#038;`. The write oracle records the saves of a plugin's posts in hs-admin with `is_admin()` true
- An extension with `other_posts` reads the terms of a post of another extension's type with `get_the_terms`, in the taxonomies its manifest reads, where the person using it may edit that post

## 2026-12-25: Extensions check uploaded files

- [ADR 0034](docs/adr/0034-host-patterns-redirects-and-comment-filters.md): `wp_handle_upload` reaches extensions as a sensitive hook that refuses a file or renames it in its folder, the host checking the new name against the file's bytes. `[uploads] contents`, a permission of its own, reads those bytes in the callback, bounded. SVG stays refused

## 2026-12-25: Search and replace in a plugin's table

- `hyscribe search-replace --tables` takes a plugin's own table by name, never without being named: its text columns are read from the schema, serialized values are rewritten as in the core tables, and a table without a primary key of one integer column, or of an engine that cannot roll back, is refused

## 2026-12-25: Extensions change posts of other types

- [ADR 0036](docs/adr/0036-posts-of-other-types.md) gains two permissions of SDK 0.10, each approved by name and apart from copying: `[capabilities] change_posts` updates, trashes, restores and deletes posts of a type for the person using the extension, and `[taxonomies] assign` gives a post the terms of another extension's taxonomies. A post that person may not edit answers as one that is not there. Checked against PHP for each role

## 2026-12-26: Page lists, avatars and archives by their arguments, and the preview flag, for classic themes

- `wp_list_pages()` and `wp_page_menu()` take every argument that picks and sorts published pages: `child_of`, `parent`, `include`, `exclude` as a list or an array, `exclude_tree`, `authors` by ID, `number`, `offset`, `sort_column` and `sort_order`. A walker, meta keys, another post type or status and an author by login are not served
- The pages widget reads its excluded pages as WordPress 7.2 does: `x10` in the list excludes nothing, where 7.1 left out page 10 (recorded again)
- `get_avatar()` takes a user ID, an address or a hashed address, with its default image, alternative text and list of arguments
- `wp_get_archives()` takes `post_type`, on its links too; a type without public pages lists nothing, as in PHP
- A list of pages, categories or menu items with none at the top starts from the first one whose parent is not listed, as WordPress 7.2 does, where it started from the first
- `is_customize_preview()` is true in the Customizer's preview and nowhere else
- The word counter of the media edit screen leaves out the extensions' shortcodes too, as the media library does

## 2026-12-26: The classic editor for the post types of extensions

- `post-new` and `post?action=edit` of a post type an extension registers without the block editor (not in REST, no `editor`, or turned off by `use_block_editor_for_post_type`), as a shop's products are, open in WordPress's classic editor: the title and permalink, TinyMCE and Quicktags, the publish box, taxonomies, featured image, author, slug, excerpt, trackbacks, discussion, comments, custom fields, page attributes and revisions as the type supports them, and the extension's meta boxes in core's order
- Its form saves what PHP saves: the fields, dates, visibility, terms, featured image and custom fields, a revision, the edit lock and the redirect with its notice. Preview, the autosave by the heartbeat, taking over a lock, trash, restore and deletion, restoring a revision, Quick Edit and the Ajax actions of the boxes are served, each checked for its nonce and the type's own capability where it acts
- Posts and pages keep the block editor alone (ADR 0008)
- Recorded from PHP by `reference/classic-editor/golden.sh`: 98 screens and 169 saves with the rows each leaves

## 2026-12-25: More of the hooks, queries and widgets a plugin uses

- `enqueue_block_assets` runs in a block editor for the screen and for the canvas, with the styles and scripts of the extensions' block types. The `.asset.php` beside a block's script is read as data by a strict reader of one array of literals: nothing in it runs, and a file with anything else in it counts as absent
- The filters `the_author_{$field}` and `get_the_author_{$field}` run, and `reads::the_author_meta()` answers an extension the public fields of an author; the private ones stay refused without their permission
- `WP_Query` for an extension takes nested groups in `tax_query` and `date_query`, their other operators and comparisons, and `s` without a post type, which searches the types the extension may read; the bounds on clauses, terms and time stay
- `wp_authenticate_user`, `wp_login_failed`, `login_errors` and `resetpass_form` run on the login screens as sensitive hooks, and none is handed a password
- The Widgets screen follows `use_widgets_block_editor` and has its accessibility mode. `widgets::register_form` gives an extension's widget its form, which the screen lists, shows and saves
- Tests over PHP's recorded answers reach more of the theme tags, menus and scheduled posts. They found that `wp_list_pages()` and `wp_page_menu()` read only a comma separated `exclude`: a list with spaces, or an array, is read as WordPress reads it now, and `wp_trim_words()` leaves an argument past its own aside

## 2026-12-25: A first plugin, and documentation held to the code

- `docs/extensions/rust/first-plugin.md` builds one plugin from the manifest to a signed package, with a plain and a sensitive hook, settings, an admin page, a REST route, a post type, a table and a scheduled job. Tests build and load its plugin and check the guide's code against it
- `docs/extensions/permissions.md` lists the permission each SDK call needs. `scripts/sdk-permissions.py` writes it from the source, and CI fails when it is out of date
- Claims that were wrong are corrected, among them two-factor login, an audit log, HSTS and login cookies shared with PHP WordPress, which HyScribe does not have, and files read from the old `wp-content/themes`, which it does not read

## 2026-12-25: Bounds on what an extension makes the host hold

- An extension's `SELECT`, `UPDATE` or `DELETE` names at most 61 tables, which is all MySQL and MariaDB join: thousands of them with hundreds of conditions kept the one checker thread busy for minutes, and every extension's database calls waited for it
- `SELECT P.*` for a table named `p` is refused: a server that ignores the case of names ran it without the hiding of commenters' addresses and posts' passwords
- The memory limit holds for all the linear memories of an instance together, and the table limit for all its tables: before, each was held to the limit alone
- What a call leaves with the host is bounded: a chain of a hook's callbacks is kept once a call, an option or transient `init` reads is kept once, a request keeps 256 errors of extensions, cut at 4 KiB, and an extension's calls about scripts and styles come to at most 2 MiB a request
- `add_query_arg()` and `remove_query_arg()` take at most 256 keys and an address of 8 KiB
- A list of users asked for with a very long `include`, `exclude` or list of roles is refused at once: each entry was compared to every one before it, so one call held a thread for minutes

## 2026-12-25: The post types and taxonomies of extensions in the editor and the REST API

- The block editor opens for a post type an extension registers with `show_in_rest`, on `post-new` and `post?action=edit`, with the type's own labels, panels, views and capabilities as PHP gives them; a new post starts as an auto-draft
- `wp/v2/<rest_base>` serves the terms of an extension's taxonomies, read and written under the taxonomy's own capabilities, and `_embed` brings a post's terms
- Meta an extension registers is written over REST with the post. As in PHP, a key that is refused leaves the other keys and the post written, and the answer names each refusal. A meta shows null where its stored value does not fit its schema, and a key registered for every type shows on core's types and each of the extension's own types
- A post of an extension's type can be scheduled, and the cron publishes it
- An extension's type may use core's categories and tags: a published post takes the default category, and the counts of a term include such posts. A taxonomy that registers a default term is still refused, as PHP writes that term when it registers the taxonomy
- A REST route of no known post type is refused instead of being served as the posts' route

## 2026-12-25: Bounds and secrets of extension hooks, after a security review

- Extensions that call one another nest at most 8 deep on a thread, and every thread that runs them has the stack for it: before, a few extensions with deep Wasm stacks could overflow a thread's 2 MiB and end the server
- `do_shortcode()` for an extension reads at most 8 MiB, stops once its shortcodes made that much or the call's time is over, and is charged to that call; a request's time budget counts the calls still running
- An extension never reads the fields `post_password` and `confirm_key` on the login screens, and is handed a post's password only with `[database] personal`; without it, `get_post()` refuses a post that has one
- A load, Ajax or comment check hook that an extension fires itself no longer lets its callbacks answer the request
- `user_request_action_confirmed_message` is a sensitive hook, and more domains whose names anyone may take are refused as host patterns
- ADR 0040 and the words of its permission now say what the list of remote hosts does not hold: markup an extension prints itself, and an administrator's session on the site's own pages
- A request whose extensions' calls panic while a page is open no longer holds the site through that page forever: a guard ends the page as the task unwinds, so the page and the site go with the request

## 2026-12-25: Bounds on texts a theme or an extension repeats

- A format that names a value again and again, or a text printed for each entry of a list, makes at most 8 MiB, worked out before each copy is made: 1 MiB of `%3$s` in `navigation_markup_template` over a long list of links asked for terabytes, which ended the server. One bounded `sprintf()` and `str_replace()` serve the navigation templates, menus, sidebars, widgets, adjacent post links, comments counts, page links, page and archive lists, tag and category lists and the comment form
- `$wpdb->prepare()` for extensions counts a value each time a query names it (`%1$s` repeated) against the 16 MiB a query's values may take

## 2026-12-25: Bounds on image crops, old BMP files, date queries and mail callbacks

- A crop scaled to another shape is held to the image limits between the two passes that make it, not only at its two ends: a 10 by 32,000 strip scaled to 32,000 by 10 no longer asks for 32,000 by 32,000 samples. This covers an extension's image steps and the `crop-image` action. A run in an RLE BMP costs no more than the pixels it has in its row
- An old BMP, whose sizes are JPEGs, is numbered past the sizes of a JPEG of the same name, a deliberate difference from PHP, which numbers it past files of its own type only: an upload never writes over another picture's files
- An extension's callback on a sent message no longer holds the mail queue, a `date_query` takes at most eight clauses, and `hyscribe search-replace` leaves a value that would not fit its column whole and counted, and says when an `--apply` run stopped part way

## 2026-12-25: Names in grants, and more sensitive hooks

- User meta, options, post meta and post types are checked under the spelling the database uses: a name with a backslash, a space at an end or characters outside printable ASCII is refused for user meta and for options under a prefix, and names of WordPress's own are matched without case. The writes of user meta check the name again beside the grant
- `sanitize_option_{$option}` of an option the extension does not own, `option_page_capability_{$option_page}`, `user_registration_email` and `random_password` need the sensitive grant. An extension that lists one as a plain filter is refused until its manifest names it under `[hooks] sensitive`
- `[roles] names` refuses the names of WordPress's capabilities, as a user holds the name of each role as a capability too

## 2026-12-25: Package updates, revocations and deletions tightened

- After a security review: an update drops the decisions on permissions its new version no longer asks for, so one asked for again waits for approval, and a changed nonce action waits too. The update's output names the hooks and shortcodes it adds (ADR 0032)
- A revocation that cannot be written stops no other, an index that expires more than 8 days ahead is refused, a registry signature needs the kept index, and the registry's files, revocations, activations and deletions take turns with operating system locks (ADR 0024)
- Package file names and extension ids that Windows reads as devices, or trims, are refused on every platform

## 2026-12-25: Differences from PHP found by reading the joined work

- Deleting an attachment took the theme's `custom_logo` mod for the site's logo even where a Site Logo is stored, so deleting an unused image could remove another file's Site Logo. A stored Site Logo now answers for the mod as in PHP (`_override_custom_logo_theme_mod()`): the logo, the header text and the Site Logo go only with the file the site shows. The case that answered 501 (the logo as the theme's last mod) is served
- A style an extension enqueues before the page begins (in `init` or `wp_loaded`) is in the style queue from then on: `assets::is` answers `enqueued` for it and what it needs, `assets::dequeue` takes it out with what only it needed, and one enqueued before its registration is queued by it, as `$wp_styles` does. Before, such a style printed whatever was dequeued, and one dequeued on the page left what it needed behind. Printing it holds for every SDK version, as leaving it out was a difference from PHP
- The other sites queued scripts and styles come from are hinted with `dns-prefetch`, on pages and on hs-admin screens, and given to `wp_resource_hints` as `wp_dependencies_unique_hosts()` gives them. Remote assets (ADR 0040) printed without a hint
- `pre_comment_approved` runs a second time on the cleaned text of a comment `wp_new_comment()` makes, unless the first answer was spam or trash, and that answer is stored, as in PHP. An extension that decides by the text sees the text that is stored
- An address change (`hyscribe search-replace`) left a whole serialized value as it was when a string nested in it does not decode, even one that does not hold the old address. Such a string is now kept as it is and the rest of the value rewritten
- `admin_init` fires once a request: an Ajax answer that reads the rows again fired it twice, and the login screen and the feeds fired it with a site icon to print and took a logged in reader for a visitor from there on
- Three corrections of the same release reach extensions of every SDK version, SDK 0.9 included, because each corrects a difference from PHP and no call changes its meaning: `init` fires on every request, a REST callback's null answer has an empty body, and a style enqueued before the page prints with it
- The first page after a theme switch, which follows the switch up, applies an extension's `wp_theme_json_data_theme` and `wp_theme_json_data_user` filters like every page after it

## 2026-12-25: Template tags over a theme's own arguments

- PHP's answers for arguments the pages of `reference/theme-tags/golden.sh` do not give are recorded by `reference/theme-tags/arguments-golden.php`, and the tags that differed are fixed: an array as a thumbnail's size, the `include`, `exclude` and `taxonomy` of `get_categories()`, the `type` of `the_comments_pagination()`, a query string given to `wp_list_comments()`, `show_reply_to_text` and an escaped `add_below` of a reply link, the first page's link under permalinks without a trailing slash (the page number blocks' too), a count of several posts' terms, `post_type_supports()`, an archive's heading that reads `0`, and the digits of `number_format_i18n()`
- A post type's archive shows the description it registered

## 2026-12-25: The remaining header, gallery and term tags of classic themes

- Issues 111, 112 and 113: `register_default_headers()`, random header images, `get_header_video_settings()` with the video's script, several taxonomies and every `fields` value of `wp_get_object_terms()`, the text and filters of the adjacent image links, and the array form of `get_post_gallery()` answer as WordPress 7.2 does. They are called by name through the `template` interface, so the SDK does not change
- Decided: `wp_get_current_commenter()` stays refused to extensions, as it reads personal data from WordPress's own comment cookies. A random header, a header's text and sizes and a gallery's addresses leave out an image the visitor may not see, where PHP does not check

## 2026-12-25: An upload replaces an installed plugin or theme

- With `EXTENSION_BROWSER_INSTALL=on`, a signed package of something already installed gets WordPress's "This plugin is already installed" comparison (and the theme's), then replaces it once the administrator confirms with their password. The Themes screen links to the form that takes a theme's package
- Stricter than WordPress: only a later version, only from who signed the installed one, never one that would stop what runs or that names another parent theme (ADR 0024's 2026-12-25 amendment)
- A replacement and a registry update made from the browser drop the page cache

## 2026-12-25: A visitor's orderby and order

- The public query vars `orderby` and `order` sort the main query of the home, category, date, author and search lists as `WP_Query` reads them: only the names `parse_orderby()` allows reach the SQL, a list of them sorts in the order sent (each once, at most 16), `orderby[title]=asc` takes a direction per key, and `order=asc` alone sorts the date order the other way. An author archive takes both vars, which it answered 404 with. A sorted list is never kept by the page cache. Recorded against PHP in `reference/theme-tags/ordering.list`. Left different: `orderby=none` and an `orderby` array with no allowed key (PHP leaves the database's order, which its plan chooses), and `RAND(n)` (the sequence follows the rows the plan scans), and `/index.php?paged=1`, which PHP serves where HyScribe redirects.

## 2026-12-25: Page links under index.php permalinks

- A classic theme's `paginate_links()`, `the_posts_pagination()` and `paginate_comments_links()` are served on a site whose permalinks start with `/index.php/`, as PHP prints them: past the first page the numbers go through `index.php/` unless the first page's address has it already, the first page of the home is the bare home URL, and the request's query is kept on each link. Recorded against PHP on the home, a category, a search, a date archive and paged comments with `/index.php/%postname%/` and `/index.php/%year%/%monthnum%/%postname%/` (`reference/theme-tags/paging.list`).

## 2026-12-25: Writes of an extension's post types over REST

- The posts of a type an extension registers with `show_in_rest` are created, changed, trashed, deleted and autosaved over REST, and their revisions read, by the controller of posts and pages. Each check follows the type's own `capability_type` and `map_meta_cap`: the goldens recorded from PHP hold an editor with none of the type's capabilities, a user with only those, and an author on their own and others' posts, and are replayed over the whole site with the test extension running.
- Scheduling such a post answers 501, as cron does not publish an extension's types yet and the post would never appear.

## 2026-12-25: Reads of an extension's post types

- The meta an extension registers for its type with `show_in_rest` is shown in `meta` as PHP shows it: in registration order, cast to its type, the default where unset, a list when not single. A request takes its registrations afresh and never a previous request's on the same thread.
- The registration of a post type an extension makes with `show_in_rest` is carried beside the type enum of the posts controller, so its reads follow the controller's code for posts and pages rather than a copy of it. Replayed goldens recorded from PHP with a stand-in plugin cover a visitor and each role.
- A request that would embed the terms of an extension's taxonomy answers 501, as that taxonomy's terms route is not served yet.

## 2026-12-25: The meta box form is withheld from the first hook on

- The editor's `meta-box-loader` save withheld its form from extensions without an `[admin] meta_boxes` grant for the post's type only once the save began, so an `admin_init` callback read it before. The type is now read from the stored post before any hook runs; a form for a post that does not exist reaches no extension. A deliberate difference from PHP, where every plugin reads `$_POST` (ADR 0041, corrected)

## 2026-12-25: The capabilities of an extension's post types hold everywhere

- Loading a user's capabilities registers the post types of the request's extensions itself, so no caller can leave it out. Before, only hs-admin's screens and saves did, and a check made elsewhere (an extension's `auth::can`, its reads and status changes, the front end's private view) read a type with its own capabilities as one with a post's. Recorded against PHP in `reference/own-caps`
- A post in the trash is checked by the status it was trashed from, as `map_meta_cap()` checks it, on the front end and in the login's reads too

## 2026-12-25: Menus in the Customizer's save and preview

- The settings `nav_menu_locations[...]`, `nav_menu[...]` and `nav_menu_item[...]` are saved over the Menus screen's own writes, in the order PHP's nested saves run, and laid over the menus a previewed page prints
- Decided against PHP: `nav_menu_item[N]` set to `false` deletes a menu item only. PHP deletes any post with that ID, whoever asks, so a user who may edit the theme's options could delete a page they may not
- Decided against PHP: a preview on a block theme without a navigation post shows the fallback but does not store it. PHP stores the post it makes of the unsaved menu, which every visitor then sees

## 2026-12-25: hs-admin links to the Customizer

- The links PHP prints are back, now that the screen is served: the Appearance menu's Customize, Header and Background, the command palette's, the toolbar's on the front end, the Themes screen's Customize of the active classic theme, the welcome panel's and the Menus and Widgets screens' Manage with Live Preview. They were left out of hs-admin and, by `reference/admin-look`, of the PHP recordings, whose scripts with a classic theme were run again
- `customize?theme=<active theme>`, which the Themes screen links, opens the Customizer as PHP does; another theme still answers 501, so its Live Preview is not printed. The toolbar's and the Themes screen's links to the Header and Background screens of before the Customizer stay left out, as those screens are not built
- The toolbar's link carries the page's address on the site's own host, where PHP takes the host the request names

## 2026-12-25: The Customizer saves widgets

- `customize_save` stores `sidebars_widgets[...]` and `widget_<class>[<number>]` settings with PHP's encoding: an instance is taken when its `wp_hash()` signature matches, compared in constant time, and only then unserialized, by the bounded parser; the raw instance the block editor sends is taken for the core classes
- Decided against PHP: a raw instance from a user who may not post unfiltered HTML goes through its class's `update()`, so a Custom HTML or Text widget stores no script PHP would let through. An instance that is no array is refused
- The preview lays the same settings over the options for its one request, and gives the frame each registered widget's instance signed and each sidebar's list, as PHP does
- `update-widget` checks its nonce and `edit_theme_options`, runs the class's `update()` over the stored instance and answers the instance signed with its form; a signed instance sent back is checked like a saved one
- `/hs-admin/customize` prints the Widgets panel for a classic theme without the block widgets editor, before core's sections as PHP numbers them. PHP's first view of the panel stores the previewed settings of a class whose option was empty; HyScribe stores nothing on a view
- An Ajax action that no check names is refused now, where it used to be handed on: `update-widget` without the Customizer's parameters reached its handler unchecked. It answers 400 (PHP dies there for a logged in user), and the handler checks the nonce and the capability itself

## 2026-12-25: Selective refresh in the Customizer's preview

- The frame refreshes the custom logo, the custom header and a theme's own partials without reloading, checked against PHP's recorded answers. Decided against PHP: partials render only with a verified nonce and never for another author's changeset, and one request is bounded (100 partials, 200 containers, 4 MiB)
- `header_video`, `external_header_video` and `header_image_data` are previewed, a header image of the media library prints its alternative text, `srcset` and `sizes`, and a header video prints its script and settings, on the site as in the preview

## 2026-12-25: The Customizer's preview

- Core's settings are previewed through the table the save uses, each held to its capability and theme supports and sanitized as PHP's preview shows (`sanitize_option()` for the options, the text decoded again for the frame), so the site title, tagline, homepage settings, colors, header and background, menu locations and Additional CSS reach the page. The values apply from the first query, never to a feed, REST, the page cache or a write, so a previewed `page_on_front` chooses the page asked for
- A page answers with a user's unsaved values for the one request, after PHP's manager: UUID and capability checks with its `wp_die()` pages, the posted `customized` taken only with a verified preview or save nonce, a changeset only for its author, each setting checked for its own capability and theme supports, validated and sanitized by its callbacks, and PHP's rule that a setting with nothing stored previews as its default. The values are laid over `theme_mods_{theme}` and the options an extension owns (never a core or secret one) for the render, so `get_theme_mod()`, `get_option()`, an extension's own `get_option()` and the blocks that read the mods all see them
- Decided against PHP: a visitor naming an existing changeset gets the stored page (the UUID is no secret to show values for), another theme's preview is refused, and `wp_customize=on` alone is not served. A theme that stores a mod during a preview writes the mods as stored, never the previewed ones
- The preview's chrome (the `customize-preview` script and style, the loading style and `_wpCustomizeSettings`) is added to the finished page rather than printed by each of the three head and footer paths, so its script handles differ from PHP's in order and in the media scripts it leaves out

## 2026-12-25: The Customizer opens saved work

- `/hs-admin/customize` shows the media a site stores, Additional CSS with its code editor, and an existing changeset (named by `changeset_uuid`, or the latest unpublished one) with its values previewed and dirty, its status, autosave, lock and schedule, PHP's 403 for a changeset the user may not edit or that is published or trashed, and the edit lock PHP writes when it opens one. Checked against PHP's recorded pages.

## 2026-12-25: The Customizer lists uploaded headers and a theme's own inputs

- The header image control lists the images uploaded for the theme as PHP does (public attachments marked as the theme's custom headers, by ID, with alt text, parent, size and last use). A theme's settings may have ids with brackets (their value is read from inside the stored array), a `sanitize_js_callback` and controls with `input_attrs`, printed as PHP prints them; an attribute name that could break out of its tag answers 501. Checked against PHP's recorded pages.

## 2026-12-25: The Customizer's screen

- `/hs-admin/customize` prints the controls frame: WordPress 7.2's own scripts, styles and templates, `_wpCustomizeSettings` and the panels, sections and controls of core and of the theme's `customize_register` callbacks, matched with PHP's page over a block theme, Twenty Twenty-One in nine variants and a theme's registrations. Requests it cannot print as PHP does answer 501 rather than a different page: another theme to preview, an existing changeset, stored media, uploaded headers, a user with `edit_css` or `install_themes`, and the Menus and Widgets panels, which are left off. The return address follows PHP's rules for `return` and the referer. The frame headers are unchanged, so only a page of the same origin may frame it. No link to the screen is offered yet.

## 2026-12-24: The Customizer's screen refuses as PHP does

- `/hs-admin/customize` answers a user who cannot customize with PHP's 403 and an invalid `changeset_uuid` with its 500, as recorded by `reference/customize/golden.sh`.

## 2026-12-25: The Customizer's save

- `customize_save` was refusing everything past its checks. It now ports `WP_Customize_Manager::save()` for a changeset saved as a draft, pending or an auto-draft, or published, new or gone on from (its data merged over what it held, the settings that did not change left as they were, one that was sent null removed, its `_edit_lock` taken or refreshed): the `customize_changeset` post as PHP writes it (JSON body, user, `date_modified_gmt`, then trashed), each setting's publish through its capability, validate and sanitize (options also through `sanitize_option()`, theme mods under the stylesheet, Additional CSS as `wp_update_custom_css_post()` writes its `custom_css` post, theme mod and first revision, with `update_custom_css_data`), the dismissal of the user's auto-drafts and `setting_validities` in the answer
- A save of an existing published or trashed changeset gets PHP's `changeset_already_published` answer. A published changeset's link follows the site's permalink structure, as PHP's does. A changeset another user holds the lock of within 150 seconds, or that holds autosaves, answers 501, as PHP would autosave or delete them. The late validation PHP repeats is not repeated, as it asks the same filters the same question; the post hooks around the changeset and the manager argument of the `customize_save*` hooks are not given. Everything else (schedules, autosaves, another theme's CSS, dynamic settings) answers 501 before a write. The write oracle gained `reference/writes/actions-customize.php`

## 2026-12-25: Bounds on page links, and pages with a password in list filters

- `paginate_links()`, `paginate_comments_links()`, `the_posts_pagination()` and the page number blocks walk only the numbers that print. A theme's own `total`, `end_size`, `mid_size` and `show_all`, or a block's own middle size, no longer decide how long the host works: at most 100,000 links and 8 MiB in a call
- `wp_list_pages`, `page_css_class` and `page_menu_link_attributes` are handed a page with a password with empty content and excerpt, a deliberate difference from PHP: the list is on every visitor's page, and an extension that attaches to it has no grant to read those texts

## 2026-12-25: Checks in the login, lost password and comment forms

- Extensions can print a field in the login, lost password and comment forms and refuse a submission. `login_form`, `lostpassword_form` and the three parts of the Login/out block's form fire where PHP fires them; `authenticate` callbacks run among core's callbacks at their priorities and can only refuse; `lostpassword_post` and `lostpassword_errors` cross as errors and users; `pre_comment_on_post` lets a callback refuse with `wp_die()` and a status from 400 to 599
- Decided: an extension is never handed the password, a refusal counts neither as a failure nor as trust in the login limits, and a callback that faults lets the request go on, so a broken extension cannot lock the administrator out; the server turns a check off with `hyscribe plugin grants <id> --refuse hooks.sensitive:<hook>`, which a manifest cannot make impossible by requiring the hook. The login screens give extensions the posted fields without `pwd`, `log` and the other secrets, under any name

## 2026-12-25: RSS and Navigation Menu widgets, REST hooks, nested shortcodes

- The RSS widget and the Navigation Menu widget print as PHP's `widget()` does, with `rss_widget_feed_link` and `widget_nav_menu_args` for extensions. The RSS widget shares the RSS block's feed cache and outbound fetch; the Navigation Menu widget shares `wp_nav_menu()`'s renderer and its rules for draft, private and deleted items.
- REST requests fire `wp_loaded` and `rest_api_init` and the `parse_request` callbacks below priority 10 for extensions that hook them, in PHP's order.
- `do_shortcode()` inside an extension's own shortcode callback runs through the host (`format::do_shortcode`, a by-name `context.get`, no WIT change): the callee runs in a further instance of the extension, at most three levels deep, so one component is never entered twice. Guest memory is not shared between those instances.

## 2026-12-25: Checks tightened after a security review

- The Plugins and Themes screens' deletions (`EXTENSION_BROWSER_INSTALL`) check their capability and nonce themselves. Before, a request that was also the Screen Options form, or one from a user with `edit_theme_options` and no `switch_themes`, reached the deletion past other checks; the password was still asked, but the user's own was enough. No release had it
- The Themes screen takes its action from the address alone, as its nonce check does: a body naming `activate` under another action in the address skipped the nonce
- A meta key with a backslash or a control character is refused in `meta_input`, in every meta call and in the manifest, as a write strips the slashes after the check
- `uploads::sideload` never uses the acting user's `unfiltered_html` or `unfiltered_upload`, and in a request needs that user's `upload_files` or the approved `uploads.handle:visitors`
- `preprocess_comment` keeps the commenter's address through the answer of an extension without `[comments] client`

## 2026-12-25: A theme's comment callbacks

- `wp_list_comments()` with a `callback` or `end-callback` of the theme's is served. The theme gives the callback's number in the arguments, and the host runs it per comment in the theme's own instance, bounded by the extension's request time, with a comment that holds only what the comment tags show, PHP's parsed arguments and the depth. The comment is the current one for the comment tags during the call and the previous one is put back after; a fault falls back to core's markup for the rest of the list. Recorded against PHP in `reference/comment-callback` and checked on MariaDB and MySQL.

## 2026-12-24: A theme's Customizer registrations

- ADR 0037 sets out the Customizer's port in stages (registration, the screen for core's sections, the Menus and Widgets panels with a theme's own controls) and the rules for its preview: values previewed for one user's request never reach another visitor or a cache. PHP's `get_theme_mod()` never reads a setting's registered default (only its own argument), so the registry serves the Customizer's screen, preview and saves, not the front end
- The registry is built: `customize_register` can be fired, a theme's `customize::add` and `remove` calls are kept as PHP's manager keeps them, and a setting answers its type, capability, transport and default, its `sanitize()` and its `validate()` with its callback among the extensions' filters at priority 10. The test theme registers every kind and the tests check the order, replacement, removal, priorities and a callback that fails

## 2026-12-25: Template tags and reads for classic themes

- A classic theme can read the post next to another (`get_adjacent_post`, `get_previous_post`, `get_next_post`, and the `$excluded_terms` of the post links and the post navigation, a list of at most 100 IDs bound in the query), a post's terms (`get_the_category`, `wp_get_object_terms`, `wp_get_post_terms`, `wp_get_post_categories`), `get_the_content` with its arguments, `get_post_field` of `post_author` and an excerpt that asks for no password, `wp_link_pages` with every argument, `get_trackback_url`, `wp_attachment_is_image`, the links to the images beside an attachment and `get_post_gallery`. Each goes through the rule of which post a visitor sees, and a post that asks for a password hands the theme no content or excerpt. `get_the_post_thumbnail_url` runs the `wp_get_attachment_image_src` and `post_thumbnail_url` filters, the post handed as its ID.
- `get_the_category` also carries the compatibility aliases of `_make_cat_compat()` (`cat_ID`, `cat_name`, `category_count`, `category_description`, `category_nicename`, `category_parent`) that many classic themes read. A theme that has a template for the attachment page (Twenty Twenty-One's `image.php`) has `prepend_attachment()` off `the_content`, as the template loader does, and a gallery counts `gallery-N` over the whole page.
- Recorded in `reference/theme-tags` for Hello Elementor and Twenty Twenty-One over PHP 7.2, the adjacent image links on the attachment pages of a post with three images and the gallery shortcode and block of that post included (`media.sql`, `media.list`).
- A classic theme's tags that take a `$post` answered for the global post only or not at all. They now answer for a post named by ID too, as a visitor sees it: a post of a public type that is published (an attachment by its parent's status) or one the viewer may read; any other answers as no post, so the draft, private, protected or foreign-type post a plugin or theme names is never shown more than PHP's own page would show that viewer. One resolution serves every tag, and the date tags share one function for the stamps and default formats.
- Served: `get_the_title`, `get_permalink`, `get_the_permalink`, `get_the_date`, `get_the_time`, `get_the_modified_date`, `get_the_modified_time`, `the_time`, `the_modified_date`, `the_modified_time`, `the_ID`, `has_post_thumbnail`, `get_post_thumbnail_id`, `get_the_post_thumbnail`, `get_the_post_thumbnail_url`, `get_the_post_thumbnail_caption`, `get_post_class`, `pings_open`, `has_excerpt`, `is_sticky`, `get_post_mime_type`, `get_post_format`, `get_page_template_slug`, `previous_post_link`, `next_post_link`, `get_previous_post_link` and `get_next_post_link`, recorded against PHP in `reference/theme-tags/golden.sh` for both themes over post 1, an attachment and a post that is not there.
- `wp_get_theme()` answers for an installed classic theme from its `style.css`, and for any theme adds `Author`, `AuthorURI`, `ThemeURI` and `Description`, each sanitized as `WP_Theme::get()` does; no path of the theme is given. `get_pagenum_link()` with `$escape` false and the filter before the escaping, `term_description( $id )`, and `get_the_date()` with an empty format answer as PHP does. `wp_kses_allowed_html()` answers for each context and `number_format_i18n()` takes a float. `is_multi_author()` answers from PHP's transient while it stands, else from the published posts' authors. `current_theme_supports( 'block-templates' )` under a classic theme is true when it added the feature or has a `theme.json`, and the arguments of `custom-header` answer from the support merged with the defaults core adds.
- `get_header_image()`, `has_header_image()`, `header_image()`, `get_header_image_tag()`, `the_header_image_tag()`, `get_custom_header()`, `has_custom_header()`, `get_header_textcolor()`, `header_textcolor()`, `display_header_text()`, the header video URL tags, `is_header_video_active()` and `the_custom_header_markup()` answer a classic theme's template as PHP does, from its own mods and declared `custom-header` support merged with the defaults core adds (the first value of an argument wins). A theme cannot register default headers here, so a random header of them is empty; the Customizer is not served. A random header of the uploaded images, a media library image, a default image with a directory pattern and a video shown with its script answer `invalid`.
- `wp_login_url()`, `wp_registration_url()`, `wp_logout_url()`, `wp_loginout()`, `wp_register()` and `is_user_logged_in()` answer a classic theme's template, with the filters `login_url`, `register_url`, `logout_url`, `loginout` and `register`. The logout link carries the logged in viewer's own `log-out` nonce, from the code the comment form's "Log out?" link uses; a visitor is given none, so `wp_logout_url()` is refused for one. A page that shows it is a logged in viewer's, which is never kept in the page cache.
- `get_avatar()` of a user ID answers a classic theme's template as PHP does, through the code the Avatar block uses and the avatar filters of the extensions: `size`, `alt`, and the `class` and `extra_attr` arguments. An address, a comment, a default, a list of classes and the arguments that set `loading`, `fetchpriority` or `decoding` are refused.
- `wp_get_archives()` takes every argument of PHP's (`type`, `limit`, `format`, `before`, `after`, `show_post_count`, `order`, `echo`, the date vars, `post_type=post`) from the same archive code the Archives block uses, with the `wp_get_archives_args` and `get_archives_link` filters; `get_categories()` answers as PHP does with its `WP_Term` objects and the `cat_ID` aliases, for `fields` of all, `ids` and `names`, `exclude`, `search`, `child_of` and `parent`, with the `get_categories_taxonomy` filter. Another post type, `type=link` and the filters that add SQL are refused.
- `wp_list_pages()` and `wp_page_menu()` answer as PHP does for a classic theme, from one `Walker_Page` that the pages widget shares: depth, dates, link text, `item_spacing`, the exclusions and the filters `wp_list_pages_excludes`, `wp_list_pages`, `page_css_class`, `page_menu_link_attributes`, `wp_page_menu_args` and `wp_page_menu`.
- `wp_nav_menu()` with no menu prints `wp_page_menu()` from its own arguments, as `fallback_cb` does by default. Another callback name, `child_of`, `authors`, a walker and the arguments that pick other pages are refused.
- `get_comment_pages_count()`, the previous and next comments links with their attribute filters, `paginate_comments_links()`, the comments navigation and pagination, `comments_popup_link()` and `comments_number()` answer as PHP does, over the comments `comments_template()` set up; `paginate_links()` takes its own base, format, total and current page.
- `comment_form()` takes every argument PHP does (the fields, notes, buttons, ids and the rest), not only the title ones; given fields keep the cookies consent as in PHP.
- `comments_template()` on a post whose password was not given sets up no comments, so none are handed to a theme that does not check, where PHP hands them out. This is deliberate.
- The tags of the lists that have a core function in HyScribe already use it: the date archive links, the pagination links, the term description filters of the term description block, the authors' links and the privacy policy page. `paginate_links()` serves its `type` and, as the comment pagination tags above describe, its own `base`, `format`, `total` and `current`.
- A draft page a visitor asks for is the queried object PHP counts and titles (`found_posts`, `single_post_title()`) though it shows a 404; the host does not hand a template its title.
- The text helpers read no page, so an extension's `context.get` takes them too, with no grant.

## 2026-12-24: Extensions that extend extensions

- Checked against what the host does: hooks already cross between extensions as text, numbers and JSON, each callee under its own grants, time and memory, never entered twice (so a loop ends at its first repeat), with its faults reported under its own slug. A parent's port applies a filter named after each component (a form tag, a widget's controls and render) and an add-on's port answers it, which covers the shapes of Contact Form 7, Elementor and Divi add-ons without a new call
- [ADR 0035](docs/adr/0035-extensions-extending-extensions.md) records this and the limits (no callables, discovery at request time, two add-ons answering one name). The test extension and a second small extension (`guest/addon`) show a tag and a widget in `an_add_on_extends_its_parent_through_hooks`. The SDK and its WIT are unchanged

## 2026-12-24: Eight page differences of classic themes and extensions

- Checked against PHP 7.2, each of eight differed and each is built. `wp_list_comments()` with `short_ping` prints a pingback or trackback as PHP's short entry (`Pingback:` and the author's link); a classic theme's `$content_width` narrows the `medium_large` and `large` sizes; a classic theme's custom background prints its `<style id="custom-background-css">` element in the head from the theme's mods and defaults (a theme's own `wp-head-callback` is not run); the password form of a protected post has the block theme's button classes only where `wp_is_block_theme()` is true; an extension's style registered with no source prints only its inline style, with no link; an image an extension makes with `attachments::image` inside a `the_content` callback gets its loading attributes from the filter's own pass, so the first images of a page are not lazy; and a REST route that answers `null` (or a 204) sends an empty body, with no JSONP wrapper.
- An embed URL in a generated excerpt is recorded against PHP in `reference/feed/excerpt-golden.php` (a URL on a line of its own, and an embed block) and answers as PHP does.
- A comment form printed by a classic theme's loop reads the loop's post as the global post (its cancel link hides unless the reply is to a comment of that post), a custom background's image takes the request's scheme as `set_url_scheme()` gives it (any scheme replaced, `//` URLs gain one), a size a theme or an extension added is narrowed to the content width for the media library's `wp_prepare_attachment_for_js()` sizes, and a REST answer of 204 sends no body and no content type even where the route gave data.
- Recorded in `reference/theme-tags` (a pingback, a trackback, a protected post and a photo of 1500 by 1000 pixels), `reference/classic-head` (the custom background in four states), `reference/plugins` (the style with no source and an image in a shortcode) and `reference/rest/extension.list`.

## 2026-12-25: Template tag filters, `init` and term queries for extensions

- Checked against PHP 7.2 through the test extension: `robots_txt`, `login_head`, `login_footer`, `wp_body_open` and `wp_footer` were already served and only lacked comparisons; `wp_nav_menu_objects` and the roles an extension may assign (`roles::editable()`) needed no change. `excerpt_length`, `excerpt_more`, `the_content_more_link`, `get_calendar` and the archive title's prefix and title filters were never applied, `init` never fired, and `get_terms()` refused `search`, `slug`, `name` and `child_of`.
- The filters are applied where PHP applies them, with the callbacks WordPress adds as it renders (the post excerpt block's, the latest posts block's, the REST API's `excerpt_length`, the embed's `excerpt_more`, the query title block's empty prefix) run after an extension's of the same priority. `init` fires once at the end of `after_setup_theme` on every kind of request and before each cron event, and costs nothing where no extension hooks it; it is not the `init` export that registers an extension's types. `search` is a string of at most 200 bytes ("0" and "" are none), `slug` and `name` a string or at most 100, `child_of` an ID, all bound as values; `get_term_children()` is a new read in PHP's order that cuts a loop of parents. `rss_widget_feed_link` waits for the RSS widget.
- `reference/plugins/values-golden.sh` records a `template` state (a post with a more mark, the archives' titles, a calendar page, the REST excerpts) and the login screens; the lifecycle, reads and `extension.list` goldens gained `init`, the new term arguments and `basics/hooks`.

## 2026-12-25: More core hooks for extensions

- The test extension's `traced-more` state notes what the filters of lists, widgets, embeds, resource hints, Additional CSS, theme JSON, attachments and authors are handed, as `<!--ext-hk:...-->` comments, and `reference/plugins/trace-golden.sh` records them from WordPress 7.2 (the front page as the posts' page and as a static page, a post with the blocks, the search page and the registration screen); `reference/themes/switch-hooks-golden.sh` records the arguments of `switch_theme` and `after_switch_theme`. Compared with them, HyScribe's calls were fixed where they differed: `embed_defaults` is asked twice for an `[embed]`, `wp_get_attachment_metadata` is heard for the image size lookup and the template's own content pass, the Categories widget's arguments carry booleans, `wp_theme_json_data_theme` is applied twice and both theme JSON filters again for each request, and what `login_enqueue_scripts` prints goes into the login head. The order of notes among hooks is not compared, as the theme JSON resolves when the request is loaded.
- `wp_list_categories` (the categories block and the Categories widget), `widget_tag_cloud_args`, `widget_custom_html_content`, `embed_defaults`, `wp_get_attachment_metadata`, `get_the_author_{$field}` (the author blocks), `wp_resource_hints`, `wp_get_custom_css`, `wp_theme_json_data_theme` and `wp_theme_json_data_user`, `current_theme_supports-{$feature}`, `switch_theme`, `after_switch_theme` and `frontpage_template` now reach the extensions that attach to them, with PHP's names and argument order. A widget crosses as its `id_base` and number, a theme as its stylesheet and name, and theme JSON as its decoded array.
- The site's Additional CSS (the `custom_css` post of the active theme) is printed in `wp_head` as `wp_custom_css_cb()` prints it; it was left out, and a write that needs the post's ID refused. The ID is now kept in the theme's mods as PHP keeps it.
- `login_enqueue_scripts` and `register_form` (the login and registration screens) and `script_loader_tag` (which sees core's scripts on hs-admin's screens) are sensitive hooks: a grant of their own, approved apart.
- `get_archives_link`, `get_comment_date`, `get_comment_time` and `attachment_link` now reach the extensions that attach to them, where PHP applies them and with its arguments: the archives block's list and dropdown, the comment date block (`human-diff`'s Unix time and the `datetime` attribute too), the legacy comments template, and every link `get_attachment_link()` builds. A comment crosses as its ID. They are ordinary hooks: they change what a page prints, never a check.
- `wp_print_footer_scripts` fires where `wp_footer()` runs it, core's scripts at priority 10 among the extensions' callbacks, in block themes and classic ones. `emoji_svg_url` and `script_loader_tag` (the extensions' own scripts on the front end and every script of hs-admin's screens, never the login screens') are applied as `print_emoji_detection_script()` and `WP_Scripts::do_item()` apply them.
- The archives block's list of posts marks the post of the loop it is in, as `get_the_ID()` does, where it marked the page's queried post.
- Checked against PHP 7.2 with the plugin the test extension stands in for in its `traced` states (`reference/plugins/trace-golden.sh`).

## 2026-12-24: Posts of other types for extensions

- Duplication plugins insert a copy of a post, a page or another extension's type. [ADR 0036](docs/adr/0036-posts-of-other-types.md) names each type in `[capabilities] other_posts`, approved per type, and runs the write only for a signed in person in a request, with the checks their own screens make; reading the source follows `edit_post`. Checked against PHP's duplicate action for each role.

## 2026-12-25: Admin screens of an extension's post types

- The checks of `edit.php`, `post.php` and the write layer knew core's types only. They now take the type's own capabilities as `map_meta_cap()` resolves them, on the server, in one place for reads and writes; a type with `show_ui` false, or one no active extension registers, answers as PHP answers an unknown type and its posts are not touched.
- Trash, Restore, Delete, Empty Trash, bulk actions, Quick Edit and Bulk Edit of such posts write what PHP writes (recorded with the write oracle through the stand-in plugin: the `admin-own-*` actions), including the revision a trash leaves for a type that supports them and the removal of the type's own taxonomy terms on delete. A Quick Edit honours `show_in_quick_edit` and the capability that assigns each taxonomy's terms.
- A page below a post type's menu (`edit.php?post_type=<name>`) is registered by an extension that registered the type, is reached with the type as `typenow`, marks its menu item current, prints no admin prefetch links, and a page not registered under its parent answers 404 as 7.2 does.
- The edit screens of such types (`post-new` and `post?action=edit`) are not built.

## 2026-12-24: Meta boxes and help tabs for extensions

- SDK 0.10 gains `add-meta-box`, `remove-meta-box`, `add-help-tab` and `set-help-sidebar`, with `[admin] meta_boxes` naming the post types (ADR 0041). The editor prints the boxes as `do_meta_boxes()` orders them and saves them through `meta-box-loader`; the classic editor is not served and the block editor applies no hidden boxes, as in PHP.

## 2026-12-24: Extension admin pages named like files, per user capabilities and the editor filters

- A page slug may hold `.` (not `..` or `/`, nor a core menu's file): the hook leaves `.php` out as `get_plugin_page_hookname()` does and the menu links the page and its subpages through `admin.php?page=`, where the old test for a core file mistook it for one.
- A page's capability may name several, joined by `|`, so a menu that depends on the user is one registration; `respond` is allowed on a page's `load-` action, with `nosniff` on the answer.
- `use_block_editor_for_post_type`, `use_block_editor_for_post` and `replace_editor` are applied before the block editor is chosen; HyScribe has no classic editor, so those answers leave the screen 501, and Quick Draft wraps its text in a paragraph block only when the first filter allows it.

## 2026-12-25: Updating and deleting plugins and themes from the browser

- A new capability of HyScribe's own, `update_extensions`, maps to the administrator role while `EXTENSION_BROWSER_INSTALL=on` (`update_plugins` stays unmapped, so core's update screens do not appear). An offered update shows "update now" in the Plugins row, on a page that asks for the password and then runs the command's own `update` for that id: signature and key list as at an install, no downgrade, an update that would stop a running plugin for a new required permission refused, other new permissions pending (ADR 0032). The service settles the extension's database account after the update with the command's own functions, now shared in `hyscribe_ext::installed`.
- `delete_themes` maps the same way. Themes shows Delete for an installed theme, `themes.php?action=delete` asks for the password, and the active theme and its parent are never deleted (the options are read again before the removal, as `active_plugins` now is before a plugin deletion).
- `delete_plugins` maps to the administrator role only while `EXTENSION_BROWSER_INSTALL=on`, as `install_plugins` does. The Plugins screen then prints Delete (row and bulk action), PHP's own `bulk-plugins` nonce guards it, and the confirmation page also asks for the password, checked within the login limits and only from a POST.
- Only installed, inactive extensions are deleted, through the command's own removal after the extension's `uninstall`.

## 2026-12-24: `hyscribe search-replace`

- The command is the operator's way to move a site to a new address, which no extension may do (ADR 0025): it walks fixed statements, one pair per searched column of the core tables, with bound values, so no table or column name is ever built from input. Tables of plugins are refused for that reason. `posts.guid` is searched only with `--include-guid`.
- Without `--apply` it runs the same code inside a transaction it rolls back, so the counts of a dry run are what an apply would change. With it, each batch of 500 rows is its own transaction. It refuses shadow mode and flushes the object cache and the page cache's stamp afterwards.
- `hyscribe_phpser::Replacer` is the rewriter: strings of arrays and objects (never keys) are replaced, serialized strings nested up to eight deep are unpacked and packed again, a `Serializable` payload or a value that does not decode is skipped. The JSON escaped address is replaced beside the plain one. WP-CLI itself is not in the oracle's image, so `reference/search-replace/golden.php` runs WP-CLI's algorithm (`str_replace()` over an unserialized value, serialized again) with PHP's own functions, 72 cases; WP-CLI would also replace in a value that does not decode, which this command leaves alone.

## 2026-12-24: Searches in the page cache, and BMP sizes

- A visitor's search (`?s=` alone, up to 200 bytes, or `/search/<term>/`) is kept in a share of the page cache of its own, 5 percent of its size and entries, for the first page of results only and only once it was asked twice within a minute; the table of first asks is bounded at 4096 keys, and a shared CDN is never told to keep a search. Every private-page and purge rule applies as to other pages. Measured over the default install's oracle site in a release build: a search costs 3912 us rendered and 40 us from the cache (a cached page 29 us), and 3000 different searches asked twice leave 150 entries (13.5 MB of a 256 MB cache) and an empty first-ask table. ADR 0027 carries the amendment
- BMP uploads get their sizes: a decoder and an encoder of our own in `hyscribe-image` (no new dependency, a fuzz target `image_bmp`), checked against ImageMagick's pixels and PHP's files over 20 BMPs of every form it reads (1, 4, 8, 16, 24 and 32 bit, masks, RLE4 and RLE8, top-down, OS/2). As PHP does, a version 4 or 5 file gets BMP sizes and any other JPEG sizes. AVIF and HEIC are still kept without sizes; edits of a BMP still answer 501

## 2026-12-25: Block assets and block hooks for extensions

- The files an extension theme's `add_editor_style()` names, with the theme's `editor-styles` support, are the block editor's theme styles as `get_block_editor_theme_styles()` gives them, the theme's before its parent's (`reference/editor-style/golden.sh`).
- An extension may load scripts and styles of another site over https from the hosts of `[assets] remote_hosts` (hs-admin: `remote_admin_hosts`, an item of its own), each an unchecked item the administrator approves, with the URL read as a redirect location is and an unapproved one refused at the call (ADR 0040).
- A block type from an extension's `block.json` registers its `file:` styles, scripts and modules under the handles PHP generates and enqueues them where the block renders, dropping them when the block prints nothing; small block styles are inlined up to 40000 bytes, smallest first. A script's `.asset.php` is code and is not read, so a file has no dependencies of its own.
- `wp_print_styles( $handles )` prints an extension's styles where a template calls it, once each, as PHP does (`reference/inline-styles/print-golden.php`).
- `enqueue_block_assets` runs after the block library's styles on every front end page view and `pre_render_block` runs for each block with its parent, both recorded against PHP over six block theme pages.

## 2026-12-25: Extension reads, query variables and styles

- The extension query served 14 more variables (the post, parent, author, name, mime type, category and tag lists, and a `tax_query` of term IDs), each list bounded at 256 and every value bound; one that would change the answer in a way not ported is refused as before. Clauses that only leave terms out keep the query `is_home`, as in WordPress, so sticky posts still lead.
- `HTTP_ACCEPT` and `HTTP_ACCEPT_LANGUAGE` are request client values: granted with `[request] client`, and an answer that read one is not shared between visitors by the page cache. `esc_url_raw()`, `is_admin_bar_showing()`, `content_width`, `get_registered_nav_menus()` and `get_post_field()` of the four post dates were added, recorded against PHP; styles enqueued before the page begins are queued as it does. The Content Security Policy HyScribe sends (`frame-ancestors 'self'`) is unchanged.
- The extension query also serves `p`, `s` (with a `post_type` named) and `date_query` (clauses of single numbers by `=`), as PHP answers them, and counts at most eight term clauses. `get_post_types()`, `get_post_type_object()` and a public user's `user_registered` are served, and an extension's own block reads the global post and loop inside a query loop. 
- An extension's `WP_Query` runs under the time limit of an extension's statement, cut to what is left of the call's time: a query the server or the watchdog stops answers an error, never an empty list, and its connection goes back to the pool; the terms of all clauses are at most 256 together. `add_post_type_support()` and `remove_post_type_support()` are served in SDK 0.10 for an extension's own types in `init`, compared with PHP in `reference/post-type-support`.

## 2026-12-24: Host patterns, redirect hosts and comment filters for extensions

- `[http] hosts` accepts `*.` and a domain of two labels or more (one label deep, never a public suffix or a known shared hosting domain), `[http] redirect_hosts` names the hosts an extension may send a visitor to (https only, no user information, port, address or control character, each its own item the administrator approves), and `pre_comment_approved` reaches extensions as a sensitive hook, with the commenter's IP address given to it and `preprocess_comment` only under `[comments] client`. Each is an item of ADR 0032, described in ADR 0034. `reference/rest` and the other goldens are unchanged; the comment filter follows `wp_allow_comment()`'s end as PHP orders it.
- SDK 0.10 is the world these keys need; earlier packages keep loading and the refusal names the versions. It adds `comments::set_status` (a signed in user who may edit that comment, with `transition_comment_status`), `uploads::sideload` (the upload path of an extension's bytes, with the sideload prefilter), `uploads::put_file` and `uploads::delete_file` (`[uploads] write`, types css, js, json, txt, csv and map, each an item, js unchecked while pending; 4 MiB a file, 256 files and 32 MiB in all; served with their own type and nosniff) and `upload_mimes` and `wp_check_filetype_and_ext` as filters that narrow an upload (one type may be added, `epub`; SVG is not). The recordings against PHP (`reference/upload-mimes`, `reference/pre-comment-approved`, the redirect maps of `reference/front-routes`) note where the host stores or lets through less than PHP does.

## 2026-12-24: Media trash, featured images and attachment references over REST

- Checked against PHP 7.2 for a visitor and each role, the list was mostly built: a post's `featured_media`, a media update's `post`, the categories' and tags' creation (inline from the editor and in batches) and the trash-off refusals answered as PHP does. What answered 501 was a media delete without `force` with `MEDIA_TRASH` on, `featured_media` on a media update, a negative `post` on a media update, and deleting an attachment that a theme mod or the Site Logo names.
- With `MEDIA_TRASH` on a delete without `force` trashes the attachment through `wp_trash_post()` and an already trashed one answers 410; restoring is the status update, which already matched. PHP ignores `featured_media` on an attachment (its schema has none) and keeps no negative parent. `_delete_attachment_theme_mod()` is ported for the logo, the header and background images and the Site Logo option (PHP leaves the site icon), with `_wp_delete_edit_root_attachment_id()`; a random header image, a URL `esc_url_raw()` changes and the theme's last mod being the logo while a Site Logo is stored stay 501.
- `reference/rest/media-trash.list` records PHP started with `MEDIA_TRASH` defined (`HYSCRIBE_PHP_EXTRA`, as core defines the constant before the must-use plugins load), `media-writes.list` and `term-writes.list` gained the featured image, parent and batch requests, and `reference/writes/actions-media-rest.php` the rows each delete and update leaves. The write oracle's masks now cover a theme mod's upload URL and the comment IDs of a trashed post's `_wp_trash_meta_comments_status`.

## 2026-12-24: Mail hooks for extensions

- Every mailer was made with no hooks, so an extension granted the mail hooks was never called. `hyscribe_mail::ExtHooks` now runs them over the extension hook registry for the mail core sends (comment notices, the notices of a user's or the site's change, personal data notices) and for an extension's own `mail::send`, from a request, an action or a cron event: `wp_mail`, `pre_wp_mail`, `wp_mail_from`, `wp_mail_from_name`, `wp_mail_content_type`, `wp_mail_charset`, `wp_mail_succeeded` and `wp_mail_failed`, in PHP's order (core's own call of `wp_mail_content_type` first) with its arguments and shapes (`reference/mail/hooks-golden.sh`).
- Only an extension with the hook's sensitive grant approved is called. A message that carries a key or a link (password reset, set-password link, email and admin email confirmation, personal data export) fires only the four sender filters. An answer of the `wp_mail` filter is read back strictly (a shape or size that does not fit leaves the message as it was) and goes through the mailer's checks again; attachments and embeds a filter adds are dropped. A callback that faults leaves the message as it was and sent. A message mailed from a mail hook's callback fires no hooks, so it cannot loop.
- `phpmailer_init` is not offered: its argument is PHPMailer's object. `pre_wp_mail` replaces the transport.

## 2026-12-24: The classic image editor saves, scales and crops

- Saving an edit (`do=save`), scaling (`do=scale`) and `crop-image` no longer answer 501 after their checks. A save applies the history of turns, flips and crops to the full-size file, writes it as `<name>-e<time><rand>.<ext>` (the suffix goes up while the name is taken), makes the sizes of the target (`all`, `nothumb`, `full` or `thumbnail`) named after the new file, keeps the old files under `_wp_attachment_backup_sizes` (`full-orig`, `<size>-orig`, then `<tag>-<suffix>`) and answers PHP's JSON (`fw`, `fh`, `thumbnail`, `msg`; a scale also answers the panel)
- The editor's thumbnail settings (`image_edit_thumbnails_separately`) print as PHP prints them, and the thumbnail target keeps the full-size file out of the answer as PHP does
- `crop-image` crops to `cropped-<name>` beside the original, attaches it (the parent's title or the file name, the context, the parent) and makes its sizes; the site icon's context adds the `site_icon-<size>` sizes, answers the attachment with them and keeps no second copy where the attachment is a site icon already
- Checked against PHP: 18 write cases (`reference/writes/actions-image-editor.php`) whose rows, JSON answers and files left in the uploads folder are recorded; the new files' names and the backups' suffixes are masked as `-e%suffix%` and `%suffix%`. Pixels are compared by size and type, as the other image goldens do
- The `history` parameter is read as `json_decode()` reads it (an object or text that is no JSON is no history) and bounded: 64 KiB and 32 passes over the image once neighbouring turns and flips are combined; a longer history answers 501. `fuzz/fuzz_targets/image_history.rs` covers the parser
- The size a crop is scaled to comes from the request, so it is held to the image limits (`IMAGE_MAX_*`) before anything is allocated; one over them answers that the image could not be processed, and a selection beside the image, with a size asked for, makes the blank canvas Imagick makes (black for a JPEG, transparent for a PNG; a palette PNG, another kind of image and a selection with no size asked for answer 501). A save that stops partway takes back the sizes it wrote. A file kept in the uploads folder itself, on a site with no month folders, is cropped beside it
- Files stay inside the uploads folder on a folder and a bucket, a deleted attachment's edit files go with it through its backup sizes, and `IMAGE_EDIT_OVERWRITE` (which PHP reads as a constant) is not built: the default, a new file for each save, is the only behaviour

## 2026-12-24: Logging in again from the session expired dialog

- The dialog hs-admin opens when a session ends (an iframe of `/hs-login?interim-login=1`) posted its form to a login that answered 501. It now logs in through the ordinary form's path, with its limits, its session, its cookies and the address from `TRUSTED_PROXIES`, and answers with the page PHP gives (body class `interim-login-success`, "You have logged in successfully.", the customizer's message to its parent window with `customize-login`) in place of a redirect. A user already logged in gets the same page, a login that fails or is turned back gets the form again, and `redirect_to` is ignored as PHP ignores it.
- A login screen opened with `wp_lang` sets the `wp_lang` cookie as `wp-login.php` does (the cleaned text, `HttpOnly` and `SameSite=Lax`, deleted for an empty or array value).
- `reference/login/golden.sh` records the dialog's pages and headers from PHP for visitors, a user already logged in and each success, refusal and parameter (`login.tsv`, `login-headers.tsv`); it now writes sessions, so it starts from a fresh `db.sh up`.

## 2026-12-24: Page links under every permalink structure

- The query pagination block's numbers printed the first page's link with a slash a structure without one leaves out (`/search/a/` for `/search/a`), and under `/index.php/` permalinks left `index.php/` out of the links to later pages, where PHP's `paginate_links()` puts it in. Both now follow PHP, in a folder too. The block's previous and next links, the breadcrumbs block's first page link and a classic theme's `previous_posts_link()` and `next_posts_link()` share one `get_pagenum_link()`, so they answer under `/index.php/` permalinks as well (the classic page numbers still answer 501 there).
- `reference/pagination-links/golden.sh` records the page links PHP prints over the Theme Test Data under four permalink structures, a category and tag base and a site in a folder: home, category, tag, author, date and search pages, the canonical link and a page whose query pages itself by `query-7-page`.

## 2026-12-24: Comments for a logged in user

- The comment form and the comment edit links were already served to a logged in user (the form since 0.2.2, the block's Edit link since 0.2.4); `docs/operators/not-supported.md` was out of date. `reference/comment-form/pages-golden.sh` now records whole single pages with open comments as a visitor and each role logged in, 120 pages over Twenty Twenty-Five and Ipsum with comments of users, replies three deep, held comments of users and of a visitor, a legacy comments block, registration required, paging, unthreaded and reversed lists, with the toolbar on.
- Four differences came out of it and are fixed. A logged in user's own held comments (by user ID, whatever the commenter cookies say) are listed, as `include_unapproved` does for them. A reply link is a link to log in only for a visitor where registration is required, not for a logged in user. The legacy comments block's list gets each comment's Edit link for a user who may edit it, and enqueues the buttons' styles as PHP does. The odd and even classes of comments count on across the request's lists of comments, as the globals of `get_comment_class()` do: a legacy list starts its counts over, as `wp_list_comments()` does, and the comment template block carries on from the list before it.
- A test checks that the pages of a logged in user, with their form, nonces and held comments, never enter the page cache or reach a shared cache, and that a visitor and another user asking after are shown their own.

## 2026-12-24: Options stored with autoload off

- A core option stored with autoload off, no or auto-off (by an import tool, a plugin or SQL) read as empty on the front end, so a static front page showed the latest posts. The statement that loads the autoloaded options now also takes the rows named by `READ_WHEN_OFF` and the `widget_` and `theme_mods_` prefixes: no further query on a page view, the same cache and invalidation as before, and no unrelated off row in memory (with 20,000 such rows the statement reads 296 rows against 117 and answers the same 117). Options read under a name made at run time (`{taxonomy}_children`) are read by name when not loaded.
- `reference/pages/golden.sh autoload-off` records PHP's pages over such rows; writes keep the flag of an off or no row as `update_option()` does, and a test checks it.

## 2026-12-25: v0.2.10

- Security release: v0.2.9 with the fix below and nothing else. Releases since v0.2.0 are affected where an active plugin registers REST routes, as HyScribe Contact Forms does

## 2026-12-25: A request to a plugin's REST route frees its site

- Security fix: each request to a REST route a plugin registered left the site's copy made for it in memory, as what the plugin's capability checks kept held the site that holds them. Memory grew with every such request, a visitor's too, until the service was restarted. The checks now refer to the site without holding it, and the `shutdown` callbacks keep it until they are done. A test counts what a request leaves behind

## 2026-12-25: v0.2.9

- The plugin API and admin release, with HyScribe SDK 0.9 (the first release to ship it): each permission of a plugin is approved or refused apart on its Permissions screen or with `hyscribe plugin grants` (ADR 0032), and a plugin runs with the approved items only. A plugin approved by an earlier release is read once as every item approved; an update keeps the decisions and turns the items it adds pending
- Extensions register and serve post types, taxonomies, roles, pages and terms, write users, comments and posts under grants, add block templates, template parts, page templates, widgets, rewrite endpoints and tags, list and term screens, dashboard widgets and admin bar items, change the main query through typed clauses (ADR 0033), set cookies and send headers, hold database transactions, declare indexes on core tables (ADR 0003 amended), keep, send and serve files, send mail from cron, edit images, and use their own nonces, signed tokens and WooCommerce's REST API keys
- Site owners get Appearance > Menus and the classic Widgets screen with their saves, Export's download, personal data requests carried out, image editing in the block editor and the classic editor's panel, the password form of a protected post, the users sitemap where author archives are on, HTML and script uploads where unfiltered HTML is allowed, theme packages installed from the command line, and the weekly Site Health check as a scheduled job
- Security fix: an active extension could read a password typed into an hs-admin form (the one asked again before a permission is approved, or a user's new password) or sent as a form to core's REST routes. Those fields no longer reach any extension
- Security fix: posted texts (names, text fields, redirect addresses) are sanitized in one pass, in time that grows with their length only
- Security fix: the HTML processor steps over ignored markup in a loop, however much of it a post holds
- Security fixes: an extension granted user meta or a user option could write a user's roles by another spelling of the key, which the database takes for the same; protected names are now matched as the database compares them. A crop scaled to a size of another shape is held to the image limits between its two passes
- For plugin authors: `sanitize_option_{option}` of an option that is not the extension's own, `user_registration_email`, `random_password` and `user_request_action_confirmed_message` (markup on a login screen) are sensitive hooks now, approved apart, as a plain filter there could change a setting while an administrator saved it
- Security fix: an extension approved for plain filters could let any signed in user save the site's settings through `option_page_capability_{option_page}`. It is a sensitive hook now, approved apart, for a plugin's own settings group too
- A plugin of SDK 0.1 to 0.8 that names a hook this release made sensitive as a plain one (`login_head` or `login_footer`, for example) stays installed and active: the hook becomes a permission of its own that waits for approval on its Permissions screen, also where an earlier release approved the plugin whole, and the plugin runs without that hook until then. A theme runs without such a hook until a version names it under `[hooks] sensitive`. SDK 0.9 manifests must name them there
- Security fix: a crafted link or form could switch the theme without the activation's nonce when an administrator opened it. The Themes screen's action is now read as its checks read it
- Security fixes: an extension granted post meta could write any user's meta, a role copy could take every capability of the source role, an options grant could reach a user's own meta keys, an unlisted context read needed no grant, a role copy skipped the per capability check, and the anonymous widget routes told a visitor how the site stores its widgets; browser installs check a key list fetched in the last day, and an attachment's files cannot be steered out of the uploads
- Security fix: a query of an extension that named one value again and again could take terabytes of memory and end the process. Each repeat now counts against the 16 MiB a query's values may take
- Security fix: where an extension registered a post type with capabilities of its own, checks outside hs-admin read it as one with a post's, so an editor without those capabilities could read and change its drafts, private and trashed posts through the extension's calls and the front end, and a role with only those capabilities was refused
- Includes v0.2.8's fix and Wasmtime 50.0.5
- Docs checked against the code before the release: `docs/operators/not-supported.md` no longer lists the abilities and icons routes as unserved and now lists Menus and Widgets, and `docs/EXTENSIONS.md` names SDK 0.9 and drops the limits that were lifted

## 2026-12-25: The site's Additional CSS is printed

- Pages left out the Additional CSS (the `custom_css` post of the active theme, written by the Customizer) altogether, for block and classic themes alike, and a theme switch or a write that looked it up refused a site that had such a post. It is now looked up as `wp_get_custom_css_post()` looks it up (the post the theme mod `custom_css_post_id` names while it exists, else the newest `custom_css` post of any status named for the theme, `-1` kept for none) and printed as WordPress 7.2 prints it: for a block theme inside the global styles, after the presets and before the global custom CSS, with no tag of its own; for a classic theme in `<style id="wp-custom-css">` at the end of the head. `</style` in the text is escaped as the HTML API escapes it, and the home URL follows the HTTPS migration as core's default filter makes it.
- `reference/pages/custom-css.list` and `reference/custom-css/classic-golden.sh` record the pages from PHP for a post found by name or by the mod, none, a stale ID, another theme's post, text that closes the style tag, comment openers and quotes, a draft, `0` and whitespace, with the feed, search and embed pages and the login screen left without it.

## 2026-12-24: The image editor reads files below the uploads folder only

- The image editor's previews and edits opened an attachment's file by the path its row names, so a row naming a path with `..`, or a link inside the uploads folder, could have an image from elsewhere on the disk read. Such a row takes a change made in the database itself, and only a file that decodes as an image could be shown. The file is now opened as every other upload is: each folder from the one above it, without following a link.

## 2026-12-24: Attachment addresses under pretty permalinks

- An attachment with no parent, or with a page for a parent, answered 404 at the address its link names (`/photo/`, `/sample-page/photo/`): the page path lookup found it and dropped it. It now answers as PHP does, the page of the attachment or, with attachment pages off, the redirect to its file. Found through the media library's View media file link, in 0.2.8 and on development.
- `reference/attachment-page/golden.sh` also records the link PHP gives each attachment and what a visitor is answered there, under four permalink structures with attachment pages off and on. An attachment under a page is still shown as an attachment's page, where PHP shows it as a page.

## 2026-12-24: Menus form and hook order after the merge

- The Menus screen spreads `nav-menu-data` into `$_POST` only past the action's nonce, on a copy: handlers read it as `$_POST` while `$_REQUEST` stays as sent, so a menu named in the data cannot differ from the one the nonce was made for. The spread is bounded in fields and in the depth of a name, and has a fuzz target (`nav_menu_data`).
- Core's `_transition_post_status()` runs at priority 5 among the extensions' callbacks, the rest of core's transition at 10; `did_action()` counts an action nobody hooks.
- A class registered with `register_widget()` counts as a registered widget, so its instances stay in their sidebars; saving such a widget's own form is answered as not ported.

## 2026-12-24: Singular query lookups

- Page paths and post slugs share the filtered lookup. Pages retain their resolved ID and drafts still require permission to preview.
- A miss for an extension type's post asked by `p` redirects to the post's own link, as `redirect_canonical()` does for any public type. The single post, page, attachment and 404 requests of the main query hooks are recorded from PHP and replayed.
- Regression tests cover comment feeds after a 404, paged permalink guesses and the database reads used when no main query hook runs.

## 2026-12-23: Main query filters on single posts and pages

- A 404 feed honours taxonomy, metadata and clause filters. A post excluded from the feed can supply a canonical link only if the reader may see it.
- A guessed permalink that matches the original request leaves the 404 in place, including for custom post types.
- Main query hooks receive registered public variables, the 404 flags for invalid post IDs and WordPress's precedence for attachment, post and page flags. Date filters on the page for posts apply to its posts. A 404 feed requested by that page's path also runs the list query.
- Plain and pretty permalinks share the final redirect check. A private post the reader cannot see prevents a redirect when a feed URL has empty query arguments.

## 2026-12-23: Option access and save action order

- Option save callbacks and `did_action()` use the same read grants. Secret options follow the database grant rules.
- `update_option` fires before the row comparison. Adds and updates compare the row left by callbacks, including its autoload setting.
- WordPress updates `user_count` inside `user_register` and `deleted_user`. HyScribe now runs the same callback at priority 10 before plugins at that priority.
- Excerpts use the block names in filtered arrays regardless of their keys. Duotone SVG filters print after speculation rules and before plugins at priority 10.

## 2026-12-23: Extensions in shadow mode, localized objects and newer components

- In shadow mode (no writer) an extension's reads of options, transients, metadata, terms, posts and users are answered from the read connection, so a theme that reads its settings renders; writes are still refused. Grants and the redaction of secret options are unchanged
- `assets::localize` keeps a JSON object an object when it prints, whatever its keys and nesting, `{}` included, as `wp_json_encode()` does
- A component built with a newer SDK than this HyScribe has, or than its manifest names, is refused with a message naming the SDK it was built for, at install and at activation, instead of the linker's error

## 2026-12-22: Classic menus are edited on Appearance > Menus

- Appearance > Menus (`nav-menus`) is served for a theme that registers menu locations or sidebars, with PHP's markup: the menu being edited with its items, nested, pending and invalid ones too, the boxes that pages, posts, custom links, categories, tags and formats are added from with their tabs, search and pages of 50, the Manage Locations tab, the screen options and the help. The Appearance menu and the toolbar link to it
- Its actions write what PHP writes, row for row: a menu created, renamed or deleted, its items saved with their order, nesting and fields, theme locations, new pages added to a menu on their own, and the links that add, move and delete items without JavaScript. So do `admin-ajax.php`'s `add-menu-item`, `menu-get-metabox`, `menu-quick-search` and `menu-locations-save`. Each asks for PHP's nonce and `edit_theme_options`
- A page published while a menu takes new pages is added to it, and deleting a post, a page, an upload or a term deletes the menu items that link to it, all of which answered 501 before
- Fixed: a post saved published without a title takes its ID as its slug, as in PHP, when another post of its type has an empty slug; it took `-2`
- Decided: a location's name is printed through kses where PHP prints it as registered, so an extension's markup there cannot carry a script; ordinary markup is unchanged
- Extensions print fields of their own in each menu item's settings with `wp_nav_menu_item_custom_fields`, and hear of saves with `wp_create_nav_menu`, `wp_update_nav_menu`, `wp_delete_nav_menu`, `wp_add_nav_menu_item` and `wp_update_nav_menu_item`, all with PHP's arguments
- Fixed: the term actions are given the name and description slashed, as PHP gives them
- Not covered: the Customizer, whose link the screen leaves out, and boxes for the post types and taxonomies extensions register
- Tests: 92 requests recorded from PHP as each role (`reference/menus/golden.sh`) and 32 actions of the write oracle (`reference/writes/actions-menus.php`)

## 2026-12-22: Extensions discover taxonomies, check any user's capabilities and send the not handled page

- Extensions list and describe taxonomies as WordPress does: `taxonomy_exists()`, `get_taxonomy()`, `get_taxonomies()` and `get_object_taxonomies()` answer for the taxonomies core registers that a plugin may read and those plugins registered, in the order registered, and only for taxonomies its manifest reads or registers. `get_term_by()` finds a term by slug, name or ID, and finds none for any other field, as PHP does. `get_terms()` takes `include` and lists the terms of a taxonomy a plugin registered, a hierarchical one as PHP lists a hierarchical one. A list still names its `number`, at most 1000
- `user_can( $user_id, $capability )` answers for any user under a new grant, `[users] capabilities`, which the Permissions screen shows as a careful item, since what a user may do is private to them. It answers a yes or a no, false for a user that does not exist, and takes a post's ID for the post capabilities, answering as PHP does for a published post of a type the plugin may read and false, as for no post, for any other, so the answer never shows a draft, a private post or a post of another type is there, and a user's ID for `edit_user` and its kin; other capabilities that take an object are refused
- `rewrite::not_handled()` and `ajax::not_handled()` end the request with HyScribe's own "Not handled by HyScribe" page as a never cached `501`, drawn by the host so its design can change without a port changing, for a script or a page alike
- All three are SDK 0.9, which has not shipped, so the version stays; the WIT is unchanged
- Tests: each call over the default install and over taxonomies a plugin registered, the grants and their refusals, the bounds, the grant's item and manifest version, and the page the host sends. The recordings against PHP of the new calls (`reference/reads/golden.sh`, groups `taxonomies` and `capabilities`) are made on a build machine with Docker

## 2026-12-22: Extensions insert comments of their own types and hear the user actions

- An extension inserts a comment of a type its manifest lists under `[comments] types` (`comments.insert`, as `wp_insert_comment()` stores it) or a new one (`comments.new`, as `wp_new_comment()` takes it: the same duplicate and flood checks, the same sanitizing, held for moderation as PHP holds it), where its own post writes are served
- A comment posted with the front end's form reaches extensions as in PHP: `preprocess_comment` (a sensitive hook) before its checks, then `wp_insert_comment` and `comment_post`, with the form's other fields read from `$_POST`, so a shop makes a product's comment a review and keeps its rating. The filter changes the author's name and URL, the text, the parent and the type, the last only to one of the plugin's `[comments] types`
- `user_register`, `delete_user` and `deleted_user` and the login actions `wp_login`, `wp_logout`, `set_auth_cookie` and `set_logged_in_cookie` fire at PHP's places, beside `profile_update`, from hs-admin, the REST API and the registration form
- Decided: no plugin receives a login cookie or a session token, whatever it is granted: the two cookie actions hand an empty string in their place, where PHP hands both. The password hash, the reset key, the address and the roles are never passed, and the sign in name, the profile and user meta only as the plugin's grants read them
- Tests: the save action golden of PHP gained the comment and user cases, a posted review's rows are compared with those of PHP's plugin, and each request that writes a user is checked for its actions

## 2026-12-22: Plugin block templates saved, reset and chosen for a page

- The site editor saves a template a plugin registered as the site's own, resets it (the saved copy is deleted and the plugin's shows again) and deletes it, as WordPress 7.2 does, and keeps the saved copy after the plugin is deactivated
- Quick Edit and the page editor list the registered templates that name the post type, and the site's saved custom templates; a page saved with one is shown with it, and a Quick Edit template not listed is stored as `default`
- Tests: the steps of `reference/block-templates/saves.list` against PHP's answers, rows and pages, and the editor refused

## 2026-12-22: Personal data requests are carried out

- Tools, Export Personal Data and Erase Personal Data now do their work: the two Ajax actions run WordPress's exporters (the profile with its location and sessions, comments, media) and its comments eraser page by page, write the export as WordPress 7.2 does (a ZIP of `export.json` and `index.html`), give its link or mail it, complete the request and tell the person their data was erased. The scheduled job that deletes exports after three days was there already
- Decided, where PHP is not followed: an erasure takes every comment of the person, where PHP's skips those past the first 500 (each page skips as many again although the page before no longer matches); an address must be the person's own but for the case of its letters, not only equal to the database's collation; an IPv6 address PHP's anonymizing stops on becomes `::`; an export file's stored name is used again only when it ends in a random key; HyScribe's own sessions are exported beside WordPress's; and the meta actions of an export do not reach extensions
- No extension manifest may name the `user_request` post type or the requests' meta
- Tests: every step of both actions against PHP, page by page, with the rows, mails and files each leaves, and `wp_privacy_anonymize_ip()` over a list of addresses (`reference/privacy/golden.sh`); a new fuzz target, `personal_data`

## 2026-12-22: Plugins list and search users for who may list them

- Decided: listing users beyond the published authors a visitor sees is a permission of its own, `[users] queries`, unchecked until approved, and is answered only while the person acting may list users (`list_users`). Email addresses need the personal data permission as well
- Built: `get_users()` without `has_published_posts` and `WP_User_Query` with its total, by role, IDs, search and order, as a shop's customer list asks (SDK 0.9). A visitor, a front end page, a cron event, an activation, an upgrade and an uninstall are denied, whatever was approved
- A search or an order by the address or the sign in name needs the permission to read it, also where WordPress searches or sorts by it without being told to, so neither confirms one. Password hashes, keys, sessions, application passwords and capabilities are never told, only the names of roles
- A list is bounded in rows, arguments and time, the server stopping it at its time, and an answer made from one is kept neither by the page cache nor by a shared cache
- Deliberate differences from PHP: `number` is required, an argument not served is refused instead of ignored, and users equal in the order asked for come by ID
- `wp_get_current_user()` now names a role a user's capabilities hold as false, as WordPress 7.2 does
- Tests: 103 argument lists against PHP's `WP_User_Query` (`reference/user-query/golden.sh`), the same over MariaDB and MySQL, and each refusal

## 2026-12-22: The REST types and taxonomies routes list extensions' own

- `/wp/v2/types`, `/wp/v2/types/<name>`, `/wp/v2/taxonomies` and `/wp/v2/taxonomies/<name>` now include the post types and taxonomies active extensions register in `init` with `show_in_rest`, read only, in registration order after core's, with PHP's `WP_Post_Type` and `WP_Taxonomy` defaults (labels, capabilities, supports, visibility, `rest_base`, `rest_namespace`) and the same `context`, `_fields`, `_links` and `_embed` handling as core's entries
- Access checks match PHP's controllers (`edit_posts` for post types and `assign_terms` for taxonomies, using each object's own capabilities, and PHP's 401/403 refusals for unexposed names and `context=edit`); core post types' `taxonomies` and core taxonomies' `types` include extensions' objects registered over them, while a site with no extensions answers the same bytes as before
- `init_taxonomies_follow_what_the_extension_stored_as_php_s` now compares the whole `/wp/v2/taxonomies` answer recorded from PHP in `extension-init.tsv` without filtering `ext_` names out, unit tests in `hyscribe-rest` cover custom types, taxonomies, capabilities and defaults, and `reference/rest/own-types.list` with `reference/rest/own-types.php` defines the PHP oracle requests for `reference/rest/golden.sh`; items and terms of extensions' types (`wp/v2/<rest_base>`) remain unserved
- Registration is bounded where it happens: a post type's name is cleaned with `sanitize_key()` before the grant is checked, and the arguments of a post type or taxonomy are refused past 32 KiB, 16 levels of nesting or 256 entries in a list; a request reads the registrations once, so a check and its answer are of the same snapshot; a capability mapped to `edit_post`, `read_post` or `delete_post` is no capability of a collection; a visitor has the capability `exist`; a post type's `labels` and `capabilities` stay whole under `_fields`; the registration filters, the route filters and the features a type keeps from an earlier registration of its name remain unserved here

## 2026-12-22: The Interactivity API for extensions, script modules in hs-admin, pages named by path

- SDK 0.9 `interactivity::state` and `interactivity::config` are `wp_interactivity_state()` and `wp_interactivity_config()` while a page renders, merged as `array_replace_recursive()` merges them, and `interactivity::data_wp_context` is `wp_interactivity_data_wp_context()`. The state is read by the directives of an extension's block (one with `supports.interactivity`) and printed with core's in the page's script module data, and `script_module_data_{$id}` filters run for every loadable module.
- Decided: an extension writes only stores named for it (its slug or the plugin it replaces); `core` stores are refused. A call holds at most 256 KiB nested 32 levels, and a page 256 KiB of state and configuration together. A state made from a cookie, a request header or the client address keeps the whole answer out of the page cache, as those reads already do.
- Script modules registered and enqueued by an extension print in hs-admin screens' footers; `is_page( 'a/b' )` and `is_single( 'a/b' )` look the path up as `get_page_by_path()` does instead of being refused.
- Tests: goldens recorded from PHP for the block's directives, the data and the import map (`extension-interactivity.tsv`), the modules in a classic theme's footer (`classic-head-twentytwentyone-modules.tsv`) and the conditional tags with paths (the catalog golden); a test that a visitor's state is never kept for the next.

## 2026-12-22: The image editor for extensions

- SDK 0.9 gains `images`, `wp_get_image_editor()` for extensions: resize (with a crop and its position), crop, rotate, flip, quality and the EXIF turn of an attachment's image or of a file of the extension's own folders, made by the host with the code that makes the uploads' sizes, and saved as a new file or as a new attachment with its sizes. An extension never holds the pixels, never names a path outside its folders and never replaces a file
- It needs the manifest's `[capabilities] images`, a permission of its own on the Permissions screen. In a request it serves only a user who may upload files, and only the attachments a visitor sees or that user may edit
- Each call and each request is bounded in steps, pixels, memory and time, before a step allocates anything
- The crop follows Imagick's for rectangles outside the image and for sides below none, and a JPEG saved by an extension's edit keeps its EXIF, IPTC and XMP blocks with the orientation reset, as PHP's does
- Checked against PHP: 81 calls over the image corpus, 14 of them by their pixels (`reference/image-editor/golden.sh`), and the rows, files and metadata of an activation that edits images and saves two as attachments

## 2026-12-23: Extension downloads and cron mail hardened

- `files::serve` bounds a path to 4096 bytes and 64 steps, opens and checks the regular file before reporting success, and retains that handle for the response. Every path step must be a non-link on every platform, the resolved file must stay inside its granted folder, and the reserved `sites` and personal data export folder names are compared without regard to case
- A missing download sends PHP's no-cache headers; repeated `Range` fields are joined before parsing, negative exponents and overflowing integers cast as PHP casts them, and automatic MIME resolution uses the viewer's `unfiltered_html` capability while keeping the forced attachment disposition. The redundant second range rejection is gone
- The logged in user and session token are set before `parse_request`. A cron event's messages are submitted one after another in their original order, and command-line cron uses `WP_HOME` instead of the stored home for its default sender when the override is configured
- Tests cover exact path bounds, missing and nonregular files, linked paths inside and outside uploads, case variants of reserved folders, opened-handle identity, authentication and session nonces on an early answer, MIME by capability, repeated and numeric ranges, no-cache 404 headers, sequential mail, and the configured cron sender

## 2026-12-18: v0.2.8

- A security release with no new features: a user granted `edit_theme_options` without `switch_themes` (an editor given that capability, for example) could switch the active theme without the activation nonce, and 0.2.8 refuses this as PHP WordPress does
- The extension runtime's Wasmtime is updated to 50.0.5 for three upstream advisories; none of them applies to HyScribe's configuration (no async support, no Winch, no garbage-collected types)
- Everything else is as in v0.2.7; upgrading is recommended for every site where such a capability is granted

## 2026-12-18: Extensions send files and mail from cron events

- An extension may answer a front end request with a file of the uploads folder (`files::serve`, SDK 0.9) as a shop's download handler does: the handler's headers, one `Range` read as it reads it, 206 and 416 answers, the body streamed. It needs a folder under the new `[capabilities] serve_folders`, one more permission the owner approves; the file is opened without following links and never comes from a bucket or the personal data exports. Decided: a file that a browser would show as a page is always sent as an attachment
- A cron event's callbacks may send mail: the messages are kept while the callbacks run and go out through the site's transport once the event's action has committed, none if a callback faults or the action rolls back. Decided: at most 50 messages and 2 MiB for one event
- Goldens: the download handler's answers over a range table and the cron event's mail are recorded from PHP (`reference/downloads/golden.sh`, `reference/mail/cron-golden.sh`)
- Tests: the range table, the headers, a file over 9 MiB streamed whole and in parts, missing, linked, private and bucket files, the grants, and the cron's mail with its two limits; the range reader has a fuzz target

## 2026-12-22: Extensions read the site's editable roles

- `roles::editable()` (SDK 0.9) returns each editable role's slug and display name in the site's stored order, translated with `before_last_bar()` under the `User role` context in the `default` domain as PHP's `get_editable_roles()` and `translate_user_role()` do, without any role's capabilities
- Needs `[roles] editable = true` in the manifest (shown on the Permissions screen under "Reads of roles" as `roles.editable`) and answers only while a logged in user acting holds `edit_users`, `promote_users` or `manage_options`; denied to visitors, in cron, in `upgrade` or `uninstall` and otherwise
- Not served: the `editable_roles` filter
- Tests: `hyscribe_write::roles::editable_roles`, host and guest calls for order, translation, every capability and every refusal (missing or withheld grant, `init`, visitor, cron, other roles, site failure), the SDK test host and the Permissions screen

## 2026-12-22: Rewrite endpoints and tags for extensions

- SDK 0.9's `rewrite` gains `add_endpoint` and `add_tag`, WordPress's `add_rewrite_endpoint()` and `add_rewrite_tag()`: an endpoint's rule goes on each structure whose `EP_*` places fit, as `WP_Rewrite::generate_rewrite_rules()` places it (core's date, search, author, comment, category and tag structures now carry their own masks, and a date archive's folders their year, month and day), and a tag replaces one of core's or of a taxonomy in its place, the random content rules included. The SDK has the `EP_*` constants
- Decided: no grant for either, as for `add_rule`: an endpoint's name and query var are names of letters, digits, `_` and `-` between slashes, so no regex reaches the rules from them, and a tag's regex is checked as a rule's. An extension adds at most 32 endpoints and 32 tags, and its rules and query vars are bounded at 128 each, from 64, room for a store plugin's own
- Tests: the rules each structure gets, an attachment's forms, a page on the front, a permastruct without endpoints and a replaced tag, as read from `WP_Rewrite`; the bounds and checks of both calls; the test extension's endpoints answering their query vars over plain and pretty permalinks. `reference/endpoints/golden.sh` records PHP's rules and answers for the same plugin
- The rules of eight setups and nineteen requests recorded from PHP are replayed byte for byte; the three requests PHP answers with 404 (a year with no posts, an attachment or post that is not found) led to `respond` with status 0 (`rewrite::PAGE_STATUS`, SDK 0.9): no `status_header()` call, so the page's own status stays, 404 on a page found missing, while a deliberate 200 stays 200 and extensions of SDK 0.8 and earlier still have 0 refused

## 2026-12-18: Batches of an extension's routes, and the viewer's nonce in core script data

- `/batch/v1` serves requests to an extension's REST routes (SDK 0.9): a route registered with `rest::batch_route` allows batching, as `allow_batch` does in WordPress; one registered with `rest::route` answers `rest_batch_not_allowed` inside the batch. The requests are checked first and answered in order, each by its own permission callback, so a refused one answers its error and the others go on; a request's own headers reach the callback only over a JSON batch and only those the manifest lets it read. Checked against PHP for a visitor and every role (`reference/rest/batch-extension.list`), with writes of core's and the extension's mixed
- Core's `wp-api-fetch`, `wp-api-request` and `wp-data` print the logged in viewer's own `wp_rest` nonce, `wpApiSettings` and user ID on the front end, where they printed a visitor's; checked against PHP for a visitor, the administrator and a subscriber (`reference/script-data/golden.sh`)
- A route of an extension that is itself a batch route, such as WooCommerce's `POST /wc/store/v1/batch`, is not served yet, and refusing script data on handles an extension did not register is not done

## 2026-12-22: Extension template ownership, widget replacement and shared registry reads

- A `template_include` name is credited to the extension whose callback last changed the value, and only that extension's manifest template can serve its own post type or taxonomy. Another extension's matching template can no longer take the page
- The last widget registered for an `id_base` supplies its display callback, between extensions and against core's earlier registration, as PHP's factory and global widget registry do. The earlier first-registration decision and its documentation are superseded
- Kept the REST template response's `plugin` lookup by slug: PHP 7.2's controller uses `WP_Block_Templates_Registry::get_by_slug()` for registered objects too, so two registrations of a slug name the first in that field
- A request builds its registered block template list once and shares it through `Arc`, rather than cloning every template's content for each theme file, saved post and response field. Answers are unchanged

## 2026-12-22: The term screens of a plugin's taxonomies

- hs-admin now serves `edit-tags.php?taxonomy=<name>` and `term.php` for a taxonomy a plugin registers with a screen of its own (`show_ui`), under the menu of each post type it is registered for (`show_in_menu` and the menu's label), with its labels, capabilities (`manage_terms`, `edit_terms`, `delete_terms`, `assign_terms`), hierarchy, `query_var` and `publicly_queryable` as `register_taxonomy()` gave them: the list, its search and ordering, the add form and its Ajax twin, edit, delete, bulk delete and Quick Edit, with the notices PHP prints for a plugin's taxonomy
- A user without the capability to edit its terms sees the list without the add form and Quick Edit, as PHP shows it; the add, edit, delete and bulk delete saves check core's nonce and then the taxonomy's own capability, and a taxonomy without a screen, or an unknown one, is refused as before
- Capabilities of the terms of a plugin's taxonomy (`edit_term`, `delete_term`, `assign_term`) now follow its registered capabilities, where they were denied to everyone
- The screens of category and tag under another post type than posts are not served yet
- Tests: the screens and menus of the test extension's taxonomies for each role against PHP (`reference/admin-terms/golden.sh`)

## 2026-12-22: Permissions on plugin post lists

- hs-admin checks each type's registered capabilities for the list, private items and counts, row actions and Add New. A role with only the type's permissions can open its list. An editor or administrator without them cannot.

## 2026-12-22: The list screens of a plugin's post types

- hs-admin now serves `edit.php?post_type=<type>` for a post type a plugin registers with a screen of its own (`show_ui`), and adds its menu after Comments or at its `menu_position`, as `wp-admin/menu.php` does, and the toolbar has its item under New and the link to its archive; its labels, supports, taxonomies and capability type decide the heading, links, columns, Quick Edit and Bulk Edit fields as in `WP_Posts_List_Table`. The term screens of a plugin's taxonomies are not served, so their menu links are left out
- The list's hooks reach plugins under their WordPress names: `manage_posts_columns`, `manage_pages_columns`, `manage_{$post_type}_posts_columns`, `manage_edit-{$post_type}_columns`, `manage_{$post_type}_posts_custom_column`, `manage_edit-{$post_type}_sortable_columns`, `list_table_primary_column`, `post_row_actions`, `page_row_actions`, `bulk_actions-edit-{$post_type}`, `views_edit-{$post_type}`, `restrict_manage_posts`, `manage_posts_extra_tablenav`, `disable_months_dropdown`, `quick_edit_custom_box` and `bulk_edit_custom_box`. A column or action key that could leave its attribute is dropped
- The Quick Edit and Bulk Edit rows of every list, posts and pages too, are now made from one port of `inline_edit()`
- Tests: the lists of the test extension's types with and without its hooks, against PHP (`reference/admin-lists/golden.sh`)

## 2026-12-22: Extensions run count callbacks, register post statuses, untrash pages and keep the site fresh

- A taxonomy an extension registers with an `update_count_callback` of its own is served: the callback runs where PHP runs it, in the write that changed the terms, and counts with `terms::count_posts` or stores a count with `terms::set_count`, for the terms it was handed only
- `register_post_status()` (`[post_statuses] registers`, at most 16, never a status of core's): an extension's own posts may have such a status; the host shows no post by it to anyone, which is never more than PHP shows
- `posts::untrash` of a page, in `activate` and `upgrade` under the page grant, takes a page out of the trash to a draft as `wp_untrash_post()` does
- `hooks::remove_core` takes core's `_delete_option_fresh_site` off `publish_post` and `publish_page` for the request, so an activation that publishes a page leaves `fresh_site` as it was
- Checked against PHP's rows in four activation goldens; SDK stays 0.9

## 2026-12-22: Extensions write a user only for a person who may edit them

- `users::wp_update_user` and `users::update_login` answer `denied` unless the person acting may edit that user, themselves or any user with `edit_users`; a visitor never. The host checks it before it reads the user, so the answer does not tell whether they exist. PHP leaves this check to the plugin: a deliberate difference
- In the cron, `upgrade` and `uninstall`, where nobody acts, the profile fields need the permission alone and a sign in name never changes
- The extensions of a request make at most 20 user writes, and the page cache never keeps a request that made one
- Tests: a visitor, a subscriber, an editor and the administrator on a page, in a REST route and in an action, the cron, the bound and the page cache mark

## 2026-12-22: The media modal, upload folders and page arguments for extensions

- An extension calls `admin::enqueue_media( $post )` (SDK 0.9) from `admin_enqueue_scripts` or its page's `load-{$page_hook}` and its page gets the media modal as hs-admin's own screens have it, once a request, with no grant; the page's scripts open `wp.media()`. Checked against PHP with the plugin the test extension stands in for, with and without a post
- `upload_dir` and `wp_unique_filename` reach an extension for every upload, and an answer counts only inside a folder the extension is granted under `[uploads] folders`: the subfolder moves, `path` and `url` follow it, the base never changes, and a name stays a plain one with its extension. A downloadable file posted with `type=downloadable_product` lands where PHP puts it (`upload-dir.tsv`). Decided: `post_data` of `async-upload.php` still answers 501, as the plugin that needs this sends its `type` as a form field of its own
- An extension's admin page takes arguments beside `page` as its own, as `admin.php` does, so a screen whose script reads a `path` is served
- Not built: a data registry for scripts to read before they load, and the `wp-api-fetch` nonce on admin screens

## 2026-12-22: Image edit negative parents and explicit modifier handling

- `POST /wp/v2/media/<id>/edit` now keeps a negative `post` parameter signed as `(int) $request['post']` in its edit plan and clamps it to 0 for the unsigned `wp_posts.post_parent` column (matching MariaDB and MySQL under WordPress's non-strict SQL mode), instead of taking its absolute value; `checked_parent` no longer takes `unsigned_abs()` on a negative parent either, while `POST /wp/v2/media` already refuses a negative `post` through `edit_post`
- Leaving the `-edited` file in uploads when an image edit's attachment insert fails is kept as PHP does (only users holding `upload_files` and `edit_post` on the attachment can reach the route, never a visitor), and is now also covered for `InvalidText` refusals
- `new_modifiers()` now matches `"crop"` explicitly and ignores any other or missing modifier type, as PHP's `switch` ignores it, instead of silently falling into a zeroed crop
- Tests: signed negative `post` in edit plans and clamped to 0 in `Uploads::edited`, negative attachment ID in `checked_parent`, invalid UTF-8 edit insert keeping the `-edited` file, and unknown or missing modifier types ignored by `new_modifiers()`

## 2026-12-22: A repeated search is answered from the object cache

- Checked with a test: the same search asked again reads both its posts and its count from the object cache. What a repeated search page still costs is its rendering, as searches stay out of the page cache (ADR 0027)
- Two measurements over 5,000 posts, run by hand: the statements of a search apart and at once, and whole search pages with the object cache on and off
- The tests of the writer's debug-only statement checks are skipped in a release build, so the measurements run with `--release`

## 2026-12-22: A classic theme reads and writes its own theme mods

- `get_theme_mod()`, `get_theme_mods()`, `set_theme_mod()` and `remove_theme_mod()` are served to a classic theme as PHP runs them: `theme_mod_{$name}` on a stored value or on the default (with the `%s` and `%2$s` directory URIs filled in), `pre_set_theme_mod_{$name}` on a write, the serialized `theme_mods_<stylesheet>` array written as PHP writes it, and removing the last mod deleting the option as `remove_theme_mods()` does. A theme reaches only its own mods
- A page with a changed background (a `background_color` other than the theme's `custom-background` default, or a background image) gets the `custom-background` body class, and `get_custom_logo()` answers as `the_custom_logo()` does
- The mods a request writes are read back by the same request, and the SDK's test host serves the four calls instead of refusing them
- Tests: the template tags over 11 mod reads and `get_custom_logo()` for Twenty Twenty-One and Hello Elementor (146 pages each, recorded again from WordPress 7.2), and the write oracle's `theme-mods-set`, `theme-mods-remove` and `theme-mods-remove-last`

## 2026-12-22: A plugin keeps comment types of its own out of WordPress's comment answers

- A plugin lists the comment types it keeps private under `[comments] private_types` (SDK 0.9), such as a shop's order notes. While the plugin is active the database layer leaves them out of the comment template, the comment feeds, the latest comments block, the admin comment list with its counts and views, the admin bar's moderation count and the REST comments list and its totals, as it leaves out notes and reactions, so a note holding a customer's details never reaches a feed or a list. The declaration is a restriction, not a permission, so it is not an item to approve and holds whether or not the plugin is approved
- Decided: only types of its own are accepted (not `comment`, `review`, `pingback`, `trackback`, `note` or `reaction`), a theme declares none, and the name is checked again before it is written into a statement, which holds no other text
- Reads by a comment's ID (the REST route of one comment too) and a post's stored `comment_count` stay as PHP has them
- Inside a write, admin Ajax counts, reply depth and comment pagination use the site's private types. The moderator email counts every held comment, as `wp_notify_moderator()` does with direct SQL
- Checked against PHP with the plugin's own query filters: the post's page (as a visitor, as the author of held comments and as the administrator), the Latest Comments block, seven feeds, the REST comments list and its totals, the comments screen with its counts and searches, the dashboard and the posts list (`reference/plugins/private-comments-golden.sh`)
- Tests: every list, feed, count and query over a committed private comment, set, ignored for a name that is not a bare type name, and cleared; the manifest's names, SDK and theme refusals; the runtime following the manifest; the site's reload setting and clearing the types with the plugin's activation

## 2026-12-22: Extensions reach each menu item's arguments, the block editors' assets and avatars

- `wp_nav_menu()` hands each item's arguments to `nav_menu_item_args` before the item's other filters and prints the item with what the callbacks answer; the stale remark that the filter crossed to no extension is gone from the code and the docs. `wp_nav_menu_objects` was checked against what it was asked to do and stands as it was
- The post editor and the site editor fire `enqueue_block_editor_assets` before `admin_enqueue_scripts`, and the styles and scripts an extension enqueues there print in the editor's page
- `pre_get_avatar`, `pre_get_avatar_data`, `get_avatar_data`, `get_avatar_url` and `get_avatar` run wherever an avatar is made (the avatar, author and comment blocks, the admin bar, hs-admin's lists, the REST API's `avatar_urls`), in PHP's order and with its arguments, and what they answer is what the image and its URLs are made from, escaped as PHP escapes them. An extension is never handed an address: `$id_or_email` crosses as the user's ID, or for a person with no account as the address's hash, the form `get_avatar_data()` takes itself
- Checked against PHP through the plugin the test extension stands in for: each menu item's arguments over the menus' golden, the avatars and the menus of three pages and the block editor's assets, each recorded twice from a fresh database
- Not served: a callback on `nav_menu_item_args` that changes the shared arguments in place and returns them changes only its own item, where PHP's change reaches the items after it

## 2026-12-22: The classic Widgets screen saves

- The Widgets screen of a classic theme now takes every save PHP's does: a widget saved, added, moved or deleted with the form without JavaScript, Clear Inactive Widgets, and the Ajax actions `save-widget`, `widgets-order` and `delete-inactive-widgets`, each past PHP's nonce and `edit_theme_options`. Every core widget class has its `update()` rules (text, Custom HTML and blocks through kses for a user without `unfiltered_html`, the media widgets by their schemas), and `widget_<id_base>` and `sidebars_widgets` are stored byte for byte as PHP stores them, so switching back to WordPress shows the same widgets
- The screen's view stores what `retrieve_widgets()` changes when a theme or plugin changed the sidebars, where it answered 501 before; without a writer it still does
- An RSS widget whose address changed fetches its feed as the RSS block does, only from the hosts of `RSS_ALLOWED_HOSTS`; for any other the widget keeps the error PHP gives for an address it cannot reach
- `sidebar_admin_setup`, `delete_widget` and `widget_update_callback` fire to extensions with PHP's arguments, but the widget object, which crosses as its `id_base`
- Not done: accessibility mode, the Customizer's widget saves, the Links widget, and settings from before WordPress 2.8, which answer 501
- Tests: 101 requests recorded from PHP with the options each leaves (`reference/widgets/saves-golden.sh`), 67 cases of the `update()` rules, every statement of a save failing with nothing kept, and the hooks

## 2026-12-22: Extensions add dashboard widgets, admin bar items and a Permalinks section

- An extension of SDK 0.9 registers dashboard widgets (`wp_add_dashboard_widget()`: context, priority, capability, a callback that prints the box), shown on hs-admin's dashboard after core's by priority and listed in Screen Options, and admin bar items (`add_node()`: parent, capability, front end, admin or both, the priority of the `admin_bar_menu` callback they stand for), added among core's by that priority on both sides
- Its settings sections and fields may go on the core Permalinks screen: fields of section `optional` close the Optional table and its sections follow it, and its `load-options-permalink.php` action fires when the screen is shown and before its save, where it keeps its own fields
- The manifest declares each in a new `[admin]` table (`dashboard_widgets`, `bar_nodes`, `core_settings`), approved item by item on the Permissions screen; the test extension and its PHP stand-in register all three while the option `ext_admin` is set

## 2026-12-22: Heartbeat nonces withheld from extensions and the data bounded

- A heartbeat that is refreshing nonces keeps them out of what `heartbeat_received` callbacks are given and puts them back in the answer, whatever a callback sends: it cannot replace, add or drop them
- The data given to the callbacks and the answer taken back are bounded to 64 KiB of JSON, 64 keys and 3 levels of arrays; past them the callbacks are not run, or their answer is not taken

## 2026-12-22: The password form of a protected post works

- Submitting the password form (`wp-login.php?action=postpass`, answered under `/hs-login`) sets the `wp-postpass_` cookie with the phpass hash of the typed password, with PHP's expiry, path and `secure` mark when the redirect target is https, and redirects as `wp_safe_redirect()` does with PHP's fallbacks to the admin address, the posted target or the referer; it never checks the password, as PHP does not, and hashes under the login's turn and permit limits with a 4096 byte limit on the password
- One `post_password_required()` over the cookie now decides every place that hides a protected post: content, excerpt, comments and the comment form of pages, feeds, embeds, blocks, galleries and playlists, REST posts, comments and abilities, the sticky check of REST writes and front end comments. The password form shows PHP's invalid password notice when the visitor comes back from a wrong one
- A page, feed or fragment shown to a visitor with the cookie is never kept in the page cache, served from it or sent with public cache headers, and extensions never receive the cookie
- Tests: the submit's answers over 39 cases and the pages, feeds, embeds and REST answers of a protected post and page with no, a wrong, a plain and the right cookie, against PHP's (`reference/postpass/golden.sh`), and the caches
- The cookie is also `HttpOnly` and `SameSite=Lax`, which PHP's is not

## 2026-12-22: Extensions keep the files of a request

- An extension keeps a file sent with the request it serves in the uploads folder (`uploads::handle_upload`, as `wp_handle_upload()` does) and can make an attachment of it (`media_handle_upload`, with its sizes and metadata, as `media_handle_upload()` does), by the file's `tmp_name` alone
- Both run the checks of the media library's own upload: the error and size, the real type against the name, `upload_mimes`, no type that runs, the rules for SVG and HTML, a sanitized unique name, the prefilters, and the store on disk or in the bucket; PHP's messages come back as the error. A folder is the year and month one, or one of the extension's own `[uploads] folders`
- `[uploads] handle` names whose files it keeps: `users`, signed in users who may upload files, and `visitors`, anyone; the visitors' permission is shown unchecked with a warning. A request keeps at most 10 files and 16 MiB of them, and a page that kept a file is never cached
- Tests: PHP's `wp_handle_upload()` and `media_handle_upload()` arrays, errors, numbered names, attachments and metadata over the test extension (`reference/upload-api/golden.sh`), and each refusal

## 2026-12-22: Extensions reach the admin body class, menu order and heartbeat

- hs-admin passes the body's classes through `admin_body_class`, the admin menu through `custom_menu_order` and `menu_order` (the order applies only when the first answers true, and numbers the items from 0 as `usort()` does), and a heartbeat that sent data through `heartbeat_received` with the response, the data and the screen
- `heartbeat_received` is a sensitive hook with a grant of its own; a site without extensions prints the same pages and answers the same heartbeats as before

## 2026-12-22: Cookies and no-cache headers from wp_loaded and wp

- An extension's cookies, headers and `nocache_headers()` from its `wp_loaded` and `wp` callbacks go with the answer as they do in PHP, on a page, the 404 page, a feed, a redirect made on the same hook and the canonical redirect after `wp`. No new grant: the cookie and header grants it already has apply, WordPress's own cookie names stay refused, and an answer so made is private, out of the page cache and never given to another visitor, whatever `Cache-Control` the extension adds
- `shutdown` stays as it was: a cookie or header from it goes nowhere. Recorded from PHP: it sends them there on a response with no body, such as a redirect, and, at priority 0, on a page small enough to sit in `output_buffering` of 4096, never past the buffer or with PHP's default of 0
- Tests: the sent cookies and headers over pages of each kind and redirects against PHP's (`reference/lifecycle/send-golden.sh`), the page cache and a second visitor, the refused names and a public `Cache-Control`

## 2026-12-22: Request lifecycle hooks reach extensions

- An extension's callbacks on `wp_loaded`, `wp` and `shutdown` now run where PHP fires them: `wp_loaded` before the request is routed, `wp` after the main query and `send_headers`, `shutdown` once the response is built. A form handler such as an add to cart link can redirect on the first two with `rewrite::redirect`, ending the request there, and a session save runs on the last without holding the visitor
- `rewrite::respond` stays refused on all three, and `shutdown` answers nothing. Needs only the manifest's hook list, no new call
- Tests: the order of the hooks and how many times each had fired, over pages of each kind, a 404, a feed, an error, answers on other hooks and both redirects, against PHP's (`reference/lifecycle/golden.sh`)
- Already served and left as it was: the headers an extension sends on an ordinary page view (`nocache_headers()`, `send_headers`, `wp_headers` and named headers under the `[headers]` grant)

## 2026-12-18: A child page's edit link shows its parents' names decoded

- A page's `permalink_template` in the edit context has the path of its ancestors as the `editable_slug` filter's `urldecode()` leaves it, so a parent whose stored name is percent-encoded shows its characters, as PHP's `get_sample_permalink()` does; the token stays in the link
- `hyscribe_render::permalinks::sample_page_link` does it over the page link; tests: a sample page under a nested parent with an encoded name

## 2026-12-22: Extensions write their posts in REST routes, page views and screens

- An extension writes posts and terms of its own types (`posts::insert`, `update`, `trash`, `untrash`, `delete` and the `terms` calls) in the requests its manifest names under `[capabilities] post_writes`: `rest`, `page` and `admin`, each its own item on the Permissions screen, as well as in the Plugins screen's actions and the cron. A request of a kind the administrator did not approve answers `denied` and writes nothing
- The post is written as the request's user, a visitor as user 0, by the same write as an activation's, its hooks firing as PHP fires them
- A request writes at most 500 posts and terms, and a page view that wrote any is not kept in the page cache
- Tests: the REST route of the test extension writes, changes, trashes, untrashes and deletes posts as a visitor and each role, with the answers of PHP's own functions recorded; a request's kinds, authors, slug rule and write count; each grant refusal

## 2026-12-22: Reports' date functions and a table's shape for extensions

- The SQL checker serves `STR_TO_DATE` and `CONVERT_TZ`, which a shop's reports use to read a date range and to bucket orders by day in the site's zone; the statements of a shop's reports (aggregates, `CASE`, subqueries, `UNION`, joins across its lookup tables and the posts, `INSERT ... SELECT`) pass the checker, and two of them over a zone given as an offset run over MariaDB and MySQL with PHP's rows (`reference/db/commerce.list`). A named zone reads the server's own zone tables, so it answers what the server answers
- SDK 0.9: `db::table_exists`, `db::column_exists` and `db::indexes` answer `SHOW TABLES LIKE`, `SHOW COLUMNS ... LIKE` and `SHOW INDEX` for a table the manifest's `[database]` grants, so an upgrade asks what a site's tables hold before it changes them. A table that is not granted is denied, and no free-form `SHOW` is served
- Tests: the same cases under PHP's `$wpdb` and under the test extension, in a page view and in an activation (`reference/db/shape-golden.sh`), on both engines; the checker's corpus of report statements and its refusals

## 2026-12-22: The posts feed prints the site icon, and the export is checked on an extension's published post

- The RSS2 feed of the site's posts now prints the site icon's `<image>` after the generator, as `rss2_site_icon()` does: the 32 pixel icon's address, the feed's title (the site's name when it is empty), the home address and the size; the Atom feed prints its `<icon>` tag. The comment feeds, RDF and RSS 0.92 print none, as PHP's do
- The export file of a published post of an extension's post type links it with the type's query var and the slug, as PHP does; a recorded export over such a post now checks it
- Tests: the feeds of each site icon (an image, a PDF with and without a preview, none) against PHP's, and the export over a published post of the test extension's type

## 2026-12-22: The switch-back suite runs for any extension

- `reference/switch-back/run.sh` takes `HYSCRIBE_SWITCH_BACK_EXT=<folder>`: the extension is installed and active in HyScribe from a signed package, the PHP plugin it stands for is loaded in the PHP container, and the folder's own action and page lists and optional checks run over the default install, so a port kept in another repository brings its own
- The `INSTALL` line of an action list names a built package (`-` is still the test extension); the suite signs it with a test key the site trusts and approves its permissions. `check.php` expects the plugin files the folder names in `active_plugins` and runs the folder's checks with those plugins loaded
- With no folder named, the suite behaves and prints as before

## 2026-12-22: `set-not-found`, `has_action` and a notices file for extensions (SDK 0.9)

- The `rewrite` interface's `set-404` is `set-not-found` in SDK 0.9: current WIT tools refuse a name segment that starts with a digit, so the Go, C, C#, JavaScript and Python toolchains could not read the SDK's WIT unchanged. The host links both names under every version, so a package built against 0.8 or earlier keeps working, and the Go guide copies the WIT as it is
- `hooks::has_action` and `hooks::has_filter` in the SDK answer whether a callback of the plugin or of another extension is on a hook, so a queue fails an action nobody handles, as Action Scheduler does in PHP
- A package may carry `NOTICE` at its top beside `LICENSE`, for the notices of a runtime a component bundles ([ADR 0022](docs/adr/0022-extension-host.md))
- Tests: components importing either name, `has_action` and `has_filter` in the SDK's test host, a package with `NOTICE`

## 2026-12-22: Template parts of a plugin

- WordPress has no call for a plugin's template parts: a store plugin adds its own through the `get_block_templates` and `get_block_file_template` filters and renders them itself. HyScribe gives a limited call of its own instead, `block_templates::register_part` (SDK 0.9), with its own permission, `[capabilities] block_template_parts`; the filters are not exposed
- Decided: an extension registers only under its own name or that of the plugin it replaces, at most 64 parts of 256 KiB each, in `init`; the part's theme is `namespace/namespace` as a plugin's `folder/file`, which a `core/template-part` block names; the site's saved part of that theme comes first, then the extension's
- The template parts routes list and answer the registered parts with `source` and `origin` `plugin`, their area and the plugin's name as author; a part that holds itself shows nothing at the second level
- Tests: the pages and routes of the test extension's parts against PHP's, through a stand-in that adds them with the filters a store plugin uses, recorded twice (`reference/block-templates/golden.sh`)

## 2026-12-22: Block templates registered by a plugin

- A plugin registers block templates with `register_block_template()` (SDK 0.9, the `block-templates` interface): a template named `namespace//slug` in its own namespace, its slug listed under the manifest's `[capabilities] block_templates`, at most 64 an extension of at most 256 KiB each
- A block theme serves one where its template hierarchy names the slug and neither the site's saved templates nor the theme's files have it, as PHP resolves them; the template routes list and answer them with their `plugin`, `origin` and author as PHP does
- Decided: a plugin's namespace is its own id or the folder of the plugin it stands in for, a stricter rule than PHP's, so one plugin cannot register under another's name
- Tests: the pages and template routes of the test extension's templates against PHP's (`reference/block-templates/golden.sh`), and the name checks, bounds and grant

## 2026-12-22: A plugin deleted by hand is deactivated by the next view of the Plugins screen

- An active plugin whose folder was removed from disk stays named in `active_plugins`, and the Plugins screen printed the notice about it on every view. The view now deactivates it as `validate_active_plugins()` does: the notice shows once, the entry leaves `active_plugins` with the others keeping their keys, and entries PHP cannot find under their `plugin_basename()` stay listed as in PHP, matched against recorded write goldens
- An inactive plugin whose files are gone is not listed and writes nothing. Records a hand deletion left in the folder (the permission decisions, the fault record, the version an upgrade last ran for) are no longer carried into a package installed over it: that package, which may come from another source, asks for its permissions again

## 2026-12-22: An extension reads its own transients and tables while it loads

- A plugin that registers what its stored rows describe (WooCommerce's product attribute taxonomies, which come from a cached copy of a table of its own) can now read them in `init`: a new item `init.reads`, `[init] reads = true` in the manifest, lets `transients::get` of a transient it names and a `SELECT` of one of its own tables run while it loads. The statement is checked as in a request, but only its own tables are readable and nothing is written or locked
- What `init` read is kept: the extension loads again at the next request when a transient it read changed, was deleted or ran out, or when it or another extension has written to a table of its own since, so a changed attribute shows without a restart. Without the item, approved, the calls answer as before
- Options of a plugin by prefix (`woocommerce_*`, `widget_woocommerce_*`) were already accepted under `[capabilities] options`, with the same refusals as for transients' prefixes; nothing changed there
- Tests: a transient and a statement read in `init`, each loading again after a change and not before, a write and another table refused in `init`, the item refused, its manifest key and SDK version, and its heading and words on the Plugins screen
- A write made by another process of the installation (`hyscribe cron run`, `hyscribe cache flush`, any command) now loads such an extension again too: the stamp file of the object cache, written and checked whether the cache is on or off, is counted for each sight of another process's write. A write made by SQL outside HyScribe, which replaces no stamp, is not seen until the next change of a transient the extension read, a write here or a restart
- Matched against PHP: the plugin stand-in registers a taxonomy for a transient's value and each row of its own table; the term pages after a row is added, after the transient changes and after it expires, and after the rows are deleted, are PHP's, replayed over the stamp. The REST API lists core's taxonomies only, as it always has, where PHP lists an extension's with `show_in_rest`

## 2026-12-22: An extension's registrations are capped

- An extension registers at most 16384 hooks, 1024 shortcodes, meta keys, mapped capabilities and settings, 256 settings sections and admin pages, 4096 settings fields, 512 blocks and 1024 template files; the assets and a theme's setup it asks the site to register are bounded to 4096 calls; the call past a cap is refused for that call alone and logged once, so an `init` loop can no longer fill the lists every request walks
- A registered name is at most 256 bytes, a title 1024 bytes, a registration's JSON arguments 256 KiB, and a list one call carries at most 256 entries; a call over a length is refused
- An extension holding the hook cap still runs its hooks, which a test checks

## 2026-12-22: The writing tests of the HTTP crate run side by side

- The tests of `hyscribe-http` whose requests write each hold one of eight scratch databases (`wordpress_saves` and `wordpress_saves_2` to `_8`, made by `db.sh up`) instead of taking turns over one, so the test program no longer runs on about one processor; a server with only the first database runs them one at a time, and a test that needs the whole process asks for it and runs alone

## 2026-12-22: Extensions keep, send and take files from admin screens

- An extension's admin page may answer with a download (`files::serve` from its `load-` action, SDK 0.9), as a shop's product export or log download does: only after the extension's nonce check passed in the same request and the screen's capability check, always as an attachment with `nosniff`, `no-store` and `noindex`, never inline
- New `files::list`, `read`, `append`, `keep_upload` and `remove` keep an extension's own files between requests for a CSV built over several requests, an uploaded import read in pieces and log files: names of 1 to 128 letters, digits, `.`, `_` and `-`, 512 files a folder, 256 MiB a file, reads of 1 MiB, appends of 4 MiB, 16 MiB written a request, each folder kept from the web by a denying `.htaccess` and opened without following a link. Decided: the files stay on this machine, in the exports folder when the uploads are in a bucket, and the extension escapes spreadsheet formulas in its CSV as WooCommerce does
- Tests: the unit tests of the host calls, the SDK test host and the folder code on disk and over a bucket, a fuzz target of the names, and the answers of the test extension's admin screen checked against the plugin it stands in for in PHP (`reference/admin-files/golden.sh`)

## 2026-12-22: Plugins create a customer's account and sign them in

- Built: SDK 0.9's `users` interface creates an account (`wp_insert_user()`), signs a user in with their password (`wp_signon()`), starts a session for the account just created (`wp_set_current_user()` and `wp_set_auth_cookie()`), lets the current user change their own names, address and password (`wp_update_user()`) and logs them out (`wp_logout()`), as a shop's checkout and account pages do. Each is a permission of its own, `[users] create`, `sign_in`, `sessions`, `own` and `log_out`, unchecked until approved
- A session without a password starts only for the account the same plugin created in the same request, or for the current user. A new account's role is one approved for the plugin and is checked as the account is made: `read` and the plugin's own capabilities, nothing more
- Passwords are hashed and checked by HyScribe, through the login screen's own code and limits; accounts count for their address with those made by registration, one a request. No hash, key or session token reaches a plugin, and an answer that signs someone in or out is kept by no cache
- Deliberate differences: a new address of an account that may do more than a customer's needs the current password, which PHP leaves to the plugin, and an account with no role named is refused, where PHP takes the site's default one
- `user_register` now fires for a new user, `wp_login` for a login and `wp_logout` for a logout, at the login screen too, without the password, the address and the role, the rest told as each plugin's grants read it; `illegal_user_logins` is asked for a new user's login and an updated one's
- Tests: PHP's answers, login cookies and rows for 31 requests of a shop's account pages (`reference/accounts/golden.sh`), and each refusal

## 2026-12-18: REST API for API clients: WooCommerce's keys, route schemas, override and links

- Decided: the host checks WooCommerce's REST API keys itself for an extension granted `[rest] api_keys` with the keys table `woocommerce_api_keys` among its own; no extension says who the user is. For a request with no logged in user to the `wc/` and `wc-` namespaces (never the Store API), HTTP Basic and query string keys over HTTPS, then OAuth 1.0a signatures (HMAC-SHA1 and HMAC-SHA256), are checked as `WC_REST_Authentication` checks them, the key's user acts with the cookie check skipped, its permissions allow its methods, and the key's nonces and last access are written as WooCommerce writes them. The grant is an ADR 0032 item, shown unchecked until approved
- `rest::register` (SDK 0.9, the `rest-routes` interface) registers a route with its schema, shown to `OPTIONS` and to `context=help` indexes, and `$override`, which replaces the extension's own earlier endpoints on the route and never another extension's; `rest::linked` answers with links, given `curies` and a `self` link's `targetHints`, which `_embed` embeds, a collection of an extension's route embedded at its `per_page` maximum. A schema is at most 256 KiB and an extension's schemas at most 4 MiB
- An extension registers at most 256 routes in a namespace and 768 in all, and the index lists each route once
- Tests: PHP running WooCommerce's own authentication class, pinned by its archive's SHA-256, answers 32 requests over the test extension's `wc-test/v1` routes, with the keys' nonces and last access after each (`reference/clients/golden.sh`), and the HyScribe answers match; the checks of signatures, timestamps, nonces and scopes alone

## 2026-12-22: The SDK's test host refuses what the running host does not serve

- A fresh `hyscribe_sdk::test::Host` answers the calls the running host does not serve yet (a theme's block styles and patterns, theme mods and the Customizer, listed in `test::UNSERVED`) with the same `not served by this host yet` failure, where it used to answer them, so a port's tests no longer pass where its pages fail
- `hyscribe theme install` refuses a theme package without a component by name, saying that block themes are served only when built in, where it failed with a load error
- The Rust theme guide shows a parent theme rendering its parts through the child, builds a fixture block theme with `--features hyscribe-render/fixture-themes`, and lists `remove_theme_support()` and image sizes as served

## 2026-12-18: A failed package install keeps no package of its own, and a delete says what it removed

- An install of a plugin or theme package whose unpacking fails now puts the kept package and its signature back as they were (removed when they were new, rewritten when the same version was replaced), so `packages/` matches what is installed
- `hyscribe plugin delete` and `hyscribe theme delete` print "Deleted plugins/<id>/" or "Deleted themes/<id>/" only when that folder was there; with only kept packages or the leftovers of an interrupted install they say there was no folder and how many kept packages they removed
- Tests: a failed install of a new version and of a replaced one, with and without a kept signature; a delete with only a kept package or a staging folder

## 2026-12-18: A feed of a missing post is no 404, and is singular

- A feed with no posts is no 404 to PHP (`handle_404()` leaves any feed alone unless it is paged), so a conditional request for the comment feed of a missing post now answers 304 without the no-cache headers, and an extension's `is_singular()` is true there, as in PHP; a paged feed with nothing in it keeps its 404 and its headers
- The extension header goldens gain the feed rows of a missing post, a paged feed past the end and a garbled post ID, recorded from PHP
- A page compared by hash that differs now prints its own hash and the page for the first failures, as there is no PHP page to diff against

## 2026-12-22: A failed activation says why on the Plugins screen

- The notice of an activation that ended in a fatal error now ends with the reason the extension gave (it was not loaded and why, it trapped, it ran past its time or memory limit), cut to 300 characters and escaped. The redirect carries the reason with a nonce made for that reason alone, so a link someone else wrote cannot put words in the notice; without a valid nonce the notice reads as PHP's does
- Tests: the redirect of a failed activation names the reason and the nonce vouching for it, every fault has its wording, and the screen shows a vouched reason escaped and ignores a forged one

## 2026-12-22: A plugin's template on the page the administrator chose (SDK 0.9)

- A plugin can name, under `[templates] pages`, the options of its own that hold a page's ID (a shop plugin's shop page option), and its page template then replaces the theme's for that page. It is a permission of its own, `templates.pages:<option>`, unchecked until decided; the Permissions screen names the page each option points at by title, or says none is chosen
- Decided: the approval is for a page, not for the option. The page the option held when the administrator approved is kept in `grants.txt` beside the approval, the template is taken only while the option, read at the request, holds exactly that page's ID, the page is published and the option is one the plugin owns and was approved, and an option the plugin later points at another page takes nothing until the administrator approves that page, with the password. The form posts back the page it showed, so a change between the screen and the save is refused. `hyscribe plugin grants` approves a page as `templates.pages:<option>=<page ID>`
- The front page set to that page takes the template as any page does. The shop page's own archive, a page whose slug is a post type's `has_archive`, was already served as the post type's archive, as PHP serves it
- Tests: the template of the test extension on pages as PHP prints it for each state of the option (the right ID, none, a padded or zero-led value, another page, the front page), and each refusal (no page approved, another approved, the option moved, the option or the permission refused, a draft page, a changed or mismatched form)

## 2026-12-22: Widgets and page templates from a plugin (SDK 0.9)

- A plugin can register a widget class (`widgets::register`, `[widgets] registers`) that a classic theme's `dynamic_sidebar()` prints for the instances saved under its `id_base`, with the wrappers PHP gives a widget and its stored instance, and add page templates (`plugin_templates::add`, `[templates] own`) that `template_include` may name for the requests of its own post types and taxonomies, with the theme's header and footer through `plugin_templates::theme_part` (`[templates] theme_part`). Each is a permission item of its own (ADR 0032); a refused one is dropped as if the plugin were not active
- Decided: a name crosses, never a path, and a plugin's template replaces the theme's only for requests of a post type or taxonomy the plugin registered; core's widgets keep their `id_base`s, as PHP keeps the first of a base. A widget's stored option row, which PHP writes when a widget class first loads, is not written yet
- Tests: the widget and the template of the test extension over Twenty Twenty-One's recordings from PHP, an unlisted, foreign or refused template left alone, a failing callback skipped, the grants, the items and the manifest's SDK checks

## 2026-12-18: Forms posted to an extension's admin page

- An extension's admin page now answers a `POST` as `admin.php` does: its `load-{$page_hook}` action reads the form (`$_POST`, and `$_FILES` of a multipart one with the files' bytes through `uploaded()`), checks its own nonce and the user's capability, saves, and ends the request with `wp_die()` or a redirect, or the page prints below. Core's own actions still come first, and a page's capability is checked before its load action on a `POST` too; a page asked with arguments beside `page` is served with them in `$_GET`
- SDK 0.9 adds `add_settings_error()`, `get_settings_errors()` and `settings_errors()` for the extension's own settings errors of a request, at most 32 of 4096 bytes of message each, for a setting that is an option of its manifest or a group it registered
- Tests: the test extension's top page over urlencoded and multipart forms, an expired nonce, an editor refused, a form that stays and one that redirects, checked against PHP's answers for the plugin it stands in for; the bounds and refusals of the settings errors

## 2026-12-18: Classic child themes, core's per-block styles for classic themes, and a block theme's first view

- A classic child theme's component holds its parent's code, so the files it registers (stylesheets and scripts) are linked under the child's folder only when the child's package has them, and under its parent's otherwise, as PHP's `get_template_directory_uri()` links them. A classic child's `theme.json` is read with its parent's: a child without one has its parent's, one with its own has it merged over its parent's, so the classic theme styles are left out where PHP leaves them out
- A classic theme's page now hoists the core block styles its content enqueued into the head as WordPress 6.9 and later do: each used block's stylesheet (`wp-block-paragraph-inline-css`, `wp-block-quote-inline-css` and the rest) printed in the order the block registry holds them, right after the block library's inline style, inlined or linked within the size limit, and counted among the blocks the global styles print their per-block rules for. Checked against PHP on five pages of Hello Elementor over a post of paragraphs, a quote, a heading and a list
- A block theme's first front end view after a switch writes `custom_css_post_id` -1 into the theme's mods (`wp_custom_css_cb()` of its head), once, as it already did for a classic theme; checked against PHP by a write oracle action over mods a switch leaves

## 2026-12-22: One calendar conversion for the export form

- The export form's date handling kept its own copy of the day count and calendar date conversions the renderer already has; it now uses the renderer's, and the round trip test moved with them
- Tests: the conversion round trip over the renderer's own tests, the export form's date answers unchanged

## 2026-12-22: Role copies check each capability as a role's own grant does; browser uploads check a fresh key list

- Fixed: a plugin copying a role it does not list under `[roles] copy_from`, or bringing its role in line with one, was checked against the names of `[roles] capabilities` alone, so a prefix such as `manage_*` passed WordPress's own `manage_options`. Each capability copied, or changed by a sync, is now checked as `roles::add` checks it: the plugin's own capabilities, `read` and `view_site_health_checks`, and those `[roles] core_capabilities` names; one withheld changes nothing. The site copies only the capabilities checked, in the same write, so one the source gains meanwhile stops the copy
- Fixed: an upload installed from hs-admin was checked against the registry's key list kept in `registry/` however old it was, so a package signed by a key revoked since then still installed. The upload and its confirmation now fetch the key list and index first when the site reaches the registry; when that fails, or the site does not fetch, the kept list serves only if it was fetched in the last 24 hours. Each fetch records its time in `registry/checked`; a list copied in by hand has none, so it vouches for no browser upload. A package signed by a key in `EXTENSION_TRUSTED_KEYS` needs no key list, and `hyscribe plugin install <file>` is unchanged
- Tests: a prefix that names a core capability, a withheld capability for the copy and the sync, a copy limited to some capabilities in the write layer; an upload and a confirmation refused once a newer key list revokes the key, and a kept list a day old, ahead of the clock or never fetched refused when no fetch succeeds

## 2026-12-22: Hosts the owner names, cron recurrences and background time for extensions (SDK 0.9)

- A plugin that sets `[http] dynamic` may send requests to hosts the site's owner names after install, such as the address a shop's user gives a webhook. The Permissions screen takes them in a field and each is approved with the administrator's password like any permission, or refused by unchecking it; `hyscribe plugin grants` records them too. They are kept in the plugin's `grants.txt`, never written by an extension. Every request to one still runs the outbound client's address rules, so private, loopback and reserved addresses stay refused, within 30 seconds and 4 MiB. `http::host_approved` and `http::host_pending` tell an extension whether a host is granted or awaits approval
- A plugin adds cron recurrences under `[hooks] schedules` (`every_minute=60`), each an item the owner approves: `cron::schedule` takes them, `cron::schedules` lists them with core's, and the cron runs their events, at most 256 waiting for one plugin. A name two plugins declare, or one of WordPress's own, is refused; the rows match PHP's `cron` option with a plugin's `cron_schedules` filter
- A plugin that sets `[hooks] background` has its cron events run for up to 30 seconds where a page takes at most 2, the time a queue of scheduled actions is given, never in a page request
- Tests: the new items, the stored hosts and their grants, the form and its refusals, the recurrences against the write oracle, the budget of a background event, the command line

## 2026-12-20: A plugin copies a core role only with the owner's consent

- Decided: a plugin lists the core roles it copies under `[roles] copy_from`, and each copy is approved or refused on the Permissions screen as `roles.copy_from:<role>`. An approved source is copied as stored, so a shop plugin's manager role can be built from an editor's; a source the plugin does not list is refused, and one it lists but the owner refused or left pending changes nothing
- A source that is not listed still passes when every capability copied, or changed by a sync, is one the manifest names under `[roles] capabilities`, so a role made only of the plugin's own capabilities needs no declaration. The checks of user meta grants and of core user meta in user options are unchanged
- Tests: an approved copy of a core role, a refused and a pending one, an unlisted core role refused, an unlisted role of the plugin's own capabilities allowed, for both the copy and the sync

## 2026-12-18: The caches wait for a commit that may still land

- A write whose request was cut off during its commit, by the time limit or a client that left, could land after the caches stopped waiting for it, which then served pages and rows from before it until they expired. The commit now runs to its end in a task of its own: while it may still land, neither the object cache nor the page cache keeps anything, and once it ends the site is told of the change again. A commit that lost its connection holds the caches back for a minute more, past the time a server waits on a connection that stopped sending. One the server keeps waiting longer than a minute, as under a backup's lock, stops holding them back, and what they kept meanwhile is dropped when it lands. The page cache writes no file for a page it would refuse meanwhile
- A page larger than the page cache keeps is no longer read whole into memory first: past the limit, it is sent on as it comes, the part already read included

## 2026-12-18: Extensions reach the users list controls, and a login can be made illegal

- The Users list fires `restrict_manage_users( $which )` inside the actions of the navigation above and below the table, after the change role menu, printing what extensions add (also over a list with no users); `user_row_actions( $actions, $user )` passes each row's links, keyed by class, and the row shows what the callbacks answer; `views_users( $views )` passes the role links as markup keyed by class and the list shows what they answer, none when they leave none. The user crosses as its ID, as no `WP_User` crosses to an extension yet; a class an extension gives is escaped, an answer that is no list leaves the core links, and a site without extensions prints the same page as before
- The `illegal_user_logins` filter, asked with an empty list, refuses a login it lists, whatever its case, wherever WordPress checks a new login: `wp_insert_user()` (also for an update, after the check of a taken login) answers `invalid_username`, the registration form adds the same error where the login is none of empty, invalid or taken, the REST API's `username` is refused with its own message before anything is written, and Add User refuses the login as it does any login its form would show again with an error (that form is not ported, so it answers as not ported and writes nothing)
- Not done: `manage_users_extra_tablenav`, which WordPress fires after the actions, is not offered
- Tests: each hook with its arguments, order and markup over the list, a class given by an extension escaped, answers that are no list, the filter's list read as PHP reads it (case, numbers, a single string, entries that are no scalar), each place a listed login is refused, and a taken or invalid login refused before the list is read
- Compared with PHP: the test extension's plugin attaches to all four hooks (the controls above and below the table, a view of its own, a row without one action with another reworded and one added, and a login made illegal), and the Users list and each place a login is checked (registration, Add User, the REST creation, a saved profile) answer as PHP does, in lower and upper case, with the rows left behind.

## 2026-12-17: Each permission of a plugin approved or refused apart (ADR 0032)

- A plugin now runs with the permissions approved for it, item by item, and nothing more: the runtime builds its grants from nothing out of the approved items of its manifest, and a pending item is withheld like a refused one. The decisions live in `plugins/<id>/grants.txt`, read strictly without following links, written whole with mode 0600 under the install lock and fuzzed (`ext_grants`); a package may not carry one. A plugin approved before reads its `approved.ext.toml` once as every item approved, and the copy goes at the first decision
- A withheld registration answers success and is dropped, so a port's `init` never fails over a refusal; a name the manifest does not declare is still denied. Decided: refusing an own table or a role is real: the table is not made, the role not added. In `uninstall` alone the plugin may still drop every table and remove every role its manifest declares, so deleting it leaves nothing an earlier approval let it make; `--keep-data` still skips that. A role copied from another (`roles::add_from`) or brought in line with one (`roles::sync`) now needs its source named under the new `[roles] copy_from` (SDK 0.9), one permission each: before, a plugin with one role of its own could copy the administrator's capabilities, which approval never showed. An undeclared source is denied, a refused one changes nothing, and a copy of the administrator or of a role holding site, user or plugin management capabilities is shown unchecked.
- Activation opens the new Permissions screen in hs-admin while anything is undecided: a checkbox per item under the Plugins screen's headings, required items checked and disabled, the cautious ones unchecked until chosen. A save that approves asks for the password, checked as the login checks it; one that only refuses does not. It checks the nonce and `activate_plugins`, refuses a form shown for another manifest, logs each decision and makes an active plugin's database account again for its tables. The Plugins row links the screen and counts what is undecided or refused
- `hyscribe plugin grants <id>` lists or decides the same items from the command line; install and update print each item with whether it is required
- An update keeps the decisions but those of items it newly requires and of changed limits, which turn pending with the new items. A plugin then runs on without its optional new items, and stops until approved when a required one is pending; the registry's update of a running plugin refuses that without `--allow-new-grants`
- Not built yet: `plugin activate`, `deactivate` and `roles` on the command line and the Roles screen

## 2026-12-18: Page-specific admin hooks and classic menu objects reach extensions

- Every hs-admin screen now fires the hooks of its own `$hook_suffix` where PHP's header and footer fire them: `admin_print_styles-`, `admin_print_scripts-` and `admin_head-` before the plain `admin_head`, and `admin_print_footer_scripts-` and `admin_footer-` around the footer scripts. A core screen's suffix is its file (`plugins.php`), an extension page's is the `$page_hook` PHP computes (`toplevel_page_{$slug}`, `settings_page_{$slug}`), and an extension lists the name under its manifest's actions as any other
- `wp_nav_menu_objects` is fired by `wp_nav_menu()` with the sorted items as objects keyed by their menu order and the arguments, and what the callbacks answer (items removed, reordered, changed, added, properties of their own) is what the walker prints and what its later filters are handed. The PHP golden of the classic menus gained nine cases of such callbacks
- Not built: `wp_nav_menu_item_custom_fields` and `wp_update_nav_menu_item`, as hs-admin has no Menus editor and a menu item's write is not ported, so there is no point of PHP's to fire them from
- Tests: the order and arguments of the page hooks on a core screen and an extension page, the test extension's marks in PHP's page and in the Plugins screen, the nine menu cases against PHP and the menus of the test theme with an extension's callback

## 2026-12-18: Plugins write users' profile fields and sign in names

- Built: SDK 0.9's `users` interface. Under `[users] write`, a plugin updates the profile fields it names (display name, nicename, URL, first and last name, nickname, biography) of any user through `wp_update_user()`, sanitized and unique as PHP makes them. Under `[users] login_write`, it changes a sign in name as the Change Username plugin does, with its checks; the nicename and display name follow where they were the old login, and the user's sessions end. Each field and the login change are approved apart on the Permissions screen, unchecked until then
- The address, the password, the login through `wp_update_user()` and the roles are never written this way: a manifest naming one is refused
- A nicename that follows a changed login is made as WordPress makes one for a new user, sanitized and no other user's, where the plugin stores the login itself: a deliberate difference, as an author's URL depends on it
- `profile_update` now fires for every user update, with the user as it was. A hook tells an extension no more of a user than its grants read: the sign in name, the profile and each user meta key are left out of `profile_update`, the user meta actions, `retrieve_password` and `register_post` for an extension without the grant. The address, password hash, reset key and roles are left out for all
- Tests: the rows, refusals and answers of the PHP stand-in's activation, the save actions of both writes as PHP fires them, and each check of a login change

## 2026-12-18: Script modules, conditional tags naming a post or a term, for extensions

- SDK 0.9 `assets::register_module` and `assets::enqueue_module` are `wp_register_script_module()` and `wp_enqueue_script_module()`: a module's file lives in the extension's `public/`, its dependencies are static or dynamic imports, and `in_footer` and `fetchpriority` are kept. A script's `module_dependencies` go through `add_data` as a JSON list and reach the import map as PHP builds it
- Decided: an id registered already, core's included, keeps its first registration, and an extension may not register under `@wordpress/`; a block theme prints the head's modules and preloads in `wp_head` and the rest in the footer, a classic theme's footer prints the import map, every module and the preloads
- Conditional tags that name a post or a term (`is_single`, `is_page`, `is_category`, `is_tag`, `is_tax` with an id, a slug, a title or a list) answer as `WP_Query` does; a page named by a path (`is_page( 'a/b' )`) is still refused
- `post_class` already crosses to extensions wherever `get_post_class()` runs; its record stays in the oracle goldens
- Tests: the catalog golden gained the conditional tags over seven pages and a new golden holds the module tags of three block theme pages, both recorded from the PHP plugin the test extension stands in for; the not yet served notes of `docs/EXTENSIONS.md` were updated

## 2026-12-18: Own nonces, visitor nonces and signed tokens for extensions

- An extension may keep the logged in user on its own REST namespaces with a nonce of its own, sent as `Nonce`, as a store's API does (`[rest] own_nonce` and `nonce_action`, SDK 0.9). The host checks the nonce; the extension never names the user. Decided: a request with neither that nonce nor core's runs as a visitor, stricter than the plugin it ports, which keeps the user on every request, because the REST API answers CORS requests from any origin with credentials
- A visitor's nonces of an extension's own actions can be made for the visitor's session in place of user 0 (`auth::set_guest_nonce_subject`, `[capabilities] guest_nonces`), and a token can be signed with the site's auth salt without the salt crossing (`format::hmac_sha256_salt`, `[capabilities] salt_hmac`). Each is a permission of its own, unchecked until approved
- Tests: PHP's answers on the test extension's store routes for a visitor and each role with and without either nonce, PHP's `wp_salt()` HMACs and visitor nonces over five salt setups, and the refusals of each manifest key, subject and size

## 2026-12-18: Uploads in a bucket: requests for missing names, dropped clients, the address marker

- A request for an upload that is not in the bucket is remembered for 30 seconds in a bounded list, so repeated requests for names that are not there send nothing to the bucket; an upload of that name clears it at once
- Finding an upload's description has its own time limit, well below the request's, and the bucket's read place is kept until the bucket answers
- A body streamed from the bucket stops its pending read when the client leaves
- The marker of the address uploads are served from is written inside a folder only the service can enter, and the file is readable by the service alone

## 2026-12-18: Feed headers of extensions are checked against PHP's order

- Tests: a feed with an `error` of 0 is answered as one without it, with its type, `Last-Modified` and `ETag` and a 304 for the `ETag` it sent, as `empty()` decides in PHP; a feed the client already has ends at `send_headers`, before any extension's `template_redirect` callback runs
- The extension headers hooks are looked up as one list, which the tests cover for each hook

## 2026-12-17: Extensions set cookies and send headers

- SDK 0.9 gains `headers`: cookies set and cleared, request headers read in REST routes, response headers and `nocache_headers()`, each cookie and header by a name the manifest lists (`[request] set_cookies` and `script_cookies`, `[headers] read` and `send`; ADR 0022). WordPress's and HyScribe's own cookies, credentials and security headers can never be listed
- `wp_headers` and `send_headers` fire on page views, feeds, random content redirects and `wp-trackback.php`, and extensions add names to the REST API's CORS headers; a header or a name goes out by the grant of the extension that set it, never another's on the same filter
- All the extensions of a request send at most 12 KiB of cookies and headers together
- An extension's cookie replaces only its own of that name, so two extensions with overlapping grants each send theirs, as PHP sends each `setcookie()`; a random content redirect goes out after the extensions' `template_redirect` callbacks up to priority 100, as core adds its own at 100 after them
- An answer for which an extension read a cookie or a request header, or set a cookie, is sent `private, no-store`, and the page cache keeps no answer with a caching header of its own or a `Vary` but the encoding (ADR 0027)
- A password protected post and a 404 page are sent with `nocache_headers()`, as PHP sends them

## 2026-12-18: A GET of xmlrpc.php is refused as PHP refuses it

- A GET or HEAD of `/xmlrpc.php` now answers `405` with `Allow: POST` and the text "XML-RPC server accepts POST requests only." (no body for a HEAD), as WordPress's XML-RPC server does, where pretty permalinks used to send it to `/xmlrpc.php/` and on to a 404. The answer comes before any canonical redirect, also under a folder; `?rsd` and a POST are answered as before

## 2026-12-19: Extensions reach the profile forms and the users list

- The Profile and Edit User forms fire `show_user_profile` and `edit_user_profile` where WordPress does, after the application passwords section, and print what extensions add there; the user crosses as its ID, as no `WP_User` object crosses to an extension yet
- Saving either form fires `personal_options_update` (one's own profile) or `edit_user_profile_update` (another user) with the user's ID before the update
- The Users list passes its column headers through `manage_users_columns` and the cells of a column an extension adds through `manage_users_custom_column`; a site without extensions prints the same pages as before

## 2026-12-18: Tools, Export no longer answers 501 for its download

- The Export screen's download, which answered 501, is built from the database as `export_wp()` writes it, for all content, posts, pages, media or one post type, with the author, category, date and status filters; a user without `export` is refused as `wp-admin/export.php` refuses
- The files and the post IDs of each filtered download are checked against recorded `export_wp()` goldens, the file is streamed a batch at a time and not held whole, and the operators' list of what is not supported no longer names the export (only the hooks plugins attach to `export_wp()` are left out)
- Checked on a merge of the current development branch: coverage at 100 percent, the workspace tests over MariaDB and MySQL, lints, formatting, the fuzz crates and the mutants of the changed code

## 2026-12-19: Upload hooks reach extensions

- `wp_handle_upload_prefilter` and `wp_handle_sideload_prefilter` now run extensions' filters over the file array as `$_FILES` gives it; a changed name or type is taken, and a message or a code above 0 in `error` stops the upload with that message, as WordPress does
- `upload_size_limit` runs over the upload size limit, so an extension can lower it; it can never raise it past `UPLOAD_MAX_SIZE`. The filtered limit is what hs-admin prints and what the upload handler holds a file to
- A site without extensions answers every upload as before; the recorded upload answers are unchanged

## 2026-12-18: The classic image editor opens in the media library

- The Edit Image button of the media library no longer answers 501 with a spinning wheel: the Ajax actions `image-editor`, `imgedit-preview` and `crop-image` run the checks PHP runs before anything else (the post id, `edit_post` on it and the `image_editor-<id>` nonce, `crop-image` reading its nonce from `nonce` alone), and the editor's panel is printed byte for byte as `wp_image_editor()` prints it, matched against PHP over 22 recorded requests
- `imgedit-preview` streams the image as PHP does: the history of turns, flips and crops applied to the original, then scaled to fit 600 pixels, matched on 16 recorded requests (size and type); a history of another shape, a file outside the uploads and an AVIF or HEIC image still answer 501
- `Restore original image` (`do=restore`) restores the sizes and the file from the backup sizes as `wp_restore_image()` does, over folder and bucket uploads; its writes match PHP's rows on five recorded cases. Saving an edit (`do=save`), scaling and `crop-image` still answer 501 after their checks
- The editor's thumbnail settings (`image_edit_thumbnails_separately`) are not ported and answer 501

## 2026-12-17: Deleting an attachment's files cannot be steered out of the uploads

- On Unix, deleting an attachment's files and reading a file's size opened each folder on the way from the one above it without following a link, and unlink the file from its open parent. A folder swapped for a link between the check and the delete used to lead the delete outside the uploads (the check resolved the paths, the delete resolved them again); now the open of that folder fails and the file is left
- A link to a folder inside the uploads is no longer followed to delete a file, where PHP resolves it, and a link as the file itself is left alone; a file name that is not UTF-8 is left alone. Windows keeps the path-based delete
- Serving an upload opens the file the same way (no link followed at any step) and reads from the open file, so a file swapped for a link after the checks is not served. The body is no longer read whole into memory: it is streamed in chunks as the client takes them, under the same reading permits and idle cutoff as the bucket's, `Range` and `If-Range` are honoured as for a bucket, and a HEAD is answered from the file's size and time without reading it
- A served file's bytes are read from its offset with the standard seek and exact read, in place of a loop of positioned reads, and a test serves a local file larger than two chunks whole and by a range from its second chunk into its third, comparing every byte. The mutation settings name the Windows-only way of opening an upload, which no Unix run compiles.

## 2026-12-18: HTML and Node.js script uploads where unfiltered HTML is allowed

- With `DISALLOW_UNFILTERED_HTML` false, a user who holds `unfiltered_html` (an administrator or an editor) can upload `.html`, `.htm` and `.js` files as WordPress allows, through the media library, Add New Media and the REST media route; the file is stored and its attachment written as PHP writes them. Every other user is refused with the same message as before
- The upload's type check now recognises HTML the way WordPress's file type detection does (a document that opens with a doctype, `<html>`, `<head>`, `<title>`, `<script>`, `<style>`, `<table>` or a link) and a script whose first line names Node.js. A script WordPress's detection takes for plain text is refused, as it refuses it. A file of either kind that something else in it could make another type to the detection still answers 501 rather than being guessed
- Plain text that the detection takes for JavaScript (a `"use strict"` line, `import` or `export` statements, `require(` calls) is no longer taken for plain text, so a `.txt` file holding one answers 501 where it was stored, as WordPress refuses such a file
- Stored HTML and scripts are served as downloads with `X-Content-Type-Options: nosniff`, never shown as a page, as before
- The detection was checked against about 1,900 new sample files of the HTML and script shapes, and the upload routes against WordPress's answers with unfiltered HTML allowed (`reference/upload-routes/cases-unfiltered.list`)

## 2026-12-18: Unused code pruned

- Code with no production caller was removed or narrowed: the cache's free change listener and table-set union, the REST crate's public `serve` (now test-only), the archive date check copied in the front end query code (it uses the write crate's calendar check, with out-of-range parts treated as invalid), and three admin items made private or moved into their tests

## 2026-12-18: The daily trash emptying deletes expired attachments

- With the media trash on, an attachment in the trash for longer than `EMPTY_TRASH_DAYS` made the daily `wp_scheduled_delete` job fail on every run, so the trashed comments after it were never emptied. The job now hands the attachment to the attachment delete, as PHP's `wp_delete_post()` does, and its files are removed from the site's uploads store (the folder or the bucket) once the job's action commits; a job that fails leaves its files in place
- Cron, in the service and as `hyscribe cron run`, is given the uploads store the site configures
- Tests: an expired trashed attachment and an expired trashed comment run through the job (row, files and comment gone, the next run clean), the files given to the store only after the commit, and the store's deletes from a folder and a bucket

## 2026-12-17: Blocks of extensions get their context and are hooked

- Extensions' blocks registered with a `block.json` render through their callback with the block's context and parsed inner blocks, as `WP_Block` hands them, and the `render_block_context` filter runs
- Hooked blocks (`blockHooks`, `hooked_block_types`, `hooked_block` and `hooked_block_{$type}`, `ignoredHookedBlocks`) are applied to templates, template parts, patterns, navigation and post content as WordPress 7.2 applies them; a page with no extension hooked runs as before. No WIT change: the host reads each `block.json` from the package's folder
- A hook of the Block Hooks algorithm is handed the whole `WP_Block_Template` (title, description, status, source, content) or the registered pattern, a block of `supports.multiple` false is placed once in each run as PHP does (recorded over a home of several posts), and its support is read from the filtered type.
- A REST save writes `_wp_ignored_hooked_blocks` as PHP 7.2 writes it, and the edit-context read shows it as meta; write goldens compare the rows with PHP's on MariaDB

## 2026-12-19: The classic Widgets screen, read only

- hs-admin serves Appearance > Widgets (`/hs-admin/widgets`) for a classic theme, with its edit and new widget forms, byte for byte with PHP for each role over `reference/widgets/golden.sh`; saves, accessibility mode and every state where PHP would write answer 501
- A classic theme extension can remove theme features, and core adds the block widgets editor back on `after_setup_theme` as PHP does

## 2026-12-18: Extension grants for user meta, user options and copied roles

- Security fix: an extension granted post meta keys under `[meta]` could add, update and delete the same key on any user. A user meta write now needs `[users] meta`, as a read does; a `[meta]` grant still writes post, term and comment meta.
- Security fix: `roles.add-from` copied every capability of the source role, so an extension allowed one role of its own could make a copy of the administrator role, and `roles.sync` could turn a held capability on. Each capability copied, and each one `sync` would change, now has to be in `[roles] capabilities`, as `roles.add` already requires. A manifest cannot name WordPress's own capabilities beyond `read` and `view_site_health_checks`, so a core role such as `author` is no longer a source for a copy; the role of the test extension is made from a base role of its own.
- Security fix: an options grant naming one of WordPress's own user meta keys (`show_admin_bar_front`, `admin_color`, `locale` and the rest) could read and rewrite the viewer's own value through the user options calls. Those names are now refused there, as `meta` refuses them.
- Tests: a post meta grant is refused the add, update and delete of a user's meta and a `[users] meta` grant is allowed them; an administrator source is refused by both role calls without the capabilities and allowed with them.

## 2026-12-18: Image edits and media uploads: negative parent and the edited file's fate

- A media upload naming a negative `post` is refused with 403 `rest_cannot_edit`, as PHP refuses it (no post has a negative ID); it was checked as the post of its absolute value and could be attached to it
- An image edit whose new attachment cannot be inserted now leaves its `-edited` file in the uploads folder, as PHP does, where it deleted it
- Tests: the upload with a negative parent, and the edit's failed insert at each statement keeping the file

## 2026-12-18: Extension context reads are denied unless listed

- Security fix: a context read an extension made with a name the host does not list needed no grant, so `get_avatar_url` returned any user's avatar URL, which carries the hash of their email address, with an empty `[capabilities]` table. Context reads are now denied by default: an explicit list of the reads that need no grant is allowed, and `get_avatar_url` needs `[users] profiles`
- Tests: an unlisted read is refused before the site is reached, `get_avatar_url` without the users grant is refused, and with it still answers

## 2026-12-18: Browser plugin installs never replace a plugin another install just made

- A plugin confirmed in the browser is checked as new again once the install holds the plugins folder's lock, so two installs of one id (two administrators, or a confirm beside `hyscribe plugin install`) cannot replace each other past the update and replace rules; the second is refused as already installed and nothing of the first is touched

## 2026-12-18: An index change after an extension's write to a core table is refused

- An extension that adds or drops a declared index after it has written a post, a page, a term or a user option in the same action now gets an error naming the reason. Those writes sit in the action's open transaction, and the index build, on a connection of its own, would wait on its locks until the lock limit, so the refusal comes first, as it does after a statement
- Tests: each kind of write, then an index add, in the test extension's lifecycle

## 2026-12-18: Deep or looping term and page trees render safely

- The categories block's ancestor walk stops at a parent it has already seen, as PHP's `get_ancestors()` does, so two terms parented to each other no longer hold a category archive page in an endless loop
- The page list, the pages widget, the categories list and classic menus nest to 64 levels, no real site goes deeper, and list what lies deeper flat after the rest (or leave it out where a menu has a depth limit), so a chain stored thousands of levels deep cannot overflow the stack; every tree under that depth prints as PHP prints it
- Hiding empty terms of a deep tree takes time linear in the terms, not cubic

## 2026-12-18: A loop of comment parents no longer stalls a comment post

- A REST update can set a comment's parent to itself or to one of its replies, as PHP allows. A later comment posted under such a loop made the walk up the thread, which finds the comment's page, read the database until the request's time limit. The walk now stops at the first comment it sees twice and takes the last one before it as the top of the thread.
- The note thread check already stopped at a repeat. A test inserts two comments that are each other's parent and shows the walk answers at once.

## 2026-12-17: Extensions hold transactions and declare indexes on core tables

- `db::transaction( callback )` (SDK 0.9) makes an extension's statements and writes one unit: committed together, or undone together by an error, a trap, a timeout, or a return that leaves it open, and by the host 2 seconds after it opened whatever the extension does. Within an action or another extension's transaction it is a savepoint, and says so ([ADR 0025](docs/adr/0025-database-access-for-extensions.md), amended)
- The SQL checker takes `FOR UPDATE`, `SKIP LOCKED` and `LOCK IN SHARE MODE` on the tables an extension writes, found by running WooCommerce 11.3.2's statements through it; its stock reservations, session upserts, counters and reports now have PHP's answers as tests on MariaDB and MySQL
- Decision: an extension may add indexes to WordPress's own tables when its manifest declares them and the administrator approves, as PHP plugins add theirs. Plain indexes only, never another change to a core table. Deactivation keeps them, `uninstall` drops them ([ADR 0003](docs/adr/0003-database-compatibility-contract.md), amended)

## 2026-12-18: The block context and hooked-block code is covered in full

- The paths of the block context and Block Hooks code that no test reached are tested: a core block of one instance a filter adds, a hooked block a filter answers with something that is no block, a query without a layout, an answer key that is no name, and a provided attribute the block lacks

## 2026-12-18: The extension runtime is updated to Wasmtime 50.0.5

- Wasmtime moves from 50.0.4 to 50.0.5 (with Cranelift and the other crates of its family) for three upstream security advisories. None of them applies to HyScribe's configuration, which uses no async support, no Winch and no garbage-collected types, but the dependency audit stays clean and the fix comes with the update

## 2026-12-18: Widget routes answer anyone alike, whatever the widgets' stored form

- Security fix: an anonymous OPTIONS request to the sidebars and widgets routes, or a batch request holding a sub-request to them, was answered 501 where the site's widget options are in an old or unported form, and 200 or the sub-request's own refusal elsewhere, which told a visitor how the site stores its widgets. The 501 is now only for who may edit theme options; anyone else gets the route's description or the sub-request's 401 or 403, as PHP answers
- Tests: a visitor's and an editor's OPTIONS over a stored form equal their answers over a ported one, a visitor's batch sub-request is refused with 401, and the administrator still gets 501
- Docs: the security model now records that the RSS block's host allowlist is built

## 2026-12-18: Uploads of ISO boxes smaller than their headers answer as PHP does

- An upload whose first `ftyp` box is smaller than its own header is not an image, and one whose later box is, is kept as the AVIF it names; both were refused as not ported before, where PHP answers them
- The upload cases and the file type samples of PHP's fileinfo hold these bytes, recorded from PHP, and the image reader's tests and fuzz seeds hold them too

## 2026-12-18: Extensions' option writes are sanitized

- An extension's `update_option` and `add_option` run `sanitize_option()` on the value, as PHP's functions do, so a core option an extension may write (a site address, a posts-per-page count) is stored as PHP would store it; the settings error is dropped, as PHP drops it where no Settings screen collects it, and an extension's own options are stored as given
- A value PHP cannot sanitize (an array for a text setting) is an error to the extension, and nothing is stored

## 2026-12-18: Erasing personal data needs deleting users

- The Erase Personal Data screen turns away a user who may erase others' personal data but not delete users, with PHP's refusal ("Sorry, you are not allowed to erase personal data on this site.", status 500 as `wp_die()` gives without a code), so a role that manages options alone no longer sees the requests and their addresses. The Export Personal Data screen and the menu entry are unchanged, as in PHP

## 2026-12-17: image sizes from extensions and themes

- A theme's `add_image_size()` and `set_post_thumbnail_size()` and a plugin's `add_image_size()` (SDK 0.8, the `image-sizes` interface and the manifest's `[capabilities] image_sizes`) register sizes that uploads, the REST media routes, the media screen and the named size lookups use, in PHP's order; at most 32 added sizes of at most 4096 pixels a side; `intermediate_image_sizes_advanced` reaches extensions; matched against PHP in `reference/image-sizes/golden.sh`

## 2026-12-17: A failed cron job is tried again in the next run

- The service's cron task kept one list of failed hooks for its whole life, so a single transient database error stopped that hook (a scheduled post's publication, for example) until the next restart. Each run now starts with an empty list: a hook that fails is still left for the rest of that run, and its events, which stay, are tried again in the next, as PHP's `wp-cron.php` does. The log line says so
- A test schedules a job that always fails and runs the task for many periods: the hook is tried in more than one run

## 2026-12-17: The secret of a sandboxed embed is drawn from the secure random source

- The ten character secret that ties an untrusted provider's sandboxed embed to its page was made from a hash seeded once per call; it is now ten letters and digits each drawn from the system's secure random source with no bias, as WordPress's password generator draws it. If the source fails, the embed is dropped. Tests cover the alphabet, the length, that two secrets differ, the drop on a failing source, and the rejection of biased bytes

## 2026-12-17: Only who may switch themes switches them

- Security fix: a user who could edit theme options but not switch themes (an editor given `edit_theme_options`, for example) could switch the active theme through `themes.php?action=activate`, and without the switch's nonce, so another site could also make such a user's browser do it. The Themes screen now runs its actions only for who may switch themes, as PHP does, and shows anyone else the screen; the switch itself also checks `switch_themes` before it writes
- Tests: an editor and an author are refused as PHP refuses them, one who may only edit theme options is shown the screen with the theme unchanged, an administrator without the nonce or with another action's is refused, and with it the theme switches. The other screen actions the admin saves were checked for the same flaw: each checks the capability its write needs, or its write refuses what it does not handle, before anything is written

## 2026-12-17: Random values, constants and uploads for extensions

- Extensions draw random bytes, `wp_rand()`, `wp_generate_password()` and `wp_generate_uuid4()` from the host's random source, which HyScribe's own keys use, and read the machine clock (`microtime()`) and a monotonic timer, also in `init`, so a component never makes up its own randomness or time; the password alphabets, `wp_rand()` ranges and UUID form are checked against PHP
- An extension reads the `wp-config.php` constants its manifest names under `[constants] read`, from the site's `.env` file alone (never the process environment), typed as PHP holds them, an empty value as a defined empty string; a manifest naming a secret or the address of a service (by name: keys, salts, passwords, tokens, authentication, database, DSN, access keys, and the settings HyScribe reads for them) is refused, and a value with a login in it is never given, also at the read
- An extension places files in the uploads folder under `[uploads]`: a file of its package copied in, its attachment with the site's image sizes, and folders of its own with `index.html` and `.htaccess`, as WooCommerce's installer makes them, through the uploads folder's checked writes; the rows and sizes are checked against PHP
- A file in a folder of the uploads, the uploads folder itself included, whose `.htaccess` denies every request (`deny from all`, `Require` but `all granted`, also inside the sections that apply to every request) is no longer served, a deny for some files alone keeps nothing else back; a file an extension reads for its metadata is read whole or refused

## 2026-12-17: Extension options by prefix, styles with dependencies, post_class

- An extension's options grant takes a prefix ending in `*`, as transients do, refused when it could reach a secret or an option WordPress or HyScribe names
- A stylesheet an extension enqueues brings the styles it needs first, in WordPress's order
- The `post_class` filter reaches extensions wherever `get_post_class()` runs, and is escaped where a list prints it
- A stylesheet that needs a style no extension registered is left out, as PHP leaves it
- A reply from the comments list refuses a type of note, reaction or anything but lowercase letters, digits, `_` and `-`, drops a parent that belongs to another post, and compares the unfiltered-HTML nonce in constant time, as PHP does

## 2026-12-17: Tools, Export downloads the WXR file

- `hs-admin/export?download` answers as `wp-admin/export.php` does: the `export` capability check, the screen's `content` and filters (author, category, status, dates), and `export_wp()`'s headers and file name, read from the database a statement at a time and written to the response without a write
- The file is `export_wp()`'s byte for byte for the default install and Theme Test Data at `content=all|post|page`, but for the order of terms of one name, which MariaDB answers differently on each run; a type that cannot be exported exports the posts, an unknown one every type, and the language is the acting user's locale, else `WPLANG`, else `en-US`
- Goldens recorded by `reference/export/golden.sh` from `export_wp()` over the cases of `reference/export/cases.list` hold the post IDs each filtered download has, the language for a site and a user locale, and the three files of each fixture; the filters, a category that is none (a negative one is read with `absint()`), a negative author and the types are tested against them
- The WXR generator in `hyscribe_render::export` writes the file's bytes from a plain `Export`; the hooks only plugins use are not ported
- The post types an extension registers are exported with core's (one with `can_export` off exports the posts), and a month or day `00` in a date filter is read as `strtotime()` reads it
- The file is sent as it is read, twenty posts at a time as PHP reads them, so memory holds one batch, not the file; a database error before the first byte is the 500 page, and one after it, or a batch read that takes over 30 seconds, cuts the connection before the closing tags, so the browser reports a failed download rather than keeping a short file that looks whole
- `<wp:term>` holds what `export_wp()` puts there: the terms of the taxonomies extensions register, alone, while one is registered, and every taxonomy's terms while none is; an extension's post carries its terms of those taxonomies. The `rss2_head` output has the site icon's `<image>` after the generator when a site icon is set. Both are matched against whole files PHP wrote over the default install

## 2026-12-17: Page views at once with an extension active no longer hang

- A page view that loads the active extensions holds their lock while its `init` reads the database; views that arrived meanwhile waited for that lock on the runtime's worker threads, and once they held every worker, the database read they were waiting behind could never finish, so the site stopped answering. A page view now waits for the extensions off the worker threads, as their callbacks already do
- A test serves rounds of three page views at once with the test extension active on a runtime of one worker, and fails the test run when they hang

## 2026-12-17: Theme packages install and delete from the command line

- `hyscribe theme install <file>` and `hyscribe theme delete <id>` are the theme side of the plugin commands of ADR 0024: the same signature rules (`<file>.minisig` against the registry's key list or `EXTENSION_TRUSTED_KEYS`, `--unsigned` without one, the claim's id, version and SDK as the manifest's), the same staging folder and swap, the same kept packages, now under `packages/themes/` so a plugin and a theme of one id each keep their own, and the same approval and fault record across an update. Install and delete share one code path with the plugins'
- Each command refuses the other's package by name, an id that belongs to a theme built into the binary (`hyscribe_render::theme::slugs()`, handed in so the extension host need not know them), and a package whose component does not load, leaving everything as it was. Delete reads `stylesheet` and `template` like `plugin delete` reads `active_plugins`, refuses the active theme and its parent, and deletes nothing when the database cannot be read. Neither command writes to the database, and installing never activates: its last line says to activate on the Themes screen
- Review fixes before the commands ship: the registry's revocation walks `themes/` as well as `plugins/`, so an installed theme signed by a revoked key or of a revoked version gets its `revoked` line in `origin.txt` and stops loading, and the admin no longer names a revoked theme as the one served. `theme install` prints what the theme asks for, as the registry's plugin install does, and the Themes screen shows an installed theme not yet approved with the same list and its unsigned line before it is activated; the built-in themes' markup is as it was. A theme owns no table (`[database] own` is refused for `kind = "theme"`, as it has no activate, upgrade or uninstall to make or drop one; `read` and `write` stay allowed). `packages/` is set to 0700 as `packages/themes/` is, and a `packages/themes` that is a link is refused by install and delete. Delete takes the install lock before it checks anything, and compares a kept package's kind with its id. An install clears a staging folder an interrupted swap left, after putting back the approval, fault record and upgrade marker the swap had moved (and the old folder, where the swap stopped before the new one was in), so that an approved extension does not fall back to unapproved; delete removes `.<id>.new` and `.<id>.old`. These swap and lock changes apply to plugin installs and deletes too
- A child theme is no longer served over a parent the registry revoked, or one whose `origin.txt` does not read: the site falls back to the default theme, as it does for a revoked theme, and the log names the parent and the reason once. The admin and the REST API say the same, also for a child whose parent is not installed

## 2026-12-17: The users sitemap, where author archives are on

- With `AUTHOR_ARCHIVES=on` the sitemap index lists the users sitemap and `/wp-sitemap-users-1.xml` answers, with the authors of published posts in PHP's order; with it off, the default, the sitemap stays out, as its addresses give away login names
- `/sitemap.xml` answers 301 to `/wp-sitemap.xml` under pretty permalinks, as PHP does, and no longer the index itself

## 2026-12-17: A site without its keys and salts says so

- Logging in on a site whose keys and salts are missing answered a bare 500 with nothing in the log; the service now prints one line at its start naming the keys and salts that `wp_salt()` can find in neither `.env` nor the site's options, and saying that nobody can log in until they are set in `.env`
- A login refused for want of a salt prints the same reason to the log once, on the first try and not on every one
- The line names the keys and salts and never prints a value of any of them; `SECRET_KEY` and `SECRET_SALT` stand in for the keys and the `auth` salt as they do for `wp_salt()`, and a stored option answers for the name it holds

## 2026-12-17: A picture that gets no sizes is said in the log

- A photo over `IMAGE_MAX_MEMORY` (about 26 megapixels at the default 1G, since a job counts 36 working bytes a pixel on top of the source's depth) is kept with no sizes as PHP keeps it, but left no sign; the upload now prints one line naming the picture's size, the limit that stopped it with the value in use and, for the memory, the value that would have been enough, rounded up to a megabyte, never the file name
- `codec::Error::TooLarge` carries a `Refusal` with the width, height and the limit, so the line is worded once in `hyscribe-image` where its tests cover it, and printed once per upload by `Uploads::generate`, the only place that knows both the refusal and the limits in use
- `docs/operators/configuration.md` gives the real limit in megapixels next to `IMAGE_MAX_MEMORY`

## 2026-12-17: The setup wizard hands its listening socket to the site

- Setup mode used to close its listener when the wizard wrote `.env`, and the site bound the port again after, so a request that arrived in between got a refused connection and the browser showed an empty page. Setup mode now keeps the socket as a std listener and serves the wizard on a second handle to it, which shares the queue of waiting connections; when `.env` is written the same socket is registered on the site's runtime, so the port never closes and a connection that arrives meanwhile is answered
- The socket is taken over only when `.env` names the same address setup mode listened on; another one binds afresh and the setup socket closes. A refused configuration or a stop in setup mode ends the process and closes the port as before

## 2026-12-17: A disabled theme falls back like a refused one

- A theme that is active but whose folder is gone, or that is not approved, now says so in the log: one line names the theme and the reason, said once while the reason stays the same and not on every request
- A theme disabled after three faults within ten minutes (ADR 0022) no longer answers 500 on every request: from the one after the third fault the site is served with Twenty Twenty-Five, exactly as for a theme refused when it loads, with one log line naming the theme and saying that activating it on the Themes screen enables it again, which is what the screen does: activation deletes `faults.txt` and approves the theme
- The error page of the faulting request stands as it is, the third fault's with it; a single fault never falls back. The admin counts a theme the default one serves, disabled among the reasons, so its screens name the theme served, and the page cache needs no change: error pages were never kept, and activating a theme writes the options that purge the cache

## 2026-12-17: The site serves an active plugin's public files

- `/wp-content/plugins/<id>/<file>` now answers from the installed package's `public/` folder, with the same path rules, types and `Last-Modified` and `ETag` conditional answers as an installed theme's files; both share one function from the package's folder onward
- The plugin must be approved and active, its `replaces` file named by `active_plugins`, as the runtime decides what is active: an installed but unapproved or inactive package puts nothing on the site's origin, and a port renamed from its upstream is served under its own id, not the replaced file's folder. A faulted plugin's files are still served, as PHP's web server serves a plugin's files whatever its state
- Never served: a path leaving `public/` (`..`, an encoded dot or slash, a hidden name, a link leading out), PHP source, and any file of the package beside `public/` (`hyscribe.ext.toml`, `extension.wasm`, `approved.ext.toml`, `faults.txt`, `origin.txt`)
- The limit removed from the plugin guides of `docs/extensions/`

## 2026-12-17: The widgets routes refuse before storing

- `GET /wp/v2/sidebars`, `/wp/v2/sidebars/<id>`, `/wp/v2/widgets` and `/wp/v2/widgets/<id>` answered 501 in the states where `retrieve_widgets()` would store, for a visitor too, where PHP answers its permission check first: a visitor now gets 401 and a logged in user without `edit_theme_options` 403, `rest_cannot_manage_widgets`, whatever the state, as on the Theme Test Data with Twenty Twenty-Five active
- PHP stores the widgets before it refuses, too; HyScribe stores nothing for a refused request
- The 501 stays for a user who passes that check where PHP would store, and for `OPTIONS`, whose `Allow` header runs the check before answering; the goldens `widgets-default.tsv` needed no re-recording, its refused rows matching PHP's 401 and 403 as they stand

## 2026-12-17: The Events and News widget answers without a fetch

- The Dashboard's Events and News widget stops sitting on "Loading": its two admin Ajax requests are answered instead of 501, each after the checks PHP makes in the same order (`dashboard-widgets` after the login alone, `get-community-events` after `check_ajax_referer( 'community_events' )`)
- HyScribe makes no outbound request for either, so the feed loader prints what PHP prints for both feeds with `WP_HTTP_BLOCK_EXTERNAL` on, and the events answer the error PHP sends then
- Nothing is stored; PHP would cache the widget's markup in the `dash_v2_` transient for twelve hours

## 2026-12-17: The edit context suffixes a numeric sample slug

- A post's `generated_slug` in the edit context is the number's saved suffix when the title makes a number the permalink structure would read as a year, month or day: PHP answers `1169-2` for the saved post of that name, HyScribe answered the bare `1169` because `get_sample_permalink()`'s slug never went through `wp_unique_post_slug()`'s date archive check
- The check moved from `hyscribe-write`'s save path to `hyscribe_render::permalinks::conflicts_with_date_archive`, one rule for the save and the read; the save path is unchanged

## 2026-12-17: The Privacy screen's Policy Guide tab answers

- `options-privacy?tab=policyguide` no longer answers 501: hs-admin serves PHP's `privacy-policy-guide.php` with it, the tabs with Policy Guide active, the guide text and core's suggested policy text in the copy box, the same refusal as the Settings tab for a user who may not manage the privacy options
- The suggested text stays one copy: the tab derives `get_default_content( false, false )` from the block markup the `create-privacy-page` action writes

## 2026-12-17: The weekly Site Health check runs as a scheduled job

- `wp_site_health_scheduled_check` is now one of the core jobs HyScribe runs: it runs the Status tab's own checks and stores the good, recommended and critical counts in the `health-check-site-status-result` transient, the same form the tab's save writes, so the Dashboard widget answers before anyone opens Site Health
- The job is answered by the binary itself (the HTTP crate's host, wired through a new `SiteHealth` seam in the cron module); without a host, as under the testkit, the event stays in the `cron` option for PHP WordPress

## 2026-12-17: The REST API edits an image

- `POST /wp/v2/media/<id>/edit`, the block editor's image tools, is answered: the image is read from the uploads (the folder or the bucket, ADR 0029), turned upright by its EXIF orientation, given the modifiers (flip, turn, crop; or the older `x`, `y`, `width`, `height`, `rotation` and `flip` fields, `modifiers` first) and written as `-edited` under the unique-name code, as a new attachment that keeps the original's title, caption, description and alt text unless the request gives its own, with its sizes, a `parent_image` and the `_wp_attachment_edit_root_id` of the chain; the answer is `201` with `Location`
- `hyscribe-image` gains `trim` (the rectangle `cropImage()` takes with no destination size) and `modifiers::resolve`, which walks the modifiers as `edit_media_item()` does: each crop's percentages of the size the edits before it left, PHP's rounding, a crop of the whole image skipped, the crops PHP refuses refused
- The golden `media-edit.jsonl` records 103 requests from PHP by `reference/media-edit/golden.php`, all matched

## 2026-12-17: An image turns by any angle

- The editor's turn is `RotateImage()` as the Imagick editor calls it: a multiple of a quarter turn (to within Imagick's epsilon of 1e-12 on its shears) turns the pixels in place, any other angle puts the image on the canvas Imagick makes of it, its corners turned about the centre and spanned from the pixel below the least to the pixel at the most, transparent black around, an alpha channel added (a JPEG is written without it, so its corners are black as PHP's are). The canvas matches PHP's in all 1872 recorded sizes; the pixels are bilinear, close to Imagick's elliptical filter and not equal, within the bounds ADR 0015 sets (PSNR 37 dB and SSIM 0.98 or more over the 13 recorded images)
- The canvas is checked against the image limits (sides, area, memory with the old image still held) before anything is allocated, and no angle can panic: no finite angle (`1e999`) answers PHP's `rest_image_rotation_failed`, as does a canvas over a limit
- An edit's work is bounded before any is run: at most 32 modifiers (over that, `rest_invalid_param` with `rest_too_many_items`, as a `maxItems` answers, without reading the file) and the pixels its operations make in all within 16 passes over an image at the area limit, so one request cannot hold a worker of the image pool, which the uploads share, as PHP's `max_execution_time` would stop it
- An edit reads the EXIF orientation alone, as `maybe_exif_rotate()` does, so a field the metadata reader does not port (the `XPComment` tag Windows writes) no longer stops it with 501
- A crop that starts before the first pixel or runs past the last is cut to what lies inside, as the PHP oracle answers (640 by 480, `left: -10` and `width: 50` give 256 wide, `left: 90` and `width: 20` give 64); one that ends before the first pixel leaves a single transparent white pixel, and a start at or past the last pixel fails with `rest_image_crop_failed`

## 2026-12-17: v0.2.7

- The hosting release: uploads in an S3 or Azure bucket (ADR 0029), `Cache-Control` and `CDN-Cache-Control` for a CDN in front, trusted proxies on managed platforms (ADR 0031), the database from `DATABASE_URL`, and `hyscribe install` for a site without a browser
- Fixed from reports: posts with shortcodes, embeds, feeds and comment blocks open in the block editor and the REST API; posts are edited on a site whose theme HyScribe does not have; a renamed post's old address redirects; the REST index lists its routes; Add New Media ends with its thumbnail; posts of X are embedded again; leaving the editor releases the post
- Memory stays bounded under load: at most two uncached requests a CPU are answered at once (ADR 0028)
- `DB_EXTENSION_USERS` is off by default
- The releases no longer say they are not production ready

## 2026-12-16: Posts of X are embedded again

- `publish.twitter.com`, the endpoint WordPress asks for posts of X, redirects to `publish.x.com`, which the allowed hosts did not hold, so a post with one showed its address alone; that one redirect is allowed now (ADR 0019)
- An embed whose redirect leaves the allowed hosts was asked for again on every page view, which made each view wait for the other site; the refusal is kept in memory for an hour, and nothing is written, as PHP would follow the redirect

## 2026-12-16: Leaving the editor drops the post lock

- The Ajax action `wp-remove-post-lock`, which the block editor posts when a writer leaves, answers now instead of 501: it sets the post's `_edit_lock` to run out in five seconds, so another writer can soon open the post without taking it over, and only while the row still holds the lock the browser sent, as PHP does

## 2026-12-16: The REST API renders shortcodes, embeds and feeds

- Posts with core's shortcodes, a URL on a line of its own, `[embed]`, the embed, RSS, login and comment blocks or duotone are read, listed, opened in the block editor and saved through the REST API with PHP's `content.rendered`, where each answered 501. The same code renders them as on a page, under the same outbound rules: nothing is fetched with `HTTP_OUTBOUND` off, and shadow mode writes no cache
- The front end gains what that needed: the `[playlist]` shortcode with its scripts, `[embed]`, players for the URLs of audio and video files, and embeds in synced patterns and templates where PHP runs them
- Content renders for the user the REST request acts for, so a log out link or a user's own held comment shows as PHP shows it
- A password protected post's comments, excerpts and class show in the edit context, or with its password given, where `check_password_required()` lets it go without one
- The latest posts block's excerpts use the oEmbed cache of the post listed, also on pages
- The block renderer answers for the RSS and login blocks
- An embed of one of the site's own pages that PHP has not cached still answers 501 ([what is not supported](docs/operators/not-supported.md))
- The goldens `rendered.tsv`, `rendered-ttd.tsv` and `pages-rendered.tsv` record PHP's answers as a visitor and each role

## 2026-12-16: An upload on Add New Media ends with its link

- The uploader's follow up request for the finished item (`async-upload.php` with `attachment_id` and `fetch=3`) is answered as PHP answers it: the thumbnail or the type's icon, the title and file name, and the Edit and Copy URL links, for every kind of attachment and for a user who may not edit it. Before, it answered 501 and the item stayed on "Crunching"
- The old uploader's media item forms (`fetch` of 1, 2 or any other value) still answer 501

## 2026-12-16: The REST index answers

- `GET /wp-json/` (also `/?rest_route=/`) no longer answers 501: it lists `namespaces` and `routes` as PHP WordPress 7.2 does, leaving out the routes HyScribe does not serve, and adding those an extension registers; the namespace indexes leave them out too, so a client that discovers the API from it finds routes that work
- The list of served routes is the table the router dispatches by (`routes::served`), and a test checks every listed route has all its endpoints
- `authentication` stays empty on HTTPS: the application passwords need an authorization screen HyScribe does not serve

## 2026-12-16: A post's old address goes to its permalink

- `wp_old_slug_redirect()` is ported with `_find_post_by_old_slug()` and `_find_post_by_old_date()`: a 404 for a `name` that a post of the type once had (`_wp_old_slug`, narrowed by the year, month and day of the address, or by `_wp_old_date`) answers 301 to the post's permalink, with `page/N` or `embed/` kept and the query string dropped, before the 404 guess of `redirect_canonical()`. Pages (hierarchical), feeds and other post types are left alone, as PHP leaves them
- The filters `old_slug_redirect_post_id` and `old_slug_redirect_url` run under their names; the address is kept on the site's own host
- PHP's lookup ignores the post's status and sends a visitor to a draft's `?p=` link: HyScribe sends no redirect for a post the user may not see (draft, private, scheduled or trashed for a visitor), so a 404 does not tell that such a post exists. Published and password protected posts redirect as in PHP

## 2026-12-16: Memory under many requests at once is bounded

- HyScribe answers at most two requests a CPU at once (no fewer than 8, no more than 64); the others wait their turn within the request time limit. Cached pages and static files take no turn (ADR 0028, amended)
- Before, the Linux release binaries started hundreds of threads under 50 uncached requests at once, and mimalloc kept the memory of each

## 2026-12-16: The block editor opens on a site whose theme is not here

- Add Post, Add Page, Edit Post and Edit Page open and save on a site whose active theme is neither built in nor installed, which answered 501 before. The editor uses the theme the front end serves the site with (Ipsum's settings, styles, templates and patterns), and writes nothing for it: no global styles post, no theme mods, and the `template` and `stylesheet` options stay the site's own, as does each post's own `_wp_page_template`
- The Themes screen and the Dashboard already say the theme is missing, as PHP does. The Site Editor stays refused on such a site, now with a page that says why

## 2026-12-16: The switch back with uploads in a bucket is tested, and deletes reach every file

- The switch-back suite has a bucket mode: HyScribe writes its uploads to an object store, then PHP WordPress with Human Made's S3 Uploads serves the same database and bucket, uploads the same files for a comparison of the metadata, URLs and REST answers, and deletes every attachment
- It found that deleting an attachment left its original file in the bucket; the uploads folder itself, as the folder a file must be in, now counts as one (ADR 0029)
- On a site without month folders, deleting an attachment left its sizes and backups in the uploads folder; they are deleted as PHP deletes them
- In proxy mode an upload answers 503 with `Retry-After` while the object store cannot be reached, not 404, which a CDN may keep

## 2026-12-15: The pretty permalink pages are compared by hash

- The golden of whole pages under pretty permalinks keeps each page's SHA-256, as the Theme Test Data pages do, and shrinks from 55 MB to under 200 KB. The recorder keeps the pages themselves under `target/` for reading a difference; embed pages, whose random draws the test masks, stay whole

## 2026-12-15: Redirects under a home URL in a folder keep the folder once

- With the home URL in a folder, the redirect that cleans a query (`/blog/?p=1.`) and the one from `feed=rss` to `feed=rss2` repeated the folder; every canonical redirect now starts from the home URL without it, as PHP's do. `/index.php?feed=rss` reaches the RSS2 feed in one redirect, not two. Thirteen more of PHP's answers are in the goldens

## 2026-12-15: The About screen's Privacy tab says what HyScribe sends

- The Privacy tab's text is HyScribe's own: WordPress's says the site may send data to WordPress.org, which HyScribe does not do. It names what the server does contact: the fetches behind `HTTP_OUTBOUND`, the plugin registry, the mail relay, and Gravatar from the viewer's browser
- The rest of the page stays PHP's, and the tests state the difference against the golden

## 2026-12-15: The About, Connectors and Fonts screens stop wearing WordPress's copy as HyScribe's

- The About screen and its tabs keep WordPress's name for WordPress's own copy, and a line under the tabs says HyScribe serves WordPress 7.2 and that the release notes are WordPress's; the release badge and the sentence that the admin feels faster are gone
- The Connectors screen names its providers in plain text: a style rule hides the logos the bundle draws, and WordPress's logo behind the AI plugin callout
- The Fonts and Connectors screens' browser titles end in HyScribe, through the wording the boot module gets before it starts
- The tests state each difference from PHP's page against the golden

## 2026-12-15: Extension database accounts are an opt-in

- `DB_EXTENSION_USERS` defaults to `off` (ADR 0025 amendment): per-extension database accounts stay available with `auto` or `on`, and the SQL checker with the manifest's grants is the limit of an extension's statements without them
- Accounts an earlier `auto` made are not dropped at start; the start log says how many remain and how to drop them, and `hyscribe plugin delete` still drops its extension's account
- README, the roadmap and the deployment notes no longer present the accounts as a feature of the extension runtime

## 2026-12-14: A CDN in front, replicas, cron from a scheduler

- `CDN_CACHE_TTL` (unset by default) adds `Cache-Control: public, max-age=0, s-maxage=N` and `CDN-Cache-Control: max-age=N` to exactly the answers the page cache keeps, with the cache on or off: one decision of the request and of the answer, shared with the cache, never a request with a login, post password, settings or commenter cookie, an answer that sets a cookie, a status other than 200 or anything but a visitor's page, posts feed or sitemap ([ADR 0027](docs/adr/0027-page-cache-on-disk.md) amendment). HyScribe purges no CDN
- `docs/operators/replicas.md` says what several replicas on one database keep apart (the object and page caches, sessions, login limits, uploads), how to run `hyscribe cron run` from a scheduler with `DISABLE_WP_CRON`, and how many database connections a process opens, which TLS mode suits a database reached over a network and what a request answers when the database is away
- Tested: `hyscribe cron run` waits for a held `doing_cron` lock and exits 0, and takes one left over a minute ago; a site whose database goes away answers the database error page within the pool's five second wait and serves the next request once it is back. `/wp-cron.php` over HTTP still answers 501

## 2026-12-14: Trusted proxies on managed platforms (ADR 0031)

- `TRUSTED_PROXIES` takes `private`: loopback, RFC 1918, `100.64.0.0/10` and `fc00::/7`, IPv4-mapped forms matched as IPv4, link-local left out, for a proxy whose private address changes. Off unless named
- The address is read as before: the last `X-Forwarded-For` entry from a believed peer, the peer itself otherwise; a public peer cannot name an address, tested at each range's edge and through the login limits, and a test checks that no other code reads a forwarding header or the connection's peer
- The start log and `hyscribe config check` warn that the port must be reachable only through the proxy, and name a `BIND_HOST` outside the private ranges

## 2026-12-14: Configuration from a platform's environment, and a site made without a browser

- `DATABASE_URL` from the process environment fills the `DB_*` keys nothing else sets (an explicit key wins, the value is never printed), `BIND_HOST=::` listens on IPv6 and IPv4 together where the system allows it, and `PORT` is read from the environment as before (ADR 0005 amendment)
- `hyscribe install [--if-missing]` creates a new site from `INSTALL_*` keys and `WP_HOME` with the setup wizard's install, so it writes the rows PHP's `wp_install()` leaves; with `--if-missing` an existing install is left alone and the exit code is 0

## 2026-12-14: Add Plugins live search and card icons

- With `EXTENSION_BROWSER_INSTALL=on`, the search box of Add Plugins lists as you type: `admin-ajax.php`'s `search-install-plugins` answers over the same index as the screen's own search, with PHP's checks (the `updates` nonce, then `install_plugins`) and its JSON, matched byte for byte (nonces masked) against `reference/plugin-install/golden.sh`
- A search term is no longer decoded a second time before it is matched, as PHP 7.2's list does not
- Each card shows HyScribe's mark as its icon in place of an empty address, which a browser showed as a broken image; PHP prints whatever icon address `plugins_api` gives and has no icon of its own to fall back to

## 2026-12-14: Object storage for uploads (ADR 0029)

- Decided: uploads can live in an object store, chosen with `STORAGE=local|s3|azure`, following Human Made's S3 Uploads so the database stays what PHP WordPress with that plugin reads: the same keys and URLs, nothing new written
- The S3 API (one client for AWS, R2, B2, Spaces, Wasabi, MinIO and Google's interoperability API) and Azure Blob; static keys or the host's role; public URL mode and proxy mode; signing written in HyScribe, no cloud SDK crate
- Plugins' and themes' assets stay on the local disk
- Built: the store clients and their signing in the `hyscribe-storage` crate (S3 API and Azure Blob, tested against MinIO and Azurite pinned by digest, started by `db.sh up` with `HYSCRIBE_MINIO=on`), the uploads over a store trait with the folder and the bucket behind it, public URL mode (a 301 for the old paths, `upload_url_path` for every URL made) and proxy mode (chunked ranges, bounded reads), `storage check`, `push`, `pull` and `verify`, the host's role as credentials, the read only status in Settings, Media, and a page cache flush when the public URL changes
- Hardened after review: a read from the bucket holds one of 32 permits only while it runs and a client that stops reading is cut off; a size that cannot be put is left out of the metadata and the original and its row stay, as PHP does for a size it cannot write; an image's size is read from the first 64 KiB of the original; `storage check` puts its probe twice and fails when the store ignores `If-None-Match`; personal data exports stay in the uploads folder and are served from it in both modes; `storage pull` makes folders one at a time without following a link and writes to a new file with a name of its own; text a store supplies is written out before it is printed, and a request's debug output holds no credential or signature

## 2026-12-15: Extensions' post types and taxonomies served on the front end

- The rewrite rules generator takes an extension's rules, post types and taxonomies in the order registered: post type archive rules among the top rules, then the permastructs after core's taxonomies', as `WP_Post_Type::add_rewrite_rules()` and `WP_Taxonomy::add_rewrite_rules()` add them; their query vars are public query vars
- Their posts, archives and term archives are routed by a module of their own before core's singular and list routing, and render through the same pages: the archive kinds are new variants of the render crate's `Archive`, so titles, body classes, feed links and the conditional tags follow them
- Links come from the render crate's `Site::post_types()` and `Site::taxonomies()`, which the live site answers from the registrations; under plain permalinks an extension's post links read through the site, as its plain link is its query var
- A hierarchical type's posts are found by their path of names as `get_page_by_path()` finds them (the type's query var goes to `pagename`, `name` stays flat), a missed name is guessed as `redirect_guess_404_permalink()` guesses it, and a user who may edit a draft of a type previews it
- Bounds for a sandboxed extension: at most 64 post types and 64 taxonomies, a name registered again replacing the first in its place, and rewrite slugs and string `has_archive` limited to 128 characters of letters, digits, `_`, `-`, `/` and `%tags%`; the fuzz target `ext_type_args` reads the arguments
- A publicly queryable type without `has_archive` lists its posts for `post_type` as the blog does, not as an archive; a query var that is one of core's own is left to core; a feed's last build date covers the public types of extensions; a single asked by ID sends `feed=rss` to `feed=rss2` as PHP does; a term's path by its query var is taken by the rewrite's own `hierarchical` flag; and the queried object of a post type archive carries its label, `has_archive`, `hierarchical` and `public`
- A taxonomy's query var holding a list is parsed as `WP_Query` parses it: `a+b` is one clause for each term (all of them), `a,b` one clause of the terms, sorted, so a term that is not found only drops out of it (the queried object is the first term, and a request with no object and no posts is a 404), a hierarchical taxonomy adds the children, and `is_tax( 'post_format', 'post-format-aside' )` on a format archive answers as PHP does. A post type or taxonomy registered by two extensions keeps the later registration in the first one's place
- Golden: `reference/catalog/golden.sh` (`catalog.tsv`, `catalog-rules.tsv`)

## 2026-12-15: Extensions' roles, pages and terms

- An extension's own roles may hold WordPress capabilities its manifest declares under `[roles] core_capabilities`, approved on the Plugins screen, never more than an editor's without `unfiltered_html`, plus `level_8`, `level_9`, `list_users`, `edit_theme_options`, `import` and `export` (ADR 0022 amendment)
- An extension creates pages when it activates or upgrades, under `[capabilities] core_posts`, written as core writes them
- An extension writes the terms of taxonomies it registers: `wp_insert_term()`, `wp_update_term()`, `wp_delete_term()`, `wp_set_object_terms()` and `tax_input` on a new post of its own type, through a new `terms` interface

## 2026-12-15: The main query's hooks for extensions (ADR 0033, proposed)

- `pre_get_posts` and the clause filters `posts_where`, `posts_join`, `posts_orderby` and `posts_clauses` cross for the main query of list pages and feeds, with a new `main-query` interface at the end of the SDK 0.9 world
- Clauses are typed, never SQL text: a join is a derived table over one of the extension's granted tables, checked by ADR 0025's checker under its grants; conditions bind their values; an order replaces core's. A clause naming a join that never comes makes the query find nothing, as a failed SQL query does in PHP
- Checked against PHP 7.2 with WooCommerce's catalogue changes made by the test plugin and the test extension

## 2026-12-14: Uploads written into the folder that was checked

- On Unix, an upload is written into the folder that was checked: the folder is kept open once it is made and checked, and the listing that numbers the file's name, the temporary file, its mode and its final name all work in that open folder, never by path again
- On Unix, an image's sizes are written into its upload's folder, opened and checked again the same way, and an upload discarded after a later step fails is deleted from it the same way; a link in that folder's place stops both
- The temporary file's name has a random part, and the name is removed only while it still names the file written, never another writer's file
- A file in the uploads that is not a regular file, a FIFO among them, is neither served nor read for an image's size, and is opened without waiting on it
- The uploads folder itself, and the folders above it, may still be links

## 2026-12-14: v0.2.6

- The WordPress 7.2 release: HyScribe serves and is checked against WordPress 7.2, stays compatible back to 7.0, and upgrades a `db_version` 61833 database to 64486 from hs-admin's Database Update Required screen or with `hyscribe upgrade`, writing what PHP's upgrade writes
- Ipsum, 7.2's default theme, is built in; sites upgraded from 7.0 or 7.1 keep Twenty Twenty-Five
- hs-admin has 7.2's About, Credits, Freedoms, Privacy, Contribute, Fonts and Connectors screens; the Connectors screen counts an installed extension as the plugin it stands in for
- Extensions schedule WP-Cron events, read granted options in `init`, read the page context on `template_redirect` and in REST requests, read user meta through `[users] meta`, and query posts by `cat` and `tag_id` and terms by `parent`; the guides of all eight languages cover these
- Every folder and file an installation writes gets an explicit private mode
- The screenshot comparison refuses outside servers on both sides alike, so a Gravatar avatar answering late no longer shows in a picture; CI keeps its coverage report when the 100% gate fails
- The release archives carry WordPress 7.2's `license.txt`, and the Windows build unpacks the pinned classic themes with its own `tar`

## 2026-12-15: Capability assignment decided, SDK 0.9's grant items

- ADR 0032 accepted: the site's owner approves or refuses each grant item of a plugin on install, activation and update, changes them later from a screen of each plugin, and chooses which roles hold a plugin's own capabilities, written to `{prefix}user_roles` as `WP_Roles` writes them. Plain hooks are one item and sensitive hooks one each; a package of an SDK before 0.9 has every item optional but its limits; the administrator's password is asked on every approval and role grant, never on a refusal
- SDK 0.9 (`hyscribe:sdk@0.9.0`) adds no call: its manifest may name under `[extension] requires` the grant items it does not run without, each an item the manifest asks for, else the package is refused. `hyscribe_ext::items` names every item of a manifest, the mandatory ones (`requires`, and `limits` when it asks for more than the defaults) and the grants that run once a set of items is approved

## 2026-12-12: Folders and lock files stay in place

- Upload folders are made only inside `uploads/`: each one is made and opened from the folder above it without following a link, so a parent reference, a link or a file in place of a folder is refused, and only the folders made there are given their parent's mode
- The object cache's writer lock and the plugin install lock are opened without following links, and are never replaced

## 2026-12-12: Goldens re-recorded from WordPress 7.2, getID3 1.9.28, random bases

- The classic theme goldens (`classic-head-*`, `theme-tags-*`), the extension content reads over Theme Test Data and the extension REST routes are recorded again from PHP 7.2; the getID3 golden is recorded from the 1.9.28 that 7.2 ships
- getID3 1.9.28 no longer stops on a file too small for the tags it looks for: MIDI, AAC, MPEG video and WAVE files of any size read as the larger ones do, so the 512 byte floor of the audio and video readers is gone and 63 more golden files are read as PHP reads them; the ID3 and MP3 sanitising of titles follows the kses of 7.2
- The random content rules take `category_base` and `tag_base` as `get_option()` answers them (`_wp_filter_taxonomy_base()`: no leading or trailing slash), so a base saved as `/topics` gives `random/topics/` and not `random//topics/`
- The category and tag permastructs take the same filtered bases (`/sections/` is `sections/%category%`, not `sections//%category%`), and `reference/rewrite/rules-golden.php` gives them as the database holds them, so `get_option()` runs its own filter over them: the rewrite rules golden is recorded again

## 2026-12-12: REST goldens re-recorded on 7.2, synced patterns take an author

- Synced patterns (`wp_block`) support `author` in 7.2, so their create and update accept it as posts do (`POST /wp/v2/blocks` with an `author`, as a user who may assign authors)
- Re-recorded from fresh 7.2 databases: the themes list (six themes with Twenty Twenty-Two pinned), `theme-writes`, the REST write oracle (`rest-*`), the Theme Test Data posts, the uploads routes and url-details (`WP-URLDetails/7.2`); a footnote's `<script>` content is dropped by the 7.2 sanitizer

## 2026-12-12: Core block renders of WordPress 7.2, part two

- The image lightbox renders as 7.2 does: the directives, the per-image state (`core/image` metadata keyed by a `uniqid()` id), the `image/view` module and the dialog printed once in the footer, ahead of the router markup when no router region came first; a gallery adds its own context and labels. The Interactivity API's config is printed with its state
- A gallery of a theme supporting `disable-layout-styles` has no gap or flex styles, and the layout support leaves its container styles out for such a theme; the site answers `theme_supports()` from the running theme
- The cover block's embedded video background asks `wp_oembed_get()`, which only reaches hosts the embed block may and only when outbound requests are on, adds the provider's background parameters and replaces the embed figure; a failed fetch or a private address leaves the saved content
- Goldens: `image-lightbox.tsv`, `gallery-disabled.tsv`, `cover-embed.tsv`, with test site pages for the embeds in `reference/url-details`

## 2026-12-12: A render fetches ten embeds at most

- The cover block's embedded video background fetches at most ten embeds in one render, where PHP fetches every one: a page of covers with distinct URLs no longer makes the site fetch without end, and no longer cycles the in-memory cache of fetched embeds. The ones past the ten keep their saved markup, as when outbound requests are off; an embed the site kept costs nothing and a fetch that was off is not counted. This differs from PHP on purpose, for the site's safety (security over parity)

## 2026-12-12: Gallery dynamic content and random order, a linear embed scan

- A gallery with `dynamicContent` builds its images at render time as 7.2 does: the attachments of the post (images only, at most 100, newest first or by title, either way), each rendered as an image block with the gallery's size, aspect ratio, link target, lightbox and raw caption, in the gallery wrapper the block supports give. With nothing to show it renders nothing. `randomOrder` shuffles the image figures after the styles are made, and the gallery's responsive rules follow the breakpoints of the theme's `viewport` setting
- The figure scan of the cover's embedded background and of the shuffle is one scanner whose cost grows with the text, not its square: the class is looked for inside the opening tag, and an opener with no class or no closing tag rules out the openers that follow
- The embeds a block fetches are kept in memory by the site, by the md5 of the home, URL and size, for an hour and at most 256 at a time, a failed fetch too, so a render no longer fetches each time; nothing is written to the database
- Golden: `gallery-dynamic.tsv` (190 cases over the Theme Test Data; the order of a shuffled gallery is random, so both sides sort the figures)

## 2026-12-11: REST API follows WordPress 7.2

- Comments: the `reaction` type (a note's reaction, stored as the emoji's hex key, approved, pinned to the current user, never edited, removed by its author unless the thread is resolved), `reaction_summary` on notes, the `status` parameter as a list, `minimum` 0 on `parent` and `post`, a note's replies checked to be notes of the same post, the trash action link, and reactions left out of comment queries and counts unless asked for; trashing a note trashes its reactions and deleting one deletes them
- Posts, pages and attachments: the `action-trash`, `action-set-homepage` and `action-set-posts-page` links, attachments' `edit_root` and `edit-root` link, and deleting an attachment clears the edit root it was
- Settings: `page_for_privacy_policy`, set only by a user who manages privacy options; revisions' `meta` holds the revisioned keys, which core registers for the `footnotes` of posts, pages and synced patterns, and synced patterns now carry `author`; CORS honours the methods a response names; a media upload naming a `url` answers 501; `absint()` caps what overflows at the largest integer, so a page past it reads as the empty page of terms, comments and search while users keep the offset PHP casts, and a note's move is checked on the update, not in the `Allow` header
- The REST route data (`rest-routes.json`, `rest-descriptions.json`, `rest-settings.json`, `rest-post-types.json`) is exported from WordPress 7.2

## 2026-12-12: Comment reactions and the 7.2 test fixture

- Every read of comments leaves out reactions as well as notes, as PHP 7.2 does: the comment template, the held comments of a commenter, the comment feeds, the latest comments, the counts and pending counts, the comments list and a comment's replies. The last modified date of the comments leaves both out too (a 7.2 change)
- `reference/comment-types/golden.sh` records the reads over comments of every type and status; the writer's test replays it
- The tests that read the default install without caring about an upgrade run over the fresh 7.2 install with Twenty Twenty-Five (`TEST_INSTALL`); only the database upgrade tests start from `7.1.3-upgraded-7.2`
- The cron test's lock follows the 7.2 fixture's

## 2026-12-11: Ipsum, WordPress 7.2's default theme

- A site without a theme of its own is served with Ipsum (`theme::default_theme()`, `DEFAULT`); Twenty Twenty-Five stays embedded for the sites upgraded from 7.0 and 7.1, which keep it
- What Ipsum's `functions.php` does in code is ported: its block bindings source `ipsum/comments-cta` (the comments link, "Join the conversation" or "Be the first to comment" with the post title for screen readers, nothing when comments are closed), the Search block's ARIA label support from its `block_type_metadata` filter, and its sidebar template types from `default_template_types`; the source and the types exist only while the theme registering them is active
- The theme export now carries the block types a theme's filter changes and the `html5` types its support lists (`navigation-widgets` for Ipsum), so `current_theme_supports( 'html5', 'navigation-widgets' )` answers as PHP does; the four bundled themes and the fixture child were exported again, which also corrects the site address in the patterns of Twenty Twenty-Five and Twenty Twenty-Four
- The navigation block renders a custom overlay (`overlay` names a template part of the theme, as `slug` or `theme//slug`): its blocks fill the overlay container, close buttons take the close directive, images get `fetchpriority="low"`, and the container loses the default overlay's colours; navigation blocks inside it are plain lists
- The `fitText` typography support adds `has-fit-text`, its directives and the script module; a comments block whose callback decides alone (no post, closed without comments, legacy) renders none of its inner blocks, as `skip_inner_blocks` does
- Admin variants over Ipsum (`ip7`) join the Themes screen, Dashboard, site editor and Site Health goldens
- Recorded from PHP 7.2 with Ipsum active: its pages over the default install and the Theme Test Data, its theme, template, template part and block type routes, its files, the theme supports, the Search block, the comments source, and its variant of the Themes screen, the Dashboard, the site editor and Site Health

## 2026-12-11: The kses HTML API sanitizer

- `wp_kses()` runs WordPress 7.2's HTML API sanitizer, `wp_sanitize_html_kses()`, unless the `wp_kses_force_legacy_parser` filter returns true, as PHP 7.2 does; the legacy parser stays beside it; the filter reaches extensions through `apply_filters()`, after core's `__return_false` at priority 10
- A new oracle, `reference/kses-modes/golden.sh`, records `wp_kses()` in both modes over the post, data, comment, biography and empty lists and two lists of its own; a new fuzz target, `kses_html_api`, checks that the sanitizer's output holds only the tags its list allows and no event handler
- Block attribute strings inside block delimiters are sanitized again one level deeper; past eight levels a string becomes empty, where PHP would run out of stack first
- `safecss_filter_attr()` allows 7.2's new properties: `background-clip` with its WebKit companions, `text-shadow` and the anchor positioning properties
- The legacy parser's block attribute filtering differs from PHP 7.2 only where 7.2's rewritten block parser does

## 2026-12-11: The extension host on WordPress 7.2

- `wp_kses_force_legacy_parser`, the 7.2 filter that picks the sanitizer, is a sensitive hook (ADR 0022 amended): an extension needs the sensitive grant to attach to it; `wp_upgrade`, `after_db_upgrade` and `wp_inline_script_attributes` reach extensions under their WordPress names
- The save hooks, the Plugins screen, the extension's admin pages, front end URLs, reads, content and REST routes were re-recorded from PHP 7.2 with the plugin the test extension stands in for, which loads unchanged; only the rewrite rules (the random rules, no sitemap stylesheets), 7.2's block styles and the version texts differ

## 2026-12-12: The front end follows WordPress 7.2

- The front end's goldens (pages of the default install and of the bundled themes, titles, authors, comments, site edits, pretty permalinks, attachment and duotone pages, loaders, files, private views, the toolbar, previews, comment posts, lost password and confirmation links) are recorded again over the 7.2 fixture with its pinned dates, so `?m=2026102` is October 2026's archive as PHP 7.2 answers it
- `absint()` caps a finite float beyond the integers at `PHP_INT_MAX` (7.2), so `?paged=9223372036854775807` asks for an offset no post has and is a 404 as PHP's
- Atom feeds print `xml:lang` before `xmlns:thr`, as 7.2's namespace helper does
- The post excerpt block puts no space before an empty or absent more link, and none before the more link of an empty excerpt
- The stylesheets of the comments pagination next and previous blocks and of the query no results block are printed with their blocks; `jquery-migrate` is 3.6.0
- The bundled themes' pattern exports name the oracle's address as the other exports do

## 2026-12-12: The About, Fonts and Connectors screens

- hs-admin answers `about`, `credits`, `freedoms`, `privacy` and `contribute` for every signed in user as PHP 7.2 prints them, `freedoms?privacy-notice` redirects to `privacy` with a 301, and `font-library` and `options-connectors` print the boot package's mount point, start script, route modules and preloads for who may edit theme options or manage options. Credits show the page PHP prints without the wordpress.org lists, as for a site with no outbound HTTP, since this server asks nobody for them. Update WordPress stays the refusal PHP gives where file changes are off.
- Connectors lists Akismet and the three AI providers with the stored key's presence and the extension standing in for each provider's plugin file; the environment and constant key sources are not read.
- The import map lists the entity action and field modules whenever the editor script is loaded, in the order the classic scripts are traversed, and the screen reader module with its live regions prints on every admin screen that loads it; each boot screen preloads the modules its routes import.
- The screen options of the dashboard and the attachment screen show the 7.2 reordering checkbox from the user's `meta_box_reordering` option, every admin body gets `meta-box-reordering-disabled` when it is off, and the `meta-box-reordering` Ajax action saves it (write golden `admin-ajax-meta-box-reordering`). Goldens: `reference/about/golden.sh`, `reference/writes/golden.sh`.

## 2026-12-12: The admin screens' 7.2 markup

- The dashboard, comments and media screens print `list_args` as 7.2 does, the media frame and its templates (title id, "Close", aria-disabled paging), the uploader script, the profile (heading, described-by ids, the pending email notices, the application passwords hint and row headers), General and Reading settings (blank line, RSS and visibility fieldsets, the pending admin email notices) and Media settings' full-width cell
- The Appearance menu lists Fonts before Customize, the Themes screen lists Ipsum with its own screenshot extension and prints the theme overlay as 7.2 does, the block editor's settings carry `autoAttachMediaEnabled` and the core/icon binding, and a theme without `theme.json` loads the classic layout styles
- The `pages` and `appearance` goldens were recorded again on the pinned fixture (a post's date is the install date, not the test day, and the auto-update message is masked)

## 2026-12-11: Core block renders of WordPress 7.2, part one

- The gallery, cover, video, icon, button, avatar and search blocks render as 7.2 does, matched against goldens recorded on the 7.2 oracle (`reference/gallery`, `cover`, `video`, `icon`, `button`, `search`, `core-blocks`, `attachment-image`), each with new cases for what 7.2 changed
- Cover and video enqueue their new view modules where PHP does, from the render path

## 2026-12-11: WordPress 7.2 subsystems

- The entity actions and fields registries, the view config and the Abilities API answer as PHP 7.2 does: their definitions are exported from the oracle (`entities.json`, `abilities.json`) and the routes replay goldens recorded for a visitor and each role
- Abilities: the list filters (`category`, `namespace`, `meta`, `has_required_capabilities`), required capabilities, the run route with `data_processing` off (so `_fields` leaves a result unchanged), the core abilities for the site, the current user, settings and users, and the content query (statuses, authors, parents, slugs, ids, fields and pages, over posts and pages of every status), a list of user names for the users query (`login__in`), and a theme's ability registered while the theme is active; the PHP environment and running Ipsum's design guide stay refused (501)
- `rest_validate_value_from_schema()` and `rest_sanitize_value_from_schema()` handle `anyOf`
- The block editor's preloads add the view config of the post type and the entity actions and fields of the post types the page edits, in the order PHP lists them
- The icon and icon collection routes (`/wp/v2/icons`, `/wp/v2/icon-collections`) answer for the public collections; an icon of a non-public collection, such as the admin one, is not found. Schema `pattern` accepts a leading `^` and a trailing `$`
- The REST index answers `generate_animated_image_subsizes` with the other client-side media settings, and the block editor no longer preloads the post author's user
- Icon registry data re-exported: `icons.json` holds every registered icon, `icon-library.json` the collections (with the `public` flag) and each icon's keywords
- The 7.2 AI client (embeddings) adds nothing a default install exercises: no routes, no outbound calls

## 2026-12-11: The Interactivity API's each and router region directives

- `data-wp-each` renders a template's inner markup after it for each item of a list, and `data-wp-router-region` is processed, as `WP_Interactivity_API` 7.2 does; markup using them is no longer left unprocessed
- A query block with enhanced pagination now enqueues its view module, marks its pagination links and numbers for the client router, and its first router region adds the router's state, loading bar styles, footer markup and messages, with the `@wordpress/a11y` live regions that module loads
- Checked against PHP 7.2 on 93 new cases of `reference/interactivity/golden.php` and four pages of `reference/router-region/page-golden.sh`

## 2026-12-11: Notes in the trash follow WordPress 7.2

- Trashing a note takes its approved reactions with it at any depth, and a top level note records the replying notes it took as `_wp_trash_meta_children`; restoring the note (`wp_untrash_comment()`) brings back each recorded reply that is still a note replying to it in the trash, while `wp_unspam_comment()` stays as it was; deleting a note deletes its reactions of every status, and the comment count of a post leaves notes and reactions out
- The scratch database of the writing tests (`wordpress_saves`) is the 7.2 install `db.sh up` loads, the fixture the goldens are recorded on, in place of the upgraded 7.1.3 install; the write goldens of the posts, cron, comments and save hooks tests are re-recorded over it by `reference/writes/golden.sh` and `reference/save-hooks/golden.sh`

## 2026-12-11: The database upgrade to WordPress 7.2

- ADR 0003 amended: HyScribe writes what PHP 7.2's upgrade writes (`wp_random_base`, the unused options deleted, `db_version` 61833 to 64486, `db_upgraded`), never a table change
- hs-admin shows Database Update Required (`/hs-admin/upgrade`, `wp-admin/upgrade.php`'s steps) and sends every admin screen that posts nothing there while the database is at 61833; the next admin page after it flushes the rewrite rules and clears `db_upgraded`, as `admin.php` does; `hyscribe upgrade` does the same from the command line; the service never upgrades on its own
- Writes are accepted at 61833 and 64486; after the upgrade switching back needs PHP WordPress 7.2 or later
- New installs write 7.2's rows (`wp_random_base`, `db_version` and `initial_db_version` 64486, the default theme `ipsum`); `wp_random_base` is sanitized and untrailingslashed like the taxonomy bases
- The test database is now the 7.1.3 install after PHP 7.2's upgrade (`fixtures/default-install/7.1.3-upgraded-7.2`), checked against PHP by `reference/upgrade/golden.sh`; the 7.2 install is a fixture too

## 2026-12-11: dbDelta follows WordPress 7.2

- The `dbDelta()` port of ADR 0025 reads `INTEGER` as `INT` and, on MariaDB and on MySQL before 8.0.17, takes an integer type written without a display width as equal to the width the server stores (tinyint 4 and 3, smallint 6 and 5, mediumint 9 and 8, int 11 and 10, bigint 20, signed and unsigned), so a repeated call no longer alters those columns, as in WordPress 7.2
- `delta.tsv` and `delta-mysql.tsv` re-recorded over PHP 7.2 on both engines, with a case of bare, aliased and changed integer columns

## 2026-12-11: WordPress 7.2 admin loaders and inline scripts

- `load-styles.php` and `load-scripts.php` answer 410 with a line of plain text, whatever the query or method, as 7.2's do; the admin and login screens print each style and script as its own tag, so the asset printer no longer concatenates
- The admin header and footer print their scripts as inline script tags (`addLoadEvent()`, the globals as `Object.assign( window, ... )`, the `no-js` swap and `wpOnload`), `wp-view-transitions-admin` joins the styles after the colours, and the render-blocking `expect` link prints first in the head
- `wp_prefetch_admin_assets()` is ported: the Dashboard and the post lists prefetch the block editor's styles for users who can edit that post type, and every login screen prefetches the admin's assets (the editor's too when `redirect_to` opens the block editor) when the destination is this site's admin; the `wp_prefetch_admin_assets` filter applies
- The compression test is gone with 7.2's: the footer prints none and `wp-compression-test` is an Ajax action nothing answers
- `settings_errors()` prints through `wp_admin_notice()`, notices put the class before the id as 7.2's tag builder does, the login notices follow, the Remember Me toggletip gains its hint, and a failed upload prints 7.2's notice and inline script

## 2026-12-11: WordPress 7.2 block supports and theme.json

- theme.json and the style engine follow 7.2: text shadow presets (`typography.textShadow`, `--wp--preset--text-shadow--<slug>`, `has-<slug>-text-shadow`), the `background.backgroundClip` style with its vendor prefixed declarations, the `label` element, `:required`, `:user-valid`, `:user-invalid` and `::placeholder` states on text inputs and `:hover`, `:focus`, `:focus-visible` and `:active` on selects, and the text clip escapes of states over a text clipped base
- The style engine takes string values only, preset leaves with a non-scalar slug are dropped when sanitizing, and a variation partial's `blockTypes` decide its pseudo-class keys
- Alignment rules use `margin-left` and `margin-right`, a block gap with one side set gives the missing side `0`, and the layout support rejects non-string gaps except zero
- The typography support serializes the text shadow, and the colors support leaves out `has-background` for a color clipped to the text
- The position support (sticky and fixed rules for the default and viewport states, with a unique container class), the custom CSS support (a class per block, rules in the `wp-block-custom-css` style) and the block states support (`wp-states-<hash>` rules for pseudo-classes and viewport states, always `!important`, with border style, background image, dimension and text clip fallbacks) render as PHP does; the kses list allows `background-clip` and its vendor prefixed forms
- A variation's custom CSS, and that of its breakpoints, follows the block's `css` selector under the variation's class
- The theme.json, layout, supports, core block and gallery goldens were recorded again from 7.2 with Twenty Twenty-Five

## 2026-12-11: WordPress 7.2 data and assets

- The pinned release is WordPress 7.2: the build embeds its `wp-includes` and `wp-admin`, and `wordpress/` and the bundled themes (Ipsum new, Twenty Twenty-Five, Twenty Twenty-Four and Twenty Twenty-Three) are re-exported from the 7.2 oracle
- 7.2 no longer concatenates styles and scripts (`load-styles.php` and `load-scripts.php` answer 410) and no longer ships `wp-admin/includes/noop.php`, so the export of the registered files boots from a kept copy of 7.1.5's; it dropped `css/dist/block-editor/default-editor-styles.css`, whose two rules `get_default_block_editor_settings()` now holds itself, so the editor settings carry them as a constant and the assets crate reads no file for PHP
- New in the data: the `/wp/v2/entity-actions` route, the `page_for_privacy_policy` setting and the `author` field of the post types

## 2026-12-11: WordPress 7.2 random content

- Random content URLs and the `random` query var are served as PHP 7.2 serves them: a 302 to the permalink of a random published post of the home page or archive asked for, a 404 with none, a 301 that drops `random` from a search
- The redirect cannot leave the site: its target is a post's permalink, and the search's goes through `wp_validate_redirect()` and `wp_sanitize_redirect()`; a test sends hostile searches and paths and checks every `Location`
- The rewrite rule generator moved from `hyscribe-http` to `hyscribe-render` so the write crate flushes the stored rules when a page or post at the base is saved or deleted, as `wp_random_content_flush_rewrite_rules_for_post()` does
- The sitemap stylesheet rules `wp-sitemap.xsl` and `wp-sitemap-index.xsl` are no longer in the rewrite rules, as in 7.2's `rewrite_rules()`
- The ID sample and its pool cache are ported as `wp_random_content_posts_pre_query()` has them: 3 samples of 50 IDs, then a pool of up to 1000 IDs from `ORDER BY RAND()` kept in memory per query (fresh 10 minutes, used up to an hour while another request holds the 60 second lock, an empty pool a 404)
- `random[]` and other array values of the query var count as a request for random content, and the post types follow the registration: `post`, and any type registered `randomable` (by default `publicly_queryable` with a `has_archive`), each extension type with the rule `{base}/{slug}/?$`; pages and attachments are refused, and only published posts with no password are chosen
- The category and tag bases of the stored rules go through `_wp_filter_taxonomy_base()` as `get_option()` does

## 2026-12-11: WordPress 7.2 admin chrome, part two

- hs-admin follows 7.2's SVG icon system: `hyscribe_admin::icons` answers `wp_get_icon()` over the `core-admin` collection and the Dashicons each icon replaces (`wordpress/wp-includes/admin-icons.json`, exported by `reference/wordpress/export.sh`)
- The admin menu prints inline SVG icons as `menu-header.php` does and the collapse button's chevron, with Add Theme in the Appearance submenu at position 6 and Customize before Fonts
- The admin bar prints each node's icon (`_wp_admin_bar_icon()`), drops the greeting from the account item (the display name, the login for an empty name, the people icon without an avatar) and keeps HyScribe's own mark where WordPress's logo was
- The dashboard's At a Glance shows icons and `comments-count-text`, an empty Quick Draft says "There are no recent drafts.", the Events and News widget and Site Health drop their no-script notice and `hide-if-no-js`, and Screen Options offers meta box reordering; the colour scheme picker carries a `menu_icon_styles` field (empty for every scheme HyScribe offers, as for core's own)

## 2026-12-11: WordPress 7.2, core block renders

- Tabs take a `wp_unique_prefixed_id( 'tabs_' )` id, number their tabs from one and print the hash and `beforematch` directives of 7.2
- Navigation skips an inner block that renders nothing (a hidden link), resets its submenu flag per render, and gives its lists the block's state class, a viewport layout class with its media query rules and drops the custom CSS class, as `block_core_navigation_add_support_classes_to_container()` does; a submenu adds its shadow style
- The post navigation link prints its support styles (border, background, dimensions, shadow, spacing) only when a link exists; the post excerpt leaves no space before an empty more link
- The term name and description blocks go through the term display filters, the playlist renders only tracks that have a source, the categories block of an unregistered taxonomy renders nothing, the calendar starts its week at `absint( start_of_week ) % 7`, and the navigation fallback post is titled `Main`
- Matched against the goldens of the tabs, navigation, term, breadcrumbs, calendar, playlist, categories, small blocks, core blocks and script module data oracles recorded on 7.2

## 2026-12-11: WordPress 7.2, the HTML API, interactivity and the block parser

- The tag processor skips the contents of special atomic elements in a column group only while the current node is `COLGROUP`, as 7.2's HTML processor does (`get_inserted_special_atomic_elements`)
- Interactivity renders `data-wp-html` as 7.2 does (the content of an element that holds one is emptied, as nothing here creates the trusted markup it would print), and removes `data-wp-bind--on*` attributes
- `parse_blocks` follows the 7.2 parser built on `WP_Block_Processor`: a comment ends where an HTML parser ends it (`-->`, `--!>`, `<!-->`), a delimiter's JSON may be followed by form feed, attributes decode with invalid UTF-8 replaced by U+FFFD byte for byte, `"0"` between blocks is kept, and the blocks a document ends inside nest into one another. The size guard for unclosed blocks is gone with the quadratic copying it bounded
- Excerpts remove footnote references with the tag processor and count the items of `core/list`
- `wp_truncate_slug()` (once `_truncate_post_slug()`) cuts post, trashed and term slugs, so a long percent-encoded slug is cut on a character instead of being refused; a term slug takes its parent suffix and numeric suffix as 7.2's `wp_unique_term_slug()` does

## 2026-12-11: WordPress 7.2 security, mail, uploads, feeds and sitemaps

- Comment notifications isolate the author, email and URL fields as 7.2 does (a run of line breaks becomes one space) and send `Reply-To` only for a valid address; the application password created notice is built, with no caller until REST application password creation is ported
- `wp_check_filetype_and_ext()` lets an `.mp3` name stand for an MP4 or 3GPP file with audio, and the two TrueType MIME types (`font/ttf`, `font/sfnt`) stand for each other
- `wp_validate_user_request_key()` already matched 7.2; two oracle cases of an unknown request were added to the confirm action goldens
- `NO_BACKSLASH_ESCAPES` was already stripped from the session modes the database layer sets, as 7.2 adds it to the modes `wpdb` removes
- Add New Media, the Library in grid mode and the site editor send `Document-Isolation-Policy: isolate-and-credentialless` under 7.2's rules (client side media, Chromium 137 or later, `upload_files`); the site editor's own page is still served by PHP
- Sitemaps lose their XSL: the two `.xsl` rewrite rules, the `sitemap-stylesheet` query var and the stylesheet line are gone
- Feeds: the posts Atom feed prints `xml:lang` before `xmlns:thr`; excerpts remove footnote markers with the HTML tag processor and keep list items, as 7.2 does

## 2026-12-11: WordPress 7.2 feeds, the change password address, admin email notices and isolation

- `wp_feed_namespaces` is a filter under its WordPress name: each feed type's `xmlns:` list (RSS 2.0, its comments, RDF, Atom and its comments) comes from `wp_get_feed_namespaces()`, which merges an extension's answer under the defaults and drops prefixes and URIs XML does not allow (`reference/feed/namespaces-golden.php`)
- `/.well-known/change-password`, at the root of the origin, answers 302 to `wp_change_password_url` (the profile by default), checked as `wp_safe_redirect()` checks it; the admin and login shorthands (`/admin`, `/login`) go to hs-admin and hs-login (`reference/rewrite/pages-golden.sh`)
- Options General prints 7.2's notices: Administration email updated after a confirmed change (`admin_email_updated`), and the pending change with its Cancel request link above the form and beside the field
- `Document-Isolation-Policy` also covers the post and page block editors; an isolated page enqueues `media-new-upload` or `media-frame-upload` with `media-upload-pipeline` and its `_wpMediaUploadPipelineSettings` (`wp_get_media_library_upload_settings()` with its four filters), and the secure context follows the request's scheme (`reference/isolation/golden.sh`)
- The Theme Test Data hash goldens (pages, REST posts, content, embed, media and people) are recorded again over PHP 7.2, as are the P13 goldens that were patched by hand
- The generator and version constants in the tests are 7.2's; the held comments golden, the admin saves goldens and the sitemap rows (no XSL stylesheet) are recorded again from the 7.2 oracle; `admin_email_updated` is a removable query argument of the admin's canonical link

## 2026-12-11: Explicit file modes

- Every folder and file HyScribe writes in the installation gets its mode explicitly, whatever the umask the command runs with: `plugins/`, `packages/`, `registry/` and `cache/` and what they hold are `0700` folders and `0600` files, as `logs/`, `run/` and `sessions/` already were, and an install or a registry refresh sets `plugins/`, `packages/` and `registry/` back to `0700`
- Uploads take their modes as PHP WordPress gives them: a new folder the mode of the folder above it, a file its folder's mode without execute bits

## 2026-12-11: Extensions' cron and options in `init`

- Extensions schedule, clear and read WP-Cron events over the `cron` option as PHP's functions do, and the service's cron runs the due events of hooks an active extension names as actions, each in an action of its own with no user, bounded by the extension's limits (ADR 0017 amendment); a faulting callback counts in the fault record and its event counts as run, as in PHP
- An extension's `init` reads granted options, and the extension loads again once an option it read there changes, as PHP registers what an option holds on the next request (ADR 0022 amendment); where it loads on no site, as at install, the reads answer none
- Actions that load extensions (activation, deactivation, upgrade, uninstall, cron) now run the database calls of their `init` in the action

## 2026-12-11: Extensions' request context

- Extensions' `context` calls answer on `template_redirect`, before a page renders, and in REST requests, over the request's main query as PHP's do there: a plugin's maintenance page or sitemap reads the conditionals, the request URI and the locale where it answers. Nothing enqueues and no template prints on that request's own page
- A shortcode or `the_content` callback of an extension reads the global post and `in_the_loop()` where the renderer is, in a block template's loop, a query loop, a feed and the REST API's content, as PHP's loops set them
- `remove_action( 'wp_head', 'adjacent_posts_rel_link_wp_head' )` answers false, as WordPress 7.1 no longer adds the callback
- A request logs each extension fault once, with the extension's id and the hook. An `activate` export that refuses with a reason answers PHP's `wp_die()` page with the reason escaped, status 500, as a plugin calling `wp_die()` in its activation hook
- An extension's `WP_Query` serves `cat` (categories by ID with their children) and `tag_id`, as a category or tag archive queries them, and `get_terms()` takes `parent`, so a plugin's head on a category or tag page reads its term and posts; `meta::get` of a user's meta reads under the manifest's `[users] meta` too, and a profile's key under `profiles`, as `get_user_meta()` does. Checked against PHP in `reference/rest/extension.list` (`/ext/v1/query/cat` and `tag`) and `reference/reads/golden.sh` (`children`, `top`)
- Each checked against PHP through the plugin the test extension stands in for: new `ext_ctx` requests in `reference/front-routes/requests.list`, `[ext ctx]` on page views, a feed and REST answers in `reference/plugins/content-golden.sh`, and `activate-refuses` in `reference/plugins/actions.list`

## 2026-12-11: Plugin settings saved from hs-admin

- `options.php` saves the settings group of an extension's settings page (SDK 0.4) as PHP saves a plugin's `register_setting()` group: its capability through `option_page_capability_{$group}`, its nonce, its registered options alone, each through `sanitize_option()` and then the extension's sanitize callback on `sanitize_option_{$option}`, the notice kept and shown on the page sent back. Checked against PHP through the plugin the test extension stands in for
- All Settings' save (`option_page=options`, and the unregistered form) saves the options `page_options` names, as PHP does; the All Settings screen itself is not ported
- The `allowed_options` filter does not reach extensions, so an extension's group never saves an option its manifest does not grant; no secret option is handed to a sanitize filter
- admin-ajax `rest-nonce` answers the user's `wp_rest` nonce as PHP does

## 2026-12-11: Installed themes on the Themes screen

- Appearance > Themes lists the theme packages installed in `hyscribe/themes/`, read from their `style.css` as `WP_Theme` reads it, and activates them; a package that waits for approval shows what it asks for and a link to activate it again, as the Plugins screen does
- Switching from or between classic themes is ported: `_wp_menus_changed()` with `wp_map_nav_menu_locations()` and `wp_map_sidebars_widgets()` for themes that register menus and sidebars, and `wp_classic_sidebars` for a block theme replacing a classic one (ADR 0023 amendment), checked against new write oracle cases with two classic themes
- hs-admin leaves out its links to screens that answer 501 (Patterns, Fonts, the Customizer, a classic theme's Widgets, Menus, Header and Background); the tests take the same links off PHP's pages, and the admin look plugin off the pages recorded since
- The dashboard's At a Glance names the active theme; installing a theme package from the command line says themes cannot be installed yet

## 2026-12-11: Operator test fixes

- Add Plugins fetches the registry's index when its tab opens and none is kept yet (with `HTTP_OUTBOUND=on` and `EXTENSION_REGISTRY` set), as `hyscribe plugin update --check` does, so the list is not empty for want of `EXTENSION_UPDATE_CHECK`; a fetch that fails is said on the screen
- Setup mode names the address a browser opens (`127.0.0.1`) when it listens on every interface, as in a container, never `0.0.0.0`
- `docker/compose.yaml` listens on `HYSCRIBE_PORT` inside the container as well, so the wizard's default site address is the published one, and passes `HTTP_OUTBOUND`, `EXTENSION_REGISTRY`, `EXTENSION_UPDATE_CHECK` and `EXTENSION_BROWSER_INSTALL` through from its `.env`
- The operator pages list every folder the binary makes, say what `logs/setup-secret` holds at a terminal and in the background, and say that a downgrade below v0.2.5 cannot use the registry

## 2026-12-11: The default registry and clearer client messages

- `EXTENSION_REGISTRY` unset is now `https://registry.hyscribe.org/`, `off` turns the registry off, and a base ending in `v1/` is accepted (ADR 0024 amendment)
- The registry client says why a fetch failed, why an address is refused (not public, or ends in `/v1`), and when a host is no registry; `plugin install` of the installed version says it is already installed, `plugin update --check` says when no plugin came from the registry, and the install result lists permissions one per line

## 2026-12-10: v0.2.5

- The registry release. The hosted registry at `https://registry.hyscribe.org/` is live: an operator sets `EXTENSION_REGISTRY` to it and `HTTP_OUTBOUND=on`, and `hyscribe plugin install <name>` and `hyscribe plugin update` fetch from it
- The registry's key list is signed by one root key compiled into the binary, which also signs the index and the packages (ADR 0024 amendments)
- Plugin installs from hs-admin's Add Plugins, by upload or from the registry, behind `EXTENSION_BROWSER_INSTALL` (off by default), with the administrator's password to confirm
- Seen by users: the footer's compression test answered and kept, Site Health's Status tab with an empty tab argument, admin-ajax `generate-password`, a draft's comments listed with the toolbar previewing the draft, links to author archives left out of the Users screens while `AUTHOR_ARCHIVES` is off, Settings, Writing without Post via email, an empty Plugins screen that says how extensions are installed, and a 501 without a body shown as a page that says so
- lettre 0.11.26, for RUSTSEC-2026-0669 (SMTP command injection through line breaks) and the advisories published with it, and serde 1.0.230 in place of the yanked 1.0.229
- The eleven ports published with v0.2.4 are in the registry; the README, the roadmap and the operator pages no longer say that no popular plugin is ported

## 2026-12-09: One registry root key

- The hosted registry's key list is signed by one root key, compiled into the binary, instead of two of three (ADR 0024 amendment, OQ-91): a binary with one root accepts that root's signature alone, one with more still needs two distinct roots. The root is the project key `DC51D52E2C325EEB`, held by the signing machine's service. Its cost is accepted: until more roots ship, the root is a single point of loss or theft
- The online keys the key list names sign the index and the packages
- The registry is served at `https://registry.hyscribe.org/`; `EXTENSION_REGISTRY` has no default, so operators set it
- A test that serves a built registry folder over HTTPS and installs every plugin it lists by name checks the registry's documents before they are published

## 2026-12-09: Installing plugins from hs-admin

- `EXTENSION_BROWSER_INSTALL` (off by default, read at start only) lets administrators install plugins from Add Plugins: from the kept registry index, or by uploading a `.hyx` with its `.minisig` (ADR 0024 amendment). With it off, nothing changes
- A package verifies as `hyscribe plugin install` verifies it, through the same code, with no unsigned install. It waits until the administrator confirms it with their password, on a page that shows who signed it and what it asks for. The password check keeps the login limits, and activation still approves the grants
- Add Plugins, its upload form, its search, the refusals and the result page match PHP's, recorded by `reference/plugin-install/golden.sh`. The differences are named in the ADR amendment and docs/ADMIN.md. Updating and deleting stay on the command line

## 2026-12-08: v0.2.4

- The plugin API release. HyScribe SDK 0.8 (the `hyscribe:sdk@0.8.0` WIT package): the WordPress basics plugins call most, save actions of posts, terms, comments, meta and options, updates to posts of an extension's own types, user options and date formatting, reads of posts' content, URLs, attachments and widget areas, own capabilities and roles, and admin page load actions; manifests naming SDK 0.1 to 0.7 still load
- A database account per extension (ADR 0025 amendment, `DB_EXTENSION_USERS`): each active extension with a `[database]` grant runs its statements outside actions as an account of its own, granted its tables alone, where the main database user may make accounts
- Seen by users: the toolbar on a classic theme's pages, the comment form's hooks and the comment edit links as PHP prints them, the Site Health Ajax checks and the attachment edit lock, `GET /wp/v2/themes` listing every installed theme, a relative `redirect_to` at login, upload names that are not UTF-8, and fragmented, compressed and iPhone MP4 and QuickTime uploads
- A port renamed for HyScribe may stand in for another plugin's file: `replaces` may name another folder than the id (`<folder>/<file>.php`), and each folder of `/wp-content/plugins/` belongs to one installed plugin
- Extension packages are published separately, from the HyScribe-Extensions repository. The first signed ones, eleven partial ports of popular plugins on SDK 0.8, were published with v0.2.4 (`HyScribe Extensions for v0.2.4`), signed with the project key `DC51D52E2C325EEB` (ADR 0024), which the operator docs give for `EXTENSION_TRUSTED_KEYS`
- serde_json 1.0.157 for two security advisories published since v0.2.3 (below)
- The reference scripts `db.sh` and `look.sh` run on macOS, with BSD sed and BSD tar (issue #21)

## 2026-12-08: serde_json 1.0.157 for two security advisories

- serde_json moves from 1.0.154 to 1.0.157 in every lockfile (the workspace, the fuzz crate and the test extension), for two advisories published after v0.2.3: parsing a `Value` from crafted input could overflow the stack, and deserializing a `RawValue` from a map skipped JSON validation
- serde_json is now trusted through its publisher, as the other crates of the same publisher already are, in place of its supply chain exemption

## 2026-12-06: Renamed ports keep the original plugin's file

- A plugin's `replaces` may now name another folder than its id, `<folder>/<file>.php`, so a port renamed for HyScribe (`hyscribe-contact-forms`) still stands in for `contact-form-7/wp-contact-form-7.php` in `active_plugins` (ADR 0022 amendment)
- Each folder of `/wp-content/plugins/` belongs to one installed plugin, as its id or its `replaces` folder: an install that would share one is refused, naming the plugin that holds it, and a plugin file two folders claim runs neither; a `replaces` folder beginning with `hyscribe` is only that extension's own
- The extension for a plugin file is found by its `replaces` in any folder, and `hyscribe plugin delete` refuses a plugin while `active_plugins` names a file in its id's folder or in the folder of any `replaces` it has had, where it looked only at its id's folder
- A renamed port's URLs live under its own folder, `/wp-content/plugins/<id>/`; URLs stored under the original plugin's folder are not served by it (owner decision). Installs take a lock so two at once cannot both pass the checks, and a loading fault is reported under the extension's id

## 2026-12-05: hyscribe-sdk documentation brought up to date

- The README's plugin section, FAQ and status paragraph, docs/EXTENSIONS.md, docs/PORTING.md, the glossary entry, the crate description and its doc comment now present the HyScribe SDK (the `hyscribe-sdk` crate), saying what it is, that it builds plugins and classic themes (ADR 0023), that its version (0.7 in v0.2.2, the `hyscribe:sdk@0.7.0` WIT package) is separate from HyScribe's release number and named in a manifest's `sdk` key, and how to start a plugin
- The crate's description said 0.6 and now says 0.7; no name or code changed

## 2026-12-05: The toolbar on a classic theme's pages

- A logged in user who shows the toolbar now sees it on a classic theme's pages as PHP shows it: `wp_head` prints the `admin-bar` styles and the 32px margin, `wp_footer` the `admin-bar` scripts, `body_class()` the `admin-bar` and `no-customize-support` classes, and `wp_body_open()` the Customizer's support script and the toolbar; a template that never calls `wp_body_open()` gets them in `wp_footer`, with the skip link, as PHP prints them
- The site menu has the Widgets, Menus, Background and Header items the theme supports, and the toolbar the Customize item, for a user who may edit the theme's options; the edit item and the other nodes are the block themes'
- Checked against PHP by `reference/classic-toolbar/golden.sh`: 16 pages as each of the five roles, with and without `wp_body_open()`, over Twenty Twenty-One (also with a custom background and header added) and Hello Elementor (480 pages)

## 2026-12-05: Fragmented, compressed and iPhone MP4 and QuickTime uploads

- Uploads of fragmented movies (`moof`), compressed movies (`cmov`) and iPhone and Android recordings with metadata `keys` and numbered items no longer answer 501: they read as getID3 reads them, matched to PHP over new samples of `reference/getid3/mp4-samples.py` (ADR 0020 amendment)
- The compressed movie's zlib stream is read by HyScribe's own inflater, as the crates at hand take degenerate Huffman codes zlib refuses; its output counts with the 16 MiB of bytes held, so a decompression bomb answers 501

## 2026-12-05: The themes list over REST (issue #5)

- `GET /wp-json/wp/v2/themes` without a status answers the list of every installed theme (the embedded ones) as `WP_REST_Themes_Controller::get_items()` does: ordered by name as `WP_Theme::_name_sort()` orders, the `status` filter (`active`, `inactive`, both, or an empty list), `X-WP-Total`, and the permission rules for a visitor and each role. An inactive theme has `status` `inactive`, none of the theme supports, template types or template part areas, no export link, and a global styles link only when it has a published `wp_global_styles` post. The item route of an inactive theme and a site whose active theme is not embedded still answer 501
- Checked against PHP by `reference/rest/themes.list` for a visitor and each role with Twenty Twenty-Five, Twenty Twenty-Four and the fixture child active (`themes-<stylesheet>.tsv`), and by three more reads of `theme-writes.list` that create the active theme's global styles post

## 2026-12-05: Comment edit links and the comment form's hooks

- `core/comment-edit-link` prints the Edit link of `edit_comment_link()` for a user who may edit the comment (the `edit_comment` capability: administrators and editors, authors on their own posts), with the block's alignment and target, through `get_edit_comment_link`; checked against PHP for a visitor and each role by `reference/comment-edit-link/golden.sh`
- The comment form is built from the arguments' array as `comment_form()` builds it and fires WordPress's hooks under their names and argument order: `comment_form_defaults`, `comment_form_default_fields`, `comment_form_fields`, `comment_form_field_{$name}`, `comment_form_logged_in`, `comment_form_before`, `comment_form_top`, `comment_form_before_fields`, `comment_form_after_fields`, `comment_form_submit_button`, `comment_form_submit_field`, `comment_id_fields`, `comment_form`, `comment_form_after`, `comment_form_must_log_in_after`, `comment_form_logged_in_after`, `comment_form_comments_closed` and `cancel_comment_reply_link`; extensions attach to them as to any hook (docs/EXTENSIONS.md), checked against the plugin the test extension stands in for by `reference/plugins/comment-form-golden.sh`
- Approving a comment through its row link without a `Referer` goes back to the post's comments as `comment.php` does (`edit-comments?p=<post>&approved=1`); a golden case and an end to end test now hold it

## 2026-12-05: Site Health checks and the attachment edit screen (issues #4 and #5)

- The five Site Health Ajax checks the dashboard widget sends no longer answer 501. `health-check-site-status-result` keeps the Status tab's counts as the transient PHP keeps; the four checks HyScribe has no test for pass PHP's nonce and capability checks and answer `wp_send_json_error()`. Checked against PHP by `reference/action-checks/golden.sh` and the write golden `admin-ajax-site-status-result`
- The attachment edit screen is served for an attachment no one else is editing: the view takes the user's edit lock as `wp_set_post_lock()` does and prints the lock field and the taken-over dialog. Checked against PHP by the `a8lockfree` variants of `reference/attachment-edit/golden.sh` and the write golden `media-edit-lock`

## 2026-12-05: v0.2.3

- The speed release. An object cache of database reads inside `hyscribe-db` (ADR 0026, accepted): in memory, bounded by `OBJECT_CACHE_SIZE`, forgotten per table at every committed write, a stamp file telling other HyScribe processes of a write, `OBJECT_CACHE_TTL` bounding writes made elsewhere; secrets and a user's role are always read from the database
- A page cache of visitors' pages on disk in `cache/pages/` (ADR 0027, accepted): a hit is byte for byte the page the same request would get without it, logged in users, commenters, previews, searches and anything but a plain page, posts feed or sitemap are always rendered, every write HyScribe makes empties it, `PAGE_CACHE_TTL` and `PAGE_CACHE_MAX_SIZE` bound it. `hyscribe cache flush` empties both caches, and Site Health reports them
- Both caches are on when unset in primary mode and off in shadow mode; the test suites run with them on and off, over MariaDB and MySQL
- mimalloc in secure mode is the allocator of the Linux musl builds (ADR 0028, accepted), so threads no longer queue on musl's allocator lock; the release archive build needs musl's headers
- A list's post meta and terms are read at once as `update_post_caches()` does, batched reads pass through the object cache, posts and comments sort along their date indexes, and a visitor's main query posts are kept for later reads of them
- hs-admin's script printer finds what is enqueued and what depends on a handle once, and prints every script that needs a handle
- Less CPU per request on the slow routes: style variations, global styles CSS, admin font faces and the editor's block scripts are kept per theme or site styles, capability checks no longer copy the user's capabilities, and text formatting, JSON encoding and the script printer copy runs of text instead of single bytes; every response is byte for byte as before
- Static files (embedded assets, uploads and theme files) are answered before the site loads, with an embedded file's headers made once; uploads and theme files are still read from disk on each request, and conditional requests keep their answers
- Fuzz targets for the page cache's key and entry files; cargo vet audits for mimalloc and libmimalloc-sys

## 2026-12-05: wasmtime 50.0.4

- The extension host moves from wasmtime 50.0.2 to 50.0.4 (and Cranelift 0.137.2 to 0.137.4), which fixes the wasmtime advisories RUSTSEC-2026-0633 to 0644 and 0646 to 0648, among them memory corruption when a component instantiates a module it does not export, Cranelift code generation faults on very large frames and jump offsets, and missing Spectre guards on bulk memory operations; `cargo deny` refused 50.0.2 for them
- RUSTSEC-2026-0648 (a list of a type with no size on the host is lifted without charging hostcall fuel) does not reach HyScribe: no type in the SDK's WIT lifts to a zero sized Rust type (its variants all have two or more cases or a payload, and enums are not affected), so every list a guest passes to the host or returns was already charged hostcall fuel; the async and garbage collection advisories need wasmtime features the host leaves off (ADR 0022)
- The new crates are covered by the Bytecode Alliance's imported audits of its own releases; no exemption is added

## 2026-12-05: Extension SDK 0.8

- The `hyscribe:sdk` WIT package and the SDK move to 0.8.0, holding every interface the previous days' entries name: the WordPress basics plugins call most (`[options]` reads, the locale, nonce fields, `get_user_by()` by slug, login and email), the post writes, user options and dates, the save actions, the posts' content, URLs, attachments and widget areas an extension reads, its own capabilities mapped to core capabilities, its admin pages' load actions, the uploads folder and its roles
- An own capability is one with the extension's prefix and maps only to core capabilities; `user_email` needs `[database] personal` and logins `[users] logins`; `[roles] capabilities` names only own capabilities plus `read` and `view_site_health_checks`
- The goldens recorded over 7.1.3 by those branches (the Plugins screen, extension admin, head, content and REST routes) are re-recorded from the 7.1.5 oracle

## 2026-12-05: Object cache: options and cron

- Object cache: the autoloaded options are kept without secret and role rows, which are read by name when asked, so a warm visitor page sends no query; the options map is decoded once per kept answer; admin views open the cron scheduling action only when an event is missing (ADR 0026 amendment).

## 2026-12-04: A declared "GPLv2 or later" is enough to port

- A plugin or theme whose readme or header declares "GPLv2 or later" is treated as GPL-2.0-or-later and may be ported, even when a notice in its code names version 2 alone; code that is GPL-2.0-only by every statement it makes is still not ported (ADR 0004 amendment)

## 2026-12-04: v0.2.2

- The 0.2.2 security release, from `main` on the owner's word. Since 0.2.1: HyScribe serves and is checked against WordPress 7.1.5, with the escaping, parsing, authorization and sanitizing fixes of WordPress 7.1.4 and 7.1.5 ported (advisory GHSA-43p3-9665-7qpx); a password hash whose bcrypt cost is not two digits is rehashed at login; extensions read and write WordPress's options, meta tables and users limited to the rows their grants allow; the comment form greets a logged in user (issue #3)

## 2026-12-04: WordPress 7.1.5

- HyScribe moves from WordPress 7.1.3 to 7.1.5: the release it serves `wp-includes` and `wp-admin` from (with 7.1.5's editor and Interactivity scripts), the `wordpress/` export, the version it reports and the PHP oracle every golden is recorded from
- The test databases stay the 7.1.3 install and its Theme Test Data, upgraded in place, as no 7.1.4 or 7.1.5 upgrade routine changes rows; `fixtures/default-install/7.1.5` joins the `db_version` check (61833 throughout)
- A password hash whose bcrypt cost is not exactly two digits now needs a rehash, as PHP 8.4.28 (the 7.1.5 image's) reads it; MariaDB 11.8.10 is pinned by digest so goldens no longer move with the image

## 2026-12-04: Post updates, user options and dates for extensions

- Extensions update, trash, untrash and delete posts of their own registered and granted post types (`wp_update_post()`, `wp_trash_post()`, `wp_untrash_post()`, `wp_delete_post()`), never posts of another type, through HyScribe's own post writes: modified dates, slugs, old slugs, revisions where the type supports them, the trash's meta and slugs, and deletes with revisions, meta and comments
- They read and write the current user's own options (`get_user_option()`, `update_user_option()`) under the table prefix or globally, for option names their manifest grants, and call `wp_date()`, `date_i18n()`, `get_date_from_gmt()`, `get_gmt_from_date()` and `mysql2date()` in the site's time zone, from HyScribe's date ports
- Three new WIT interfaces, `post-writes`, `user-options` and `dates`, checked against PHP WordPress 7.1.5 through the plugin the test extension stands in for (`admin-plugins-activate-edits`, `-user-options`, `-dates` and `-dates-zoned`)

## 2026-12-04: Save actions for extensions

- hyscribe-write fires WordPress 7.1.5's save actions to extensions (`save_post`, `wp_insert_post`, `wp_after_insert_post`, the status transitions, trash and delete actions, `clean_post_cache`, the term, comment, meta and option actions) at PHP's points, in its order and with its arguments, inside the write's transaction: a callback's database calls run in the firing write and roll back with it
- Secrets never reach a callback: no action for key, salt and secret options or for session, password and role user meta, and passwords, activation keys and commenters' addresses are removed from the arguments
- Checked by `reference/save-hooks/golden.sh` (42 cases), also with every statement budget while an extension listens

## 2026-12-04: Authorization and sanitizing as WordPress 7.1.5

- REST comment, post and template author changes, a note's edit rights, the admin comment edit's post moves and type, `show_on_front` and the JSON media type check now follow WordPress 7.1.5, each checked against PHP 7.1.5; the JSON media type check is one port used by every caller

## 2026-12-04: Extensions read posts' content, URLs, attachments and widget areas

- Four host interfaces for plugin ports: `post-content` (`apply_filters( 'the_content', ... )` of a post as a visitor sees it), `urls` (`url_to_postid()`), `attachments` (`wp_get_attachment_url()`, `wp_get_attachment_image_src()`, `wp_get_attachment_metadata()`, `wp_get_attachment_image()`, `get_post_thumbnail_id()`, `attachment_url_to_postid()`) and `widgets` (`dynamic_sidebar()`), each checked against PHP 7.1.5 by `reference/content-reads/golden.sh` over the default install and the Theme Test Data
- Fix: an attachment's link (`get_permalink()`, and the gallery's links to attachment pages) under pretty permalinks was its plain `?attachment_id=` link; it is now `get_attachment_link()`'s, as PHP gives it

## 2026-12-04: Escaping and parsing as WordPress 7.1.5

- The block parser, kses, Interactivity bindings, shortcode attributes, the comments pagination, post navigation, Comment Date and playlist blocks, and user names and request addresses in the toolbar, the users screens and the privacy requests list now escape and parse as WordPress 7.1.4 and 7.1.5 do, each checked against PHP 7.1.5
- Admin goldens whose pages carry WordPress's version record the changed fragments (`reference/admin-page/fragments.php`) until the whole pages are recorded over 7.1.5

## 2026-12-03: The comment form greets a logged in user (issue #3)

- A logged in user got a visitor's comment form (name, email, website and the cookies box), and with "Users must be registered and logged in to comment" on was told to log in. The form now follows PHP's `comment_form()` for a logged in user: the `logged-in-as` note with the profile and log out links, no visitor fields, the form where registration is required, and the unfiltered HTML nonce for a user allowed it (none under `DISALLOW_UNFILTERED_HTML`), on block themes and the classic `comment_form` tag alike
- Checked against PHP by `reference/comment-form/golden.sh`: a visitor and each of the five roles, with registration on and off, on Twenty Twenty-Five and Twenty Twenty-One (42 cases)
- Still different on a whole page: `core/comment-edit-link` prints nothing for a logged in administrator or editor, and the comment form fires none of WordPress's `comment_form` hooks

## 2026-12-03: A database account per extension

- ADR 0025's defence in depth: where the main database user may create users and grant `SELECT`, `INSERT`, `UPDATE` and `DELETE` on the site's database, each active extension with a `[database]` grant runs its statements outside actions as an account of its own holding its tables alone, so the server refuses what a checker bug would let through. `DB_EXTENSION_USERS`: `auto` (default) falls back to the checker alone with a line in the start log, `on` refuses to start without the accounts, `off` makes none
- Passwords are random, held in memory only, set again at every start and activation, never logged; the account statements are written by the server from bound values, so no name or password is in the text HyScribe sends
- Decided while building it: an own table is granted with `CREATE`, as the server stores a grant on a table not made yet only with it; statements in actions, reads included, stay on the action's connection, as a read there must see the action's writes; a start drops the accounts of installed extensions it finds inactive, rather than listing the server's accounts, which needs a privilege the main user need not have; shadow mode makes none

## 2026-12-02: v0.2.1

- The 0.2.1 release, from `main` on the owner's word, after a release rehearsal passed every job over MariaDB and MySQL. Since 0.2.0: MySQL 8.4 runs as MariaDB's equal (issue #1: integers read by the server's type, TLS when the server offers it with `DB_SSL_MODE` and `DB_SSL_CA`, the extension statements' kill fixed on MySQL), the front end's toolbar for a logged in user on a block theme (issue #2), a statement that uses up an extension call's time ends the call at once, and CI builds the release archives alongside its checks and splits coverage four ways
- The macOS archives are not signed yet

## 2026-12-02: The front end's toolbar (issue #2)

- A logged in user saw no toolbar on the front end, on MariaDB and MySQL alike: it had never been served (the pages matched PHP only for a user who turns "Show Toolbar when viewing site" off). It now shows on a block theme's pages exactly when PHP shows it: the user's `show_admin_bar_front` (missing counts as on), the `show_admin_bar` filter, never on an embed; with the `admin-bar` and `no-customize-support` body classes, `dashicons` and `admin-bar` styles with the bump and print CSS, `hoverintent-js` and `admin-bar` scripts, and the bar on `wp_body_open` with core's front end nodes: the Dashboard, Themes and Plugins under the site's name, Edit Site for the page's template, Comments, New, Edit Post, Page, Media, Category, Tag or User for the queried object, the account menu and the search form, each behind the capability core checks
- Checked against PHP by `reference/admin-bar/front-golden.sh`: 16 pages as each of the five roles, over the private views' content with the toolbar on, a tag and a post format, one of them as the page for posts (80 pages)
- A classic theme's pages still print no toolbar (docs/operators/not-supported.md)
- A failed read of the logged in user left the request a visitor's without a word; it still does, as PHP's failed query finds no user, and is now logged, so a database fault no longer hides as a missing toolbar

## 2026-12-02: MySQL tested as MariaDB's equal

- A site on MySQL 8.4 failed on the posts list: `YEAR()` and `MONTH()` are `INT UNSIGNED` there and signed on MariaDB, and rows were read with sqlx's strict typed getters. Every integer column is now read in one place, by the type the server reports, as the text PHP gets, and converted with a range check; a value out of range is an error, never wrapped
- Decided (owner): MariaDB and MySQL are tested as equals. `HYSCRIBE_DB_ENGINE=mysql` makes `reference/default-install/db.sh` start MySQL 8.4 (pinned by digest) with the same fixtures, in memory, and the tests run unchanged over it; CI runs the whole suite once per engine, in parallel, and the release waits for both
- Running the suite over MySQL found more: a fresh MySQL 8.4 server refused HyScribe's login, as `caching_sha2_password` sends the password only over TLS or RSA; `hyscribe-db` now uses TLS when the server offers it (rustls, already a dependency). Decided (owner): TLS when offered, with operator controls as MySQL's client names them, `DB_SSL_MODE` (`preferred` by default, `required`, `verify-ca`, `verify-identity`) and `DB_SSL_CA`; the fixture servers get a certificate made afresh at each `db.sh up`, never committed, for the tests of each mode. The extension statements' watchdog could not kill on MySQL (its answer to a prepared `KILL ?` is one sqlx cannot read), so statements ran past their time there; the kill is sent as text
- The `dbDelta()` port is matched against PHP over MySQL too (`reference/db/delta-golden.sh` with `HYSCRIBE_DB_ENGINE=mysql`): MySQL refuses a `TEXT` column in a key without a length and writes no integer widths, and PHP's answer follows; the `$wpdb` helpers' golden is recorded over MySQL too, as its error texts differ
- Rows of equal sort keys come back in another order on MySQL, to PHP as to HyScribe (checked against PHP over MySQL for a search). Twenty tests compare with goldens recorded over MariaDB that hold such ties; the MySQL job leaves them out (`reference/default-install/mysql-skip.list`) until their goldens are recorded over MySQL too

## 2026-12-02: A slow statement ends its call at once

- A database statement that took a call past its budget let the call finish when the epoch ticker lagged the wall clock, as it does on macOS and Windows CI runners, so an extension could outrun its budget with database work. The statement's time was charged, but only the next epoch deadline looked at it; the call now ends as a timeout right after such a statement

## 2026-12-03: The row scopes filter before an extension's expressions

- A security review found that the engines merge a scope's derived table into the query, so an extension's predicate that fails or runs long on rows the scope drops told their values apart; confirmed on the fixture over MariaDB and MySQL against the roles option and a user's capabilities
- Fixed (ADR 0025 amendment): each scope's table ends with a `LIMIT` no engine merges or pushes conditions past, a `REGEXP` pattern must be a literal, JSON functions are refused beside a scoped table, index hints are refused on scoped tables written; `mailserver_pass` is a secret option
- Decided (lead): writes to scoped tables choose their rows from the materialized scope before the extension's condition runs, and multiple-table writes naming a scoped table are refused; the cost was measured on 100,000 meta rows (ADR 0025 amendment); the first measure (a write of 711 ms on MariaDB) was too slow, so the extension's comparisons of a scoped column with constants are copied into the scope, bringing it under a millisecond

## 2026-12-02: Row scopes and writes to core tables for extensions

- ADR 0025's round 2, first part (amendment): `options`, the meta tables, `users` and `usermeta` read by an extension's SQL as derived tables of the rows and columns its options, meta and users grants give, the users those of the visitor rule; the secrets in no scope; `posts`, `comments`, the term tables and `links` written as granted, `options` and the meta tables within their write scopes, `users` and `usermeta` never by SQL
- Names match a grant by their bytes (`HEX()` beside each name condition), since the tables' collation ignores case, accents, control characters and trailing spaces; `HEX` joins the function list
- Decided while building it: `REPLACE` and `ON DUPLICATE KEY UPDATE` into a scoped table are refused; an option grant must be printable ASCII without a trailing space and the secret options compare without case, which also closes a grant such as `AUTH_KEY` reading the salt through `options.get`; reading `users` needs `[users] profiles`
- Proven against the interfaces: a scoped statement reads what `options.get` and `meta.get` answer, as each role and a visitor, over the fixture; the attack suite runs on the fixture

## 2026-12-02: Extensions' SQL statements wired

- SDK 0.7's `db.query` serves `$wpdb`'s `query`, `get_results`, `get_row`, `get_var`, `get_col` and the helpers, with `insert_id`, `rows_affected`, `num_rows`, `last_error` and `last_query` as PHP keeps them; every statement goes through `prepare` and the checker and runs as it was printed, its values bound (ADR 0025 amendment)
- Decided while building it: the helpers write PHP's own text and go through the checker like any statement, so one path runs every extension statement; read sessions take WordPress's SQL modes and no session keeps `NO_BACKSLASH_ESCAPES`; `db.delta` is refused after any statement in the same call
- Limits: what is left of the call's time (1 to 500 ms) as MariaDB's `max_statement_time` with a `KILL QUERY` watchdog, the statement's time charged to the call, a cut statement a timeout fault; rows and bytes capped at 10,000 and 8 MiB unless `[limits]` asks for up to 100,000 and 32 MiB, an answer past them `false` with its reason. The checker runs on one long-lived worker with a bounded queue
- The differential golden (`reference/db/statements-golden.sh`, 21 statements) found the printer writing `1e0` as `1`, which changed a double into an integer; numbers written with an exponent now keep it
- The helpers check each value against its column as PHP's `process_fields()` does, answering `false` where PHP's helpers do (29 cases recorded from PHP), and refuse a value only the server's conversion could check, so no helper writes a value PHP would refuse (ADR 0003)
- The switch-back suite has the test extension write its rows on activation, which PHP's plugin reads back. It found that an action could not read a table `dbDelta()` made during it; the writer's sessions now run at `READ COMMITTED`, as PHP's statements read, except where the server logs statements as written

## 2026-12-02: v0.2.0

- The 0.2.0 release, from `main` after three release candidates, on the owner's word. Since rc.3: extensions' shortcodes and `the_content` filters on real page views and in REST, `show_avatars` readable without a grant, a deterministic fault report test, ADR 0025 (database access for extensions) with its first parts built: the `[database]` grant, `dbDelta` for an extension's own tables with `upgrade` and `uninstall` (SDK 0.7), and the SQL checker; extension queries through `$wpdb` are not served yet
- The macOS archives are not signed yet

## 2026-12-02: `sqlparser` read in full, post passwords personal

- Decision (owner, ADR 0025 amendment): `post_password` needs `[database] personal`, as the commenters' columns do; `*` over posts lists the other columns
- The audit of `sqlparser` 0.64.0 now rests on a reading of its tokenizer and parser in full. It found depth the parser's recursion counter does not bound (joins without parentheses under MySQL's dialect, key and value options, `JSON_TABLE`'s nested columns, chained pivots and infix operators) and no unguarded panic; the checker now counts joins, pivots and every infix keyword in its cap of 1,000 and refuses parentheses nested more than 50 deep, before parsing
- The checker stays on a thread of its own per statement; the wiring round moves it to a long-lived worker

## 2026-12-01: The SQL checker of extension database access

- `hyscribe-sqlcheck` (ADR 0025's round 1, pure part): `sqlparser` 0.64.0 pinned with default features off and audited; the checker, the printer and the round trip; `prepare` checked against PHP's `wpdb::prepare()` (`reference/db/prepare-golden.php`); fuzz targets `ext_sql_check` and `ext_sql_prepare`; the attack suite of the threat model's classes that need no row scopes
- Decisions (owner, ADR 0025 amendment): the commenters' email and IP addresses, and their browsers, need `[database] personal = true`, without which they are treated as secret columns; `TRUNCATE` is allowed on an extension's own tables
- Decided while building it (same amendment): `%d` and `%F` become canonical numbers rather than bound values, keeping PHP's types; `GROUP_CONCAT`'s `SEPARATOR` is refused; statements of more than 1,000 chained operators are refused to bound the tree's depth

## 2026-12-01: Extensions' shortcodes and styles on real page views

- With the Contact Form 7 port active, a page holding its shortcode printed it as written, and its `wp_enqueue_scripts` callback answered "not served"; the port's own tests passed on the SDK's test host, which calls a shortcode directly
- `do_shortcode()` knew core's tags only, as did `wptexturize()` and `shortcode_unautop()` before it, which curled the quotes of the shortcode's attributes. The extensions' tags are now registered after core's, each handed to the last extension that added it with PHP's arguments (the attributes always an array since WordPress 6.x, the content empty for a tag without a closing one), and a callback that faults leaves the shortcode as written and counts as the extension's fault
- The REST API rendered `content.rendered` and `description.rendered` with core's callbacks only, and the excerpt likewise; all three now run `the_content` with the extensions' callbacks among core's, as `apply_filters()` does
- The style registration refused a stylesheet with dependencies (the port's RTL stylesheet), and a block theme's page refused every extension stylesheet. Both are served now: PHP prints those enqueued on `wp_enqueue_scripts` after core's styles and before the theme's own, recorded by `reference/plugins/content-golden.sh`; enqueuing a style that needs another stays not served

## 2026-12-01: Own tables for extensions, round 1 of ADR 0025

- The `[database]` grant (`own`, `read`, `write`, and `personal` for commenters' email and IP addresses, owner decision) is read, checked as ADR 0025 says and shown on the Plugins screen; approval covers it as every grant. Round 1 lets `read` name WordPress's six tables read whole and refuses WordPress's tables under `write`
- `dbDelta()` of WordPress 7.1.3 is ported for `CREATE TABLE` statements of own tables: a narrow reader of one definition a line, PHP's comparison with its quirks, DDL written from what was read and run on a connection of its own outside the action. It leaves the `SHOW CREATE TABLE` and gives the answer PHP's does on 20 calls from five plugins' statements (`reference/db/delta-golden.sh`)
- SDK 0.7: the `db` interface (`prefix`, `charset-collate`, `delta`, `drop-table`, `truncate-table`) and the `upgrade` and `uninstall` exports; `upgrade` runs before the first request a new version serves (`upgraded.txt`), `uninstall` before `hyscribe plugin delete` removes an extension (`--keep-data` skips it). `TRUNCATE` of own tables is served (owner decision)
- The switch-back suite has the test extension make its table, which PHP's plugin of the same name then finds as its own `dbDelta()` makes it

## 2026-12-01: Database access for extensions

- Decision (owner): extensions get SQL access, as almost every WordPress plugin uses `$wpdb`; [ADR 0025](docs/adr/0025-database-access-for-extensions.md) makes it precise
- A guarded `$wpdb` in SDK 0.7: one statement of five kinds a call, parsed by `sqlparser` and checked by HyScribe's own checker, rebuilt by its own printer with every value bound, round tripped, and run only as rebuilt; a `[database]` grant of `own`, `read` and `write` tables approved on the Plugins screen
- Core tables holding secrets or rows other grants govern (options, the meta tables, users) are read through scopes from those grants and the visitor rule; the user secrets, keys and salts are never reachable
- Plugin tables through a port of `dbDelta()` checked against PHP's, kept on deactivation, dropped only by the plugin's own uninstall; database time counts in the extension's budget; a database account per extension where the site's account may create one
- Two rounds: own tables, reads and the checker first; scoped core tables, core writes, the accounts and a reference plugin's statements second

## 2026-12-01: A deadlock in an extension action test

- `an_action_s_extensions_report_their_faults` wrote the `ext_hooks` option in a transaction on the shared fixture database while other tests of the module wrote options and rows there, and under load two transactions took row locks in opposite order. It now runs over `wordpress_saves` under the lock its sibling tests take, reloading the default install first; nothing it checks changed

## 2026-12-01: `show_avatars` is readable by extensions without a grant

- Decision ([ADR 0022](docs/adr/0022-extension-host.md) amendment): `options.get` of `show_avatars` joins the open list; `get_avatar()` and the comment lists show its effect to every visitor, so the grant protected nothing

## 2026-12-01: The switch-back suite after the test plugin's new hooks and the month's turn

- The suite failed on `development` for three reasons in the suite itself; HyScribe wrote what PHP writes in each case
- `check.php` compared HyScribe's REST answers and stored rewrite rules with PHP running the test plugin, which since rc.2 adds `<!-- ext -->` on `the_content` and its own rewrite rules on `init`. HyScribe answered those requests and saved its rules before it activated the test extension, and the plugin flushes no rules on activation, so PHP keeps the stored rules too. The data checks now run with the plugin unloaded (the active plugins check still reads the stored list); the pages still load it
- `wide.jpg` is attached to the REST post, dated 2026-11-01, and PHP's REST API files an upload in its parent post's month since 6.6, so its paths in `pages.list` and `pages-ttd.list` name `2026/11` instead of the current month, which matched only in November

## 2026-12-01: v0.2.0-rc.3

- The third release candidate, tagged from `main` with the work since rc.2: scripts and styles for extensions and themes, array and object hook values, a classic theme's search form, edit links, inline script tags and head without `theme.json`, extension budgets on thread CPU time, links and reads of posts, terms and users, context reads (plugin hash schemes, `is_feed`, theme supports, the site's address, the locale), query vars on every page view, `SECRET_KEY` for plugin salts, read only meta grants, public user meta behind the visitor rule, uploads up to `UPLOAD_MAX_SIZE`, and tests made independent of load and of the month
- The macOS archives are not signed yet

## 2026-12-01: User meta through the `meta` interface follows the visitor rule

- Decision ([ADR 0022](docs/adr/0022-extension-host.md) amendment): `meta.get` of a user answers only for the users the `[users]` reads show (the authors of published posts, every user with author archives on, none with the public users list off too), for visitors and logged in users alike, so a `[meta]` grant no longer reads the meta of users the site keeps unlisted
- A user always reads their own meta; on hs-admin screens and in an extension's REST routes a user with `list_users` reads any user's; the front end grants no one more. A hidden user reads as one with no meta, as a missing one
- Writes are unchanged: PHP's user meta functions check no capability, so nothing allowed today is refused by PHP; the user secrets stay refused
- Matched against PHP through the test extension's new route `ext/v1/user-meta/<id>` (`reference/rest/extension.list`) where the user is shown; the hidden cases are HyScribe's own rule, tested directly

## 2026-12-01: Read only meta grants and public user meta for extensions

- Decision ([ADR 0022](docs/adr/0022-extension-host.md) amendment): `[meta] read` names meta keys an extension reads and never writes, beside `[meta] keys`, which reads and writes; every write path (`meta.add`, `update`, `delete`, `register` and `posts.insert`'s `meta_input`) takes `keys` only, and the Plugins screen lists the read only keys in a row of their own
- `get_the_author_meta()` and `get_user_meta( $id, $key, true )` read user meta by name through `context.get`, no WIT change: `description` and the contact methods Yoast SEO 28.9 adds under `[users] profiles`, a plugin's own keys under the new `[users] meta`, of the users the site shows its visitors only; a hidden user reads as one with no meta
- `session_tokens`, `_application_passwords` and keys ending in `capabilities` or `user_level` are never served: a manifest listing one under `[users] meta` is refused, and the `meta` interface now denies them on a user whatever `[meta]` names
- Matched against PHP through the test extension (`reference/reads/golden.sh`, its new `profiles` group)

## 2026-12-01: Query vars on every page view, and `SECRET_KEY` for plugins' salts

- An extension's `get_query_var()` was filled only when `parse_request` or `template_redirect` fired for some extension, so a head reading query vars on `wp_head` (Yoast SEO's search and term heads) printed nothing on a site where it was the only extension. The vars are now set once per page view before `parse_request`, whatever hooks the extensions registered, as PHP fills the main query's before any template hook; no hook fires that no extension registered. Proved through the test extension installed with a manifest that grants neither hook, against the plugin it stands in for (`x26vars` in `reference/plugins/golden.sh`)
- `SECRET_KEY` and `SECRET_SALT` are configuration keys, read from `.env` and copied from `wp-config.php` by the wizard as the eight keys and salts are, never generated. `wp_salt()` for a plugin's own scheme takes `SECRET_KEY` where it is set, not `0`, not the placeholder and not the value of another key or salt, else the `secret_key` option, which is then neither read nor stored. For core's schemes `SECRET_KEY` stands in for an unusable `_KEY` and `SECRET_SALT` for an unusable `AUTH_SALT` before their options, and both count when PHP looks for shared values. Matched against PHP's `wp_salt()` in 23 new cases of `reference/auth/salt-golden.php`. The key is a secret: never logged, and tests use fixed values

## 2026-12-01: Tests that assumed the current month

- Three `hyscribe-http` tests failed on the first day of December: they took an upload folder or a date filter for the month the golden was recorded in (November 2026) rather than the month of the test clock; HyScribe was right in each case, and the tests now read the month from the clock

## 2026-11-30: Context reads for extensions: a plugin's hash scheme, feeds, theme features, the site's address, the locale

- Decision ([ADR 0022](docs/adr/0022-extension-host.md) amendment): `wp_hash()` with a plugin's own scheme is served under a new grant, `[capabilities] hash_schemes`, which names each scheme and is listed on the Plugins screen. `auth`, `secure_auth`, `logged_in` and `nonce` cannot be granted: the manifest is refused, the call denied and the salt function answers none for them, so a plugin's scheme never reaches a salt that signs a login cookie or a nonce. `auth` stays served as before. An option grant naming `secret_key` or one of the eight key and salt options now refuses the package
- The salt is `wp_salt()`'s for any other scheme: the site's `secret_key` option, then the scheme's HMAC under it. A site without the option gets it drawn and stored, not autoloaded, on the first such call, as PHP does; this is the one `context` call that writes. A `SECRET_KEY` constant from `wp-config.php` is not read
- No WIT function added. By name through `context`: `is_feed`, `current_theme_supports`, `determine_locale`, `switch_to_locale`, `restore_previous_locale`; through `superglobals.server`: `SERVER_NAME`, `HTTP_HOST`, `HTTPS`
- The site's host and `HTTPS` come from its home URL and address, never from the `Host` header, and sit behind `[request] client`
- A feed holds a page for the extensions' calls, so `is_feed()` answers there; the loop's tags are refused in it, as inside a block template
- `current_theme_supports()` answers from an embedded block theme's exported features or a classic theme's setup, and is refused where core decides by more (docs/EXTENSIONS.md)
- With `en_US` alone installed, `switch_to_locale()` is false for the locale in use and for any other, and `restore_previous_locale()` false, as WordPress 7.1 answers; `determine_locale()` is the acting user's own locale in an action, the site's on the front end and in REST. hs-admin's pages and `_locale=user` requests are refused
- Matched against PHP: ten plugin salts in `reference/auth/salt-golden.php`; the test extension against the plugin it stands in for on nine pages and a feed (`x16context`), in its REST route `ext/v1/context` for a visitor and five roles, and in three activations (`admin-plugins-activate-locale`, `-locale-own`, `-hash`); 1,563 answers of `current_theme_supports()` under seven themes, 32 refused (`reference/theme-supports/golden.sh`, new)

## 2026-11-30: Extension budgets count the time an extension runs

- Decision ([ADR 0022](docs/adr/0022-extension-host.md) amendment): `call_ms` and `request_ms` count the time the extension's thread ran, from the thread's CPU clock, where they counted wall time. On a busy machine a healthy extension that did little work ran past 50 ms of wall time in `init` and while growing its memory, and was reported as a timeout
- Epoch interruption still stops a call; at a deadline the host looks at what the call ran and lets it carry on while it has time of its own left. Fuel was weighed and refused: bulk memory operations cost one unit whatever their size, and its unit is not the milliseconds an administrator approves
- Wall time is the backstop: a call's own wall time is bounded at ten times its budget and an extension's in a request at ten times its request budget, a constant of the host; `REQUEST_TIME_LIMIT` bounds a call with its host calls as before
- A call stopped at a wall time ceiling with time of its own left is a stall (`Fault::Stalled`): logged, the extension stopped for the request, never counted towards disabling. A stalled `init` runs again without compiling the component again, after a wait in memory that doubles from 1 second to 30, so an overloaded machine is not given more to do by every request. `faults.txt` is unchanged
- The CPU clock costs a system call, which measured dearer than a whole call into a component, so it is read only for a span or a host call longer than 50 µs; shorter spans are counted as run in full. A call costs about 0.2 µs more than before
- Linux and macOS read the thread's CPU clock through `rustix`, already a dependency: no new crate, no `unsafe`. Windows has no thread clock fine enough without `unsafe` and counts wall time, as before
- The extension host's tests run under the real budgets again, and the budget tests run on clocks the tests move, so none waits on real time for its outcome

## 2026-11-30: Links and reads of posts, terms and users for extensions

- Decision ([ADR 0022](docs/adr/0022-extension-host.md), SDK 0.6 amendment): Yoast SEO's head and sitemaps read links, terms and users through `context.get` by WordPress's names (`get_permalink`, `get_term_link`, `get_author_posts_url`, `get_search_link`, `get_post_field` of `comment_status` and `comment_count`, `get_the_author_meta`, `count_user_posts`, `get_users`, `get_the_terms`, `get_term`, `get_terms`); no WIT change, the SDK gains a `reads` module. They answer over the request's site, before a page is rendered too, from the link builders and typed queries HyScribe's own pages use
- Decision: users are personal data and take a grant of their own, `[users] profiles = true` for what an author archive shows and `[users] logins = true` beside it for sign in names, both listed on the Plugins screen before activation; terms take the `[taxonomies] read` grant the manifest already had. No grant serves an email address, a password hash or a key
- Decision: an extension shows no more users than the site shows its visitors. `get_users()` lists only authors of published posts, a user's fields answer for another user only with `AUTHOR_ARCHIVES=on`, and with `REST_PUBLIC_USERS=off` and no author archives every user reads as user 0 and the list is empty
- Lists are bounded: `get_terms()` and `get_users()` name a `number` from 1 to 1000
- The served `WP_Query` variables gain `has_password`; `get_terms()` gains `offset` and keeps PHP's array keys where a hierarchical list is thinned or cut
- Matched against PHP end to end: the test extension and the plugin it stands in for print 59 answers a state over `reference/reads/content.sql`, with plain permalinks and with `/%postname%/` (`reference/reads/golden.sh`)

## 2026-11-30: Scripts for extensions and themes

- Decision ([ADR 0022](docs/adr/0022-extension-host.md), SDK 0.6 amendment): `assets.add-data` and `assets.set-script-translations` added at the end of `assets` in the one 0.6.0 package, linked under 0.6 only; no new grant, a script's file being the package's own `public/` as before
- One script queue a page: an extension's scripts go through hs-admin's port of `WP_Scripts`, which gains WordPress 7.1's loading strategy rules (`get_eligible_loading_strategy()`, the move to the footer of a delayed script that has to block), the fetch priority taken from dependents, missing dependencies leaving a script out, and the script text escaping of `WP_HTML_Tag_Processor`; the core scripts a block theme's blocks enqueue keep their own printer and print first, once
- A registration that would make a script need itself is refused, where PHP recurses until it runs out of memory, so printing stays bounded
- `wp_enqueue_scripts` fires for extensions on a block theme's page too; an extension's style there answers `failed` until the block head prints them
- Translations: `wp_set_script_translations()` adds `wp-i18n` and loads nothing on an English site, as PHP finds no file there; on a site in another language it answers `failed`
- A request's registrations are freed with it: the queue keeps none for the life of the process, as it did for a theme's styles, so an extension choosing a new version on every request cannot grow the host's memory
- Matched against PHP: 25 cases of `reference/scripts/golden.php`, the style media and `rtl` cases of `reference/inline-styles/media-golden.php`, and the test extension's scripts on two default install pages against the plugin it stands in for (`x25scripts`)

## 2026-11-30: A classic theme's search form, edit links and head without theme.json

- Decision ([ADR 0023](docs/adr/0023-classic-themes.md) amendment): `get_search_form()` with the theme's own `searchform.php` needs no call back into the component. The host fires the hooks before the file and answers the arguments it sees; the theme renders the file in the instance that asked, and the SDK's new `template::get_search_form` runs the `get_search_form` filter. No WIT change
- `comments_template()` answers its file through `get`, as the Twenty Twenty-One port asks, and nothing away from a post shown on its own
- `edit_post_link()` for a logged in user who may edit the post, linking to hs-admin's post screen; `wp_head()` for a classic theme without `theme.json`, with `classic-theme-styles` and global styles from its theme supports (base layout styles only); `comment_form()`'s `title_reply`; `wp_print_inline_script_tag()` for JavaScript and JSON
- Recorded against PHP: `reference/theme-tags/golden.sh` for both themes, edit links as two users, and `reference/classic-head/golden.sh twentytwentyone core`, a new `core` argument that takes the theme's own callbacks off (`reference/themes/own-callbacks.php`, shared with the tags script)

## 2026-11-30: Hook values that are arrays or objects reach extensions

- Built for Twenty Twenty-One's port: `render_block` and `render_block_{$name}` (the HTML and the parsed block), `the_password_form`, `wp_get_attachment_image_attributes`, `sidebars_widgets`, and `wp_nav_menu()`'s and `Walker_Nav_Menu`'s filters (`nav_menu_css_class`, `nav_menu_item_id`, `nav_menu_link_attributes`, `walker_nav_menu_start_el` and nine more) reach extensions with WordPress's arguments, among core's callbacks by priority (docs/EXTENSIONS.md lists them and what is left)
- Values cross as `types.value` JSON, arrays in PHP's key order and objects as their public fields (`WP_Post` without the three columns the host does not read); no WIT change. An answer of another type than the value leaves it as it was, now also for `wp_robots` and `document_title_parts`
- A menu item of a post type whose labels the registry does not hold (one not shown in REST) now answers as not ported, since its `type_label` is unknown
- `comment_form_defaults` is left for the work that builds `comment_form()` from its arguments' array, where the filter belongs
- Matched against PHP end to end: the test extension and the plugin it stands in for, in its `values` state over `reference/plugins/values.sql`, mark three block theme pages and the test theme's three menus alike (`reference/plugins/values-golden.sh`)

## 2026-11-30: Upload bodies past 4 MiB, and three tests that failed under load

- The 60 second body read no longer buffers every body up to 4 MiB before the routes see it: it bounds the time from a body's first read, and each route bounds its size as it reads (2 MB for most, `UPLOAD_MAX_SIZE` and its form's 1 MiB for uploads and any multipart form, 3 MiB for the setup form). Bodies are read before `REQUEST_TIME_LIMIT` starts, and an upload waiting for one of the 16 turns gets 503 after that limit. PHP has no 413 of its own (Apache's `LimitRequestBody` gives it); its size answer, `upload_max_filesize`'s error, stays checked by the uploads golden
- Extension budgets are wall time (ADR 0022), so a loaded build machine stretched an `init` or a 32 MiB fill past 50 ms and two host tests failed on a timeout they were not about; those tests now run with budgets of the host's 30 second wall, and the budget tests keep the real ones
- The REST replays logged in once and masked that nonce only, so a run crossing a nonce tick saw the next tick's nonce in `X-WP-Nonce`; they now mask it too

## 2026-11-28: Forms reach extensions as PHP's superglobals

- Decision ([ADR 0022](docs/adr/0022-extension-host.md), SDK 0.6 amendment): a new interface in the 0.6.0 package, `superglobals`: `server` (`REMOTE_ADDR`, `HTTP_USER_AGENT` and `HTTP_REFERER` only), `post`, `files` and `uploaded`, read only and unslashed. The client's address, user agent and referer are personal data, so `server` needs the manifest's new `[request] client = true`, listed on the Plugins screen before activation; the form itself needs no grant, as the request is the one the extension answers. The client's address is the one `comment_post::client_ip` takes, `TRUSTED_PROXIES` applied
- Multipart bodies are read into `$_POST` and `$_FILES` as PHP's RFC 1867 reader reads them, checked against PHP's own reader in the oracle's image (`reference/multipart/golden.sh`): `full_path`, nested names, the per file errors, the 20 file limit (files sent with no name do not count), and what PHP drops (a file under a name it does not register drops every later file too; a part with neither name ends the form). Found doing it: HyScribe read a body with a nameless part as no form at all, and counted files sent with no name towards the limit; both now match PHP, for uploads too
- No file is written for an upload an extension reads: its `tmp_name` names a slice of the request's body for `uploaded` only. Any `multipart/form-data` body may now be as long as an upload's, one of the 16 read at once
- `parse_request` fires on page views; with an extension on it, a POST to a page is served as its GET, as PHP serves it, and a POST elsewhere still answers 405. In a REST request a multipart form is the body parameters and the body is empty, as `php://input` is in PHP
- Recorded against PHP with the plugin the test extension stands in for: its `/ext/v1/form` route and a multipart POST to `/ext/v1/items` (`reference/rest/extension.list`), and forms posted to the front end (`reference/plugins/golden.sh`)

## 2026-11-28: Extensions write posts and read the clock

- Two interfaces of SDK 0.6, `posts` (`insert`, `wp_insert_post()`) and `clock` (`time`, `current-time`), for content an activation creates as PHP does (Contact Form 7's first form, Elementor's default kit). The save reuses `hyscribe-write`'s `wp_insert_post()`, split at its `wp_insert_post_data` filter so the hooks fire on the extensions' thread between two database steps rather than inside one; a post type an extension registered is read from its `register_post_type()` arguments
- Grants: the post type in `post_types` and registered by the extension itself, each `meta_input` key in `[meta] keys`. `wp_insert_post_data` joins the sensitive hooks, as it changes a save after its checks; its answer is taken only where it reads back as a row of the same post type
- Served in the Plugins screen's actions as the administrator acting; elsewhere not yet. The activation golden `admin-plugins-activate-posts` (the test plugin inserting two posts, its hooks marking them) matches PHP's rows
- Plugin owned tables stay refused: they need their own grant, schema and switch back decision

## 2026-11-28: Front end URLs an extension answers

- An extension adds rewrite rules and query vars in `init` and answers the front end requests they route from a callback on `parse_request` or `template_redirect`: a status, headers and body of its own, `wp_safe_redirect()`'s redirect, or the 404 page. This is what Yoast SEO's sitemaps need (`sitemap_index.xml`, `<name>-sitemap<n>.xml`, `main-sitemap.css`, a 301 for page 1, a 404). The WIT gains a `rewrite` interface in SDK 0.6
- Core wins where PHP's core would: an extension's top rules go after core's own top rules (REST and sitemaps), its bottom rules after all of core's, as for a plugin's rules added on `init`; a regex core has keeps core's query (in PHP a plugin's would replace it). A REST request never reaches an extension's `parse_request`, where in PHP one below priority 10 would run first. `template_redirect` callbacks below priority 10 run before `redirect_canonical()`, the rest after it
- Bounded: 64 rules and 64 query vars an extension, rules and headers of 1024 bytes, 64 headers and 8 MiB of body an answer, within the extension's own time and memory budgets; the headers it may set are a REST answer's (but `Location`) and `Content-Type` and `Pragma`, so no cookie, security header or file the server in front would send
- With it, the `wp_sitemaps_enabled` filter crosses to extensions, and a sitemap's 404 is sent with `nocache_headers()`, as WordPress 7.1.1's `WP_Sitemaps::send_404()` sends it
- Matched against PHP: the test extension and the plugin it stands in for answer the same 35 requests with plain and `/%postname%/` permalinks (`reference/front-routes/golden.sh`), and the rules come out in PHP's order

## 2026-11-28: The head hooks SEO ports need

- Built for the plugin ports (owner, 2026-11-28): on every front end page `wp_head` reaches extensions on a block theme too, among core's callbacks by priority, and `pre_get_document_title`, `document_title_separator`, `document_title_parts`, `document_title` and `wp_robots` reach them with WordPress's names, values and priorities. A filter core has callbacks on now runs them among the extensions' (`apply_filters_among`), as an action that prints already did; core's callbacks added after plugins load (the block theme's viewport and title tags, the script modules) print after an extension's of the same priority, as in PHP. The title is built where PHP builds it, when the title tag, a feed or the embed page prints it, so its filters run once there.
- Matched against PHP end to end: the test extension and the PHP plugin it stands in for change the head the same way on seven default install requests (home, a post, a page, a search, a 404, a comment reply link, the RSS feed), with the title's parts, separator and text changed and with a title of its own, and with core's canonical link and title tags taken off, recorded by `reference/plugins/golden.sh` into `extension-head.tsv`.
- `hooks::remove_core` (SDK 0.6) takes `wp_head`'s `rel_canonical` (10), `_wp_render_title_tag` and `_block_template_render_title_tag` (1) off, as Yoast SEO's `remove_action()` calls do: the host's list of core callbacks safe to remove grows by these three, granted with `wp_head` among the manifest's actions. The embed page's canonical link, on `embed_head`, stays. `apply_filters_core` now keeps the content where an extension answers something other than a string, so the extensions' filters carry any value, as `wp_robots`'s arrays need.

## 2026-11-28: Page context and escaping for plugins (SDK 0.6)

- Decision ([ADR 0022](docs/adr/0022-extension-host.md), amendment): SDK 0.6 (`hyscribe:sdk@0.6.0`) adds the `context` interface to the `plugin` world, by name as `template` is, so a ported plugin reads the page it runs on: the conditional tags, the queried object's identifying fields, `get_the_ID()`, the request URI, `home_url()`, `get_rest_url()` and `get_locale()`. They are answered from the theme interface's own request state and `hyscribe_render::classic`, now kept for a block theme's page too; on a block theme's page `get_the_ID()` and `in_the_loop()` are refused while the template renders, whose loops move PHP's global post
- Escaping: `esc_html()` and `esc_attr()` run in the component (the SDK's own escaper, out of the `theme` feature); `esc_url()` with its protocols, `wp_strip_all_tags()`, `strip_shortcodes()`, `get_the_excerpt()` (a post of a type the extension may read), `get_avatar_url()` and `wp_hash()` are the host's, as the SDK cannot carry AGPL code. `wp_hash()` serves the `auth` scheme only: the salts of the login cookies and nonces are never an extension's, and nothing is written where PHP would store a missing salt
- Found on the way, for themes too: a conditional tag naming a post, term or taxonomy (`is_page( 'about' )`) was answered as if it named none, and now answers not served; `is_paged()` was true on a 404, which `set_404()` clears
- Tested against PHP 7.1.3 through the plugin the test extension stands in for: in its new `context` state its `body_class` filter adds every answer, recorded on nine pages (front page, post, page, category, author, two searches, two 404s) with the oracle's auth salt fixed by a must-use plugin, all matching

## 2026-11-28: Extension queries, mail and inline styles served

- The host calls `query.posts`, `query.get-post`, `mail.send` and `assets.add-inline`, in the WIT since SDK 0.1, answered `failed` on a live site, which the plugin ports wait on. They are served without a WIT change ([ADR 0022](docs/adr/0022-extension-host.md), amendment of 2026-11-28): `WP_Query` through the post query the front end uses, read in the page view's or the action's transaction, with `post_status`, paging, the order, `title`, `meta_query` (first order clauses, `REGEXP` among the comparisons), `no_found_rows` and sticky posts as `WP_Query::get_posts()` reads them; `get_post()`; `wp_mail()` through the mail transport of ADR 0016; and `wp_add_inline_style()` on an extension's stylesheet. What is not ported answers `failed` as not served, as listed in docs/EXTENSIONS.md
- Security: every meta key a query names needs the manifest's meta grant, as reading the meta does; inline styles go through the escaping WordPress 7.1.3 gives `</style>` inside them
- Checked against PHP: the test extension's new routes and the plugin it stands in for run the same fourteen queries, `get_post()` and `wp_mail()` for a visitor and each role (`reference/rest/extension.list` over `extension.sql`), and the inline styles against `reference/inline-styles/golden.php`
- An action's extensions now answer `is_admin()` as true, as PHP's activation runs in the admin

## 2026-11-28: Read only options and the content filter chain for extensions

- Extensions read ten site options without an options grant (`blogname`, `blogdescription`, `home`, `siteurl`, `html_type`, `timezone_string`, `gmt_offset`, `date_format`, `time_format`, `start_of_week`); `admin_email` and `disallowed_keys` keep the grant as the owner's address and moderation list. ADR 0022's amendment.
- `the_content` on the front end now runs the extensions' callbacks among core's by priority, and an extension can take core's callbacks off the hook (`hooks.remove-core`, `restore-core`: `wpautop`, `wptexturize` and the rest of core's list) for the request, as a page builder at priority 9 does. Matched against PHP by `reference/plugins/golden.sh`. The WIT gains two functions at the end of `hooks`; the package version is as it was.

## 2026-11-28: Classic theme front end tags

- The theme interface's tags Twenty Twenty-One's templates call are answered as PHP answers them: menus, sidebars, dates, authors, the edit link, terms, the post thumbnail, pagination and post navigation, `pings_open`, `wp_unique_id` (one counter with the page's blocks) and `get_template_directory_uri`; a tag that answers a value prints it as `echo` would.
- `widgets_init` fires after `after_setup_theme` on every request with extensions, as `init` fires it in PHP, so a theme's sidebars are registered. `register_sidebar` now answers its ID.
- `reference/theme-tags/golden.sh` takes the theme's own callbacks off before it records, since a port adds them through the same hooks; Hello Elementor's goldens were recorded again (only `body_class` changed) and Twenty Twenty-One's added.
- A classic theme without `theme.json` gets the group block's inner container back (`wp_restore_group_inner_container()`), and `add_theme_support()`'s argument keys are kept for the custom logo's `unlink-homepage-logo`.
- Not served: `get_search_form()` rendering the theme's `searchform.php` (the host cannot enter a component that is rendering; a protocol like `comments_template`'s file answer is an open choice), and `edit_post_link` for a logged in user.

## 2026-11-28: v0.2.0-rc.2 in place of rc.1

- The `v0.2.0-rc.1` tag's CI stopped at the format check (one line of the registry's version reader), before any build or release; nothing was published from it. The tag is kept and the candidate is tagged again as `v0.2.0-rc.2` from the fixed `main`, with no other change.
- Published as a pre-release the same day with archives for Linux, macOS and Windows; its container image, the first, went to Docker Hub and GHCR for amd64 and arm64 under `0.2.0-rc.2` only.

## 2026-11-27: v0.2.0-rc.1, the first release candidate

- Tagged from `main` with the work since v0.1.0: the Windows archive, the container image per published release (Debian slim, amd64 and arm64), extension REST routes (SDK 0.5) and three closer matches with PHP. A version with a hyphen is drafted as a pre-release, so it is never GitHub's latest release and its image gets only its own tag.
- Found while preparing it: the plugin installer read a pre-release HyScribe as 0.0.0 and refused every plugin; it now holds `0.2.0-rc.1` to `0.2.0`. The recorded admin pages mask every HyScribe version the admin's look prints, not only the footer's, so a new version no longer changes them.

## 2026-11-27: Windows archive

- Decision ([ADR 0005](docs/adr/0005-single-binary-distribution.md), amendment of 2026-11-27): Windows amd64 is a release platform from the release after v0.1.0, as `hyscribe_<version>_windows_amd64.zip` with its `hyscribe-latest-windows-amd64.zip` alias: the same files as the other archives, the binary being `hyscribe.exe`, with no installer or MSI. Built on a GitHub-hosted Windows runner (`windows-2025`) with Visual Studio's toolchain and the C runtime linked in, never cross-compiled; unsigned for now; arm64 Windows not built
- The service keeps its design and commands rather than becoming a Windows service: a detached background process holding the lock that decides "running", the lock on `run/hyscribe.lock` beside the pid file because Windows locks refuse reads, and in place of signals a named pipe of the server's that only its own user, administrators and the system can write to (a stop request taken as SIGTERM, then a kill request as SIGKILL). Everything stays in safe Rust; no `unsafe` was added
- Ported behind `cfg(windows)` with Unix unchanged: file modes (none on Windows; files take the folder's access list), the `.env` mode check (not run), the console's echo for the terminal wizard's passwords (through `winapi-util`, already in the tree), the kernel's random source (`getrandom`, already audited, where Unix reads `/dev/urandom`), the extension runtime's file stamps, `DB_HOST` sockets (refused: the driver has no named pipes), upload names Windows would misread (device names, `:`, trailing dots and spaces, refused there), and Site Health's build target. Not matched and documented instead: the root refusal (an administrator is not told apart), free disk space, and Windows's certificate store (only a PEM bundle named by `SSL_CERT_FILE`)
- Line endings: `.gitattributes` (`* -text`) checks every file out as stored, so the templates, goldens and embedded files keep LF on Windows
- CI's `windows` job runs clippy, a build, the tests of the crates that need no database and the Windows tests of `hyscribe-service` and `hyscribe-http`; the release's `build-windows` job builds the zip twice and compares the bytes (the same), checks that no C runtime has to be installed, and smoke-tests it in Git for Windows's bash against the default install fixture in MariaDB 11.8's zip for Windows. The release carries a third SBOM, for Windows

## 2026-11-27: A container image, built from the release archives

- Decision ([ADR 0005](docs/adr/0005-single-binary-distribution.md), amendment): the optional container image of the decision is built, as `docker.io/hyscribe/hyscribe` and `ghcr.io/hyscaler/hyscribe` (the same digests), for `linux/amd64` and `linux/arm64`, tagged `<version>`, `<major>.<minor>` and `latest`. The archives stay the primary distribution; macOS and Windows users run the Linux image under Docker Desktop
- Assembled, not compiled: `docker/Dockerfile` copies the binary, licences and docs out of the two Linux release archives onto distroless's `static-debian13` (`nonroot`, pinned by digest, CA certificates and no shell). It has no `RUN`, so the arm64 image needs no emulation, and `scripts/docker-image.sh` checks that each architecture's binary is its archive's byte for byte. Timestamps come from the commit and BuildKit's provenance is left out, so a rebuild without cache gives the same digest, which the release compares
- `HYSCRIBE_HOME`: the installation's folder was the binary's own, which in a container would put the binary in the data volume and keep an old one there past every upgrade. The environment variable now names another folder (absolute and existing, or the start stops); the image sets it to its volume `/hyscribe`. Archive installs are unchanged
- Publishing: the release workflow's publish job, for a `v*` tag only and after every gate, pushes to GitHub Container Registry with the job's own token (`packages: write` there only), attests the image, and copies the same manifest to Docker Hub with `docker buildx imagetools create` when the secrets `DOCKERHUB_USERNAME` and `DOCKERHUB_TOKEN` are set; without them it logs a notice and the release goes on. Manual runs build and check the image and push nothing
- Tested on the self-hosted Linux runners: CI's package job and the release's amd64 build make the image from the fresh archive and run `scripts/docker-smoke-test.sh` against the default install fixture: an existing site from the environment, then a new site through the browser wizard answered with curl, a restart from the volume, the health check and clean stops, as the image's user on a read only root filesystem
- Trying it: `docker/compose.yaml` runs the image with MariaDB 11.8 on `127.0.0.1:8080`, the password in Compose's own `.env`; `compose.existing.yaml` adds a copy of an existing site's dump and `wp-content`. `docs/operators/docker.md` covers both, upgrades, backups of the volume, logs and the security defaults
- Changed the same day, before any image was pushed: the image is built per published release by `docker.yml` from the release's own archives on GitHub (each archive's build attestation and its `SHA256SUMS.txt` line checked, then `ADD --checksum`), on Debian `trixie-slim` pinned by digest with Debian's CA certificates, for amd64 and arm64 with every build step on the build host's platform (no emulation). The release and CI workflows no longer build it, so the distroless base and the release job's publishing above are replaced. v0.1.0 gets no image, as its binary has no `HYSCRIBE_HOME`; the first release after this one is the first with an image.

## 2026-11-27: Extension REST routes served (SDK 0.5)

- Decision ([ADR 0022](docs/adr/0022-extension-host.md), amendment): an extension's `register_rest_route()` routes are served through hyscribe-rest after core's routes, so no extension can shadow a core route, and core namespaces are refused at registration; a permission callback is required and allows only on `true`; an answer may set only a listed set of headers; a fault inside a route gives PHP's fatal error answer and counts as any callback's fault. SDK 0.5 (WIT `@0.5.0`; 0.1 to 0.4 still link) adds `rest::response` and `rest::error`.
- Tested against PHP: `reference/rest/extension.list` with the plugin the test extension stands in for, 240 cases (40 requests as a visitor and five roles), all matching but PHP's JSON fatal error body, which also carries the PHP error and stack. Not served yet: batches to an extension route (501), route schemas, `_embed` of extension links, request headers beyond the content type.

## 2026-11-27: Three small differences from PHP closed: slash runs, X-Redirect-By, and pagination arithmetic

- Slash runs in the path under plain permalinks: `redirect_canonical()` collapses `//` in the path for every request, and HyScribe did so only under pretty permalinks. `//` answered 200 where PHP redirects 301 to `/`, `//index.php` redirected to `//`, and `/blog//` on a site in a folder answered 200. The plain path now strips a trailing `/index.php`, replaces an inner `/index.php/`, adds the front page's slash and collapses runs of slashes in that order, as PHP does, and a request such as `//blog/` outside a site's folder is redirected into it. `reference/pages/default.list` and `folder.list` gained 55 cases (plain, `/%postname%/` and a date structure, root and folder sites, with and without query strings) recorded from PHP.
- `X-Redirect-By: WordPress` was sent by the login, admin and comment redirects and missing from the others PHP makes with `wp_redirect()`: the canonical 301, the feed 301, the favicon 302 and the trackback 302 now send it too, through one helper. The value is PHP's default; ADR 0008 keeps it unbranded on purpose. `reference/pages/golden.sh` and `reference/trackback/golden.sh` now record the header as a last column, and the tests compare it. Redirects PHP does not make through `wp_redirect()` (the `/wp-login.php` and `/wp-admin` forwards to hs-login and hs-admin, and the setup wizard's) are unchanged.
- REST pagination: an `_envelope` holds `X-WP-Total` and `X-WP-TotalPages` as strings for comments and as numbers for every other collection, as PHP's controllers set them. An `offset` past the integers, such as `9223372036854775807` on tags or users, now gives the page PHP computes (`(int) ceil( ( $offset / $per_page ) + 1 )`, with its float arithmetic and the cast that wraps to a negative number), so the `Link` header carries `rel="next"` with a negative page where HyScribe sent `rel="prev"`. `reference/rest/pagination.list` records 50 requests for each identity.

## 2026-11-26: macOS archives, and the workflows arranged for two runners

- Decision ([ADR 0005](docs/adr/0005-single-binary-distribution.md), amendment): macOS is a release platform from the release after v0.1.0, as `hyscribe_<version>_darwin_arm64.tar.gz` and `hyscribe_<version>_darwin_amd64.tar.gz` with their `hyscribe-latest-darwin-<arch>.tar.gz` aliases. The same plain binary in a `tar.gz` as on Linux; no disk image, installer or app bundle. Built on a GitHub-hosted macOS runner (`macos-15`) with the Rust of the Linux image, never cross-compiled; the Linux builds stay on the self-hosted runners
- What had to change for macOS was small, since the code already kept to what Unix systems share: outbound TLS found no certificates (the probe HyScribe uses does not know macOS's bundle, `/etc/ssl/cert.pem`, which is now the fallback when the probe names no file; nothing changes on Linux, where the probe already looks there), Site Health's build target read `aarch64-macos` (now `aarch64-apple-darwin`, the one item compiled for macOS only), and the service's tests ran `/bin/true`, which macOS keeps elsewhere. `scripts/package.sh` and `scripts/third-party-notices.sh` keep to what GNU and BSD tools share and to bash 3.2; the archive is written by GNU tar on both systems (Homebrew's on macOS), and the notices list the crates each system links, which differ by three. The Linux notices are byte for byte what they were
- The macOS binary links `libSystem` and `libiconv`, targets macOS 11.0, and is not signed with a Developer ID or notarised: a copy downloaded with a browser is quarantined and has to be allowed by its user, one fetched with `curl` is not. The documentation says so and how to allow it. Signing is an open decision
- Smoke test on macOS: the runner has no Docker, so `reference/default-install/db-native.sh` loads the default install fixture into a MariaDB 11.8 installed on the runner, and `scripts/smoke-test.sh` runs unchanged against it for both archives, the Intel one under Rosetta. A rebuild on the runner gives the same bytes for both architectures. CI's `macos` job runs clippy and builds the binary for both targets, and runs the tests of the fifteen crates that need neither the fixture database nor the Theme Test Data, natively and under Rosetta (650 tests each). Everything else runs on Linux only (docs/TESTING.md, "What runs on macOS")
- CI for two runners: the Linux jobs are two chains, coverage, switch-back and screenshots, and checks, package and fuzz, so two jobs are ready at any time and none waits for a runner. `CARGO_BUILD_JOBS` and `RUST_TEST_THREADS` are 12 in every Linux job, the processor time a job gets, where cargo counted every core of the machine
- The release waits for the gates: a `v*` tag starts CI only, and CI's last job calls the release workflow once every other job has passed, so nothing is built for publishing before the gates are green. A called workflow was chosen over a workflow started by CI's completion because the release then keeps the tag as its ref (the version check and the build provenance name it) and waits through an ordinary `needs` in the same run. The release's manual dry run is unchanged, and a manual CI run can rehearse the whole tag path with `release_dry_run`, publishing nothing. The release now carries an SBOM for each system

## 2026-11-26: v0.1.0, the first release

- The repository is public and `v0.1.0` is tagged on `main`. The tag's CI run passed all six jobs (checks, package, coverage, the switch-back suite, the screenshot comparison and a short run of all 64 fuzz targets), and the release run built the x86_64 and arm64 archives reproducibly, attested them and published the release with its checksums and SBOM
- The install commands of the README were run against the published release: the download, the checksum and `gh attestation verify` all pass
- The licence file carries one line above the licence text, naming the project and pointing to `NOTICE`; `NOTICE` says whose trademarks HyScaler and HyScribe are. `AGENTS.md` now holds the project instructions, with `CLAUDE.md` and `GEMINI.md` as links to it
- Next for the workflows: chain the CI jobs, and make the release wait for CI

## 2026-11-25: The open findings of the writes' security review closed (S-12 to S-15)

- The five findings docs/SECURITY_MODEL.md still listed as open were checked again against the code as it is now. Two had changed under their own wording: the extension runtime the first waited for exists, and the claim of the fourth, that no value a request controls reaches a REST header, did not hold
- S-15, fixed: the names of a collection's query parameters reach its pagination `Link` header unencoded, as in PHP (`urlencode_deep()` encodes values only), and a header the `http` crate cannot carry turned the whole answer into an empty 200. No header could be added that way, as such a value is refused whole. The REST server now collapses a header's white space as `WP_REST_Server::send_header()` does, and the HTTP layer leaves out a header it still cannot carry, keeping the status, the other headers and the body. PHP under Apache answers 500 for those bytes, a difference listed in docs/COMPATIBILITY.md. Recorded from PHP: ten requests added to `reference/rest/search.list` and two writes to `reference/rest/invalid-input.list`, which now records over `invalid-input.sql` so a new post gets the ID the tests give it
- The other places `hyscribe-http` sets a header from a value that is not constant were read for the same pattern, and one had it: a canonical or feed redirect whose location kept a control byte from a nested query key was sent with its status and no `Location`. Both now go through `wp_sanitize_redirect()`, as `wp_redirect()` sends them. The rest hold: the login, admin and comment redirects are sanitized already and replace a value they cannot carry with an empty one, the redirects to hs-admin and the login carry the request's own path and query, which a parsed URI holds only in bytes a header carries, and the front end's `Link` headers and the static files' headers leave such a header out. A test walks the front end's, the feeds' and the admin's redirects with control bytes in the query. Known gap: for a nested key that is only control bytes PHP's canonical redirect numbers the key (`v[0]`) where this one leaves it empty (`v[]`)
- S-12, fixed (ADR 0022's 2026-11-25 amendment): "a hook never skips a check" is now held by the grants. The hooks that can answer a REST request before its checks or replace what they let through, that change a save or an upload after its checks, or whose answer decides a check are sensitive hooks: named as a plain action or filter they refuse the package. Sensitive rather than refused, as plugins use them for real work and the sensitive grant is the ADR's answer to a hook that changes who may do what. No callback runs on the REST hooks among them today, their values not crossing yet; the test extension attaches to two of them and a REST answer and a save stay as they were
- An extension's REST routes are recorded by the runtime and not yet served by the REST server; docs/EXTENSIONS.md and the SDK's documentation now say so
- S-13, accepted with tests: every upload route is recorded against PHP with names that step out of the folder, absolute and backslashed paths, a NUL, a line feed, a leading dot, only dots, a device name, a name over 255 bytes and one that is not UTF-8 (38 cases added to `reference/upload-routes/cases.list`, whose golden now also keeps each new attachment's title, GUID and `_wp_attached_file`, and whose script fails if a file appears outside the uploads folder). The file, the rows and the answers are PHP's, and nothing is written outside the folder. One difference was found and fixed: PHP reads a form part's header line as a C string, so a NUL ends it, and the multipart reader now does the same
- S-14, accepted: names that are not UTF-8 sanitize as in PHP by now. The one difference left is the stricter way: a file sent to `wp/v2/media` as a form under such a name is refused with nothing stored, where PHP stores the file, fails to insert its attachment and leaves the file
- S-16 stays as it was: not a security finding

## 2026-11-25: The front end for logged in users

- "View" and "Preview" from hs-admin answered 404 for anything unpublished: the front end never read the login cookie, so every request was a visitor's. It now finds the user as `determine_current_user` does outside the admin (the auth cookie, else the logged in cookie, through the cookie verification hs-admin uses) and applies `WP_Query::get_posts()`'s check of a singular query's post with the ported `map_meta_cap()`: drafts, pending and scheduled posts are previewed by who may edit them (dated now, unless scheduled), private posts shown to who may read them, trash, auto-drafts and revisions to nobody, a post of an unregistered status to who may edit it
- Lists follow `WP_Query` for a logged in user too: the main query, query blocks, feeds and adjacent post links add private posts by `read_private_posts` (else the user's own), a search finds password protected posts, a private post the user may read gets its pretty link, the body has `logged-in` and the footer no speculation rules; `_set_preview()` shows the latest autosave for a verified preview nonce, which also keeps a published post's preview from its canonical redirect, for a visitor as well
- `nocache_headers()` now go out with every front end answer to a logged in user, as `WP::send_headers()` sends them; a visitor's answers keep their headers (PHP also sends them for a visitor's 404, a redirect from one and a password protected post, which is left for later)
- Matched to PHP by `reference/private-views/golden.sh`: 553 requests as a visitor and as an administrator, editor, author, contributor and subscriber over posts and pages of every status, their own and others', plain and pretty, with a page whose query block lists posts, comment feeds, author archives and a preview nonce of another post; a tampered, expired or deleted user's cookie gets a visitor's answer byte for byte, and a user whose role was lowered gets the new role's
- Reviewed as access control before the merge, each finding first as a request PHP answers otherwise. The comment feed of one post (`?p=<id>&feed=rss2`) listed the approved comments of a private post or a draft to anyone, a visitor included, and had since before this work: `WP_Query` loads a singular feed's comments only after its status check, and the feed now lists them only for a post the user is shown. A `pagename` finds pages only again: the port had let an attachment stored as published or private through to the attachment page. A feed is rendered as its user reads it, so a private post they may read has its pretty link there as on a page
- Not ported: the toolbar and the comment form of a logged in user on the front end (the golden's users turn the toolbar off in their profiles, its posts have comments closed), trackbacks and attachment pages for a logged in user, and `_set_preview()`'s term, thumbnail and meta filters

## 2026-11-25: Author archives behind `AUTHOR_ARCHIVES` (ADR 0006 amendment)

- A comparison of the release binary with PHP WordPress 7.1.3 found `/author/admin/` and `/?author=1` answering 404 on HyScribe and 200 on PHP. This was the deliberate refusal of ADR 0006 and docs/SECURITY_MODEL.md (author archives give away login names), not a missing port
- Decision (2026-11-25): build the planned opt-in key. `AUTHOR_ARCHIVES` is off by default and read as every yes or no key; off, every author-shaped request answers the same 404 as before, which a test walks (`?author=1`, `?author=1,2`, `?author=-1`, `?author_name=admin`, `?p=1&author=1`, `/author/admin/` with its page and feed)
- On, author archives follow `WP_Query`: `author` as its sorted IDs (`author__in`, or `author__not_in` for any that is not positive, a numeric zero asking for none), `author_name` as its sanitized last path part, both applying together; `handle_404()` keeps the archive of an existing author with no posts; `redirect_canonical()` sends `?author=N` to `/author/<nicename>/` only for an author with a published post of any type and not past the first page; the template hierarchy (`author-<nicename>`, `author-<id>`, `author`), the document and query titles (`the_author`'s ent2ncr), body classes, the author feed link (for an ID of 0, the first post's author, as `$authordata` is left), the REST link to `/wp/v2/users/<id>` and the queried object ID the pages list compares
- The classic theme host answers `is_author()`, and `the_archive_title()` and `the_archive_description()` of `$authordata`, as PHP does
- Matched to PHP by `reference/pages/golden.sh authors` (73 requests over `reference/pages/authors.sql`), the Theme Test Data lists of the five block themes (their ten author archives each, recorded earlier and no longer skipped) and `reference/theme-tags/golden.sh` (eleven author archives of `reference/theme-tags/authors.list`)
- Not ported, answering as with the key off: an author with any query var but `paged` and `feed` (a search, a date, a term, a post); `is_author()` naming an author answers 501. The query pagination block's pretty links are a gap on every archive, listed in `pages-authors-known.tsv`

## 2026-11-25: MP4 and QuickTime uploads (ADR 0020 amendment)

- The second half of the MP3 and MP4 decision: `hyscribe-image`'s `getid3` reads MP4, M4A, M4V, QuickTime and 3GPP files as getID3's `audio-video.quicktime` module and `analyze()`'s sums do, for what `wp_read_video_metadata()` and `wp_read_audio_metadata()` keep: length, size, codec, data format, bitrates, the audio array, `created_timestamp` and the first cover picture, made an attachment of its own as an MP3's is. Taken under the GNU GPL version 3, as the MP3 port is
- Matched to PHP by `reference/getid3/golden.sh` over the corpus (ten more ffmpeg files) and the built files of `reference/getid3/mp4-samples.py`, by the upload routes' golden and by the write oracle's MP4, M4A, MOV and M4V actions; what depends on PHP's memory limit, reaches another getID3 module or is not ported answers 501 (listed in the amendment). Fuzz target `upload_quicktime`
- A video attachment's content now starts with the player `prepend_attachment()` makes (`wp_video_shortcode()` with its size and poster), through the shortcode port; the REST media answer no longer refuses a playable video, and the upload routes' answers for MP4, MOV and M4V uploads match PHP's

## 2026-11-25: Writes no longer fail on a row PHP changed meanwhile (ADR 0012 amendment)

- `GET /hs-admin/` answered 500 with MariaDB error 1020 while PHP WordPress loaded its dashboard on the same database. Reproduced with two connections on the fixture's MariaDB 11.8 (`REPEATABLE-READ`, `innodb_snapshot_isolation` on, the default since 11.6.2): an action began, another client committed a change to the `cron` option, and the action's update of that row failed with 1020, whether or not the action had read it
- Every writer connection now turns `innodb_snapshot_isolation` off for its session where the server has it, so an action writes over a row committed meanwhile and the last save wins, as ADR 0012 already decided and as on MySQL and older MariaDB; the isolation level is unchanged. Actions are not retried: some have side effects outside the database, and deadlocks still roll an action back whole
- Test: `a_row_changed_by_another_client_is_written_over` in `hyscribe-db`, which failed with 1020 before the change

## 2026-11-25: Porting help in the welcome banner and the footer (ADR 0008 amendment)

- The welcome banner links the release notes of HyScribe's version on GitHub instead of the About page, asks people trying HyScribe out to write to contact@hyscribe.com for help porting custom themes or plugins, and takes the brand's colours and mark; the footer adds a `mailto:` link whose subject names the site's domain (from the stored home URL) and whose body names the home URL and HyScribe's version
- Done in hs-admin and in the oracle's look plugin alike, and the admin goldens are re-recorded from PHP

## 2026-11-25: The site folder in the admin's own URLs

- hs-admin answered with the path below the site's folder as `$_SERVER['REQUEST_URI']`, so what PHP builds from it lost the folder of a site at `http://host/blog`: the `redirect_to` of the login redirect (`auth_redirect()`), the canonical link (`wp_admin_canonical_url()`), the `_wp_http_referer` fields and every link or redirect made from the request's query (a page past the last, the list screens' links, an extension settings page's `settings_fields()`). The request URI now carries the folder, from the `siteurl` option, and the path below it only routes
- A login posted to the URL a visitor was sent to answers 200 and not a redirect when its query carries `reauth`: `wp-login.php` redirects only without it (`! $reauth`), and the form's own action has no query, so a browser is redirected; checked, not a bug
- No PHP oracle serves from a folder, so the expected values are derived from the source of the functions named in the tests (`crates/hyscribe-http/src/admin/tests/folder.rs`)

## 2026-11-25: Archive, site and 404 titles are texturized

- A category's or tag's name goes through `single_cat_title` and `single_tag_title` (`wptexturize()` and `strip_tags()`) and another taxonomy's name as it is, then through `document_title`'s `wptexturize()`, `convert_chars()` and `esc_html()`, as `wp_get_document_title()` does; the term name had been escaped first, so its quotes printed as `&quot;`
- The site's name and tagline in the title go through the `bloginfo` filters (`wptexturize()`, `convert_chars()`, `esc_html()`), as `get_bloginfo( 'name', 'display' )` does, and the 404 title is built by `document_title` like the others; before, a name or tagline with quotes, an apostrophe, dashes, an ellipsis or an ampersand was escaped only
- Matched to PHP by `reference/pages/golden.sh titles`, which now also records category, tag and post format archives with such names (plain and pretty), and the home page, a post, a category, a search and a 404 under a site name and tagline of that kind

## 2026-11-24: MP3 uploads (ADR 0020 amendment)

- Decision: MP3 and MP4 files must upload. MP3 is ported first: `hyscribe-image`'s `getid3` reads the frame header, the Xing, Info and VBRI headers, the LAME tag and the ID3v1 and ID3v2 tags as getID3 does, for what `wp_read_audio_metadata()` keeps; an audio attachment's title and text come from its tags as `media_handle_upload()` writes them, and a cover picture becomes an attachment of its own and the audio's thumbnail, as `wp_generate_attachment_metadata()` makes it
- getID3 is offered under several licences; the port is taken under the GNU GPL version 3, which the AGPL may be combined with (ADR 0020 amendment, read as ADR 0004 reads WordPress's licence)
- Matched to PHP by `reference/getid3/golden.sh` over the corpus and 506 built MP3 files (`reference/getid3/mp3-samples.py`), by the upload routes' golden and by the write oracle's `upload-*-mp3*` actions; what getID3 would warn about, rescan or read another way answers 501. Fuzz target `upload_getid3`

## 2026-11-24: The mark in the post editor's publish panel (ADR 0008 amendment)

- The editor bundle's WordPress logo fallback (`svg.components-site-icon` in the publish panel, shown when the site has no Site Icon) is painted over with the HyScribe mark by a style rule on the block editors' pages, in hs-admin and in the oracle's look plugin; the bundle stays unmodified and a Site Icon (an `img`) is never covered
- Checked in the 7.1.3 bundles: the post editor's back button and the site editor's site hub draw arrows, so only the publish panel shows the logo; the editor goldens are re-recorded

## 2026-11-24: SDK 0.4, admin pages and the settings API (11.4)

- The WIT package is `hyscribe:sdk@0.4.0` with a new `admin` interface: `add_menu_page()`, `add_submenu_page()` and `add_options_page()` with its kin, `register_setting()`, `add_settings_section()`, `add_settings_field()`, `settings_fields()`, `do_settings_sections()` and `submit_button()`, registrations taken in `init` only (ADR 0022 amendment)
- hs-admin's menu adds the active extensions' pages as `admin_menu` adds a PHP plugin's (`$admin_page_hooks`, `$_registered_pages`, positions, the copied parent entry, plugin links and their current classes, the command palette's `menu_page_url()`), and serves a page at `admin?page=<slug>` or under its core menu (`options-general?page=<slug>`) after `user_can_access_admin_page()`, its body what its callback answers; checked against PHP on the Plugins screen views and six page views as the administrator and an editor (`reference/plugins/golden.sh`, `extension-admin.tsv`)
- No new grant: pages show only to users with their capability, which the host checks; a setting needs its option's grant; slugs are restricted to letters, digits, `_` and `-`
- A page's callback runs only when it is on the page's hook for the user, as `admin.php` checks: a top level page asked under another menu by a user without its capability answers PHP's "Cannot load" 500, where the callback had run. `settings_fields()` prints only a settings group the extension registered, and a page's icon is a plain `dashicons-` class
- Not yet: the save through `options.php` (501), `add_users_page()`, hidden pages, other query arguments, `add_settings_error()`, a setting's `default`, other extensions' callbacks on a page hook, the current user and nonces through `auth` on a page, admin-ajax handlers

## 2026-11-24: A home URL in a folder: redirects, login, admin and bundled files

- Canonical redirects under plain permalinks keep the home URL's folder once (`/blog` goes to `/blog/`, not `/blog/blog/`), checked against PHP's redirects for a `home` in `/blog` (`reference/pages/folder.list`)
- The login, hs-admin, its loaders, the admin redirects and the bundled and uploaded files answer under the home folder (`/blog/hs-login`, `/blog/wp-includes/...`); a request outside the folder, beside it (`/blogs`), doubled or climbing out of it reaches none of them
- PHP's REST index under the folder is compared (`reference/pages/folder-rest.list`); its login and static files have no PHP counterpart in the oracle, which serves its files from its root, so those are covered by tests of HyScribe's own behaviour alone

## 2026-11-24: hs-admin's footer credits HyScaler (ADR 0008 amendment)

- The admin footer's sentence now reads "Thank you for creating with HyScribe. HyScribe is developed and supported by HyScaler", HyScaler linked to hyscaler.com, inside the same span and still through `admin_footer_text`: the attribution `NOTICE` asks a copy or fork to keep, shown in the interface's Appropriate Legal Notices
- Admin footer only; the oracle's look plugin maps the same string, so the admin goldens stay differential and are re-recorded

## 2026-11-24: List search forms and the bare admin URL

- `/hs-admin` without its slash answers a 301 to `/hs-admin/` with the query kept, as Apache's directory slash does for `/wp-admin`, in place of an empty 501
- The Posts, Pages, Comments, Users and Media lists answer their search forms as a browser submits them: the nonce, the referer and the idle `action`, `action2` and `filter_action` fields no longer turn the request away, and the redirect PHP makes without the nonce and the referer is made after the screen's own checks. The Categories and Tags search forms send `post_type=post`, which is read. `reference/list-search/golden.sh` records PHP's answers for each role
- An author asking for the Pages list gets `edit.php`'s own refusal ("not allowed to edit posts in this post type") as PHP gives it, the menu's only for users who cannot edit posts at all
- Not ported, as before: a Plugins search with a term

## 2026-11-24: The template tags of classic templates, and a theme's public files (10.5)

- The host answers the tags Hello Elementor 3.5.2's templates call, for any classic theme (`hyscribe_render::classic`, over the block renderers' ports): `bloginfo` and `get_bloginfo`, `home_url`, `esc_url`, `esc_attr`, `esc_html`, `wp_kses_post`, `the_title`, `get_the_title`, `get_permalink`, `the_permalink`, `get_the_ID`, `get_post_type`, `post_class`, `the_content`, `the_excerpt`, `has_post_thumbnail`, `get_the_post_thumbnail`, `wp_link_pages`, `has_tag`, `the_tags`, `post_type_supports`, `comments_open`, `the_archive_title`, `the_archive_description`, `get_search_query`, `$wp_query->max_num_pages` (as `max_num_pages`), `previous_posts_link`, `next_posts_link`, and the comments: `comments_template()` sets the comments up for the theme's own `comments.php`, then `have_comments`, `get_comments_number`, `wp_list_comments`, `the_comments_navigation` and `comment_form`
- The global post follows the loop and `wp_reset_postdata()`; content, excerpts and images count on through the page as PHP's globals do
- Checked against PHP: `reference/theme-tags/golden.sh` records the new tags on all 132 pages, over the default install and over content with a featured image, a tag, threaded and paged comments and an untitled post in pages; all match, Hello's `comments.php` played by a stand-in from the tags
- `wp_link_pages()` adds `preview=true` on a preview, as `get_preview_post_link()` does (the post content block too)
- An installed theme's files are served at `/wp-content/themes/<slug>/...` from its package's `public/`, with the embedded themes' content types, `Last-Modified`, an `ETag` and conditional requests; a path outside `public/`, a hidden file, a link leading out and PHP source are not found
- Not yet: the compat comments template for a theme without `comments.php`, comments on a password protected post, a term's archive description, `get_pagenum_link()` under `index.php` permalinks, the Themes screen for an installed classic theme

## 2026-11-24: PDFs upload without previews (ADR 0020 amendment)

- Decision: a PDF uploads without `-pdf.jpg` previews, as PHP WordPress writes it on a host without Imagick and Ghostscript; `_wp_attachment_metadata` holds `filesize` alone, and no PDF renderer is added
- Oracles: the upload goldens add the must-use plugin `reference/uploads/no-pdf-preview.php` (no image editor while a PDF's metadata is made); the upload routes and two write oracle actions match PHP row for row

## 2026-11-24: Word, Excel and PowerPoint 97 to 2003 uploads (ADR 0020 amendment)

- Decision: the old Office files upload. `hyscribe-image`'s `fileinfo` reads Compound File Binary files as libmagic's `file_trycdf()` types them (summary information, then entry names, then streams), ported from the source of the libmagic PHP's `fileinfo` carries; `.doc`, `.xls`, `.ppt` and their kin on WordPress's list get the attachment of any other document
- 501 stays where libmagic could read otherwise: damaged or cut files, larger sectors or tables, unusual properties, and files libmagic's earlier tar or SIMH tape tests may take. Bounded and linear, fuzzed by `upload_fileinfo`
- Oracles: about 670 Compound File Binary samples in `fileinfo.tsv`, the type checks of the three corpus files under other names, the upload routes and seven write oracle actions

## 2026-11-23: A HyScribe colour scheme by default (ADR 0008 amendment)

- A HyScribe colour scheme is the default in place of Coffee for users without a scheme, with `modern` or an unknown one (nothing is written): WordPress's own colour Sass with the brand's colours as variables (`crates/hyscribe-assets/colors/hyscribe/colors.scss`), compiled by `reference/admin-colors/build.sh` with pinned dart-sass, rtlcss and clean-css after it rebuilds core's Coffee byte for byte, served under `/hs-admin/css/colors/hyscribe/` with an `ETag` only
- Ink menus and toolbar, Scribe Blue highlight, links and buttons, Navy submenus, Sky focus text, Nib Gold bubbles, Paper background; every text pair on the menu and toolbar meets WCAG AA (ratios in the amendment). The picker lists HyScribe by name among the others, as WordPress sorts them; the colour scheme save accepts it
- The oracle's look plugin registers the same scheme and `look.sh` copies the same files, so the goldens stay differential; the scheme-dependent goldens are re-recorded

## 2026-11-23: hs-admin carries the HyScribe mark (ADR 0008 amendment)

- `/hs-login` shows the mark (`brand/hyscribe-mark.svg`) at WordPress's logo size in place of the text mark, its link text still "HyScribe"; the admin bar has a `hyscribe` item with the small mark, one link to the Dashboard, where the WordPress logo menu was; admin and login pages of a site without a Site Icon take the small mark as their icon, while the front end and `/favicon.ico` keep PHP's behaviour
- The binary embeds the marks from `brand/` (never copied into a source folder, as they are not covered by the AGPL) and serves them under `/hs-admin/images/`, with an `ETag` and no `Last-Modified`
- The oracle's look plugin makes the same changes and `look.sh` copies the same marks into its `wp-admin/images/`, so the admin, login and screenshot goldens stay differential; they are re-recorded. The default colour scheme stays Coffee until the HyScribe scheme follows

## 2026-11-23: No third-party theme in the binary; the setup calls (10.5)

- Decision: the release binary carries no third-party plugin or theme. This reverses ADR 0023's earlier decision that `scripts/package.sh` builds the theme components into the binary; should HyScribe ever carry a theme, writing it into `hyscribe/themes/<slug>/` at start is the accepted way (ADR 0023 amendment)
- Hello Elementor 3.5.2's port (its `functions.php` and eleven templates as askama templates, its version write over a port of PHP's `version_compare()` matching PHP on 3,481 pairs, a fuzz target, its build script and the write oracle of its version write) moves to a separate repository of ports, built and shipped as its own package later; it depends on `hyscribe-sdk` by path until the SDK is published
- Kept in HyScribe, for any classic theme: the host fires `after_setup_theme` once a request's extensions load, answers `is_admin()` outside a page (true for hs-admin and wp-admin's PHP files), and takes `register_nav_menus()`, `add_editor_style()` (adding `menus` and `editor-style` as PHP does) and `$content_width`; it serves `get_queried_object_id`, `get_post_field` of the queried post's excerpt and `wp_strip_all_tags`
- SDK: the test host answers a tag by name and arguments (`get_bloginfo[Text("name")]`) and can refuse a conditional tag, so a port's every failure path is tested; `Raw::is_empty` for PHP's `if ( $markup )`
- Tests: the host's classic head tests play Hello's callbacks with a stand-in that reads the description through the served tags, matching PHP on all 68 pages of `reference/classic-head`; Hello stays pinned as the PHP oracle of those goldens. `basic-toml`'s advisory ignore leaves `deny.toml`, as no crate of HyScribe reads an `askama.toml`
- Not yet: the other template tags classic templates call (`bloginfo`, `esc_url`, `the_title`, `the_content`, `post_class`, the comments template, archive and search tags and the rest), serving a classic theme's `public/` files, whole page goldens and installing theme packages

## 2026-11-23: A classic theme's head and footer (10.5)

- Actions that print: `hyscribe_model::hooks::do_action_printing` runs core's callbacks among the extensions' by priority (core's first at a priority), and an extension's callback prints the string it answers (`Dispatch::printing`, `Request::printing`); `wp_head`, `wp_footer`, `wp_enqueue_scripts` and `wp_body_open` fire this way; the SDK test host's `Host::action` answers what the callbacks print
- `wp_head()` and `wp_footer()` for a classic theme with a `theme.json` (`hyscribe_render::head::classic`): the title tag and feed links as the theme supports them, robots, oEmbed links, the styles core enqueues for a classic theme loading block assets on demand, the extensions' stylesheets, REST links, generator, canonical and shortlink, the footer's scripts; WordPress 6.9's template output buffer is ported as it acts on these pages: the global styles the footer builds go where the head left their placeholder, and styles enqueued after the head go before `</head>` once the page is done. The theme's `theme.json` is read from its package's `public/` and its global styles built with the site's own, kept until either changes
- Checked against PHP: `reference/classic-head/golden.sh` renders a template of `wp_head()` and `wp_footer()` only, with Hello Elementor active, over the 101 requests of `reference/pages/default.list` and a post with an excerpt; all 68 pages its template loader reaches match, Hello's callbacks played by a stand-in for its port (its three stylesheets, its description meta tag)
- Assets: an extension's stylesheet for every medium with no dependencies is registered and enqueued over its package's files (`/wp-content/themes/<slug>/` for the active theme, `/wp-content/plugins/<slug>/` otherwise), and `wp_enqueue_script()` takes the scripts core registers (`comment-reply`)
- A theme's fault while rendering answers PHP's critical error page with status 500 (the golden's last line)
- The head's `wp_custom_css_cb` writes `custom_css_post_id` -1 into `theme_mods_<stylesheet>` once, as PHP does (write oracle action `theme-classic-page-view`); it is skipped without `current_theme`, where PHP names the theme from its headers, which HyScribe does not read for a classic theme yet
- Not yet: late core block styles (no served tag enqueues one), font faces, a site icon, a `custom_css` post's styles, a classic theme without `theme.json` (its `wp_head()` answers not served), scripts and inline styles of extensions, the other setup calls (`register_nav_menus`, `add_editor_style`, `$content_width`, image sizes)

## 2026-11-23: The update check and the Plugins screen's update rows (ADR 0024, last slice)

- `EXTENSION_UPDATE_CHECK` (off by default): with `HTTP_OUTBOUND=on` and `EXTENSION_REGISTRY`, a service task fetches the key list and index at the start and every 12 hours, keeps them, applies their revocations and logs the offers, installing nothing; 300 seconds at most, failures logged, a stop ends a check under way
- The Plugins screen shows an update from the kept index in PHP's `wp_plugin_update_row()` markup for a user who may not update, with `hyscribe plugin update <id>` where `in_plugin_update_message` prints, an error row for a revoked version, where an unsigned or operator-signed package came from, and a notice when the kept index is out of date; it reads `registry/` without writing. Checked against PHP in `reference/plugins/golden.sh`'s `x24` variants (all four match but for the intended differences)
- As built choices in a third amendment to ADR 0024: the details link goes to the extension's `Plugin URI` in a new tab (the index has no page, and version documents stay fetched only on install), the plugin row gets `update`, a restart checks again (no last check time kept)

## 2026-11-23: The brand kit comes into the product

- The logo (light and dark), the mark and the small mark are copied into `brand/` from HyScribe's brand kit, with a notice that the HyScribe name and logo are not covered by the AGPL and that a distributed fork takes another name and mark; the README shows the logo, short "Works today" and "Not yet" lists and, at its foot, that notice and the WordPress trademark notice
- Before the first release, hs-admin's own branding surfaces take the brand: the mark on `/hs-login` and in the admin bar, the small mark as the admin's favicon, and a HyScribe colour scheme in the brand's colours as the default in place of Coffee (as the brand guide asks: those surfaces carry the HyScribe mark, never the W)

## 2026-11-23: CI for releases only

- CI and the release workflow run for a `v*` tag and by hand only; day to day the same gates run before every merge
- The workflows read the runner's paths from the repository variables `HYSCRIBE_CI_WORK`, `HYSCRIBE_CI_DOCKER` and `HYSCRIBE_CI_FIXTURES`, so no machine detail is in the repository; the work, caches and Docker of a job are freed after it; the compile cache is capped at 10 GB
- The screenshot job removes its fixture network (leftover networks had filled Docker's address pools and failed the release smoke test); arm64 release builds compile wasmtime's C helpers against musl's own headers

## 2026-11-23: Decisions for the Hello port's head and faults (ADR 0023)

- A classic page view writes `custom_css_post_id` -1 into `theme_mods_<stylesheet>` as PHP's head does; action callbacks may return output the host prints where the action fires (SDK 0.3); a theme fault answers PHP's critical error page with status 500
- Round review after the registry and template tag merges found no dead code; `Remote::url` narrowed to the crate

## 2026-11-22: Install by name and updates from the hosted registry (ADR 0024)

- Version documents (`v1/extensions/<id>.json`) read and checked against the size and SHA-256 the signed index gives; fuzzed in `registry_index`
- `hyscribe-fetch` gains `Client::download`, the streamed package download of ADR 0024's amendment of ADR 0019 (HTTPS, one host, the signed size up to 256 MiB, 30 seconds between reads, 15 minutes in all, to a file); hops now return the answer with its body unread, so `get` and the download share every check
- `hyscribe plugin install <name>[@<version>]` and `hyscribe plugin update --check | <id>... | --all` (`--downgrade`, `--allow-new-grants`, `--replace-local`), through `EXTENSION_REGISTRY` (HTTPS only, unset until the project's registry has its address); the key list and index are refreshed, kept and their revocations applied on every run; `origin.txt` gains `registry`
- As built choices recorded in a second amendment to ADR 0024: version order is the version document's order, any change of grants or limits needs `--allow-new-grants` (the runtime stops on any difference), `--check` reads only the index

## 2026-11-22: The host answers a classic theme's template tags (10.5)

- The front end renders the active classic theme's page through its component: the template the classic hierarchy picks (`index.php` when none other), its calls answered over the page by `hyscribe_render::classic`; a database error of a tag or a fault of the theme answers the error page
- Served: `add_theme_support()` as request state; the main loop (`have_posts`, `the_post`, `rewind_posts`, `wp_reset_postdata`, `in_the_loop`); the conditional tags; `language_attributes`, `body_class` (with `wp-custom-logo` and `wp-embed-responsive` as the theme supports them, block themes included), `wp_body_open`, `has_custom_logo` and `the_custom_logo` over the site logo block's `get_custom_logo()` port (with its `get_custom_logo` filter), `wp_nav_menu` with `echo` false; `get_header()` and the other part functions find their file as `locate_template()` does and fire their actions
- Checked against PHP: `reference/theme-tags/golden.sh` records every tag where PHP's loader picked Hello's template, on the 101 requests of `reference/pages/default.list` and again with a logo and two menus; all 132 pages that reach the loader match (author archives stay 404)
- Not yet: `wp_head()` and `wp_footer()` for a classic theme (WordPress 6.9 and later hoist late block styles into the head through the template output buffer, and the head writes `custom_css_post_id` -1 into `theme_mods_<stylesheet>` on a page view), theme mods through `get_theme_mod` and its kin, the other setup calls (`register_nav_menus`, `add_editor_style`, `$content_width` and the rest answer not served), `body_class( $css_class )`, `is_admin` outside a page, and assets

## 2026-11-22: Package signatures and local installs (ADR 0024)

- `hyscribe-ext` reads minisign signatures in the prehashed form only, over `ring`, `blake2` and `base64` (no crate added, no exemption grown); minisign's own test vector verifies; fuzz target `ext_signature`
- New crate `hyscribe-registry`: the key list (two of three compiled-in roots, online keys with what they may sign and a window of at most a year, revoked keys, expiry) and the index (an online key allowed to sign it, revoked versions, expiry), read through the bounded `json_decode()`; verified copies kept in `registry/` with the highest serials in `state`; fuzz target `registry_index`
- The compiled-in root keys are an empty placeholder: until the three offline roots exist, a release verifies no key list, so only `EXTENSION_TRUSTED_KEYS` and `--unsigned` install packages
- `hyscribe plugin install <file>` needs `<file>.minisig` verifying against the kept key list or a key in the new `EXTENSION_TRUSTED_KEYS`, or `--unsigned`; the trusted comment binds the package's id, version, SDK and SHA-256, checked against its manifest. `plugins/<id>/origin.txt` records the signer and the SHA-256; the kept signature sits beside the kept package and `plugin delete` removes it
- Revocation: a version the kept index revokes, or one signed by a key the key list revokes, gets `revoked <time> <reason>` in its `origin.txt` (applied when the command reads the kept registry) and stops loading (`Fault::Revoked`), `active_plugins` untouched; a missing `origin.txt` (an extension installed before ADR 0024) loads as before
- A key list expiring more than 13 months after it is checked is refused; the as built choices (document fields, when revocation applies, fail closed on a bad kept registry, back-dating within a key's window) are recorded in an amendment to ADR 0024

## 2026-11-22: Decisions for the Hello Elementor port (ADR 0023 amendment)

- The SDK's escaper is written afresh and checked against PHP goldens, keeping the SDK's licence; first-party theme components are built by `scripts/package.sh` before the binary; raw bytes keep ADR 0023's markers

## 2026-11-22: `basic-toml`'s advisory ignored

- askama's `config` feature, which reads a theme port's `askama.toml` where the SDK's escaper is named, brings `basic-toml`, marked unmaintained (RUSTSEC-2026-0374). The decision is to ignore that advisory in `deny.toml`: the crate runs only at build time inside askama's proc macro, reading the port's own file, and is unmaintained rather than vulnerable. The entry is removed when askama drops it (ADR 0023's Hello amendment)

## 2026-11-22: askama tied to the SDK (10.5)

- `hyscribe_sdk::page`: `Esc`, the escaper ports name in `askama.toml`, written afresh from `esc_html()`'s behaviour (ADR 0023's decisions) and matching all 1,815 cases of PHP's `esc_html()` golden; `Html`, the host's markup, printed as it is and kept aside behind markers; `Text` for host text; `render` and `splice`, the splicer fuzzed by `sdk_template_splice`; `check_port` for a port's tests, refusing `safe`, askama's `Safe` and its kin, a template's own `escape` and marker characters
- Markup put through a filter that takes text prints a marker character, never its bytes
- Supply chain: askama, askama_derive, askama_macros and askama_parser 0.16.1 are audited as deltas from the imported 0.16.0 audits; winnow's publisher (Ed Page, trusted by the ISRG, Mozilla and Bytecode Alliance sets) is trusted, which removes winnow's `safe-to-run` exemption
- To decide: askama reads a port's `askama.toml`, where the escaper is named, only with its `config` feature, which brings `basic-toml`, marked unmaintained (RUSTSEC-2026-0374) and refused by `cargo deny`. The SDK's own tests go without it; Hello's port needs it, or another way to name the escaper

## 2026-11-22: Hello Elementor pinned, `wp_nav_menu()` ported (10.5)

- Hello Elementor 3.5.2 is pinned in `themes/pinned.tsv` with the archive SHA-256 ADR 0023 recorded. Its licence check (ADR 0004): the theme's own code is GPL-3.0-or-later and may be ported under AGPL-3.0-or-later; Composer's autoloader (MIT), the admin app bundles (MIT libraries) and the GPL-3 notifications package are not ported; nothing is GPL-2.0-only (`themes/README.md`)
- `wp_nav_menu()` with `Walker_Nav_Menu` in `hyscribe-render`, over the classic menu items the navigation fallback already sets up: menus by ID, slug, name or theme location, containers, `items_wrap`, spacing, depth, orphans, the request's unique menu IDs and `_nav_menu_item_id_use_once()`, `aria-current`, `rel="privacy-policy"` and `wp_nav_menu_remove_menu_item_has_children_class()`. 30 cases match PHP (`reference/nav-menu/golden.sh`), Hello's two locations among them. `fallback_cb` `wp_page_menu`, and IDs numbered past PHP's integers, answer not ported. Its filters pass objects and cross to no extension yet
- Found on the way: the menu items' title attribute and description now get core's `wptexturize` and `strip_tags`, as PHP's default filters give them, which the navigation fallback's conversion lacked
- To decide: the SDK is Apache-2.0 OR MIT, and ADR 0023 has the SDK carry ports of `esc_html()` and the other escaping functions as askama's escaper; porting WordPress's GPL code into the SDK would put GPL code under the SDK's licence, so where the escaper lives (a clean implementation checked against PHP, a GPL crate beside the SDK, or a host call) waits on an answer. How the first-party theme components are built into the binary (question 3: embedded) is not designed yet either

## 2026-11-22: ADR 0024 accepted, SDK 0.2's grants and the deactivate difference confirmed

- ADR 0024 (package signing and the hosted registry) accepted with all eleven questions as recommended
- SDK 0.2: an extension may change granted capabilities on WordPress's built-in roles, and may send its own credential headers to its granted hosts only (ADR 0022 amendment)
- An extension whose deactivation traps is deactivated and logged, unlike PHP, which keeps a plugin active when its deactivation fatals
- Release: `main` is created and receives `development` through a reviewed pull request; the first `v*` tag is created and the repository's visibility changed

## 2026-11-22: The classic theme foundation of 10.5 (ADR 0023)

- SDK 0.3 (`hyscribe:sdk@0.3.0`) adds the `theme` world: `template` (the loop, conditional, printing and value tags by WordPress's name, the template part functions), `theme-setup` (ADR 0023's `theme` interface, renamed as a WIT package cannot name an interface and a world alike) and `customize`, and the `theme-guest` export's `render`; template tags are named rather than one WIT function each, so the interface grows without a type change
- A manifest of `kind = "theme"` has no `replaces` and none of the display keys, and needs SDK 0.3; a component loads only as its manifest's kind; the SDK builds the theme world with its `theme` feature and exports a theme with `theme!`
- The SDK's test host (`hyscribe_sdk::test`): built natively, the SDK's functions answer from a site in memory, so a port's own code is covered and mutation tested without wasm
- The embedder loads the active theme's component per request after the plugins, from `themes/<stylesheet>/`, a child only with its parent installed; a theme renders in a second instance under one budget and fault ledger with its callbacks' instance
- The classic template hierarchy (`hyscribe_ext::locate`) matches PHP for Twenty Twenty-One on all 101 requests of the default install's page list (`reference/themes/hierarchy-golden.sh`)
- To confirm: the theme world as SDK 0.3 rather than inside the unreleased 0.2, the interface name `theme-setup`, named template tags, and admin actions running over the plugins only

## 2026-11-22: ADR 0024 proposed (package signing and the hosted registry)

- The remaining design of extension distribution: minisign signatures checked by HyScribe's own reader over crates already vetted, offline root keys signing a key list of online keys, a signed static index, `hyscribe plugin install <name>` and `hyscribe plugin update`, revocation, and update rows on the Plugins screen
- Eleven questions, each with a recommendation; nothing is built until it is accepted

## 2026-11-22: SDK 0.2, its first slices (11.4)

- The WIT package is `hyscribe:sdk@0.2.0`; the host links each 0.1 interface under both versions, and a component whose imports name another SDK than its manifest's `sdk` is refused
- Time inside host calls no longer counts against a call's or an extension's request budget (ADR 0023's question 5): host functions are timed and the epoch deadline's callback extends the deadline by that time; `REQUEST_TIME_LIMIT` bounds the rest
- Transients (`[transients] names` and `site`), roles and capabilities (`[roles] names`, never WordPress's own roles, and `capabilities`) and outbound requests to granted hosts (`[http] hosts`) are host calls under their grants, driven by the test extension; meta is now served over the database too
- `hyscribe-write` gains `get_transient()` and `get_site_transient()` with their expiry on read, `delete_site_transient()` and `WP_Roles`' writes, matched row for row by write oracle actions `transient-expired`, `site-transient-delete`, `roles-add`, `roles-caps` and `roles-remove`
- `hyscribe-fetch` sends an extension's own method, headers and body under every rule of ADR 0019, following redirects for GET and HEAD only and only to granted hosts; fetches are off in admin actions
- Left for the rest of 11.4: admin pages and the settings API, uploads folders and multipart bodies, page templates and `template_include`, rewrite rules and query variables, plugin owned tables and migrations, the transient hooks (ADR 0022's 11.4 amendment)

## 2026-11-21: No WordPress name left in hs-admin, hs-login and the setup wizard (ADR 0008 amendment)

- Requirement: the admin front end names WordPress nowhere: the footer's version line now shows `HyScribe x.y.z` (`update_footer`), with the goldens' footer version mapped to the running one by `hyscribe_testkit::hs_admin_page` and masked in the hashed Theme Test Data pages, so a release does not stale them
- Strings of WordPress's script bundles (the site editor's document title, the post editor's welcome guide, the inserter's pattern help, the comment preview and the site icon help) get HyScribe wording through WordPress's own i18n mechanism: the `<handle>-js-translations` inline script with `wp.i18n.setLocaleData()` for `wp-block-editor`, `wp-block-library`, `wp-edit-post` and `wp-edit-site`, printed before their tags as `WP_Scripts` prints translations; the bundles' bytes are the pinned release's. The Classic, Shortcode and Comment Edit Link block descriptions are reworded in the editor's block definitions
- The oracle's look plugin gives PHP the same through `update_footer`, `pre_load_script_translations` and `gettext_with_context`; the admin goldens were recorded again for the editors, the dashboard, plugins, settings, profile, users and the Theme Test Data hashes, and the footer and translations tags spliced into the others (the splice reproduced each full recording byte for byte)
- The setup wizard says HyScribe; "WordPress" stays only where it names the PHP install a site comes from or switches back to, and the WordPress versions a database must match
- Kept as names of other services or software: the embed block's WordPress and WordPress.tv variations, the social link block's WordPress service, the bundles' unseen private API and deprecation strings, the `X-Redirect-By` header, and stored content and theme headers

## 2026-11-21: `hyscribe plugin delete <id>`

- Decision: plugins can be deleted from the command line; the Plugins screen keeps refusing delete as PHP does under HyScribe's constants (`delete_plugins` is never granted)
- An id that is not a slug is refused before any path is built, and one that is not installed is reported; a plugin `active_plugins` names (any entry under `<id>/`) is refused with a note to deactivate it first and nothing changes. `active_plugins` is only read, and only for an installed plugin; an unreadable or non-list option refuses too
- Otherwise `plugins/<id>/` is renamed to `plugins/.<id>.deleting` (never loaded) and removed, then the kept packages that name this id (a package of `<id>-more` shares the file name prefix, so each is read for its id); links are removed themselves and never followed; a failure is reported after the rest is done, and running the command again finishes the removal
- Nothing is written to the database: PHP's `delete_plugins()` changes `uninstall_plugins` and the `update_plugins` transient only for the PHP plugin's own files, which stay for a switch back, and it never touches `recently_activated`, so no write oracle case applies (ADR 0022's 11.3 amendment)

## 2026-11-21: Extensions run per request, and their lifecycle exports (11.3)

- Each request runs the extensions `active_plugins` names that are installed and approved, with the grants and limits of their approval: `hyscribe_ext::Runtime` loads each once per installed version (about 70 ms for the test extension) and finds the set unchanged in about 1.1 µs a request; the embedder sets the request's dispatcher for each poll of its future and carries it into its blocking tasks, so concurrent requests never share an instance or a scope
- The runtime's site serves options over the database, a page view's calls each committed on their own and an action's inside the action's transaction; meta, queries, cron, mail, the current user and assets answer `failed` until served (ADR 0022's 11.3 amendment)
- The Plugins screen runs the `activate` export where PHP fires `activate_{$plugin}`, between `activate_plugin` and `activated_plugin`, and `deactivate` between `deactivate_plugin` and `deactivated_plugin`; an activation whose component does not load or whose export fails leaves the plugin inactive and answers PHP's redirect to the screen's fatal error notice, now ported; a failing deactivate export is logged and the plugin deactivated anyway, a deliberate difference from PHP, which keeps it active
- New hook points `body_class` and `admin_footer_text`; the test extension's filters on them, its activation writing `ext_active` and its deactivation deleting it are matched against the PHP plugin it stands in for, which now does the same (`reference/plugins/golden.sh`, write oracle `admin-plugins-*`); the switch-back suite checks the option PHP finds
- Proved end to end: installed and activated, the test extension changes the front end's body classes and hs-admin's footer as PHP's plugin does, two requests at once each count from one, three traps disable it until it is activated again, and deactivated it changes nothing

## 2026-11-21: ADR 0023 accepted

ADR 0023 was accepted as proposed: askama templates compiled into each theme's component, Hello Elementor and Twenty Twenty-One as embedded components on the extension runtime, a second rendering instance per request, host call time bounded by `REQUEST_TIME_LIMIT` rather than the component budgets (ADR 0022 to be amended), per-request theme features, children compiled with their parents, the Customizer ported without drafts, scheduling, theme previews, lock takeover or shared links, no starter content, and Hello's admin page waiting for SDK 0.2.

## 2026-11-21: ADR 0023, the classic theme model, proposed (10.4)

- Classic themes are components on the extension runtime (`kind = "theme"`), templates and `functions.php` logic alike; Hello Elementor 3.5.2 and Twenty Twenty-One 2.9 were read for it
- The template engine proposed is askama, compiled into the theme's component, so the server parses no templates; the SDK keeps pages as bytes (values spliced in after rendering, so content that is not UTF-8 prints as PHP prints it) and escapes with the ported `esc_html()` by default, raw output only for the SDK's `Html` type. minijinja and tera in the host, minijinja in the component, hand-ported Rust, sailfish and maud were compared and set aside
- A `theme` world adds the loop and template tags, theme features, the Customizer's registrations and a `render` export; theme features are request state set in `after_setup_theme`; a theme gets a rendering instance beside its callbacks' instance, and time in host calls stops counting against a component's budget
- Nav menus (`wp_nav_menu()`, Appearance > Menus), widget areas (`dynamic_sidebar()`, the block widgets editor), theme mods and the Customizer (screen, preview and publish saves, with drafts, scheduling, theme previews and starter content left out) are ported in the host and matched against PHP; child classic themes compile with their parent into one component
- Ten questions are listed in the ADR; installing third party classic themes still waits on a decision

## 2026-11-21: Child block themes (10.3)

- A child theme (`Template:` in its `style.css`) resolves as PHP does: its templates and parts over its parent's, its `theme.json` merged over the parent's (lists such as `templateParts` and `customTemplates` merge by position, and a preset list the child sets replaces the parent's), its style variations added to the parent's with a parent file of a name the child has left out, the parent's stylesheet enqueued from the parent's URL with the child's version, `get_theme_file_uri()` for `file:./` fonts, and the body classes `wp-theme-<template>` and `wp-child-theme-<stylesheet>`; the speculation rules' exclusions name the child's folder before the parent's, as WordPress's swapped `template` and `stylesheet` contexts do
- Themes screen: a child's entry names its parent, and the parent of the active theme has no delete action; activating a child writes `template` as its parent and `stylesheet` as itself (`switch_theme()`), five write oracle actions cover switching to and from it
- The fixture is our own, `hyscribe-fixture-child`, a child of Twenty Twenty-Five with an overriding 404 template, footer part and pattern, a custom page template, a theme.json and two style variations, one named as a parent's. It is not a shipped theme: its source is `reference/themes/fixtures/` (mounted in the oracle), its export `fixtures/themes/`, and `hyscribe-render` embeds it only with the `fixture-themes` feature, which the tests of the crates that read themes switch on, so a shipped build lists the four themes it has. The oracle lists it among the installed themes, and the Themes screen and admin saves goldens were recorded again with it
- The child matches PHP on 101 of 101 default install pages and 747 of 747 Theme Test Data pages, its 396 REST answers (themes, global styles and their variations, block types, patterns, templates and parts, as each role), its 10 theme files (their times are the checkout's, so not recorded) and the Themes screen as the active theme
- Not ported for a child: the Site Health Info tab, the post and site editors' pages (editor stylesheets of both themes) and the REST theme routes of the parent theme; they answer 501 or are untested. A switch involving a child makes PHP keep a `theme_roots` transient of the folder it scans, which HyScribe does not write

## 2026-11-21: The plugin lifecycle (11.3)

- `hyscribe plugin install <file>` checks a local `.hyx` package, loads its component once, keeps it in `packages/` and unpacks it into `plugins/<slug>/`; only local files until distribution and signing are decided
- The manifest is read by the host's own strict TOML subset reader and the package by its own zip reader over `miniz_oxide` and `crc32fast`, both bounded, with fuzz targets `ext_manifest` and `ext_package`; no TOML or zip crate enters the tree. The grant tables (`[meta]`, `[taxonomies]`, `[rest]`) are read, and `[extension]` gains the plugin's displayed headers; recorded in ADR 0022's 11.3 amendment
- The Plugins screen lists installed extensions as PHP lists the plugins they stand in for (12 of 12 recorded views match), with what each asks for shown before activation; activate and deactivate write `active_plugins` and `recently_activated` row for row as PHP (write oracle), approve or revoke the grants in `approved.ext.toml`, and delete is refused as PHP refuses it under HyScribe's constants; a view keeps `recently_activated` to the last week as PHP writes it
- The switch-back suite installs and activates the test extension beside the site's own Hello Dolly, and PHP finds both active
- Not yet: the embedder loading active extensions per request, and the `activate` and `deactivate` exports at activation

## 2026-11-20: hs-admin gets its own look (ADR 0008 amendment)

- Requirement: hs-admin is not to be mistaken for wp-admin: Coffee is the color scheme for a user whose stored scheme is missing or WordPress's Default (`modern`), and the picker leaves Default out; nothing is written for it, and a save stores what the user picks, as PHP would
- hs-admin's and hs-login's own screen text says HyScribe instead of WordPress (titles, footer, help, dashboard widgets, Site Health, login messages); the W logo menu is gone from the admin bar and the login screen shows a HyScribe text mark; content, markup, classes, hooks and URLs are unchanged
- The oracle stays differential: `reference/admin-look/hyscribe-look.php`, a must-use plugin working only through WordPress's filters, is added by every admin, login and screenshot golden script, and the admin goldens are recorded again with it
- Left as they are for now: strings inside WordPress's JavaScript bundles (the block editor's document title among them), the footer's version line and the setup wizard's mentions of the imported WordPress site

## 2026-11-20: Theme switching, and every path follows the active theme (10.2)

- The Themes screen lists the embedded themes, active first; activating one writes the rows PHP's `switch_theme()` writes, and the next request runs `check_theme_switched()`'s follow ups (menus and widgets carried over, rewrite rules flushed), each matched row for row by 21 write oracle actions in `reference/writes/actions-themes.php`
- REST (themes, global styles, block types, patterns, templates and template parts), the dashboard, Site Health and the post and site editors now read the active theme instead of Twenty Twenty-Five, with goldens recorded from PHP with Twenty Twenty-Four and Twenty Twenty-Three active; each theme's `registered.json` gains the data those paths need
- Only switches between embedded themes are served; a site whose theme is not embedded answers 501 on activate. Pattern caches are matched by the theme slug in their patterns, as HyScribe does not know PHP's folder hash
- A pattern block naming an unregistered pattern outside `core/` is left as is, as PHP does, instead of answering 501

## 2026-11-20: Twenty Twenty-Two pinned and served as data (10.1 done)

- Decision applied: `themes/pinned.tsv` pins Twenty Twenty-Two 2.2 and Twenty Twenty-One 2.9 from wordpress.org by version and SHA-256; `reference/themes/pin.sh` downloads, verifies and unpacks them for the oracle, and `hyscribe-assets`'s build script verifies the same archives (`HYSCRIBE_THEME_ZIPS` for offline builds); Twenty Twenty-One is pinned only, its port is 10.6
- Twenty Twenty-Two matches PHP on 101 of 101 default install pages, 747 of 747 Theme Test Data pages and its 69 theme files; about 6.8 MB of embedded data
- Ported on the way: the legacy `core/post-comments` block through `comments_template()` (Walker_Comment's HTML5 items, comment pages, the classic form, the `cpage` the canonical link reads), the `wp-block-styles` theme stylesheets, header images counted in the viewport; the comments goldens gain legacy cases

## 2026-11-20: The extension runtime and SDK 0.1 (11.2)

- `hyscribe-ext` runs WebAssembly extensions as ADR 0022 sets: one engine per process, a pre-instantiated package per extension, a fresh instance per request, each call bounded by the smaller of its own budget and what is left of the request's, 16 MiB through a resource limiter; a manifest asking past the ceiling is refused, not clamped
- Faults are counted in `hyscribe/plugins/<slug>/faults.txt` (written whole, mode 0600, renamed into place, fail closed); new fuzz target `ext_faults`
- `hyscribe-sdk` 0.1 (Apache-2.0 OR MIT): hooks, options, meta, post types and taxonomies, queries, REST routes, shortcodes, blocks, assets, cron, mail, the current user, capabilities, nonces and i18n, each host call checked against the manifest's grants; the spike guest is replaced by a test extension built on the SDK
- Hook points with scalar, string, PHP value or string list values reach extensions; object valued hooks wait for their PHP shapes to be checked
- The host's sensitive hook list gains `retrieve_password_key`, `wp_set_password`, `password_reset`, `after_password_reset`, `wp_mail_succeeded` and `wp_mail_failed`, firing a sensitive hook needs the grant too, and queries refuse `post_type: any`; stricter than the ADR, waiting on confirmation
- Five WIT records cross as wasmtime values rather than derived types, recorded in the ADR amendment; `dlmalloc` and `prettyplease` publishers trusted in `cargo vet` until 2027-11-18

## 2026-11-20: ADR 0022, the extension host, accepted (11.1)

- The answers to its ten questions are written in as decisions; the draft numbered 0020 is renumbered 0022
- A manifest may ask for limits above the defaults (50 ms a call, 250 ms an extension a request, 16 MiB) up to a fixed ceiling of 500 ms, 2 s and 64 MiB, approved at activation; anything else refuses the package
- Fault state lives in `hyscribe/plugins/<slug>/faults.txt`, never in the database; security sensitive hooks need their own `[hooks] sensitive` grant
- `itertools` and `cpp_demangle` audited by HyScribe; the spike's guest is built from source (`crates/hyscribe-ext/guest/build.sh`, the `wasm32-wasip2` target); fuzz target `ext_load`
- Decision: Twenty Twenty-Two and Twenty Twenty-One, no longer bundled with 7.1.3, are pinned from wordpress.org at a version and checksum and installed in the oracle

## 2026-11-20: Twenty Twenty-Four and Twenty Twenty-Three served as data (10.1)

- Each `themes/<slug>/` exported from the oracle is embedded, and the `stylesheet` option picks the theme; no Rust names a theme; the export also records post formats and the stylesheets a theme enqueues
- Both themes match PHP on the default install (101 of 101) and the Theme Test Data (747 of 747), and their 49 and 44 theme files match; the binary grows by 5.9 MB
- Core behaviour ported on the way: the query block's style handle, the hidden author avatar counted as an image, an attachment's status for the post date binding, comment page numbers under two pages, template part content filters
- Twenty Twenty-Two is not bundled with WordPress 7.1.3, so it waits on a decision; REST, admin and write paths still read Twenty Twenty-Five until theme switching (10.2)

## 2026-11-20: The plan for themes and plugins (phases 10 and 11)

- Phase 10: the bundled block themes first (10.1 to 10.3, no runtime needed), then the classic theme ADR, Hello Elementor and Twenty Twenty-One, then installing themes
- Phase 11: the extension host ADR (renumbered 0022) waits on its ten questions; then the runtime, the lifecycle and SDK 0.2, and the reference plugins smallest first: Contact Form 7, Yoast SEO, Elementor's front end, then its editor; security and a joint acceptance run close both phases

## 2026-11-20: The MVP is met (9.1)

- At `54a73e35` every GOALS criterion passes: S1 (101 of 101 default install pages, 747 of 747 Theme Test Data pages), S2, S3, S4 (a new site in 3.65 s), S7 (the switch-back suite with 0 check failures on both fixtures), S8 (55 of 58 screens, the 3 others listed), coverage at 100%, `cargo deny` and `cargo vet`
- CI runs every gate on each push; all six jobs passed
- Next: themes (phase 10) and plugins (phase 11)

## 2026-11-20: The Theme Test Data page hashes are answered at the day they were recorded

- CI's first run after midnight failed 28 Theme Test Data pages: their calendar block marks today, and the hashes were recorded on 2026-11-19; no test wrote to the database
- Under test, `now()` reads a pinned time for the hashed pages only, from `crates/hyscribe-http/tests/golden/pages-ttd.clock`, which `reference/pages/golden.sh ttd` writes for the day it records

## 2026-11-20: The site editor screenshot settles before capture (S8)

- The fourth acceptance run's last gap, the site editor screen, was a capture race: the editor fetches the navigation fallback, menus and template parts after the load event, so a slow machine captured it while still drawing; `capture.py` now waits until no spinner shows; three runs, locally and in CI, match 55 of 58 with the 3 listed exceptions
- HyScribe's navigation fallback route answers as PHP does with `_embed=true&_locale=user`, now in its goldens

## 2026-11-20: The release workflow proven by a dry run

- `release.yml` takes a `workflow_dispatch` with `dry_run` (default true): both architectures build, the x86_64 build checks reproducibility, smoke tests the archive and runs the switch-back suite, and the publish job makes the SBOM and checksums; attestation and the GitHub release run only on a `v*` tag push
- The switch-back step uses the Docker relay and the literal host path as CI does; unproven until the first tag: the draft release, the provenance attestation and the tag version check

## 2026-11-20: The switch-back suite and the screenshot comparison in CI

- New CI jobs `switch-back` (the default install and the Theme Test Data, about 4 minutes) and `screenshots` (about 6 minutes) run after `coverage` on every push to `development` and `main`; `fuzz` waits for both and runs last; their logs and reports are uploaded on failure
- Needed: a Docker relay inside the job container for the test user (`scripts/ci-docker-proxy.sh`), the checkout's host path written literally in steps (the runner rewrites `_work` to `/__w` in step environments), a port forward for `php.sh`, and writable copied uploads in `reference/switch-back/run.sh`
- `release.yml`'s switch-back step needs the first two of these before a tag can run it

## 2026-11-20: Trusted proxies written as IPv4-mapped addresses

- Found by the `trusted_proxies` fuzz target in CI: an entry such as `::ffff:192.0.2.1` never matched, since a peer's mapped address is read as IPv4 while the entry stayed IPv6; such an entry (with a prefix of 96 or more) now names its IPv4 address, and a wider IPv6 range still holds the mapped address

## 2026-11-20: The navigation fallback REST route

- `GET wp-block-editor/v1/navigation-fallback` answers as PHP does, on the same fallback decision as the page view, and writes the same post with the asking user as author (goldens `reference/rest/navigation-fallback.list` and `navigation-fallback-existing.list`, write oracle actions `rest-navigation-fallback-*`)
- The screenshot comparison no longer seeds the navigation post: both sides start with a visitor home page view, which writes it alike; PHP's other write of it in that run came from Site Health's loopback test, which HyScribe does not run

## 2026-11-20: The block patterns route, and theme URLs in pattern content

- `GET wp/v2/block-patterns/patterns` answers as PHP does with remote patterns off: core's registered patterns, then the theme's, with `_fields` and the contexts; no wordpress.org call and nothing written (golden `reference/rest/block-patterns.list`, oracle recorded with `should_load_remote_block_patterns` off since a blocked fetch writes a site transient)
- Theme pattern content no longer carries the export's address: URLs follow the site's `siteurl` (`hyscribe_render::theme::under_site`) on the front end, in the templates routes and in the patterns route
- The screenshot comparison seeds the navigation post on both sides, so both number their auto-drafts alike; 55 of 58 screens match, the 3 left are the listed exceptions

## 2026-11-19: The preview nonce check (`_show_post_preview()`)

- Front end requests with `preview_id` and `preview_nonce` that fail `wp_verify_nonce( ..., 'post_preview_<id>' )` for the current user answer PHP's 403 `wp_die()` page before routing
- The default install's whole pages: 101 of 101 match PHP (`pages-default-known.tsv` empty)
- It runs on every entry point that loads WordPress, as PHP's `init` does: hs-admin, `admin-ajax.php`, `admin-post.php`, `wp-comments-post.php`, hs-login, cron, REST, `xmlrpc.php` and the other PHP files, answering `wp_die()` by its handler (page, Ajax text, JSON, XML, an empty body for `xmlrpc.php`); the loaders do not run `init` and are untouched (golden `reference/preview-nonce/golden.sh`, 64 requests)

## 2026-11-19: Third MVP acceptance run (9.1)

- Run at `805f5d07`; result and evidence in [docs/ACCEPTANCE.md](docs/ACCEPTANCE.md): S2, S3, S4, S7 pass, S1 passes on the Theme Test Data (747 of 747) with one known default install difference, S8 matches 51 of 58 screens pixel for pixel
- Verdict: not met against the literal GOALS wording (S1's one request, S8's 6 listed differences and one stale `expected.list` entry) and not gated in CI for S7 and S8
- Two `rest::tests::uploads` tests failed once under concurrent load at `956053aa` and passed alone; not reproduced

## 2026-11-19: The navigation fallback's writes and classic menu items

- When no menu converts, a page view writes the `page-list` post PHP writes ("Navigation"), as no user, in primary mode; a menu with items not ported writes nothing and shows the page list
- Classic menu items of posts, pages, terms and the `post` archive are set up as `wp_setup_nav_menu_item()` does, with the classes of `_wp_menu_item_classes_by_context()` for the request
- `wp_get_nav_menus` and `wp_get_nav_menu_items` exposed on `Hooks`; 18 `navigation-fallback-*` write oracle actions and two default install page goldens

## 2026-11-19: CI on a self-hosted runner

- GitHub Actions runs on a self-hosted runner (outbound polling only), on pushes to `development` and `main` and by hand; no pull request trigger
- Jobs run in a fresh container per job pinned by digest: checks (fmt, clippy, SPDX, deny, audit, vet, gitleaks), coverage at 100% over the fixtures, the musl package with its smoke test, and every fuzz target for 30 seconds; mutation testing stays out of CI
- Fixes the new CI exposed: the SPDX header of `.cargo/mutants.toml`, the `admin_actions` fuzz target, reviewed `.gitleaksignore` fingerprints, and the `mail_headers` and `duotone_color` fuzz checks
- `release.yml` moved the same way, not yet run on a tag

## 2026-11-19: New site path of the setup wizard (S4, ADR 0021)

- The wizard installs WordPress 7.1.3 as `wp_install()` does into an empty database: tables and rows copied from PHP's installer (`reference/install/golden.sh`), matched row for row and `SHOW CREATE TABLE` for `SHOW CREATE TABLE` on 5 cases
- HyScribe creates tables only here, only for a prefix with no table, and drops them again if a later step fails
- A timed test runs the browser wizard from an empty database to a home page answering 200 within S4's time
- A new site gets pretty permalinks, as PHP after a successful probe: the install step itself writes `permalink_structure` and PHP's `rewrite_rules` (a home URL with a path has its own recorded value), so no first start marker is written; no notification mail yet

## 2026-11-19: All 747 Theme Test Data pages match PHP

- The loading and duotone differences were stale entries: only the RSS error text differed
- The classic menu navigation fallback is ported with its `wp_navigation` write through `wp_insert_post` as no user, checked by the write oracle actions `navigation-fallback-*`; menu items other than custom links keep the page list for now
- The audio attachment page enqueues MediaElement as `wp_audio_shortcode()` does, and the footer prints scripts in enqueue order

## 2026-11-19: The sweep's surviving mutants closed

- 11 mutants left by the mutation sweep killed with tests (render hooks, autop after shortcodes, mediaelement styles, attachment template names, post meta reads)
- Three `vec![]` replacements of hook defaults in `outbound.rs` excluded as equivalent (`.cargo/mutants.toml`, `coverage-exclusions.md`)

## 2026-11-19: The block editor's persisted preferences (`POST users/me`)

- A user's `meta` is ported for `persisted_preferences` only (`update_value()`): validated by its schema, written after the roles, and its errors answered once the user is written, as PHP does; a password for the current user still answers 501
- Goldens: `user-writes.list` extended, `user-preferences.list` over stored rows, write actions `rest-users-preferences*`
- The editor no longer gets a 501 each time it opens; S8's screenshot differences left are block patterns, `navigation-fallback` and Site Health's PHP-only sections

## 2026-11-19: Theme Test Data RSS blocks and the random gallery compared

- The RSS blocks read the url-details test site on both sides (`reference/pages/ttd-feeds.sql`, `feed-themes.xml`, `feed-news.xml`), with `pages.test` the one allowed feed host
- Post 1031's `orderby="rand"` gallery (14 pages) is compared by its items in any order, `loading="lazy"` kept by position (`reference/pages/ttd-body.py`, `hyscribe-testkit::unshuffle`)
- 743 of 747 Theme Test Data requests match; 4 remain known (the navigation fallback from a classic menu 3, an attachment page 1)

## 2026-11-19: Screenshot comparison of hs-admin against wp-admin (S8)

- `reference/screenshots/golden.sh` photographs 58 screens for administrator, editor, subscriber and visitor in a headless Chromium (Playwright's image, pinned by digest), PHP and HyScribe on one fixture under the same host name
- Tolerance: 16 of 255 per colour channel and 0.01 percent of pixels, plus the same set of requests; `expected.list` records the differences by design
- 50 screens match pixel for pixel; the 8 left come from unported routes (block patterns; `POST users/me`; `navigation-fallback`), Site Health's PHP-only sections and the media grid's address without `.php` (ADR 0008). No HTML or CSS difference found

## 2026-11-19: Trusted proxies, a request time limit and a registration cap

- `X-Forwarded-For` is read only from peers in `TRUSTED_PROXIES` (loopback by default, addresses or CIDR ranges, fuzz target `trusted_proxies`), through the one `comment_post::client_ip` every limit and record uses; security review S-10 closed
- A request past `REQUEST_TIME_LIMIT` (30 seconds) answers 503 and its uncommitted write rolls back; cron and the mail queue are not cut; S-11 closed
- Registration is capped per client address by `REGISTRATION_LIMIT_ADDRESS` (3 an hour, `-1` for none), counting only accounts created; past it, PHP's `registerfail` error and nothing written

## 2026-11-19: The trash schedule, REST media update and delete, the global styles post

- In primary mode every logged-in hs-admin request first schedules what PHP's `admin.php` and `init` would: `wp_scheduled_delete`, `delete_expired_transients` and the two privacy events, the `cron` option matching the write oracle row for row (ADR 0017 amendment), so a site only HyScribe has served still empties its trash
- `POST`, `PUT`, `PATCH` and `DELETE` on `/wp/v2/media/<id>` are ported through the media library's `wp_delete_attachment()`, files removed only after the rows commit (9 write oracle actions, 228 REST cases)
- A themes read whose links need the user global styles post creates it as PHP does (`rest-themes-global-styles`, 54 REST cases)
- The switch-back suite no longer needs its SQL workarounds: 154 actions and 72 pages on the default install, 39 and 31 on the Theme Test Data
- Still 501: `featured_media` and a negative `post` on a media update, media trash and restore, deleting a logo, site icon, header or classic menu attachment

## 2026-11-19: Redirects on the allowlist, braces in global styles

- Every redirect hop of an embed or RSS fetch after the first must be an allowed host (`Client::get_within` in `hyscribe-fetch`, the predicate run after the URL checks and before resolving); a refused hop leaves an embed a plain link and a feed PHP's unreachable error, caching nothing. Embed redirects may reach the listed hosts and the oEmbed provider endpoint hosts
- A global styles value containing `{` or `}` is unsafe and dropped; two PHP goldens that keep such a value are checked against the difference HyScribe means to give
- Both are deliberate differences from PHP, documented in SECURITY_MODEL, COMPATIBILITY and ADR 0019

## 2026-11-19: Uploads of every type in the default allowed list

- `wp_check_filetype_and_ext()` ported whole over a bounded, memory safe stand in for libmagic (`hyscribe-image` `fileinfo`, fuzz target `upload_fileinfo`) that answers only where every type libmagic may give leads to one verdict: 196 of 222 PHP type checks match and none of 1,068 answered libmagic samples disagree; getID3 is ported for PCM WAVE and the formats WordPress's copy has no module for
- 107 upload route cases for 6 identities and 15 new write oracle actions match PHP; images, audio, video, PDF and plain text are served with nosniff, everything else downloads
- Still 501: PDF previews (PHP renders them through Ghostscript), the getID3 metadata of MP3, MP4 and MOV, Ogg, FLAC, ASF, Matroska, AVI and FLV, Word 97 and other OLE files, bytes libmagic calls `data`; design in ADR 0020 (non-image uploads), proposed

## 2026-11-19: The acceptance gaps closed in one batch

- Media library (MVP 6.4): the attachment edit screen's save, attach and detach, `wp_delete_attachment()`; 43 write oracle actions and 66 Ajax goldens match PHP; a song's empty metadata is removed as PHP does. `MEDIA_TRASH` is an `.env` key awaiting confirmation
- Comments: posts on paged comments (`get_page_of_comment()` counting the user's or cookie email's held comments), multipart comment posts, and commenter cookies (`sanitize_comment_cookies()`, the form, held comments, comment pages)
- Profile and Edit User over HTTPS with application passwords; every admin page in a secure context prints `__clientSideMediaProcessing` as PHP does; Updates is refused as PHP refuses it; missing plugins are shown without PHP's write
- Core shortcodes (`[caption]`, `[gallery]`, `[audio]`, `[video]`), every feed enclosure, `wpautop` restored after block content; Theme Test Data term ties told apart in the golden fixture and the tag cloud on `WP_Term_Query`'s SQL
- `WP_Duotone`, attachment pages and their redirect, feed image loading: the Theme Test Data's known differences fall from 221 to 51 requests
- Block editor: footnotes `meta`, comment notes, `author_ip`, the sticky password check
- Registration (`register_new_user()`, through the login limits) and the personal data confirmation link
- Embeds fetch only from `EMBED_ALLOWED_HOSTS`, by default WordPress's oEmbed providers
- The Plugins screen (its help naming `hyscribe/plugins/`) and Site Health's Status tab with HyScribe's own six checks
- The comment-writing tests share one lock, `COMMENT_ROWS`

## 2026-11-19: Scaled and rotated uploads on every route

- `wp/v2/media` no longer refuses an image PHP scales (`-scaled`, `big_image_size_threshold`) or rotates (`-rotated`, EXIF orientation); `missing_image_sizes` reads the original image's size from the uploads folder as `wp_get_missing_image_subsizes()` does, names that leave the attachment's folder staying 501; the async routes already matched PHP
- Corpus grows by 7 files (large PNGs in RGB, indexed and RGBA, both threshold edges, orientations 3 and 8); the upload routes golden has 49 cases for every role and 7 new write oracle actions match row for row
- Decision open: ADR 0015's palette PNG SSIM bound is 0.95, and the scaled 64 colour PNG reaches 0.9493 as the quantizers differ (ImageMagick octree against NeuQuant); 0.94 is set for that file only

## 2026-11-19: The switch-back suite covers uploads, site editor saves and cron (S7)

- HyScribe now makes REST and async uploads with their sizes, template, template part and global styles saves, a cron-published scheduled post and a cron-emptied trash, and PHP WordPress reads and serves each correctly: 142 actions and 70 pages on the default install, a REST subset and 29 pages over the Theme Test Data, PHP's debug log empty
- Found: hs-admin never schedules `wp_scheduled_delete` as PHP's `admin.php` does; REST media update and delete answer 501; HyScribe cannot create the user global styles post (PHP does on the site editor's first view)

## 2026-11-19: The site editor's saves on the front end, and global styles saves (MVP 7.2, 7.3)

- The front end uses the site editor's saved templates and template parts in place of the theme's files, applies the site's saved global styles, and renders the navigation menus a block names, as PHP does: 12 edited-site pages, 99 default-install pages, 36 page template cases and 123 navigation cases match byte for byte
- Global styles save through `wp/v2/global-styles/<id>` with `WP_Theme_JSON::remove_insecure_properties()` and `wp_filter_global_styles_post()` ported (23 and 8 cases against PHP, 96 REST answers); the write layer runs the filter before kses on every post's content as `content_save_pre` does; theme.json's CSS check now shares the kses crate's `safecss_filter_attr()`, and `sanitize_html_class()` moved there; the `theme_json` fuzz target runs the filter
- The privacy policy page gets its template and body class in PHP's order; a navigation block whose menu reference is 0 uses the global post; one `names_term()` replaces three copies of the theme term filter
- Decisions open: whether HyScribe filters global styles CSS more strictly than PHP (a value such as `red;} body{x:y}` passes PHP's check); custom CSS is dropped on save, as no one has `unfiltered_html`

## 2026-11-19: The site editor's REST writes (MVP 4.3)

- Templates and template parts (create, theme file customise, update, revert, trash, delete), pattern meta and categories, and autosaves, matched against PHP for a visitor and every role: 147 template cases, 180 pattern cases and 60 autosave cases, with 22 write oracle actions row for row; simple schema `pattern` ported; the templates REST hooks fire as PHP fires them, `rest_after_insert_` tested through a test-only log of fired actions
- An autosave writes only the fields `fields()` reads; the after-save fields it never wrote were removed
- Still 501: pattern meta PHP refuses only after the write, autosave `meta`, reverting a template with no customised post or theme file, templates the read path cannot answer, text `wpdb` refuses

## 2026-11-18: Embeds and the RSS block (ADR 0019)

- `core/embed` ports `WP_Embed::autoembed()` wherever PHP runs it, with `WP_oEmbed` over WordPress's 55 providers (exported into `wordpress/wp-includes/oembed-providers.json`), discovery, `data2html`, `wp_filter_oembed_result` and the YouTube handler; the `_oembed_` post meta cache is written in primary mode only, and while fetches are off an uncached URL stays as it is with nothing written; 35 of 35 PHP cases match
- `core/rss` ports `fetch_feed()` over SimplePie 1.9's data tree and its transient cache, byte for byte with PHP's; it fetches only from `RSS_ALLOWED_HOSTS`, empty by default; 23 of 23 PHP cases match; two Theme Test Data pages now match PHP
- A new linear-time XML reader refuses internal DTD subsets, expands no entities and stops at depth 256 (fuzz target `xml_reader`); `hyscribe-fetch` returns response headers; the outbound arguments carry the feed timeout, the discovery size limit and the redirects, each tested
- Decisions open: an allowlist for embeds, no `{{unknown}}` meta written while fetches are off, a cached feed from a host off the allowlist

## 2026-11-18: Second security review of the writes (MVP 9.2)

- The threat model in `docs/SECURITY_MODEL.md` updated for the write path, the REST API, uploads, mail and outbound fetches, with a findings table (S-1 to S-16) and a table of every parser of untrusted input and its fuzz target; new fuzz targets `auth_cookie`, `forwarded_for` and `upload_filetype`, and `text_fields` covers `sanitize_email`, `is_email` and `sanitize_title`
- Fixed, each from a failing test: `post-new?x=page` wrote an auto-draft and an edit lock without the capability check (medium, S-1); no time limit on reading a request body, now 60 seconds then 408, and 413 past 4 MiB (medium, S-2); `options?action=dismiss` without a nonce; the block editor taking over another user's fresh edit lock; `/users/me` writing the user a body's `id` named; a disallowed word's comment going to trash with the trash off instead of spam; logins now clear a pending reset key and rehash old hashes; terms and roles repeated in a REST list written once each
- Open: trusting `X-Forwarded-For` from any peer behind `BEHIND_PROXY` (S-10), and no limit on a request's total time (S-11)

## 2026-11-18: lettre 0.11.24, the test databases in memory, a lean review

- `lettre` 0.11.24 for RUSTSEC-2026-0565: a malicious or forged SMTP reply line without an end could exhaust memory, and STARTTLS, the default, lets a man in the middle forge one; 0.11.24 caps a reply at 100,000 bytes and refuses bytes sent before the TLS handshake. Delta audits for `lettre` and `email-encoding` 0.4.3
- `db.sh` keeps MariaDB's data in a tmpfs (`HYSCRIBE_DB_TMPFS`, 4g by default, `off` to disable): the whole clippy and coverage gate went from about 45 minutes to 11, and the test databases' writes no longer reach disk
- Lean review: four unused `theme.json` accessors removed; no unused dependencies, placeholders or unread goldens found
- Decision: the finished wordpress.org calls are held out of development for now

## 2026-11-18: REST indexes, oEmbed and batch; change notices; operator docs (MVP 4.4, 8.2, 9.3)

- REST: the namespace indexes (`/wp/v2`, `/oembed/1.0`, `/wp-site-health/v1`, `/wp-block-editor/v1`, `/wp-abilities/v1`) from the exported descriptions, oEmbed for this site's own posts and pages (JSON and XML, the proxy with PHP's `edit_posts` check and no outbound fetch), `batch/v1` with PHP's validation and its 25 request limit, each write in its own action, and the sidebars, widgets and widget types read as a block theme answers them; matched against PHP for a visitor and every role. Serving the namespace indexes before every route in them is ported is an ADR 0013 amendment awaiting a decision
- `wp_update_user()` reports its change notices: Edit User, the profile and REST user updates send `password_change_email` and `email_change_email` once committed, matching PHP (8 cases in `mail-flows.tsv`), including PHP's comparison of the address slashed; the personal data request mails wait for their actions (501)
- The refused feed cases (`?feed=nope` with and without `If-None-Match`, `_atom`, `comments-`, a refused feed's redirect) recorded against PHP; HyScribe already matched
- Operator documentation (9.3) checked against the binary and brought up to cron, the block editor, the site editor page, mail, uploads and the REST writes; switching covers a rehearsal on a copy, PHP beside HyScribe and the steps back; backups have restore commands
- Merge: a batch's writes go through the uploads' `finished()`, each next write made in its own action with its own outbox, sent once it commits

## 2026-11-18: Uploads (MVP 6.2)

- Image uploads through `async-upload.php`, Add New Media and `wp/v2/media` (raw body and multipart), with the sizes made on the worker pool, served from `/wp-content/uploads/` with `nosniff`; matched to PHP over 204 HTTP cases (34 cases as a visitor and each role) and 15 write oracle actions; AVIF differs only in its sizes (ADR 0015)
- `UPLOAD_MAX_SIZE` is enforced before buffering and the `IMAGE_MAX_*` keys are read from `.env`; uploaded files are served and never run; anything but an image, audio, video, PDF or text file is a download
- Still 501: files PHP checks with fileinfo (text, PDF, audio, video), the async uploader's `fetch`, `post_data`, `Content-MD5`, uploads that would make a `-scaled` or `-rotated` copy, a custom `upload_path`
- `db.sh up` removes a killed container's stale socket first and gives up after five minutes instead of waiting for ever
- Decisions open: HTML and SVG served as downloads, 413 for a body over the limit, which fileinfo types to port

## 2026-11-18: Unknown feeds, array searches and the write oracle's time window

- `do_feed()`'s feed choice ported: `comments-` and leading underscores dropped, an empty name or `feed` meaning rss2, an unknown type refused with `_xml_wp_die_handler()`'s 404 after `send_headers()` and `redirect_canonical()`; an array `s` is an empty search, as `WP_Query::parse_query()` makes it. `/?feed=nope` and `/?s[]=hello` now match PHP byte for byte and left the whole-page known list
- The write oracle's time window opens five seconds before its first database clock reading, for dates as for Unix times: tests read their request's time before `check_writes` connects, which is what made `%now%` fail under load (not clock skew)
- Tests with tight time limits given room on a loaded machine (linear-time checks 10 s, the fetch timeouts 30 s, the login waiting line's watchdog 60 s)

## 2026-11-18: The mail transport (MVP 8.2, ADR 0016)

- `lettre` over STARTTLS (required) or TLS from the first byte, with SMTP AUTH, over the host's certificates; `SMTP_HOST`, `SMTP_PORT`, `SMTP_TLS`, `SMTP_USER`, `SMTP_PASSWORD` and `MAIL_FROM` in `.env`; without `SMTP_HOST` mail is off and each message is logged as not sent
- One `wp_mail()` running WordPress's filters and actions in 7.1.3's order (`wp_mail` before `pre_wp_mail`), a `phpmailer_init` stand in; a CR, LF or NUL in a recipient, subject, header or sender name refuses the message
- Sent after the action commits: the Users list's and Edit User's password resets, the lost password mail (waited for, with PHP's errors), new user notices, the profile's email change confirmation, the new admin email confirmation and change notice, the reset form's admin notice, and the front end's comment notices
- A bounded queue (1,000, 60 a minute), resets limited to 3 per account and 10 per client address an hour; one log line per message, never the body
- Supply chain: lettre and its dependencies audited; `0BSD` allowed, and `CDLA-Permissive-2.0` for `webpki-roots` only (to be confirmed); fuzz target `mail_headers`
- Not wired yet: password and email change notices for another user's edit, the personal data request mails (in progress)

## 2026-11-18: Themes and plugins join the road map

- Decision: themes (phase 10, from M7) and plugins with the extension runtime (phase 11, from M6) are added to `docs/MVP.md` after the MVP's acceptance, and the plugin work starts now, alongside the MVP's last phases
- The reference plugins of 11.4 are the three most installed open source plugins on wordpress.org: Elementor, Yoast SEO and Contact Form 7
- Open: how extensions are distributed and signed

## 2026-11-18: The site editor's page (MVP 7.1)

- `site-editor.php` is served in primary mode once its first view wrote the custom CSS lookup and the theme's global styles post, as PHP does; all 9 administrator variants of the page golden match byte for byte, and the first view's rows match the write oracle's `admin-site-editor`
- `get_block_editor_settings()` takes the editor kind (post or site); the two editors share their template part areas, preloads, global styles and block style assets; `reference/site-editor/parts.php` folded into `reference/post-edit/editor-parts.php`
- Still 501: the page in shadow mode (its first view writes), arguments that are not strings, posts that are neither posts nor pages, preloads not ported
- `a_server_that_never_listens_times_out` waits 10 seconds instead of 3, as a loaded machine missed the fake server's `ready` line

## 2026-11-18: The terms', settings', comments' and users' REST writes (MVP 4.3)

- Categories and tags (create, update, delete), settings (update), comments (create, update and status changes, trash, delete, following `EMPTY_TRASH_DAYS`) and users (create, update, delete with `reassign`, `me`) on the two-step plan design, matched against PHP for a visitor and every role (about 700 cases) and 11 write oracle actions row for row
- `allow_and_insert_comment()` and `add_role()` added to `hyscribe-write`; the client address and user agent reach REST; bug fixed: the REST `Site::can()` answered for the current user whoever was asked
- The write oracle masks a new ID only as a whole number (it had masked the 127 of 127.0.0.1)
- Still 501: `meta`, comment notes and `author_ip`, a new password for oneself; visitors' REST comments are refused, as PHP's default filter does

## 2026-11-17: The rest of the security review fixed

- Entity decoding is linear; behind `BEHIND_PROXY` the client is the last entry of all `X-Forwarded-For` lines, `ip:port` and bracketed forms are parsed, and an entry naming no address gets no login turn and is not counted, never falling back to the proxy's address
- Post text that is not valid UTF-8 is refused as wpdb refuses it (`db_insert_error`, `db_update_error`); a REST `id` below 1 answers 404; post passwords are compared with `hash_equals`; SECURITY_MODEL.md corrected
- Open: comments and term descriptions with invalid UTF-8 are stored as given, where PHP strips the bad bytes

## 2026-11-17: The block editor's saves (MVP 5.2)

- Mapped from 7.1.3's editor, core-data and api-fetch sources: every save is one POST with a PUT or DELETE override, `_locale=user`, the ID, the changed fields and the content; all 34 requests match PHP for every identity (204 cases) and 11 write oracle actions row for row, the scheduled post's `publish_future_post` event included
- Ported `set_post_thumbnail()`, `set_post_format()` and `check_template()` with the `theme_templates` filters; the meta box save does not apply to a default install
- Still 501: inline new terms, footnotes `meta`, autosaves, creating a custom template

## 2026-11-17: The block editor page (MVP 5.1)

- `post-new` (post or page) and `post.php?action=edit` serve the block editor page in primary mode: `get_block_editor_settings()`, the server block definitions, categories, bindings sources, the meta boxes area and the script and style closure match PHP's 12 editor pages byte for byte apart from preload data; every preload is answered by `hyscribe-rest`
- The first view writes before rendering (auto-draft, edit lock, the theme's global styles post with its `wp_theme` term, the custom CSS lookup), only once every preload it does not write is answered, matching 4 write oracle goldens; the theme pattern cache transient is not written

## 2026-11-17: Image findings of the security review fixed

- Each decoder's own reading of the size must equal the header's and pass the limits before any pixel buffer is allocated (the JPEG `FF 00` bypass); PNG metadata has its own 16 MiB limit outside the pixel budget; EXIF is bounded to its APP1 segment, IPTC parsing is linear, the limit arithmetic is checked, and a GIF counts the RGBA bytes it allocates; hostile cases seed the image fuzz targets
- Release builds unwind (`panic = "unwind"`, was `abort` since M1 with no recorded reason), so a decoder panic ends only its image job; `hyscribe-image` refuses to build with `abort`; decision pending

## 2026-11-17: Lost password and reset flows (MVP 8.3)

- The lost password and reset password forms of `/hs-login` write as PHP does: `retrieve_password()` (moved to `hyscribe-write`, shared with hs-admin) stores `time():wp_fast_hash()`, `check_password_reset_key()` with the one day expiry and a new `wp_verify_fast_hash()`, `reset_password()` clears the key and ends every session of the user; their hooks fire under their names; 42 requests match byte for byte and two write oracles row for row
- Mails are built and taken as sent until the transport (ADR 0016) is wired; lost password requests are not rate limited yet (question)

## 2026-11-17: ADR 0018's amendments built

- The login limits run as `hyscribe_login_limits` at priority 10 of the `authenticate` chain, ahead of core's password checks at 20; callbacks are named, so an extension can add or replace one; the address and account refusals and the CPU cap sit inside `wp_check_password()`, where no callback can skip them
- `wp_login_failed` and `wp_login` fire under their names; the limits count from the first and trust the address from the second (`wp_login` fires before HyScribe sets its cookies, where PHP fires it after)
- Site wide, at most one password check per CPU runs at once, the rest wait up to 2 seconds in a line of 8 per CPU, past which a guess is answered as wrong without bcrypt and not counted; a guess with an empty username is no longer counted

## 2026-11-17: The switch-back suite covers every merged write (MVP 8.5)

- 124 actions (from 53) and 50 pages: REST posts, pages, navigation and synced patterns compared with PHP's own REST reads, deletes and leftovers, revisions, heartbeat locks, every comment moderation path, the Trash off after a restart with `EMPTY_TRASH_DAYS=0`; PHP reads everything back with no notices
- Found and fixed: a trashed post's REST `permalink_template` was the pretty one where PHP's is plain

## 2026-11-17: WP-Cron runs in the service (ADR 0017)

- In primary mode the service runs the due events of the six core hooks HyScribe ports once a minute, behind PHP's `doing_cron` transient in its own format; each event is one action, a failing job keeps its event and its hook waits until restart, other events are left as they are
- Off in shadow mode, with `DISABLE_WP_CRON`, or beside an `object-cache.php` found above `UPLOADS_DIR`; `ALTERNATE_WP_CRON` is ignored with a log line; `hyscribe cron run` does one run; the scheduling functions keep WordPress's names and the `cron_schedules` filter point is added

## 2026-11-17: The site editor's first part (MVP 7.1)

- `site-editor.php`'s older addresses redirect as PHP's `_wp_get_site_editor_redirection_url()` does, refusals and the "Invalid post type." 500 match; every one of its REST preloads is served as PHP serves it; the settings it adds are ported; the default template types and part areas move to `hyscribe-render`
- The page and its first view's writes are recorded but answer 501 until the block editor's page pieces (MVP 5.1) are merged

## 2026-11-17: Release and operations fixes

- `scripts/package.sh` builds `ring` with clang for both musl targets; CI and the release workflow install it
- `service start` reports started only once the server listens (a `listening` line in `run/hyscribe.pid`) and reports a failure with the log's reason
- The setup secret goes to the terminal or to `logs/setup-secret` (0600), deleted when setup mode ends, never to `hyscribe.log`
- One parser reads every yes or no `.env` key (`true`/`yes`/`on`/`1`, `false`/`no`/`off`/`0`, any case)
- The docs mark `doctor`, `plugin install`, `theme install`, the planned folders, the wizard's scan and the XML-RPC key as planned, with their milestones

## 2026-11-17: hs-admin URLs without .php, built

- The router answers a 301 from `/hs-admin/<screen>.php` to `/hs-admin/<screen>` for GET and HEAD and serves other methods in place; `hyscribe_admin::menu::clean_links` cleans every admin page and redirect in one place, including encoded and JSON-escaped forms; goldens map `wp-admin/<file>.php` to `hs-admin/<file>` in `hyscribe_testkit::hs_admin_page`, so none was re-recorded

## 2026-11-17: Whole-page tests over the Theme Test Data (M3.12)

- 747 Theme Test Data requests built from its database (stored as hashes) and 98 more default install requests (`reference/pages/`); 511 Theme Test Data pages match; pages that still differ are listed in `pages-*-known.tsv` and must keep differing until fixed, so a fix shrinks the list
- The golden script makes outbound HTTP fail and stops the classic menu navigation fallback, so pages are reproducible
- Fixed: comment links on paged comments (`get_page_of_comment()`), document title filters, `page-parent`, theme block style CSS, relative stylesheet links, the button style on password forms, feeds counted as `is_home()`
- Left: core shortcodes, image loading priority, attachment pages and their redirect, oEmbed, the RSS block, duotone, later enclosures, the classic menu fallback, term name ties in MariaDB order, the preview nonce `wp_die`, array query vars, unknown feeds

## 2026-11-17: Operator documentation (MVP 9.3)

- `docs/operators/` (install, configuration, service, switching over and back, backups and upgrades, security, not supported), shipped in the release archive as `hyscribe/docs/` and checked by the smoke test; `hyscribe-config`'s `operator_docs` test fails when a key the loader reads is undocumented or its default differs
- Found on the way: `ring` (from the outbound client) needs a musl C compiler for the release build; the smoke test's `curl | grep -q` failed under pipefail (fixed); the setup secret stays in `logs/hyscribe.log` after setup; `service start` reports started before the server listens; several docs describe commands, folders and keys that do not exist yet

## 2026-11-17: UPLOAD_MAX_SIZE and Site Health's Info tab

- `UPLOAD_MAX_SIZE` in `.env`, 64 MB by default, printed wherever hs-admin prints `wp_max_upload_size()`; enforcing it is the upload handler's
- Site Health's Info tab is served with WordPress's WordPress, Active Theme, Media and Database sections as they apply and a HyScribe section in place of server and PHP; left out: the wordpress.org reachability row, the theme folder, PHP ini rows, the database client and limits, the constants and filesystem sections (to be confirmed); the Status tab stays 501

## 2026-11-17: hs-admin URLs without `.php` (ADR 0008 amended)

- Decision: hs-admin's screens are addressed without `.php` (`/hs-admin/edit`); HyScribe prints the clean form, the `.php` form answers a 301 to it (POSTs served in place), and goldens map `wp-admin/<file>.php` to `hs-admin/<file>`; public endpoints keep WordPress's names

## 2026-11-17: ADR 0019 accepted

- ADR 0019 was accepted (the outbound HTTP client) as proposed, with all six of its decisions as recommended: `HTTP_OUTBOUND` off by default, SSRF checks on every resolved address of every hop, WordPress's widening filters only allowed to narrow, trusted-publisher cargo vet entries for the TLS crates and `openssl-probe` for the host's certificates, url-details answering 501 while fetches are off and refused to visitors before any lookup

## 2026-11-17: Outbound HTTP client proposed (ADR 0019), MVP 4.4

- ADR 0019 proposed: `hyscribe-fetch` on hyper and rustls with the ring provider over the host's certificates; SSRF checks on every resolved address of every hop, connecting to the address checked; 30 s, 4 MiB, 5 redirects; `http_request_args` and `pre_http_request` under their names; `HTTP_OUTBOUND` off by default; trusted-publisher cargo vet entries for the TLS crates
- `wp/v2/block-renderer` serves 14 dynamic blocks matching PHP for each role; `wp-block-editor/v1/url-details` is built and matches PHP behind `HTTP_OUTBOUND`, answering 501 until the ADR is accepted

## 2026-11-17: Trash off, database sockets and UPLOADS

- With `EMPTY_TRASH_DAYS` at 0, hs-admin, the REST API and the trash actions follow PHP: Delete Permanently instead of Trash, no Trash views, `rest_trash_not_supported`; golden variants named `e0…` run PHP with the constant at 0 (`as-role.php`)
- Bug fixed: `wp_trash_post()` and `wp_trash_comment()` trashed even with the Trash off; they now delete forced, as PHP's do
- A Unix socket is given in `.env` as wp-config.php gives it, `DB_HOST=localhost:/path/to/socket`, only for `localhost` as for mysqli; both wizards copy it, and a literal `UPLOADS` gives the uploads default
- Open: wp-config's plain `localhost` means PHP's default socket, while HyScribe connects over TCP to `localhost:3306`

## 2026-11-17: Navigation and synced pattern REST writes, REST hooks (MVP 4.3)

- `wp/v2/navigation` and `wp/v2/blocks` create, update, trash and delete on the two-step plan design; WordPress's six REST hooks (`rest_pre_dispatch`, `rest_pre_insert_`, `rest_insert_`, `rest_after_insert_`, `rest_prepare_`, `rest_delete_{post_type}`) fire at their points from one place in `hyscribe-rest`
- `rest_invalid_json` is ported with PHP's JSON error codes and messages
- Bug fixed: a draft's unset `modified_gmt` used the stored `gmt_offset` instead of a named zone's offset
- Templates, template parts, global styles, autosaves, and pattern meta and categories still answer 501

## 2026-11-17: hyscribe-image (MVP 6.1, 6.3)

- Own header and IPTC readers with fuzz targets, EXIF through kamadak-exif, zune-jpeg, png, gif, image-webp and jpeg-encoder with SIMD off, each fully audited; ImageMagick's policy limits are checked from the header before any decoder allocates
- An Imagick-step resampler and `wp_create_image_subsizes()` with `-scaled`, `-rotated` and EXIF orientation match PHP's names, dimensions and metadata on 42 cases; pixels within PSNR 38.8 dB and SSIM 0.953
- Differences from PHP, left open: sizes keep only the ICC profile (ADR 0015), so GPS data is dropped; CMYK JPEGs and 16-bit PNGs come out as 8-bit RGB; BMP gets no sizes; the unsharp mask is left out as it changes no pixel with WordPress's parameters

## 2026-11-17: The browser setup wizard (MVP 8.4)

- `start` without `.env` serves only `/installation/step-1` to `step-3` on the configured address; the one-time secret is typed into a form, never put in a URL, and works once, then one `SameSite=Strict` session; every form carries a token; setup mode stops after 30 minutes; nothing secret goes back to the browser
- `EMPTY_TRASH_DAYS` is a `.env` key, read by trashing and the scheduled deletion

## 2026-11-16: The REST index (ADR 0013)

- Built the decision: the index is served from the site's options and the exported route data without routes; requests that would list routes or namespaces answer 501, and so does `authentication` on an https site, where PHP lists application passwords; `hyscribe_rest::Request` carries the `Host` header and the request's time

## 2026-11-16: `wp_fast_hash()` on the audited `blake2` crate

- Decision: certify RustCrypto's `blake2` 0.10.6 with `cargo vet` after a full source review (no build script or I/O, `unsafe` limited to a sound integer byte view, the SIMD and assembly features left off) and use it for `wp_fast_hash()` as `Blake2bMac<U30>` with default features off; the hand-written BLAKE2b is removed and the 11 PHP goldens still match

## 2026-11-16: Decisions on ADRs 0013, 0015, 0016, 0017 and 0018; WordPress hook points

- ADR 0015 accepted: the codec crates with SIMD off and HyScribe's own resampler; IJG allowed for `jpeg-encoder`; AVIF uploads kept without sizes (not refused), a safe decoder a follow-up; WebP sizes lossless for now; limits default to the oracle's ImageMagick policy (32,000 wide and high, 256,000,000 pixels, 1 GiB, measured), set in `.env` and checked from the header; resizing in a worker pool sized to the CPUs; a `WP_Image_Editor` shaped interface and WordPress's image hooks
- ADR 0016 accepted: the setting names, `MAIL_FROM` defaulting to `wordpress@` and the host without `www.`; `lettre`, certified by HyScribe with cargo vet; the per account reset limit kept, a bounded queue delaying mail over the overall limit; background sending where PHP ignores the result; the commenter's IP address in notifications; one `wp_mail()` running WordPress's filters in order, and a `phpmailer_init` stand in to replace the transport
- ADR 0017 accepted as proposed: the wizard copies `DISABLE_WP_CRON` and `ALTERNATE_WP_CRON`; events stay keyed by hook name; `wp_schedule_event`, `wp_next_scheduled`, `wp_unschedule_event` and `cron_schedules` under their names
- ADR 0018 accepted with its defaults: the limits become a step of the `authenticate` chain; `authenticate`, `wp_login_failed` and `wp_login` fire under their names; concurrent password checks capped site wide at the CPU count
- ADR 0013's writes amendment accepted: `rest_invalid_json` ported instead of 501; WordPress's REST hooks at their points; `register_rest_route()` shaped registration, refusing a route without `permission_callback`
- New rule (docs/EXTENSIONS.md, CLAUDE.md): every subsystem exposes WordPress's filters and actions under their names and argument order, plain internal calls until M6, never skipping a check and bounded in time

## 2026-11-16: Revisions, their restore and the heartbeat (MVP 5.3, first part)

- `wp_text_diff()` is ported from Text_Diff, which is LGPL-2.1; decision: LGPL-2.1 code may be ported, taken under its section 3 as GPL version 2 or later with the original notice kept (ADR 0004)
- The heartbeat refreshes the edit lock as PHP writes it; admin-ajax gives every cookie the hour's grace `wp_doing_ajax()` gives it
- Three text diff helpers whose mutants change no output over 800,000 random pairs are excluded from mutation testing (`.cargo/mutants.toml`, coverage-exclusions.md)

## 2026-11-16: Login rate limits (ADR 0018 proposed)

- `/hs-login` limits password guesses, a deliberate difference from PHP, which has none: a refused guess is answered as a wrong password before its bcrypt check; 5 failures per address per 15 minutes, doubling up to a day; 10 per account per window, except from the account's last 8 login addresses; one check at a time per address
- State is in memory only (ADR 0003) and bounded; keys `LOGIN_LIMIT_ADDRESS`, `LOGIN_LIMIT_ACCOUNT` and `LOGIN_LIMIT_WINDOW`

## 2026-11-16: The first REST writes (MVP 4.3); the REST index decided

- REST writes answer in two steps: `hyscribe-rest` runs PHP's checks and gives a plan, `hyscribe-http` writes it in one writer action and answers from the reloaded site; shadow mode answers 403; nothing is answered 501 after a commit (ADR 0013's writes amendment, proposed)
- Decision on ADR 0013's index amendment: serve the index from the exported route data, answering 501 when `_fields` asks for `routes` or `namespaces` or gives none, so the block editor's preload of the site fields is served

## 2026-11-16: WP-Cron's core jobs; ADR 0017 proposed (MVP 8.1)

- The core jobs and the `cron` option's bookkeeping are ported and matched against PHP; `wp_publish_post` is kept, as cron's `publish_future_post` calls it; the write oracle masks rescheduled times as `%unix+<interval>%`
- ADR 0017 proposes running them in the service in primary mode behind PHP's `doing_cron` lock, leaving update checks and plugins' events to PHP, with `DISABLE_WP_CRON` in `.env`; nothing runs them until a decision is made

## 2026-11-16: The Permalinks view refreshes the rewrite rules

- In primary mode each view of the Permalinks screen writes `rewrite_rules` as PHP's `flush_rewrite_rules()` does, in the same transaction as the view's other writes; refusals, shadow mode and `.htaccess` write nothing
- The switch-back suite now changes the structure through numeric permalinks and a static front page and passes; its `check.php` generates PHP's rules with `$matches[n]`, so a stored array can match (only empty rules had been checked before)

## 2026-11-16: Internal security review of the write path (MVP 9.2)

- Fixed (high): a Customizer flag on `admin-ajax.php` skipped every check before the ported Ajax handlers; the Customizer is not ported, so such requests answer 501
- Fixed (high): a profile update carrying a pending email argument skipped its own nonce and `edit_user` check; an update now always runs its checks. A divergence from PHP: a valid dismissal nonce with `action=update` answers 403 where PHP dismisses the notice
- Fixed: Screen Options is handled before a screen's own actions, an array role writes nothing, and the moderation keys' duplicate check is linear
- Open: login rate limiting and lockout, a listed control not yet built

## 2026-11-16: The block editor's REST preloads

- Route descriptions (`OPTIONS`) are exported from the oracle (`rest-descriptions.json`) and served for every ported route, with `Allow` computed over the unchecked parameters as PHP computes it
- The themes route serves Twenty Twenty-Five from `registered.json`; a read whose links would create the global styles post answers 501 until that write is made as PHP makes it
- ADR 0013 now proposes three ways to serve the index from the same export, for a decision

## 2026-11-16: The switch-back suite (MVP 8.5) and the Permalinks refresh

- `reference/switch-back/run.sh` has HyScribe write a fresh default install through 53 real HTTP actions, then PHP WordPress, under `WP_DEBUG`, rechecks the data and serves 30 screens and pages; the release workflow runs it
- It found that Bulk Edit replaced a post's tags with tags named by their IDs (fixed, test first), and that a permalink structure change left PHP stale `rewrite_rules`
- Decision: the Permalinks screen refreshes `rewrite_rules` on each view, in primary mode, as `flush_rewrite_rules()` does; `.htaccess` is never written

## 2026-11-16: The setup wizard, terminal flow (MVP 8.4)

- `./hyscribe setup` copies an existing site's wp-config.php into `.env`: the capability constants only when literal, otherwise the safer value holds; salts it cannot copy are generated; no secret is echoed or printed
- First-run checks only read: both users connect, `db_version` in range, the read user holds only SELECT, a persistent object cache warns; MyISAM tables refuse primary mode and are a warning in shadow mode, which never writes (ADR 0012)

## 2026-11-16: REST read gaps closed but for the index (MVP 4.2)

- Fixed: an empty explicit-list order wrote `FIELD(col, )`, invalid SQL; the database layer now leaves it out as `parse_orderby()` does (posts fall back to the date, terms with an empty `include` or `slug__in` to the name)
- `oneOf` is ported, which serves the term limits of posts, patterns and menu items; revisions and autosaves of patterns, navigation and menu items; term search over several taxonomies (`TermQuery.taxonomies`)

## 2026-11-16: Lean round after phase 3, finished

- Deleted the write functions no handler calls (`wp_publish_post`, `add_role`, `remove_role`, the site transients and three `Write` methods) with their oracle actions; one in-transaction capability check, `hyscribe_write::caps::Caps`, serves hs-admin's saves and the GUID of a private post, now with the site's constants
- The write oracle's setups run without the admin hooks `update_option_new_admin_email()` and `WP_Internal_Pointers::dismiss_pointers_for_new_users()`: since the oracle loads the admin's code for every action, they had made `admin-options-adminhash` record nothing and shifted two cases' usermeta IDs; all 232 write goldens record their committed rows again

## 2026-11-16: The block editor's refusals (MVP 5.1, first part)

- `post.php?action=edit` and `post-new.php` answer PHP's refusals (403, the Trash's 409, an invalid post type's 500, the attachment redirect); the editor's page itself waits on its preloads (REST `OPTIONS` descriptions, the active theme route), `get_block_editor_settings()`, the server block definitions and its first view's writes
- By decision the first view's writes (the `wp_global_styles` post and `wp_theme` term, the auto-draft, the edit lock and the cache transients) are made as PHP makes them, in primary mode

## 2026-11-16: WordPress's emails as messages; ADR 0016 proposed (MVP 8.2)

- `hyscribe-mail` builds every email WordPress sends as a pure message, matched byte for byte against PHP's `wp_mail()` arguments captured by a `pre_wp_mail` must-use plugin (`reference/mail/golden.sh`), quirks included (`wp_update_user()`'s backslashes in an address, a doubly decoded site title)
- ADR 0016 proposes the transport: `.env` SMTP settings, `rustls` over the host's certificates, `lettre` without its C features, mail sent after the commit, rate limits, header injection refused, logs without bodies, subjects or keys; five decisions are listed

## 2026-11-16: ADR 0015 proposed: image decoding and resizing (MVP 6.1)

- A `hyscribe-image` crate with `#![forbid(unsafe_code)]` over the codec crates with SIMD off (not `image`, whose SIMD `unsafe` no imported audit covers), HyScribe's own resampler following Imagick's steps, limits checked from the header before any buffer, AVIF refused as PHP refuses it without editor support; goldens exact for names, dimensions and metadata, bounded for pixels. Six decisions are listed in the ADR

## 2026-11-16: Post saves and the uploader follow `unfiltered_html`

- Post saves skip kses, and the uploader's allowed types add htm, html and js, only for a user with `unfiltered_html`, read through the capability check; by default everything is filtered
- Fixed: post content and excerpts now go through `convert_invalid_entities()` as PHP's do
- The write oracle records `*-unfiltered-html` actions without `DISALLOW_UNFILTERED_HTML`, and `as-role.php` does the same for the `hyscribe_unfiltered_html` cookie

## 2026-11-16: Lean round after phase 3

- Fixed: the upload host in the posts' `wp_kses_post()` context is the site URL's, as `wp_upload_dir()` builds it; Quick Draft, the dashboard views and the users list's delete used the home URL's, so a PDF `<object>` lost its attributes on a site whose two URLs differ
- `reference/writes/helpers.php` holds the write oracle's shared code; every write golden recorded the same before and after
- 434 lines fewer: one admin-ajax dispatch table, one `WP_Ajax_Response` builder, one posts `Context` builder and one handler test harness

## 2026-11-16: Insecure home URLs follow WordPress's checks

- `wp_replace_insecure_home_url()` rewrote `http://` links to an HTTPS home on every HTTPS site; WordPress rewrites them only after its HTTPS migration, when home and siteurl both use HTTPS on the same host and `https_migration_required` is set. Post content, excerpts and text widgets now follow those checks
- Its oracle, `reference/insecure-home-url/golden.sh`, records the function over 24 home and siteurl pairs (case, whitespace, ports, paths, schemeless and relative URLs) with the option missing or stored 15 ways (384 lines)

## 2026-11-16: The comments' actions, finished (MVP 3.3)

- Reply, Quick Edit, the comment edit screen and its Update write in primary mode; admin requests carry the client address and user agent, from the same peer reading front end comment posting uses
- Reply and edits follow `unfiltered_html`, as `.env`'s `DISALLOW_UNFILTERED_HTML` allows; by default they go through kses
- The write oracle's comment post cases had replaced `$actions` and dropped every admin case; fixed
- Phase 3's admin actions are done but for the gaps listed in PROGRESS.md

## 2026-11-16: The capability constants come from `.env`

- `DISALLOW_UNFILTERED_HTML`, `ALLOW_UNFILTERED_UPLOADS` and `MULTISITE` take `true`, `false`, `1` or `0`; anything else stops the start, and a missing key takes the safer value
- `MULTISITE=true` stops the start: multisite is not in the MVP (docs/MVP.md) and comes with M9, and serving a network's tables as one site would be wrong
- Until the setup wizard exists, site owners copy the keys from `wp-config.php` by hand (DEPLOYMENT.md)

## 2026-11-16: The posts and pages lists' actions, finished

- Bulk Edit's missing Sticky view after the action was a test artefact: the test-only `router()` serves a fixed `Site`, while a served site reloads its options on every request
- Parallel mutation runs use one fixture database per worker: shared ones deadlock and leave the fixture changed

## 2026-11-16: The text widget's own filters

- A visual text widget runs the `widget_text_content` filters, no longer those of `the_content`: its images get their loading attributes in that context, so inside post content they wait for `the_content`'s pass and an image before the widget keeps the high priority, and an attachment's own content is not added to the widget's text
- Its oracle, `reference/text-widget/golden.sh`, records seven widgets, one inside a block widget, outside the loop, in a singular post's loop, through `the_content` of a post and of an attachment, over an attachment it inserts and rolls back (28 lines)

## 2026-11-16: An action stops at its first failed statement

- A deadlock rolls back the whole transaction on the server while sqlx still counts it open, so a later statement of the same action committed on its own, reproduced with a real deadlock. `Write` now gates every statement: after the first failure no statement runs and the commit fails, as ADR 0012's all or nothing requires; the connection returns to the pool with no open transaction
- No automatic retry, as PHP's `wpdb` does not retry: a deadlocked action fails its request

## 2026-11-16: The posts and pages lists' actions (MVP 3.1)

- `post.php`'s trash, restore and delete, the lists' bulk actions, Empty Trash, Bulk Edit and Quick Edit write PHP's rows; handlers that check capabilities post by post read them through their own write action
- Found while testing: two test processes on one database once committed rows into the fixture after a deadlock rolled a transaction back and later statements ran outside it

## 2026-11-15: hs-admin writes users (MVP 3.4)

- Add User, the profile and Edit User saves, deletion with reassignment, role changes, password reset keys, the color scheme and ending sessions; answers are PHP's once mail has gone out, and no mail is sent until phase 8
- `wp_fast_hash()` is BLAKE2b written by hand in `hyscribe-auth`, checked against PHP's output: RustCrypto's `blake2` matched too, but no imported `cargo vet` audit covers it; whether to certify the crate ourselves is open

## 2026-11-15: Comment moderation in hs-admin (MVP 3.3, first part)

- Admin handlers receive the site as their checks read it (`Acting`, `saves::read`), for per comment capability checks and links
- `_wp_ajax_delete_comment_response()` recounts at random in PHP; HyScribe always recounts, one of PHP's outcomes

## 2026-11-15: Each request reads the site's options

- Fixed a breach of ADR 0012: the served site loaded its autoloaded options once per process, so a Settings save or a change by PHP showed only after a restart. They are now read on every request in one query, about 0.8 ms; the rewrite rules are compiled again only when their permalink options change
- Table engines are still checked once at start, as ADR 0012 says; the active theme is always the bundled one (a missing feature, not a cache); the rules are compiled from the permalink options rather than read from `rewrite_rules`, which differ only when a plugin changed the stored rules

## 2026-11-15: Front end comment posting (MVP 3.7)

- The client address is the connection's peer, or under `BEHIND_PROXY` the last `X-Forwarded-For` hop, as DEPLOYMENT.md says forwarded headers are trusted only there
- The commenter cookies add `HttpOnly` and `SameSite=Lax` to PHP's, as SECURITY_MODEL.md requires of every cookie
- Shadow mode answers a comment post 403 with the read only message

## 2026-11-15: The block widget

- The legacy widget block renders `WP_Widget_Block`: its content through the `widget_block_content` filters, `do_blocks()` and `wp_filter_content_tags()` (neither `WP_Embed`'s autoembed nor shortcodes are run), in the wrapper whose class `get_dynamic_classname()` takes from the first block; a stored instance goes through `wp_parse_args()` as PHP's `widget()` takes it
- The loading attributes know which filter runs: while `the_content` or `widget_block_content` does, an image or iframe of another context gets none, as `wp_get_loading_optimization_attributes()` checks `doing_filter()`; `wp_filter_content_tags()` takes the context it runs in
- Its oracle, `reference/block-widget/golden.sh`, records the class name for each first block, and 15 widgets (two of them stored inactive widgets, saved as an object and as a query string) outside the loop, in a singular post's loop and through `the_content`, over an attachment and options it sets and rolls back (64 lines)

## 2026-11-15: The gallery widget

- The legacy widget block renders `WP_Widget_Media_Gallery` through a port of `gallery_shortcode()` under the `html5` gallery support of block themes: the image attachments of the instance's `ids`, in their order or the instance's `orderby` and `order` (random with `orderby_random`), each through `wp_get_attachment_link()` to its page or file, or as the image alone, with its caption, the item, icon and caption tags the instance names when WordPress allows them, and `gallery-N` IDs counted through the request. Nothing renders unless every ID is an attachment; an `ids` of arrays alone lists the image attachments up to `posts_per_page`, as `get_posts()` passes no `post__in` then
- Not ported: the shortcode's feed output. Where PHP throws a `TypeError` for an array item, icon or caption tag, the default tags are used
- `WP_Query`'s limit for `posts_per_page` is one function, which the latest posts block shares
- Its oracle, `reference/media-gallery-widget/golden.sh`, inserts thirteen attachments inside a transaction it rolls back and records 41 instances outside the loop and in a singular post's loop, and three more with `posts_per_page` changed (85 lines)

## 2026-11-15: The Settings saves (MVP 3.5)

- `sanitize_option()` is ported for the Settings options; the writer carries `WP_HOME` and `WP_SITEURL`, so `get_option()` returns them as PHP does
- In primary mode a Settings screen deletes the notices a save left once it shows them, as PHP does, with the page view's writes; shadow mode only reads
- Found: `Site` keeps the autoloaded options and rewrite rules for the life of the process, so a save shows only after a restart; ADR 0012 forbids caching writable state across requests, so this is a bug to fix

## 2026-11-15: GUIDs under pretty permalinks

- `wp_insert_post()` gives GUIDs under pretty permalinks as PHP does, matching 7 write goldens over the five Settings > Permalinks structures; scheduled posts, revisions and private posts the current user may not read keep plain GUIDs

## 2026-11-15: Categories and tags write through hs-admin (MVP 3.2)

- Ajax actions answer through `saves::Ajax` handlers, and the rows they print are rendered after the commit; in shadow mode they answer 403 with the read only message as plain text, PHP's Ajax `wp_die()` form
- `term.php` is ported

## 2026-11-15: The dashboard's and the admin's per user writes (MVP 3.6)

- Page view writes in primary mode run in one write action committed with the page; writing HTTP tests use the scratch database `wordpress_saves`, so the shared fixture never changes

## 2026-11-15: The dashboard's auto-draft and the admin's user settings

- Decision: the dashboard's Quick Draft auto-draft and the admin's user settings are written as PHP writes them, in primary mode, through the write layer; shadow mode writes nothing

## 2026-11-15: Phase 3 groundwork

- Admin writes go through `saves::act()`, one transaction per action; a `wp_die()` part way rolls back what PHP would have kept (ADR 0012); shadow mode answers saves with the login screen's read only message; the write oracle runs wp-admin's own switch cases from source; REST writes are wired with the first REST write handler (MVP 4.3)

## 2026-11-15: Phase 1 done but for pending decisions

- The last decision-free admin gaps are ported read only: media players and the pretty permalinks slug on the attachment edit screen, the personal data request lists, and a missing child or parent theme; what phase 1 still lacks waits on decisions

## 2026-11-15: Lean round over the write layer

- One first-error helper (`Steps`, generic over each area's error) serves terms, comments and users; options, meta and posts stop at the first error with `?`, and every area's error tests spend `fail_after` budgets, which now fail every read too
- One name filter, term count, time zone read and meta deletion of an object serve every area; seven unused write methods are gone from `hyscribe-db`

## 2026-11-15: Missing rows in the write tests

- Write tests and the write oracle name a missing row by `1 << 40` (`MISSING`, `HYSCRIBE_MISSING_ID`): rolled back inserts still move the auto increment counters, so a fixed 999 was reached in long runs and failed the coverage gate

## 2026-11-15: Post writes (MVP 2.4); phase 2 done

- The post write functions are ported over the terms, comments, options and meta ports; `EMPTY_TRASH_DAYS` is one crate constant; every write test shares one lock
- With posts, terms, comments, users, options and meta, the core write functions of MVP 2.4 are in place, and phase 2 (the write foundation) is done but for the listed gaps, of which GUIDs under pretty permalinks comes first

## 2026-11-15: The image widget

- The legacy widget block renders `WP_Widget_Media_Image`: an image attachment through `wp_get_attachment_image()` at a registered size or at a width and height, or an `<img>` for a URL alone with the `widget_media_image` loading attributes; linked to the file, the attachment page or a custom URL (the default link type), and captioned by `img_caption_shortcode()` under the `html5` caption support of block themes. An attachment that is no image, with no URL, prints the wrapper and title alone
- `image_downsize()` and `wp_get_attachment_image()` now take a width and height as well as a size name, through `image_get_intermediate_size()`'s choice of the stored size: an exact match, the smallest larger size in the same ratio (in the original's when a side is the integer 0), or the thumbnail
- Intended difference: PHP 8 throws a `TypeError` for a URL image with no width that renders in view (it multiplies `''` by `''` for its priority), which ends the page; here the image renders without a high priority. Width and height values PHP would compare as strings are read through `(int)`
- Its oracle, `reference/media-image-widget/golden.sh`, inserts four attachments inside a transaction it rolls back and records 50 instances outside the loop and in a singular post's loop (100 lines)

## 2026-11-15: Post locks, profile arguments, attachment states, site icon

- Ported read only; an attachment in the Trash answers PHP's 409

## 2026-11-15: The flaky notices replay

- Two one-off failures were a one-bit corruption ('e' to 'd', at an 8-byte boundary) on the side computed only from compiled-in data, not a dependence on the clock, order or randomness; no code change; a memory check of the build host is pending
- Coverage runs keep their full output in a log file, so a one-off failure can be diagnosed

## 2026-11-15: User, option and meta writes (MVP 2.4)

- Users, options, transients and meta are ported; the write oracle masks password hashes and transient expiries; `Write::fail_after` lets tests reach every error path
- Null meta values are stored as NULL and an update's `user_pass` as given, as PHP does (ADR 0003); the meta writes take an optional value

## 2026-11-15: REST media, revisions and autosaves

- Read routes ported; attachments are a type of the posts controller, `prepend_attachment()` and the `wpautop()` restore after block content are in hyscribe-render, and what PHP reads from disk (file sizes, a scaled original) answers 501

## 2026-11-15: Missing active theme and comment pages

- hs-admin shows an active theme the site does not have as PHP does, minus `switch_theme()`'s write; comment links name their comment page

## 2026-11-15: Comment writes (MVP 2.4)

- The comment write functions are ported; an action keeps its first database error and skips the rest, so the transaction is dropped
- `EMPTY_TRASH_DAYS` follows the capability constants' rule by extension (an `.env` key the wizard copies, default 30), open to correction
- The terms and comments ports each have a first-error helper (`Act`, `Steps`) and an author name filter; the lean round after 2.4 merges them

## 2026-11-15: Term writes (MVP 2.4)

- The term write functions are ported; each keeps its first database error and fails at the end, so the caller drops the action and nothing it wrote is committed (PHP can leave partial writes behind)
- The write oracle masks term ids in slugs and in `{taxonomy}_children`

## 2026-11-15: Nonce and capability checks (MVP 2.5)

- Admin actions and REST writes check nonces and capabilities as PHP 7.1.3 does before answering 501; PHP's answers are recorded through a must-use plugin that stops each request right before its first write, with table checksums compared before and after

## 2026-11-15: Login actions and dashboard arguments

- The login screen's other actions and the dashboard's arguments are ported read only; reset key checks wait on a `wp_verify_fast_hash()` port
- With a missing active theme, PHP's Themes screen switches theme (a write); by decision HyScribe will show that page without the switch, so its notice repeats on every view

## 2026-11-15: The write layer (MVP 2.2)

- `hyscribe-db` gains a gated `Writer` (primary mode only; one transaction per action, or a savepoint inside a caller's transaction for the write oracle), fixed statement write methods for every core table, and the optional read only `DB_READ_USER`; `db.sh up` creates a `wordpress_read` user
- Writes are refused outside the supported `db_version` range (above the newest supported and below the 7.0 floor) and on any table not on InnoDB; ADRs 0010 and 0012 say so
- An update that changes nothing reports one matched row, where PHP's mysqli reports none; the core write functions (2.4) must not rely on that count

## 2026-11-15: The write oracle (MVP 2.3)

- PHP's rows are recorded through core functions in rolled back transactions and compared with HyScribe's by table, column and key, with dates, Unix times and new ids masked; the writer's transactions must nest as savepoints inside the oracle's
- `db.sh up` waits for the database over TCP, so it no longer races the image's initialising server

## 2026-11-14: The public users endpoint applied, `_embed` and REST search

- The public users endpoint serves visitors as PHP does; `REST_PUBLIC_USERS=off` answers them as a site where no user has published posts
- `_embed` and `/wp/v2/search` ported; term lists ordered by name over the Theme Test Data are recorded by id where two terms share a name, since MariaDB breaks that tie differently between runs

## 2026-11-14: Update notices and missing plugins and themes

- WordPress's update notice is never shown; hs-admin shows HyScribe's own release notice once releases publish one
- plugins and themes a migrated site names but HyScribe lacks are shown as PHP shows missing ones, without deactivating them, and listed in the setup wizard's compatibility report

## 2026-11-14: ADRs 0010 and 0012 accepted

- The gated writer was accepted and the admin's writes, with four amendments: write SQL goes through ADR 0014's `Dialect`; an optional read only database user (`DB_READ_USER`) serves reads and shadow mode; writes to MyISAM tables are refused, since they cannot be all or nothing; the wizard warns when the PHP side uses a persistent object cache that HyScribe's writes would leave stale. Phase 2 starts

## 2026-11-14: The edit lock

- Decision: a view of the edit screen writes `_edit_lock` as PHP does, in primary mode, once the write layer exists (phase 2); until then those views answer 501

## 2026-11-14: The capability constants

- Decision: `.env` keys `MULTISITE`, `DISALLOW_UNFILTERED_HTML` and `ALLOW_UNFILTERED_UPLOADS`, copied once by the setup wizard from the old site's `wp-config.php`; no PHP file is read at run time, and a missing key takes the safer value

## 2026-11-14: REST synced patterns, navigation and menus; REST lean round

- Synced patterns, navigation menus and classic menus are served read only; no menu location is registered, as Twenty Twenty-Five registers none; the goldens' state removes PHP's fallback navigation post so they do not depend on the day they are recorded
- A lean round pruned the duplicated helpers the six REST branches had brought in

## 2026-11-14: The public users REST endpoint

- Decision: replicate WordPress; the endpoint is on by default and answers visitors as PHP does, with a setting to turn it off (then answering as a site with no published authors); docs/SECURITY_MODEL.md updated; `?author=N` and the users sitemap stay off by default

## 2026-11-14: Portable SQL (ADR 0014)

- `hyscribe-db`'s SQL is standard SQL; the MySQL and MariaDB only pieces (random and list orders, date functions, casts, `REGEXP`, the read only pool and row types) sit in one `Dialect` whose MySQL implementation keeps the SQL it wrote before, and a guard test fails on MySQL-only syntax outside it

## 2026-11-14: The HTTP client

- Decision: `hyper` with `rustls` over the host's certificate store for outbound fetches; every fetch follows the security model's rules, and which features fetch stays with their own decisions; nothing fetches until the client is built, with its own ADR

## 2026-11-14: Extension licensing

- The extension SDK and WIT interfaces are Apache-2.0 OR MIT, so extensions may carry any license; the official directory lists only GPL-compatible or OSI-approved extensions (ADR 0004)

## 2026-11-14: REST posts, pages and statuses

- Ported read only; REST content PHP would write caches for (oEmbed, feeds), or that render does not port yet, answers 501; `golden.sh` gained a `default` flag, and a bug that made it skip every default install list was fixed

## 2026-11-14: REST comments and users

- Ported read only; the public users endpoint stays closed to visitors (501) and `/users/me` answers PHP's 401; the admin's login reads now answer `comment_post` and `user_exists` from the database

## 2026-11-14: Decisions on the extension runtime, the porting pilot set, PHP proxy mode and database engines

- WebAssembly components are the extension runtime; ADR 0002 accepted
- the porting pilot set is what ships with WordPress: Akismet, Hello Dolly, Twenty Twenty-Three, Twenty Twenty-Four and Twenty Twenty-Five
- no PHP proxy mode; HyScribe is a drop-in replacement with zero dependency on PHP WordPress
- MySQL and MariaDB only for now, but SQL stays portable behind a database layer so other engines remain possible (ADR 0014); the existing MySQL-only queries move to portable forms before phase 2

## 2026-11-14: REST templates

- Templates, template parts and the global styles post ported read only; REST goldens are now recorded under `DISALLOW_UNFILTERED_HTML`, HyScribe's value for that constant, as the admin goldens are; theme file order follows the oracle's directory order

## 2026-11-14: REST taxonomies, terms and settings

- Ported read only; write endpoints carry only their permission checks so `Allow` and `targetHints` match PHP; `_embed` and requests where PHP writes `category_children` answer 501; the public users route's answer to visitors waits on a decision

## 2026-11-14: The editors' REST registry routes

- Block types, pattern categories and the theme's global styles served over registry data exported from the oracle (`rest-registered.json`, the theme's `registered.json`); GET requests on which PHP writes are recorded as `writes` rows and answer 501

## 2026-11-14: REST server started

- The REST API's read side starts ahead of phase 2, since reads write nothing (ADR 0013 proposed: a pure `hyscribe-rest` crate over a site trait); the route table and post types are exported from the oracle, and the `preg_match()` engine moved from the rewrite rules into `hyscribe-phpser`; writes answer 501 until phase 2

## 2026-11-14: Attachment edit screen, phase 1 done

- The attachment edit screen is ported read only; PHP writes `_edit_lock` on every view nobody else holds, so HyScribe answers 501 there until a decision is made
- Phase 1 of docs/MVP.md is done, but for screens that wait on decisions, the write layer or the REST API

## 2026-11-14: Lean round over the phase 1 admin

- One route shape in `screen()` (`served()`), query arguments through `page::query_strings`, `page::Request` for the Tools, Appearance, Users, Terms, Comments and Dashboard screens, `PostsSite::can_for` for `can_user` and `can_term`, one `text` helper; 277 lines removed, no golden changed

## 2026-11-14: Site editor refusals

- `site-editor.php`'s first view writes the `wp_global_styles` post and `wp_theme` term; by decision HyScribe makes that write with the write layer (phase 2), so the shell waits for it and for the REST API's preloads; only its refusals are served now
- Admin searches show password protected posts, as `WP_Query` does for logged in users

## 2026-11-14: Notices after actions

- Ported read only (MVP 1.6); requests PHP fails part way through, and settings transients PHP would delete on view, answer 501 rather than write (ADR 0003)

## 2026-11-14: Media library and Add New Media

- Ported read only; the Theme Test Data admin goldens are stored as hashes (`reference/media/mask.php`), since that content is not ours to commit; the attachment edit screen is left for later

## 2026-11-14: Themes, Plugins and the Tools subscreens

- Ported read only; Plugins and Site Health wait on decisions about PHP and server details, and plugins and themes a migrated site names on a decision; one `Answer::from_page()` now gives every screen the menu's refusal

## 2026-11-14: Phase 1's duplicates pruned

- An independent review of the three merged branches found two settings frameworks, four copies of the nonce and referer fields and duplicated dropdowns; they are one each now, and the referer field is escaped with `esc_url`, as `wp_referer_field()` does (a golden over a request with `&` and a quote)

## 2026-11-14: The General, Writing and Reading settings

- Ported read only; the admin page frame gained an admin head, late styles and scripts after the footer, and the site records whether `WP_HOME` and `WP_SITEURL` are set; the upload limit and the Reading screen's page view writes were left as pending decisions
- The three phase 1 branches merged with conflicts only where they added code side by side; every admin POST answers 501 in one place

## 2026-11-14: Editing another user and adding a user

- Ported read only, extending the profile rather than copying it; `wp_die()`'s 500 refusals are a new answer, and every POST to an admin screen answers 501 until actions are ported

## 2026-11-14: The Discussion, Media, Permalinks and Privacy settings

- Ported read only, the first of MVP phase 1's parallel work packages; the Permalinks screen is shown as PHP shows it on Apache with a writable `.htaccess` until a decision is made

## 2026-11-13: The MVP roadmap

- The MVP plan defines the MVP as replacing PHP WordPress for a default install day to day, and plans it in nine phases of work packages, with what can be built side by side and the decisions each phase needs

## 2026-11-13: The profile

- `profile.php` is ported, tested against PHP for every role and with user meta set by filters; its Sessions row counts HyScribe's own sessions, and `wp_generate_password()` is ported for the password it offers
- The profile is served over HTTP only until application passwords are ported

## 2026-11-13: The users list

- `users.php` is ported for its default view, tested against PHP over the default install and over added users; the screen options' column list leaves out the columns WordPress never lets a user hide
- The users list is filtered by role, searched, sorted and paged as `WP_User_Query` does, the columns it may sort and search kept in lists the database layer checks too
- User names and emails are shown through the admin's display filters, as WordPress runs them for defence in depth, so stored markup never reaches the page raw

## 2026-11-13: The comments list

- The Comments screen lists a post's comments; the admin bar takes a screen's View link, as `wp_admin_bar_edit_menu()` adds it
- The Comments screen is searched, filtered by type and sorted as `WP_Comment_Query` does, the columns it may sort by kept in one list the database layer checks too
- The Comments screen takes its status views, a user and a page; its comment queries go through one filter of states and user, which the dashboard's latest comments share
- `edit-comments.php` is ported for its default view, tested against PHP over the default install and over comments in every state; the dashboard now shares its reply form, comment classes and status links
- `antispambot()` draws its character references at random, so the comment goldens are compared with them decoded, and the page's generation time is masked

## 2026-11-13: The categories and tags list

- `edit-tags.php` is ported for categories and tags, tested against PHP as whole pages over the default install and over added terms
- Admin recordings pin the update check to the running version, as hs-admin shows no update offer until a decision is made; WordPress 7.1.4's release had put the offer in every admin page PHP served
- `wp_kses_data()` is ported over the tags WordPress exports for it (`wordpress/wp-includes/kses-data.json`)
- The terms list is searched and sorted as `WP_Term_Query` does, its pages read from the database rather than from every term

## 2026-11-13: The pages list

- The posts list takes a post type, posts or pages, with each type's labels, columns, capabilities, help and Quick Edit fields; pages are listed as `WP_Posts_List_Table` lists a hierarchical type
- A page that is its own parent is shown at the top level without the write PHP makes to repair it (ADR 0003)
- Page templates come from the theme's `theme.json` custom templates, as rendering reads only the theme's files

## 2026-11-13: The pages widget, and the M3.8 widget work package done

- The legacy widget block renders `WP_Widget_Pages` over a new `wp_list_pages()` port: `get_pages()` for the published pages, sorted by the instance's columns through the `WP_Query` orderby parser (menu order and title by default), less the pages it excludes, walked as `Walker_Page` does. Pages whose parent is not listed follow, flat; without a top level page, those sharing the first's parent are the top level. The current page, its parent and its ancestors are marked on a page, an attachment or the page for posts, and the page for posts is marked as the parent elsewhere
- Its oracle, `reference/pages-widget/golden.sh`, inserts a tree of pages (untitled, protected, private, draft, a draft's child, an attachment) inside a transaction it rolls back, and records it on several requests, then with a static front page and a page for posts (136 lines)
- Every widget of the M3.8 work package is ported

## 2026-11-13: The tag cloud widget

- The legacy widget block renders `WP_Widget_Tag_Cloud`: `wp_tag_cloud()` with its defaults for the instance's taxonomy when WordPress registers it, else for tags, titled with the taxonomy's label unless the instance has a title; nothing without terms
- The tag cloud block and the widget share the `wp_tag_cloud()` port, which now takes all eight registered taxonomies, not only categories, tags and formats. `get_term_link()` gives `?taxonomy=X&term=slug` for a taxonomy without a query variable (navigation menus, link categories, themes and the like), where it gave a tag link before
- Its oracle, `reference/tag-cloud-widget/golden.sh`, feeds sets of terms through `terms_pre_query` as the block's does (64 lines); the block's oracle gained a navigation menu cloud

## 2026-11-13: The recent comments widget

- The legacy widget block renders `WP_Widget_Recent_Comments`: the newest approved comments on published posts, five unless the instance's `number` is a positive count, each as the author's link and the post's title linked to the comment. The list prints even when empty, and only the first of a request is `#recentcomments`, as PHP's `static $first_instance` has it
- `get_comment_author_link()` is ported for it: the author, linked to their site with `rel="ugc"`, plus `external nofollow` unless the URL has a scheme and the home URL's host (a protocol relative URL counts as external)
- Its oracle, `reference/recent-comments-widget/golden.sh`, inserts comments (pending, on a draft, a pingback, by a user, anonymous, with internal, external, relative, unsafe and bare `http://` URLs) inside a transaction it rolls back (11 lines)

## 2026-11-13: The recent posts widget

- The legacy widget block renders `WP_Widget_Recent_Posts`: the newest published posts, sticky ones in date order, five unless the instance's `number` is a positive count (a count past what the database takes lists them all), with `the_title()` (so "Protected:" and "(no title)"), the date in the site's format when asked, and `aria-current` on the queried post; nothing at all when no post is published
- Its oracle, `reference/recent-posts-widget/golden.sh`, inserts posts (protected, private, draft, sticky, untitled) inside a transaction it rolls back, and records them with each request (34 lines); the latest posts block and the widget share how a list shows a post's title

## 2026-11-13: The calendar widget

- The legacy widget block renders `WP_Widget_Calendar`: `get_calendar()` for the request's month, through the calendar block's port, with `get_calendar()`'s own check that prints nothing when neither the main query nor the site has a post. Only the first calendar widget of a request is `#calendar_wrap`, as PHP's `static $instance` has it
- Its cases sit in `reference/calendar/golden.sh` over that oracle's dates, requests, permalink structures and week starts, one with every post a draft. A structure with `%year%` alone joins them, which leaves the calendar block's own month and year unused as PHP does (267 new lines in all)

## 2026-11-13: The categories widget

- The legacy widget block renders `WP_Widget_Categories`: the list through the categories block's `wp_list_categories()`, or `wp_dropdown_categories()` by term ID in a form with its own script. PHP's `static $first_dropdown` is per request in the renderer: the first dropdown is `cat`, later ones are numbered. On a category archive the dropdown selects that category
- Its cases sit in `reference/categories/golden.sh`, over that oracle's category tree and its eight requests (56 new lines); the classic widgets share one dropdown script builder

## 2026-11-13: The archives widget

- The legacy widget block renders `WP_Widget_Archives`: the monthly list, or the dropdown with its own inline script, through the `wp_get_archives()` the archives block already ports. The dropdown's ID carries the widget's number, `-1` for an instance in the block, as `the_widget()` numbers it. 14 new cases in `reference/legacy-widget/golden.sh`
- `reference/default-install/php.sh` starts on macOS's bash 3.2 again, which treated the empty uploads mount as unset

## 2026-11-13: Search relevance and request slashes

- Searches are ordered by all of `WP_Query::parse_search_order()`, with the phrase and every term ranked, on the front end as in the posts list; before, only the single term rule was ported
- The admin reads the request URI slashed, as `wp_magic_quotes()` leaves `$_SERVER['REQUEST_URI']`, so URLs WordPress builds from it match

## 2026-11-13: The posts list

- The posts list is ported from `WP_Posts_List_Table` and `WP_List_Table`, tested against PHP as whole pages for every role that may edit posts and over added content in every status the list shows
- The admin's post queries select statuses as `WP_Query` does in the admin: the All list's statuses, with private posts only the user's own unless they may read others'
- `/hs-admin/edit` serves the unfiltered list; its query arguments answer 501 until each is ported with its own golden

## 2026-11-13: The dashboard

- The dashboard is ported widget by widget, each tested against PHP, then as whole pages for every role and for states the default install lacks (cached Site Health results, a private site, a user's own widget layout, scheduled posts, drafts and comments in each status)
- Its Quick Draft writes no auto-draft on a page view and it makes no calls to wordpress.org, until a decision is made

## 2026-11-13: The admin page frame

- Every hs-admin screen is printed inside one frame ported from `admin-header.php` and `admin-footer.php`; a screen supplies its title, help tabs and markup, as a `wp-admin` file does before including the header
- What PHP adds per request (the user's ID and color scheme, nonces, stored editor preferences, the command palette's menu) is set over the exported script registry, which keeps what every request shares
- Admin URLs filled into scripts drop `.php` like every other hs-admin link
- The Tools screen is the first whole page; the update notice is left out until a decision is made

## 2026-11-12: The admin menu

- The admin menu is `wp-admin`'s, built for a single site with a block theme and no PHP plugins; branches only plugins or classic themes reach are left out
- Its oracle is PHP with `DISALLOW_FILE_MODS` defined, which denies exactly the capabilities HyScribe never grants, so the menu PHP prints there is the one HyScribe must print
- Links drop `.php`; the Dashboard's is `index`, served as the dashboard

## 2026-11-12: Logging out

- Logging out works as `wp-login.php`'s logout action: the `log-out` nonce is checked for the user of the logged in cookie, the session file entry is removed and HyScribe's cookies are expired; a missing or stale nonce gets the same 403 page asking first. HyScribe expires only its own cookies, not the older WordPress cookie names PHP also clears

## 2026-11-12: Logging in

- `/hs-login` logs people in, in primary mode only: sessions in files (ADR 0011), cookies under HyScribe's own names with `SameSite=Lax`, and the redirect `wp-login.php` makes, kept on the site's host by a port of `wp_validate_redirect()`
- Login actions not ported yet answer `501 Not Implemented` rather than a screen that does not do what it says
- Capability checks take `wp-config.php`'s capability constants at their safer values until a decision is made

## 2026-11-12: The login screen

- `wp-login.php`'s login action is ported as a function of the request, the site and its users, so the page, its notices and the credential checks are tested against PHP without a running server; the HTTP layer will map its outcome to sessions and cookies
- A golden of failed logins only reads the database; successful logins, which make PHP write session tokens, are tested on their outcome instead

## 2026-11-12: The remaining review findings, and fuzz targets for the unfuzzed parsers

- The Interactivity API reads a directive's path in place and copies only the value it ends on, merges contexts through a key index, and leaves the markup unprocessed once it has copied 64 MiB of context; kses filters an attribute array's keys through an index. Each was quadratic in the input or copied a context once per nested element
- New fuzz targets: `render` (a post's content with Twenty Twenty-Five, the site's options, meta and comments taken from the input), `rewrite_pattern`, `http_date` and `text_fields` (`sanitize_text_field()`, permalink tags, PHP numeric strings, `urldecode()`, natural order comparison). The HTTP parsers are reached through a hidden `hyscribe_http::fuzzing` module
- `rewrite_pattern` found a stack overflow within a minute: a rewrite rule built from a hostile permalink option (`^{111222211}`, or deep groups) made the matcher recurse once per repetition, which aborts the whole process. The engine now refuses what PCRE refuses to compile and gives up with no match past 1,000 levels or 1,000,000 steps, as `preg_match()` returns false past its JIT stack and `pcre.backtrack_limit`; the exact points where each gives up differ, and no rule WordPress generates comes near them. A run of literal bytes matches in a loop, so long literal structures still match as in PHP

## 2026-11-12: The admin's style and script printing

- The new `hyscribe-admin` crate prints the admin's styles and scripts as `WP_Styles` and `WP_Scripts` do, from a registry exported from an admin request (`is_admin()` registers `postbox` and the other admin scripts a front end request lacks)
- Only what core's registry uses is ported: no core script with a loading strategy has dependents or inline scripts, no style is alternate or titled, every style prints with media `all`. A test pins these facts, so a new WordPress version that breaks one fails the build instead of printing wrongly

## 2026-11-12: Roles and capabilities

- The goal was set: the default WordPress install replicated in full, with its admin
- Capabilities are checked as `WP_User::has_cap()` does, over `map_meta_cap()` and the post type, taxonomy and status data exported from WordPress 7.1.3. The capabilities to change code or files are never granted (ADMIN.md)
- `DISALLOW_UNFILTERED_HTML` and `ALLOW_UNFILTERED_UPLOADS` are read from the site's constants, never assumed; a site with `MULTISITE` gets no capabilities until multisite's super admin rules are ported, so nothing fails open
- A loop of attachment parents, which PHP recurses into until the request dies, gives no status instead of taking the process down

## 2026-11-12: Request lines limited as Apache limits them

- Choice: rather than capping `cat`, `tag` and slug lists, which would serve something PHP WordPress does not, a request line longer than Apache's default `LimitRequestLine` (8,191 bytes with the method and protocol) gets Apache's 414. PHP WordPress behind Apache is never asked for more, and at that length no list comes near the 65,535 values one database query can bind
- The 414 page is Apache's without its server signature, which names Apache and the host (chosen so that HyScribe does not name itself as WordPress)
- The limit is fixed for now; making it configurable, for sites behind servers with other limits, comes later

## 2026-11-12: hs-admin brought forward

- hs-admin is started now; the remaining legacy widget slices wait. Its screens need authentication first (M4), starting with roles and capabilities
- Decision: HyScribe keeps its own login sessions and cookies, separate from PHP WordPress, so a user logs in to each separately
- Logging in needs primary mode; shadow mode stays strictly read only

## 2026-11-12: Denial of service fixes from the project review

- Rendering counts the blocks it is inside across every parse (synced patterns, post content, template parts) and renders nothing past 256, twice the parser's depth, which fits a 2 MiB worker stack. Intended difference: PHP WordPress has no such limit and runs out of memory or stack instead; a chain of synced patterns could abort the HyScribe process
- The comment template renders threads with a stack of open levels instead of recursing once per reply, finds replies through a map built once, and gives the reply link its depth from that walk, so a long reply chain takes linear time and no stack
- A `cat` list keeps each ID once before children are added, as `WP_Tax_Query::clean_query()`'s `array_unique()` does, and `tag` slugs are kept once through a set: both were quadratic on the async worker
- The server reads requests with hyper's HTTP/1 builder directly: a 30 second header read timeout (hyper's default, which `axum::serve` dropped by giving it no timer), at most 1,024 connections at once, and the listener closed as soon as shutdown starts, as `axum::serve` closed it
- Not done here: capping the length of `cat`, `tag` and slug lists, which past 65,535 bound values make the database refuse the query (a 500); it changes what PHP would serve, so it waits on a decision (since settled by the request line limit above)

## 2026-11-12: The legacy widget block

- The legacy widget block is ported now, in slices, rather than defer the classic widgets to M7.2 (classic themes), which will reuse them
- `wp_hash()` signs with `AUTH_KEY` and `AUTH_SALT` from the configuration, else the `auth_key` and `auth_salt` options. Where WordPress would generate and store a salt, HyScribe writes nothing and the signature fails, so a signed instance does not render
- A block theme registers no sidebars, so a stored widget renders only from the inactive widgets, without sidebar markup, as in WordPress
- Not ported: widget settings from before WordPress 2.8, which PHP converts and stores again when it reads them, and the `SECRET_KEY` and `SECRET_SALT` constants, which the configuration does not carry (a site setting them gets no signed instances)

## 2026-11-12: Block bindings

- Bound attributes are merged after `prepare_attributes_for_render()`, as PHP merges them, so they skip schema validation
- `replace_html()` seeks back to the first tag between selectors; HyScribe parses afresh instead, stopping where PHP's seek would keep a bail
- The post meta source returns only meta core registers for the REST API: `footnotes` on public posts and pages
- The post date block reads its bound `datetime` from the shared bindings pass, as WordPress 7.1 does, so any source can set it

## 2026-11-12: The HTML processor

- `WP_HTML_Processor` is ported for `<body>` fragments only, the one context WordPress's blocks parse in; the full document parser waits until something needs it
- Steps that cannot run in such a fragment are left out rather than ported untested: the head, frameset and after-body modes, clearing the stack back to a table context, and the adoption agency's early return for an unlisted formatting element (WordPress has no Noah's Ark clause)
- The token oracle walks 2,485 fragments through WordPress 7.1.3's processor, including inputs that exhaust the 10,000 bookmarks

## 2026-11-10: Decisions on time zones, fixtures, login links, ADRs, theme headers, CI and the RSS block

- Decision: named time zones use the `jiff-tzdb` crate, audited for `cargo vet`; goldens cover only zones and dates where its IANA release agrees with the oracle PHP's
- More fixtures: the WordPress Theme Test Data (formerly Theme Unit Test) is the next content fixture, for media and the blocks that show it. Its repository declares no licence, so it and its media are downloaded pinned and checksummed for tests and never committed
- The login/logout block links to `wp-login.php` as PHP does, and HyScribe redirects that path to `/hs-login`
- ADR 0001 accepted without minijinja: no template engine until the classic theme ADR (M7.2). ADR 0003 accepted
- The 128 `cargo vet` exemptions are accepted as the baseline; the list only shrinks from here
- Theme files get `Last-Modified` from each file's date in the pinned WordPress release and an `ETag` from its SHA-256
- CI: local gates are the check for now; the nightly GitHub run stays configured but is not relied on
- The RSS block may fetch feeds, only from an allowlist of hosts, with timeouts, size limits and non-public addresses refused (docs/SECURITY_MODEL.md)

## 2026-11-07: Decisions on embeds, core assets, password hashing and the next work

- Decision: other sites may frame embed pages, which go without `frame-ancestors`; every other response keeps `frame-ancestors 'self'`
- `wp-includes`: the pinned WordPress release is downloaded at build time and verified by its SHA-256. Whether unminified files are bundled is still open
- M2.8: the password hashing crates get `cargo vet` audits, not exemptions. To keep the audit small, bcrypt is ported from PHP's `crypt_blowfish` onto the `blowfish` crate, HMAC is written on `sha2` and phpass uses the existing MD5, which leaves three audits (`blowfish`, `cipher`, `inout`, about 4,800 lines) instead of about 60,000 lines. Refreshed imports also replace the `futures-io` and `futures-sink` exemptions
- Next: pretty permalinks, then named time zones

## 2026-11-06: Embed pages

- Embed pages are served as WordPress serves them; whether other sites may frame them is a new pending decision

## 2026-11-06: Theme files committed (in part)

- Every file of Twenty Twenty-Five but its PHP is committed, built into the binary and served at the theme's URL . Its fonts (SIL OFL 1.1) and images (CC0) are redistributed with it, as WordPress distributes them. Where `wp-includes` comes from is still open

## 2026-11-06: REST and oEmbed discovery 

- The page head prints the REST API and oEmbed discovery tags, and responses carry the REST and shortlink `Link` headers, as PHP sends them ; the RSD tag stays out while XML-RPC is off. The endpoints arrive with M5

## 2026-11-06: Footer credit

- The theme footer reads "Designed with HyScribe", linking to `https://github.com/hyscaler/HyScribe` 

## 2026-11-06: Trackbacks answered as closed

- A trackback POST gets WordPress's "Sorry, trackbacks are closed for this item." reply instead of 405, and `wp-trackback.php` is served 

## 2026-11-04: CI cost cut

- CI ran too often for its monthly budget. Pushes to `development` no longer start CI; the nightly run, skipped when `development` has not moved, is its gate, and every job has a timeout. A nightly run with changes costs about 34 minutes, most of it the 60 second fuzz run of each of the 21 targets

## 2026-11-04: HyScribe branding and asset URLs

- Output that names WordPress as the software names HyScribe instead, including the theme footer credit; database content is never modified, so the default post and commenter keep their WordPress text
- Public asset URLs match PHP WordPress exactly; the source of the files is still open

## 2026-10-30: Tag and post format archives

- The taxonomy query vars (`category_name`, `tag`, `post_format`, `taxonomy` and `term`) are routed as `WP_Query` reads them, with tag and post format archives
- The fixture database gains a sibling, `wordpress_terms`: the default install plus `reference/default-install/terms.sql`, which the head golden script also applies to the PHP oracle while it records term pages, so both sides see the same term IDs

## 2026-10-29: Posts in pages

- A post split by `<!--nextpage-->` shows its pages by the `page` var, with page links, as WordPress does

## 2026-10-29: Pages of a query of its own

- Query blocks that do not inherit the main query page by `query-<id>-page`, as WordPress pages them

## 2026-10-29: Query total block

- Ported; requests carry the main query's `found_posts`

## 2026-10-29: Read more and comment count blocks

- Ported the read more, post comments count and post comments link blocks

## 2026-10-29: Post excerpt and term description blocks

- Ported, with terms now carrying their description

## 2026-10-29: Paging and whole-page comparison

- List pages are paged as `WP_Query` pages them, and the query pagination blocks of inheriting queries are ported
- The HTTP tests now compare whole pages, status and HTML, with PHP's (41 default install pages, and 6 with one post a page); they replace the head and footer comparisons

## 2026-10-29: Elements block support

- Element colors on a block (`style.elements`) give it a `wp-elements-<n>` class and scoped rules, as `wp_render_elements_support_styles()` does; the oracles that switched it off now run with it

## 2026-10-29: Search and archive comment feeds; RSS 0.92

- A search's or archive's comment feed lists the comments on the posts it matches, and the posts of those comments stand in for the query's, as `WP_Query` does
- `?feed=comments-rss` is RSS 0.92 in WordPress, not a redirect; ported, its generator comment naming HyScribe like the other feeds

## 2026-10-29: RDF feed; RSS 0.92 redirects

- `?feed=rdf` ported, its generator agent naming HyScribe; `?feed=rss` redirects to `feed=rss2` as WordPress 7.1 does

## 2026-10-29: Fewer CI runs per push

- Request: fewer CI runs per push. A push to `development` now runs two jobs (checks and coverage) instead of seven; fuzzing and the release archive moved to pull requests, pushes to `main`, a nightly run against `development` and manual runs. Newer pushes cancel runs in progress, and documentation-only pushes start none
- The fuzz job had failed since 2026-10-28 on a wrong round-trip assertion in the `phpser_json_decode` target, now fixed

## 2026-10-29: Atom comment feeds

- The site's and each post's Atom comment feeds ported, with comment threading; replies in every comment feed now start with the "In reply to" link PHP gives them

## 2026-10-29: Atom posts feed

- `?feed=atom` ported; its `<generator>` names HyScribe as the RSS2 feed's does (`<generator uri="https://github.com/hyscaler/HyScribe" version="0.1.0">HyScribe</generator>`)

## 2026-10-29: Comment feeds

- The site's and each post's RSS2 comment feeds ported; with them every feed the default install's pages link to matches PHP apart from the generator

## 2026-10-29: The posts feed

- RSS2 posts feeds ported, byte for byte PHP's with the same caching headers and 304 replies
- Following the generator decision for the head, the feed's `<generator>` names HyScribe as well: `https://github.com/hyscaler/HyScribe?v=<version>`, in WordPress's form
- Opened: where the bundled `wp-includes` and theme assets come from, which decides how static files are served

## 2026-10-29: Comment pages

- Comment paging and the comments pagination blocks ported; with them the single post and its comment pages are byte for byte PHP's apart from the tags held back

## 2026-10-29: wp_footer(); whole pages match PHP

- `wp_footer()` ported, so 24 default install URLs are now byte for byte what PHP WordPress serves, apart from the tags held back. The emoji detection script joins the exported WordPress files

## 2026-10-29: Block style variations; every head matches

- Block style variations ported, so the single post's `<head>` matches PHP too: every default install page now matches apart from the tags held back
- Variation instances use `wp_unique_id()`, the counter other blocks share, and the instance is counted even when its stylesheet is empty, as in PHP

## 2026-10-29: Page head ported; the generator names HyScribe

- `wp_head()` ported for block themes: every default install page's `<head>` matches PHP apart from the single post (block style variations come next) and the tags held back
- Decision (part): the generator tag says `HyScribe <version>` instead of `WordPress 7.1.3`. The REST, RSD and oEmbed tags stay out of the head until a decision is made
- PHP's script module sorting recurses forever on a dependency cycle; HyScribe treats a cycle as a missing dependency

## 2026-10-28: Avatars; render uses sha2

- Avatars need `hash( 'sha256', $email )`. `hyscribe-render` now depends on `sha2` 0.11, which `sqlx-mysql` already brings into the binary under an existing `supply-chain` entry, so no crate was added to the tree
- Users are read with their login, email address and first and last names; the email address is only hashed for the Gravatar URL and never printed

## 2026-10-28: wp_kses_post() ported; block parser limits

- `wp_kses_post()` ported with both default `pre_kses` filters, which parse and serialize block markup, so `serialize_blocks()` came with it. 3,236 inputs (theme markup, the fixture's posts, hostile markup, random fragments) match PHP byte for byte
- WordPress filters comments and invalid declarations again until they stop changing; the port bounds that by depth and a work budget and drops a token past either. Limits of `$allowed_html` that no core list uses (`maxlen` and similar) are not ported and reject the attribute
- Stress testing found two exhaustion paths in the block parser that PHP shares. Every unclosed block copies the rest of the document (quadratic: PHP dies at its 128 MB memory limit at about 2,000 openers), and deep nesting overflowed a 2 MiB worker stack at 10,000 levels, which would abort the whole server. Decision under ADR 0006: the parser returns no blocks past 128 levels of nesting or 64 MiB of copied text. PHP still renders nesting that deep, so this is a deliberate difference on hostile input only (listed in COMPATIBILITY.md); real posts nest about ten deep

## 2026-10-28: Front end writes as PHP WordPress makes them; ADR 0009 accepted

- Decision: HyScribe emulates PHP WordPress exactly, including the writes it makes on page views: the navigation fallback's `wp_navigation` post, transients, theme mods and `category_children`. Each write is ported with the code that makes it and checked against PHP on the fixture database
- ADR 0009 accepted: rendering reads site data through render's `Site` trait, implemented over `hyscribe-db`
- Since the front end now writes, the `Site` trait will gain write methods where those writes are ported, and the database connection needs write access for them

## 2026-10-28: First dynamic blocks; rendering reads through a Site trait

- ADR 0009 (Proposed): dynamic blocks read the database while rendering, so `hyscribe-render` defines a synchronous `Site` trait and stays database free; `hyscribe-http` will implement it over `hyscribe-db` from a blocking task. Posts move to a dependency free `hyscribe-model` crate both sides share
- Block supports, the site title and tagline, and the post title and date blocks match PHP WordPress on their goldens
- Date formatting ports every PHP format character; http's partial date formatter and private permalink builder now use render's
- Known gaps recorded in PROGRESS.md: named time zones, pretty permalinks, the full `strtotime()` grammar

## 2026-10-28: kses and theme.json merged; lean review, second round

- Merged `hyscribe-kses` (WordPress escaping, entity handling, protocol and CSS filtering) and `hyscribe-theme-json` (global settings, styles and stylesheet), each with PHP goldens and no surviving mutants
- The review found ports duplicated across crates as they were written in parallel. Pruned: one PHP array key lookup (`Value::get_str`, `get_path`, `Key::from_php_string`), one `_wp_to_kebab_case` (theme-json), one `unhex` test helper (testkit), one run of the style engine golden, PHP's casts in one module (`hyscribe-phpser::cast`, with its own plain PHP golden), and the unused `blocks.json` export
- Two behaviour fixes fell out of it: `(string)` of a float in render now uses PHP's precision of 14, and the registry's numeric string check accepts vertical tab as whitespace, as PHP does

## 2026-10-28: Clean admin and login URLs; wp-admin and wp-login.php redirect

- Decision: HyScribe's URLs have no `.php`. The login screen is `/hs-login` and admin screens are `/hs-admin/<screen>` (`/hs-admin/edit?post_type=page`). The WordPress forms are kept for backwards compatibility only: `/wp-admin/<screen>.php` and `/wp-login.php` redirect to the clean URLs with the query kept, and HyScribe URLs written with `.php` get a permanent 308. Old-style front end URLs (`/?p=1`) stay as WordPress serves them when a site has clean URLs (pretty permalinks) turned off
- The redirects are 307 (temporary): browsers do not cache them, so switching a site back to PHP WordPress restores its own admin at once, and a POST to `wp-login.php` stays a POST
- Decision, confirmed against a `/hs-content/` alternative: `/wp-content/...` paths stay exactly as they are, with no redirect, so stored content, indexed image URLs and switching back keep working. `/wp-content/` and `/wp-includes/` are never redirected or rewritten; this also fixes the trailing-slash canonical redirect, which would have touched them

## 2026-10-27: Theme rendering groundwork, ported in parallel

- Matching Twenty Twenty-Five byte for byte needs about 25 dynamic blocks, block supports, the HTML tag processor, the theme.json engine and global stylesheet, the formatting functions and kses. The separable ports run in parallel, each on its own branch and crate with PHP goldens, and are reviewed before merging
- Merged: `wptexturize` and `convert_smilies` (1,414 PHP cases). In WordPress 7.1.3 smilies become emoji characters; only `:mrgreen:` is an image, so its base URL is a parameter
- Theme patterns are PHP; the theme port stores them run once into block markup, so HyScribe never runs PHP

## 2026-10-27: Lean code review, first round

- Direction: keep the code clean, with an independent review for unused and duplicated code after every round (CLAUDE.md working rule)
- First review found no dead code or unused dependencies; pruned the duplicates it found: one fixture database config in `hyscribe-testkit`, one `Prefix` type in `hyscribe-config` (the prefix rule is now enforced by the type at load time), test-only `Db::option` and `Db::prefix` removed, `encode_into` private, a duplicate `home` field removed, stale `.gitignore` lines removed
- Its other gap: request query parsing had no fuzz target. The parsers moved to `hyscribe-http::query` and gained the `http_query` target
- Not pruned: `cargo-vet` exemptions at older versions are used together with imported delta audits; kept, as `cargo vet prune` confirms

## 2026-10-27: Archives on the default install

- Search, category and date archives match PHP WordPress on status and title for every probed URL: 28 of 29 default install URLs now match or differ as intended
- List queries are built from fixed SQL fragments with bound values (`hyscribe-db::PostQuery`), using WordPress's own ordering without extra tiebreaks, so tied posts come back in the order MariaDB gives both

## 2026-10-27: Differential harness and canonical redirects

- PHP WordPress runs in Docker against the same fixture database (`reference/default-install/php.sh`), and `reference/diff/compare.sh` reports per URL whether status codes and titles match
- First report on the default install: 15 of 19 URLs match or differ as intended
- Intended difference: `?author=N` gives 404, because author archives give away login names (docs/SECURITY_MODEL.md)
- Plain permalink canonical redirects match PHP WordPress, including its quirk that any path gains a trailing slash and then shows the home page

## 2026-10-27: First drop-in run against the default install

- `hyscribe start` serves the default install fixture from MariaDB, read only: home page, `?p=1`, `?page_id=2`, 404 for drafts and unknown URLs. The static musl release archive does the same in the CI smoke test
- New crate `hyscribe-http` (axum), with security headers on every response and no error details shown to visitors
- `WP_HOME` in `.env` overrides the stored `home` option, as the WordPress constant does, so a copy of a site can be tried on another address
- An unreachable database is reported after 5 seconds instead of sqlx's default 30
- `cargo-vet` exemptions now 118, for the tokio and axum crates of the ADR 0001 stack, pending review

## 2026-10-27: Drop-in against the default install comes first

- Direction: the first goal is to point HyScribe at the default WordPress install's database and see it run. Work on further parsers pauses for this slice
- The slice uses the stack ADR 0001 proposes (tokio, axum, sqlx); ADR 0001 stays proposed until reviewed
- `hyscribe-db` reads options and posts read only. sqlx 0.9 refuses unaudited dynamic SQL, so the one place that inserts the validated table prefix is the only `AssertSqlSafe` in the code
- `cargo-vet` exemptions grew from 39 to 114 crates for the sqlx tree, recorded here and in the security model as pending review

## 2026-10-27: Block parser and json_decode

- `hyscribe-render::blocks::parse_blocks` ports `WP_Block_Parser`, including what it does with malformed input (unclosed blocks spill into the output, a stray closer turns the rest into HTML, PHP's `empty()` drops `"0"` between blocks)
- The delimiter regex is matched by hand. The `attrs` capture includes the whitespace after `}`, and PCRE's `\s` includes `\v` and `\f`, which JSON rejects, so such attributes are `null` in PHP and in HyScribe
- A failed attribute scan is remembered, so many unterminated delimiters cannot make parsing quadratic (PCRE would hit its backtrack limit instead)
- `hyscribe-phpser::json_decode` reproduces `json_decode($json, true)`, including integer-like keys, repeated keys, floats for large integers and the 511 level nesting limit
- Password hashing (M2.8) is paused: its crates have no imported `cargo-vet` audits, a supply chain decision

## 2026-10-27: wp-config.php reader

- `hyscribe-config::wpconfig` reads `define()` calls and `$table_prefix` from an existing site's `wp-config.php` without running PHP. Only single literals are read; computed values (`getenv`, concatenation, constants) are reported with their source text so the wizard can ask for them
- A `define()` inside a block or after `||` is marked conditional, since PHP may skip it
- `DB_HOST` is split exactly as `wpdb::parse_db_host` does, including its PHP `empty()` quirks (`db:0` has no port)
- PHP is the oracle: `reference/wpconfig/golden.sh` runs every corpus file in PHP and calls the real `wpdb` method. The corpus excludes GPLv2-only files (the official Docker image's config), per ADR 0004

## 2026-10-27: db_version floor

- The supported `db_version` floor is 61833, read from a WordPress 7.0.0 install; 7.0.0 joins the default install fixtures. 7.0.7 and 7.1.3 report the same value, so a `db_version` alone cannot tell 7.0 and 7.1 apart

## 2026-10-27: Service commands and release pipeline

- `hyscribe-service`: the running server holds an exclusive lock on `run/hyscribe.pid` for its whole life. Holding the lock is what "running" means, so a stale pid file never blocks a start and a recycled pid is never signalled. No `unsafe`: signals and the user id go through `rustix`, signal handling through `signal-hook`
- `start`, `service start` and `service restart` refuse to run as root; `hyscribe` with no command means `start`
- Release archives are built by `scripts/package.sh` and are byte for byte reproducible; signatures are GitHub build provenance attestations (Sigstore), verified with `gh attestation verify`
- Boot autostart stays the crontab approach until a decision is made

## 2026-10-27: Implementation plan and landscape review

- Password hashing moves forward to M2, because the new-site installer creates the admin user
- [docs/LANDSCAPE.md](docs/LANDSCAPE.md): no other project serves an existing WordPress database without PHP. Automattic's wordpress-rs is a REST client and becomes a conformance suite for M5; Cloudflare's EmDash is the closest competitor and its plugin capability model is input to the extension runtime decision

## 2026-10-27: M1 started, hs-admin emulates wp-admin

- [ADR 0008](docs/adr/0008-hs-admin-emulates-wp-admin.md): the dashboard is hs-admin and emulates `wp-admin` as closely as possible (screens, file names, markup, CSS classes) under `/hs-admin/`, with `/wp-admin/` redirecting there. Settles the admin question; new goal G7 and success criterion S8. See [docs/ADMIN.md](docs/ADMIN.md)
- The first test target for every layer is a default WordPress install. Fixtures for WordPress 7.0.7 and 7.1.3 built by `reference/default-install/build.sh`; both report `db_version` 61833
- M1 started: Cargo workspace, CI gates, `hyscribe-phpser`, `hyscribe-config`, `hyscribe-testkit` and the `hyscribe` binary (`version`, `config check`), all at 100% line and region coverage
- PHP float formatting matches PHP 8.4 for 4,000+ values, including round-half-even ties where Rust's own formatting differs
- Nesting depth for serialized data capped at 128 to bound recursion
- Default `BIND_HOST` is `127.0.0.1` and default `MODE` is `shadow`, so a fresh configuration exposes nothing and writes nothing

## 2026-10-26: Full test coverage

- [ADR 0007](docs/adr/0007-full-test-coverage.md): the entire application is held to full test coverage, 100% line and region coverage (branch coverage once the stable toolchain supports it), plus mutation testing so the tests are proven to catch defects
- Coverage can never decrease; exclusions are attributed, justified and reviewed
- Gate active from the first line of code in M1 and part of every milestone exit; also required for every port and listed as a release blocker

## 2026-10-26: Security contact

- Vulnerability reports go to GitHub Security Advisories or security@hyscribe.com

## 2026-10-26: Security is the first priority

- [ADR 0006](docs/adr/0006-security-first.md): security ranks above data compatibility, behaviour compatibility, performance and convenience
- Added `SECURITY.md` (reporting policy) and [docs/SECURITY_MODEL.md](docs/SECURITY_MODEL.md) (threat model, controls, secure development lifecycle, release blockers)
- New goal G0 and success criterion S0; security baseline moved into M1 and a security gate added to every milestone exit
- Attack-prone WordPress behaviours (XML-RPC, pingbacks, user enumeration) off by default with opt-in
- Ports must never reproduce the vulnerabilities of the plugins they replace

## 2026-10-26: Vision and rationale published

- [docs/VISION.md](docs/VISION.md) records why HyScribe exists: PHP runtime vulnerabilities (PHP2Shell, CVE-2026-109618 and CVE-2026-109619), plugin ecosystem vulnerability growth, agent-driven discovery and exploitation, and PHP performance and operations costs, each mapped to a HyScribe design answer
- Every factual claim was checked against primary sources on this date and is cited in the document
- ADR 0004 reduced to the accepted license decision; extension and contribution terms will be published when decided

## 2026-10-26: Self-contained installation folder

- Everything an installation uses lives in the `hyscribe/` folder in plainly named subfolders: `plugins/<slug>`, `themes/<slug>`, `languages/`, `uploads/` (new sites), `packages/`, `reports/`, `cache/`, `logs/`, `run/`
- Plugin and theme folders are named after the WordPress slug they replace, so `active_plugins`, `template` and `stylesheet` keep resolving the same way
- WordPress URLs (`/wp-content/plugins/...`, `/wp-content/themes/...`, `/wp-content/uploads/...`) are preserved and mapped onto those folders
- Exception: an existing site's media library stays in its original `wp-content/uploads`, to keep the switch back to PHP WordPress safe
- Source repository uses the same names: first-party ports under `plugins/` and `themes/`

## 2026-10-26: Single binary distribution

- Primary deployment is a `hyscribe-latest.tar.gz` archive with one static binary that runs itself as a service, the WordPress `latest.tar.gz` experience without PHP or a web server. See [ADR 0005](docs/adr/0005-single-binary-distribution.md) and [docs/DEPLOYMENT.md](docs/DEPLOYMENT.md)
- Docker kept as an optional distribution only
- Configuration moves from the draft `hyscribe.toml` to `.env` next to the binary
- `wp-includes` assets will be bundled in the binary 
- Wizard gains a new site path and a one-time access secret for the browser flow
- New pending decisions: boot autostart, self-update, later platforms

## 2026-10-26: Toolchain baseline

- Rust stable 1.99+ with clippy and rustfmt
- Targets `wasm32-wasip2` (extensions, ADR 0002) and `x86_64-unknown-linux-musl` (static release binaries, ADR 0001)

## 2026-10-26: License and WordPress version floor

- License decided: AGPL-3.0-or-later, official text added as `LICENSE`. Confirmed compatible with WordPress, which is GPL-2.0-or-later, and with WordPress databases (data and schema carry no license obligation). See [ADR 0004](docs/adr/0004-licensing.md)
- Consequence: plugins and themes licensed GPLv2-only cannot be ported without relicensing; the scanner reports them as "license blocked"
- Minimum supported WordPress version set to 7.0 for reading and writing
- New pending decisions: extension license boundary, contribution terms

## 2026-10-26: Project inception

- Repository created; work happens on the `development` branch, `main` stays empty until the first reviewed merge
- Goal set: a Rust drop-in replacement for WordPress with 100% backwards compatibility for databases and `wp-content` files
- Core requirements captured in [GOALS.md](GOALS.md):
  - single binary with a first-run setup wizard for database connection details
  - automatic detection of what works and which plugins or themes are missing
  - plugins and themes as Rust packages
  - WordPress plugins and themes ported to Rust by AI agents
- Planning documents drafted: goals, roadmap, architecture, compatibility contract, wizard, extension model, porting pipeline, testing, risks
- Proposed (not yet accepted) architecture decisions recorded in [docs/adr/](docs/adr/):
  - ADR 0001: Rust stack (tokio, axum, sqlx)
  - ADR 0002: WebAssembly components as the extension runtime
  - ADR 0003: Database compatibility contract (no core schema changes)
