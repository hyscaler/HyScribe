#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records which post the excerpt hooks of the plugin the test extension stands
# in for (reference/plugins/hyscribe-test) are made for, as the REST API and
# the feeds prepare posts: with ext_hooks at restglobal its excerpt_length is
# three words and its excerpt_more ends the excerpt with the ID, title and
# link of get_the_ID() and get_permalink(). Over reference/plugins/global.sql,
# which it adds and deletes after, as a visitor, into
# crates/hyscribe-http/tests/golden/extension-global.tsv:
#   rest-global<TAB>route<TAB>hex(marks)   the marks each excerpt of the answer
#                                          ends with, one a line
#   feed-global<TAB>path<TAB>hex(marks)    the same in a feed
# Start from a fresh db.sh up and php.sh up; the options are put back after.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
DB="${HYSCRIBE_DB_CONTAINER:-hyscribe-default-install-db}"
BASE="${HYSCRIBE_PHP_URL:-http://127.0.0.1:8081}"
HOST="${HYSCRIBE_PHP_HOST:-${BASE#http://}}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
HERE="$ROOT/reference/plugins"
OUT="$ROOT/crates/hyscribe-http/tests/golden/extension-global.tsv"
PLUGIN=/var/www/html/wp-content/plugins/hyscribe-test
TMP=$(mktemp)
OPTIONS=$(mktemp)
sql() { "$DOCKER" exec -i "$DB" mariadb -uroot -preference-only wordpress "$@"; }
"$DOCKER" exec "$DB" mariadb-dump -uroot -preference-only wordpress wp_options > "$OPTIONS"
cleanup() {
  echo "DELETE FROM wp_posts WHERE ID BETWEEN 7411 AND 7414; DELETE FROM wp_postmeta WHERE meta_id BETWEEN 7411 AND 7412;" | sql
  sql < "$OPTIONS"
  rm -f "$TMP" "$OPTIONS"
  "$DOCKER" exec "$NAME" rm -rf "$PLUGIN"
}
trap cleanup EXIT
"$DOCKER" exec "$NAME" mkdir -p "$PLUGIN"
"$DOCKER" exec -i "$NAME" sh -c "cat > $PLUGIN/hyscribe-test.php" < "$HERE/hyscribe-test/hyscribe-test.php"
sql < "$HERE/global.sql"
printf "UPDATE wp_options SET option_value = 'a:1:{i:0;s:31:\"hyscribe-test/hyscribe-test.php\";}' WHERE option_name = 'active_plugins';\n" | sql
printf "REPLACE INTO wp_options (option_name, option_value, autoload) VALUES ('ext_hooks', 'restglobal', 'auto');\n" | sql
get() {
  : > "$TMP"
  status=$(curl -s -H "Host: $HOST" -o "$TMP" -w '%{http_code}' "$BASE$1")
  [ "$status" = 200 ] || { echo "PHP answered $status for $1" >&2; exit 1; }
}
marks() {
  "$DOCKER" exec -i "$NAME" php -r '$text = stream_get_contents( STDIN );
    $json = json_decode( $text, true );
    if ( null !== $json ) {
      $text = "";
      array_walk_recursive( $json, function ( $value ) use ( &$text ) { $text .= is_string( $value ) ? $value . "\n" : ""; } );
    }
    preg_match_all( "#\[more:[^\]]*\]#", $text, $m );
    echo implode( "\n", $m[0] );' < "$TMP" | xxd -p | tr -d '\n'
}
: > "$OUT"
for route in '/wp/v2/posts&include=7411,7412&orderby=include' /wp/v2/posts/7411 /wp/v2/pages/7414 /wp/v2/media/7413; do
  get "/?rest_route=$route"
  printf 'rest-global\t%s\t%s\n' "$route" "$(marks)" >> "$OUT"
done
for path in '/?feed=rss2' '/?feed=atom' '/?feed=rdf'; do
  get "$path"
  printf 'feed-global\t%s\t%s\n' "$path" "$(marks)" >> "$OUT"
done
wc -l "$OUT"
