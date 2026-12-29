#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records the menus the Customizer's preview shows, as PHP prints them, for
# each request of reference/customize-preview/menus.list over the menus of
# reference/writes/customize-menus.sql, each term's two IDs the same, as PHP
# looks a previewed menu's items up by its term ID, as
# crates/hyscribe-http/tests/golden/customize-preview-menus.tsv:
#   name<TAB>primary<TAB>footer<TAB>first
# where each is the markup of the menu at that location, and of the first
# menu with items, its newlines as ~ and without the attributes selective
# refresh finds it by.
# Needs reference/default-install/php.sh up over a fresh db.sh up; it adds
# its rows and logs in, so reset the database after.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
DB="${HYSCRIBE_DB_CONTAINER:-hyscribe-default-install-db}"
BASE="${HYSCRIBE_PHP_BASE:-http://127.0.0.1:${HYSCRIBE_PHP_PORT:-8081}}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
OUT="$ROOT/crates/hyscribe-http/tests/golden/customize-preview-menus.tsv"
MU=/var/www/html/wp-content/mu-plugins
TMP=$(mktemp -d)
cleanup() {
  rm -rf "$TMP"
  "$DOCKER" exec "$NAME" rm -f "$MU/hyscribe-customize-menus.php"
}
trap cleanup EXIT
"$DOCKER" exec "$NAME" mkdir -p "$MU"
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-customize-menus.php" < "$ROOT/reference/customize-preview/menus.php"
# PHP's first page view wrote the theme's options already.
{
  echo "DELETE FROM wp_options WHERE option_name = 'theme_mods_twentytwentyfive';"
  sed 's/theme_mods_hyscribe-theme/theme_mods_twentytwentyfive/; s/\b81\([12]\)\b/80\1/g' "$ROOT/reference/writes/customize-menus.sql"
} | "$DOCKER" exec -i "$DB" mariadb -uroot -preference-only wordpress
curl -s -o /dev/null -c "$TMP/jar" -b 'wordpress_test_cookie=WP%20Cookie%20check' \
  --data-urlencode 'log=admin' --data-urlencode 'pwd=reference-only-password' -d 'testcookie=1' "$BASE/wp-login.php"
nonce=$(curl -s -b "$TMP/jar" "$BASE/?hs_nonce=preview")
: > "$OUT"
while IFS=$'\t' read -r name customized; do
  case "$name" in '#'*|'') continue ;; esac
  menus=$(curl -s -g -b "$TMP/jar" "$BASE/?x=1&customize_changeset_uuid=11111111-2222-4333-8444-555555555555" \
    --data-urlencode "customized=$customized" --data-urlencode "nonce=$nonce" \
    | tr '\n' '~' | sed 's/<!--menu-->/\n&/g' | grep '^<!--menu-->' \
    | sed -E 's/^<!--menu-->(.*)<!--\/menu-->.*/\1/; s/ ( data-customize-partial-[a-z-]*="[^"]*")+//g; s/^$/-/')
  printf '%s\t%s\n' "$name" "$(paste -sd'\t' <<< "$menus")" >> "$OUT"
done < "$ROOT/reference/customize-preview/menus.list"
