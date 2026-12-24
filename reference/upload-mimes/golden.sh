#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records what PHP WordPress answers for wp_check_filetype_and_ext() over the
# files of golden.php under each state of the `upload_mimes` and
# `wp_check_filetype_and_ext` filters, into
# crates/hyscribe-http/tests/golden/upload-mimes.tsv. Writes nothing to the
# database; needs reference/default-install/php.sh up.
set -euo pipefail

DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
DIR=/tmp/hyscribe-upload-mimes
cleanup() { "$DOCKER" exec "$NAME" rm -rf "$DIR"; }
trap cleanup EXIT
"$DOCKER" exec "$NAME" mkdir -p "$DIR/corpus"
"$DOCKER" cp "$ROOT/crates/hyscribe-image/tests/corpus/small.jpg" "$NAME:$DIR/corpus/small.jpg"
"$DOCKER" exec -i "$NAME" sh -c "cat > $DIR/golden.php" < "$ROOT/reference/upload-mimes/golden.php"
"$DOCKER" exec "$NAME" chown -R www-data "$DIR"
"$DOCKER" exec -u www-data "$NAME" php "$DIR/golden.php" "$DIR/corpus" > "$ROOT/crates/hyscribe-http/tests/golden/upload-mimes.tsv"
wc -l "$ROOT/crates/hyscribe-http/tests/golden/upload-mimes.tsv"
