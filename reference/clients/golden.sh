#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records the REST API's answers to API clients with WooCommerce's REST API
# keys, as WooCommerce's own authentication (reference/clients/clients.php)
# checks them, to the routes of the plugin the test extension stands in for
# (reference/plugins/hyscribe-test) while `ext_clients` is set, for each
# request of requests.list, into
# crates/hyscribe-http/tests/golden/clients.tsv:
#   scheme<TAB>method<TAB>path sent<TAB>Authorization<TAB>body<TAB>time
#   <TAB>status<TAB>headers<TAB>answer<TAB>keys after
# The time is PHP's when it checked the key (X-Ext-Time), the keys each
# key's ID, nonces and last access. An https request is taken as HTTPS, as
# HyScribe takes a site whose URLs are https. keys.sql is put back before each
# request. Run reference/clients/pin.sh first, then start from a fresh
# db.sh up and php.sh up with HYSCRIBE_PHP_HOME at http://127.0.0.1:8081;
# its table, plugin and options are taken away after.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
DB="${HYSCRIBE_DB_CONTAINER:-hyscribe-default-install-db}"
BASE="${HYSCRIBE_PHP_URL:-http://127.0.0.1:${HYSCRIBE_PHP_PORT:-8081}}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
HERE="$ROOT/reference/clients"
OUT="$ROOT/crates/hyscribe-http/tests/golden/clients.tsv"
CLASS="$ROOT/target/pinned-woocommerce/class-wc-rest-authentication.php"
PLUGIN=/var/www/html/wp-content/plugins/hyscribe-test
MU=/var/www/html/wp-content/mu-plugins
KEEP='^(allow|cache-control|www-authenticate|x-wp-nonce): '
[ -f "$CLASS" ] || { echo "run reference/clients/pin.sh first" >&2; exit 1; }
HEADERS=$(mktemp)
BODY=$(mktemp)
OPTIONS=$(mktemp)
sql() { "$DOCKER" exec -i "$DB" mariadb -uroot -preference-only -N -B wordpress "$@"; }
"$DOCKER" exec "$DB" mariadb-dump -uroot -preference-only wordpress wp_options > "$OPTIONS"
cleanup() {
  echo "DROP TABLE IF EXISTS wp_woocommerce_api_keys;" | sql
  sql < "$OPTIONS"
  rm -f "$HEADERS" "$BODY" "$OPTIONS"
  "$DOCKER" exec "$NAME" rm -rf "$PLUGIN" "$MU/hyscribe-clients" "$MU/hyscribe-clients.php"
}
trap cleanup EXIT
"$DOCKER" exec "$NAME" mkdir -p "$PLUGIN" "$MU/hyscribe-clients"
"$DOCKER" exec -i "$NAME" sh -c "cat > $PLUGIN/hyscribe-test.php" < "$ROOT/reference/plugins/hyscribe-test/hyscribe-test.php"
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-clients/class-wc-rest-authentication.php" < "$CLASS"
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-clients.php" < "$HERE/clients.php"
sql < "$HERE/content.sql"
printf "UPDATE wp_options SET option_value = 'a:1:{i:0;s:31:\"hyscribe-test/hyscribe-test.php\";}' WHERE option_name = 'active_plugins';\n" | sql
home="${HYSCRIBE_PHP_HOME:-http://127.0.0.1:8081}"
host=${home#*://}
expand() {
  local text="$1" n digit letter
  for n in 1 2 3 4 5; do
    digit=$(printf "%040d" 0 | tr 0 "$n")
    letter=$(printf "%040d" 0 | tr 0 "$(echo abcde | cut -c"$n")")
    text=${text//%k$n%/ck_$digit}
    text=${text//%s$n%/cs_$letter}
  done
  printf '%s' "$text"
}
: > "$OUT"
while IFS=$'\t' read -r scheme method path auth body; do
  case "$scheme" in '#'* | '') continue ;; esac
  path=$(expand "$path")
  auth=$(expand "$auth")
  sql < "$HERE/keys.sql"
  IFS=$'\t' read -r sent authorization signed < <("$DOCKER" exec -i "$NAME" php -- "$scheme" "$scheme://$host" "$method" "$path" "$body" "$auth" < "$HERE/sign.php")
  args=(-X "$method" -H "Host: $host")
  if [ "$method" = HEAD ]; then args=(--head -H "Host: $host"); fi
  if [ "$scheme" = https ]; then args+=(-H "X-Ext-Https: 1"); fi
  if [ "$authorization" != - ]; then args+=(-H "Authorization: $authorization"); fi
  if [ "$body" != - ]; then args+=(--data-raw "$body"); fi
  curl -s -o "$BODY" -D "$HEADERS" "${args[@]}" "$BASE$sent"
  # A HEAD request's headers are its output: it has no body.
  if [ "$method" = HEAD ]; then : > "$BODY"; fi
  status=$(head -1 "$HEADERS" | cut -d' ' -f2)
  time=$(tr -d '\r' < "$HEADERS" | sed -nE 's/^[Xx]-[Ee]xt-[Tt]ime: //p')
  kept=$(tr -d '\r' < "$HEADERS" | sed -E 's/^([^:]+):/\L\1:/' | { grep -E "$KEEP" || true; } \
    | sort -s -t: -k1,1 | sed ':a;N;$!ba;s/\n/ | /g')
  keys=$(echo "SELECT GROUP_CONCAT(CONCAT_WS(' ~ ', key_id, IFNULL(nonces, '-'), IFNULL(last_access, '-')) ORDER BY key_id SEPARATOR ' | ') FROM wp_woocommerce_api_keys;" | sql)
  # The last access is the time checked, unless the clock turned between.
  others=${keys//2001-09-09 01:46:40/}
  others=${others//$(date -u -d "@${time:-$signed}" '+%F %T')/}
  case "$others" in *[0-9]:[0-9][0-9]:[0-9][0-9]*) echo "a last access is not at the time checked: $sent" >&2 ;; esac
  printf '%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\n' "$scheme" "$method" "$sent" "$authorization" "$body" "${time:--}" "$status" "$kept" "$(cat "$BODY")" "$keys" >> "$OUT"
done < "$HERE/requests.list"
wc -l "$OUT"
