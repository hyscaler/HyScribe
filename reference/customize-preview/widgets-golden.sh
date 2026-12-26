#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records the Customizer's preview of the widgets as PHP answers it, for each
# request of reference/customize-preview/widgets.list as the administrator
# over widgets.sql, as
# crates/hyscribe-http/tests/golden/customize-preview-widgets.tsv:
#   name<TAB>status<TAB>sidebar<TAB>values
# where sidebar is what dynamic_sidebar() prints of the sidebar widgets.php
# registers, newlines as ~, and values the widget settings the preview prints
# for the Customizer's frame, sorted and joined by a space.
# The active theme is reference/writes/themes/hyscribe-theme, as PHP gives a
# block theme no Widgets panel.
# Needs reference/default-install/php.sh up over a fresh db.sh up; it adds
# reference/rest/users.sql's users, logs in and changes the widgets, so reset
# the database after.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
DB="${HYSCRIBE_DB_CONTAINER:-hyscribe-default-install-db}"
BASE="${HYSCRIBE_PHP_BASE:-http://127.0.0.1:${HYSCRIBE_PHP_PORT:-8081}}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
OUT="${HYSCRIBE_GOLDEN_OUT:-$ROOT/crates/hyscribe-http/tests/golden/customize-preview-widgets.tsv}"
MU=/var/www/html/wp-content/mu-plugins
THEMES=/var/www/html/wp-content/themes
TMP=$(mktemp -d)
cleanup() {
  rm -rf "$TMP"
  "$DOCKER" exec "$NAME" rm -rf "$MU/hyscribe-customize-widgets.php" "$THEMES/hyscribe-theme"
}
trap cleanup EXIT
"$DOCKER" exec "$NAME" mkdir -p "$MU"
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-customize-widgets.php" < "$ROOT/reference/customize-preview/widgets.php"
tar -C "$ROOT/reference/writes/themes" -cf - hyscribe-theme | "$DOCKER" exec -i "$NAME" tar -C "$THEMES" -xf -
echo "UPDATE wp_options SET option_value = 'hyscribe-theme' WHERE option_name IN ('template', 'stylesheet');" |
  "$DOCKER" exec -i "$DB" mariadb -uroot -preference-only wordpress
cat "$ROOT/reference/rest/users.sql" "$ROOT/reference/customize-preview/widgets.sql" |
  "$DOCKER" exec -i "$DB" mariadb -uroot -preference-only wordpress
curl -s -o /dev/null "$BASE/"
curl -s -o /dev/null -c "$TMP/jar" -b 'wordpress_test_cookie=WP%20Cookie%20check' \
  --data-urlencode 'log=admin' --data-urlencode 'pwd=reference-only-password' -d 'testcookie=1' "$BASE/wp-login.php"
nonce=$(curl -s -b "$TMP/jar" "$BASE/?hs_nonce=preview")
: > "$OUT"
while IFS=$'\t' read -r name customized; do
  case "$name" in '#'*|'') continue ;; esac
  curl -s -g -D "$TMP/h" -o "$TMP/b" -b "$TMP/jar" \
    "$BASE/?x=1&customize_changeset_uuid=11111111-2222-4333-8444-555555555555" \
    --data-urlencode "customized=$customized" --data-urlencode "nonce=$nonce"
  status=$(head -1 "$TMP/h" | cut -d' ' -f2)
  sidebar=$(tr '\n\t' '~ ' < "$TMP/b" | grep -oP '<!--hs-sidebar-->\K.*(?=<!--/hs-sidebar-->)' || true)
  values=$(grep -oP 'v\["(widget_|sidebars_widgets).*(?=;$)' "$TMP/b" | sort | paste -sd' ' || true)
  printf '%s\t%s\t%s\t%s\n' "$name" "$status" "${sidebar:--}" "${values:--}" >> "$OUT"
done < "$ROOT/reference/customize-preview/widgets.list"
