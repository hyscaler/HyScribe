#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records the pieces of the PHP oracle's block widgets editor, widgets.php
# with the classic theme hs-widgets active, as
# crates/hyscribe-admin/tests/golden/block-widgets.tsv, one row each:
#   case<TAB>part<TAB>value
# with the parts of the site editor's page (reference/post-edit/editor-parts.php)
# or, for a page PHP refuses, `refused`: its status and page in hex. With
# RAW=<dir> each page is kept there. Run by reference/package-themes/golden.sh,
# which puts the theme in the container; the views write.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
BASE="${HYSCRIBE_PHP_URL:-http://127.0.0.1:8081}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
MU=/var/www/html/wp-content/mu-plugins
OUT="$ROOT/crates/hyscribe-admin/tests/golden/block-widgets.tsv"
TMP=$(mktemp -d)
cleanup() {
  rm -rf "$TMP"
  "$DOCKER" exec "$NAME" rm -f "$MU/hyscribe-as-role.php"
  "$ROOT/reference/admin-look/look.sh" remove || true
}
trap cleanup EXIT
"$ROOT/reference/admin-look/look.sh" add
"$DOCKER" exec -i "$NAME" sh -c "mkdir -p $MU && cat > $MU/hyscribe-as-role.php" < "$ROOT/reference/admin-menu/as-role.php"
# User 1's nonces, without a session as the requests have none.
"$DOCKER" exec "$NAME" php -r 'require "/var/www/html/wp-load.php"; wp_set_current_user( 1 ); foreach ( array_slice( $argv, 1 ) as $action ) { echo wp_create_nonce( $action ), "\t", $action, "\n"; }' \
  wp_rest heartbeat-nonce log-out media-form media-send-to-editor set-attachment-thumbnail \
  screen-options-nonce internal-linking install-plugin_classic-widgets > "$TMP/nonces"
: > "$OUT"
record() {
  local case=$1 role=$2 agent=$3 query=${4:-}
  status=$(curl -s -H "Host: ${HYSCRIBE_PHP_HOST:-127.0.0.1:8081}" -o "$TMP/page" -w '%{http_code}' -A "$agent" -b "hyscribe_role=$role; hyscribe_variant=pkwidgets" "$BASE/wp-admin/widgets.php$query")
  [ -z "${RAW:-}" ] || cp "$TMP/page" "$RAW/$case.html"
  if [ "$status" != 200 ]; then
    printf '%s\trefused\t%s\n' "$case" "$({ printf '%s\t' "$status"; cat "$TMP/page"; } | od -An -v -tx1 | tr -d ' \n')" >> "$OUT"
    return
  fi
  php "$ROOT/reference/post-edit/editor-parts.php" "$TMP/page" "$TMP/nonces" "$case" ${RAW:+"$RAW"} >> "$OUT"
}
DESKTOP='Mozilla/5.0 (X11; Linux x86_64)'
record widgets-administrator administrator "$DESKTOP"
record widgets-access administrator "$DESKTOP" '?widgets-access=on'
record widgets-chrome administrator 'Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0.0.0 Safari/537.36'
record widgets-editor editor "$DESKTOP"
record widgets-subscriber subscriber "$DESKTOP"
wc -l "$OUT"
