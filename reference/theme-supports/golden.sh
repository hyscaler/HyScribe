#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records what current_theme_supports() answers an extension (SDK 0.6) with
# each theme active, a feature at a time with and without an argument, and
# the features the theme's setup and core added, into
# crates/hyscribe-http/tests/golden/theme-supports.tsv (the lines of
# golden.php beside it). The embedded block themes answer from their
# exported features, the classic ones from what their ports add.
#   reference/theme-supports/golden.sh [slug ...]
# Needs reference/default-install/php.sh up, after reference/themes/pin.sh
# for the pinned themes; only reads. The theme is active through a must-use
# plugin (reference/themes/theme.php), removed after.
set -euo pipefail

DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
OUT="$ROOT/crates/hyscribe-http/tests/golden/theme-supports.tsv"
MU=/var/www/html/wp-content/mu-plugins
[ $# -gt 0 ] || set -- twentytwentyfive twentytwentyfour twentytwentythree twentytwentytwo hyscribe-fixture-child twentytwentyone hello-elementor

"$DOCKER" exec "$NAME" mkdir -p "$MU"
trap '"$DOCKER" exec "$NAME" rm -f "$MU/hyscribe-theme.php" /tmp/theme-supports.php' EXIT
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-theme.php" < "$ROOT/reference/themes/theme.php"
"$DOCKER" exec -i "$NAME" sh -c "cat > /tmp/theme-supports.php" < "$ROOT/reference/theme-supports/golden.php"
: > "$OUT"
for slug in "$@"; do
  "$DOCKER" exec -e HYSCRIBE_THEME="$slug" "$NAME" php /tmp/theme-supports.php >> "$OUT"
done
wc -l "$OUT"
