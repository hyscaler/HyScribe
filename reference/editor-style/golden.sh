#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# The stylesheets `add_editor_style()` names, as the block editor's settings
# take them (get_block_editor_theme_styles()), for a classic theme, its child
# and the support 'editor-styles' on and off, into
# crates/hyscribe-http/tests/golden/editor-style.tsv. Needs `php.sh up`;
# only reads. The themes of reference/editor-style/themes are put in the
# container's themes folder for the run and removed after.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
THEMES=/var/www/html/wp-content/themes
cleanup() {
  "$DOCKER" exec "$NAME" rm -rf "$THEMES/hs-editor" "$THEMES/hs-editor-child"
}
trap cleanup EXIT
tar -C "$ROOT/reference/editor-style/themes" -cf - . | "$DOCKER" exec -i "$NAME" tar -C "$THEMES" -xf -
"$DOCKER" exec -i "$NAME" php /dev/stdin < "$ROOT/reference/editor-style/golden.php" > "$ROOT/crates/hyscribe-http/tests/golden/editor-style.tsv"
