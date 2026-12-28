#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records the PHP oracle's Customizer (customize.php) as the administrator
# with the classic theme hs-widgets active, whose sidebars the block editor
# edits, as crates/hyscribe-http/tests/golden/customize-block-widgets.tsv: the
# lines of reference/customize/widgets.php, then
#   case<TAB>page<TAB>-<TAB>sha256:<hex of the page as reference/customize/mask.php masks it>
# over the widgets of a new install (case `installed`), over those of
# reference/customize-preview/widgets.sql (`stored`) and with the changeset of
# reference/customize/widgets.sql opened (`changeset`). The masked pages are
# kept in target/pages/customize-block-widgets. Run by
# reference/package-themes/golden.sh, which puts the theme in the container;
# the views write, so reset the database after.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
DB="${HYSCRIBE_DB_CONTAINER:-hyscribe-default-install-db}"
PORT="${HYSCRIBE_PHP_PORT:-8081}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
OUT="$ROOT/crates/hyscribe-http/tests/golden/customize-block-widgets.tsv"
PAGES="$ROOT/target/pages/customize-block-widgets"
MU=/var/www/html/wp-content/mu-plugins
TMP=$(mktemp -d)
sql() { "$DOCKER" exec -i "$DB" mariadb -uroot -preference-only wordpress; }
cleanup() {
  rm -rf "$TMP"
  "$DOCKER" exec "$NAME" rm -f "$MU/hyscribe-as-role.php" "$MU/hyscribe-salt.php"
  "$ROOT/reference/admin-look/look.sh" remove || true
}
trap cleanup EXIT
"$ROOT/reference/admin-look/look.sh" add
"$DOCKER" exec -i "$NAME" sh -c "mkdir -p $MU && cat > $MU/hyscribe-as-role.php" < "$ROOT/reference/admin-menu/as-role.php"
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-salt.php" < "$ROOT/reference/package-themes/salt.php"
# User 1's nonces, without a session as the requests have none.
"$DOCKER" exec "$NAME" php -r 'require "/var/www/html/wp-load.php"; wp_set_current_user( 1 ); foreach ( array_slice( $argv, 1 ) as $action ) { echo wp_create_nonce( $action ), "\t", $action, "\n"; }' \
  save-customize_hs-widgets preview-customize_hs-widgets switch_themes customize_dismiss_autosave_or_lock \
  customize_override_changeset_lock trash_customize_changeset heartbeat-nonce wp_rest media-form \
  media-send-to-editor set-attachment-thumbnail customize-menus update-widget internal-linking \
  screen-options-nonce > "$TMP/nonces"
mkdir -p "$PAGES"
: > "$OUT"
record() {
  curl -s -g -o "$TMP/page" --connect-to "127.0.0.1:8081:127.0.0.1:$PORT" \
    -b 'hyscribe_role=administrator; hyscribe_variant=pkwidgets' "http://127.0.0.1:8081/wp-admin/customize.php$2"
  php "$ROOT/reference/customize/widgets.php" "$1" "$TMP/page" >> "$OUT"
  printf '%s\tpage\t-\t%s\n' "$1" "$(php "$ROOT/reference/customize/mask.php" "$TMP/page" "$TMP/nonces" "$2" 200 "$PAGES/$1.html")" >> "$OUT"
}
# A view stores what it previews and what it looks up, so each starts from
# the options as they were.
echo "CREATE TABLE hs_options AS SELECT * FROM wp_options;" | sql
restore() { echo "DELETE FROM wp_options; INSERT INTO wp_options SELECT * FROM hs_options;" | sql; }
record installed ''
restore
sql < "$ROOT/reference/customize-preview/widgets.sql"
record stored ''
restore
sql < "$ROOT/reference/customize-preview/widgets.sql"
sql < "$ROOT/reference/customize/widgets.sql"
record changeset '?changeset_uuid=c0ffee00-0000-4000-8000-000000000301'
restore
echo "DROP TABLE hs_options; DELETE FROM wp_posts WHERE post_type = 'customize_changeset';" | sql
wc -l "$OUT"
