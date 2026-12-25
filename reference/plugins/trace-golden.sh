#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records what the filters of core's output that extensions are served mark a
# page with, with the plugin the test extension stands in for
# (reference/plugins/hyscribe-test) active and its option ext_hooks set to
# traced (and traced-footer and scripts-tagged for the footer's actions, the
# SVG emoji's URL and the script tags, and traced-more for the lists, widgets,
# embeds, resource hints, Additional CSS, theme JSON, attachments, authors,
# registration screen and a classic theme's pages), over reference/plugins/trace.sql, which it adds and deletes after,
# as a visitor, into crates/hyscribe-http/tests/golden/extension-trace.tsv, a
# row a page:
#   kind<TAB>path<TAB>hex(marks)    the plugin's <!--ext-...--> comments, the
#                                   time elements, the links with an #ext:
#                                   fragment and the emoji settings' script
#                                   of the page, in order
# Start from a fresh db.sh up and php.sh up answering as http://127.0.0.1:8081
# (HYSCRIBE_PHP_HOME, when its port is another); the options are put back after.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
DB="${HYSCRIBE_DB_CONTAINER:-hyscribe-default-install-db}"
BASE="${HYSCRIBE_PHP_URL:-http://127.0.0.1:${HYSCRIBE_PHP_PORT:-8081}}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
HERE="$ROOT/reference/plugins"
OUT="$ROOT/crates/hyscribe-http/tests/golden/extension-trace.tsv"
PLUGIN=/var/www/html/wp-content/plugins/hyscribe-test
THEME=/var/www/html/wp-content/themes/hyscribe-trace-classic
TMP=$(mktemp)
OPTIONS=$(mktemp)
sql() { "$DOCKER" exec -i "$DB" mariadb -uroot -preference-only wordpress "$@"; }
"$DOCKER" exec "$DB" mariadb-dump -uroot -preference-only wordpress wp_options > "$OPTIONS"
cleanup() {
  echo "DELETE FROM wp_posts WHERE ID BETWEEN 7311 AND 7313; DELETE FROM wp_postmeta WHERE meta_id BETWEEN 7351 AND 7352;
    DELETE FROM wp_comments WHERE comment_ID BETWEEN 7311 AND 7312;" | sql
  sql < "$OPTIONS"
  rm -f "$TMP" "$OPTIONS"
  "$DOCKER" exec "$NAME" rm -rf "$PLUGIN" "$THEME"
}
trap cleanup EXIT
"$DOCKER" exec "$NAME" mkdir -p "$PLUGIN" "$THEME"
tar -C "$HERE/hyscribe-trace-classic" -cf - . | "$DOCKER" exec -i "$NAME" tar -C "$THEME" --no-same-owner -xf -
"$DOCKER" exec -i "$NAME" sh -c "cat > $PLUGIN/hyscribe-test.php" < "$HERE/hyscribe-test/hyscribe-test.php"
sql < "$HERE/trace.sql"
printf "UPDATE wp_options SET option_value = 'a:1:{i:0;s:31:\"hyscribe-test/hyscribe-test.php\";}' WHERE option_name = 'active_plugins';
  INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('ext_hooks', 'traced', 'auto');\n" | sql
# Apache's opcache looks for a changed file every two seconds.
sleep 3
# A row of `kind` for each page of `paths` with the option ext_hooks `state`.
record() {
  local kind=$1 state=$2 path status marks
  shift 2
  printf "UPDATE wp_options SET option_value = '%s' WHERE option_name = 'ext_hooks';\n" "$state" | sql
  for path in "$@"; do
    : > "$TMP"
    status=$(curl -s -H 'Host: 127.0.0.1:8081' -o "$TMP" -w '%{http_code}' "$BASE$path")
    [ "$status" = 200 ] || { echo "PHP answered $status for $path" >&2; exit 1; }
    marks=$(php -r 'preg_match_all( "#<!--ext-.*?-->|<time [^>]*>.*?</time>|<a [^>]*\#ext:[^>]*>|<script [^>]*wp-emoji-settings[^>]*>.*?</script>|<link rel=.(?:dns-prefetch|preconnect|prefetch|prerender).[^>]*>|/\*ext[^*]*\*/#s", file_get_contents( $argv[1] ), $m );
      echo implode( "\n", $m[0] );' "$TMP" | xxd -p | tr -d '\n')
    printf '%s\t%s\t%s\n' "$kind" "$path" "$marks" >> "$OUT"
  done
}
: > "$OUT"
record page traced '/?p=7311' '/?p=7313' '/?p=1' '/'
record footer traced-footer '/'
record tagged scripts-tagged '/'
# The lists, widgets, embeds, hints, Additional CSS, theme JSON, attachments and
# authors (traced-more), the front page twice: as the posts' page and as a
# static page, and the registration screen with registration open.
record more traced-more '/?p=7314' '/?p=1' '/' '/?s=nothing'
printf "UPDATE wp_options SET option_value = 'page' WHERE option_name = 'show_on_front';
  UPDATE wp_options SET option_value = '2' WHERE option_name = 'page_on_front';\n" | sql
record static traced-more '/'
printf "UPDATE wp_options SET option_value = '1' WHERE option_name = 'users_can_register';\n" | sql
record login traced-more '/wp-login.php?action=register'
# A classic theme (reference/plugins/hyscribe-trace-classic, which prints the
# head and the footer only), whose
# global styles core resolves for the callbacks on the theme JSON hooks too.
printf "UPDATE wp_options SET option_value = 'hyscribe-trace-classic' WHERE option_name IN ('template', 'stylesheet');\n" | sql
record classic traced-more '/' '/?p=1'
wc -l "$OUT"
