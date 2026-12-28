#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records what PHP answers where it asks comments_open(), pings_open() and
# get_comments_number() while the plugin the test extension stands in for
# (reference/plugins/hyscribe-test) closes or opens posts, for the lines of
# cases.list, into crates/hyscribe-http/tests/golden/extension-discussion.tsv:
#   state<TAB>options<TAB>way<TAB>asked<TAB>status<TAB>hex(kept)
# A page's or the posts list's kept parts are those of parts.py; a comment is
# posted by a visitor with the form, whose error's message is kept, or by the
# administrator through the REST API, whose error is kept whole. The comments
# are deleted and the options put back after each, over content.sql, which it
# adds and deletes; logging in writes a session. Start from a fresh db.sh up
# and php.sh up with HYSCRIBE_PHP_HOME=http://127.0.0.1:8081, and take both
# down after.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
DB="${HYSCRIBE_DB_CONTAINER:-hyscribe-default-install-db}"
BASE=http://127.0.0.1:8081
CONNECT=(--connect-to "127.0.0.1:8081:127.0.0.1:${HYSCRIBE_PHP_PORT:-8081}")
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
HERE="$ROOT/reference/discussion"
OUT="$ROOT/crates/hyscribe-http/tests/golden/extension-discussion.tsv"
MU=/var/www/html/wp-content/mu-plugins
TMP=$(mktemp)
JAR=$(mktemp)
OPTIONS=$(mktemp)
sql() { "$DOCKER" exec -i "$DB" mariadb -uroot -preference-only -N --raw wordpress; }
echo "DELETE FROM wp_posts WHERE post_type = 'wp_navigation'" | sql
"$DOCKER" exec "$DB" mariadb-dump -uroot -preference-only wordpress wp_options > "$OPTIONS"
restore() {
  sql < "$OPTIONS"
  echo "DELETE FROM wp_comments WHERE comment_ID NOT IN (1, 7601); UPDATE wp_posts SET comment_count = (ID IN (1, 7601))" | sql
}
cleanup() {
  restore
  echo "DELETE FROM wp_posts WHERE ID = 7601; DELETE FROM wp_comments WHERE comment_ID = 7601" | sql
  rm -f "$TMP" "$JAR" "$OPTIONS"
  "$DOCKER" exec "$NAME" rm -f "$MU/hyscribe-comment-post.php" "$MU/hyscribe-test.php"
}
trap cleanup EXIT
"$DOCKER" exec "$NAME" mkdir -p "$MU"
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-comment-post.php" < "$ROOT/reference/comment-post/plugin.php"
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-test.php" < "$ROOT/reference/plugins/hyscribe-test/hyscribe-test.php"
sql < "$HERE/content.sql"
curl -s -o /dev/null "${CONNECT[@]}" -c "$JAR" -b 'wordpress_test_cookie=WP%20Cookie%20check' \
  --data-urlencode 'log=admin' --data-urlencode 'pwd=reference-only-password' -d 'testcookie=1' "$BASE/wp-login.php"
: > "$OUT"
while IFS=$'\t' read -r state options way asked; do
  case "$state" in '#'*) continue ;; esac
  echo "INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('ext_hooks', '$state', 'auto')" | sql
  [ "$options" = - ] || echo "UPDATE wp_options SET option_value = '${options#*=}' WHERE option_name = '${options%%=*}'" | sql
  send=(-g -s -o "$TMP" -w '%{http_code}' "${CONNECT[@]}")
  case "$way" in
    page) status=$(curl "${send[@]}" "$BASE$asked") ;;
    admin) status=$(curl "${send[@]}" -b "$JAR" -b 'hyscribe_user=1' "$BASE$asked") ;;
    form) status=$(curl "${send[@]}" "$BASE/wp-comments-post.php" \
      -d "comment_post_ID=$asked&author=Ann&email=ann%40example.test&url=&comment=Hello.") ;;
    rest) status=$(curl "${send[@]}" -b 'hyscribe_user=1' "$BASE/?rest_route=/wp/v2/comments" -d "post=$asked&content=Hello.") ;;
  esac
  if [ "$way" = rest ]; then
    kept=$([ "$status" = 201 ] || xxd -p < "$TMP" | tr -d '\n')
  else
    kept=$(python3 -I "$HERE/parts.py" < "$TMP" | xxd -p | tr -d '\n')
  fi
  printf '%s\t%s\t%s\t%s\t%s\t%s\n' "$state" "$options" "$way" "$asked" "$status" "$kept" >> "$OUT"
  restore
done < "$HERE/cases.list"
wc -l "$OUT"
