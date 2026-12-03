#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records the comment form (comment_form(), from <div id="respond" to
# <!-- #respond -->) of each path of reference/comment-form/form.list
# (options<TAB>path, the options as reference/pages/golden.sh takes them) as
# a visitor and as each role logged in through wp-login.php, over
# reference/rest/users.sql's users, into
# crates/hyscribe-http/tests/golden/comment-form.tsv:
#   role<TAB>options<TAB>hex(path)<TAB>status<TAB>hex(form)
# with the log out link's nonce and the unfiltered HTML nonce as %nonce%.
# The site has HyScribe's DISALLOW_UNFILTERED_HTML unless the options carry
# _unfiltered=1, and a classic theme's own callbacks are off (site.php
# beside this script). Run
# reference/themes/pin.sh twentytwentyone before php.sh up, over a fresh
# db.sh up; logging in writes sessions, so reset the database after.
# HYSCRIBE_PHP_PORT is the port PHP answers on when not 8081; the site's
# address stays http://127.0.0.1:8081 (php.sh's HYSCRIBE_PHP_HOME).
set -euo pipefail
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
DB="${HYSCRIBE_DB_CONTAINER:-hyscribe-default-install-db}"
BASE=http://127.0.0.1:8081
CONNECT=(--connect-to "127.0.0.1:8081:127.0.0.1:${HYSCRIBE_PHP_PORT:-8081}")
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
OUT="$ROOT/crates/hyscribe-http/tests/golden/comment-form.tsv"
MU=/var/www/html/wp-content/mu-plugins
TMP=$(mktemp -d)
sql() { "$DOCKER" exec -i "$DB" mariadb -uroot -preference-only wordpress; }
cleanup() {
  rm -rf "$TMP"
  "$DOCKER" exec "$NAME" rm -f "$MU/hyscribe-options.php" "$MU/hyscribe-form.php" "$MU/hyscribe-own.php"
  echo "DELETE FROM wp_users WHERE ID BETWEEN 701 AND 704; DELETE FROM wp_usermeta WHERE user_id BETWEEN 701 AND 704" | sql
}
trap cleanup EXIT
"$DOCKER" exec "$NAME" mkdir -p "$MU"
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-options.php" < "$ROOT/reference/pages/options.php"
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-form.php" < "$(dirname "$0")/site.php"
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-own.php" < "$ROOT/reference/themes/own-callbacks.php"
echo "DELETE FROM wp_posts WHERE post_type = 'wp_navigation'" | sql
sql < "$ROOT/reference/rest/users.sql"
: > "$OUT"
for who in visitor administrator editor author contributor subscriber; do
  rm -f "$TMP/jar"
  if [ "$who" != visitor ]; then
    login=$who
    [ "$who" = administrator ] && login=admin
    curl -s -o /dev/null "${CONNECT[@]}" -c "$TMP/jar" -b 'wordpress_test_cookie=WP%20Cookie%20check' \
      --data-urlencode "log=$login" --data-urlencode 'pwd=reference-only-password' -d 'testcookie=1' "$BASE/wp-login.php"
  fi
  while IFS= read -r line; do
    # Not by `read`, which drops a leading tab, and so empty options.
    options=${line%%$'\t'*}
    path=${line#*$'\t'}
    status=$(curl -g -s "${CONNECT[@]}" -o "$TMP/body" -w '%{http_code}' -H "X-HyScribe-Options: $options" \
      -b "$TMP/jar" "$BASE$path")
    form=$(python3 -I -c '
import re, sys
page = open(sys.argv[1], "rb").read()
start = page.find(b"<div id=\"respond\"")
end = page.find(b"<!-- #respond -->", start)
form = page[start:end + len(b"<!-- #respond -->")] if start >= 0 and end >= 0 else b""
form = re.sub(rb"_wpnonce=[0-9a-f]{10}", b"_wpnonce=%nonce%", form)
form = re.sub(rb"(name=\"_wp_unfiltered_html_comment_disabled\" value=\")[0-9a-f]{10}", rb"\1%nonce%", form)
print(form.hex())' "$TMP/body")
    key=$(printf '%s' "$path" | xxd -p | tr -d '\n')
    printf '%s\t%s\t%s\t%s\t%s\n' "$who" "$options" "$key" "$status" "$form" >> "$OUT"
  done < "$(dirname "$0")/form.list"
done
wc -l "$OUT"
