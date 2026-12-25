#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records who may see and change the posts of a type with capabilities of
# its own (`ext_ticket` of reference/plugins/hyscribe-test, `ext_screens`
# set), over reference/rest/users.sql and content.sql, into
# crates/hyscribe-http/tests/golden/extension-own-caps.tsv:
#   view<TAB>jar<TAB>path<TAB>status           the post on the front end
#   may<TAB>jar<TAB>post<TAB>status<TAB>answer  the Ajax action ext_may
# as a visitor (-), each role, the keeper of the tickets and their clerk.
# Only the users' stored capabilities count: the must-use plugin
# stored-caps.php, removed after, takes off what the plugin gives by filter.
# Needs php.sh up over a fresh db.sh up; reset the database after.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
DB="${HYSCRIBE_DB_CONTAINER:-hyscribe-default-install-db}"
BASE="${HYSCRIBE_PHP_URL:-http://127.0.0.1:${HYSCRIBE_PHP_PORT:-8081}}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
OUT="$ROOT/crates/hyscribe-http/tests/golden/extension-own-caps.tsv"
PLUGIN=/var/www/html/wp-content/plugins/hyscribe-test
MU=/var/www/html/wp-content/mu-plugins
TMP=$(mktemp -d)
sql() { "$DOCKER" exec -i "$DB" mariadb -uroot -preference-only wordpress; }
cleanup() {
  rm -rf "$TMP"
  "$DOCKER" exec "$NAME" rm -rf "$PLUGIN" "$MU/hyscribe-stored-caps.php"
}
trap cleanup EXIT
"$DOCKER" exec "$NAME" mkdir -p "$PLUGIN" "$MU"
"$DOCKER" exec -i "$NAME" sh -c "cat > $PLUGIN/hyscribe-test.php" < "$ROOT/reference/plugins/hyscribe-test/hyscribe-test.php"
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-stored-caps.php" < "$ROOT/reference/own-caps/stored-caps.php"
printf "UPDATE wp_options SET option_value = 'a:1:{i:0;s:31:\"hyscribe-test/hyscribe-test.php\";}' WHERE option_name = 'active_plugins';\n" | sql
cat "$ROOT/reference/rest/users.sql" "$ROOT/reference/own-caps/content.sql" | sql
jars=(- administrator editor author contributor subscriber keeper clerk)
for who in "${jars[@]:1}"; do
  login=$who
  [ "$who" = administrator ] && login=admin
  curl -s -o /dev/null -c "$TMP/$who.jar" -b 'wordpress_test_cookie=WP%20Cookie%20check' \
    --data-urlencode "log=$login" --data-urlencode 'pwd=reference-only-password' -d 'testcookie=1' "$BASE/wp-login.php"
done
: > "$OUT"
for who in "${jars[@]}"; do
  jar=()
  [ "$who" = - ] || jar=(-b "$TMP/$who.jar")
  for id in $(seq 9801 9808); do
    path="/?post_type=ext_ticket&p=$id"
    [ "$id" -lt 9807 ] || path="/?p=$id"
    status=$(curl -s -o /dev/null -w '%{http_code}' ${jar[@]+"${jar[@]}"} "$BASE$path")
    printf 'view\t%s\t%s\t%s\n' "$who" "$path" "$status" >> "$OUT"
    status=$(curl -s -o "$TMP/body" -w '%{http_code}' ${jar[@]+"${jar[@]}"} -d action=ext_may -d "id=$id" "$BASE/wp-admin/admin-ajax.php")
    printf 'may\t%s\t%s\t%s\t%s\n' "$who" "$id" "$status" "$(cat "$TMP/body")" >> "$OUT"
  done
done
wc -l "$OUT"
