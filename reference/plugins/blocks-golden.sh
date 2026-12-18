#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records what the blocks of the plugin the test extension stands in for
# (reference/plugins/hyscribe-test, its ext_hooks set to blocks) print on
# page views and in the REST API's rendered content, over reference/plugins/blocks.sql,
# which it adds and deletes after, as a visitor, into
# crates/hyscribe-http/tests/golden/extension-blocks.tsv:
#   cards<TAB>path<TAB>hex(spans)   the <i class="ext-bc"> spans of the page, in order, one a line
# The card prints its block context, its attributes and its parsed inner
# blocks; the hooked block is put after each post title, last in the post
# content, and before the site title through the hooked_block_types filter.
# Start from a fresh db.sh up and php.sh up; the options are put back after.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
DB="${HYSCRIBE_DB_CONTAINER:-hyscribe-default-install-db}"
BASE="${HYSCRIBE_PHP_URL:-http://127.0.0.1:8081}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
HERE="$ROOT/reference/plugins"
OUT="$ROOT/crates/hyscribe-http/tests/golden/extension-blocks.tsv"
PLUGIN=/var/www/html/wp-content/plugins/hyscribe-test
TMP=$(mktemp)
OPTIONS=$(mktemp)
sql() { "$DOCKER" exec -i "$DB" mariadb -uroot -preference-only wordpress "$@"; }
"$DOCKER" exec "$DB" mariadb-dump -uroot -preference-only wordpress wp_options > "$OPTIONS"
cleanup() {
  echo "DELETE FROM wp_posts WHERE ID BETWEEN 7701 AND 7705;" | sql
  sql < "$OPTIONS"
  rm -f "$TMP" "$OPTIONS"
  "$DOCKER" exec "$NAME" rm -rf "$PLUGIN"
}
trap cleanup EXIT
"$DOCKER" exec "$NAME" mkdir -p "$PLUGIN"
"$DOCKER" exec -i "$NAME" sh -c "cat > $PLUGIN/hyscribe-test.php" < "$HERE/hyscribe-test/hyscribe-test.php"
for folder in ctx hooked single; do
  "$DOCKER" exec "$NAME" mkdir -p "$PLUGIN/blocks/$folder"
  "$DOCKER" exec -i "$NAME" sh -c "cat > $PLUGIN/blocks/$folder/block.json" < "$HERE/hyscribe-test/blocks/$folder/block.json"
done
sql < "$HERE/blocks.sql"
printf "UPDATE wp_options SET option_value = 'a:1:{i:0;s:31:\"hyscribe-test/hyscribe-test.php\";}' WHERE option_name = 'active_plugins';
  INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('ext_hooks', 'blocks', 'auto');\n" | sql
get() {
  : > "$TMP"
  status=$(curl -s -o "$TMP" -w '%{http_code}' "$BASE$1")
  [ "$status" = 200 ] || { echo "PHP answered $status for $1" >&2; exit 1; }
}
: > "$OUT"
for path in / '/?p=1' '/?p=7701' '/?page_id=7702' '/?p=7703' '/?p=7704' '/?p=7705' '/?rest_route=/wp/v2/posts/7701' '/?rest_route=/wp/v2/pages/7702'; do
  get "$path"
  spans=$(php -r '$text = file_get_contents( $argv[1] );
    $json = json_decode( $text, true );
    if ( isset( $json["content"]["rendered"] ) ) { $text = $json["content"]["rendered"]; }
    preg_match_all( "#<i class=\"ext-bc\">.*?</i>#s", $text, $m );
    echo implode( "\n", $m[0] );' "$TMP" | xxd -p | tr -d '\n')
  printf 'cards\t%s\t%s\n' "$path" "$spans" >> "$OUT"
done
wc -l "$OUT"
