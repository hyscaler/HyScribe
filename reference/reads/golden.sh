#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records the links and the reads of posts, terms and users (SDK 0.6), the
# taxonomies and any user's capabilities (SDK 0.9) as
# the plugin the test extension stands in for
# (reference/plugins/hyscribe-test) prints them for a visitor, over
# reference/reads/content.sql, with plain permalinks and then with
# /%postname%/, a group of `ext_reads` a request, and the taxonomies again
# with the shop's catalog on (`ext_catalog`, the state `catalog`):
# - crates/hyscribe-http/tests/golden/extension-reads.tsv:
#   state<TAB>group<TAB>hex(body)
#   Over db.sh's MySQL (HYSCRIBE_DB_ENGINE=mysql), extension-reads-mysql.tsv
#   gets the lines that differ from it: posts of one date in another order.
# The plugin is loaded as a must-use plugin, with cron off, for the run and
# removed after; the content is deleted and the options table put back
# after. Needs php.sh up over a fresh db.sh up, answering as
# http://127.0.0.1:8081 (HYSCRIBE_PHP_HOME) when on another port.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
DB="${HYSCRIBE_DB_CONTAINER:-hyscribe-default-install-db}"
BASE="${HYSCRIBE_PHP_URL:-http://127.0.0.1:${HYSCRIBE_PHP_PORT:-8081}}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
OUT="$ROOT/crates/hyscribe-http/tests/golden/extension-reads.tsv"
CLIENT=mariadb DUMP=mariadb-dump
if [ "${HYSCRIBE_DB_ENGINE:-mariadb}" = mysql ]; then
  MARIADB="$OUT" OUT="${OUT%.tsv}-mysql.tsv" CLIENT=mysql DUMP=mysqldump
fi
MU=/var/www/html/wp-content/mu-plugins
TMP=$(mktemp)
OPTIONS=$(mktemp)
sql() { "$DOCKER" exec -i "$DB" "$CLIENT" -uroot -preference-only wordpress "$@"; }
"$DOCKER" exec "$DB" "$DUMP" -uroot -preference-only wordpress wp_options > "$OPTIONS"
cleanup() {
  sql <<'SQL'
DELETE FROM wp_options WHERE option_name = 'category_children';
DELETE FROM wp_term_relationships WHERE object_id BETWEEN 831 AND 835;
DELETE FROM wp_posts WHERE ID BETWEEN 831 AND 835;
DELETE FROM wp_term_taxonomy WHERE term_taxonomy_id BETWEEN 811 AND 822;
DELETE FROM wp_terms WHERE term_id BETWEEN 811 AND 822;
DELETE FROM wp_usermeta WHERE user_id IN (801, 802, 803);
DELETE FROM wp_users WHERE ID IN (801, 802, 803);
SQL
  sql < "$OPTIONS"
  rm -f "$TMP" "$OPTIONS"
  "$DOCKER" exec "$NAME" rm -rf "$MU/hyscribe-reads.php" "$MU/hyscribe-test"
}
trap cleanup EXIT
sql < "$ROOT/reference/reads/content.sql"
"$DOCKER" exec "$NAME" mkdir -p "$MU/hyscribe-test"
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-test/hyscribe-test.php" < "$ROOT/reference/plugins/hyscribe-test/hyscribe-test.php"
printf '<?php\ndefine( "DISABLE_WP_CRON", true );\nrequire __DIR__ . "/hyscribe-test/hyscribe-test.php";\n' |
  "$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-reads.php"
# Apache's opcache looks for a changed file every two seconds.
sleep 3
: > "$OUT"
for state in plain pretty; do
  if [ "$state" = pretty ]; then
    printf "UPDATE wp_options SET option_value = '/%%postname%%/' WHERE option_name = 'permalink_structure';\nDELETE FROM wp_options WHERE option_name = 'rewrite_rules';\n" | sql
  fi
  for group in links posts queries users profiles authors terms taxonomies types capabilities; do
    curl -s -H 'Host: 127.0.0.1:8081' -o "$TMP" "$BASE/?ext_reads=$group"
    printf '%s\t%s\t%s\n' "$state" "$group" "$(xxd -p "$TMP" | tr -d '\n')" >> "$OUT"
  done
done
printf "INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('ext_catalog', '1', 'auto');\n" | sql
for group in taxonomies types; do
  curl -s -H 'Host: 127.0.0.1:8081' -o "$TMP" "$BASE/?ext_reads=$group"
  printf '%s\t%s\t%s\n' catalog "$group" "$(xxd -p "$TMP" | tr -d '\n')" >> "$OUT"
done
if [ -n "${MARIADB:-}" ]; then
  grep -vxFf "$MARIADB" "$OUT" > "$TMP" || true
  cat "$TMP" > "$OUT"
fi
wc -l "$OUT"
