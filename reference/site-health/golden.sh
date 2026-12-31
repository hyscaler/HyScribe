#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records the PHP oracle's Site Health Info tab (site-health.php?tab=debug)
# and Status tab (site-health.php, and with an empty tab) for each role, on the site reference/site-health/variants.php describes,
# as crates/hyscribe-admin/tests/golden/site-health.tsv:
#   screen<TAB>role<TAB>hex(page)
# (a role after a variant, as tt4:administrator, is that variant: tt4 and tt3 are another embedded
# theme active, kid5 the fixture child of one (reference/themes/fixtures), and pkplain, pkjson and
# pkchild the themes of reference/package-themes, put in the container for the run,
# reference/admin-menu/as-role.php; lists and listsoff keep the lists of themes and plugins PHP
# makes, with reference/plugins/hyscribe-test active or not). A refusal is kept as 403<TAB>page. Masks as reference/profile/golden.sh.
# The update checks the tab runs write their transients: start from a fresh
# db.sh up, then php.sh up, and take both down after.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
BASE="${HYSCRIBE_PHP_URL:-http://127.0.0.1:8081}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
OUT="$ROOT/crates/hyscribe-admin/tests/golden/site-health.tsv"
MU=/var/www/html/wp-content/mu-plugins
THEMES=/var/www/html/wp-content/themes
PLUGIN=/var/www/html/wp-content/plugins/hyscribe-test
TMP=$(mktemp)
NONCES=$(mktemp)
cleanup() {
  rm -f "$TMP" "$TMP.403" "$NONCES"
  "$DOCKER" exec "$NAME" rm -rf "$THEMES/hs-plain" "$THEMES/hs-json" "$THEMES/hs-json-child" "$THEMES/hs-widgets" "$PLUGIN"
  "$DOCKER" exec "$NAME" rm -f "$MU/hyscribe-as-role.php" "$MU/hyscribe-variants.php"
  "$ROOT/reference/admin-look/look.sh" remove || true
}
trap cleanup EXIT
"$ROOT/reference/admin-look/look.sh" add
tar -C "$ROOT/reference/package-themes/themes" -cf - . | "$DOCKER" exec -i "$NAME" tar -C "$THEMES" --no-same-owner -xf -
"$DOCKER" exec -i "$NAME" sh -c "mkdir -p $MU && cat > $MU/hyscribe-as-role.php" < "$ROOT/reference/admin-menu/as-role.php"
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-variants.php" < "$ROOT/reference/site-health/variants.php"
actions="log-out heartbeat-nonce wp_rest health-check-site-status health-check-site-status-result"
# shellcheck disable=SC2086
"$DOCKER" exec "$NAME" php -r 'require "/var/www/html/wp-load.php"; wp_set_current_user( 1 ); foreach ( array_slice( $argv, 1 ) as $action ) { echo wp_create_nonce( $action ), "\t", $action, "\n"; }' \
  $actions > "$NONCES"
record() {
  : > "$TMP"
  variant=; [[ "$2" != *:* ]] || variant=${2%%:*}
  status=$(curl -s -H "Host: ${HYSCRIBE_PHP_HOST:-127.0.0.1:8081}" -o "$TMP" -w '%{http_code}' -b "hyscribe_role=${2#*:}; hyscribe_variant=$variant" "$BASE/wp-admin/$1")
  case "$status" in
    200) ;;
    403) { printf '403\t'; cat "$TMP"; } > "$TMP.403" && mv "$TMP.403" "$TMP" ;;
    *) echo "PHP answered $status for $1" >&2; exit 1 ;;
  esac
  page=$(php -r '
    $p = file_get_contents( $argv[1] );
    foreach ( file( $argv[2], FILE_IGNORE_NEW_LINES ) as $line ) {
      list( $nonce, $action ) = explode( "\t", $line );
      $p = str_replace( $nonce, "%nonce:$action%", $p );
    }
    $p = preg_replace( "/\"time\":\"[0-9]+\"/", "\"time\":\"%time%\"", $p );
    echo bin2hex( $p );' "$TMP" "$NONCES")
  printf '%s\t%s\t%s\n' "$1" "$2" "$page" >> "$OUT"
}
: > "$OUT"
for role in administrator editor; do
  record 'site-health.php?tab=debug' "$role"
  record 'site-health.php' "$role"
done
for variant in tt4 tt3 ip7; do
  record 'site-health.php?tab=debug' "$variant:administrator"
  record 'site-health.php' "$variant:administrator"
done
for variant in kid5 pkplain pkjson pkchild; do
  record 'site-health.php?tab=debug' "$variant:administrator"
done
# The lists of inactive themes and of plugins, last, as the plugin's folder is there from here on.
tar -C "$ROOT/reference/plugins" -cf - hyscribe-test | "$DOCKER" exec -i "$NAME" tar -C "$(dirname "$PLUGIN")" --no-same-owner -xf -
for variant in lists listsoff; do
  record 'site-health.php?tab=debug' "$variant:administrator"
done
# The Status tab as the Info tab links it, with an empty tab.
record 'site-health.php?tab' administrator
record 'site-health.php?tab=' administrator
wc -l "$OUT"
