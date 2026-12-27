#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records the cookies and headers PHP sends with the plugin the test
# extension stands in for (reference/plugins/hyscribe-test) active, for each
# request of requests.list as a visitor, over content.sql, which it adds and
# deletes after, into crates/hyscribe-http/tests/golden/extension-headers.tsv:
#   state<TAB>method<TAB>path<TAB>request headers<TAB>status<TAB>headers
# A request with an `If-` header goes to PHP's own server in the container,
# as Apache keeps most headers off a 304, as does one with a `Range`, which
# Apache answers a part of the page for.
# The headers are those of KEEP, names in lower case, sorted by name with
# " | " between them, and a cookie's Max-Age that counts down as `%left%`.
# Every request names the host 127.0.0.1:8081, the site's as the tests serve
# it: start from a fresh db.sh up and php.sh up with HYSCRIBE_PHP_HOME at
# http://127.0.0.1:8081. The options are put back after.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
DB="${HYSCRIBE_DB_CONTAINER:-hyscribe-default-install-db}"
BASE="${HYSCRIBE_PHP_URL:-http://127.0.0.1:${HYSCRIBE_PHP_PORT:-8081}}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
HERE="$ROOT/reference/headers"
OUT="$ROOT/crates/hyscribe-http/tests/golden/extension-headers.tsv"
PLUGIN=/var/www/html/wp-content/plugins/hyscribe-test
KEEP='^(set-cookie|cache-control|expires|pragma|vary|allow|location|nonce|cart-token|x-robots-tag|x-ext-[a-z]+|referrer-policy|access-control-[a-z-]+): '
OWN=127.0.0.1:8090
TMP=$(mktemp)
OPTIONS=$(mktemp)
sql() { "$DOCKER" exec -i "$DB" mariadb -uroot -preference-only wordpress "$@"; }
"$DOCKER" exec "$DB" mariadb-dump -uroot -preference-only wordpress wp_options > "$OPTIONS"
cleanup() {
  echo "DELETE FROM wp_posts WHERE ID = 7501;" | sql
  sql < "$OPTIONS"
  rm -f "$TMP" "$OPTIONS"
  "$DOCKER" exec "$NAME" rm -rf "$PLUGIN"
}
trap cleanup EXIT
"$DOCKER" exec "$NAME" mkdir -p "$PLUGIN"
"$DOCKER" exec -i "$NAME" sh -c "cat > $PLUGIN/hyscribe-test.php" < "$ROOT/reference/plugins/hyscribe-test/hyscribe-test.php"
sql < "$HERE/content.sql"
printf "UPDATE wp_options SET option_value = 'a:1:{i:0;s:31:\"hyscribe-test/hyscribe-test.php\";}' WHERE option_name = 'active_plugins';\n" | sql
"$DOCKER" exec -d "$NAME" timeout 600 php -S "$OWN" -t /var/www/html
until "$DOCKER" exec "$NAME" curl -s -o /dev/null "http://$OWN/wp-includes/images/blank.gif"; do sleep 1; done
: > "$OUT"
while IFS=$'\t' read -r state method path sent; do
  case "$state" in '#'*) continue ;; esac
  printf "DELETE FROM wp_options WHERE option_name = 'ext_hooks'; INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('ext_hooks', '%s', 'auto');\n" "$state" | sql
  args=(-X "$method" -H "Host: 127.0.0.1:8081")
  if [ "$method" = HEAD ]; then args=(--head -H "Host: 127.0.0.1:8081"); fi
  IFS='|' read -ra headers <<< "$sent"
  for header in "${headers[@]}"; do args+=(-H "$header"); done
  case "$sent" in
    If-*|Range:*) "$DOCKER" exec "$NAME" curl -s -o /dev/null -D - "${args[@]}" "http://$OWN$path" > "$TMP" < /dev/null ;;
    *) curl -s -o /dev/null -D "$TMP" "${args[@]}" "$BASE$path" ;;
  esac
  status=$(head -1 "$TMP" | cut -d' ' -f2)
  kept=$(tr -d '\r' < "$TMP" | sed -E 's/^([^:]+):/\L\1:/' | { grep -E "$KEEP" || true; } \
    | sed -E 's/Max-Age=[1-9][0-9]*/Max-Age=%left%/' | sort -s -t: -k1,1 | sed ':a;N;$!ba;s/\n/ | /g')
  printf '%s\t%s\t%s\t%s\t%s\t%s\n' "$state" "$method" "$path" "$sent" "$status" "$kept" >> "$OUT"
done < "$HERE/requests.list"
wc -l "$OUT"
