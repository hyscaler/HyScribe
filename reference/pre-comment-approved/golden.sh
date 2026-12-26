#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records what `pre_comment_approved` is handed and what wp_new_comment()
# stores for each answer, in each state of the discussion options, into
# crates/hyscribe-write/tests/golden/pre-comment-approved.tsv, and what a
# comment whose text the database refuses calls and stores (invalid.php) into
# pre-comment-approved-invalid.tsv beside it. Every case is rolled back; needs reference/default-install/php.sh up over a fresh
# db.sh up.
set -euo pipefail

DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
OUT="$ROOT/crates/hyscribe-write/tests/golden/pre-comment-approved.tsv"
"$DOCKER" exec -i "$NAME" php /dev/stdin < "$ROOT/reference/pre-comment-approved/golden.php" > "$OUT"
INVALID="${OUT%.tsv}-invalid.tsv"
"$DOCKER" exec -i "$NAME" php /dev/stdin < "$ROOT/reference/pre-comment-approved/invalid.php" > "$INVALID"
wc -l "$OUT" "$INVALID"
