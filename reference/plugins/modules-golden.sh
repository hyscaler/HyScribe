#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records the script modules of the plugin the test extension stands in for
# (reference/plugins/hyscribe-test, ext_hooks `modules`), active, as a
# visitor on a block theme's pages, into
# crates/hyscribe-http/tests/golden/extension-modules.tsv:
#   path<TAB>hex(tags)   the page's import map, module tags, module
#                        preloads, script module data and the plugin's
#                        classic script, and its </head>, in order, one a line
# Start from a fresh db.sh up and php.sh up (HYSCRIBE_PHP_PORT reaches a PHP
# whose home stays http://127.0.0.1:8081); the options are put back after.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
DB="${HYSCRIBE_DB_CONTAINER:-hyscribe-default-install-db}"
BASE="${HYSCRIBE_PHP_URL:-http://127.0.0.1:8081}"
PORT="${HYSCRIBE_PHP_PORT:-8081}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
OUT="$ROOT/crates/hyscribe-http/tests/golden/extension-modules.tsv"
PLUGIN=/var/www/html/wp-content/plugins/hyscribe-test
file=hyscribe-test/hyscribe-test.php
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
"$DOCKER" exec -i "$NAME" sh -c "cat > $PLUGIN/hyscribe-test.php" < "$ROOT/reference/plugins/hyscribe-test/hyscribe-test.php"
: > "$OUT"
for path in / '/?p=1' '/?page_id=2'; do
  printf "UPDATE wp_options SET option_value = 'a:1:{i:0;s:31:\"%s\";}' WHERE option_name = 'active_plugins';\n" "$file" | sql
  printf "INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('ext_hooks', 'modules', 'auto');\n" | sql
  : > "$TMP"
  curl -s -o "$TMP" --connect-to "127.0.0.1:8081:127.0.0.1:$PORT" "$BASE$path"
  tags=$(php -r '$page = file_get_contents( $argv[1] );
    preg_match_all( "#<script[^>]*id=\"(?:wp-importmap|wp-script-module-data[^\"]*)\"[^>]*>.*?</script>|<script[^>]*id=\"(?:[^\"]*-js-module|ext-classic-js)\"[^>]*></script>|<link rel=\"modulepreload\"[^>]*>|</head>#s", $page, $m );
    echo implode( "\n", $m[0] );' "$TMP" | xxd -p | tr -d '\n')
  printf '%s\t%s\n' "$path" "$tags" >> "$OUT"
  sql < "$OPTIONS"
done
wc -l "$OUT"
