#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records what the plugin the test extension stands in for
# (reference/plugins/hyscribe-test) does to the Users screen and to a new
# login, in the PHP oracle, into crates/hyscribe-http/tests/golden/extension-users.tsv:
#   list<TAB>path<TAB>hex(page)    users.php as the administrator over
#       reference/users-list/content.sql, which it adds and deletes, while
#       ext_hooks is admin: the controls above and below the table
#       (restrict_manage_users), the views (views_users) and the links under
#       each row (user_row_actions), nonces masked as %nonce:action%
#   login<TAB>case<TAB>status<TAB>location<TAB>hex(error)<TAB>users
#       the logins `Blocked` the filter illegal_user_logins lists, asked in
#       lower and in upper case (ext_hooks illegal), in registration, Add
#       User, the REST API's user creation and a saved profile, each with an
#       allowed login as a control: the status, the Location header, the
#       error the answer shows (the message block of a page, or a REST
#       answer's JSON, or `created`) and the logins and addresses of the users
#       made (IDs above 1) with the first names of users 611 and 612
# Registration is a visitor's (reference/register/variants.php lets anyone
# register), the rest is user 1 as the administrator
# (reference/admin-menu/as-role.php). Start from a fresh db.sh up and php.sh
# up and reset both after, as the cases write.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
DB="${HYSCRIBE_DB_CONTAINER:-hyscribe-default-install-db}"
BASE="${HYSCRIBE_PHP_URL:-http://127.0.0.1:${HYSCRIBE_PHP_PORT:-8081}}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
HERE="$ROOT/reference/plugins"
OUT="$ROOT/crates/hyscribe-http/tests/golden/extension-users.tsv"
MU=/var/www/html/wp-content/mu-plugins
PLUGIN=/var/www/html/wp-content/plugins/hyscribe-test
TMP=$(mktemp)
NONCES=$(mktemp)
# Every request is made to the site's own address, as the pages print it.
curl() { command curl -H "Host: 127.0.0.1:8081" "$@"; }
sql() { "$DOCKER" exec -i "$DB" mariadb -uroot -preference-only wordpress "$@"; }
cleanup() {
  rm -f "$TMP" "$TMP.h" "$NONCES"
  "$DOCKER" exec "$NAME" rm -rf "$MU/hyscribe-as-role.php" "$MU/hyscribe-register.php" "$PLUGIN"
  "$ROOT/reference/admin-look/look.sh" remove || true
}
trap cleanup EXIT
"$ROOT/reference/admin-look/look.sh" add
"$DOCKER" exec "$NAME" mkdir -p "$MU" "$PLUGIN"
"$DOCKER" exec -i "$NAME" sh -c "cat > $PLUGIN/hyscribe-test.php" < "$HERE/hyscribe-test/hyscribe-test.php"
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-register.php" < "$ROOT/reference/register/variants.php"
file=hyscribe-test/hyscribe-test.php
printf "UPDATE wp_options SET option_value = 'a:1:{i:0;s:31:\"%s\";}' WHERE option_name = 'active_plugins';\n" "$file" | sql
hooks() {
  echo "DELETE FROM wp_options WHERE option_name = 'ext_hooks'; INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('ext_hooks', '$1', 'auto');" | sql
}
mask() {
  php -r '
    $p = file_get_contents( $argv[1] );
    foreach ( file( $argv[2], FILE_IGNORE_NEW_LINES ) as $line ) {
      list( $nonce, $action ) = explode( "\t", $line );
      $p = str_replace( $nonce, "%nonce:$action%", $p );
    }
    echo bin2hex( $p );' "$1" "$NONCES"
}
: > "$OUT"
# The Users screen with the hooks on.
hooks admin
sql < "$ROOT/reference/users-list/content.sql"
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-as-role.php" < "$ROOT/reference/admin-menu/as-role.php"
actions="log-out heartbeat-nonce wp_rest screen-options-nonce bulk-users delete-users create-user update-user_611 update-user_612"
# shellcheck disable=SC2086
"$DOCKER" exec "$NAME" php -r 'require "/var/www/html/wp-load.php"; wp_set_current_user( 1 ); foreach ( array_slice( $argv, 1 ) as $action ) { echo wp_create_nonce( $action ), "\t", $action, "\n"; }' \
  $actions > "$NONCES"
nonce() { awk -F'\t' -v a="$1" '$2 == a { print $1 }' "$NONCES"; }
for path in 'users.php' 'users.php?role=editor' 'users.php?s=zzzz'; do
  : > "$TMP"
  status=$(curl -s -o "$TMP" -w '%{http_code}' -b 'hyscribe_role=administrator; hyscribe_variant=x31users' "$BASE/wp-admin/$path")
  [ "$status" = 200 ] || { echo "PHP answered $status for $path" >&2; exit 1; }
  printf 'list\t%s\t%s\n' "$path" "$(mask "$TMP")" >> "$OUT"
done
echo "DELETE FROM wp_users WHERE ID BETWEEN 601 AND 607; DELETE FROM wp_usermeta WHERE umeta_id BETWEEN 601 AND 629;
  DELETE FROM wp_posts WHERE ID BETWEEN 601 AND 604;" | sql
# The error a page shows, or a REST answer, as hex.
shown() {
  php -r '
    $p = file_get_contents( $argv[1] );
    if ( "{" === substr( $p, 0, 1 ) ) {
      $j = json_decode( $p, true );
      echo bin2hex( isset( $j["code"] ) ? $p : "created" );
    } elseif ( preg_match( "#<div[^>]*(?:id=\"login_error\"|class=\"[^\"]*\\b(?:error|notice-error)\\b[^\"]*\")[^>]*>.*?</div>#s", $p, $m ) ) {
      echo bin2hex( $m[0] );
    }' "$1"
}
users() {
  echo "SELECT CONCAT( IFNULL( ( SELECT GROUP_CONCAT( CONCAT_WS( '|', user_login, user_email ) ORDER BY user_login SEPARATOR ';' ) FROM wp_users WHERE ID > 1 ), '' ),
    '/', IFNULL( ( SELECT GROUP_CONCAT( meta_value ORDER BY user_id ) FROM wp_usermeta WHERE meta_key = 'first_name' AND user_id IN ( 611, 612 ) ), '' ) );" | sql -N
}
# A case: its name, then curl's arguments after the URL's.
login() {
  local case="$1"; shift
  : > "$TMP"
  status=$(curl -s -D "$TMP.h" -o "$TMP" -w '%{http_code}' "$@")
  location=$(grep -i '^location:' "$TMP.h" | cut -d ' ' -f 2- | tr -d '\r' || true)
  printf 'login\t%s\t%s\t%s\t%s\t%s\n' "$case" "$status" "$location" "$(shown "$TMP")" "$(users)" >> "$OUT"
}
hooks illegal
as=(-b 'hyscribe_role=administrator')
rest_nonce=$(nonce wp_rest)
register() { login "$1" -b 'hyscribe_variant=register' --data-raw "user_login=$2&user_email=$3" "$BASE/wp-login.php?action=register"; }
add() {
  login "$1" "${as[@]}" --data-raw "action=createuser&_wpnonce_create-user=$(nonce create-user)&user_login=$2&email=$3&pass1=Pass+1&pass2=Pass+1&role=subscriber&createuser=Add+User" "$BASE/wp-admin/user-new.php"
}
rest() {
  login "$1" "${as[@]}" -H 'Content-Type: application/json' -H "X-WP-Nonce: $rest_nonce" \
    --data-raw "{\"username\":\"$2\",\"email\":\"$3\",\"password\":\"secret-pass\"}" "$BASE/?rest_route=/wp/v2/users"
}
edit() {
  login "$1" "${as[@]}" --data-raw "action=update&user_id=$2&_wpnonce=$(nonce "update-user_$2")&email=$3&nickname=$4&display_name=$4&first_name=Changed&role=subscriber&pass1=&pass2=" "$BASE/wp-admin/user-edit.php"
}
# The oracle's mu-plugin makes every request user 1's, so a visitor registers first.
"$DOCKER" exec "$NAME" rm -f "$MU/hyscribe-as-role.php"
register register-lower blocked blocked%40example.test
register register-upper BLOCKED upper%40example.test
register register-allowed reg-fine reg-fine%40example.test
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-as-role.php" < "$ROOT/reference/admin-menu/as-role.php"
add add-lower blocked add-blocked%40example.test
add add-upper BLOCKED add-upper%40example.test
add add-allowed add-fine add-fine%40example.test
rest rest-lower blocked rest-blocked@example.test
rest rest-upper BLOCKED rest-upper@example.test
rest rest-allowed rest-fine rest-fine@example.test
sql < "$HERE/users.sql"
edit edit-lower 611 blocked%40example.test blocked
echo "UPDATE wp_users SET user_login = 'BLOCKED' WHERE ID = 611;" | sql
edit edit-upper 611 blocked%40example.test BLOCKED
edit edit-allowed 612 edited%40example.test edited
wc -l "$OUT"
