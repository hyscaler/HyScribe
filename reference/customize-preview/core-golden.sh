#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records the Customizer's preview of core's own settings as PHP answers it,
# for each request of reference/customize-preview/core.list as the
# administrator, as crates/hyscribe-http/tests/golden/customize-preview-core.tsv:
#   name<TAB>status<TAB>probe<TAB>css
# where probe is what the page shows of the settings: the site title of its
# feed link, the values of blogname, blogdescription, show_on_front,
# page_on_front and page_for_posts the preview prints for the Customizer's
# frame, and the body classes home, blog, error404 and page-id-N that tell
# what the query chose; and css the Additional CSS between its milestone
# comments in the global styles, newlines as ~ (- for none).
# Needs reference/default-install/php.sh up over a fresh db.sh up; it adds
# reference/rest/users.sql's users and logs in, which writes sessions, so
# reset the database after.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
DB="${HYSCRIBE_DB_CONTAINER:-hyscribe-default-install-db}"
BASE="${HYSCRIBE_PHP_BASE:-http://127.0.0.1:${HYSCRIBE_PHP_PORT:-8081}}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
OUT="${HYSCRIBE_GOLDEN_OUT:-$ROOT/crates/hyscribe-http/tests/golden/customize-preview-core.tsv}"
MU=/var/www/html/wp-content/mu-plugins
TMP=$(mktemp -d)
cleanup() {
  rm -rf "$TMP"
  "$DOCKER" exec "$NAME" rm -f "$MU/hyscribe-customize-core.php"
}
trap cleanup EXIT
"$DOCKER" exec "$NAME" mkdir -p "$MU"
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-customize-core.php" < "$ROOT/reference/customize-preview/core.php"
"$DOCKER" exec "$DB" mariadb -uroot -preference-only wordpress -e "DELETE FROM wp_posts WHERE post_type = 'wp_navigation'"
"$DOCKER" exec -i "$DB" mariadb -uroot -preference-only wordpress < "$ROOT/reference/rest/users.sql"
curl -s -o /dev/null "$BASE/"
curl -s -o /dev/null -c "$TMP/jar" -b 'wordpress_test_cookie=WP%20Cookie%20check' \
  --data-urlencode 'log=admin' --data-urlencode 'pwd=reference-only-password' -d 'testcookie=1' "$BASE/wp-login.php"
nonce=$(curl -s -b "$TMP/jar" "$BASE/?hs_nonce=preview")
: > "$OUT"
while IFS=$'\t' read -r name query customized; do
  case "$name" in '#'*|'') continue ;; esac
  curl -s -g -D "$TMP/h" -o "$TMP/b" -b "$TMP/jar" \
    "$BASE/?$query&customize_changeset_uuid=11111111-2222-4333-8444-555555555555" \
    --data-urlencode "customized=$customized" --data-urlencode "nonce=$nonce"
  status=$(head -1 "$TMP/h" | cut -d' ' -f2)
  probe="title=$(grep -oP '<link rel="alternate" type="application/rss\+xml" title="\K[^"]*?(?= &raquo; Feed")' "$TMP/b" | head -1 || true)"
  for key in blogname blogdescription show_on_front page_on_front page_for_posts; do
    probe+="|$key=$(grep -oP "v\\[\"$key\"\\] = \\K[^;]*" "$TMP/b" | head -1 || true)"
  done
  probe+="|class=$(grep -oP '<body class="\K[^"]*' "$TMP/b" | head -1 | tr ' ' '\n' | grep -xE 'home|blog|error404|page-id-[0-9]+' | paste -sd' ' || true)"
  css=$(tr '\n' '~' < "$TMP/b" | grep -oP '/\*BEGIN_CUSTOMIZER_CUSTOM_CSS\*/.*?/\*END_CUSTOMIZER_CUSTOM_CSS\*/' | head -1 || true)
  printf '%s\t%s\t%s\t%s\n' "$name" "$status" "${probe:--}" "${css:--}" >> "$OUT"
done < "$ROOT/reference/customize-preview/core.list"
