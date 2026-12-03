#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records PHP's dbDelta() over reference/db/delta-cases.txt into
# crates/hyscribe-db/tests/golden/delta.tsv (ADR 0025), or delta-mysql.tsv
# over db.sh's MySQL (HYSCRIBE_DB_ENGINE=mysql): its answer and each table's
# SHOW CREATE TABLE after each call. Needs php.sh up over a fresh db.sh up;
# its tables, wp_hsd_*, are dropped after each case.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
OUT="$ROOT/crates/hyscribe-db/tests/golden/delta.tsv"
[ "${HYSCRIBE_DB_ENGINE:-mariadb}" = mysql ] && OUT="${OUT%.tsv}-mysql.tsv"
"$DOCKER" exec -i "$NAME" sh -c 'cat > /tmp/hyscribe-delta-cases.txt' < "$ROOT/reference/db/delta-cases.txt"
"$DOCKER" exec -i "$NAME" php /dev/stdin /tmp/hyscribe-delta-cases.txt < "$ROOT/reference/db/delta-golden.php" > "$OUT"
"$DOCKER" exec "$NAME" rm -f /tmp/hyscribe-delta-cases.txt
wc -l "$OUT"
