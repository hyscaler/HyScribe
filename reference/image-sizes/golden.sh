#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records the registered image sizes from the PHP WordPress oracle
# (reference/default-install/php.sh up, over a fresh db.sh up) into
# crates/hyscribe-image/tests/golden/image-sizes.tsv. The media options it
# changes are rolled back, so the database is as it was.
set -euo pipefail

DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
OUT="$ROOT/crates/hyscribe-image/tests/golden/image-sizes.tsv"

mkdir -p "$(dirname "$OUT")"
"$DOCKER" exec -i "$NAME" php < "$ROOT/reference/image-sizes/golden.php" > "$OUT"
wc -l "$OUT"
