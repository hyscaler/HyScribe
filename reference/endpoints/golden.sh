#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records the rewrite endpoints and tags of the plugin the test extension
# stands in for (reference/plugins/hyscribe-test), added on init while the
# option `ext_endpoints` is set, as PHP makes and serves them:
# - crates/hyscribe-http/tests/golden/extension-endpoints.tsv: the rewrite
#   rules of each setup of setups.list,
#   `setup<TAB>structure<TAB>catalog<TAB>page_on_front` then regex<TAB>query
# - crates/hyscribe-http/tests/golden/extension-endpoint-pages.tsv: the
#   requests of requests.list for a visitor with plain permalinks and
#   /%postname%/: state<TAB>path<TAB>status<TAB>Content-Type<TAB>hex(body)
# The plugin is a must-use plugin, with cron off, for the run; the options
# table is put back after each setup and state. Needs php.sh up over a
# fresh db.sh up; HYSCRIBE_PHP_PORT reaches a PHP whose home stays
# http://127.0.0.1:8081.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
DB="${HYSCRIBE_DB_CONTAINER:-hyscribe-default-install-db}"
PORT="${HYSCRIBE_PHP_PORT:-8081}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
HERE="$ROOT/reference/endpoints"
RULES="$ROOT/crates/hyscribe-http/tests/golden/extension-endpoints.tsv"
OUT="$ROOT/crates/hyscribe-http/tests/golden/extension-endpoint-pages.tsv"
MU=/var/www/html/wp-content/mu-plugins
TMP=$(mktemp)
OPTIONS=$(mktemp)
sql() { "$DOCKER" exec -i "$DB" mariadb -uroot -preference-only wordpress "$@"; }
"$DOCKER" exec "$DB" mariadb-dump -uroot -preference-only wordpress wp_options > "$OPTIONS"
cleanup() {
  sql < "$OPTIONS"
  rm -f "$TMP" "$TMP.h" "$OPTIONS"
  "$DOCKER" exec "$NAME" rm -rf "$MU/hyscribe-endpoints.php" "$MU/hyscribe-test"
}
trap cleanup EXIT
"$DOCKER" exec "$NAME" mkdir -p "$MU/hyscribe-test"
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-test/hyscribe-test.php" < "$ROOT/reference/plugins/hyscribe-test/hyscribe-test.php"
printf '<?php\ndefine( "DISABLE_WP_CRON", true );\nrequire __DIR__ . "/hyscribe-test/hyscribe-test.php";\n' |
  "$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-endpoints.php"
# Apache's opcache looks for a changed file every two seconds.
sleep 3
# set_options <structure> <catalog> <page_on_front>: the options of a setup.
set_options() {
  {
    printf "UPDATE wp_options SET option_value = '%s' WHERE option_name = 'permalink_structure';\n" "$1"
    printf "UPDATE wp_options SET option_value = '%s' WHERE option_name = 'page_on_front';\n" "$3"
    printf "DELETE FROM wp_options WHERE option_name IN ('rewrite_rules', 'ext_endpoints', 'ext_catalog');\n"
    printf "INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('ext_endpoints', '1', 'auto');\n"
    if [ "$2" = 1 ]; then
      printf "INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('ext_catalog', '1', 'auto');\n"
    fi
  } | sql
}
: > "$RULES"
grep -v '^#' "$HERE/setups.list" | while IFS=$'\t' read -r structure catalog front; do
  set_options "$structure" "$catalog" "$front"
  printf 'setup\t%s\t%s\t%s\n' "$structure" "$catalog" "$front" >> "$RULES"
  # As wp_rewrite_rules() makes them, with $matches[n].
  "$DOCKER" exec "$NAME" php -r 'require "/var/www/html/wp-load.php"; $GLOBALS["wp_rewrite"]->matches = "matches"; foreach ( $GLOBALS["wp_rewrite"]->rewrite_rules() as $regex => $query ) { echo $regex, "\t", $query, "\n"; }' >> "$RULES"
  sql < "$OPTIONS"
done
header() { grep -i "^$1:" "$TMP.h" | head -1 | cut -d' ' -f2- | tr -d '\r' || true; }
: > "$OUT"
for state in plain pretty; do
  structure=
  if [ "$state" = pretty ]; then
    structure='/%postname%/'
  fi
  set_options "$structure" 0 0
  grep -v '^#' "$HERE/requests.list" | awk -F'\t' -v s="$state" '$1 == s { print $2 }' | while read -r path; do
    : > "$TMP"
    : > "$TMP.h"
    curl -s -o "$TMP" -D "$TMP.h" --connect-to "127.0.0.1:8081:127.0.0.1:$PORT" "http://127.0.0.1:8081$path"
    status=$(head -1 "$TMP.h" | cut -d' ' -f2)
    printf '%s\t%s\t%s\t%s\t%s\n' "$state" "$path" "$status" "$(header Content-Type)" \
      "$(xxd -p "$TMP" | tr -d '\n')" >> "$OUT"
  done
  sql < "$OPTIONS"
done
wc -l "$RULES" "$OUT"
