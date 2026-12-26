#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records the PHP oracle's Widgets screen (widgets.php) for each role and in
# the w84 variants of reference/widgets/variants.php, with the options of
# reference/widgets/options.tsv, as crates/hyscribe-admin/tests/golden/widgets.tsv:
#   page<TAB>variant<TAB>query<TAB>role<TAB>status<TAB>hex(page)
# then, for each variant as the administrator, whether the screen wrote the
# widgets' options and which editor it showed:
#   writes<TAB>variant<TAB>0|1
#   editor<TAB>variant<TAB>block|classic|none
# Nonces are masked as %nonce:<action>%. w84rich is w84all seen from a
# browser with rich editing, w84access w84tt1 in accessibility mode. The default variant has Twenty Twenty-Five
# active, the others Twenty Twenty-One: run
# reference/themes/pin.sh twentytwentyone before php.sh up. The options table
# is put back after each view, since some states write; start from a fresh
# db.sh up, then php.sh up, and take both down after.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
DB="${HYSCRIBE_DB_CONTAINER:-hyscribe-default-install-db}"
PORT="${HYSCRIBE_PHP_PORT:-8081}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
OUT="$ROOT/crates/hyscribe-admin/tests/golden/widgets.tsv"
MU=/var/www/html/wp-content/mu-plugins
TMP=$(mktemp)
NONCES=$(mktemp)
OPTIONS=$(mktemp)
sql() { "$DOCKER" exec -i "$DB" mariadb -uroot -preference-only wordpress; }
"$DOCKER" exec "$DB" mariadb-dump -uroot -preference-only wordpress wp_options > "$OPTIONS"
cleanup() {
  sql < "$OPTIONS"
  rm -f "$TMP" "$NONCES" "$OPTIONS"
  "$DOCKER" exec "$NAME" rm -f "$MU/hyscribe-as-role.php" "$MU/hyscribe-variants.php" "$MU/hyscribe-widgets-options.tsv"
  "$ROOT/reference/admin-look/look.sh" remove || true
}
trap cleanup EXIT
"$ROOT/reference/admin-look/look.sh" add
"$DOCKER" exec -i "$NAME" sh -c "mkdir -p $MU && cat > $MU/hyscribe-as-role.php" < "$ROOT/reference/admin-menu/as-role.php"
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-widgets-options.tsv" < "$ROOT/reference/widgets/options.tsv"
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-variants.php" < "$ROOT/reference/widgets/variants.php"
actions="log-out heartbeat-nonce wp_rest widgets-access save-sidebar-widgets remove-inactive-widgets internal-linking media-form media-send-to-editor set-attachment-thumbnail"
for id in block-2 block-5 block-7 archives-1 archives-2 rss-2 text-2 text-3 block-3 block-6; do
  actions="$actions save-delete-widget-$id"
done
# shellcheck disable=SC2086
"$DOCKER" exec "$NAME" php -r 'require "/var/www/html/wp-load.php"; wp_set_current_user( 1 ); foreach ( array_slice( $argv, 1 ) as $action ) { echo wp_create_nonce( $action ), "\t", $action, "\n"; }' \
  $actions > "$NONCES"
# The widgets' options, to tell whether a view wrote them.
widgets() {
  echo "SELECT option_name, option_value FROM wp_options WHERE option_name = 'sidebars_widgets' OR option_name LIKE 'widget\\_%' ORDER BY option_name;" | sql | md5sum
}
CHROME='Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0.0.0 Safari/537.36'
record() {
  : > "$TMP"
  agent=curl
  # A query's %nonce:<action>% is sent as the nonce.
  query=$2
  [[ $query != *%nonce:widgets-access%* ]] || query=${query/"%nonce:widgets-access%"/$(grep -P '\twidgets-access$' "$NONCES" | cut -f1)}
  [ "$1" = w84rich ] && agent=$CHROME
  # The site's own address in the Host header, whichever port PHP listens on.
  status=$(curl -s -o "$TMP" -w '%{http_code}' -A "$agent" --connect-to "127.0.0.1:8081:127.0.0.1:$PORT" \
    -b "hyscribe_role=$3; hyscribe_variant=$1" "http://127.0.0.1:8081/wp-admin/widgets.php$query")
  page=$(php -r '
    $p = file_get_contents( $argv[1] );
    foreach ( file( $argv[2], FILE_IGNORE_NEW_LINES ) as $line ) {
      list( $nonce, $action ) = explode( "\t", $line );
      $p = str_replace( $nonce, "%nonce:$action%", $p );
    }
    $p = preg_replace( "/\"time\":\"[0-9]+\"/", "\"time\":\"%time%\"", $p );
    echo bin2hex( $p );' "$TMP" "$NONCES")
  printf 'page\t%s\t%s\t%s\t%s\t%s\n' "$1" "$2" "$3" "$status" "$page" >> "$OUT"
}
: > "$OUT"
for role in administrator editor author contributor subscriber; do
  record default '' "$role"
  record w84tt1 '' "$role"
done
for query in '?message=0' '?error=0' '?error=1' '?message=1' '?editwidget=' \
  '?editwidget=block-2&sidebar=sidebar-1&key=0' '?editwidget=block-5&sidebar=sidebar-2&key=1' \
  '?editwidget=archives-1&addnew=1&num=2&base=archives' '?editwidget=block-2&addnew=1&num=7&base=block' \
  '?editwidget=archives-1&addnew=1' '?editwidget=block-6&key=x'; do
  record w84tt1 "$query" administrator
done
for query in '' '?editwidget=rss-2&sidebar=sidebar-1&key=13' '?editwidget=text-3&sidebar=sidebar-1&key=17' \
  '?editwidget=block-7&sidebar=wp_inactive_widgets&key=7'; do
  record w84all "$query" administrator
done
record w84rich '' administrator
record w84rich '?editwidget=text-2&sidebar=sidebar-1&key=16' administrator
for query in '' '?editwidget=block-3&sidebar=w84-a&key=0' '?editwidget=block-5&sidebar=orphaned_widgets_1&key=0'; do
  record w84three "$query" administrator
done
# The accessibility mode: as the user's settings keep it, then as its links ask.
for query in '' '?editwidget=block-2&sidebar=sidebar-1&key=0' '?widgets-access=off&_wpnonce=%nonce:widgets-access%'; do
  record w84access "$query" administrator
done
for query in '?widgets-access=on&_wpnonce=%nonce:widgets-access%' \
  '?editwidget=block-2&sidebar=sidebar-1&key=0&widgets-access=on&_wpnonce=%nonce:widgets-access%'; do
  record w84tt1 "$query" administrator
  echo "DELETE FROM wp_usermeta WHERE meta_key LIKE 'wp_user-settings%';" | sql
done
echo "DELETE FROM wp_usermeta WHERE meta_key LIKE 'wp_user-settings%';" | sql
for variant in default w84tt1 w84all w84three w84block w84empty w84new; do
  before=$(widgets)
  record "$variant" '' administrator
  after=$(widgets)
  sed -i '$d' "$OUT"
  printf 'writes\t%s\t%s\n' "$variant" "$([ "$before" = "$after" ] && echo 0 || echo 1)" >> "$OUT"
  if [ "$status" != 200 ]; then editor=none
  elif grep -q 'blocks-widgets-container' "$TMP"; then editor=block
  else editor=classic; fi
  printf 'editor\t%s\t%s\n' "$variant" "$editor" >> "$OUT"
  sql < "$OPTIONS"
done
wc -l "$OUT"
