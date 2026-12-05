#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records the comment form (from the mark of comment_form_before to the one
# of comment_form_after, or the marks alone where the form is closed) of the
# paths of reference/plugins/comment-form.list (options<TAB>path), with the
# plugin the test extension stands in for (reference/plugins/hyscribe-test)
# active and its option ext_hooks set to cform, as a visitor and as the
# administrator, into crates/hyscribe-http/tests/golden/extension-comment-form.tsv:
#   who<TAB>options<TAB>hex(path)<TAB>status<TAB>hex(form)
# with the log out link's nonce masked as %nonce%. Start from a fresh db.sh up
# and php.sh up; logging in writes sessions, so reset the database after.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
DB="${HYSCRIBE_DB_CONTAINER:-hyscribe-default-install-db}"
BASE="${HYSCRIBE_PHP_URL:-http://127.0.0.1:8081}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
HERE="$ROOT/reference/plugins"
OUT="$ROOT/crates/hyscribe-http/tests/golden/extension-comment-form.tsv"
MU=/var/www/html/wp-content/mu-plugins
PLUGIN=/var/www/html/wp-content/plugins/hyscribe-test
TMP=$(mktemp -d)
OPTIONS=$(mktemp)
sql() { "$DOCKER" exec -i "$DB" mariadb -uroot -preference-only wordpress "$@"; }
"$DOCKER" exec "$DB" mariadb-dump -uroot -preference-only wordpress wp_options > "$OPTIONS"
cleanup() {
  rm -rf "$TMP"
  sql < "$OPTIONS"
  rm -f "$OPTIONS"
  "$DOCKER" exec "$NAME" rm -rf "$MU/hyscribe-options.php" "$PLUGIN"
  echo "DELETE FROM wp_users WHERE ID BETWEEN 701 AND 704; DELETE FROM wp_usermeta WHERE user_id BETWEEN 701 AND 704" | sql
}
trap cleanup EXIT
"$DOCKER" exec "$NAME" mkdir -p "$MU" "$PLUGIN"
"$DOCKER" exec -i "$NAME" sh -c "cat > $PLUGIN/hyscribe-test.php" < "$HERE/hyscribe-test/hyscribe-test.php"
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-options.php" < "$ROOT/reference/pages/options.php"
echo "DELETE FROM wp_posts WHERE post_type = 'wp_navigation'" | sql
sql < "$ROOT/reference/rest/users.sql"
printf "UPDATE wp_options SET option_value = 'a:1:{i:0;s:31:\"hyscribe-test/hyscribe-test.php\";}' WHERE option_name = 'active_plugins';
  INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('ext_hooks', 'cform', 'auto');\n" | sql
: > "$OUT"
for who in visitor administrator; do
  rm -f "$TMP/jar"
  if [ "$who" = administrator ]; then
    curl -s -o /dev/null -c "$TMP/jar" -b 'wordpress_test_cookie=WP%20Cookie%20check' \
      --data-urlencode 'log=admin' --data-urlencode 'pwd=reference-only-password' -d 'testcookie=1' "$BASE/wp-login.php"
  fi
  while IFS= read -r line; do
    options=${line%%$'\t'*}
    path=${line#*$'\t'}
    status=$(curl -g -s -o "$TMP/body" -w '%{http_code}' -H "X-HyScribe-Options: $options" -b "$TMP/jar" "$BASE$path")
    form=$(python3 -I -c '
import re, sys
page = open(sys.argv[1], "rb").read()
start = page.find(b"<!--ext-cf:comment_form_before-->")
end = page.find(b"<!--ext-cf:comment_form_after-->", start)
if start >= 0 and end >= 0:
    form = page[start:end + len(b"<!--ext-cf:comment_form_after-->")]
else:
    form = b"\n".join(re.findall(rb"<!--ext-cf:.*?-->", page))
form = re.sub(rb"_wpnonce=[0-9a-f]{10}", b"_wpnonce=%nonce%", form)
form = re.sub(rb"(name=\"_wp_unfiltered_html_comment_disabled\" value=\")[0-9a-f]{10}", rb"\1%nonce%", form)
print(form.hex())' "$TMP/body")
    key=$(printf '%s' "$path" | xxd -p | tr -d '\n')
    printf '%s\t%s\t%s\t%s\t%s\n' "$who" "$options" "$key" "$status" "$form" >> "$OUT"
  done < "$HERE/comment-form.list"
done
wc -l "$OUT"
