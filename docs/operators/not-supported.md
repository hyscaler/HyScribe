# Not supported yet

HyScribe answers `501 Not Implemented` where it reaches something it does not handle yet, rather than guess at what PHP WordPress would do. A 501 never writes anything. Where it would be empty, a page view gets a short page that says so, never cached, with a link back, so a browser shows it instead of saving an empty file; what scripts read (the REST API, `admin-ajax.php`, `async-upload.php`, XML-RPC and `wp-cron.php`) keeps its empty 501, and a 501 with a body of its own, such as a REST error's JSON, is left as it is. This page groups what answers 501 today, and the other gaps an operator should know before moving a site.

A 501 is a reason to keep PHP WordPress at hand: whatever answers 501 in HyScribe still works there, on the same database.

## The site as a whole

- **Search and replace:** `hyscribe search-replace` covers the columns of WordPress's own tables only; the tables of a PHP plugin are refused, and no dump is made first, so take a database backup before `--apply`.
- **Themes:** the block themes Ipsum, Twenty Twenty-Two, Twenty Twenty-Three, Twenty Twenty-Four and Twenty Twenty-Five are built into the binary, and Appearance > Themes switches between them as PHP does. Theme packages installed in `hyscribe/themes/` are listed there too with the headers of their `style.css`, and switching to and from one carries menus and widgets over as PHP does; one installed but not yet approved says on the Themes screen what activating it allows, as the Plugins screen does for a plugin. A theme package is installed with `./hyscribe theme install <file>` when its signature `<file>.minisig` verifies against the registry's key list or a key in `EXTENSION_TRUSTED_KEYS` (or with `--unsigned`), and removed with `./hyscribe theme delete <id>`, which refuses the active theme and its parent; installing never activates, themes are never fetched from the hosted registry, and neither command writes to the database. A site whose active theme is none of these is served with Ipsum, as WordPress 7.2 falls back to its default theme. The block editor (Add Post, Add Page, Edit Post, Edit Page) opens and saves on such a site with Ipsum's settings, styles, templates and patterns, and writes no global styles post or theme mods for Ipsum; the site's own `template` and `stylesheet` options are kept, so that switching back to PHP finds its theme. The Site Editor stays refused on such a site, with a page that says why, as its saves would go to Ipsum instead of the site's theme. Child block themes resolve over their parent as PHP does, but a release builds in no child theme, so a site's own child theme is served as Ipsum too. Classic themes are served only when rebuilt as theme packages with the SDK ([ADR 0023](../adr/0023-classic-themes.md)); a theme's PHP files are never run, and no classic theme package is built in. The templates, template parts, navigation menus and global styles saved in the site editor are used in place of the theme's files, as PHP does
- **Plugins:** WordPress's PHP plugins never run, so their shortcodes, blocks, routes and admin screens are missing. HyScribe's own extension runtime runs plugins ported to it: an extension is a sandboxed WebAssembly package, installed by name from the hosted registry at `https://registry.hyscribe.org/` with `./hyscribe plugin install <name>` (with `HTTP_OUTBOUND=on`; `./hyscribe plugin update` keeps it current), or from a local `.hyx` package with `./hyscribe plugin install <file>` when its signature `<file>.minisig` verifies against the registry's key list or a key in `EXTENSION_TRUSTED_KEYS` (or with `--unsigned`), and removed with `./hyscribe plugin delete <id>`. The registry's key list is signed by a root key compiled into the binary. Eleven popular plugins are ported in part and published in the registry, and can be browsed at the HyScribe Extensions Library, https://extensions.hyscribe.org/; each lists what of its plugin it covers, and the rest of that plugin is missing. The Plugins screen lists the site's plugins as PHP does (an active plugin whose files are gone is reported on the first view and deactivated, as PHP does, so the next view no longer names it), each installed extension as the plugin it stands in for, and activates and deactivates installed extensions. With `EXTENSION_BROWSER_INSTALL=on` (off by default), administrators can also install a plugin from Add Plugins, from the registry or by uploading a signed package, after confirming with their password ([configuration.md](configuration.md)); Add Plugins' search works when submitted, but its search as you type is not supported yet. The same switch lets administrators delete an inactive extension from the Plugins screen, after confirming with their password; updating an extension, and deleting a theme, stay on the command line, as under WordPress's `DISALLOW_FILE_MODS`
- **Uploads:** every type in WordPress's default allowed list can be uploaded through hs-admin and the REST media route, images with their sizes made (JPEG, PNG, GIF and WebP; AVIF, BMP and HEIC are kept without sizes). PDFs are kept without preview images (PHP renders them through Ghostscript), MP3 files are read with their tags and cover pictures, MP4, M4A, M4V, QuickTime and 3GPP files with their cover pictures, and Word, Excel and PowerPoint 97 to 2003 files upload. Still 501: the metadata of Ogg, FLAC, ASF, Matroska, AVI and FLV files, MP3, MP4 and old Office files with unusual structure (listed in ADR 0020), bytes whose type PHP's libmagic would call `data`, the async uploader's long answer and the old uploader's media item forms (`async-upload.php` with `fetch` other than 3; Add New Media's own `fetch=3` is answered), a REST upload whose sizes would leave the attachment's folder and a custom `upload_path`. Images over the size threshold are scaled and rotated photos turned as PHP does (`-scaled`, `-rotated`). The block editor's image tools (crop, flip and turn, `POST /wp/v2/media/<id>/edit`) edit JPEG, PNG, GIF and WebP images kept in the uploads folder or a bucket and save the result as a new attachment; a turn by an angle that is not a quarter turn gets the canvas Imagick makes for it, on transparent black (so a JPEG shows black corners, as PHP's), with pixels close to PHP's and not equal. Still 501: an edit of an AVIF or HEIC image and of an image the uploads do not hold (PHP reads it by its URL). Everything under `uploads/` is served, shown in place for images, audio, video, PDF and text and sent as a download otherwise. Elsewhere under `/wp-content/` and `/wp-includes/` only the files built into the binary are served: WordPress's `wp-includes` and the four built-in themes
- **The classic image editor:** `IMAGE_EDIT_OVERWRITE` is ignored (every save writes a new `-e<time>` file, as PHP does without the constant), a history of more than 64 KiB or 32 passes over the image answers 501, and the filters `image_editor_save_pre`, `wp_save_image_editor_file` and `wp_update_attachment_metadata` do not run on its saves. The pixels of an edited image can differ from PHP's by the encoder, not by size or type
- **Scheduled tasks:** in primary mode HyScribe runs WordPress's seven core jobs (publishing scheduled posts, emptying the trash, deleting expired transients, old auto-drafts and personal data exports, failing stale privacy requests, and the weekly Site Health check, whose counts fill the Dashboard widget and the Status tab before anyone opens it) and the events of active HyScribe extensions. Events of PHP plugins and the update checks stay in the `cron` option until PHP WordPress runs its cron again (see [maintenance.md](maintenance.md))
- **Mail:** sent only through an SMTP relay named by `SMTP_HOST` ([configuration.md](configuration.md#mail)); without one none is sent and users cannot reset their own passwords. Sent: password resets (lost password form, Users list, Edit User), new user notices (Add User, and the registration form's, to the admin and to the user with a link to set a password), the profile's email change confirmation, the admin email confirmation and change notice, comment notices, and the password and email change notices of a user's update (Edit User, the profile, REST). Also sent: the notice to the admin that a personal data request was confirmed, the export ready mail and the notice of an erasure. Not sent yet: the confirmation request of a new personal data request (its action answers 501). Mail is never received: Settings, Writing does not show Post via email and keeps its stored options as they are Extensions granted the mail hooks (`wp_mail`, `pre_wp_mail`, `wp_mail_from`, `wp_mail_from_name`, `wp_mail_content_type`, `wp_mail_charset`, `wp_mail_succeeded`, `wp_mail_failed`) hear the comment notices, the notices of a user's or the site's change and their own mail; a message that carries a key or a link (password resets, set-password links, email and admin email confirmations, personal data exports) fires only the four sender filters, so no extension reads or edits a key. `phpmailer_init` is not offered, as its argument is PHPMailer's object (`pre_wp_mail` replaces the transport), a filter's attachments and embeds are dropped, `wp_mail_from` does not change the sender's address (always `MAIL_FROM`'s) and the emoji conversion of core's own `wp_mail` callback is not run. The `to` and `headers` of an extension's own mail reach the filters as joined strings where PHP passes the lists it was given
- **Outbound fetches:** off unless `HTTP_OUTBOUND` is set ([ADR 0019](https://github.com/hyscaler/HyScribe/blob/main/docs/adr/0019-outbound-http-client.md)); until then an uncached embed stays as its link, the RSS block shows its error (with fetches on it still reaches only the hosts of `RSS_ALLOWED_HOSTS`, empty by default, and so do the redirect hops of a feed or an embed; embeds reach WordPress's oEmbed providers and `EMBED_ALLOWED_HOSTS`) and link previews in the editor (`url-details`) answer 501
- **Multisite:** refused at start
- **XML-RPC, `wp-cron.php` and WordPress's other PHP files:** not served
- **A POST to a front end page:** answered 405
- **Database client certificates:** not supported; TLS is used when the server offers it, and `DB_SSL_MODE` and `DB_SSL_CA` require it or check the server's certificate

## Front end

- `?rest_route=` given as an array answers 501
- Attachment pages asked for by their name are not routed yet
- A logged in user sees private posts, drafts and previews, the toolbar, the comment form (the "Logged in as" line, its nonces and, where HyScribe's `DISALLOW_UNFILTERED_HTML` allows it, the unfiltered HTML one), the Edit link of each comment they may edit, the reply links and their own held comments as PHP WordPress shows them, on the single posts and pages of Twenty Twenty-Five and Ipsum and in the legacy comments block's list, which a classic theme's `wp_list_comments()` shares. A page shown to a logged in user is never kept in the page cache or sent with public cache headers. A classic theme's own whole pages are not recorded against PHP for a logged in user
- Author archives are off unless `AUTHOR_ARCHIVES=on` ([configuration.md](configuration.md)), and while off hs-admin leaves out its links to them (the Users list's View, Edit User's View User); with it on, an author combined with any query var but `paged` and `feed`, such as a search, a date, a term or a post (`?author=1&s=x`, `?author=1&m=2026`, `?author=1&cat=1`, `?p=1&author=1`), still answers 404, and a classic theme's `is_author()` naming an author answers 501
- A classic theme's `paginate_links()` and `the_posts_pagination()` under `/index.php/` permalinks answer 501; their previous and next links are served

## Login (`/hs-login`)

`wp-login.php` redirects to `/hs-login`. Login, logout, the lost password form, the reset password form, the password form of a protected post, registration (when Settings, General allows anyone to register) and the confirmation link of a personal data request work in primary mode, and so does logging in again from the "session expired" dialog inside hs-admin (the page of `wp-login.php?interim-login=1`, which answers a login with its own page and sets the same session and cookies as the ordinary form, under the same limits, and which only a page of the same site may frame); the reset and welcome links go out only when mail is set up. Registering takes the same turn and place as a password check under the login limits, so a flood of registrations from one address is answered as a failure to register, and the mail with the link to set a password counts against the reset mail limits. The password form of a protected post sets the `wp-postpass_` cookie with the hash of whatever was typed and redirects safely, as PHP does, without checking the password; the hash takes the same turn and permit as a password check, so a flood of them is answered 503. The cookie is also `HttpOnly` and `SameSite=Lax`, which PHP's is not, and a redirect target the site refuses falls back to `/hs-admin/` where PHP's goes to `/wp-admin/`. A classic theme's `comments.php` on a password protected post is not served, with or without the cookie, and answers 501. A visitor with a cookie that verifies is shown the post's content, excerpt and comments, and the page is never kept in the page cache or sent with public cache headers. These answer 501:

- Every action sent by POST but logging in, the lost password and reset password forms and registration
- An unknown `action`, and the confirmation link of a request whose action is neither an export nor an erasure
- A registration form with an array as `redirect_to`, which makes PHP fail after it writes

## Comments (`wp-comments-post.php`)

Posting a comment works in primary mode, with comment paging on or off, from a URL-encoded or a `multipart/form-data` body, and the commenter cookies (`comment_author_*`) fill the comment form and show a visitor their own held comments, as WordPress does. These answer 501:

- A multipart body whose parts HyScribe's reader cannot take
- A `redirect_to` sent as an array

## hs-admin screens

`wp-admin/<screen>.php` redirects to `/hs-admin/<screen>`. hs-admin works in primary mode only. These screens are served:

- Dashboard
- Posts and Pages lists, revisions
- The block editor, for writing and editing posts and pages (`post-new`, `post?action=edit`); its saves go through the REST API
- The Site Editor's page, for administrators; its saves of templates, template parts, patterns and global styles go through the REST API (see below)
- Media Library and Add New Media File, with uploads, attachment edit
- Comments list, comment edit
- Categories, Tags, term edit
- Users list, Add User, Profile, Edit User
- Settings: General, Writing, Reading, Discussion, Media, Permalinks, Privacy
- Appearance: Themes, Menus (for a theme that registers menu locations or sidebars) and, for a classic theme, Widgets (without its accessibility mode)
- Tools, Import, Export, Site Health (the Status tab with HyScribe's own six checks, and the Info tab; its Ajax checks for reaching wordpress.org, background updates, loopback requests and directory sizes answer an error, as HyScribe has no such test), Export Personal Data, Erase Personal Data, Themes (the list, and activating a built-in or installed theme), Plugins (the list, and activating and deactivating installed extensions)
- Profile and Edit User also when the site is reached over HTTPS, with the application passwords list
- Updates, refused as PHP refuses it (no user holds `update_core`)

Everything else answers 501, notably:

- Appearance screens other than the Themes list, Menus, the classic Widgets screen (without its accessibility mode), the Site Editor and the Font Library, the Customizer; hs-admin offers no links to them (Patterns, Add Theme, Customize, a classic theme's Header and Background), so its menus, toolbar, Themes screen and welcome panel leave out what PHP WordPress shows for them
- The Menus screen's `nav-menu-data` field spreads at most 100000 fields into the form, and a field whose name nests more than 64 levels is dropped, where PHP spreads them all; a menu of some thousands of items posts about a dozen fields each
- Themes and Import given other arguments (importing), and Export given arguments without `download`; Export's download answers, for all content, posts, pages and media with the screen's filters, but not with the hooks plugins attach to `export_wp()` (the `the_content_export` and skip filters, the file name filter)
- Any form sent as `multipart/form-data` other than an upload

## hs-admin actions

Ported, through the same checks as PHP:

- Screen Options
- Posts and pages: Quick Draft, Quick Edit, bulk edit, trash, restore, delete, empty trash, restoring a revision, the edit lock
- Comments: approve, unapprove, spam, trash, delete, reply, Quick Edit, the comment edit screen, bulk actions
- Categories and tags: add, edit, Quick Edit, delete, bulk delete
- Users: add, edit, profile, change role, delete with reassignment, password reset, log out everywhere
- Settings screens' saves, the permalink structure, creating the privacy policy page
- Dashboard: welcome panel, box order and closed boxes, hidden columns, admin color scheme
- Media: uploads, the attachment edit screen's save, attach and detach, delete
- Themes: activating a built-in or installed theme
- Menus: creating, renaming and deleting a menu, saving its items and locations, and the Ajax actions that add items and search the boxes
- Widgets (classic themes): saving, adding, moving and deleting a widget, with or without JavaScript, and Clear Inactive Widgets
- Plugins: activating and deactivating an installed extension
- Tools: carrying out a confirmed personal data request, the export with its file and mail and the erasure

Every other action answers 501 once its permission and nonce checks pass, for example the personal data screens' own forms (adding, resending, completing or deleting a request), saving a post from the classic `post.php` form, adding an existing user, theme actions other than activating a built-in or installed theme, and every Customizer request.

## REST API (`/wp-json/`)

Ported writes: posts and pages (with the block editor's saves and autosaves), templates and template parts, global styles, navigation menus, synced patterns, categories and tags, settings, comments and users. Reads are ported for most core routes. These answer 501:

- **Routes:** fonts, plugins, block and pattern directories, application passwords, site health, media post processing, template and global styles revisions, widget types' encode and render
- **Batch requests:** a batch with any request HyScribe does not port, or one to the sidebars or widgets while they would be stored
- **oEmbed:** the proxy for any URL but this site's own posts (it would fetch), and an answer PHP cached; the provider for a pretty permalink URL other than `?p=`, `?page_id=` or `?attachment_id=`, for an attachment, or for a post with a featured image
- **Sidebars and widgets:** while `retrieve_widgets()` would store the sidebars' widgets, as on a fresh install whose widgets came from a classic theme (PHP stores them on the first read; open the Widgets screen in PHP WordPress once), the edit context of any widget but the block widget, and every write
- **Writes:** menu items over REST, revision deletes, a custom template created from the editor
- **Inside the ported writes:** deleting an attachment whose logo is the last of the theme's mods while a Site Logo is stored, or whose theme has a random header image or a header or background image URL that `esc_url_raw()` would change (the other logo, header image, background image and Site Logo of a deleted attachment are removed as PHP removes them, and the site icon is left as PHP leaves it); `meta` and note statuses that PHP refuses only after writing, a new password for one's own user, content that embeds a page of the site itself (below), pattern meta that PHP refuses only after writing, autosave `meta`, reverting a template that has no customised post or theme file, text the database refuses
- **Embeds of the site's own pages:** reading or saving a post in which the address of one of the site's own pages stands alone on its line, in a paragraph of its own or in `[embed]`, unless PHP WordPress has already cached that embed; the front end shows the address as it is. Core's shortcodes, players, playlists, RSS, login and comment blocks and duotone are rendered as PHP renders them, and so are other embeds from the hosts in `EMBED_ALLOWED_HOSTS` ([Security](security.md)). A provider that redirects to a host outside that list leaves the address as it is, as a post on Twitter not yet cached does until `publish.x.com` is added
- **Arguments:** `after`, `before`, `modified_after`, `modified_before`, `meta`, `wp_pattern_category`, taxonomy queries with `include_children`, `operator=AND` or `tax_relation=OR`, hierarchical term queries
- **Bodies:** `multipart/form-data`
- **The index:** `/wp-json/` and the namespace indexes list only the routes HyScribe serves (and those an extension registers), so the routes of the list above are left out of them, and `authentication` stays empty on HTTPS, as the application passwords' authorization screen is not served
- **Extensions' own types:** `/wp/v2/types` and `/wp/v2/taxonomies` list the post types and taxonomies active extensions register with `show_in_rest`, but their items and terms (`wp/v2/<rest_base>`) are not served
- **Other reads:** `author_ip` on comments, block patterns, global styles with background images, dynamic blocks in the block renderer not yet checked against PHP, `url-details` while `HTTP_OUTBOUND` is off, `_fields` on templates, some `_embed` answers

Visitors cannot post comments through the REST API, as in a default WordPress install.

## Shadow mode is not a 501

In shadow mode a write that HyScribe does handle is refused with `403` and a message that the site is read only; the login screen says so and logs nobody in. Something not ported still answers 501 first.
