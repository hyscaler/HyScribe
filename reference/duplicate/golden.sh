#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records what PHP does of a post duplicated for the person using a
# duplicator, by the plugin the test extension stands in for
# (reference/plugins/hyscribe-test, its Ajax action ext_duplicate): the
# source post read as the person who may edit it, and the copy written as
# that person, as the administrator, an editor, an author, a contributor, a
# subscriber and a visitor, for each line of cases.list, one after another,
# into crates/hyscribe-http/tests/golden/extension-duplicates.tsv; with
# `changes` as its argument, the posts themselves updated, trashed, restored
# and deleted (changes.list) into extension-changes.tsv, and with `products`
# the same and copies of the shop's products, whose type and taxonomies the
# plugin registers while `ext_catalog` is set (products.list over
# products.sql), into extension-product-changes.tsv:
#   jar<TAB>form<TAB>status<TAB>answer<TAB>rows
# The rows are the posts, meta, term relationships and term counts it leaves
# (rows.sql, or changes.sql with the changed posts and their revisions), with DISALLOW_UNFILTERED_HTML as HyScribe has it. Start from a fresh db.sh up and php.sh up, and reset the database
# after.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
DB="${HYSCRIBE_DB_CONTAINER:-hyscribe-default-install-db}"
BASE="${HYSCRIBE_PHP_URL:-http://127.0.0.1:${HYSCRIBE_PHP_PORT:-8081}}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
HERE="$ROOT/reference/duplicate"
LIST="${1:-cases}"
ROWS="$HERE/changes.sql"
case "$LIST" in
  cases) OUT=extension-duplicates.tsv ROWS="$HERE/rows.sql" ;;
  changes) OUT=extension-changes.tsv ;;
  products) OUT=extension-product-changes.tsv ;;
  *) echo "usage: $0 [cases|changes|products]" >&2; exit 2 ;;
esac
OUT="$ROOT/crates/hyscribe-http/tests/golden/$OUT"
PLUGIN=/var/www/html/wp-content/plugins/hyscribe-test
SALT=/var/www/html/wp-content/mu-plugins/hyscribe-kses.php
TMP=$(mktemp -d)
sql() { "$DOCKER" exec -i "$DB" mariadb -uroot -preference-only -N --raw wordpress; }
cleanup() {
  rm -rf "$TMP"
  "$DOCKER" exec "$NAME" rm -rf "$PLUGIN" "$SALT"
  sql <<'SQL'
DELETE FROM wp_posts WHERE ID >= 8001;
DELETE FROM wp_options WHERE option_name IN ('ext_catalog', 'ext_product_cat_children');
DELETE FROM wp_postmeta WHERE post_id >= 8001;
DELETE FROM wp_term_relationships WHERE object_id >= 8001;
DELETE FROM wp_term_taxonomy WHERE term_taxonomy_id >= 8801;
DELETE FROM wp_terms WHERE term_id >= 8801;
DELETE FROM wp_usermeta WHERE user_id BETWEEN 701 AND 704;
DELETE FROM wp_users WHERE ID BETWEEN 701 AND 704;
UPDATE wp_term_taxonomy SET count = 1 WHERE term_taxonomy_id = 1;
SQL
}
trap cleanup EXIT
"$DOCKER" exec "$NAME" mkdir -p "$PLUGIN" "$(dirname "$SALT")"
echo '<?php define( "DISALLOW_UNFILTERED_HTML", true );' | "$DOCKER" exec -i "$NAME" sh -c "cat > $SALT"
"$DOCKER" exec -i "$NAME" sh -c "cat > $PLUGIN/hyscribe-test.php" < "$ROOT/reference/plugins/hyscribe-test/hyscribe-test.php"
printf "UPDATE wp_options SET option_value = 'a:1:{i:0;s:31:\"hyscribe-test/hyscribe-test.php\";}' WHERE option_name = 'active_plugins';\n" | sql
sql < "$ROOT/reference/rest/users.sql"
sql < "$HERE/content.sql"
[ "$LIST" != products ] || sql < "$HERE/products.sql"
for who in administrator editor author contributor subscriber; do
  login=$who
  [ "$who" = administrator ] && login=admin
  curl -s -o /dev/null -c "$TMP/$who.jar" -b 'wordpress_test_cookie=WP%20Cookie%20check' \
    --data-urlencode "log=$login" --data-urlencode 'pwd=reference-only-password' -d 'testcookie=1' "$BASE/wp-login.php"
done
: > "$OUT"
while IFS=$'\t' read -r jar form; do
  case "$jar" in '#'*) continue ;; esac
  args=(-s -o "$TMP/body" -D "$TMP/headers" --data-urlencode action=ext_duplicate)
  [ "$jar" = - ] || args+=(-b "$TMP/$jar.jar")
  rest="$form & "
  while [ -n "$rest" ]; do
    args+=(--data-urlencode "${rest%% & *}")
    rest="${rest#* & }"
  done
  curl "${args[@]}" "$BASE/wp-admin/admin-ajax.php"
  status=$(head -1 "$TMP/headers" | cut -d' ' -f2)
  rows=$(sql < "$ROWS" | paste -sd'~' | sed 's/~/ ~ /g')
  printf '%s\t%s\t%s\t%s\t%s\n' "$jar" "$form" "$status" "$(cat "$TMP/body")" "$rows" >> "$OUT"
done < <(grep -v '^#' "$HERE/$LIST.list")
wc -l "$OUT"
# jar	form: the person whose login cookies the request sends (- for a visitor)
# and the fields posted, each `name=value` with ` & ` between them.
