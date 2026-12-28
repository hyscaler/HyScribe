#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records the PHP oracle's Customizer screen (customize.php) for each request
# of reference/customize/requests.list, in the variants of
# reference/customize/variants.php, as
# crates/hyscribe-http/tests/golden/customize.tsv:
#   variant<TAB>role<TAB>hex(query)<TAB>hex(referer)<TAB>status<TAB>page
# where page is the hex of a refusal's page, and the SHA-256 of the masked
# page of a 200 as "sha256:<hex>". The pages are kept in
# target/pages/customize/<n>.html, the test compares the parts of a
# differing one (the settings and each control's markup) when it finds the
# page there. customize-panes.tsv holds, for each variant's administrator page
# without arguments and that of a changeset over a theme's settings
# (<variant>:changeset), the SHA-256 of the pane's script and of the data its
# controls localize, which the tests of the other themes' variants compare.
# The variants c48icon, c48tt1med, c48tt1gone, c48tt1bgdef and c48tt1bgdoc have
# the attachments of media.sql (added for the request and deleted after, as
# the media library's data counts them); customize-attachments.json holds
# what the controls of c48tt1med show of them, which the tests of the other
# themes' variants answer wp_prepare_attachment_for_js() from.
# Masks: nonces as %nonce:<action>%, a changeset UUID PHP made as %uuid%, the server's date as %date%, its millisecond clock as 0 and
# the time of userSettings as %time%.
# The Widgets component is off in every variant (widgets-golden.sh records
# its panel), and no variant has menus (menus-golden.sh does). Run reference/themes/pin.sh twentytwentyone before
# php.sh up, which must answer as http://127.0.0.1:8081
# (HYSCRIBE_PHP_HOME) whatever its port; start from a fresh db.sh up and
# take both down after. Variants named as arguments are recorded alone, as
# those of Twenty Twenty-Five can be without the pinned theme.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
PORT="${HYSCRIBE_PHP_PORT:-8081}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
OUT="$ROOT/crates/hyscribe-http/tests/golden/customize.tsv"
PANES="$ROOT/crates/hyscribe-http/tests/golden/customize-panes.tsv"
PAGES="$ROOT/target/pages/customize"
MU=/var/www/html/wp-content/mu-plugins
DB="${HYSCRIBE_DB_CONTAINER:-hyscribe-default-install-db}"
sql() { "$DOCKER" exec -i "$DB" mariadb -uroot -preference-only wordpress "$@"; }
only=("$@")
TMP=$(mktemp)
NONCES=$(mktemp)
cleanup() {
  rm -rf "$TMP" "$NONCES" "${WAS:-}"
  "$DOCKER" exec "$NAME" rm -f "$MU/hyscribe-as-role.php" "$MU/hyscribe-own.php" "$MU/hyscribe-variants.php" "$MU/../hyscribe-own-registrations.php"
  media_remove
  css_remove
  cs_remove
  uploads_remove
  "$ROOT/reference/admin-look/look.sh" remove || true
}
trap cleanup EXIT
"$ROOT/reference/admin-look/look.sh" add
"$DOCKER" exec -i "$NAME" sh -c "mkdir -p $MU && cat > $MU/hyscribe-as-role.php" < "$ROOT/reference/admin-menu/as-role.php"
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-own.php" < "$ROOT/reference/themes/own-callbacks.php"
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-variants.php" < "$(dirname "$0")/variants.php"
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/../hyscribe-own-registrations.php" < "$(dirname "$0")/own-registrations.php"
media_add() { sed '/^-- cleanup$/,$d' "$ROOT/reference/customize/media.sql" | sql; }
media_remove() { sed -n '/^-- cleanup$/,$p' "$ROOT/reference/customize/media.sql" | sql; }
# A view that looks up the custom CSS post keeps its answer in the theme mods,
# so each of these rows starts from none.
css_mods() { echo "DELETE FROM wp_options WHERE option_name IN ('theme_mods_twentytwentyfive', 'theme_mods_twentytwentyone');" | sql; }
css_add() { css_mods; sed '/^-- cleanup$/,$d' "$ROOT/reference/customize/css.sql" | sql; }
css_remove() { css_mods; sed -n '/^-- cleanup$/,$p' "$ROOT/reference/customize/css.sql" | sql; }
uploads_add() { sed '/^-- cleanup$/,$d' "$ROOT/reference/customize/uploads.sql" | sql; }
uploads_remove() { sed -n '/^-- cleanup$/,$p' "$ROOT/reference/customize/uploads.sql" | sql; }
cs_add() { sed '/^-- cleanup$/,$d' "$ROOT/reference/customize/changesets.sql" | sql; }
cs_remove() { sed -n '/^-- cleanup$/,$p' "$ROOT/reference/customize/changesets.sql" | sql; }
media_page=0
upload_page=0
types_page=0
attachment_actions=$(for id in 901 902 903 904 905; do printf 'update-post_%s delete-post_%s image_editor-%s ' "$id" "$id" "$id"; done)
actions="$attachment_actions save-customize_twentytwentyfive preview-customize_twentytwentyfive save-customize_twentytwentyone preview-customize_twentytwentyone switch_themes customize_dismiss_autosave_or_lock customize_override_changeset_lock trash_customize_changeset heartbeat-nonce header-add header-remove wp_rest media-form media-send-to-editor set-attachment-thumbnail background-add screen-options-nonce customize-menus"
# shellcheck disable=SC2086
"$DOCKER" exec "$NAME" php -r 'require "/var/www/html/wp-load.php"; wp_set_current_user( 1 ); foreach ( array_slice( $argv, 1 ) as $action ) { echo wp_create_nonce( $action ), "\t", $action, "\n"; }' \
  $actions > "$NONCES"
mkdir -p "$PAGES"
rm -f "$PAGES"/*.html
# With variants named, the rows of the others stay as they were recorded.
WAS=$(mktemp -d)
cp "$OUT" "$PANES" "$WAS/"
kept() { [ "${#only[@]}" -gt 0 ] && ! printf '%s\n' "${only[@]}" | grep -qx "$1"; }
: > "$OUT"
: > "$PANES"
n=0
while IFS=$'\t' read -r variant role query referer; do
  case "$variant" in '#'*|'') continue ;; esac
  n=$((n + 1))
  pane=$variant
  case "$variant${query:-}" in *'?'*|c48cs) pane= ;; esac
  # A changeset's page is that of a theme's registrations, named for both.
  case "$variant${query:-}" in c48own*changeset_uuid=*) pane=$variant:changeset ;; esac
  asked="$variant	$role	$(printf '%s' "${query:-}" | xxd -p | tr -d '\n')	$(printf '%s' "${referer:-}" | xxd -p | tr -d '\n')	"
  if kept "$variant"; then
    grep -F "$asked" "$WAS/customize.tsv" >> "$OUT"
    [ -z "$pane" ] || [ "$role" != administrator ] || grep "^$pane	" "$WAS/customize-panes.tsv" >> "$PANES"
    continue
  fi
  # Only the stored media variants have the attachments: the media library's data counts them.
  case "$variant" in c48icon|c48tt1med|c48tt1gone|c48tt1bgdef|c48tt1bgdoc) media_add ;; esac
  [ "$variant" != c48own3 ] || types_page=$n
  [ "$variant" != c48tt1med ] || media_page=$n
  [ "$variant" != c48tt1upcur ] || upload_page=$n
  case "$variant${query:-}" in c48cs|c48cs'?'*|c48own*changeset_uuid=*) cs_add ;; esac
  case "$variant" in c48tt1up*) uploads_add ;; esac
  case "$variant" in c48css) css_mods ;; c48css*|c48tt1css) css_add ;; esac
  cookies="hyscribe_role=$role; hyscribe_variant=$variant"
  case "$variant" in *css*) cookies="$cookies; hyscribe_unfiltered_html=1" ;; esac
  args=()
  [ -z "${referer:-}" ] || args=(-e "$referer")
  status=$(curl -s -o "$TMP" -w '%{http_code}' --connect-to "127.0.0.1:8081:127.0.0.1:$PORT" "${args[@]}" \
    -b "$cookies" "http://127.0.0.1:8081/wp-admin/customize.php${query:-}")
  page=$(php "$(dirname "$0")/mask.php" "$TMP" "$NONCES" "${query:-}" "$status" "$PAGES/$n.html")
  printf '%s%s\t%s\n' "$asked" "$status" "$page" >> "$OUT"
  if [ "$status" = 200 ] && [ -n "$pane" ] && [ "$role" = administrator ]; then
    printf '%s\t%s\n' "$pane" "$(php "$(dirname "$0")/pane.php" "$PAGES/$n.html")" >> "$PANES"
  fi
  case "$variant" in c48icon|c48tt1med|c48tt1gone|c48tt1bgdef|c48tt1bgdoc) media_remove ;; esac
  case "$variant" in c48css*|c48tt1css) css_remove ;; esac
  case "$variant${query:-}" in c48cs|c48cs'?'*|c48own*changeset_uuid=*) cs_remove ;; esac
  case "$variant" in c48tt1up*) uploads_remove ;; esac
done < "$(dirname "$0")/requests.list"
# The templates of the types a theme registers, as the c48own3 page has them.
[ "$types_page" = 0 ] || php -r '
	preg_match_all( "~\t\t<script type=\"text/html\" id=\"tmpl-customize-(?:panel|section|control)-own-.*?</script>\n~s", file_get_contents( $argv[1] ), $found );
	echo implode( $found[0] );
' "$PAGES/$types_page.html" > "$ROOT/crates/hyscribe-admin/tests/golden/customize-types.html"
# The attachments of the stored media variant's page, as its controls hold them.
[ "${#only[@]}" -eq 0 ] || exit 0
ATT="$ROOT/crates/hyscribe-http/tests/golden/customize-attachments.json"
php "$(dirname "$0")/attachments.php" "$PAGES/$media_page.html" "$PAGES/$upload_page.html" > "$ATT"
wc -l "$OUT" "$PANES" "$ATT"
