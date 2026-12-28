#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records the hooks of a user's screens and checks (login_message,
# personal_options, wp_meta, removable_query_args, clear_auth_cookie and
# user_has_cap) as the plugin the test extension stands in for uses them in
# its user-hooks states, over reference/rest/users.sql and content.sql, into
# crates/hyscribe-http/tests/golden/user-hooks.tsv:
#   page<TAB>case<TAB>state<TAB>jar<TAB>path<TAB>start<TAB>end<TAB>hex(text)  pages.list's
#   may<TAB>state<TAB>jar<TAB>id<TAB>answer  the Ajax action ext_may
#   ran<TAB>case<TAB>hooks               what fired at a reauth and a logout
# and golden.php's lines into crates/hyscribe-auth/tests/golden/user-has-cap.tsv.
# Needs python3 and php.sh up (HYSCRIBE_PHP_HOME=http://127.0.0.1:8081) over a
# fresh db.sh up; reset the database after.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
DB="${HYSCRIBE_DB_CONTAINER:-hyscribe-default-install-db}"
BASE="${HYSCRIBE_PHP_URL:-http://127.0.0.1:${HYSCRIBE_PHP_PORT:-8081}}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
HERE="$ROOT/reference/user-hooks"
OUT="$ROOT/crates/hyscribe-http/tests/golden/user-hooks.tsv"
OUT_CAPS="$ROOT/crates/hyscribe-auth/tests/golden/user-has-cap.tsv"
PLUGIN=/var/www/html/wp-content/plugins/hyscribe-test
TMP=$(mktemp -d)
sql() { "$DOCKER" exec -i "$DB" mariadb -uroot -preference-only -N wordpress; }
trap 'rm -rf "$TMP"; "$DOCKER" exec "$NAME" rm -rf "$PLUGIN"' EXIT
"$DOCKER" exec -i "$NAME" php /dev/stdin < "$HERE/golden.php" > "$OUT_CAPS"
"$DOCKER" exec "$NAME" mkdir -p "$PLUGIN"
"$DOCKER" exec -i "$NAME" sh -c "cat > $PLUGIN/hyscribe-test.php" < "$ROOT/reference/plugins/hyscribe-test/hyscribe-test.php"
printf "UPDATE wp_options SET option_value = 'a:1:{i:0;s:31:\"hyscribe-test/hyscribe-test.php\";}' WHERE option_name = 'active_plugins';\n" | sql
cat "$ROOT/reference/rest/users.sql" "$HERE/content.sql" | sql
state() {
  printf "DELETE FROM wp_options WHERE option_name IN ('ext_hooks', 'ext_ran');
    INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('ext_hooks', '%s', 'auto');\n" "$1" | sql
}
asked() {
  local who=$1 path=$2
  shift 2
  local jar=()
  [ "$who" = - ] || jar=(-b "$TMP/$who.jar")
  curl -s -H 'Host: 127.0.0.1:8081' ${jar[@]+"${jar[@]}"} "$@" "$BASE$path"
}
state off
jars=(administrator editor author subscriber)
for who in "${jars[@]}"; do
  login=$who
  [ "$who" = administrator ] && login=admin
  curl -s -o /dev/null -H 'Host: 127.0.0.1:8081' -c "$TMP/$who.jar" -b 'wordpress_test_cookie=WP%20Cookie%20check' \
    --data-urlencode "log=$login" --data-urlencode 'pwd=reference-only-password' -d 'testcookie=1' "$BASE/wp-login.php"
done
: > "$OUT"
while IFS=$'\t' read -r name state who path start end; do
  case $name in '#'*) continue ;; esac
  state "$state"
  asked "$who" "$path" > "$TMP/page"
  text=$(python3 -c '
import sys
page = open(sys.argv[1], "rb").read()
start, end = (part.encode() for part in sys.argv[2:4])
at = page.find(start)
print("" if at < 0 else page[at:page.index(end, at)].hex())' "$TMP/page" "$start" "$end")
  printf 'page\t%s\t%s\t%s\t%s\t%s\t%s\t%s\n' "$name" "$state" "$who" "$path" "$start" "$end" "$text" >> "$OUT"
done < "$HERE/pages.list"
for state in user-hooks off; do
  state "$state"
  for who in "${jars[@]}"; do
    for id in 7 8; do
      printf 'may\t%s\t%s\t%s\t%s\n' "$state" "$who" "$id" "$(asked "$who" /wp-admin/admin-ajax.php \
        -d "action=ext_may&id=$id&caps=ext_lent,ext_open,ext_cap,edit_posts,manage_options")" >> "$OUT"
    done
  done
done
ran() {
  printf 'ran\t%s\t%s\n' "$1" "$(echo "SELECT option_value FROM wp_options WHERE option_name = 'ext_ran'" | sql)" >> "$OUT"
}
state user-hooks
asked administrator '/wp-login.php?reauth=1' > /dev/null
ran reauth
state user-hooks
asked - '/wp-login.php' > /dev/null
ran login
out=$(asked administrator /wp-admin/index.php | grep -o 'action=logout[^"]*_wpnonce=[0-9a-f]*' | head -n 1 | sed 's/&#038;/\&/g; s/&amp;/\&/g')
state user-hooks
asked administrator "/wp-login.php?$out" > /dev/null
ran logout
wc -l "$OUT" "$OUT_CAPS"
