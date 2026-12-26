#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records what the widget and the page template of the plugin the test
# extension stands in for (reference/plugins/hyscribe-test) print with
# Twenty Twenty-One active, as a visitor, over reference/plugins/templates.sql,
# which it adds and deletes after, into
# crates/hyscribe-http/tests/golden/extension-templates.tsv:
#   path<TAB>hex(marks)    the widget's <b class="ext-widget"> mark and the
#                          template's <main class="ext-template"> mark of the
#                          page, in order, one a line
# and, into crates/hyscribe-http/tests/golden/extension-page-templates.tsv,
# the same marks of pages under each state of the option ext_shop_page (the
# page a shop's template takes) and of the front page:
#   state<TAB>path<TAB>hex(marks)
# the last of them, `loop`, over templates-loop.sql, where the template runs
# the main query's loop and prints its paging, a post's comments and form,
# the theme's own callbacks off (reference/themes/own-callbacks.php).
# The option ext_template names the extension's template, so the requests of
# its own post type (a post, the archive) print it and the front page does
# not. Run reference/themes/pin.sh twentytwentyone before php.sh up, start
# from a fresh db.sh up, and reset it after; the options are put back.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
DB="${HYSCRIBE_DB_CONTAINER:-hyscribe-default-install-db}"
BASE="${HYSCRIBE_PHP_URL:-http://127.0.0.1:${HYSCRIBE_PHP_PORT:-8081}}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
HERE="$ROOT/reference/plugins"
OUT="$ROOT/crates/hyscribe-http/tests/golden/extension-templates.tsv"
PAGES="$ROOT/crates/hyscribe-http/tests/golden/extension-page-templates.tsv"
PLUGIN=/var/www/html/wp-content/plugins/hyscribe-test
MU=/var/www/html/wp-content/mu-plugins
TMP=$(mktemp)
OPTIONS=$(mktemp)
sql() { "$DOCKER" exec -i "$DB" mariadb -uroot -preference-only wordpress "$@"; }
"$DOCKER" exec "$DB" mariadb-dump -uroot -preference-only wordpress wp_options > "$OPTIONS"
cleanup() {
  echo "DELETE FROM wp_posts WHERE ID IN (7501, 7502, 7503, 7504); DELETE FROM wp_comments WHERE comment_ID BETWEEN 7501 AND 7504;" | sql
  sql < "$OPTIONS"
  rm -f "$TMP" "$OPTIONS"
  "$DOCKER" exec "$NAME" rm -rf "$PLUGIN" "$MU/hyscribe-own.php"
}
trap cleanup EXIT
"$DOCKER" exec "$NAME" mkdir -p "$PLUGIN/templates"
"$DOCKER" exec -i "$NAME" sh -c "cat > $PLUGIN/hyscribe-test.php" < "$HERE/hyscribe-test/hyscribe-test.php"
for file in ext-archive ext-comments; do
  "$DOCKER" exec -i "$NAME" sh -c "cat > $PLUGIN/templates/$file.php" < "$HERE/hyscribe-test/templates/$file.php"
done
"$DOCKER" exec "$NAME" mkdir -p "$MU"
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-own.php" < "$ROOT/reference/themes/own-callbacks.php"
sql < "$HERE/templates.sql"
printf "UPDATE wp_options SET option_value = 'twentytwentyone' WHERE option_name IN ('template', 'stylesheet');
  UPDATE wp_options SET option_value = 'a:1:{i:0;s:31:\"hyscribe-test/hyscribe-test.php\";}' WHERE option_name = 'active_plugins';
  INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('ext_catalog', '1', 'auto'), ('ext_template', 'templates/ext-archive.php', 'auto');\n" | sql
: > "$OUT"
for path in '/?ext_product=gadget' '/?post_type=ext_product' '/'; do
  : > "$TMP"
  status=$(curl -s -H 'Host: 127.0.0.1:8081' -o "$TMP" -w '%{http_code}' "$BASE$path")
  [ "$status" = 200 ] || { echo "PHP answered $status for $path" >&2; exit 1; }
  marks=$(php -r 'preg_match_all( "#<b class=\"ext-widget\">.*?</b>|<main class=\"ext-template\">.*?</main>#s", file_get_contents( $argv[1] ), $m );
    echo implode( "\n", $m[0] );' "$TMP" | xxd -p | tr -d '\n')
  printf '%s\t%s\n' "$path" "$marks" >> "$OUT"
done
wc -l "$OUT"
# The option holding a page's ID, as WooCommerce's shop page option does: the
# template is taken for exactly that page, and the front page set to it
# works as for any page. A value that is not exactly the ID takes nothing.
: > "$PAGES"
marks_of() {
  : > "$TMP"
  status=$(curl -s -H 'Host: 127.0.0.1:8081' -o "$TMP" -w '%{http_code}' "$BASE$1")
  [ "$status" = 200 ] || { echo "PHP answered $status for $1" >&2; exit 1; }
  php -r 'preg_match_all( "#<main class=\"ext-template\">.*?</main>#s", file_get_contents( $argv[1] ), $m );
    echo implode( "\n", $m[0] );' "$TMP" | xxd -p | tr -d '\n'
}
for state in shop none leading padded other front loop; do
  echo "DELETE FROM wp_options WHERE option_name = 'ext_shop_page';
    UPDATE wp_options SET option_value = 'posts' WHERE option_name = 'show_on_front';
    UPDATE wp_options SET option_value = '0' WHERE option_name = 'page_on_front';" | sql
  value=''
  case "$state" in
    shop|front) value='7502' ;;
    leading) value='07502' ;;
    padded) value='7502 ' ;;
    other) value='7503' ;;
  esac
  [ -z "$value" ] || echo "INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('ext_shop_page', '$value', 'auto');" | sql
  case "$state" in
    front)
      echo "UPDATE wp_options SET option_value = 'page' WHERE option_name = 'show_on_front';
        UPDATE wp_options SET option_value = '7502' WHERE option_name = 'page_on_front';" | sql
      paths='/' ;;
    loop)
      sql < "$HERE/templates-loop.sql"
      paths='/?ext_product=gadget /?ext_product=gadget&cpage=1 /?ext_product=locked /?post_type=ext_product' ;;
    shop) paths='/?page_id=7502 /?page_id=7503' ;;
    *) paths='/?page_id=7502' ;;
  esac
  for path in $paths; do
    printf '%s\t%s\t%s\n' "$state" "$path" "$(marks_of "$path")" >> "$PAGES"
  done
done
wc -l "$PAGES"
