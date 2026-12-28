#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records what the content filter and the block of the plugin the test
# extension stands in for (reference/plugins/hyscribe-test, `ext_hooks` at
# `rest-content` and `interactivity`) read of the request and answer while
# the REST API renders them, for the requests of requests.list as the administrator, into
# crates/hyscribe-http/tests/golden/rest-content.tsv:
#   state<TAB>method<TAB>path<TAB>body<TAB>status<TAB>hex(kept)
# Kept is each filter's comment in the raw answer, or the block page 2 holds
# in `interactivity`. The database is put back after each write; start from a fresh
# db.sh up and php.sh up with HYSCRIBE_PHP_HOME=http://127.0.0.1:8081, and
# take both down after.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
DB="${HYSCRIBE_DB_CONTAINER:-hyscribe-default-install-db}"
BASE=http://127.0.0.1:8081
CONNECT=(--connect-to "127.0.0.1:8081:127.0.0.1:${HYSCRIBE_PHP_PORT:-8081}")
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
OUT="$ROOT/crates/hyscribe-http/tests/golden/rest-content.tsv"
PLUGIN=/var/www/html/wp-content/plugins/hyscribe-test
TMP=$(mktemp)
JAR=$(mktemp)
KEPT=$(mktemp)
sql() { "$DOCKER" exec -i "$DB" mariadb -uroot -preference-only -N --raw wordpress; }
"$DOCKER" exec "$DB" mariadb-dump -uroot -preference-only wordpress > "$KEPT"
cleanup() {
  sql < "$KEPT"
  rm -f "$TMP" "$JAR" "$KEPT"
  "$DOCKER" exec "$NAME" rm -rf "$PLUGIN"
}
trap cleanup EXIT
"$DOCKER" cp -q "$ROOT/reference/plugins/hyscribe-test" "$NAME:$PLUGIN"
: > "$OUT"
while IFS=$'\t' read -r state method path body; do
  case "$state" in '#'*) continue ;; esac
  sql < "$KEPT"
  echo "INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('ext_hooks', '$state', 'auto'); UPDATE wp_options SET option_value = 'a:1:{i:0;s:31:\"hyscribe-test/hyscribe-test.php\";}' WHERE option_name = 'active_plugins'" | sql
  [ "$state" != interactivity ] || echo "UPDATE wp_posts SET post_content = '<!-- wp:hyscribe-test/live /-->' WHERE ID = 2" | sql
  curl -s -o /dev/null "${CONNECT[@]}" -c "$JAR" -b 'wordpress_test_cookie=WP%20Cookie%20check' \
    --data-urlencode 'log=admin' --data-urlencode 'pwd=reference-only-password' -d 'testcookie=1' "$BASE/wp-login.php"
  nonce=$(curl -s "${CONNECT[@]}" -b "$JAR" "$BASE/wp-admin/admin-ajax.php?action=rest-nonce")
  send=(-g -s -o "$TMP" -w '%{http_code}' "${CONNECT[@]}" -b "$JAR" -H "X-WP-Nonce: $nonce" -X "$method")
  [ "$body" = - ] || send+=(-d "$body")
  status=$(curl "${send[@]}" "$BASE$path")
  case "$state" in
    interactivity) kept=$(grep -oE '<section class=\\"ext-live.*<\\/section>' "$TMP" | xxd -p | tr -d '\n') ;;
    *) kept=$(grep -oE '<!-- ext [0-9a-f]* -->' "$TMP" | xxd -p | tr -d '\n') ;;
  esac
  printf '%s\t%s\t%s\t%s\t%s\t%s\n' "$state" "$method" "$path" "$body" "$status" "$kept" >> "$OUT"
done < "$ROOT/reference/rest-content/requests.list"
wc -l "$OUT"
