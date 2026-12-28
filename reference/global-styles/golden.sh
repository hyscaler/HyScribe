#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# What wp_get_global_settings() and wp_get_global_styles() answer for the
# arguments of reference/global-styles/cases.list, with Twenty Twenty-Five
# active and then the package theme hs-json of
# reference/package-themes/themes, put in the container for the run:
#   crates/hyscribe-http/tests/golden/global-data-<stylesheet>.tsv
# Needs php.sh up over a fresh db.sh up; only reads.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
THEMES=/var/www/html/wp-content/themes
LIST=/tmp/global-styles.list
cleanup() { "$DOCKER" exec "$NAME" rm -rf "$THEMES/hs-json" "$LIST"; }
trap cleanup EXIT
tar -C "$ROOT/reference/package-themes/themes" -cf - hs-json |
  "$DOCKER" exec -i "$NAME" tar -C "$THEMES" --no-same-owner -xf -
"$DOCKER" exec -i "$NAME" sh -c "cat > $LIST" < "$ROOT/reference/global-styles/cases.list"
for theme in twentytwentyfive hs-json; do
  "$DOCKER" exec -i "$NAME" php /dev/stdin "$theme" < "$ROOT/reference/global-styles/golden.php" \
    > "$ROOT/crates/hyscribe-http/tests/golden/global-data-$theme.tsv"
done
