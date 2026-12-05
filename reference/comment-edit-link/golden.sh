#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records the comment list of each path of reference/comment-edit-link/paths.list
# (core/comment-template, from <ol class="wp-block-comment-template" to its
# </ol>, with each comment's Edit link where the user may edit it) as a
# visitor and as each role logged in through wp-login.php, over
# reference/rest/users.sql and reference/private-views/content.sql (a private
# post by the administrator with an approved comment), into
# crates/hyscribe-http/tests/golden/comment-edit-link.tsv:
#   role<TAB>hex(path)<TAB>status<TAB>hex(list)
# Start from a fresh db.sh up and php.sh up; the users, the content and the
# sessions are written, so reset the database after.
# HYSCRIBE_PHP_PORT is the port PHP answers on when not 8081; the site's
# address stays http://127.0.0.1:8081 (php.sh's HYSCRIBE_PHP_HOME).
set -euo pipefail
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
DB="${HYSCRIBE_DB_CONTAINER:-hyscribe-default-install-db}"
BASE=http://127.0.0.1:8081
CONNECT=(--connect-to "127.0.0.1:8081:127.0.0.1:${HYSCRIBE_PHP_PORT:-8081}")
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
HERE="$(dirname "$0")"
OUT="$ROOT/crates/hyscribe-http/tests/golden/comment-edit-link.tsv"
MU=/var/www/html/wp-content/mu-plugins
TMP=$(mktemp -d)
sql() { "$DOCKER" exec -i "$DB" mariadb -uroot -preference-only wordpress; }
cleanup() {
  rm -rf "$TMP"
  "$DOCKER" exec "$NAME" rm -f "$MU/hyscribe-options.php"
}
trap cleanup EXIT
"$DOCKER" exec "$NAME" mkdir -p "$MU"
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-options.php" < "$ROOT/reference/pages/options.php"
echo "DELETE FROM wp_posts WHERE post_type = 'wp_navigation'" | sql
cat "$ROOT/reference/rest/users.sql" "$ROOT/reference/private-views/content.sql" | sql
: > "$OUT"
for who in visitor administrator editor author contributor subscriber; do
  rm -f "$TMP/jar"
  if [ "$who" != visitor ]; then
    login=$who
    [ "$who" = administrator ] && login=admin
    curl -s -o /dev/null "${CONNECT[@]}" -c "$TMP/jar" -b 'wordpress_test_cookie=WP%20Cookie%20check' \
      --data-urlencode "log=$login" --data-urlencode 'pwd=reference-only-password' -d 'testcookie=1' "$BASE/wp-login.php"
  fi
  while IFS= read -r path; do
    status=$(curl -g -s "${CONNECT[@]}" -o "$TMP/body" -w '%{http_code}' -b "$TMP/jar" "$BASE$path")
    list=$(python3 -I -c '
import sys
page = open(sys.argv[1], "rb").read()
start = page.find(b"<ol class=\"wp-block-comment-template")
end = page.find(b"</ol>", start)
print((page[start:end + len(b"</ol>")] if start >= 0 and end >= 0 else b"").hex())' "$TMP/body")
    key=$(printf '%s' "$path" | xxd -p | tr -d '\n')
    printf '%s\t%s\t%s\t%s\n' "$who" "$key" "$status" "$list" >> "$OUT"
  done < "$HERE/paths.list"
done
wc -l "$OUT"
