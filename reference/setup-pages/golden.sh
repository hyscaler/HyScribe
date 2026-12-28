#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records the page a plugin's setup form makes on its own admin screen, by
# the plugin the test extension stands in for (reference/plugins/hyscribe-test
# with `ext_hooks` at `forms`), as the administrator logged in through
# wp-login.php posts it: with no shop page yet, again, after the page went to
# the trash, and with a nonce that expired, one after another, into
# crates/hyscribe-http/tests/golden/setup-pages.tsv:
#   case<TAB>status<TAB>Location or -<TAB>rows (rows.sql)
# Run php.sh up with HYSCRIBE_PHP_HOME=http://127.0.0.1:8081 over a fresh
# db.sh up, and reset the database after.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
DB="${HYSCRIBE_DB_CONTAINER:-hyscribe-default-install-db}"
BASE="${HYSCRIBE_PHP_URL:-http://127.0.0.1:${HYSCRIBE_PHP_PORT:-8081}}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
HERE="$ROOT/reference/setup-pages"
OUT="$ROOT/crates/hyscribe-http/tests/golden/setup-pages.tsv"
PLUGIN=/var/www/html/wp-content/plugins/hyscribe-test
TMP=$(mktemp -d)
sql() { "$DOCKER" exec -i "$DB" mariadb -uroot -preference-only -N --raw wordpress; }
cleanup() {
  rm -rf "$TMP"
  "$DOCKER" exec "$NAME" rm -rf "$PLUGIN"
}
trap cleanup EXIT
"$DOCKER" exec "$NAME" mkdir -p "$PLUGIN"
"$DOCKER" exec -i "$NAME" sh -c "cat > $PLUGIN/hyscribe-test.php" < "$ROOT/reference/plugins/hyscribe-test/hyscribe-test.php"
sql <<'SQL'
UPDATE wp_options SET option_value = 'a:1:{i:0;s:31:"hyscribe-test/hyscribe-test.php";}' WHERE option_name = 'active_plugins';
INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('ext_hooks', 'forms', 'on');
SQL
request() { curl -s -H 'Host: 127.0.0.1:8081' -b "$TMP/jar" "$@"; }
curl -s -H 'Host: 127.0.0.1:8081' -o /dev/null -c "$TMP/jar" -b 'wordpress_test_cookie=WP%20Cookie%20check' \
  -d 'log=admin&pwd=reference-only-password&testcookie=1' "$BASE/wp-login.php"
PAGE="$BASE/wp-admin/admin.php?page=hyscribe-test-top"
: > "$OUT"
for case in missing again trashed expired; do
  [ "$case" != trashed ] || echo "UPDATE wp_posts SET post_status = 'trash', post_name = 'shop__trashed' WHERE post_name = 'shop'" | sql
  nonce=0123456789
  [ "$case" = expired ] || nonce=$(request "$PAGE" | grep -o 'enctype="multipart/form-data"><input type="hidden" name="_wpnonce" value="[0-9a-f]*' | grep -o '[0-9a-f]*$')
  status=$(request -o /dev/null -D "$TMP/headers" -w '%{http_code}' \
    --data-raw "ext_form=1&ext_pages=1&ext_note=n&_wpnonce=$nonce" "$PAGE")
  to=$(grep -i '^location:' "$TMP/headers" | tr -d '\r' | cut -d' ' -f2 || true)
  rows=$(sql < "$HERE/rows.sql" | paste -sd'~' | sed 's/~/ ~ /g')
  printf '%s\t%s\t%s\t%s\n' "$case" "$status" "${to:--}" "$rows" >> "$OUT"
done
wc -l "$OUT"
