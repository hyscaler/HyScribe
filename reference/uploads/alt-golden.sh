#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records what PHP WordPress's wp_read_image_metadata() makes of the small
# corpus JPEG with the XMP packets of alt-golden.php (the alternative text
# for each locale choice, several descriptions, other prefixes, attributes,
# broken XML, markup, entities and document types) into
# crates/hyscribe-image/tests/golden/alt.tsv.
# Writes nothing to the database; needs reference/default-install/php.sh up.
set -euo pipefail

DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
DIR=/tmp/hyscribe-alt
cleanup() { "$DOCKER" exec "$NAME" rm -rf "$DIR"; }
trap cleanup EXIT
"$DOCKER" exec "$NAME" mkdir -p "$DIR"
"$DOCKER" cp "$ROOT/crates/hyscribe-image/tests/corpus/small.jpg" "$NAME:$DIR/small.jpg"
"$DOCKER" exec -i "$NAME" sh -c "cat > $DIR/golden.php" < "$ROOT/reference/uploads/alt-golden.php"
"$DOCKER" exec "$NAME" chown -R www-data "$DIR"
"$DOCKER" exec -u www-data "$NAME" php "$DIR/golden.php" "$DIR/small.jpg" > "$ROOT/crates/hyscribe-image/tests/golden/alt.tsv"
echo "alt.tsv: $(wc -l < "$ROOT/crates/hyscribe-image/tests/golden/alt.tsv") lines"
