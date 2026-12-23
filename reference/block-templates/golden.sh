#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records the block templates a plugin registers: the plugin the test
# extension stands in for (reference/plugins/hyscribe-test), active, with
# the options `ext_catalog` (a shop's types) and `ext_templates` (its
# templates, `register_block_template()`) set, over
# reference/catalog/content.sql and content.sql here, with plain
# permalinks, with the template parts of the plugin (`ext_parts`, over
# parts.sql here), in two states: `registered`, and `customised`, where the site
# saved its own `archive-ext_product` (customised.sql):
# - crates/hyscribe-http/tests/golden/block-templates.tsv:
#   state<TAB>page<TAB>path<TAB>status<TAB>Content-Type<TAB>SHA-256 of the page,
#   the RSD link and its newline taken out, for a visitor (pages kept in
#   target/pages/block-templates), then
#   state<TAB>rest<TAB>target<TAB>status<TAB>body for the administrator
#   (rest.php)
# A third state, `saved`, runs the steps of saves.list in order, each a
# request of its own as the administrator or an editor (saves.php), over the
# same content, reference/rest/users.sql and the AUTO_INCREMENT of the posts,
# meta, terms and taxonomies set to 2001, into
# crates/hyscribe-http/tests/golden/block-templates-saves.tsv:
#   step<TAB>answer<TAB>status<TAB>body, step<TAB>choices<TAB>post type<TAB>
#   the page template choices as JSON by slug, step<TAB>row<TAB>label<TAB>
#   a row of rows.sql after the step, and, for a step flagged `pages`,
#   step<TAB>page<TAB>path<TAB>status<TAB>Content-Type<TAB>SHA-256 of each
#   page of saves-pages.list (kept in target/pages/block-templates-saves)
# The plugin is put in the container's plugins folder and cron is off for
# the run; the content is deleted and the options table put back after
# each state. Needs php.sh up over a fresh db.sh up; HYSCRIBE_PHP_PORT
# reaches a PHP whose home stays http://127.0.0.1:8081.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
DB="${HYSCRIBE_DB_CONTAINER:-hyscribe-default-install-db}"
PORT="${HYSCRIBE_PHP_PORT:-8081}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
HERE="$ROOT/reference/block-templates"
OUT="$ROOT/crates/hyscribe-http/tests/golden/block-templates.tsv"
PAGES="$ROOT/target/pages/block-templates"
PLUGINS=/var/www/html/wp-content/plugins
MU=/var/www/html/wp-content/mu-plugins
TMP=$(mktemp)
OPTIONS=$(mktemp)
sql() { "$DOCKER" exec -i "$DB" mariadb -uroot -preference-only wordpress "$@"; }
"$DOCKER" exec "$DB" mariadb-dump -uroot -preference-only wordpress wp_options > "$OPTIONS"
remove() {
  sql <<'SQL'
DELETE FROM wp_term_relationships WHERE object_id BETWEEN 951 AND 990 OR term_taxonomy_id = 960;
DELETE FROM wp_posts WHERE ID BETWEEN 951 AND 990;
DELETE FROM wp_postmeta WHERE meta_id BETWEEN 981 AND 990;
DELETE FROM wp_term_taxonomy WHERE term_taxonomy_id BETWEEN 951 AND 990;
DELETE FROM wp_terms WHERE term_id BETWEEN 951 AND 990;
DELETE FROM wp_posts WHERE ID >= 2001;
DELETE FROM wp_postmeta WHERE meta_id >= 2001;
DELETE FROM wp_term_relationships WHERE object_id >= 2001;
DELETE FROM wp_term_taxonomy WHERE term_taxonomy_id >= 2001;
DELETE FROM wp_terms WHERE term_id >= 2001;
DELETE FROM wp_users WHERE ID BETWEEN 701 AND 704;
DELETE FROM wp_usermeta WHERE user_id BETWEEN 701 AND 704;
SQL
  sql < "$OPTIONS"
}
cleanup() {
  remove
  rm -f "$TMP" "$TMP.h" "$OPTIONS"
  "$DOCKER" exec "$NAME" rm -rf "$PLUGINS/hyscribe-test" "$MU/hyscribe-no-cron.php" /tmp/bt-rows.sql
}
trap cleanup EXIT
"$DOCKER" exec "$NAME" mkdir -p "$PLUGINS/hyscribe-test/templates" "$MU"
"$DOCKER" exec -i "$NAME" sh -c "cat > $PLUGINS/hyscribe-test/hyscribe-test.php" < "$ROOT/reference/plugins/hyscribe-test/hyscribe-test.php"
for file in "$ROOT"/reference/plugins/hyscribe-test/templates/*.html; do
  "$DOCKER" exec -i "$NAME" sh -c "cat > $PLUGINS/hyscribe-test/templates/$(basename "$file")" < "$file"
done
"$DOCKER" exec "$NAME" mkdir -p "$PLUGINS/hyscribe-test/parts"
for file in "$ROOT"/reference/plugins/hyscribe-test/parts/*.html; do
  "$DOCKER" exec -i "$NAME" sh -c "cat > $PLUGINS/hyscribe-test/parts/$(basename "$file")" < "$file"
done
printf '<?php\ndefine( "DISABLE_WP_CRON", true );\n' | "$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-no-cron.php"
# Apache's opcache looks for a changed file every two seconds.
sleep 3
header() { grep -i "^$1:" "$TMP.h" | head -1 | cut -d' ' -f2- | tr -d '\r' || true; }
mkdir -p "$PAGES"
: > "$OUT"
for state in registered customised; do
  sql < "$ROOT/reference/catalog/content.sql"
  sql < "$HERE/content.sql"
  sql < "$HERE/parts.sql"
  [ "$state" = customised ] && sql < "$HERE/customised.sql"
  sql <<'SQL'
UPDATE wp_options SET option_value = 'a:1:{i:0;s:31:"hyscribe-test/hyscribe-test.php";}' WHERE option_name = 'active_plugins';
INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('ext_templates', '1', 'auto'), ('ext_parts', '1', 'auto');
SQL
  n=0
  grep -v '^#' "$HERE/pages.list" | while read -r path; do
    : > "$TMP"
    : > "$TMP.h"
    curl -s -o "$TMP" -D "$TMP.h" --connect-to "127.0.0.1:8081:127.0.0.1:$PORT" "http://127.0.0.1:8081$path"
    n=$((n + 1))
    perl -0pi -e 's#<link rel="EditURI".*?/>\n##gs' "$TMP"
    cp "$TMP" "$PAGES/$state-$n.html"
    printf '%s\tpage\t%s\t%s\t%s\tsha256:%s\n' "$state" "$path" "$(head -1 "$TMP.h" | cut -d' ' -f2)" \
      "$(header Content-Type)" "$(sha256sum "$TMP" | cut -d' ' -f1)" >> "$OUT"
  done
  "$DOCKER" exec -i "$NAME" php /dev/stdin < "$HERE/rest.php" | sed "s/^/$state\trest\t/" >> "$OUT"
  remove
done
wc -l "$OUT"
# The steps of saves.list, one request each.
SAVES="$ROOT/crates/hyscribe-http/tests/golden/block-templates-saves.tsv"
mkdir -p "$PAGES-saves"
sql < "$ROOT/reference/rest/users.sql"
sql < "$ROOT/reference/catalog/content.sql"
sql < "$HERE/content.sql"
sql <<'SQL'
UPDATE wp_options SET option_value = 'a:1:{i:0;s:31:"hyscribe-test/hyscribe-test.php";}' WHERE option_name = 'active_plugins';
INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('ext_templates', '1', 'auto');
ALTER TABLE wp_posts AUTO_INCREMENT = 2001;
ALTER TABLE wp_postmeta AUTO_INCREMENT = 2001;
ALTER TABLE wp_terms AUTO_INCREMENT = 2001;
ALTER TABLE wp_term_taxonomy AUTO_INCREMENT = 2001;
SQL
"$DOCKER" exec -i "$NAME" sh -c 'cat > /tmp/bt-rows.sql' < "$HERE/rows.sql"
: > "$SAVES"
grep -v '^#' "$HERE/saves.list" | while IFS=$'\t' read -r step who kind method route body flags; do
  "$DOCKER" exec -i "$NAME" php /dev/stdin "$step" "$who" "$kind" "$method" "$route" "$body" < "$HERE/saves.php" \
    | sed "s/^/$step\t/" >> "$SAVES"
  [ "$flags" = pages ] || continue
  n=0
  grep -v '^#' "$HERE/saves-pages.list" | while read -r path; do
    : > "$TMP"
    : > "$TMP.h"
    curl -s -o "$TMP" -D "$TMP.h" --connect-to "127.0.0.1:8081:127.0.0.1:$PORT" "http://127.0.0.1:8081$path"
    n=$((n + 1))
    perl -0pi -e 's#<link rel="EditURI".*?/>\n##gs' "$TMP"
    cp "$TMP" "$PAGES-saves/$step-$n.html"
    printf '%s\tpage\t%s\t%s\t%s\tsha256:%s\n' "$step" "$path" "$(head -1 "$TMP.h" | cut -d' ' -f2)" \
      "$(header Content-Type)" "$(sha256sum "$TMP" | cut -d' ' -f1)" >> "$SAVES"
  done
done
wc -l "$SAVES"
