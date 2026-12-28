#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# What PHP answers the block editor with a classic theme active: the themes
# of reference/package-themes/themes (one without a theme.json, one with, and
# its child), put in the container's themes folder for the run, and Twenty
# Twenty-One (reference/themes/pin.sh twentytwentyone before php.sh up).
#   crates/hyscribe-rest/tests/golden/package-<stylesheet>.tsv: the requests
#     of reference/rest/package.list (reference/rest/golden.sh)
#   crates/hyscribe-rest/tests/golden/block-widgets-hs-widgets.tsv: the
#     sidebars' and widgets' reads and writes of
#     reference/rest/block-widgets.list
#   crates/hyscribe-admin/tests/golden/block-widgets.tsv: the block widgets
#     editor's page and refusals (block-widgets.sh)
#   crates/hyscribe-http/tests/golden/customize-block-widgets.tsv: the
#     Customizer with those widgets (customize-widgets.sh)
#   crates/hyscribe-rest/tests/golden/package-editor-<stylesheet>.tsv: what
#     the site editor asks for, reference/rest/package-editor.list, for the
#     themes of reference/package-themes/registering (template parts, patterns,
#     pattern categories and block styles registered in PHP, and a child) and
#     Twenty Twenty-One
#   crates/hyscribe-admin/tests/golden/post-editor-packages.tsv: the editor's
#     pages (reference/post-edit/editor-golden.sh packages)
#   crates/hyscribe-admin/tests/golden/site-editor-packages.tsv,
#     menu-packages.tsv and crates/hyscribe-http/tests/golden/
#     site-editor-packages.tsv: the site editor's pages, the admin menu and
#     what the site editor answers each role, with each theme active
#   crates/hyscribe-http/tests/golden/classic-blocks-hs-parts.tsv: a post's
#     page with the theme's patterns, parts and block styles
#     (reference/classic-head/blocks-golden.sh)
#   crates/hyscribe-http/tests/golden/package-supports.tsv: Twenty
#     Twenty-One's features and the header of its style.css, as
#     feature<TAB>hex(serialized arguments), and package-registers.tsv, the
#     patterns, categories and block styles it registers, as
#     function<TAB>name<TAB>hex(serialized arguments)
#   crates/hyscribe-http/tests/golden/package-excerpts.tsv: the excerpts a
#     theme ends where no template prints them (excerpts.sh)
# Run it with `rest <stylesheet>`, `rest-editor <stylesheet>`, `editor`,
# `site-editor`, `menu`, `answers`, `front`, `supports`, `widgets-rest`,
# `widgets`, `customize`, `widget-render <stylesheet>` or `excerpts`, each from a fresh
# db.sh up and php.sh up, and reset the database after: views and logins write.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
THEMES=/var/www/html/wp-content/themes
cleanup() { "$DOCKER" exec "$NAME" rm -rf "$THEMES"/hs-{plain,json,widgets,json-child,parts,parts-child}; }
trap cleanup EXIT
tar -C "$ROOT/reference/package-themes/themes" -cf - . | "$DOCKER" exec -i "$NAME" tar -C "$THEMES" --no-same-owner -xf -
registering() { tar -C "$ROOT/reference/package-themes/registering" -cf - . | "$DOCKER" exec -i "$NAME" tar -C "$THEMES" --no-same-owner -xf -; }
case "${1:-}" in
  rest) HYSCRIBE_THEME="$2" "$ROOT/reference/rest/golden.sh" "$ROOT/reference/rest/package.list" ;;
  rest-editor)
    registering
    HYSCRIBE_THEME="$2" "$ROOT/reference/rest/golden.sh" "$ROOT/reference/rest/package-editor.list"
    ;;
  site-editor)
    registering
    "$ROOT/reference/site-editor/page-golden.sh" packages
    ;;
  answers)
    registering
    "$ROOT/reference/site-editor/golden.sh" packages
    ;;
  menu)
    registering
    "$ROOT/reference/admin-menu/golden.sh" packages
    ;;
  front)
    registering
    "$ROOT/reference/classic-head/blocks-golden.sh" hs-parts
    ;;
  editor) "$ROOT/reference/post-edit/editor-golden.sh" packages ;;
  supports)
    "$DOCKER" exec -i "$NAME" php /dev/stdin < "$ROOT/reference/package-themes/supports.php" \
      > "$ROOT/crates/hyscribe-http/tests/golden/package-supports.tsv"
    "$DOCKER" exec -i "$NAME" php /dev/stdin registers < "$ROOT/reference/package-themes/supports.php" \
      > "$ROOT/crates/hyscribe-http/tests/golden/package-registers.tsv"
    ;;
  widgets-rest) HYSCRIBE_THEME=hs-widgets "$ROOT/reference/rest/golden.sh" "$ROOT/reference/rest/block-widgets.list" ;;
  widget-render) HYSCRIBE_THEME="$2" "$ROOT/reference/rest/golden.sh" "$ROOT/reference/rest/widget-render.list" ;;
  widgets) "$ROOT/reference/package-themes/block-widgets.sh" ;;
  customize) "$ROOT/reference/package-themes/customize-widgets.sh" ;;
  excerpts) "$ROOT/reference/package-themes/excerpts.sh" ;;
  *) echo "usage: $0 rest <stylesheet> | rest-editor <stylesheet> | editor | site-editor | answers | menu | front | supports | widgets-rest | widgets | customize | widget-render <stylesheet> | excerpts" >&2; exit 2 ;;
esac
