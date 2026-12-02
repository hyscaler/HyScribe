#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records PHP's $wpdb helpers over reference/db/fields.list into
# crates/hyscribe-http/tests/golden/db-fields.tsv (ADR 0025), or
# db-fields-mysql.tsv over db.sh's MySQL (HYSCRIBE_DB_ENGINE=mysql). Needs
# php.sh up over a fresh db.sh up; it makes and drops its own table.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
OUT="$ROOT/crates/hyscribe-http/tests/golden/db-fields.tsv"
[ "${HYSCRIBE_DB_ENGINE:-mariadb}" = mysql ] && OUT="${OUT%.tsv}-mysql.tsv"
"$DOCKER" exec -i "$NAME" sh -c 'cat > /tmp/hyscribe-fields.list' < "$ROOT/reference/db/fields.list"
"$DOCKER" exec -i "$NAME" sh -c 'cat > /tmp/hyscribe-fields.sql' < "$ROOT/reference/db/fields.sql"
"$DOCKER" exec -i "$NAME" php /dev/stdin /tmp/hyscribe-fields.list /tmp/hyscribe-fields.sql < "$ROOT/reference/db/fields-golden.php" > "$OUT"
"$DOCKER" exec "$NAME" rm -f /tmp/hyscribe-fields.list /tmp/hyscribe-fields.sql
wc -l "$OUT"
