#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records the PHP oracle's term screens of the taxonomies of the plugin the
# test extension stands in for (reference/plugins/hyscribe-test), registered
# while `ext_catalog` and `ext_term_screens` are set, over content.sql, which
# it adds and deletes: each screen of screens.list as its role (as-role.php),
# into crates/hyscribe-http/tests/golden/extension-terms.tsv:
#   role<TAB>path<TAB>status<TAB>Location<TAB>hex(page)
# Nonces are left as PHP made them; the tests mask them. The options table is
# put back after the run; start from a fresh db.sh up, and php.sh up with
# HYSCRIBE_PHP_HOME=http://127.0.0.1:8081.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
DB="${HYSCRIBE_DB_CONTAINER:-hyscribe-default-install-db}"
BASE="${HYSCRIBE_PHP_URL:-http://127.0.0.1:${HYSCRIBE_PHP_PORT:-8081}}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
HERE="$ROOT/reference/admin-terms"
OUT="${HYSCRIBE_GOLDEN_OUT:-$ROOT/crates/hyscribe-http/tests/golden/extension-terms.tsv}"
MU=/var/www/html/wp-content/mu-plugins
PLUGIN=/var/www/html/wp-content/plugins/hyscribe-test
TMP=$(mktemp -d)
OPTIONS=$TMP/options.sql
sql() { "$DOCKER" exec -i "$DB" mariadb -uroot -preference-only wordpress "$@"; }
"$DOCKER" exec "$DB" mariadb-dump -uroot -preference-only wordpress wp_options > "$OPTIONS"
cleanup() {
  sql < "$OPTIONS"
  sed -n 's/^-- delete: //p' "$HERE/content.sql" | sql
  rm -rf "$TMP"
  "$DOCKER" exec "$NAME" rm -rf "$MU/hyscribe-as-role.php" "$PLUGIN"
  "$ROOT/reference/admin-look/look.sh" remove || true
}
trap cleanup EXIT
"$ROOT/reference/admin-look/look.sh" add
"$DOCKER" exec "$NAME" mkdir -p "$MU" "$PLUGIN"
"$DOCKER" exec -i "$NAME" sh -c "cat > $PLUGIN/hyscribe-test.php" < "$ROOT/reference/plugins/hyscribe-test/hyscribe-test.php"
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-as-role.php" < "$ROOT/reference/admin-menu/as-role.php"
sql < "$HERE/content.sql"
printf "UPDATE wp_options SET option_value = 'a:1:{i:0;s:31:\"hyscribe-test/hyscribe-test.php\";}' WHERE option_name = 'active_plugins';\n" | sql
printf "INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('ext_catalog', '1', 'auto'), ('ext_term_screens', '1', 'auto');\n" | sql
: > "$OUT"
while IFS=$'\t' read -r role path; do
  case "$role" in '' | '#'*) continue ;; esac
  status=$(curl -g -s -H "Host: 127.0.0.1:8081" -o "$TMP/body" -D "$TMP/head" -w '%{http_code}' -b "hyscribe_role=$role" "$BASE/wp-admin/$path")
  location=$(grep -i '^location:' "$TMP/head" | cut -d' ' -f2- | tr -d '\r' || true)
  printf '%s\t%s\t%s\t%s\t%s\n' "$role" "$path" "$status" "$location" "$(xxd -p "$TMP/body" | tr -d '\n')" >> "$OUT"
done < "$HERE/screens.list"
wc -l "$OUT"
