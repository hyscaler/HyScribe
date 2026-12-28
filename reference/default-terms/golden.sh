#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records what register_taxonomy() writes for a `default_term` on the PHP
# oracle: the terms, options and relationships of rows.sql after each request
# of cases.list, and after the same request again where it changes any
# (`again`), with the answer to a form posted, with the plugin the test
# extension stands in for (reference/plugins/hyscribe-test) active:
#   crates/hyscribe-http/tests/golden/default-terms.tsv   case<TAB>row
# Every case starts from the default install's fixture, which is loaded again
# at the end. Needs php.sh up over a fresh db.sh up; take both down after.
#   reference/default-terms/golden.sh
set -euo pipefail
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
DB="${HYSCRIBE_DB_CONTAINER:-hyscribe-default-install-db}"
PORT="${HYSCRIBE_PHP_PORT:-8081}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
HERE="$ROOT/reference/default-terms"
OUT="$ROOT/crates/hyscribe-http/tests/golden/default-terms.tsv"
FIXTURE="$ROOT/fixtures/default-install/7.2-twentytwentyfive/database.sql"
MU=/var/www/html/wp-content/mu-plugins
PLUGIN=/var/www/html/wp-content/plugins/hyscribe-test
sql() { "$DOCKER" exec -i "$DB" mariadb -uroot -preference-only -N --raw wordpress; }
cleanup() {
  sql < "$FIXTURE"
  "$DOCKER" exec "$NAME" rm -rf "$MU/hyscribe-no-cron.php" "$PLUGIN"
}
trap cleanup EXIT
"$DOCKER" exec "$NAME" mkdir -p "$MU" "$PLUGIN"
"$DOCKER" exec -i "$NAME" sh -c "cat > $PLUGIN/hyscribe-test.php" < "$ROOT/reference/plugins/hyscribe-test/hyscribe-test.php"
echo "<?php remove_action( 'init', 'wp_cron' );" | "$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-no-cron.php"
: > "$OUT"
while IFS=$'\t' read -r -u 3 case classic setup target body; do
  case "$case" in '' | '#'*) continue ;; esac
  {
    cat "$FIXTURE"
    printf "UPDATE wp_options SET option_value = 'a:1:{i:0;s:31:\"hyscribe-test/hyscribe-test.php\";}' WHERE option_name = 'active_plugins';\n"
    # The option's text as an SQL string.
    printf "INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('ext_classic', '%s', 'auto');\n" "$(sed "s/\\\\/\\\\\\\\/g; s/'/''/g" <<< "$classic")"
    [ "$setup" = - ] || printf '%s;\n' "$setup"
  } | sql
  # Its rows, after what a form posted is answered.
  ask() {
    answer=$(curl -s -g --connect-to "127.0.0.1:8081:127.0.0.1:$PORT" ${body:+--data-raw "$body"} "http://127.0.0.1:8081$target" | tr -d '\0')
    [ -z "$body" ] || printf 'answer|%s\n' "$answer"
    sql < "$HERE/rows.sql"
  }
  first=$(ask)
  second=$(ask)
  sed "s/^/$case\t/" <<< "$first" >> "$OUT"
  [ "$first" = "$second" ] || sed "s/^/$case\tagain\t/" <<< "$second" >> "$OUT"
done 3< "$HERE/cases.list"
wc -l "$OUT"
