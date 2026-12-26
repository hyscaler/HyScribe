#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records what the PHP oracle answers the saves of the classic Widgets screen
# in reference/widgets/saves.list, and the widgets' options they leave, as
# crates/hyscribe-http/tests/golden/widget-saves.tsv:
#   answer<TAB>case<TAB>status<TAB>Location<TAB>hex(body)
#   option<TAB>case<TAB>name<TAB>hex(value), for each option of the widgets
#     a case changed
#   settings<TAB>case<TAB>user-settings<TAB>Set-Cookie of wp-settings-1, for a
#     link of the accessibility mode
# Of a view's page, only what widgets-form.php prints of the widgets is kept,
# its nonces masked as %nonce:<action>%. The active theme is
# reference/writes/themes/hyscribe-theme with the setup of
# reference/widgets/saves.php; a case's state is that of
# reference/widgets/options.tsv, and the options table is put back after each
# case. Then the cases of reference/widgets/own.list with the widget of the
# plugin the test extension stands in for (reference/plugins/hyscribe-test, a
# must-use plugin for them), as widget-saves-own.tsv beside it. Then the
# update() cases of reference/widgets/update.list
# (update-golden.php), as crates/hyscribe-rest/tests/golden/widget-update.tsv.
# Start from a fresh db.sh up, then php.sh up with
# HYSCRIBE_PHP_HOME=http://127.0.0.1:8081, and take both down after.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
DB="${HYSCRIBE_DB_CONTAINER:-hyscribe-default-install-db}"
PORT="${HYSCRIBE_PHP_PORT:-8081}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
HERE="$ROOT/reference/widgets"
OUT="$ROOT/crates/hyscribe-http/tests/golden/widget-saves.tsv"
MU=/var/www/html/wp-content/mu-plugins
THEMES=/var/www/html/wp-content/themes
TMP=$(mktemp -d)
sql() { "$DOCKER" exec -i "$DB" mariadb -uroot -preference-only -N wordpress; }
"$DOCKER" exec "$DB" mariadb-dump -uroot -preference-only wordpress wp_options > "$TMP/fresh"
cleanup() {
  sql < "$TMP/fresh"
  rm -rf "$TMP"
  "$DOCKER" exec "$NAME" rm -rf "$MU/hyscribe-as-role.php" "$MU/hyscribe-saves.php" "$MU/hyscribe-test.php" "$THEMES/hyscribe-theme"
  "$ROOT/reference/admin-look/look.sh" remove || true
}
trap cleanup EXIT
"$DOCKER" exec -i -e CASES="$(cat "$HERE/update.list")" "$NAME" php /dev/stdin < "$HERE/update-golden.php" \
  > "$ROOT/crates/hyscribe-rest/tests/golden/widget-update.tsv"
"$ROOT/reference/admin-look/look.sh" add
tar -C "$ROOT/reference/writes/themes" -cf - hyscribe-theme | "$DOCKER" exec -i "$NAME" tar -C "$THEMES" -xf -
echo "UPDATE wp_options SET option_value = 'hyscribe-theme' WHERE option_name IN ('template', 'stylesheet');" | sql
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-as-role.php" < "$ROOT/reference/admin-menu/as-role.php"
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-saves.php" < "$HERE/saves.php"
"$DOCKER" exec "$DB" mariadb-dump -uroot -preference-only wordpress wp_options > "$TMP/options"
widgets() {
  echo "SELECT option_name, HEX(option_value) FROM wp_options WHERE option_name = 'sidebars_widgets' OR option_name LIKE 'widget\\_%' ORDER BY option_name;" | sql
}
nonce() {
  "$DOCKER" exec "$NAME" php -r 'require "/var/www/html/wp-load.php"; wp_set_current_user( 1 ); echo wp_create_nonce( $argv[1] );' "$1" < /dev/null
}
for action in save-sidebar-widgets remove-inactive-widgets widgets-access save-delete-widget-block-2 save-delete-widget-ext_widget-2 save-delete-widget-ext_widget-3; do
  printf '%s\t%s\n' "$(nonce "$action")" "$action" >> "$TMP/nonces"
done
record() {
  : > "$OUT"
  while IFS=$'\t' read -r case state role target body action field; do
    case "$case" in '#'*) continue ;; esac
    sql < "$TMP/options"
    if [ "$state" != - ]; then
      grep -P "^$state\t" "$HERE/options.tsv" | while IFS=$'\t' read -r _ name value; do
        echo "DELETE FROM wp_options WHERE option_name = '$name'; INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('$name', UNHEX('$value'), 'on');"
      done | sql
    fi
    widgets > "$TMP/before"
    args=(-g -s -A curl -o "$TMP/body" -D "$TMP/head" -w '%{http_code}' --connect-to "127.0.0.1:8081:127.0.0.1:$PORT" -b "hyscribe_role=$role")
    sent=$target
    if [ "$body" != - ]; then args+=(--data-raw "$body&$field=$(nonce "$action")")
    elif [ "$action" != - ]; then
      sent="$target&$field=$(nonce "$action")"
      echo "DELETE FROM wp_usermeta WHERE meta_key LIKE 'wp_user-settings%';" | sql
    fi
    status=$(curl "${args[@]}" "http://127.0.0.1:8081/wp-admin/$sent" < /dev/null)
    location=$(grep -i '^location:' "$TMP/head" | cut -d' ' -f2- | tr -d '\r' || true)
    page=$(php -r '
      $p = file_get_contents( $argv[1] );
      if ( $argv[3] && str_contains( $p, "<div class=\"wrap\">" ) ) {
        $from = strpos( $p, "<div class=\"wrap\">" );
        $p    = substr( $p, $from, strpos( $p, "<div class=\"clear\"></div></div><!-- wpbody-content -->" ) - $from );
      }
      foreach ( file( $argv[2], FILE_IGNORE_NEW_LINES ) as $line ) {
        list( $nonce, $action ) = explode( "\t", $line );
        $p = str_replace( $nonce, "%nonce:$action%", $p );
      }
      echo bin2hex( $p );' "$TMP/body" "$TMP/nonces" "$([ "$body" = - ] && echo 1 || echo '')")
    printf 'answer\t%s\t%s\t%s\t%s\n' "$case" "$status" "$location" "$page" >> "$OUT"
    if [ "$body" = - ] && [ "$action" != - ]; then
      printf 'settings\t%s\t%s\t%s\n' "$case" \
        "$(echo "SELECT meta_value FROM wp_usermeta WHERE user_id = 1 AND meta_key = 'wp_user-settings';" | sql)" \
        "$(grep -i '^set-cookie: wp-settings-1=' "$TMP/head" | cut -d' ' -f2 | tr -d ';\r' || true)" >> "$OUT"
    fi
    widgets > "$TMP/after"
    comm -13 "$TMP/before" "$TMP/after" | while IFS=$'\t' read -r name value; do
      printf 'option\t%s\t%s\t%s\n' "$case" "$name" "$value" >> "$OUT"
    done
  done < "$HERE/$1.list"
  wc -l "$OUT"
}
record saves
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-test.php" < "$ROOT/reference/plugins/hyscribe-test/hyscribe-test.php"
OUT="${OUT%.tsv}-own.tsv"
record own
