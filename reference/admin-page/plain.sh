#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records the files of wp-admin that only redirect or refuse on a single site,
# and an admin page no plugin or theme registered, as
# crates/hyscribe-http/tests/golden/plain-screens.tsv:
#   path<TAB>role<TAB>status<TAB>location<TAB>hex(page)
# Only reads. Start from a fresh db.sh up, then php.sh up, and take both down
# after.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
BASE="${HYSCRIBE_PHP_URL:-http://127.0.0.1:8081}"
HOST="${HYSCRIBE_PHP_HOST:-127.0.0.1:8081}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
OUT="$ROOT/crates/hyscribe-http/tests/golden/plain-screens.tsv"
MU=/var/www/html/wp-content/mu-plugins
TMP=$(mktemp -d)
cleanup() {
  rm -rf "$TMP"
  "$DOCKER" exec "$NAME" rm -f "$MU/hyscribe-as-role.php"
  "$ROOT/reference/admin-look/look.sh" remove || true
}
trap cleanup EXIT
"$ROOT/reference/admin-look/look.sh" add
"$DOCKER" exec -i "$NAME" sh -c "mkdir -p $MU && cat > $MU/hyscribe-as-role.php" < "$ROOT/reference/admin-menu/as-role.php"
: > "$OUT"
for path in media.php moderation.php my-sites.php ms-delete-site.php 'admin.php?page=nope' 'themes.php?page=nope' \
  'themes.php?page=custom-background' 'tools.php?page=nope&x=1' 'options-general.php?page=nope'; do
  for role in administrator editor subscriber; do
    status=$(curl -s -D "$TMP/headers" -o "$TMP/page" -w '%{http_code}' -H "Host: $HOST" -b "hyscribe_role=$role" "$BASE/wp-admin/$path")
    location=$(sed -n 's/^Location: \(.*\)\r$/\1/p' "$TMP/headers")
    printf '%s\t%s\t%s\t%s\t%s\n' "$path" "$role" "$status" "$location" "$(od -An -v -tx1 "$TMP/page" | tr -d ' \n')" >> "$OUT"
  done
done
wc -l "$OUT"
