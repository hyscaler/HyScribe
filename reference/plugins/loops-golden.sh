#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records what the `loops` state of the plugin the test extension stands in
# for (reference/plugins/hyscribe-test) prints: a block that gives its inner
# blocks a query, as core/query does, for core's blocks of the query loop,
# what query_loop_block_query_vars is handed and what its answers find, the
# block supports of the block, and with the shop's types registered
# (reference/catalog/content.sql) their terms, as a visitor, over
# reference/plugins/loops.sql, into
# crates/hyscribe-http/tests/golden/extension-loops.tsv:
#   path<TAB>hex(the blocks' markup)<TAB>hex(the block supports' style)
# Start from a fresh db.sh up and php.sh up answering as
# http://127.0.0.1:8081 (HYSCRIBE_PHP_HOME when HYSCRIBE_PHP_PORT is
# another), and reset the database after.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
DB="${HYSCRIBE_DB_CONTAINER:-hyscribe-default-install-db}"
BASE=http://127.0.0.1:8081
PORT="${HYSCRIBE_PHP_PORT:-8081}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
HERE="$ROOT/reference/plugins"
OUT="$ROOT/crates/hyscribe-http/tests/golden/extension-loops.tsv"
PLUGIN=/var/www/html/wp-content/plugins/hyscribe-test
TMP=$(mktemp)
OPTIONS=$(mktemp)
sql() { "$DOCKER" exec -i "$DB" mariadb -uroot -preference-only wordpress "$@"; }
"$DOCKER" exec "$DB" mariadb-dump -uroot -preference-only wordpress wp_options > "$OPTIONS"
cleanup() {
  sql < "$OPTIONS"
  rm -f "$TMP" "$OPTIONS"
  "$DOCKER" exec "$NAME" rm -rf "$PLUGIN"
}
trap cleanup EXIT
"$DOCKER" exec "$NAME" mkdir -p "$PLUGIN"
"$DOCKER" exec -i "$NAME" sh -c "cat > $PLUGIN/hyscribe-test.php" < "$HERE/hyscribe-test/hyscribe-test.php"
for folder in ctx each loop; do
  "$DOCKER" exec "$NAME" mkdir -p "$PLUGIN/blocks/$folder"
  "$DOCKER" exec -i "$NAME" sh -c "cat > $PLUGIN/blocks/$folder/block.json" < "$HERE/hyscribe-test/blocks/$folder/block.json"
done
sql < "$HERE/loops.sql"
printf "UPDATE wp_options SET option_value = 'a:1:{i:0;s:31:\"hyscribe-test/hyscribe-test.php\";}' WHERE option_name = 'active_plugins';
  INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('ext_hooks', 'loops', 'auto');\n" | sql
get() {
  : > "$TMP"
  status=$(curl -s --connect-to "127.0.0.1:8081:127.0.0.1:$PORT" -o "$TMP" -w '%{http_code}' "$BASE$1")
  [ "$status" = 200 ] || { echo "PHP answered $status for $1" >&2; exit 1; }
}
: > "$OUT"
for path in '/?page_id=7731' '/?page_id=7731&query-7-page=2' '/?page_id=7731&query-7-page=9&paged=2' '/?page_id=7731&query-7-page=0' \
  '/?page_id=7732' '/?page_id=7732&query-page=2&query-9-page=2' '/?page_id=7733' '/?page_id=7733&query-20-page=2&query-21-page=2&query-22-page=2&query-23-page=2' \
  '/?page_id=7734' '/?page_id=7735' '/?rest_route=/wp/v2/pages/7731' '/?page_id=7736'; do
  if [ "$path" = '/?page_id=7736' ]; then sql < "$ROOT/reference/catalog/content.sql"; fi
  get "$path"
  php -r '$text = file_get_contents( $argv[1] );
    $json = json_decode( $text, true );
    if ( isset( $json["content"]["rendered"] ) ) { $text = $json["content"]["rendered"]; }
    preg_match( "#<!--each-->.*<!--/each-->#s", $text, $m );
    preg_match( "#<style id=.core-block-supports-inline-css.>.*?</style>#s", $text, $style );
    echo $argv[2], "\t", bin2hex( $m[0] ), "\t", bin2hex( $style[0] ?? "" ), "\n";' "$TMP" "$path" >> "$OUT"
done
wc -l "$OUT"
