#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records the main query as the plugin the test extension stands in for
# (reference/plugins/hyscribe-test) changes it, in each state of
# `ext_catalog` (ADR 0033), for the requests of requests.list as a visitor,
# over reference/main-query/content.sql:
# - crates/hyscribe-http/tests/golden/main-query.tsv:
#   state<TAB>url<TAB>status<TAB>post IDs listed<TAB>hex(body)<TAB>vars
#   (`vars`: the JSON the plugin sends in X-Mq-Vars in its `vars` state: what
#   $query->get() answers and which conditional tags hold)
# With `singular` as its argument it records reference/main-query/singular.list
# over content.sql and singular.sql instead (a single post, a page, an
# attachment and an address that finds nothing) into
# crates/hyscribe-http/tests/golden/main-query-singular.tsv, in the same columns.
# The plugin is loaded as a must-use plugin, with cron off, for the run and
# removed after; the content is deleted and the options table put back
# after. Needs php.sh up over a fresh db.sh up, answering as
# http://127.0.0.1:8081 (HYSCRIBE_PHP_HOME when HYSCRIBE_PHP_PORT is another).
set -euo pipefail
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
DB="${HYSCRIBE_DB_CONTAINER:-hyscribe-default-install-db}"
BASE=http://127.0.0.1:8081
PORT="${HYSCRIBE_PHP_PORT:-8081}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
LIST="$ROOT/reference/main-query/requests.list"
OUT="$ROOT/crates/hyscribe-http/tests/golden/main-query.tsv"
EXTRA=/dev/null
if [ "${1:-}" = singular ]; then
  LIST="$ROOT/reference/main-query/singular.list"
  OUT="$ROOT/crates/hyscribe-http/tests/golden/main-query-singular.tsv"
  EXTRA="$ROOT/reference/main-query/singular.sql"
fi
MU=/var/www/html/wp-content/mu-plugins
TMP=$(mktemp)
HEADERS=$(mktemp)
OPTIONS=$(mktemp)
sql() { "$DOCKER" exec -i "$DB" mariadb -uroot -preference-only wordpress "$@"; }
"$DOCKER" exec "$DB" mariadb-dump -uroot -preference-only wordpress wp_options > "$OPTIONS"
cleanup() {
  sql <<'SQL'
DELETE FROM wp_term_relationships WHERE object_id BETWEEN 851 AND 872;
DELETE FROM wp_postmeta WHERE post_id BETWEEN 851 AND 872;
DELETE FROM wp_posts WHERE ID BETWEEN 851 AND 872;
DELETE FROM wp_term_taxonomy WHERE term_taxonomy_id = 861;
DELETE FROM wp_terms WHERE term_id = 860;
UPDATE wp_term_taxonomy SET count = 1 WHERE term_taxonomy_id = 1;
DROP TABLE IF EXISTS wp_ext_lookup;
SQL
  sql < "$OPTIONS"
  rm -f "$TMP" "$HEADERS" "$OPTIONS"
  "$DOCKER" exec "$NAME" rm -rf "$MU/hyscribe-main-query.php" "$MU/hyscribe-test"
}
trap cleanup EXIT
sql < "$ROOT/reference/main-query/content.sql"
sql < "$EXTRA"
"$DOCKER" exec "$NAME" mkdir -p "$MU/hyscribe-test"
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-test/hyscribe-test.php" < "$ROOT/reference/plugins/hyscribe-test/hyscribe-test.php"
printf '<?php\ndefine( "DISABLE_WP_CRON", true );\nrequire __DIR__ . "/hyscribe-test/hyscribe-test.php";\n' |
  "$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-main-query.php"
# Apache's opcache looks for a changed file every two seconds.
sleep 3
: > "$OUT"
grep -v '^#' "$LIST" | while IFS=$'\t' read -r state url; do
  value=$([ "$state" = - ] && echo '' || echo "$state")
  # A state `sticky-<name>` is `<name>` with post 856 sticky.
  case "$state" in sticky-*) sticky='a:1:{i:0;i:856;}' ;; *) sticky='a:0:{}' ;; esac
  printf "DELETE FROM wp_options WHERE option_name = 'ext_catalog';\nINSERT INTO wp_options (option_name, option_value, autoload) VALUES ('ext_catalog', '%s', 'auto');\nUPDATE wp_options SET option_value = '%s' WHERE option_name = 'sticky_posts';\n" "$value" "$sticky" | sql
  status=$(curl -s -D "$HEADERS" --connect-to "127.0.0.1:8081:127.0.0.1:$PORT" -o "$TMP" -w '%{http_code}' "$BASE$url")
  vars=$(tr -d '\r' < "$HEADERS" | sed -n 's/^[Xx]-[Mm]q-[Vv]ars: //p')
  case "$url" in
    *feed=*) ids=$(grep -oE '<guid[^>]*>[^<]*\?p=[0-9]+' "$TMP" | grep -oE '[0-9]+$' | paste -sd, || true) ;;
    *) ids=$(grep -oE 'wp-block-post post-[0-9]+' "$TMP" | grep -oE '[0-9]+$' | paste -sd, || true) ;;
  esac
  printf '%s\t%s\t%s\t%s\t%s\t%s\n' "$state" "$url" "$status" "$ids" "$(xxd -p "$TMP" | tr -d '\n')" "$vars" >> "$OUT"
done
cut -f1-4 "$OUT"
