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
#   crates/hyscribe-admin/tests/golden/post-editor-packages.tsv: the editor's
#     pages (reference/post-edit/editor-golden.sh packages)
#   crates/hyscribe-http/tests/golden/package-supports.tsv: Twenty
#     Twenty-One's features and the header of its style.css, as
#     feature<TAB>hex(serialized arguments)
#   crates/hyscribe-http/tests/golden/package-excerpts.tsv: the excerpts a
#     theme ends where no template prints them (excerpts.sh)
# Run it with `rest <stylesheet>`, `editor`, `supports`, `widgets-rest`,
# `widgets` or `excerpts`, each from a fresh
# db.sh up and php.sh up, and reset the database after: views and logins write.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
THEMES=/var/www/html/wp-content/themes
cleanup() { "$DOCKER" exec "$NAME" rm -rf "$THEMES/hs-plain" "$THEMES/hs-json" "$THEMES/hs-json-child" "$THEMES/hs-widgets"; }
trap cleanup EXIT
tar -C "$ROOT/reference/package-themes/themes" -cf - . | "$DOCKER" exec -i "$NAME" tar -C "$THEMES" --no-same-owner -xf -
case "${1:-}" in
  rest) HYSCRIBE_THEME="$2" "$ROOT/reference/rest/golden.sh" "$ROOT/reference/rest/package.list" ;;
  editor) "$ROOT/reference/post-edit/editor-golden.sh" packages ;;
  supports)
    "$DOCKER" exec -i "$NAME" php /dev/stdin < "$ROOT/reference/package-themes/supports.php" \
      > "$ROOT/crates/hyscribe-http/tests/golden/package-supports.tsv"
    ;;
  widgets-rest) HYSCRIBE_THEME=hs-widgets "$ROOT/reference/rest/golden.sh" "$ROOT/reference/rest/block-widgets.list" ;;
  widgets) "$ROOT/reference/package-themes/block-widgets.sh" ;;
  excerpts) "$ROOT/reference/package-themes/excerpts.sh" ;;
  *) echo "usage: $0 rest <stylesheet> | editor | supports | widgets-rest | widgets | excerpts" >&2; exit 2 ;;
esac
