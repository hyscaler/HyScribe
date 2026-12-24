#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records the shortcode, the the_content filter and the stylesheets of the
# plugin the test extension stands in for (reference/plugins/hyscribe-test),
# active, over reference/plugins/content.sql, which it adds and deletes after,
# as a visitor, into crates/hyscribe-http/tests/golden/extension-content.tsv:
#   content<TAB>path<TAB>hex(cut)       a post's content, from inside its
#                                       entry-content element to the plugin's
#                                       <!-- ext -->
#   rest-content<TAB>route<TAB>hex(text)   a post's content.rendered,
#   rest-excerpt<TAB>route<TAB>hex(text)   excerpt.rendered and an attachment's
#   rest-description<TAB>route<TAB>hex  description.rendered
#   context<TAB>path<TAB>hex(spans)     what [ext ctx] printed on a page view,
#                                       a feed and in the REST API's rendered
#                                       content, one a line
#   styles<TAB>path<TAB>hex(tags)       with ext_hooks at scripts, the page's
#                                       stylesheet links and style tags and its
#                                       </head>, in order, one a line
# Start from a fresh db.sh up and php.sh up; the options are put back after.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
DB="${HYSCRIBE_DB_CONTAINER:-hyscribe-default-install-db}"
BASE="${HYSCRIBE_PHP_URL:-http://127.0.0.1:8081}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
HERE="$ROOT/reference/plugins"
OUT="$ROOT/crates/hyscribe-http/tests/golden/extension-content.tsv"
PLUGIN=/var/www/html/wp-content/plugins/hyscribe-test
TMP=$(mktemp)
OPTIONS=$(mktemp)
sql() { "$DOCKER" exec -i "$DB" mariadb -uroot -preference-only wordpress "$@"; }
"$DOCKER" exec "$DB" mariadb-dump -uroot -preference-only wordpress wp_options > "$OPTIONS"
cleanup() {
  echo "DELETE FROM wp_posts WHERE ID BETWEEN 7401 AND 7408; DELETE FROM wp_postmeta WHERE meta_id BETWEEN 7401 AND 7406;" | sql
  sql < "$OPTIONS"
  rm -f "$TMP" "$OPTIONS"
  "$DOCKER" exec "$NAME" rm -rf "$PLUGIN"
}
trap cleanup EXIT
"$DOCKER" exec "$NAME" mkdir -p "$PLUGIN"
"$DOCKER" exec -i "$NAME" sh -c "cat > $PLUGIN/hyscribe-test.php" < "$HERE/hyscribe-test/hyscribe-test.php"
sql < "$HERE/content.sql"
printf "UPDATE wp_options SET option_value = 'a:1:{i:0;s:31:\"hyscribe-test/hyscribe-test.php\";}' WHERE option_name = 'active_plugins';\n" | sql
get() {
  : > "$TMP"
  status=$(curl -s -o "$TMP" -w '%{http_code}' "$BASE$1")
  [ "$status" = 200 ] || { echo "PHP answered $status for $1" >&2; exit 1; }
}
: > "$OUT"
for path in '/?p=7401' '/?p=7402' '/?p=7406'; do
  get "$path"
  cut=$(php -r 'preg_match( "#<div class=\"entry-content[^>]*>(.*?<!-- ext -->)#s", file_get_contents( $argv[1] ), $m );
    echo $m[1];' "$TMP" | xxd -p | tr -d '\n')
  printf 'content\t%s\t%s\n' "$path" "$cut" >> "$OUT"
done
rendered() {
  php -r '$j = json_decode( file_get_contents( $argv[1] ), true ); echo $j[ $argv[2] ]["rendered"];' "$TMP" "$1" | xxd -p | tr -d '\n'
}
for id in 7401 7402; do
  route="/wp/v2/posts/$id"
  get "/?rest_route=$route"
  printf 'rest-content\t%s\t%s\n' "$route" "$(rendered content)" >> "$OUT"
  printf 'rest-excerpt\t%s\t%s\n' "$route" "$(rendered excerpt)" >> "$OUT"
done
get "/?rest_route=/wp/v2/media/7403"
printf 'rest-description\t%s\t%s\n' /wp/v2/media/7403 "$(rendered description)" >> "$OUT"
for path in '/?p=7404' '/?page_id=7405' / '/?feed=rss2' '/?rest_route=/wp/v2/posts/7404' '/?rest_route=/wp/v2/pages/7405'; do
  get "$path"
  spans=$(php -r '$text = file_get_contents( $argv[1] );
    $json = json_decode( $text, true );
    if ( isset( $json["content"]["rendered"] ) ) { $text = $json["content"]["rendered"]; }
    preg_match_all( "#<i class=\"ext-ctx\">.*?</i>#s", $text, $m );
    echo implode( "\n", $m[0] );' "$TMP" | xxd -p | tr -d '\n')
  printf 'context\t%s\t%s\n' "$path" "$spans" >> "$OUT"
done
printf "INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('ext_hooks', 'scripts', 'auto');\n" | sql
for path in / '/?p=1'; do
  get "$path"
  tags=$(php -r 'preg_match_all( "#<link rel=.stylesheet[^>]*>|<style\b[^>]*>|</head>#s", file_get_contents( $argv[1] ), $m );
    echo implode( "\n", $m[0] );' "$TMP" | xxd -p | tr -d '\n')
  printf 'styles\t%s\t%s\n' "$path" "$tags" >> "$OUT"
done
wc -l "$OUT"
