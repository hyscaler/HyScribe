#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records what ImageMagick reads of each BMP of the corpus
# (crates/hyscribe-image/tests/corpus-bmp, from bmp-corpus.sh) and what
# WordPress makes of it, into crates/hyscribe-image/tests/golden/bmp.tsv, with
# the files PHP made under crates/hyscribe-image/tests/golden/bmp/. Writes
# nothing to the database; needs reference/default-install/php.sh up.
set -euo pipefail

DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
GOLDEN="$ROOT/crates/hyscribe-image/tests/golden"
DIR=/tmp/hyscribe-bmp
cleanup() { "$DOCKER" exec "$NAME" rm -rf "$DIR"; }
trap cleanup EXIT
"$DOCKER" exec "$NAME" mkdir -p "$DIR/corpus" "$DIR/uploads/2026/11"
"$DOCKER" cp "$ROOT/crates/hyscribe-image/tests/corpus-bmp/." "$NAME:$DIR/corpus/"
"$DOCKER" exec -i "$NAME" sh -c "cat > $DIR/golden.php" < "$ROOT/reference/uploads/bmp-golden.php"
"$DOCKER" exec "$NAME" chown -R www-data "$DIR"
"$DOCKER" exec -u www-data "$NAME" php "$DIR/golden.php" "$DIR/corpus" "$DIR/uploads" > "$GOLDEN/bmp.tsv"
rm -rf "$GOLDEN/bmp"
mkdir -p "$GOLDEN/bmp"
for made in $(awk -F'\t' '$1 == "out" { print $3 }' "$GOLDEN/bmp.tsv"); do
  "$DOCKER" cp "$NAME:$DIR/uploads/2026/11/$made" "$GOLDEN/bmp/$made"
done
echo "bmp.tsv: $(wc -l < "$GOLDEN/bmp.tsv") lines, $(ls "$GOLDEN/bmp" | wc -l) files"
