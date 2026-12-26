#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records what the hooks whose values are arrays or objects change, with the
# plugin the test extension stands in for (reference/plugins/hyscribe-test)
# active and its option ext_hooks set to values, over reference/plugins/values.sql,
# which it adds and deletes after, as a visitor, into
# crates/hyscribe-http/tests/golden/extension-values.tsv:
#   page<TAB>path<TAB>hex(marks)    the plugin's <!--ext-...--> comments, the
#                                   images and the password forms of the page,
#                                   in order, one a line
#   menus<TAB>/<TAB>hex(markup)     what reference/plugins/menus.php prints
#   avatars<TAB>route<TAB>hex(JSON) the avatar URLs of a user and of comments
#                                   as a visitor
# then, over reference/plugins/template.sql and with ext_hooks set to template:
#   template<TAB>path<TAB>hex(marks)  the plugin's comments, the excerpts, the
#                                     more links and the query title of the
#                                     page, in order, one a line
#   rest<TAB>route<TAB>hex(excerpt)   excerpt.rendered of a post as a visitor
#   login<TAB>path<TAB>hex(marks)     the plugin's comments on the login screens
# Start from a fresh db.sh up and php.sh up; the options are put back after.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
DB="${HYSCRIBE_DB_CONTAINER:-hyscribe-default-install-db}"
BASE="${HYSCRIBE_PHP_URL:-http://127.0.0.1:8081}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
HERE="$ROOT/reference/plugins"
OUT="$ROOT/crates/hyscribe-http/tests/golden/extension-values.tsv"
MU=/var/www/html/wp-content/mu-plugins
PLUGIN=/var/www/html/wp-content/plugins/hyscribe-test
TMP=$(mktemp)
OPTIONS=$(mktemp)
sql() { "$DOCKER" exec -i "$DB" mariadb -uroot -preference-only wordpress "$@"; }
"$DOCKER" exec "$DB" mariadb-dump -uroot -preference-only wordpress wp_options > "$OPTIONS"
cleanup() {
  echo "DELETE FROM wp_posts WHERE ID BETWEEN 7301 AND 7313; DELETE FROM wp_postmeta WHERE meta_id BETWEEN 7301 AND 7335;
    DELETE FROM wp_terms WHERE term_id = 7301; DELETE FROM wp_term_taxonomy WHERE term_taxonomy_id = 7301;
    DELETE FROM wp_term_relationships WHERE object_id BETWEEN 7301 AND 7313; DELETE FROM wp_comments WHERE comment_ID BETWEEN 7301 AND 7303;
    UPDATE wp_term_taxonomy SET count = count - 1 WHERE term_taxonomy_id = 1;" | sql
  sql < "$OPTIONS"
  rm -f "$TMP" "$OPTIONS"
  "$DOCKER" exec "$NAME" rm -rf "$MU/hyscribe-menus.php" "$PLUGIN"
}
trap cleanup EXIT
"$DOCKER" exec "$NAME" mkdir -p "$MU" "$PLUGIN"
"$DOCKER" exec -i "$NAME" sh -c "cat > $PLUGIN/hyscribe-test.php" < "$HERE/hyscribe-test/hyscribe-test.php"
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-menus.php" < "$HERE/menus.php"
sql < "$HERE/values.sql"
printf "UPDATE wp_options SET option_value = 'a:1:{i:0;s:31:\"hyscribe-test/hyscribe-test.php\";}' WHERE option_name = 'active_plugins';
  INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('ext_hooks', 'values', 'auto');\n" | sql
: > "$OUT"
for path in / '/?p=1' '/?p=7306' '/?page_id=7307'; do
  : > "$TMP"
  status=$(curl -s -o "$TMP" -w '%{http_code}' "$BASE$path")
  [ "$status" = 200 ] || { echo "PHP answered $status for $path" >&2; exit 1; }
  marks=$(php -r 'preg_match_all( "#<!--ext-.*?-->|<img [^>]*>|<form [^>]*post-password-form.*?</form>#s", file_get_contents( $argv[1] ), $m );
    echo implode( "\n", $m[0] );' "$TMP" | xxd -p | tr -d '\n')
  printf 'page\t%s\t%s\n' "$path" "$marks" >> "$OUT"
done
: > "$TMP"
curl -s -o "$TMP" -H 'X-Ext-Menus: 1' "$BASE/"
printf 'menus\t/\t%s\n' "$(xxd -p < "$TMP" | tr -d '\n')" >> "$OUT"
for route in users/1 comments/1 comments/7301 comments/7302 comments/7303; do
  : > "$TMP"
  curl -s -o "$TMP" "$BASE/?rest_route=/wp/v2/$route&_fields=avatar_urls,author_avatar_urls,code"
  printf 'avatars\t/wp/v2/%s\t%s\n' "$route" "$(xxd -p < "$TMP" | tr -d '\n')" >> "$OUT"
done
sql < "$HERE/template.sql"
printf "UPDATE wp_options SET option_value = 'template' WHERE option_name = 'ext_hooks';\n" | sql
kept() {
  php -r 'preg_match_all( "#<!--ext-.*?-->|<p class=\"wp-block-post-excerpt__excerpt\">.*?</p>|<a [^>]*class=\"more-link\"[^>]*>.*?</a>|<h1[^>]*wp-block-query-title[^>]*>.*?</h1>#s", file_get_contents( $argv[1] ), $m );
    echo implode( "\n", $m[0] );' "$1" | xxd -p | tr -d '\n'
}
for path in / /?p=7311 /?page_id=7313 '/?cat=1' /?author=1 /?m=202611 /?year=2026 '/?s=words' /?p=1; do
  : > "$TMP"
  status=$(curl -s -o "$TMP" -w '%{http_code}' "$BASE$path")
  [ "$status" = 200 ] || { echo "PHP answered $status for $path" >&2; exit 1; }
  printf 'template\t%s\t%s\n' "$path" "$(kept "$TMP")" >> "$OUT"
done
for id in 7311 7312 1; do
  : > "$TMP"
  curl -s -o "$TMP" "$BASE/?rest_route=/wp/v2/posts/$id"
  excerpt=$(php -r 'echo json_decode( file_get_contents( $argv[1] ) )->excerpt->rendered;' "$TMP" | xxd -p | tr -d '\n')
  printf 'rest\t/wp/v2/posts/%s\t%s\n' "$id" "$excerpt" >> "$OUT"
done
for path in /wp-login.php '/wp-login.php?action=lostpassword'; do
  : > "$TMP"
  curl -s -o "$TMP" "$BASE$path"
  marks=$(php -r 'preg_match_all( "#<!--ext-.*?-->#s", file_get_contents( $argv[1] ), $m ); echo implode( "\n", $m[0] );' "$TMP" | xxd -p | tr -d '\n')
  printf 'login\t%s\t%s\n' "$path" "$marks" >> "$OUT"
done
wc -l "$OUT"
