#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records which taxonomies exist while the plugin the test extension stands
# in for (reference/plugins/hyscribe-test) registers them in `init` from what
# it stored (its option `ext_init` is `taxonomies`: one for the value of the
# transient `ext_cache` and one for the `level` of each row of its own table
# `wp_ext_log`), as a visitor with plain permalinks, over
# reference/plugins/init.sql, which it adds and deletes after, into
# crates/hyscribe-http/tests/golden/extension-init.tsv:
#   state<TAB>path<TAB>status<TAB>hex(first)<TAB>hex(second)
# The states are those of init-states.list, the SQL of each run before its
# requests, as another process would make the change. For a term page of
# ?ext_product_cat=shoes, ?ext_product_tag=shoes-tag and ?ext_cat_plain=shoes-plain, first is the
# page's title and second its body tag; for the REST API's taxonomies list
# (/?rest_route=/wp/v2/taxonomies) first is the names it lists in order,
# joined by commas, and second is empty. Start from a fresh db.sh up and
# php.sh up with Twenty Twenty-Five; the options table is put back after.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
DB="${HYSCRIBE_DB_CONTAINER:-hyscribe-default-install-db}"
PORT="${HYSCRIBE_PHP_PORT:-8081}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
HERE="$ROOT/reference/plugins"
OUT="${HYSCRIBE_INIT_OUT:-$ROOT/crates/hyscribe-http/tests/golden/extension-init.tsv}"
PLUGIN=/var/www/html/wp-content/plugins/hyscribe-test
TMP=$(mktemp)
OPTIONS=$(mktemp)
sql() { "$DOCKER" exec -i "$DB" mariadb -uroot -preference-only wordpress "$@"; }
"$DOCKER" exec "$DB" mariadb-dump -uroot -preference-only wordpress wp_options > "$OPTIONS"
cleanup() {
  echo "DELETE FROM wp_term_taxonomy WHERE term_taxonomy_id BETWEEN 8001 AND 8003;
    DELETE FROM wp_terms WHERE term_id BETWEEN 8001 AND 8003; DROP TABLE IF EXISTS wp_ext_log;" | sql
  sql < "$OPTIONS"
  rm -f "$TMP" "$OPTIONS"
  "$DOCKER" exec "$NAME" rm -rf "$PLUGIN"
}
trap cleanup EXIT
"$DOCKER" exec "$NAME" mkdir -p "$PLUGIN"
"$DOCKER" exec -i "$NAME" sh -c "cat > $PLUGIN/hyscribe-test.php" < "$HERE/hyscribe-test/hyscribe-test.php"
sql < "$HERE/init.sql"
printf "UPDATE wp_options SET option_value = 'a:1:{i:0;s:31:\"hyscribe-test/hyscribe-test.php\";}' WHERE option_name = 'active_plugins';
  INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('ext_init', 'taxonomies', 'auto');\n" | sql
# Apache's opcache looks for a changed file every two seconds.
sleep 3
get() { curl -s -o "$TMP" -w '%{http_code}' --connect-to "127.0.0.1:8081:127.0.0.1:$PORT" "http://127.0.0.1:8081$1"; }
: > "$OUT"
grep -v '^#' "$HERE/init-states.list" | while IFS=$'\t' read -r state statement; do
  echo "$statement" | sql
  for path in '/?ext_product_cat=shoes' '/?ext_product_tag=shoes-tag' '/?ext_cat_plain=shoes-plain'; do
    status=$(get "$path")
    title=$(php -r 'preg_match( "#<title>.*?</title>#s", file_get_contents( $argv[1] ), $m ); echo $m[0] ?? "";' "$TMP" | xxd -p | tr -d '\n')
    body=$(php -r 'preg_match( "#<body [^>]*>#s", file_get_contents( $argv[1] ), $m ); echo $m[0] ?? "";' "$TMP" | xxd -p | tr -d '\n')
    printf '%s\t%s\t%s\t%s\t%s\n' "$state" "$path" "$status" "$title" "$body" >> "$OUT"
  done
  path='/?rest_route=/wp/v2/taxonomies'
  status=$(get "$path")
  names=$(php -r 'echo implode( ",", array_keys( (array) json_decode( file_get_contents( $argv[1] ), true ) ) );' "$TMP" | xxd -p | tr -d '\n')
  printf '%s\t%s\t%s\t%s\t\n' "$state" "$path" "$status" "$names" >> "$OUT"
done
wc -l "$OUT"
