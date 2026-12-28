#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records what WordPress's functions answer inside the hooks of a save, to
# the plugin the test extension stands in for (reference/plugins/hyscribe-test,
# `ext_inside`): the title or name `save_post` and `edited_term` read of what
# was just written, for each save of cases.list, one after another, into
# crates/hyscribe-http/tests/golden/save-reads.tsv:
#   path<TAB>status<TAB>what `ext_inside` holds after
# Start from a fresh db.sh up and php.sh up, and reset the database after.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
DB="${HYSCRIBE_DB_CONTAINER:-hyscribe-default-install-db}"
BASE="${HYSCRIBE_PHP_URL:-http://127.0.0.1:${HYSCRIBE_PHP_PORT:-8081}}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
OUT="$ROOT/crates/hyscribe-http/tests/golden/save-reads.tsv"
PLUGIN=/var/www/html/wp-content/plugins/hyscribe-test
MU=/var/www/html/wp-content/mu-plugins/hyscribe-save-nonce.php
TMP=$(mktemp -d)
sql() { "$DOCKER" exec -i "$DB" mariadb -uroot -preference-only -N --raw wordpress; }
cleanup() {
  rm -rf "$TMP"
  "$DOCKER" exec "$NAME" rm -rf "$PLUGIN" "$MU"
}
trap cleanup EXIT
"$DOCKER" exec "$NAME" mkdir -p "$PLUGIN" "$(dirname "$MU")"
echo '<?php add_action( "wp_ajax_save_nonce", function () { exit( wp_create_nonce( $_GET["for"] ) ); } );' |
  "$DOCKER" exec -i "$NAME" sh -c "cat > $MU"
"$DOCKER" exec -i "$NAME" sh -c "cat > $PLUGIN/hyscribe-test.php" < "$ROOT/reference/plugins/hyscribe-test/hyscribe-test.php"
printf "UPDATE wp_options SET option_value = 'a:1:{i:0;s:31:\"hyscribe-test/hyscribe-test.php\";}' WHERE option_name = 'active_plugins'; INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('ext_inside', 'on', 'auto');\n" | sql
curl -s -o /dev/null -c "$TMP/jar" -b 'wordpress_test_cookie=WP%20Cookie%20check' \
  -d log=admin -d pwd=reference-only-password -d testcookie=1 "$BASE/wp-login.php"
: > "$OUT"
while IFS=$'\t' read -r for path fields; do
  nonce=$(curl -s -b "$TMP/jar" "$BASE/wp-admin/admin-ajax.php?action=save_nonce&for=$for")
  status=$(curl -s -o /dev/null -w '%{http_code}' -b "$TMP/jar" -H "Host: 127.0.0.1:8081" -d "${fields/\%nonce\%/$nonce}" "$BASE$path")
  after=$(echo "SELECT option_value FROM wp_options WHERE option_name = 'ext_inside'" | sql)
  printf '%s\t%s\t%s\n' "$path" "$status" "$after" >> "$OUT"
done < <(grep -v '^#' "$ROOT/reference/save-reads/cases.list")
cat "$OUT"
