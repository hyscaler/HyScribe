#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records what WordPress answers where it lists, feeds or counts comments
# while the plugin the test extension stands in for
# (reference/plugins/hyscribe-test) keeps its comment type `ext_private` out
# of every comment query and feed, over reference/plugins/private-comments.sql,
# which it adds and deletes after, for each request of private-comments.list,
# into crates/hyscribe-http/tests/golden/private-comments.tsv:
#   who<TAB>hex(path)<TAB>status<TAB>X-WP-Total<TAB>time<TAB>answer
# where who is a visitor, `held` (the visitor whose cookie names the held
# comments' author) or `admin`, time is the answer's Date in Unix seconds,
# and answer the page's SHA-256 without its RSD link and
# the mark the plugin's own `the_content` callback leaves, or for a page as the
# administrator hex(marks): the comments, counts and views it shows
# (reference/plugins/private-comments-marks.py), one a line. The answers
# themselves are kept in target/pages/private-comments.tsv. Start from a
# fresh db.sh up and reset it after (it logs in); the options are put back.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
DB="${HYSCRIBE_DB_CONTAINER:-hyscribe-default-install-db}"
BASE="${HYSCRIBE_PHP_URL:-http://127.0.0.1:${HYSCRIBE_PHP_PORT:-8081}}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
HERE="$ROOT/reference/plugins"
OUT="$ROOT/crates/hyscribe-http/tests/golden/private-comments.tsv"
RAW="$ROOT/target/pages/private-comments.tsv"
PLUGIN=/var/www/html/wp-content/plugins/hyscribe-test
HOST='Host: 127.0.0.1:8081'
TMP=$(mktemp -d)
sql() { "$DOCKER" exec -i "$DB" mariadb -uroot -preference-only wordpress "$@"; }
"$DOCKER" exec "$DB" mariadb-dump -uroot -preference-only wordpress wp_options > "$TMP/options.sql"
cleanup() {
  echo "DELETE FROM wp_comments WHERE comment_ID IN (7601, 7602, 7603); DELETE FROM wp_posts WHERE ID = 7604;
    UPDATE wp_posts SET comment_count = 1 WHERE ID = 1;" | sql
  sql < "$TMP/options.sql"
  rm -rf "$TMP"
  "$DOCKER" exec "$NAME" rm -rf "$PLUGIN"
}
trap cleanup EXIT
"$DOCKER" exec "$NAME" mkdir -p "$PLUGIN"
"$DOCKER" exec -i "$NAME" sh -c "cat > $PLUGIN/hyscribe-test.php" < "$HERE/hyscribe-test/hyscribe-test.php"
echo "DELETE FROM wp_posts WHERE post_type = 'wp_navigation';
  UPDATE wp_options SET option_value = 'a:1:{i:0;s:31:\"hyscribe-test/hyscribe-test.php\";}' WHERE option_name = 'active_plugins';" | sql
sql < "$HERE/private-comments.sql"
# The first page view writes caches the later ones read.
curl -s -o /dev/null -H "$HOST" "$BASE/"
curl -s -D "$TMP/login" -o /dev/null -H "$HOST" -b 'wordpress_test_cookie=WP%20Cookie%20check' \
  --data-urlencode 'log=admin' --data-urlencode 'pwd=reference-only-password' -d 'testcookie=1' "$BASE/wp-login.php"
ADMIN=$(grep -i '^set-cookie:' "$TMP/login" | sed -E 's/^[^:]+: ([^;]+);.*/\1/' | tr -d '\r' | paste -sd ';')
HELD="comment_author_email_$(printf 'http://127.0.0.1:8081' | md5sum | cut -c1-32)=held%40example.test"
NONCE=$(curl -s -H "$HOST" -H "Cookie: $ADMIN" "$BASE/wp-admin/admin-ajax.php?action=rest-nonce")
[[ "$NONCE" =~ ^[0-9a-f]{10}$ ]] || { echo "no nonce" >&2; exit 1; }
mkdir -p "$(dirname "$RAW")"
: > "$OUT"
: > "$RAW"
while IFS=$'\t' read -r who path; do
  cookie=()
  [ "$who" = held ] && cookie=(-H "Cookie: $HELD")
  [ "$who" = admin ] && cookie=(-H "Cookie: $ADMIN")
  curl -g -s -D "$TMP/headers" -o "$TMP/body" -H "$HOST" ${cookie[@]+"${cookie[@]}"} "$BASE${path//%nonce%/$NONCE}"
  header() { grep -i "^$1:" "$TMP/headers" | cut -d ' ' -f 2- | tr -d '\r' || true; }
  sed -i 's/<!-- ext -->//' "$TMP/body"
  status=$(head -n 1 "$TMP/headers" | cut -d ' ' -f 2)
  { read -r page; read -r answer; } < <(python3 -I "$ROOT/reference/pages/ttd-body.py" "$TMP/body")
  if [ "$who" = admin ] && [[ "$path" != *rest_route* ]]; then
    answer=$(python3 -I "$HERE/private-comments-marks.py" "$TMP/body" | xxd -p | tr -d '\n')
  fi
  row=$(printf '%s\t%s\t%s\t%s\t%s' "$who" "$(printf '%s' "$path" | xxd -p | tr -d '\n')" "$status" \
    "$(header x-wp-total)" "$(date -u -d "$(header date)" +%s)")
  printf '%s\t%s\n' "$row" "$answer" >> "$OUT"
  printf '%s\t%s\n' "$row" "$page" >> "$RAW"
done < "$HERE/private-comments.list"
wc -l "$OUT"
