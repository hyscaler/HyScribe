#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records the custom CSS support from the PHP WordPress oracle
# (reference/default-install/php.sh up) into
# crates/hyscribe-render/tests/golden/custom-css.tsv, and what is left of it in
# content saved without `edit_css` into custom-css-strip.tsv. Read only.
set -euo pipefail

DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
OUT="$ROOT/crates/hyscribe-render/tests/golden/custom-css.tsv"

"$DOCKER" exec -i "$NAME" php < "$ROOT/reference/custom-css/golden.php" > "$OUT"
STRIP="${OUT%.tsv}-strip.tsv"
"$DOCKER" exec -i "$NAME" php < "$ROOT/reference/custom-css/strip-golden.php" > "$STRIP"
wc -l "$OUT" "$STRIP"
