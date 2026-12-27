#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records what PHP does of what a shop's staff asks of the plugin the test
# extension stands in for (reference/plugins/hyscribe-test, its Ajax action
# ext_staff), as each role logged in through wp-login.php and as a visitor,
# for the lines of a list one after another over reference/rest/users.sql and
# the list's own rows:
#   comments   reviews marked as spam, trashed and put back (comments.list over
#              comments.sql), into extension-staff-comments.tsv
# each line of crates/hyscribe-http/tests/golden/ being
#   jar<TAB>form<TAB>status<TAB>answer<TAB>rows
# with the rows its row file reads after the request. Start from a fresh
# db.sh up and php.sh up, and reset the database after.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
DB="${HYSCRIBE_DB_CONTAINER:-hyscribe-default-install-db}"
BASE="${HYSCRIBE_PHP_URL:-http://127.0.0.1:${HYSCRIBE_PHP_PORT:-8081}}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
HERE="$ROOT/reference/shop-staff"
LIST="${1:-}"
case "$LIST" in
  comments) ROWS="$HERE/comment-rows.sql" ;;
  *) echo "usage: $0 comments" >&2; exit 2 ;;
esac
OUT="$ROOT/crates/hyscribe-http/tests/golden/extension-staff-$LIST.tsv"
PLUGIN=/var/www/html/wp-content/plugins/hyscribe-test
TMP=$(mktemp -d)
sql() { "$DOCKER" exec -i "$DB" mariadb -uroot -preference-only -N --raw wordpress; }
cleanup() {
  rm -rf "$TMP"
  "$DOCKER" exec "$NAME" rm -rf "$PLUGIN"
}
trap cleanup EXIT
"$DOCKER" exec "$NAME" mkdir -p "$PLUGIN"
"$DOCKER" exec -i "$NAME" sh -c "cat > $PLUGIN/hyscribe-test.php" < "$ROOT/reference/plugins/hyscribe-test/hyscribe-test.php"
printf "UPDATE wp_options SET option_value = 'a:1:{i:0;s:31:\"hyscribe-test/hyscribe-test.php\";}' WHERE option_name = 'active_plugins';\n" | sql
sql < "$ROOT/reference/rest/users.sql"
sql < "$HERE/$LIST.sql"
for who in administrator editor author contributor subscriber; do
  login=$who
  [ "$who" = administrator ] && login=admin
  curl -s -o /dev/null -c "$TMP/$who.jar" -b 'wordpress_test_cookie=WP%20Cookie%20check' \
    --data-urlencode "log=$login" --data-urlencode 'pwd=reference-only-password' -d 'testcookie=1' "$BASE/wp-login.php"
done
: > "$OUT"
while IFS=$'\t' read -r jar form; do
  args=(-s -o "$TMP/body" -D "$TMP/headers" --data-urlencode action=ext_staff)
  [ "$jar" = - ] || args+=(-b "$TMP/$jar.jar")
  rest="$form & "
  while [ -n "$rest" ]; do
    args+=(--data-urlencode "${rest%% & *}")
    rest="${rest#* & }"
  done
  curl "${args[@]}" "$BASE/wp-admin/admin-ajax.php"
  status=$(head -1 "$TMP/headers" | cut -d' ' -f2)
  rows=$(sql < "$ROWS" | paste -sd'~' | sed 's/~/ ~ /g')
  printf '%s\t%s\t%s\t%s\t%s\n' "$jar" "$form" "$status" "$(cat "$TMP/body")" "$rows" >> "$OUT"
done < <(grep -v '^#' "$HERE/$LIST.list")
wc -l "$OUT"
