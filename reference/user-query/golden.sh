#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records what PHP's WP_User_Query answers for each case of cases.list over
# the users of content.sql, its results and its total, into
# crates/hyscribe-http/tests/golden/user-query.tsv:
#   arguments as JSON<TAB>answer as JSON
# The same over MySQL (HYSCRIBE_DB_ENGINE=mysql). Needs
# reference/default-install/php.sh up over a fresh db.sh up; everything is
# rolled back but the auto increment counters.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
OUT="$ROOT/crates/hyscribe-http/tests/golden/user-query.tsv"
DIR=/tmp/hyscribe-user-query
cleanup() { "$DOCKER" exec "$NAME" rm -rf "$DIR"; }
trap cleanup EXIT
"$DOCKER" exec "$NAME" mkdir -p "$DIR"
for file in run.php content.sql cases.list; do
  "$DOCKER" exec -i "$NAME" sh -c "cat > $DIR/$file" < "$ROOT/reference/user-query/$file"
done
"$DOCKER" exec "$NAME" php "$DIR/run.php" > "$OUT.new"
mv "$OUT.new" "$OUT"
wc -l "$OUT"
