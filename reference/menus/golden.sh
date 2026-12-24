#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records the PHP oracle's Menus screen (nav-menus.php), its actions and its
# Ajax actions for the requests of cases.list, as each role, with the menu
# locations of variants.php, as crates/hyscribe-http/tests/golden/menus.tsv:
#   case<TAB>status<TAB>location<TAB>hex(what is printed)
# A screen is kept from its screen options to its end after the body's tag
# and the script's data, a case named page-* whole. Nonces are masked as
# %nonce:<action>%, new post IDs are as inserted over a fresh fixture. Every
# case starts from the default install's fixture and its state's SQL files,
# which the script loads and takes out again at the end. Needs php.sh up with
# HYSCRIBE_PHP_HOME=http://127.0.0.1:8081 over db.sh up; take both down after.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
DB="${HYSCRIBE_DB_CONTAINER:-hyscribe-default-install-db}"
PORT="${HYSCRIBE_PHP_PORT:-8081}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
OUT="$ROOT/crates/hyscribe-http/tests/golden/menus.tsv"
FIXTURE="$ROOT/fixtures/default-install/7.2-twentytwentyfive/database.sql"
MU=/var/www/html/wp-content/mu-plugins
TMP=$(mktemp)
NONCES=$(mktemp)
sql() { "$DOCKER" exec -i "$DB" mariadb -uroot -preference-only wordpress; }
cleanup() {
  sql < "$FIXTURE"
  rm -f "$TMP" "$TMP.head" "$NONCES"
  "$DOCKER" exec "$NAME" rm -f "$MU/hyscribe-as-role.php" "$MU/hyscribe-variants.php"
  "$ROOT/reference/admin-look/look.sh" remove || true
}
trap cleanup EXIT
"$ROOT/reference/admin-look/look.sh" add
"$DOCKER" exec -i "$NAME" sh -c "mkdir -p $MU && cat > $MU/hyscribe-as-role.php" < "$ROOT/reference/admin-menu/as-role.php"
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-variants.php" < "$ROOT/reference/menus/variants.php"
actions="log-out heartbeat-nonce wp_rest screen-options-nonce closedpostboxes meta-box-order update-nav_menu add-menu_item save-menu-locations move-menu_item nav_menus_bulk_actions internal-linking"
for id in 0 901 902 903 904 9999 $(seq 937 945) 77 88 908; do
  actions="$actions delete-nav_menu-$id"
done
for id in 2 $(seq 911 926) $(seq 937 945); do
  actions="$actions delete-menu_item_$id"
done
# shellcheck disable=SC2086
"$DOCKER" exec "$NAME" php -r 'require "/var/www/html/wp-load.php"; wp_set_current_user( 1 ); foreach ( array_slice( $argv, 1 ) as $action ) { echo wp_create_nonce( $action ), "\t", $action, "\n"; }' \
  $actions > "$NONCES"
: > "$OUT"
while IFS=$'\t' read -r -u 3 case variant state role method target body; do
  [[ -z "$case" || "$case" == \#* ]] && continue
  {
    cat "$FIXTURE"
    [ "$state" = - ] || for file in ${state//+/ }; do cat "$ROOT/reference/menus/$file.sql"; done
  } | sql
  while IFS=$'\t' read -r nonce action; do
    target="${target//%nonce:$action%/$nonce}"
    body="${body//%nonce:$action%/$nonce}"
  done < "$NONCES"
  sent=()
  [ "$method" = POST ] && sent=(--data-raw "$body")
  : > "$TMP"
  status=$(curl -s -g -o "$TMP" -D "$TMP.head" -w '%{http_code}' --connect-to "127.0.0.1:8081:127.0.0.1:$PORT" \
    -b "hyscribe_role=$role; hyscribe_variant=$variant" "${sent[@]}" "http://127.0.0.1:8081/wp-admin/$target")
  location=$(sed -n 's/^[Ll]ocation: //p' "$TMP.head" | tr -d '\r')
  page=$(php -r '
    $p = file_get_contents( $argv[1] );
    foreach ( file( $argv[2], FILE_IGNORE_NEW_LINES ) as $line ) {
      list( $nonce, $action ) = explode( "\t", $line );
      $p = str_replace( $nonce, "%nonce:$action%", $p );
    }
    $p = preg_replace( array( "/\"time\":\"[0-9]+\"/", "/cancel=[0-9]{10}/" ), array( "\"time\":\"%time%\"", "cancel=%time%" ), $p );
    if ( ! str_starts_with( $argv[3], "page-" ) && preg_match( "/<body[^>]*>/", $p, $body ) && preg_match( "/var menus = .*;/", $p, $data ) ) {
      $from = strpos( $p, "<div id=\"screen-meta\"" );
      $to   = strpos( $p, "</div><!-- /.wrap-->" );
      $p    = "$body[0]\n$data[0]\n" . substr( $p, $from, $to - $from );
    }
    echo bin2hex( 302 === (int) $argv[4] ? "" : $p );' "$TMP" "$NONCES" "$case" "$status")
  printf '%s\t%s\t%s\t%s\n' "$case" "$status" "$location" "$page" >> "$OUT"
done 3< "$ROOT/reference/menus/cases.list"
wc "$OUT"
