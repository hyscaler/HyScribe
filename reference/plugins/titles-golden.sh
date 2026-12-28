#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records where the_title of the plugin the test extension stands in for
# (reference/plugins/hyscribe-test, ext_hooks at `titles`, each title marked
# with the ID it is given) shows, for each path below, into
# crates/hyscribe-http/tests/golden/extension-titles.tsv:
#   who<TAB>path<TAB>hex(each run of text with a mark, between tags or quotes, a line each)
# where who is visitor, or administrator for an admin page
# (reference/admin-menu/as-role.php).
# Start from a fresh db.sh up and php.sh up; the options are put back after.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
DB="${HYSCRIBE_DB_CONTAINER:-hyscribe-default-install-db}"
BASE="${HYSCRIBE_PHP_URL:-http://127.0.0.1:${HYSCRIBE_PHP_PORT:-8081}}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
OUT="$ROOT/crates/hyscribe-http/tests/golden/extension-titles.tsv"
MU=/var/www/html/wp-content/mu-plugins
PLUGIN=/var/www/html/wp-content/plugins/hyscribe-test
TMP=$(mktemp)
OPTIONS=$(mktemp)
sql() { "$DOCKER" exec -i "$DB" mariadb -uroot -preference-only wordpress "$@"; }
"$DOCKER" exec "$DB" mariadb-dump -uroot -preference-only wordpress wp_options > "$OPTIONS"
cleanup() {
  sql < "$OPTIONS"
  rm -f "$TMP" "$OPTIONS"
  "$DOCKER" exec "$NAME" rm -rf "$PLUGIN" "$MU/hyscribe-as-role.php"
  "$ROOT/reference/admin-look/look.sh" remove || true
}
trap cleanup EXIT
"$ROOT/reference/admin-look/look.sh" add
"$DOCKER" exec "$NAME" mkdir -p "$MU" "$PLUGIN"
"$DOCKER" exec -i "$NAME" sh -c "cat > $PLUGIN/hyscribe-test.php" < "$ROOT/reference/plugins/hyscribe-test/hyscribe-test.php"
printf "UPDATE wp_options SET option_value = 'a:1:{i:0;s:31:\"hyscribe-test/hyscribe-test.php\";}' WHERE option_name = 'active_plugins'; INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('ext_hooks', 'titles', 'auto');\n" | sql
row() {
  curl -s -H 'Host: 127.0.0.1:8081' -b 'hyscribe_role=administrator' -o "$TMP" "$BASE$2"
  marks=$(php -r 'preg_match_all( "#[^<>\"\n]*\[t:[^\]]*\][^<>\"\n]*#", file_get_contents( $argv[1] ), $m );
    echo implode( "\n", array_map( "trim", $m[0] ) );' "$TMP" | xxd -p | tr -d '\n')
  printf '%s\t%s\t%s\n' "$1" "$2" "$marks" >> "$OUT"
}
: > "$OUT"
for path in / '/?p=1' '/?page_id=2' '/?s=hello' '/?cat=1' '/?feed=rss2' '/?feed=atom' '/?feed=rss2&p=1' \
  '/?p=1&embed=true' '/?rest_route=/wp/v2/posts/1' '/?rest_route=/wp/v2/pages/2' \
  '/?rest_route=/wp/v2/search' '/?rest_route=/oembed/1.0/embed&url=http://127.0.0.1:8081/?p=1'; do
  row visitor "$path"
done
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-as-role.php" < "$ROOT/reference/admin-menu/as-role.php"
for path in /wp-admin/edit.php '/wp-admin/edit.php?post_type=page' /wp-admin/edit-comments.php /wp-admin/index.php; do
  row administrator "$path"
done
wc -l "$OUT"
