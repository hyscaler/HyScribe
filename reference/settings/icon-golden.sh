#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records the PHP oracle's General Settings screen with a Site Icon set, for
# the administrator in the variants of reference/settings/icon-variants.php
# over reference/settings/icon.sql, which it adds and deletes after, as
# crates/hyscribe-admin/tests/golden/settings-icon.tsv:
#   variant<TAB>role<TAB>screen<TAB>hex(page)
# Masks as reference/settings/golden.sh. Start from a fresh db.sh up, then
# php.sh up, and take both down after.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
BASE="${HYSCRIBE_PHP_URL:-http://127.0.0.1:8081}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
OUT="$ROOT/crates/hyscribe-admin/tests/golden/settings-icon.tsv"
DB="${HYSCRIBE_DB_CONTAINER:-hyscribe-default-install-db}"
MU=/var/www/html/wp-content/mu-plugins
TMP=$(mktemp)
NONCES=$(mktemp)
sql() { "$DOCKER" exec -i "$DB" mariadb -uroot -preference-only wordpress; }
cleanup() {
  rm -f "$TMP" "$TMP.head" "$NONCES"
  echo "DELETE FROM wp_posts WHERE ID BETWEEN 961 AND 965; DELETE FROM wp_postmeta WHERE meta_id BETWEEN 961 AND 973;" | sql
  "$DOCKER" exec "$NAME" rm -f "$MU/hyscribe-as-role.php" "$MU/hyscribe-variants.php"
  "$ROOT/reference/admin-look/look.sh" remove || true
}
trap cleanup EXIT
"$ROOT/reference/admin-look/look.sh" add
"$DOCKER" exec -i "$NAME" sh -c "mkdir -p $MU && cat > $MU/hyscribe-as-role.php" < "$ROOT/reference/admin-menu/as-role.php"
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-variants.php" < "$ROOT/reference/settings/icon-variants.php"
# PHP's opcache revalidates a changed file only every few seconds: without this pause a
# run right after another golden script is answered by that script's variants.
sleep 6
actions="log-out heartbeat-nonce wp_rest reset-password-for-0 general-options writing-options reading-options dismiss-1-new_admin_email media-form media-send-to-editor set-attachment-thumbnail"
# shellcheck disable=SC2086
"$DOCKER" exec "$NAME" php -r 'require "/var/www/html/wp-load.php"; wp_set_current_user( 1 ); foreach ( array_slice( $argv, 1 ) as $action ) { echo wp_create_nonce( $action ), "\t", $action, "\n"; }' \
  $actions > "$NONCES"
record() {
  : > "$TMP"
  status=$(curl -s -H "Host: 127.0.0.1:8081" -o "$TMP" -D "$TMP.head" -w '%{http_code}' -A "${4:-curl}" -b "hyscribe_role=$2; hyscribe_variant=$1" \
    "$BASE/wp-admin/options-$3.php${5:-}")
  case "$status" in
    200) ;;
    403) { printf '403\t'; cat "$TMP"; } > "$TMP.403" && mv "$TMP.403" "$TMP" ;;
    *) echo "PHP answered $status for $3" >&2; exit 1 ;;
  esac
  page=$(php -r '
    $p = file_get_contents( $argv[1] );
    foreach ( file( $argv[2], FILE_IGNORE_NEW_LINES ) as $line ) {
      list( $nonce, $action ) = explode( "\t", $line );
      $p = str_replace( $nonce, "%nonce:$action%", $p );
    }
    $p = preg_replace( "/\"time\":\"[0-9]+\"/", "\"time\":\"%time%\"", $p );
    echo bin2hex( $p );' "$TMP" "$NONCES")
  printf '%s\t%s\t%s\t%s\n' "$1" "$2" "$3" "$page" >> "$OUT"
}
: > "$OUT"
sql < "$ROOT/reference/settings/icon.sql"
for variant in i1alt i1plain i1zero i1odd i1pdf i1gone i1noup; do
  record "$variant" administrator general
done
wc -l "$OUT"
