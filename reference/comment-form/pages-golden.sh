#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records whole single pages with open comments as a visitor and as each role
# logged in through wp-login.php (the toolbar on), over reference/rest/users.sql's
# users and reference/comment-form/pages.sql (comments of users, held ones of
# users and of a visitor, replies, a post by the author and a page by the
# editor), for each path of reference/comment-form/pages.list
# (options<TAB>path, the options as reference/pages/golden.sh takes them), as
# crates/hyscribe-http/tests/golden/comment-pages.tsv:
#   role<TAB>options<TAB>hex(path)<TAB>status<TAB>sha256(page)
# where the page is without its RSD link and every nonce is %nonce% (the log
# out link's and the unfiltered HTML comment one); the pages are kept in
# target/pages/comment-pages.tsv for reading differences. The site has
# HyScribe's DISALLOW_UNFILTERED_HTML unless the options carry _unfiltered=1
# (reference/comment-form/site.php). hs-admin's look is added
# (reference/admin-look). Needs reference/default-install/php.sh up over a
# fresh db.sh up; logging in writes sessions, so reset the database after.
# HYSCRIBE_PHP_PORT is the port PHP answers on when not 8081; the site's
# address stays http://127.0.0.1:8081 (php.sh's HYSCRIBE_PHP_HOME).
set -euo pipefail
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
DB="${HYSCRIBE_DB_CONTAINER:-hyscribe-default-install-db}"
BASE=http://127.0.0.1:8081
CONNECT=(--connect-to "127.0.0.1:8081:127.0.0.1:${HYSCRIBE_PHP_PORT:-8081}")
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
OUT="$ROOT/crates/hyscribe-http/tests/golden/comment-pages.tsv"
RAW="$ROOT/target/pages/comment-pages.tsv"
MU=/var/www/html/wp-content/mu-plugins
TMP=$(mktemp -d)
cleanup() {
  rm -rf "$TMP"
  "$DOCKER" exec "$NAME" rm -f "$MU/hyscribe-options.php" "$MU/hyscribe-form.php"
  "$ROOT/reference/admin-look/look.sh" remove || true
}
trap cleanup EXIT
"$ROOT/reference/admin-look/look.sh" add
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-options.php" < "$ROOT/reference/pages/options.php"
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-form.php" < "$(dirname "$0")/site.php"
"$DOCKER" exec "$DB" mariadb -uroot -preference-only wordpress -e "DELETE FROM wp_posts WHERE post_type = 'wp_navigation'"
cat "$ROOT/reference/rest/users.sql" "$(dirname "$0")/pages.sql" |
  "$DOCKER" exec -i "$DB" mariadb -uroot -preference-only wordpress
# The first page view writes caches the later ones read.
curl -s -o /dev/null "${CONNECT[@]}" "$BASE/"
mkdir -p "$(dirname "$RAW")"
: > "$OUT"
: > "$RAW"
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
    status=$(curl -g -s "${CONNECT[@]}" -o "$TMP/body" -w '%{http_code}' -H "X-HyScribe-Options: $options" -b "$TMP/jar" "$BASE$path")
    sed -i -E 's/_wpnonce=[0-9a-f]{10}/_wpnonce=%nonce%/g; s/(name="_wp_unfiltered_html_comment_disabled" value=")[0-9a-f]{10}/\1%nonce%/g' "$TMP/body"
    { read -r page; read -r hash; } < <(python3 -I "$ROOT/reference/pages/ttd-body.py" "$TMP/body")
    key=$(printf '%s' "$path" | xxd -p | tr -d '\n')
    printf '%s\t%s\t%s\t%s\t%s\n' "$who" "$options" "$key" "$status" "$hash" >> "$OUT"
    printf '%s\t%s\t%s\t%s\t%s\n' "$who" "$options" "$key" "$status" "$page" >> "$RAW"
  done < "$(dirname "$0")/pages.list"
done
wc -l "$OUT"
