#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records what PHP answers where it asks post_password_required() while the
# plugin the test extension stands in for (reference/plugins/hyscribe-test)
# asks for a password or lets a post go without, for the lines of cases.list,
# into crates/hyscribe-http/tests/golden/extension-password.tsv:
#   state<TAB>way<TAB>asked<TAB>status<TAB>hex(kept)
# A REST answer is kept whole, a page's parts are those of parts.py, and a
# posted comment keeps the option ext_ran, where the plugin records the
# actions of a refused one. The options, the user meta and the comments are
# put back after each, over content.sql and reference/rest/users.sql, which
# it adds and deletes. Start from a fresh db.sh up and php.sh up with
# HYSCRIBE_PHP_HOME=http://127.0.0.1:8081, and take both down after.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
DB="${HYSCRIBE_DB_CONTAINER:-hyscribe-default-install-db}"
BASE=http://127.0.0.1:8081
CONNECT=(--connect-to "127.0.0.1:8081:127.0.0.1:${HYSCRIBE_PHP_PORT:-8081}")
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
HERE="$ROOT/reference/password-required"
OUT="$ROOT/crates/hyscribe-http/tests/golden/extension-password.tsv"
MU=/var/www/html/wp-content/mu-plugins
TMP=$(mktemp)
JAR=$(mktemp)
KEPT=$(mktemp)
sql() { "$DOCKER" exec -i "$DB" mariadb -uroot -preference-only -N --raw wordpress; }
restore() {
  sql < "$KEPT"
  echo "DELETE FROM wp_comments WHERE comment_ID NOT IN (1, 7701); UPDATE wp_posts SET comment_count = 1 WHERE ID IN (1, 7701)" | sql
}
cleanup() {
  restore
  echo "DELETE FROM wp_posts WHERE ID = 7701; DELETE FROM wp_comments WHERE comment_ID = 7701;
    DELETE FROM wp_users WHERE ID IN (701, 702, 703, 704); DELETE FROM wp_usermeta WHERE user_id IN (701, 702, 703, 704)" | sql
  rm -f "$TMP" "$JAR" "$KEPT"
  "$DOCKER" exec "$NAME" rm -f "$MU/hyscribe-comment-post.php" "$MU/hyscribe-test.php"
}
echo "DELETE FROM wp_posts WHERE post_type = 'wp_navigation'" | sql
sql < "$HERE/content.sql"
sql < "$ROOT/reference/rest/users.sql"
curl -s -o /dev/null "${CONNECT[@]}" -c "$JAR" -b 'wordpress_test_cookie=WP%20Cookie%20check' \
  --data-urlencode 'log=admin' --data-urlencode 'pwd=reference-only-password' -d 'testcookie=1' "$BASE/wp-login.php"
"$DOCKER" exec "$DB" mariadb-dump -uroot -preference-only wordpress wp_options wp_usermeta > "$KEPT"
trap cleanup EXIT
"$DOCKER" exec "$NAME" mkdir -p "$MU"
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-comment-post.php" < "$ROOT/reference/comment-post/plugin.php"
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-test.php" < "$ROOT/reference/plugins/hyscribe-test/hyscribe-test.php"
: > "$OUT"
while IFS=$'\t' read -r state way asked; do
  case "$state" in '#'*) continue ;; esac
  echo "INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('ext_hooks', '$state', 'auto')" | sql
  send=(-g -s -o "$TMP" -w '%{http_code}' "${CONNECT[@]}")
  # A REST request with the login's cookies and no nonce is a visitor's.
  login=(-b "$JAR")
  case "$asked" in *rest_route*) login=() ;; esac
  case "$way" in
    visitor) status=$(curl "${send[@]}" "$BASE$asked") ;;
    admin) status=$(curl "${send[@]}" "${login[@]}" -b 'hyscribe_user=1' "$BASE$asked") ;;
    contributor) status=$(curl "${send[@]}" "${login[@]}" -b 'hyscribe_user=703' "$BASE$asked") ;;
    form) status=$(curl "${send[@]}" "$BASE/wp-comments-post.php" \
      -d "comment_post_ID=$asked&author=Ann&email=ann%40example.test&url=&comment=Hello.")
      echo "SELECT option_value FROM wp_options WHERE option_name = 'ext_ran'" | sql > "$TMP" ;;
    sticky) status=$(curl "${send[@]}" -b 'hyscribe_user=1' "$BASE/?rest_route=/wp/v2/posts/$asked&_fields=sticky,content.rendered" -d sticky=1) ;;
  esac
  case "$way $asked" in
    form*) kept=$(tr -d '\n' < "$TMP" | xxd -p | tr -d '\n') ;;
    sticky*|*rest_route*) kept=$(xxd -p < "$TMP" | tr -d '\n') ;;
    *) kept=$(python3 -I "$HERE/parts.py" < "$TMP" | xxd -p | tr -d '\n') ;;
  esac
  printf '%s\t%s\t%s\t%s\t%s\n' "$state" "$way" "$asked" "$status" "$kept" >> "$OUT"
  restore
done < "$HERE/cases.list"
wc -l "$OUT"
