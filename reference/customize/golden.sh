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
# without arguments, the SHA-256 of the pane's script and of the data its
# controls localize, which the tests of the other themes' variants compare.
# Masks: nonces as %nonce:<action>%, a changeset UUID PHP made as %uuid%, the server's date as %date%, its millisecond clock as 0 and
# the time of userSettings as %time%.
# The Menus and Widgets panels are off in every variant (HyScribe does not
# serve them yet). Run reference/themes/pin.sh twentytwentyone before
# php.sh up, which must answer as http://127.0.0.1:8081
# (HYSCRIBE_PHP_HOME) whatever its port; start from a fresh db.sh up and
# take both down after.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
PORT="${HYSCRIBE_PHP_PORT:-8081}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
OUT="$ROOT/crates/hyscribe-http/tests/golden/customize.tsv"
PANES="$ROOT/crates/hyscribe-http/tests/golden/customize-panes.tsv"
PAGES="$ROOT/target/pages/customize"
MU=/var/www/html/wp-content/mu-plugins
TMP=$(mktemp)
NONCES=$(mktemp)
cleanup() {
  rm -f "$TMP" "$NONCES"
  "$DOCKER" exec "$NAME" rm -f "$MU/hyscribe-as-role.php" "$MU/hyscribe-own.php" "$MU/hyscribe-variants.php" "$MU/../hyscribe-own-registrations.php"
  "$ROOT/reference/admin-look/look.sh" remove || true
}
trap cleanup EXIT
"$ROOT/reference/admin-look/look.sh" add
"$DOCKER" exec -i "$NAME" sh -c "mkdir -p $MU && cat > $MU/hyscribe-as-role.php" < "$ROOT/reference/admin-menu/as-role.php"
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-own.php" < "$ROOT/reference/themes/own-callbacks.php"
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-variants.php" < "$(dirname "$0")/variants.php"
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/../hyscribe-own-registrations.php" < "$(dirname "$0")/own-registrations.php"
actions="save-customize_twentytwentyfive preview-customize_twentytwentyfive save-customize_twentytwentyone preview-customize_twentytwentyone switch_themes customize_dismiss_autosave_or_lock customize_override_changeset_lock trash_customize_changeset heartbeat-nonce header-add header-remove wp_rest media-form media-send-to-editor set-attachment-thumbnail background-add"
# shellcheck disable=SC2086
"$DOCKER" exec "$NAME" php -r 'require "/var/www/html/wp-load.php"; wp_set_current_user( 1 ); foreach ( array_slice( $argv, 1 ) as $action ) { echo wp_create_nonce( $action ), "\t", $action, "\n"; }' \
  $actions > "$NONCES"
mkdir -p "$PAGES"
rm -f "$PAGES"/*.html
: > "$OUT"
: > "$PANES"
n=0
while IFS=$'\t' read -r variant role query referer; do
  case "$variant" in '#'*|'') continue ;; esac
  n=$((n + 1))
  args=()
  [ -z "${referer:-}" ] || args=(-e "$referer")
  status=$(curl -s -o "$TMP" -w '%{http_code}' --connect-to "127.0.0.1:8081:127.0.0.1:$PORT" "${args[@]}" \
    -b "hyscribe_role=$role; hyscribe_variant=$variant" "http://127.0.0.1:8081/wp-admin/customize.php${query:-}")
  page=$(php "$(dirname "$0")/mask.php" "$TMP" "$NONCES" "${query:-}" "$status" "$PAGES/$n.html")
  printf '%s\t%s\t%s\t%s\t%s\t%s\n' "$variant" "$role" "$(printf '%s' "${query:-}" | xxd -p | tr -d '\n')" \
    "$(printf '%s' "${referer:-}" | xxd -p | tr -d '\n')" "$status" "$page" >> "$OUT"
  if [ "$status" = 200 ] && [ -z "${query:-}" ] && [ "$role" = administrator ]; then
    printf '%s\t%s\n' "$variant" "$(php "$(dirname "$0")/pane.php" "$PAGES/$n.html")" >> "$PANES"
  fi
done < "$(dirname "$0")/requests.list"
wc -l "$OUT" "$PANES"
