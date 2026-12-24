#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records the PHP oracle's screens of deleting plugins and themes where the
# administrator may (ADR 0024 amendment, EXTENSION_BROWSER_INSTALL) as
# crates/hyscribe-http/tests/golden/plugin-delete.tsv:
#   variant<TAB>request<TAB>role<TAB>status<TAB>hex(body)
# The x30del variant is the x30 site (reference/admin-menu/as-role.php) whose
# administrator may also delete plugins and themes. Only what reads is
# asked: the Plugins and Themes screens, the confirmation page of a plugin's
# deletion (it asks for no password in PHP), the notices of the arguments a
# deletion sends back, and the refusals. A request that would delete a theme
# carries a bad nonce or is an editor's, so nothing is removed. The plugin
# the test extension stands in for is the only one listed
# (reference/plugins/variants.php). Nonces are masked as %nonce:action%;
# requests name the host as 127.0.0.1:8081. Start from a fresh db.sh up and
# php.sh up, and take both down after.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
BASE="${HYSCRIBE_PHP_URL:-http://127.0.0.1:8081}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
HERE="$ROOT/reference/plugin-delete"
OUT="$ROOT/crates/hyscribe-http/tests/golden/plugin-delete.tsv"
MU=/var/www/html/wp-content/mu-plugins
PLUGINS=/var/www/html/wp-content/plugins
TMP=$(mktemp)
NONCES=$(mktemp)
cleanup() {
  rm -f "$TMP" "$NONCES"
  "$DOCKER" exec "$NAME" rm -rf "$MU/hyscribe-as-role.php" "$MU/hyscribe-variants.php" "$PLUGINS/hyscribe-test"
  "$ROOT/reference/admin-look/look.sh" remove || true
}
trap cleanup EXIT
"$ROOT/reference/admin-look/look.sh" add
"$DOCKER" exec "$NAME" mkdir -p "$MU" "$PLUGINS/hyscribe-test"
"$DOCKER" exec -i "$NAME" sh -c "cat > $PLUGINS/hyscribe-test/hyscribe-test.php" < "$ROOT/reference/plugins/hyscribe-test/hyscribe-test.php"
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-as-role.php" < "$ROOT/reference/admin-menu/as-role.php"
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-variants.php" < "$ROOT/reference/plugins/variants.php"
"$DOCKER" exec "$NAME" php -r 'require "/var/www/html/wp-load.php"; wp_set_current_user( 1 ); foreach ( array_slice( $argv, 1 ) as $action ) { echo wp_create_nonce( $action ), "\t", $action, "\n"; }' \
  bulk-plugins delete-theme_twentytwentyfive > "$NONCES"
nonce() { awk -F'\t' -v a="$1" '$2 == a { print $1 }' "$NONCES"; }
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
while IFS=$'\t' read -r variant request role; do
  url=$request
  while [[ $url =~ %nonce:([^%]*)% ]]; do url=${url//${BASH_REMATCH[0]}/$(nonce "${BASH_REMATCH[1]}")}; done
  : > "$TMP"
  status=$(curl -s -g -o "$TMP" -w '%{http_code}' -H 'Host: 127.0.0.1:8081' -b "hyscribe_role=$role; hyscribe_variant=$variant" "$BASE/wp-admin/$url")
  printf '%s\t%s\t%s\t%s\t%s\n' "$variant" "$request" "$role" "$status" "$(mask "$TMP")" >> "$OUT"
done < <(grep -v '^#' "$HERE/requests.list")
wc -l "$OUT"
