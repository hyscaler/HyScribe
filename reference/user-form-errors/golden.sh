#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records what the PHP oracle answers when a save of Add User, Edit User or
# the profile is refused: the form again with the errors, for the requests
# of reference/user-form-errors/cases.list, sent as user 1, an
# administrator (reference/admin-menu/as-role.php), with the nonce the form
# carries, over the users of reference/users-list/content.sql, which it adds
# and deletes after. Into crates/hyscribe-admin/tests/golden/user-form-errors.tsv:
#   case<TAB>file<TAB>body<TAB>variant<TAB>status<TAB>hex(page)
# the nonces masked as %nonce:action% and the generated password as
# %password%, as reference/user-edit/golden.sh masks them. The variant
# `banned` has the must-use plugin banned.php ban two logins. The refused
# saves write nothing. Start from a fresh db.sh up, then php.sh up, and take
# both down after.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
DB="${HYSCRIBE_DB_CONTAINER:-hyscribe-default-install-db}"
BASE="${HYSCRIBE_PHP_URL:-http://127.0.0.1:8081}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
HERE="$ROOT/reference/user-form-errors"
OUT="${GOLDEN_OUT:-$ROOT/crates/hyscribe-admin/tests/golden/user-form-errors.tsv}"
MU=/var/www/html/wp-content/mu-plugins
TMP=$(mktemp -d)
sql() { "$DOCKER" exec -i "$DB" mariadb -uroot -preference-only wordpress "$@"; }
cleanup() {
  rm -rf "$TMP"
  echo "DELETE FROM wp_users WHERE ID BETWEEN 601 AND 607; DELETE FROM wp_usermeta WHERE umeta_id BETWEEN 601 AND 629;
    DELETE FROM wp_posts WHERE ID BETWEEN 601 AND 604;" | sql
  "$DOCKER" exec "$NAME" rm -f "$MU/hyscribe-as-role.php" "$MU/hyscribe-banned.php"
  "$ROOT/reference/admin-look/look.sh" remove || true
}
trap cleanup EXIT
"$ROOT/reference/admin-look/look.sh" add
"$DOCKER" exec -i "$NAME" sh -c "mkdir -p $MU && cat > $MU/hyscribe-as-role.php" < "$ROOT/reference/admin-menu/as-role.php"
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-banned.php" < "$HERE/banned.php"
sql < "$ROOT/reference/users-list/content.sql"
actions="log-out heartbeat-nonce wp_rest save-color-scheme create-user"
for id in 0 1 601; do actions="$actions update-user_$id reset-password-for-$id"; done
# shellcheck disable=SC2086
"$DOCKER" exec "$NAME" php -r 'require "/var/www/html/wp-load.php"; wp_set_current_user( 1 ); foreach ( array_slice( $argv, 1 ) as $action ) { echo wp_create_nonce( $action ), "\t", $action, "\n"; }' \
  $actions > "$TMP/nonces"
: > "$OUT"
while IFS=$'\t' read -r case file body action field variant; do
  case "$case" in '#'*) continue ;; esac
  nonce=$("$DOCKER" exec "$NAME" php -r 'require "/var/www/html/wp-load.php"; wp_set_current_user( 1 ); echo wp_create_nonce( $argv[1] );' "$action")
  status=$(curl -g -s -o "$TMP/body" -w '%{http_code}' -b "hyscribe_role=administrator; hyscribe_variant=$variant" \
    -H 'Content-Type: application/x-www-form-urlencoded' --data-raw "$body&$field=$nonce" "$BASE/wp-admin/$file")
  page=$(php -r '
    $p = file_get_contents( $argv[1] );
    foreach ( file( $argv[2], FILE_IGNORE_NEW_LINES ) as $line ) {
      list( $nonce, $action ) = explode( "\t", $line );
      $p = str_replace( $nonce, "%nonce:$action%", $p );
    }
    $p = preg_replace( "/\"time\":\"[0-9]+\"/", "\"time\":\"%time%\"", $p );
    $p = preg_replace( "/data-pw=\"[^\"]*\"/", "data-pw=\"%password%\"", $p );
    echo bin2hex( $p );' "$TMP/body" "$TMP/nonces")
  printf '%s\t%s\t%s\t%s\t%s\t%s\n' "$case" "$file" "$body" "$variant" "$status" "$page" >> "$OUT"
done < "$HERE/cases.list"
wc -l "$OUT"
