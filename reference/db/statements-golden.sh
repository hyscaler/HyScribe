#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records PHP's $wpdb over reference/db/statements.list into
# crates/hyscribe-db/tests/golden/statements.tsv (ADR 0025's `db-statements`).
# Needs php.sh up over a fresh db.sh up; it deletes php.sh's navigation
# post, so reset the database after.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
OUT="$ROOT/crates/hyscribe-db/tests/golden/statements.tsv"
"$DOCKER" exec -i "$NAME" sh -c 'cat > /tmp/hyscribe-statements.list' < "$ROOT/reference/db/statements.list"
"$DOCKER" exec -i "$NAME" php /dev/stdin /tmp/hyscribe-statements.list < "$ROOT/reference/db/statements-golden.php" > "$OUT"
"$DOCKER" exec "$NAME" rm -f /tmp/hyscribe-statements.list
wc -l "$OUT"
