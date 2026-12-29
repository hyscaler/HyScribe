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
#   customers  a customer's email address and password changed (customers.list
#              over customers.sql), into extension-staff-customers.tsv
#   deletes    a customer deleted (deletes.list over customers.sql and
#              deletes.sql), into extension-staff-deletes.tsv
#   registered the same with tickets and leases, into extension-staff-registered.tsv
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
JARS=""
case "$LIST" in
  comments) ROWS="$HERE/comment-rows.sql" ;;
  customers) ROWS="$HERE/customer-rows.sql" JARS="ann bob dan lead" ;;
  deletes|registered) ROWS="$HERE/delete-rows.sql" JARS="ann bob dan lead" ;;
  *) echo "usage: $0 comments|customers|deletes|registered" >&2; exit 2 ;;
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
login() {
  curl -s -o /dev/null -c "$TMP/$1.jar" -b 'wordpress_test_cookie=WP%20Cookie%20check' \
    --data-urlencode "log=$2" --data-urlencode 'pwd=reference-only-password' -d 'testcookie=1' "$BASE/wp-login.php"
}
AJAX="$BASE/wp-admin/admin-ajax.php"
login administrator admin
[ "$LIST" = comments ] || curl -s -o /dev/null -b "$TMP/administrator.jar" -d 'action=ext_account&op=role' "$AJAX"
case "$LIST" in deletes|registered) sql < "$HERE/customers.sql" ;; esac
sql < "$HERE/$LIST.sql"
for who in editor author contributor subscriber $JARS; do login "$who" "$who"; done
: > "$OUT"
while IFS=$'\t' read -r jar asked; do
  form=$asked cookies=()
  [ "$jar" = - ] || cookies=(-b "$TMP/$jar.jar")
  args=(-s -o "$TMP/body" -D "$TMP/headers" "${cookies[@]}" --data-urlencode action=ext_staff)
  case "$form" in
    *nonce=own*)
      nonce=$(curl -s "${cookies[@]}" -d 'action=ext_staff&op=nonce' "$AJAX" | sed 's/.*"answer":"//; s/".*//')
      form=${form/nonce=own/nonce=$nonce} ;;
  esac
  rest="$form & "
  while [ -n "$rest" ]; do
    args+=(--data-urlencode "${rest%% & *}")
    rest="${rest#* & }"
  done
  curl "${args[@]}" "$AJAX"
  status=$(head -1 "$TMP/headers" | cut -d' ' -f2)
  rows=$(sql < "$ROWS" | paste -sd'~' | sed 's/~/ ~ /g')
  printf '%s\t%s\t%s\t%s\t%s\n' "$jar" "$asked" "$status" "$(cat "$TMP/body")" "$rows" >> "$OUT"
done < <(grep -v '^#' "$HERE/$LIST.list")
wc -l "$OUT"
