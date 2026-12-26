#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records what PHP WordPress gives the `wp_handle_upload` filter and makes of
# its answers (golden.php), into
# crates/hyscribe-http/tests/golden/upload-handled.tsv. Writes nothing to the
# database and takes away the files it keeps; needs
# reference/default-install/php.sh up.
set -euo pipefail

DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
DIR=/tmp/hyscribe-upload-handled
UPLOADS=/var/www/html/wp-content/uploads
OUT="$ROOT/crates/hyscribe-http/tests/golden/upload-handled.tsv"
cleanup() { "$DOCKER" exec "$NAME" rm -rf "$DIR"; }
trap cleanup EXIT
"$DOCKER" exec "$NAME" mkdir -p "$DIR" "$UPLOADS"
"$DOCKER" exec "$NAME" chown www-data:www-data "$UPLOADS"
"$DOCKER" cp "$ROOT/crates/hyscribe-image/tests/corpus/small.jpg" "$NAME:$DIR/small.jpg"
"$DOCKER" exec -i "$NAME" sh -c "cat > $DIR/golden.php" < "$ROOT/reference/upload-handled/golden.php"
"$DOCKER" exec "$NAME" chown -R www-data "$DIR"
"$DOCKER" exec -u www-data "$NAME" php "$DIR/golden.php" "$DIR" > "$OUT"
wc -l "$OUT"
