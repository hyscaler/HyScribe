#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records layout support cases of grid values, sizes of other types and a
# block style variation's blockGap from the PHP WordPress oracle
# (reference/default-install/php.sh up) into
# crates/hyscribe-render/tests/golden/layout-extra.tsv. Read only.
set -euo pipefail

DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
OUT="$ROOT/crates/hyscribe-render/tests/golden/layout-extra.tsv"

"$DOCKER" exec -i "$NAME" php < "$ROOT/reference/layout/extra-golden.php" > "$OUT"
wc -l "$OUT"
