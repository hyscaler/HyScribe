#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records what the plugin the test extension stands in for
# (reference/plugins/hyscribe-test) reads of posts' content for a visitor,
# a request a group (`?ext_reads=<group>`), with plain permalinks and then
# with /%postname%/:
# - golden.sh: the groups of default.list over the default install and
#   content.sql, into crates/hyscribe-http/tests/golden/extension-content-reads.tsv:
#   state<TAB>group<TAB>hex(body)
# - golden.sh ttd (php.sh up with HYSCRIBE_PHP_DB=wordpress_ttd): the
#   content of every published post and page of the Theme Test Data, but
#   those whose rendering PHP writes caches for (oEmbed, feeds, a random
#   gallery), the post each one's link names, its thumbnail, every
#   attachment a visitor sees, its URL read back among them, into
#   extension-content-reads-ttd.tsv: state<TAB>group<TAB>sha256(body)
# - golden.sh sidebar (run reference/themes/pin.sh twentytwentyone before
#   php.sh up): what dynamic_sidebar( 'sidebar-1' ) prints with Twenty
#   Twenty-One active, the plugin's `body_class` in its `sidebar` state
#   taking it, then the sidebars it registers (`?ext_reads=sidebars`), into
#   extension-sidebar.tsv: twentytwentyone<TAB>hex(printed), sidebars<TAB>hex(body)
# The plugin is loaded as a must-use plugin, with cron off, for the run and
# removed after; the content is deleted and the options table put back
# after. Needs php.sh up over a fresh db.sh up.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
DB="${HYSCRIBE_DB_CONTAINER:-hyscribe-default-install-db}"
BASE="${HYSCRIBE_PHP_URL:-http://127.0.0.1:8081}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
HERE="$ROOT/reference/content-reads"
FIXTURE="${1:-default}"
MU=/var/www/html/wp-content/mu-plugins
TMP=$(mktemp)
OPTIONS=$(mktemp)
case "$FIXTURE" in
  default) DATABASE=wordpress; OUT="$ROOT/crates/hyscribe-http/tests/golden/extension-content-reads.tsv" ;;
  ttd) DATABASE=wordpress_ttd; OUT="$ROOT/crates/hyscribe-http/tests/golden/extension-content-reads-ttd.tsv" ;;
  sidebar) DATABASE=wordpress; OUT="$ROOT/crates/hyscribe-http/tests/golden/extension-sidebar.tsv" ;;
  *) echo "golden.sh [default|ttd|sidebar]" >&2; exit 2 ;;
esac
sql() { "$DOCKER" exec -i "$DB" mariadb -uroot -preference-only "$DATABASE" "$@"; }
"$DOCKER" exec "$DB" mariadb-dump -uroot -preference-only "$DATABASE" wp_options > "$OPTIONS"
cleanup() {
  if [ "$FIXTURE" = default ]; then
    echo 'DELETE FROM wp_posts WHERE ID BETWEEN 861 AND 879; DELETE FROM wp_postmeta WHERE meta_id BETWEEN 869 AND 879;' | sql
  fi
  sql < "$OPTIONS"
  rm -f "$TMP" "$OPTIONS"
  "$DOCKER" exec "$NAME" rm -rf "$MU/hyscribe-content-reads.php" "$MU/hyscribe-test"
}
trap cleanup EXIT
if [ "$FIXTURE" = sidebar ]; then
  printf "UPDATE wp_options SET option_value = 'twentytwentyone' WHERE option_name IN ('template', 'stylesheet');\nINSERT INTO wp_options (option_name, option_value, autoload) VALUES ('ext_hooks', 'sidebar', 'auto');\n" | sql
fi
if [ "$FIXTURE" = default ]; then
  sql < "$HERE/content.sql"
  GROUPS_=$(grep -v '^#' "$HERE/default.list")
elif [ "$FIXTURE" = ttd ]; then
  # The posts the REST goldens leave out too (reference/rest/posts.list).
  GROUPS_=$(sql -N -e "SELECT CONCAT('content-', ID) FROM wp_posts WHERE post_status = 'publish'
    AND post_password = '' AND post_type IN ('post', 'page')
    AND ID NOT IN (21, 34, 51, 555, 568, 582, 587, 1031, 1133, 1161, 1152, 1163, 1177, 1179, 1781, 1782)
    ORDER BY ID")
  # The post each published post's and page's link names, its thumbnail and fields.
  GROUPS_="$GROUPS_ $(sql -N -e "SELECT CONCAT('url-', ID, ' thumbnail-', ID, ' post-', ID) FROM wp_posts
    WHERE post_status = 'publish' AND post_type IN ('post', 'page') ORDER BY ID")"
  # Every attachment a visitor sees: of a published post, or of none.
  GROUPS_="$GROUPS_ $(sql -N -e "SELECT CONCAT('attachment-', a.ID, ' post-', a.ID) FROM wp_posts a
    LEFT JOIN wp_posts p ON p.ID = a.post_parent WHERE a.post_type = 'attachment'
    AND (a.post_parent = 0 OR p.post_status = 'publish') ORDER BY a.ID")"
fi
"$DOCKER" exec "$NAME" mkdir -p "$MU/hyscribe-test"
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-test/hyscribe-test.php" < "$ROOT/reference/plugins/hyscribe-test/hyscribe-test.php"
printf '<?php\ndefine( "DISABLE_WP_CRON", true );\nrequire __DIR__ . "/hyscribe-test/hyscribe-test.php";\n' |
  "$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-content-reads.php"
# Apache's opcache looks for a changed file every two seconds.
sleep 3
: > "$OUT"
if [ "$FIXTURE" = sidebar ]; then
  curl -s -o "$TMP" "$BASE/"
  printf 'twentytwentyone\t%s\n' "$(grep -o 'ext-sidebar-[0-9a-f]*' "$TMP" | head -1 | cut -d- -f3)" >> "$OUT"
  curl -s -o "$TMP" "$BASE/?ext_reads=sidebars"
  printf 'sidebars\t%s\n' "$(xxd -p "$TMP" | tr -d '\n')" >> "$OUT"
  wc -l "$OUT"
  exit 0
fi
for state in plain pretty; do
  if [ "$state" = pretty ]; then
    printf "UPDATE wp_options SET option_value = '/%%postname%%/' WHERE option_name = 'permalink_structure';\nDELETE FROM wp_options WHERE option_name = 'rewrite_rules';\n" | sql
  fi
  for group in $GROUPS_; do
    curl -s -o "$TMP" "$BASE/?ext_reads=$group"
    if [ "$FIXTURE" = default ]; then
      body=$(xxd -p "$TMP" | tr -d '\n')
    else
      body=$(sha256sum "$TMP" | cut -d' ' -f1)
    fi
    printf '%s\t%s\t%s\n' "$state" "$group" "$body" >> "$OUT"
  done
done
wc -l "$OUT"
