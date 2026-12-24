#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records what the plugin the test extension stands in for
# (reference/plugins/hyscribe-test, its ext_hooks set to blockassets) prints
# on a block theme's page views over reference/plugins/block-assets.sql,
# which it adds and deletes after, as a visitor, into
# crates/hyscribe-http/tests/golden/extension-block-assets.tsv:
#   styles<TAB>path<TAB>hex(tags)   the stylesheet links and style tags of the
#                                   page and its </head>, in order, a line
#                                   each, the plugin's inline styles whole
#   scripts<TAB>path<TAB>hex(tags)  the plugin's script tags, in order
#   spans<TAB>path<TAB>hex(spans)   the block's markup and what
#                                   pre_render_block answered, in order
# The plugin's files are put in the container with it. Start from a fresh
# db.sh up and php.sh up; the options are put back after.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
DB="${HYSCRIBE_DB_CONTAINER:-hyscribe-default-install-db}"
BASE="${HYSCRIBE_PHP_URL:-http://127.0.0.1:${HYSCRIBE_PHP_PORT:-8081}}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
HERE="$ROOT/reference/plugins"
OUT="$ROOT/crates/hyscribe-http/tests/golden/extension-block-assets.tsv"
PLUGIN=/var/www/html/wp-content/plugins/hyscribe-test
TMP=$(mktemp)
OPTIONS=$(mktemp)
sql() { "$DOCKER" exec -i "$DB" mariadb -uroot -preference-only wordpress "$@"; }
"$DOCKER" exec "$DB" mariadb-dump -uroot -preference-only wordpress wp_options > "$OPTIONS"
cleanup() {
  echo "DELETE FROM wp_posts WHERE ID BETWEEN 7801 AND 7804;" | sql
  sql < "$OPTIONS"
  rm -f "$TMP" "$OPTIONS"
  "$DOCKER" exec "$NAME" rm -rf "$PLUGIN"
}
trap cleanup EXIT
"$DOCKER" exec "$NAME" mkdir -p "$PLUGIN/blocks/assets" "$PLUGIN/css" "$PLUGIN/js"
"$DOCKER" exec -i "$NAME" sh -c "cat > $PLUGIN/hyscribe-test.php" < "$HERE/hyscribe-test/hyscribe-test.php"
for file in blocks/assets/block.json blocks/assets/style.css blocks/assets/second.css blocks/assets/view.js \
  blocks/assets/view.mjs css/ba-common.css css/ba-small.css css/ba-late.css js/ba.js; do
  "$DOCKER" exec -i "$NAME" sh -c "cat > $PLUGIN/$file" < "$HERE/hyscribe-test/$file"
done
sql < "$HERE/block-assets.sql"
printf "UPDATE wp_options SET option_value = 'a:1:{i:0;s:31:\"hyscribe-test/hyscribe-test.php\";}' WHERE option_name = 'active_plugins';
  INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('ext_hooks', 'blockassets', 'auto');\n" | sql
# Apache's opcache looks for a changed file every two seconds.
sleep 3
get() {
  : > "$TMP"
  status=$(curl -s -o "$TMP" -w '%{http_code}' "$BASE$1")
  [ "$status" = 200 ] || { echo "PHP answered $status for $1" >&2; exit 1; }
}
php_stdin() { "$DOCKER" exec -i "$NAME" php -r "$1" < "$TMP" | xxd -p | tr -d '\n'; }
: > "$OUT"
for path in / '/?p=1' '/?p=7801' '/?p=7802' '/?p=7803' '/?p=7804'; do
  get "$path"
  tags=$(php_stdin '$t = stream_get_contents( STDIN );
    preg_match_all( "#<link rel=.stylesheet[^>]*>|<style\b[^>]*>.*?</style>|</head>#s", $t, $m );
    foreach ( $m[0] as $x ) {
      if ( 0 === strpos( $x, "<style" ) && ! preg_match( "/^<style[^>]*id=\"[^\"]*(ext-ba|hyscribe-test)/", $x ) ) {
        $x = substr( $x, 0, strpos( $x, ">" ) + 1 );
      }
      echo $x . "\n";
    }')
  printf 'styles\t%s\t%s\n' "$path" "$tags" >> "$OUT"
  scripts=$(php_stdin '$t = stream_get_contents( STDIN );
    preg_match_all( "#<script[^>]*(?:ext-ba|hyscribe-test)[^>]*>#", $t, $m );
    echo implode( "\n", $m[0] );')
  printf 'scripts\t%s\t%s\n' "$path" "$scripts" >> "$OUT"
  spans=$(php_stdin '$t = stream_get_contents( STDIN );
    preg_match_all( "#<div class=\"ext-ba\">.*?</div>|<p class=\"ext-pre\">.*?</p>#s", $t, $m );
    echo implode( "\n", $m[0] );')
  printf 'spans\t%s\t%s\n' "$path" "$spans" >> "$OUT"
done
wc -l "$OUT"
