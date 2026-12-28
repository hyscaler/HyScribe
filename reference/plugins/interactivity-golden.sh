#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records the Interactivity API of the plugin the test extension stands in for
# (reference/plugins/hyscribe-test, its ext_hooks set to interactivity), over
# reference/plugins/interactivity.sql, which it adds and deletes after, as a
# visitor, into crates/hyscribe-http/tests/golden/extension-interactivity.tsv:
#   path<TAB>hex(parts)   the page's interactive sections, then its import map,
#                         script module data tags and module tags, in order,
#                         one a line
# The block seeds the state of a store and merges it with its second call, the
# plugin seeds a configuration and filters the module's data.
# Start from a fresh db.sh up and php.sh up (HYSCRIBE_PHP_PORT reaches a PHP
# whose home stays http://127.0.0.1:8081); the options are put back after.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
DB="${HYSCRIBE_DB_CONTAINER:-hyscribe-default-install-db}"
BASE="${HYSCRIBE_PHP_URL:-http://127.0.0.1:8081}"
PORT="${HYSCRIBE_PHP_PORT:-8081}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
HERE="$ROOT/reference/plugins"
OUT="${HYSCRIBE_GOLDEN_OUT:-$ROOT/crates/hyscribe-http/tests/golden/extension-interactivity.tsv}"
PLUGIN=/var/www/html/wp-content/plugins/hyscribe-test
TMP=$(mktemp)
OPTIONS=$(mktemp)
sql() { "$DOCKER" exec -i "$DB" mariadb -uroot -preference-only wordpress "$@"; }
"$DOCKER" exec "$DB" mariadb-dump -uroot -preference-only wordpress wp_options > "$OPTIONS"
cleanup() {
  echo "DELETE FROM wp_posts WHERE ID BETWEEN 7711 AND 7714;" | sql
  sql < "$OPTIONS"
  rm -f "$TMP" "$OPTIONS"
  "$DOCKER" exec "$NAME" rm -rf "$PLUGIN"
}
trap cleanup EXIT
"$DOCKER" exec "$NAME" mkdir -p "$PLUGIN/blocks/live"
"$DOCKER" exec -i "$NAME" sh -c "cat > $PLUGIN/hyscribe-test.php" < "$HERE/hyscribe-test/hyscribe-test.php"
"$DOCKER" exec -i "$NAME" sh -c "cat > $PLUGIN/blocks/live/block.json" < "$HERE/hyscribe-test/blocks/live/block.json"
sql < "$HERE/interactivity.sql"
printf "UPDATE wp_options SET option_value = 'a:1:{i:0;s:31:\"hyscribe-test/hyscribe-test.php\";}' WHERE option_name = 'active_plugins';
  INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('ext_hooks', 'interactivity', 'auto');\n" | sql
: > "$OUT"
for path in / '/?p=7711' '/?p=7712' '/?p=7713' '/?p=7714'; do
  : > "$TMP"
  status=$(curl -s -o "$TMP" -w '%{http_code}' --connect-to "127.0.0.1:8081:127.0.0.1:$PORT" "$BASE$path")
  [ "$status" = 200 ] || { echo "PHP answered $status for $path" >&2; exit 1; }
  parts=$(php -r '$page = file_get_contents( $argv[1] );
    preg_match_all( "#<section class=\"ext-live\".*?</section>#s", $page, $sections );
    preg_match_all( "#<script[^>]*id=\"(?:wp-importmap|wp-script-module-data[^\"]*)\"[^>]*>.*?</script>|<script[^>]*id=\"[^\"]*-js-module\"[^>]*></script>#s", $page, $tags );
    echo implode( "\n", array_merge( $sections[0], $tags[0] ) );' "$TMP" | xxd -p | tr -d '\n')
  printf '%s\t%s\n' "$path" "$parts" >> "$OUT"
done
wc -l "$OUT"
