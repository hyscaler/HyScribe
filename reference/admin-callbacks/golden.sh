#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records what determine_locale() answers the plugin the test extension
# stands in for (reference/plugins/hyscribe-test, `ext_hooks` at `locale`)
# on an admin page, in admin-ajax.php and on the front end, and the admin
# pages whose callback fails (`page-fails`), for the requests of
# requests.list as the administrator or a visitor, into
# crates/hyscribe-http/tests/golden/admin-callbacks.tsv:
#   state<TAB>user's locale<TAB>site's<TAB>who<TAB>Accept<TAB>path<TAB>status<TAB>hex(kept)
# Kept is the locale printed, or a failed page from its wpbody-content on.
# The options and user meta are put back after; logging in writes a session.
# Start from a fresh db.sh up and php.sh up with
# HYSCRIBE_PHP_HOME=http://127.0.0.1:8081, and take both down after.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
DB="${HYSCRIBE_DB_CONTAINER:-hyscribe-default-install-db}"
BASE=http://127.0.0.1:8081
CONNECT=(--connect-to "127.0.0.1:8081:127.0.0.1:${HYSCRIBE_PHP_PORT:-8081}")
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
OUT="$ROOT/crates/hyscribe-http/tests/golden/admin-callbacks.tsv"
MU=/var/www/html/wp-content/mu-plugins
TMP=$(mktemp)
JAR=$(mktemp)
KEPT=$(mktemp)
sql() { "$DOCKER" exec -i "$DB" mariadb -uroot -preference-only -N --raw wordpress; }
cleanup() {
  sql < "$KEPT"
  rm -f "$TMP" "$JAR" "$KEPT"
  "$DOCKER" exec "$NAME" rm -f "$MU/hyscribe-test.php"
}
curl -s -o /dev/null "${CONNECT[@]}" -c "$JAR" -b 'wordpress_test_cookie=WP%20Cookie%20check' \
  --data-urlencode 'log=admin' --data-urlencode 'pwd=reference-only-password' -d 'testcookie=1' "$BASE/wp-login.php"
"$DOCKER" exec "$DB" mariadb-dump -uroot -preference-only wordpress wp_options wp_usermeta > "$KEPT"
trap cleanup EXIT
"$DOCKER" exec "$NAME" mkdir -p "$MU"
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-test.php" < "$ROOT/reference/plugins/hyscribe-test/hyscribe-test.php"
: > "$OUT"
while IFS=$'\t' read -r state own site who accept path; do
  case "$state" in '#'*) continue ;; esac
  sql < "$KEPT"
  echo "INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('ext_hooks', '$state', 'auto')" | sql
  [ "$own" = - ] || echo "UPDATE wp_usermeta SET meta_value = '$own' WHERE user_id = 1 AND meta_key = 'locale'" | sql
  [ "$site" = - ] || echo "INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('WPLANG', '$site', 'auto') ON DUPLICATE KEY UPDATE option_value = VALUES(option_value)" | sql
  send=(-g -s -o "$TMP" -w '%{http_code}' "${CONNECT[@]}")
  [ "$who" = visitor ] || send+=(-b "$JAR")
  [ "$accept" = - ] || send+=(-H 'Accept: application/json')
  status=$(curl "${send[@]}" "$BASE$path")
  if [ "$state" = locale ]; then
    kept=$(grep -o '<i class="ext-locale">[^<]*</i>' "$TMP" | xxd -p | tr -d '\n' || true)
  else
    kept=$(perl -0777 -ne 'print $1 if /(<div id="wpbody-content">.*)\z/s' "$TMP" | xxd -p | tr -d '\n')
  fi
  printf '%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\n' "$state" "$own" "$site" "$who" "$accept" "$path" "$status" "$kept" >> "$OUT"
done < "$ROOT/reference/admin-callbacks/requests.list"
wc -l "$OUT"
