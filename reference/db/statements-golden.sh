#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records PHP's $wpdb over reference/db/statements.list into
# crates/hyscribe-db/tests/golden/statements.tsv (ADR 0025's `db-statements`),
# then over reference/db/commerce.list, whose tables and rows commerce.sql
# makes, into commerce.tsv, and over reference/db/literals.list and
# literals.sql into literals.tsv, or literals-mysql.tsv over MySQL
# (HYSCRIBE_DB_ENGINE=mysql), which writes some numbers otherwise. Needs
# php.sh up over a fresh db.sh up; it deletes php.sh's navigation post and
# writes, so reset the database after.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
GOLDEN="$ROOT/crates/hyscribe-db/tests/golden"
for file in statements.list commerce.list commerce.sql literals.list literals.sql; do
  "$DOCKER" exec -i "$NAME" sh -c "cat > /tmp/hyscribe-$file" < "$ROOT/reference/db/$file"
done
record() { "$DOCKER" exec -i "$NAME" php /dev/stdin "$@" < "$ROOT/reference/db/statements-golden.php"; }
record /tmp/hyscribe-statements.list > "$GOLDEN/statements.tsv"
record /tmp/hyscribe-commerce.list /tmp/hyscribe-commerce.sql > "$GOLDEN/commerce.tsv"
literals=literals.tsv
[ "${HYSCRIBE_DB_ENGINE:-mariadb}" = mysql ] && literals=literals-mysql.tsv
record /tmp/hyscribe-literals.list /tmp/hyscribe-literals.sql > "$GOLDEN/$literals"
"$DOCKER" exec "$NAME" sh -c 'rm -f /tmp/hyscribe-statements.list /tmp/hyscribe-commerce.* /tmp/hyscribe-literals.*'
wc -l "$GOLDEN/statements.tsv" "$GOLDEN/commerce.tsv" "$GOLDEN/$literals"
