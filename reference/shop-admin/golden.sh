#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records what hs-admin's PHP answers the shop's admin of the plugin the test
# extension stands in for (reference/plugins/hyscribe-test, the states of
# `ext_hooks` that start with `store`), over reference/catalog/content.sql,
# reference/rest/users.sql and content.sql: where an attachment's parent is
# edited, a page of its own under the products' menu and its bulk actions,
# the styles and scripts of the admin's screens in order with their media
# and the post being edited as their version, and an admin_init that sends
# the user out, for the requests of requests.list, into
# crates/hyscribe-http/tests/golden/shop-admin.tsv:
#   state<TAB>who<TAB>method<TAB>path<TAB>status<TAB>location<TAB>hex(kept)
# An Ajax POST carries its query as its body.
# The id of a post a screen makes is kept as pNEW. The posts, users and
# options are put back after. Start from a fresh db.sh up and php.sh up with
# HYSCRIBE_PHP_HOME=http://127.0.0.1:8081, and take both down after.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
DB="${HYSCRIBE_DB_CONTAINER:-hyscribe-default-install-db}"
BASE=http://127.0.0.1:8081
CONNECT=(--connect-to "127.0.0.1:8081:127.0.0.1:${HYSCRIBE_PHP_PORT:-8081}")
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
OUT="$ROOT/crates/hyscribe-http/tests/golden/shop-admin.tsv"
MU=/var/www/html/wp-content/mu-plugins
REVIEWS="$BASE/wp-admin/edit.php?post_type=ext_product&page=hyscribe-test-reviews"
WORK=$(mktemp -d)
sql() { "$DOCKER" exec -i "$DB" mariadb -uroot -preference-only -N --raw wordpress; }
dump() { "$DOCKER" exec "$DB" mariadb-dump -uroot -preference-only wordpress; }
dump > "$WORK/first.sql"
cleanup() {
  sql < "$WORK/first.sql"
  rm -rf "$WORK"
  "$DOCKER" exec "$NAME" rm -f "$MU/hyscribe-test.php"
}
trap cleanup EXIT
sql < "$ROOT/reference/rest/users.sql"
sql < "$ROOT/reference/catalog/content.sql"
sql < "$ROOT/reference/shop-admin/content.sql"
for who in admin editor author subscriber; do
  curl -s -o /dev/null "${CONNECT[@]}" -c "$WORK/$who" -b 'wordpress_test_cookie=WP%20Cookie%20check' \
    --data-urlencode "log=$who" --data-urlencode 'pwd=reference-only-password' -d 'testcookie=1' "$BASE/wp-login.php"
done
"$DOCKER" exec "$NAME" mkdir -p "$MU"
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-test.php" < "$ROOT/reference/plugins/hyscribe-test/hyscribe-test.php"
dump > "$WORK/kept.sql"
: > "$WORK/out"
while IFS=$'\t' read -r state who method path; do
  case "$state" in '#'*) continue ;; esac
  sql < "$WORK/kept.sql"
  echo "INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('ext_hooks', '$state', 'auto')" | sql
  send=(-g -s "${CONNECT[@]}")
  [ "$who" = visitor ] || send+=(-b "$WORK/$who")
  asked="$path"
  if [[ "$path" == *%nonce%* ]]; then
    nonce=$(curl "${send[@]}" "$REVIEWS" | grep -o 'name="_wpnonce" value="[0-9a-f]*"' | grep -o '[0-9a-f]\{10\}')
    asked="${path/\%nonce\%/$nonce}"
  fi
  case "$method $path" in
    'POST admin-ajax.php?'*) send+=(-d "${path#*\?}"); asked=admin-ajax.php ;;
    POST*) send+=(-X POST -d '') ;;
  esac
  answer=$(curl "${send[@]}" -o "$WORK/body" -w '%{http_code}\t%{redirect_url}' "$BASE/wp-admin/$asked")
  kept=$(perl -0777 "$ROOT/reference/shop-admin/kept.pl" "$path" "$WORK/body" | xxd -p | tr -d '\n')
  printf '%s\t%s\t%s\t%s\t%s\t%s\n' "$state" "$who" "$method" "$path" "$answer" "$kept" >> "$WORK/out"
done < "$ROOT/reference/shop-admin/requests.list"
mv "$WORK/out" "$OUT"
wc -l "$OUT"
