#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records what the Customizer's screen shows of the widgets of a classic
# theme with the classic widgets editor, as
# crates/hyscribe-http/tests/golden/customize-widgets.tsv in the lines of
# reference/customize/widgets.php: over the widgets of
# reference/customize-preview/widgets.sql (case `stored`), then with the
# changeset of reference/customize/widgets.sql opened (case `changeset`), then
# with the widget of the plugin the test extension stands in for
# (reference/plugins/hyscribe-test) in the sidebar as
# reference/customize/widgets-own.sql places it (case `own`).
# The active theme is reference/writes/themes/hyscribe-theme with the setup of
# reference/widgets/saves.php. Needs reference/default-install/php.sh up,
# answering as http://127.0.0.1:8081 (HYSCRIBE_PHP_HOME) whatever its port,
# over a fresh db.sh up; reset the database after.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
DB="${HYSCRIBE_DB_CONTAINER:-hyscribe-default-install-db}"
PORT="${HYSCRIBE_PHP_PORT:-8081}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
OUT="$ROOT/crates/hyscribe-http/tests/golden/customize-widgets.tsv"
PAGES="$ROOT/target/pages/customize-widgets"
MU=/var/www/html/wp-content/mu-plugins
THEMES=/var/www/html/wp-content/themes
sql() { "$DOCKER" exec -i "$DB" mariadb -uroot -preference-only wordpress; }
cleanup() {
  "$DOCKER" exec "$NAME" rm -rf "$MU/hyscribe-as-role.php" "$MU/hyscribe-saves.php" "$MU/hyscribe-test.php" "$THEMES/hyscribe-theme"
  "$ROOT/reference/admin-look/look.sh" remove || true
}
trap cleanup EXIT
"$ROOT/reference/admin-look/look.sh" add
tar -C "$ROOT/reference/writes/themes" -cf - hyscribe-theme | "$DOCKER" exec -i "$NAME" tar -C "$THEMES" -xf -
echo "UPDATE wp_options SET option_value = 'hyscribe-theme' WHERE option_name IN ('template', 'stylesheet');" | sql
sql < "$ROOT/reference/customize-preview/widgets.sql"
"$DOCKER" exec -i "$NAME" sh -c "mkdir -p $MU && cat > $MU/hyscribe-as-role.php" < "$ROOT/reference/admin-menu/as-role.php"
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-saves.php" < "$ROOT/reference/widgets/saves.php"
mkdir -p "$PAGES"
: > "$OUT"
record() {
  curl -s -g -o "$PAGES/$1.html" --connect-to "127.0.0.1:8081:127.0.0.1:$PORT" \
    -b 'hyscribe_role=administrator' "http://127.0.0.1:8081/wp-admin/customize.php$2"
  php "$ROOT/reference/customize/widgets.php" "$1" "$PAGES/$1.html" >> "$OUT"
}
# A first view stores the previewed settings of the classes whose option was
# empty, so the next view starts from the options as they were.
echo "CREATE TABLE hs_options AS SELECT * FROM wp_options;" | sql
record stored ''
restored="DELETE FROM wp_options; INSERT INTO wp_options SELECT * FROM hs_options;"
echo "$restored" | sql
sql < "$ROOT/reference/customize/widgets.sql"
record changeset '?changeset_uuid=c0ffee00-0000-4000-8000-000000000301'
echo "$restored DROP TABLE hs_options; DELETE FROM wp_posts WHERE post_type = 'customize_changeset';" | sql
sql < "$ROOT/reference/customize/widgets-own.sql"
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-test.php" < "$ROOT/reference/plugins/hyscribe-test/hyscribe-test.php"
record own ''
wc -l "$OUT"
