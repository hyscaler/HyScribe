#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records the Text and Block widgets with shortcodes from the PHP WordPress
# oracle (reference/default-install/php.sh up) into
# crates/hyscribe-render/tests/golden/widget-shortcodes.tsv. Its inserts are
# rolled back.
set -euo pipefail

DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
OUT="$ROOT/crates/hyscribe-render/tests/golden/widget-shortcodes.tsv"

"$DOCKER" exec -i "$NAME" php < "$ROOT/reference/widget-shortcodes/golden.php" > "$OUT"
wc -l "$OUT"
