# 0036: Posts of other types, written for the person using an extension

- Status: Accepted (2026-12-30)
- Date: 2026-12-24, amended 2026-12-25 (changes of such posts, and the terms of other extensions' taxonomies)

## Context

An extension's `posts::insert` writes posts of the types it registered itself, and pages in `activate` and `upgrade` (SDK 0.6 and 0.8). A utility plugin has no types of its own: a duplicator copies a post, a page or a product of a plugin it knows nothing about, and the same holds for bulk editors and importers. Duplicate Page and Post Duplicator are the cases that came up.

`wp_insert_post()` checks no capability in PHP: the plugin does, in the action that calls it (`current_user_can( 'edit_posts' )` and a nonce). A port cannot be left to that. The host runs the extension's code, and an approved extension that could insert any post as any user would reach every type the site has, drafts and private posts included, in the background if it wished. So the rule is the other way round: the host checks, for the person who made the request, what that person's own screens and REST routes would check, and the manifest names each type.

## Decision

An extension that asks for it may insert, and read the source of, posts of types it did not register, for the person who is using it, and only as far as that person could do the same by hand.

### The grant

- `[capabilities] other_posts = ["post", "page", "product"]` names each type one by one. There is no wildcard, a name is the characters of a post type's name (lowercase letters, digits, `_` and `-`, at most 20), at most 16 are named, and a type of its own (`[capabilities] post_types`) is not named again
- Types that hold files, menus, templates, the site's settings or other people's requests are never granted, whatever the manifest says: `attachment`, `revision`, `nav_menu_item`, `wp_template`, `wp_template_part`, `wp_global_styles`, `wp_navigation`, `wp_block`, `wp_font_family`, `wp_font_face`, `customize_changeset`, `oembed_cache`, `user_request` and `auto-draft`
- Each type is an item of the site's decisions, `capabilities.other_posts:<type>`, approved or refused on the Permissions screen and on the command line like any item. It is shown unchecked while pending (a careful item), worded as "<type>: reads the <type> posts the person using it may edit, with their custom fields, and creates new <type> posts as that person could (their permission to create, publish and assign authors and terms, their HTML filtering), in a request they make; never for a visitor or in the background". A refused type behaves as a type that was never named: the write answers `denied`
- The grant needs `[capabilities] post_writes` to name the kind of request (`rest`, `page` or `admin`), as writes of an extension's own types do, so the owner decides where the extension may write at all

### The grant to change them (SDK 0.10)

- `[capabilities] change_posts = ["post", "page", "product"]` names the types whose posts it also updates, trashes, restores and deletes, each named in `other_posts` too. It is an item of its own, `capabilities.change_posts:<type>`, careful and shown unchecked while pending: an approval of copying never becomes one of changing, and an extension that only copies never asks for it. Where the site refused the type under `other_posts`, a change of it is refused too
- `[taxonomies] assign = ["product_cat"]` names the taxonomies of other extensions whose terms it gives to the posts it writes, each also in `[taxonomies] read`, at most 32, never one it registers (`write`) and never one of WordPress's own (`category` and `post_tag` of a post need no line; `nav_menu`, `post_format`, `link_category`, `wp_theme`, `wp_template_part_area` and `wp_pattern_category` are never assigned). Each is the careful item `taxonomies.assign:<taxonomy>`

### Who it runs for

- The write runs in a request with a signed in person, in a REST route, a page, a form post or an hs-admin screen: the person is the REST route's user, the screen's or the page's. It answers `denied` for a visitor, in the Plugins screen's actions, in an activation or upgrade and in a cron event, which have no person. The save is made as that person: they are the post's author unless they may name another, and the save hooks fire as they fire for that person's own save
- The type's capabilities are the type's own: `create_posts`, `publish_posts`, `edit_others_posts` and `edit_posts`, by the names core gives `post` and `page` and by the `capabilities` and `capability_type` the registering extension gave its type, mapped as `map_meta_cap()` maps them

### What is checked

- **Create**: `create_posts` of the type, else `denied`
- **Publish**: a status of `publish`, `future` or `private`, a date, or a password needs `publish_posts` of the type, as the REST route and the editor require it; a contributor can save a draft or pending post only. A type another extension registered takes draft, publish and future only, as its writes serve them
- **Author**: another author than the person needs `edit_others_posts`, and the author must hold `edit_posts` of the type, as the author menu of the editor lists. The ID of a user that does not exist, or one without `edit_posts`, is `denied`
- **Parent**: `post_parent` needs `read_post` of that parent for the person
- **Terms**: `tax_input` of `category` (term IDs) and `post_tag` (texts) of the type `post`, assignable by whoever may create a post, as that person holds `edit_posts`, the capability that assigns them. Of a type another extension registered, the taxonomies that extension registered for the type, where `[taxonomies] read` and `assign` both name them (else `denied`): terms of a hierarchical one by ID, of a flat one by text or ID, at most 100 terms in all, left out silently where the person does not hold the taxonomy's `assign_terms`, as `wp_insert_post()` leaves them out. Counts run through the registering extension's own counter where it has one. Any other taxonomy, or terms on a page, is `invalid`
- **Text**: the save sanitizes with `kses` unless the person holds `unfiltered_html`, as that person's own save does
- **Meta**: a key the custom fields screen shows (one not starting with `_`), or a protected key the extension's `[meta] keys` names and that is not WordPress's own bookkeeping (`_wp_*`, `_edit_*`, `_menu_item_*`, `_customize_*`, `_oembed_*`, `_encloseme`, `_pingme`), never user meta secrets. The featured image is `_thumbnail_id`, an image attachment's ID, as `set_post_thumbnail()` takes it. A key with a backslash or a control character is refused, as the write strips slashes after the check
- **Hooks**: the write is HyScribe's `wp_insert_post()` (`hyscribe-write`), so `wp_insert_post_data`, `transition_post_status`, `{$status}_{$post_type}`, `save_post_{$post_type}`, `save_post`, `wp_insert_post` and `wp_after_insert_post` fire as for the person's own save

### Changing a post

With `change_posts`, `posts::update`, `trash`, `untrash` and `delete` take a post of a type named there, in the same requests and for the same signed in person as an insert.

- **Which post**: the person must hold `edit_post` of it to update it and `delete_post` to trash, restore or delete it. A post they may do neither to answers exactly as a post that is not there (0, or false), so a refusal shows nothing; one they may edit but not delete is `denied`
- **Update**: `wp_update_post()` of the keys given, with the checks an insert makes for the status, author, parent, terms, text and meta. A status the post already has is no change of it, so an author of a pending post may keep it pending. A date or a password, also an empty one that would take the password away, needs `publish_posts`. The type of a post is never changed
- **The trash**: a post in the trash is `invalid` to update, as the editor refuses it: it is restored first. `trash`, `untrash` and `delete` answer as `wp_trash_post()`, `wp_untrash_post()` and `wp_delete_post()` do, with a post's revisions, meta, terms, comments and children treated as PHP treats them. `delete` with its `$force_delete` deletes for good; the item's words say so
- **Hooks**: all save, trash and delete actions fire as for the person's own change

### Reading the source

- `context::get( "get_post", [ $id ] )` answers the post's fields (`WP_Post` names) only where the post's type is named in `other_posts` (or is the extension's own) and the person acting holds `edit_post` for it. For any other post, a visitor, an action and the cron it answers as it answers no post, so a refusal never shows that a post is there
- `context::get( "get_post_custom_keys", [ $id ] )` lists, of such a post, the meta keys the custom fields screen would show (not those starting with `_`), and `meta::get` of the post kind reads those keys without a `[meta] keys` entry, for such a post and the person's own edit rights. Protected keys still need the manifest
- Terms of the source are read with `get_the_terms` under `[taxonomies] read`. Where the type is not one read for anyone (a post, a page or an attachment, or the extension's own), they are read as the fields are: for the signed in person who holds `edit_post` for the post, and `false`, as for a post without terms, to anyone else

### What it does not give

- No update, trash, untrash or delete of a post of another type without `change_posts`: a duplicator only inserts
- No change of a post in the background: like an insert, a change needs the person
- No new WIT: the calls are `posts.insert`, `context.get` and those of `post-writes`, which the SDK 0.9 world has
- No `import_id`, `ID`, `post_category` or other key not served for own types, and no terms made, renamed or deleted in another extension's taxonomy beyond the new names `tax_input` brings for a flat one

## Consequences

- A duplicator needs one extra manifest line per type and one approval per type on the Permissions screen, and works for the person using it in the same request they made
- The extension can never act without a person, nor beyond that person's rights: a contributor's duplicate is a draft of theirs, an author's a post of theirs, an editor may copy others' posts and keep their author, an administrator may do all of it
- A person's right is read live from the site at each call (roles, the post's author and status), so a role change takes effect on the next call
- What the person could not open, the extension cannot copy

## Amendment (2026-12-28, accepted 2026-12-30): a page needs a checked nonce

A shop's setup form makes the pages the shop misses. `core_posts` gives pages to an activation and an upgrade only, and its words on the Permissions screen say so, so a form post is this ADR's case: `other_posts` names `page` and `post_writes` names `admin`.

- A page is inserted only after the extension checked a nonce of the acting person's that the request sent, or in a REST route of the extension's that the REST API let the person into by its nonce or a key. The hooks of a REST request before that check are no such route. A nonce the extension made itself does not count. Without one the call answers `denied`
- The person's capabilities are checked as for every insert, and the rows are those of `wc_create_page()` in PHP
- Inserts of other types, and changes, keep their rule: the person must be signed in and hold the capability, and the nonce is the extension's to check
