#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records where PHP fires the Customizer's enqueue hooks and what
# is_customize_preview() answers, with reference/customize/hooks.php in place
# of the test extension, as crates/hyscribe-http/tests/golden/customize-hooks.tsv:
#   name<TAB>status<TAB>report<TAB>script ids<TAB>style ids
# where report is how often each hook was fired and the answer, and the ids
# are those of the Customizer's and the extension's tags in the order printed.
# Needs reference/default-install/php.sh up with
# HYSCRIBE_PHP_HOME=http://127.0.0.1:8081 over a fresh db.sh up; a view
# writes, so reset the database after.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
BASE="${HYSCRIBE_PHP_BASE:-http://127.0.0.1:${HYSCRIBE_PHP_PORT:-8081}}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
OUT="$ROOT/crates/hyscribe-http/tests/golden/customize-hooks.tsv"
MU=/var/www/html/wp-content/mu-plugins
UUID=11111111-2222-4333-8444-555555555555
TMP=$(mktemp)
cleanup() {
  rm -f "$TMP"
  "$DOCKER" exec "$NAME" rm -f "$MU/hyscribe-as-role.php" "$MU/hyscribe-customize-hooks.php"
}
trap cleanup EXIT
"$DOCKER" exec "$NAME" mkdir -p "$MU"
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-as-role.php" < "$ROOT/reference/admin-menu/as-role.php"
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-customize-hooks.php" < "$ROOT/reference/customize/hooks.php"
ids() { grep -oP "<$1[^>]* id=[\"']\K[^\"']*(?=-$2[\"'])" "$TMP" | grep -E '^(hyscribe|customize)-' | paste -sd' ' || true; }
: > "$OUT"
record() {
  local name=$1 path=$2 status report
  status=$(curl -s -g -H 'Host: 127.0.0.1:8081' -b "hyscribe_role=administrator" -o "$TMP" -w '%{http_code}' "$BASE$path")
  report=$(grep -oP '<!--hs \K.*?(?=-->)' "$TMP" | head -1 || true)
  printf '%s\t%s\t%s\t%s\t%s\n' "$name" "$status" "$report" "$(ids script js)" "$(ids link css)" >> "$OUT"
}
record pane "/wp-admin/customize.php"
record preview "/?customize_changeset_uuid=$UUID"
record page "/"
record screen "/wp-admin/index.php"
