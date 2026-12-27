#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records the posts PHP lists, and in which order, for the searches of
# requests.list as a visitor over content.sql, into
# crates/hyscribe-http/tests/golden/search-order.tsv:
#   url<TAB>status<TAB>post IDs
# The posts are deleted after. Needs php.sh up over a fresh db.sh up, answering
# as http://127.0.0.1:8081 (HYSCRIBE_PHP_HOME when HYSCRIBE_PHP_PORT is
# another); page views write, so reset the database after.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
DB="${HYSCRIBE_DB_CONTAINER:-hyscribe-default-install-db}"
BASE=http://127.0.0.1:8081
PORT="${HYSCRIBE_PHP_PORT:-8081}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
OUT="$ROOT/crates/hyscribe-http/tests/golden/search-order.tsv"
TMP=$(mktemp)
sql() { "$DOCKER" exec -i "$DB" mariadb -uroot -preference-only wordpress; }
cleanup() {
  echo 'DELETE FROM wp_posts WHERE ID BETWEEN 911 AND 916' | sql
  rm -f "$TMP"
}
trap cleanup EXIT
sql < "$ROOT/reference/search-order/content.sql"
: > "$OUT"
grep -v '^#' "$ROOT/reference/search-order/requests.list" | while IFS= read -r url; do
  status=$(curl -g -s --connect-to "127.0.0.1:8081:127.0.0.1:$PORT" -o "$TMP" -w '%{http_code}' "$BASE$url")
  case "$url" in
    *feed=*) ids=$(grep -oE '<guid[^>]*>[^<]*\?p=[0-9]+' "$TMP" | grep -oE '[0-9]+$' | paste -sd, || true) ;;
    *) ids=$(grep -oE 'wp-block-post post-[0-9]+' "$TMP" | grep -oE '[0-9]+$' | paste -sd, || true) ;;
  esac
  printf '%s\t%s\t%s\n' "$url" "$status" "$ids" >> "$OUT"
done
cat "$OUT"
