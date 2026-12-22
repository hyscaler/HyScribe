#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records PHP's `SHOW TABLES LIKE`, `SHOW COLUMNS ... LIKE` and `SHOW INDEX`
# over reference/db/shape.list into crates/hyscribe-http/tests/golden/db-shape.tsv
# (ADR 0025), which MariaDB and MySQL answer alike. Needs php.sh up over a
# fresh db.sh up; it makes and drops its own table.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
OUT="$ROOT/crates/hyscribe-http/tests/golden/db-shape.tsv"
"$DOCKER" exec -i "$NAME" sh -c 'cat > /tmp/hyscribe-shape.list' < "$ROOT/reference/db/shape.list"
"$DOCKER" exec -i "$NAME" sh -c 'cat > /tmp/hyscribe-shape.sql' < "$ROOT/reference/db/shape.sql"
"$DOCKER" exec -i "$NAME" php /dev/stdin /tmp/hyscribe-shape.list /tmp/hyscribe-shape.sql < "$ROOT/reference/db/shape-golden.php" > "$OUT"
"$DOCKER" exec "$NAME" rm -f /tmp/hyscribe-shape.list /tmp/hyscribe-shape.sql
wc -l "$OUT"
