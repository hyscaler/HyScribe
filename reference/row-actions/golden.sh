#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records what PHP answers a plugin's own action in the admin
# (`admin_action_{$action}`), the row link of a duplicator the test extension
# stands in for (reference/plugins/hyscribe-test, ext_copy), for each line of
# cases.list, one after another, over reference/duplicate/content.sql, into
# crates/hyscribe-http/tests/golden/extension-row-actions.tsv:
#   jar<TAB>path<TAB>status<TAB>location<TAB>message<TAB>rows
# The message is what `wp_die()` prints, `blank` for an empty page, and the
# rows are what reference/duplicate/rows.sql reads. Start from a fresh
# db.sh up and php.sh up, and reset the database after.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
DB="${HYSCRIBE_DB_CONTAINER:-hyscribe-default-install-db}"
BASE="${HYSCRIBE_PHP_URL:-http://127.0.0.1:${HYSCRIBE_PHP_PORT:-8081}}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
HERE="$ROOT/reference/row-actions"
OUT="$ROOT/crates/hyscribe-http/tests/golden/extension-row-actions.tsv"
PLUGIN=/var/www/html/wp-content/plugins/hyscribe-test
MU=/var/www/html/wp-content/mu-plugins/hyscribe-row-nonce.php
TMP=$(mktemp -d)
sql() { "$DOCKER" exec -i "$DB" mariadb -uroot -preference-only -N --raw wordpress; }
cleanup() {
  rm -rf "$TMP"
  "$DOCKER" exec "$NAME" rm -rf "$PLUGIN" "$MU"
}
trap cleanup EXIT
"$DOCKER" exec "$NAME" mkdir -p "$PLUGIN" "$(dirname "$MU")"
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU" <<'PHP'
<?php
define( 'DISALLOW_UNFILTERED_HTML', true );
add_action( 'wp_ajax_row_nonce', function () { exit( wp_create_nonce( 'ext-copy_' . $_GET['post'] ) ); } );
PHP
"$DOCKER" exec -i "$NAME" sh -c "cat > $PLUGIN/hyscribe-test.php" < "$ROOT/reference/plugins/hyscribe-test/hyscribe-test.php"
printf "UPDATE wp_options SET option_value = 'a:1:{i:0;s:31:\"hyscribe-test/hyscribe-test.php\";}' WHERE option_name = 'active_plugins';\n" | sql
sql < "$ROOT/reference/rest/users.sql"
sql < "$ROOT/reference/duplicate/content.sql"
for who in administrator editor author contributor subscriber; do
  login=$who
  [ "$who" = administrator ] && login=admin
  curl -s -o /dev/null -c "$TMP/$who.jar" -b 'wordpress_test_cookie=WP%20Cookie%20check' \
    --data-urlencode "log=$login" --data-urlencode 'pwd=reference-only-password' -d 'testcookie=1' "$BASE/wp-login.php"
done
: > "$OUT"
while IFS=$'\t' read -r jar path; do
  args=(-s -H "Host: 127.0.0.1:8081")
  [ "$jar" = - ] || args+=(-b "$TMP/$jar.jar")
  asked="$path"
  if [[ "$path" == *%nonce%* ]]; then
    post=$(sed -E 's/.*[?&]post=([0-9]+).*/\1/' <<< "$path")
    nonce=$(curl "${args[@]}" "$BASE/wp-admin/admin-ajax.php?action=row_nonce&post=$post")
    asked="${path/\%nonce\%/$nonce}"
  fi
  curl "${args[@]}" -o "$TMP/body" -D "$TMP/headers" "$BASE/wp-admin/$asked"
  status=$(head -1 "$TMP/headers" | cut -d' ' -f2)
  location=$(tr -d '\r' < "$TMP/headers" | sed -n 's/^[Ll]ocation: //p')
  message=$(tr -d '\n' < "$TMP/body" | sed -n 's/.*<div class="wp-die-message">\(.*\)<\/div><\/body>.*/\1/p')
  [ -s "$TMP/body" ] || message=blank
  rows=$(sql < "$ROOT/reference/duplicate/rows.sql" | paste -sd'~' | sed 's/~/ ~ /g')
  printf '%s\t%s\t%s\t%s\t%s\t%s\n' "$jar" "$path" "$status" "$location" "$message" "$rows" >> "$OUT"
done < <(grep -v '^#' "$HERE/cases.list")
wc -l "$OUT"
