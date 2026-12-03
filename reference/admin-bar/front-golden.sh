#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records the front end with the toolbar as each role logged in through
# wp-login.php shows it, over reference/rest/users.sql's users,
# reference/private-views/content.sql's posts and front.sql, for each path
# of reference/admin-bar/front.list (options<TAB>path, the options as
# reference/pages/golden.sh takes them), as
# crates/hyscribe-http/tests/golden/admin-bar-front.tsv:
#   role<TAB>options<TAB>hex(path and query)<TAB>status<TAB>sha256(page)
# where the page is without its RSD link and with the logout link's nonce as
# %nonce%; the pages are kept in target/pages/admin-bar-front.tsv for
# reading differences. hs-admin's look is added (reference/admin-look). Needs
# reference/default-install/php.sh up over a fresh db.sh up; logging in
# writes sessions, so reset the database after.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
DB="${HYSCRIBE_DB_CONTAINER:-hyscribe-default-install-db}"
BASE="${HYSCRIBE_PHP_BASE:-http://127.0.0.1:8081}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
OUT="$ROOT/crates/hyscribe-http/tests/golden/admin-bar-front.tsv"
RAW="$ROOT/target/pages/admin-bar-front.tsv"
MU=/var/www/html/wp-content/mu-plugins
TMP=$(mktemp -d)
cleanup() {
  rm -rf "$TMP"
  "$DOCKER" exec "$NAME" rm -f "$MU/hyscribe-options.php"
  "$ROOT/reference/admin-look/look.sh" remove || true
}
trap cleanup EXIT
"$ROOT/reference/admin-look/look.sh" add
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-options.php" < "$ROOT/reference/pages/options.php"
"$DOCKER" exec "$DB" mariadb -uroot -preference-only wordpress -e "DELETE FROM wp_posts WHERE post_type = 'wp_navigation'"
cat "$ROOT/reference/rest/users.sql" "$ROOT/reference/private-views/content.sql" "$(dirname "$0")/front.sql" |
  "$DOCKER" exec -i "$DB" mariadb -uroot -preference-only wordpress
# The first page view writes caches the later ones read.
curl -s -o /dev/null "$BASE/"
mkdir -p "$(dirname "$RAW")"
: > "$OUT"
: > "$RAW"
for who in administrator editor author contributor subscriber; do
  login=$who
  [ "$who" = administrator ] && login=admin
  curl -s -o /dev/null -c "$TMP/jar" -b 'wordpress_test_cookie=WP%20Cookie%20check' \
    --data-urlencode "log=$login" --data-urlencode 'pwd=reference-only-password' -d 'testcookie=1' "$BASE/wp-login.php"
  while IFS= read -r line; do
    # Not by `read`, which drops a leading tab, and so empty options.
    options=${line%%$'\t'*}
    path=${line#*$'\t'}
    status=$(curl -g -s -o "$TMP/body" -w '%{http_code}' -H "X-HyScribe-Options: $options" -b "$TMP/jar" "$BASE$path")
    sed -i -E 's/_wpnonce=[0-9a-f]{10}/_wpnonce=%nonce%/g' "$TMP/body"
    { read -r page; read -r hash; } < <(python3 -I "$ROOT/reference/pages/ttd-body.py" "$TMP/body")
    key=$(printf '%s' "$path" | xxd -p | tr -d '\n')
    printf '%s\t%s\t%s\t%s\t%s\n' "$who" "$options" "$key" "$status" "$hash" >> "$OUT"
    printf '%s\t%s\t%s\t%s\t%s\n' "$who" "$options" "$key" "$status" "$page" >> "$RAW"
  done < "$(dirname "$0")/front.list"
done
wc -l "$OUT"
