#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records what a theme switch hands the actions switch_theme and
# after_switch_theme, and the next load's follow up (reference/themes/
# switch-hooks.php), into crates/hyscribe-write/tests/golden/switch-hooks.tsv:
#   case<TAB>hook<TAB>JSON of the arguments
# Needs php.sh up over a fresh db.sh up; each case is rolled back.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
OUT="$ROOT/crates/hyscribe-write/tests/golden/switch-hooks.tsv"
"$DOCKER" exec -i "$NAME" php /dev/stdin < "$ROOT/reference/themes/switch-hooks.php" > "$OUT"
wc -l "$OUT"
