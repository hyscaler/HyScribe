#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records the script data core prints on a front end page that enqueues
# `wp-api-fetch`, `wp-api-request` and `wp-data` (the plugin the test
# extension stands in for, reference/plugins/hyscribe-test, does with
# ext_hooks at apifetch), as a visitor and as the administrator and the
# subscriber of reference/rest/users.sql (added and deleted after) logged in
# through wp-login.php, into crates/hyscribe-http/tests/golden/extension-script-data.tsv:
#   who<TAB>hex(path)<TAB>hex(tags)<TAB>hex(nonce)
# the tags being the page's script tags of those three packages, in order
# and one a line, the viewer's nonce read as %nonce%, and the nonce
# admin-ajax.php's rest-nonce action gives that viewer (the visitor's is the
# one in the tags). Start from a fresh db.sh up and php.sh up; the options are
# put back after.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
DB="${HYSCRIBE_DB_CONTAINER:-hyscribe-default-install-db}"
BASE="${HYSCRIBE_PHP_URL:-http://127.0.0.1:8081}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
OUT="$ROOT/crates/hyscribe-http/tests/golden/extension-script-data.tsv"
PLUGIN=/var/www/html/wp-content/plugins/hyscribe-test
TMP=$(mktemp -d)
OPTIONS="$TMP/options.sql"
sql() { "$DOCKER" exec -i "$DB" mariadb -uroot -preference-only wordpress "$@"; }
"$DOCKER" exec "$DB" mariadb-dump -uroot -preference-only wordpress wp_options > "$OPTIONS"
cleanup() {
  echo "DELETE FROM wp_users WHERE ID BETWEEN 701 AND 704; DELETE FROM wp_usermeta WHERE user_id BETWEEN 701 AND 704;" | sql
  sql < "$OPTIONS"
  rm -rf "$TMP"
  "$DOCKER" exec "$NAME" rm -rf "$PLUGIN"
}
trap cleanup EXIT
"$DOCKER" exec "$NAME" mkdir -p "$PLUGIN"
"$DOCKER" exec -i "$NAME" sh -c "cat > $PLUGIN/hyscribe-test.php" < "$ROOT/reference/plugins/hyscribe-test/hyscribe-test.php"
sql < "$ROOT/reference/rest/users.sql"
printf "UPDATE wp_options SET option_value = 'a:1:{i:0;s:31:\"hyscribe-test/hyscribe-test.php\";}' WHERE option_name = 'active_plugins';\n" | sql
printf "INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('ext_hooks', 'apifetch', 'auto');\n" | sql
: > "$OUT"
for who in visitor administrator subscriber; do
  : > "$TMP/jar"
  nonce=none
  if [ "$who" != visitor ]; then
    login=$who
    [ "$who" = administrator ] && login=admin
    curl -s -o /dev/null -c "$TMP/jar" -b 'wordpress_test_cookie=WP%20Cookie%20check' -H 'Host: 127.0.0.1:8081' \
      --data-urlencode "log=$login" --data-urlencode 'pwd=reference-only-password' -d 'testcookie=1' "$BASE/wp-login.php"
    nonce=$(curl -s -b "$TMP/jar" -H 'Host: 127.0.0.1:8081' "$BASE/wp-admin/admin-ajax.php?action=rest-nonce")
  fi
  for path in / '/?p=1'; do
    status=$(curl -g -s -o "$TMP/body" -w '%{http_code}' -H 'Host: 127.0.0.1:8081' -b "$TMP/jar" "$BASE$path")
    [ "$status" = 200 ] || { echo "PHP answered $status for $path" >&2; exit 1; }
    tags=$(php -r '$text = file_get_contents( $argv[1] );
      preg_match_all( "#<script id=\"(?:wp-api-fetch-js-after|wp-api-request-js-extra|wp-data-js-after|wp-api-fetch-js|wp-api-request-js|wp-data-js)\"[^>]*>.*?</script>#s", $text, $m );
      echo preg_replace( "#(createNonceMiddleware\( \"|\"nonce\":\")[0-9a-f]{10}#", "\$1%nonce%", implode( "\n", $m[0] ) );' "$TMP/body" | xxd -p | tr -d '\n')
    printf '%s\t%s\t%s\t%s\n' "$who" "$(printf '%s' "$path" | xxd -p | tr -d '\n')" "$tags" "$(printf '%s' "$nonce" | xxd -p | tr -d '\n')" >> "$OUT"
  done
done
wc -l "$OUT"
