#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records what `pre_comment_approved` is handed and what wp_new_comment()
# stores for each answer, in each state of the discussion options, into
# crates/hyscribe-write/tests/golden/pre-comment-approved.tsv. Every case
# is rolled back; needs reference/default-install/php.sh up over a fresh
# db.sh up.
set -euo pipefail

DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
OUT="$ROOT/crates/hyscribe-write/tests/golden/pre-comment-approved.tsv"
"$DOCKER" exec -i "$NAME" php /dev/stdin < "$ROOT/reference/pre-comment-approved/golden.php" > "$OUT"
wc -l "$OUT"
