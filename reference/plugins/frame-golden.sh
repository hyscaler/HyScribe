#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records what the plugin the test extension stands in for changes around
# the PHP oracle's admin screens while its ext_hooks option is `frame`
# (SDK 0.10): menus at fractional positions, entries taken out of its own
# menu and of Settings, a stylesheet that needs one of core's, output on
# in_admin_header, and the block editor's settings with get_the_ID() in a
# filter of theirs, as crates/hyscribe-http/tests/golden/extension-frame.tsv:
#   path<TAB>role<TAB>status<TAB>hex(page)
# A screen that is not the extension's own keeps only the lines that show
# them: the menu, the header, the stylesheet's tag and the settings.
# Nonces are masked as %nonce:action%, as reference/plugins/golden.sh masks
# them. The options table is put back after; start from a fresh db.sh up and
# php.sh up, and reset the database after.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
DB="${HYSCRIBE_DB_CONTAINER:-hyscribe-default-install-db}"
BASE="${HYSCRIBE_PHP_URL:-http://127.0.0.1:${HYSCRIBE_PHP_PORT:-8081}}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
OUT="$ROOT/crates/hyscribe-http/tests/golden/extension-frame.tsv"
MU=/var/www/html/wp-content/mu-plugins
PLUGIN=/var/www/html/wp-content/plugins/hyscribe-test
TMP=$(mktemp -d)
sql() { "$DOCKER" exec -i "$DB" mariadb -uroot -preference-only wordpress; }
"$DOCKER" exec "$DB" mariadb-dump -uroot -preference-only wordpress wp_options > "$TMP/options.sql"
cleanup() {
  sql < "$TMP/options.sql"
  rm -rf "$TMP"
  "$DOCKER" exec "$NAME" rm -rf "$MU/hyscribe-as-role.php" "$MU/hyscribe-variants.php" "$PLUGIN"
  "$ROOT/reference/admin-look/look.sh" remove || true
}
trap cleanup EXIT
"$ROOT/reference/admin-look/look.sh" add
"$DOCKER" exec "$NAME" mkdir -p "$MU" "$PLUGIN"
"$DOCKER" exec -i "$NAME" sh -c "cat > $PLUGIN/hyscribe-test.php" < "$ROOT/reference/plugins/hyscribe-test/hyscribe-test.php"
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-as-role.php" < "$ROOT/reference/admin-menu/as-role.php"
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-variants.php" < "$ROOT/reference/plugins/variants.php"
sql <<'SQL'
UPDATE wp_options SET option_value = 'a:1:{i:0;s:31:"hyscribe-test/hyscribe-test.php";}' WHERE option_name = 'active_plugins';
INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('ext_hooks', 'frame', 'auto');
SQL
"$DOCKER" exec "$NAME" php -r 'require "/var/www/html/wp-load.php"; wp_set_current_user( 1 ); foreach ( array_slice( $argv, 1 ) as $action ) { echo wp_create_nonce( $action ), "\t", $action, "\n"; }' \
  log-out heartbeat-nonce wp_rest updates screen-options-nonce > "$TMP/nonces"
: > "$OUT"
while IFS=$'\t' read -r path role; do
  status=$(curl -s -H 'Host: 127.0.0.1:8081' -o "$TMP/page" -w '%{http_code}' -A 'Mozilla/5.0 (X11; Linux x86_64)' \
    -b "hyscribe_role=$role; hyscribe_variant=frame" "$BASE/wp-admin/$path")
  page=$(php -r '
    $p = file_get_contents( $argv[1] );
    foreach ( file( $argv[2], FILE_IGNORE_NEW_LINES ) as $line ) {
      list( $nonce, $action ) = explode( "\t", $line );
      $p = str_replace( $nonce, "%nonce:$action%", $p );
    }
    if ( 0 !== strpos( $argv[3], "admin.php" ) ) {
      preg_match_all( "~<ul id=\"adminmenu\">.*?</ul>\n</div>|<div id=\"ext-header\">.*?</div>|<link[^>]* id=.ext-admin-css.[^>]*>|\"extFrame\":\"[^\"]*\"|\"bodyPlaceholder\":\"[^\"]*\"~s", $p, $found );
      $p = implode( "\n", $found[0] );
    }
    echo bin2hex( $p );' "$TMP/page" "$TMP/nonces" "$path")
  printf '%s\t%s\t%s\t%s\n' "$path" "$role" "$status" "$page" >> "$OUT"
done <<'LIST'
admin.php?page=ext-frame	administrator
admin.php?page=ext-frame-tools	administrator
admin.php?page=ext-frame-two	administrator
admin.php?page=ext-frame-more	administrator
admin.php?page=ext-frame	editor
admin.php?page=ext-frame-tools	editor
index.php	administrator
index.php	editor
options-general.php	administrator
options-writing.php	administrator
options-writing.php	editor
post.php?post=1&action=edit	administrator
post.php?post=2&action=edit	editor
customize.php	administrator
LIST
wc -l "$OUT"
