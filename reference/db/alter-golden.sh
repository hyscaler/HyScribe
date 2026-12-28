#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records what PHP's $wpdb->query() makes of the ALTER TABLE statements of
# reference/db/alter.list on a plugin's own tables (ADR 0025) into
# crates/hyscribe-db/tests/golden/alter.tsv, or alter-mysql.tsv over db.sh's
# MySQL (HYSCRIBE_DB_ENGINE=mysql). Needs php.sh up over a fresh db.sh up;
# its tables, wp_hsa_*, are dropped after each case.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
OUT="$ROOT/crates/hyscribe-db/tests/golden/alter.tsv"
[ "${HYSCRIBE_DB_ENGINE:-mariadb}" = mysql ] && OUT="${OUT%.tsv}-mysql.tsv"
"$DOCKER" exec -i "$NAME" sh -c 'cat > /tmp/hyscribe-alter.list' < "$ROOT/reference/db/alter.list"
"$DOCKER" exec -i "$NAME" php /dev/stdin /tmp/hyscribe-alter.list < "$ROOT/reference/db/alter-golden.php" > "$OUT"
"$DOCKER" exec "$NAME" rm -f /tmp/hyscribe-alter.list
wc -l "$OUT"
