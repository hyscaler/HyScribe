#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records the PHP oracle's links to the Customizer (the Appearance menu with
# its commands, and the toolbar's Customize node) in the variants of
# reference/customize-links/variants.php, for the administrator, an editor
# and a visitor, as crates/hyscribe-admin/tests/golden/customize-links.tsv:
#   variant<TAB>role<TAB>path<TAB>hex(menu)<TAB>hex(commands)<TAB>hex(node)
# Run reference/themes/pin.sh twentytwentyone before php.sh up, which must
# answer as http://127.0.0.1:8081 (HYSCRIBE_PHP_HOME) whatever its port; start
# from a fresh db.sh up and take both down after.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
PORT="${HYSCRIBE_PHP_PORT:-8081}"
HERE="$(cd "$(dirname "$0")" && pwd)"
ROOT="$(cd "$HERE/../.." && pwd)"
OUT="$ROOT/crates/hyscribe-admin/tests/golden/customize-links.tsv"
MU=/var/www/html/wp-content/mu-plugins
TMP=$(mktemp)
cleanup() {
  rm -f "$TMP"
  "$DOCKER" exec "$NAME" rm -f "$MU/hyscribe-as-role.php" "$MU/hyscribe-variants.php"
  "$ROOT/reference/admin-look/look.sh" remove || true
}
trap cleanup EXIT
"$ROOT/reference/admin-look/look.sh" add
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-variants.php" < "$HERE/variants.php"
: > "$OUT"
record() {
  local variant=$1 role=$2 path=$3
  curl -s -g -f -o "$TMP" --connect-to "127.0.0.1:8081:127.0.0.1:$PORT" \
    -b "hyscribe_role=$role; hyscribe_variant=$variant" "http://127.0.0.1:8081$path"
  printf '%s\t%s\t%s\t%s\n' "$variant" "$role" "$path" "$(php "$HERE/extract.php" "$TMP")" >> "$OUT"
}
VARIANTS="block hooked blockhead classic head options"
# The visitor first: the role plugin makes every request a user's.
for variant in $VARIANTS; do record "$variant" visitor '/?p=1'; done
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-as-role.php" < "$ROOT/reference/admin-menu/as-role.php"
for variant in $VARIANTS; do
  for role in administrator editor; do
    for path in '/wp-admin/tools.php' '/wp-admin/tools.php?updated=1&x=a%20b&y[]=%22' '/?p=1' '/?s=a%20b&x[]=%22'; do
      record "$variant" "$role" "$path"
    done
  done
done
wc -l "$OUT"
