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
PLUGIN=/var/www/html/wp-content/plugins/hyscribe-test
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
"$DOCKER" exec "$NAME" mkdir -p "$PLUGIN/templates"
"$DOCKER" exec -i "$NAME" sh -c "cat > $PLUGIN/hyscribe-test.php" < "$HERE/hyscribe-test/hyscribe-test.php"
"$DOCKER" exec -i "$NAME" sh -c "cat > $PLUGIN/templates/ext-archive.php" < "$HERE/hyscribe-test/templates/ext-archive.php"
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
