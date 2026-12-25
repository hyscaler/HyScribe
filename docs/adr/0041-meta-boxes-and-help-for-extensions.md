# 0041: Meta boxes and help tabs for extensions

Status: Accepted (2026-12-24)

## Context

Plugins add boxes to the post editor with `add_meta_box()` and save their fields in `save_post`, and they put tabs in the Help panel of their own pages. SDK 0.10 offers neither. The block editor prints the boxes into its meta box areas and saves them by posting the form to `post.php?meta-box-loader=1`, so the answer has to be the one PHP gives, field for field, or a plugin's box prints out of place or loses what it was given.

## Decision

- The manifest names the post types a box may be on under `[admin] meta_boxes`, one permission item each (ADR 0032). A box on a type the administrator did not approve is dropped as a withheld item is; one on a type the manifest does not name is denied.
- `admin::add-meta-box( id, title, callback, screens, context, priority )` and `remove-meta-box( id, screens, context )` are served in `init` and in the `add_meta_boxes` and `add_meta_boxes_{$post_type}` callbacks the host fires, as `add_meta_box()` and `remove_meta_box()`: an id lives in one context and priority, adding it again replaces it in place, a core priority returns first, and an extension removes only its own boxes. An id of core's, or of a taxonomy's box, is refused, so no extension takes a core box's place or markup. At most 16 boxes, 8 post types a call.
- The host prints the boxes where core does: the editor's three locations, in the order core's `do_meta_boxes()` gives (priority high, the user's order, core, default, low), with the user's `meta-box-order_{type}` and `closedpostboxes_{type}` applied as core applies them, and fills `setAvailableMetaBoxesPerLocation` from the same list. The callback's output is the extension's own markup, at most 256 KiB; a callback that fails or prints more is left out of the page and of that list.
- The editor's save is one `post.php?action=editpost` with `meta-box-loader`. The host runs core's checks first: the `meta-box-loader` nonce, the post's `update-post_{id}` nonce and `edit_post` for that post. It then writes what `edit_post()` writes for the fields the editor posts and runs `save_post` for the extension's callbacks, which read the fields through `superglobals::post` and write under their own `[meta]` grants. An extension with no `[admin] meta_boxes` grant for that post type reads an empty form in every hook of the request, `admin_init` included, so no field reaches it. The type is the stored post's, never one the request names, and a request for a post that does not exist hands the form to no extension. The grant decides, not whether the extension added a box: one with the grant and no box reads the form. Fields of the classic form that are not ported answer 501, so a save never writes what PHP would not.
- `admin::add-help-tab( id, title, content, priority )` and `set-help-sidebar( content )` act in the `load-{$page_hook}` action of the extension's own page, with `WP_Screen::add_help_tab()`'s rules: the id as `sanitize_html_class()` leaves it, a tab with no id or title ignored, one id replacing the earlier tab in its place, tabs ordered by priority and then as added. At most 16 tabs of 64 KiB.

## Consequences

The classic editor is not served, so the boxes it prints are not built; the block editor's hidden boxes are not applied, as in PHP. A box whose callback faults stays in the markup and the JSON with an empty body, as PHP lists it. Checked against the plugin the test extension stands in for (`reference/post-edit/editor-golden.sh`, `reference/writes/actions-boxes.php`, `reference/plugins/golden.sh`'s `x49help`).
