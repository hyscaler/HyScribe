#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records the PHP oracle's list screens of the post types of the plugin the
# test extension stands in for (reference/plugins/hyscribe-test), its shop
# registered (`ext_catalog`), over content.sql, which it adds and deletes:
# - in the `plain` state, the lists as core prints them
# - in the `lists` state (`ext_hooks`), also its coupons, and the lists as
#   its hooks change them: columns and cells, sortable and primary columns,
#   row and bulk actions, views, filters, Quick Edit and Bulk Edit fields
# - in the `screens` state (`ext_screens`), the lists of the types of its own
#   screens: tickets, leases and a type without a screen
# as the administrator, into
# crates/hyscribe-http/tests/golden/extension-lists.tsv:
#   state<TAB>path<TAB>status<TAB>hex(page)
# Nonces are left as PHP made them; the tests mask them. The options table
# is put back after the run; start from a fresh db.sh up, and php.sh up with
# HYSCRIBE_PHP_HOME=http://127.0.0.1:8081.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
DB="${HYSCRIBE_DB_CONTAINER:-hyscribe-default-install-db}"
BASE="${HYSCRIBE_PHP_URL:-http://127.0.0.1:8081}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
HERE="$ROOT/reference/admin-lists"
OUT="$ROOT/crates/hyscribe-http/tests/golden/extension-lists.tsv"
MU=/var/www/html/wp-content/mu-plugins
PLUGIN=/var/www/html/wp-content/plugins/hyscribe-test
TMP=$(mktemp)
OPTIONS=$(mktemp)
sql() { "$DOCKER" exec -i "$DB" mariadb -uroot -preference-only wordpress "$@"; }
"$DOCKER" exec "$DB" mariadb-dump -uroot -preference-only wordpress wp_options > "$OPTIONS"
cleanup() {
  sql < "$OPTIONS"
  sed -n 's/^-- delete: //p' "$HERE/content.sql" | sql
  rm -f "$TMP" "$OPTIONS"
  "$DOCKER" exec "$NAME" rm -rf "$MU/hyscribe-as-role.php" "$PLUGIN"
  "$ROOT/reference/admin-look/look.sh" remove || true
}
trap cleanup EXIT
"$ROOT/reference/admin-look/look.sh" add
"$DOCKER" exec "$NAME" mkdir -p "$MU" "$PLUGIN"
"$DOCKER" exec -i "$NAME" sh -c "cat > $PLUGIN/hyscribe-test.php" < "$ROOT/reference/plugins/hyscribe-test/hyscribe-test.php"
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-as-role.php" < "$ROOT/reference/admin-menu/as-role.php"
sql < "$HERE/content.sql"
state() {
  sql < "$OPTIONS"
  printf "UPDATE wp_options SET option_value = 'a:1:{i:0;s:31:\"hyscribe-test/hyscribe-test.php\";}' WHERE option_name = 'active_plugins';\n" | sql
  printf "INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('ext_catalog', '1', 'auto');\n" | sql
  if [ "$1" = screens ]; then
    printf "INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('ext_screens', '1', 'auto');\n" | sql
    # The tickets' capabilities are the administrator role's, as users of the
    # type's authors list are found by the role's capabilities.
    "$DOCKER" exec "$NAME" php -r 'require "/var/www/html/wp-load.php"; $role = get_role( "administrator" ); foreach ( array( "edit_tickets", "edit_others_tickets", "delete_tickets", "publish_tickets", "read_private_tickets", "delete_private_tickets", "delete_published_tickets", "delete_others_tickets", "edit_private_tickets", "edit_published_tickets" ) as $cap ) { $role->add_cap( $cap ); }'
  elif [ "$1" != plain ]; then
    printf "INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('ext_hooks', '%s', 'auto');\n" "$1" | sql
  fi
}
: > "$OUT"
while read -r asked path; do
  case "$asked" in '' | '#'*) continue ;; esac
  state "$asked"
  : > "$TMP"
  status=$(curl -s -H "Host: 127.0.0.1:8081" -o "$TMP" -w '%{http_code}' -b "hyscribe_role=administrator" "$BASE/wp-admin/$path")
  printf '%s\t%s\t%s\t%s\n' "$asked" "$path" "$status" "$(xxd -p "$TMP" | tr -d '\n')" >> "$OUT"
done < "$HERE/screens.list"
