#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records what is_robots(), is_favicon(), is_trackback() and the conditional
# tags they turn off answer the plugin the test extension stands in for
# (reference/plugins/hyscribe-test, `ext_hooks` at `kinds`) on send_headers,
# wp, template_redirect before and after redirect_canonical(), and wp_head,
# for each request of requests.list as a visitor, into
# crates/hyscribe-http/tests/golden/query-kinds.tsv:
#   options<TAB>path<TAB>status<TAB><hook>:<true tags>;...
# The options are plain (`-`), page 2 as the front page (`front`) or the
# permalinks /%postname%/ (`pretty`). The options table is put back after;
# start from a fresh db.sh up and php.sh up with
# HYSCRIBE_PHP_HOME=http://127.0.0.1:8081, and take both down after.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
DB="${HYSCRIBE_DB_CONTAINER:-hyscribe-default-install-db}"
BASE=http://127.0.0.1:8081
CONNECT=(--connect-to "127.0.0.1:8081:127.0.0.1:${HYSCRIBE_PHP_PORT:-8081}")
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
OUT="$ROOT/crates/hyscribe-http/tests/golden/query-kinds.tsv"
MU=/var/www/html/wp-content/mu-plugins
OPTIONS=$(mktemp)
sql() { "$DOCKER" exec -i "$DB" mariadb -uroot -preference-only -N --raw wordpress; }
"$DOCKER" exec "$DB" mariadb-dump -uroot -preference-only wordpress wp_options > "$OPTIONS"
cleanup() {
  sql < "$OPTIONS"
  rm -f "$OPTIONS"
  "$DOCKER" exec "$NAME" rm -f "$MU/hyscribe-test.php"
}
trap cleanup EXIT
"$DOCKER" exec "$NAME" mkdir -p "$MU"
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-test.php" < "$ROOT/reference/plugins/hyscribe-test/hyscribe-test.php"
: > "$OUT"
while IFS=$'\t' read -r options path; do
  case "$options" in
    '#'*) continue ;;
    front) set="UPDATE wp_options SET option_value = IF(option_name = 'show_on_front', 'page', '2') WHERE option_name IN ('show_on_front', 'page_on_front');" ;;
    pretty) set="UPDATE wp_options SET option_value = '/%postname%/' WHERE option_name = 'permalink_structure';" ;;
    *) set= ;;
  esac
  echo "$set INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('ext_hooks', 'kinds', 'auto'), ('ext_ran', '', 'auto')" | sql
  status=$(curl -g -s -o /dev/null -w '%{http_code}' "${CONNECT[@]}" "$BASE$path")
  ran=$(echo "SELECT option_value FROM wp_options WHERE option_name = 'ext_ran'" | sql)
  printf '%s\t%s\t%s\t%s\n' "$options" "$path" "$status" "$ran" >> "$OUT"
  sql < "$OPTIONS"
done < "$ROOT/reference/query-kinds/requests.list"
wc -l "$OUT"
