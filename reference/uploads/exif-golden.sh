#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records what PHP WordPress's wp_read_image_metadata() makes of the small
# corpus JPEG with an EXIF block of each case of exif-golden.php (XP tags,
# every UserComment code, values of each type, dates, damaged and repeated
# blocks, scans that fail) into crates/hyscribe-image/tests/golden/exif.tsv.
# Writes nothing to the database; needs reference/default-install/php.sh up.
set -euo pipefail

DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
DIR=/tmp/hyscribe-exif
cleanup() { "$DOCKER" exec "$NAME" rm -rf "$DIR"; }
trap cleanup EXIT
"$DOCKER" exec "$NAME" mkdir -p "$DIR"
"$DOCKER" cp "$ROOT/crates/hyscribe-image/tests/corpus/small.jpg" "$NAME:$DIR/small.jpg"
"$DOCKER" exec -i "$NAME" sh -c "cat > $DIR/golden.php" < "$ROOT/reference/uploads/exif-golden.php"
"$DOCKER" exec "$NAME" chown -R www-data "$DIR"
"$DOCKER" exec -u www-data "$NAME" php "$DIR/golden.php" "$DIR/small.jpg" > "$ROOT/crates/hyscribe-image/tests/golden/exif.tsv"
echo "exif.tsv: $(wc -l < "$ROOT/crates/hyscribe-image/tests/golden/exif.tsv") lines"
