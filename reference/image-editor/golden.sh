#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records what WP_Image_Editor makes of the image corpus for the cases of
# cases.list, through the plugin the test extension stands in for, into
# crates/hyscribe-image/tests/golden/editor/: editor.tsv and the pictures
# kept for their pixels. Needs reference/default-install/php.sh up; reads
# the database only.
set -euo pipefail

DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
OUT="$ROOT/crates/hyscribe-image/tests/golden/editor"
DIR=/tmp/hyscribe-image-editor
trap '"$DOCKER" exec "$NAME" rm -rf "$DIR"' EXIT
"$DOCKER" exec "$NAME" rm -rf "$DIR"
"$DOCKER" exec "$NAME" mkdir -p "$DIR/corpus" "$DIR/made"
tar -C "$ROOT/crates/hyscribe-image/tests/corpus" -cf - . | "$DOCKER" exec -i "$NAME" tar -C "$DIR/corpus" -xf -
for file in image-editor/cases.list plugins/hyscribe-test/hyscribe-test.php; do
  "$DOCKER" exec -i "$NAME" sh -c "cat > $DIR/${file##*/}" < "$ROOT/reference/$file"
done
mkdir -p "$OUT"
"$DOCKER" exec -i "$NAME" php /dev/stdin "$DIR" < "$ROOT/reference/image-editor/golden.php" > "$OUT/editor.tsv"
"$DOCKER" exec "$NAME" tar -C "$DIR/made" -cf - . | tar -C "$OUT" -xf -
echo "$(wc -l < "$OUT/editor.tsv") cases"
