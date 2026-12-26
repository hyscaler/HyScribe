#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records the block styles Twenty Twenty-One and a few calls more register
# with register_block_style(), as the block editor's script and the REST API
# give them, and layouts rendered under a theme without a theme.json, into
# crates/hyscribe-http/tests/golden/block-styles.tsv (the lines of
# golden.php beside it).
#   reference/block-styles/golden.sh
# Needs reference/default-install/php.sh up, after reference/themes/pin.sh
# twentytwentyone; only reads. The theme is active through a must-use plugin
# (reference/themes/theme.php), removed after.
set -euo pipefail

DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
OUT="$ROOT/crates/hyscribe-http/tests/golden/block-styles.tsv"
MU=/var/www/html/wp-content/mu-plugins

"$DOCKER" exec "$NAME" mkdir -p "$MU"
trap '"$DOCKER" exec "$NAME" rm -f "$MU/hyscribe-theme.php" /tmp/block-styles.php' EXIT
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-theme.php" < "$ROOT/reference/themes/theme.php"
"$DOCKER" exec -i "$NAME" sh -c "cat > /tmp/block-styles.php" < "$ROOT/reference/block-styles/golden.php"
"$DOCKER" exec -e HYSCRIBE_THEME=twentytwentyone "$NAME" php /tmp/block-styles.php > "$OUT"
wc -l "$OUT"
