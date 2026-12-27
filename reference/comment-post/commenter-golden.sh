#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records who the current user is in the comment hooks of the plugin the
# test extension stands in for (reference/plugins/hyscribe-test, its state
# `commenter`), and whether they may edit posts, as a comment is posted with
# the form and through the REST API by a visitor, the administrator and the
# subscriber of reference/rest/users.sql, into
# crates/hyscribe-http/tests/golden/extension-commenter.tsv:
#   form or rest<TAB>user<TAB>hook user can;...
# The posts write, so start from a fresh db.sh up and php.sh up, and take
# both down after.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
DB="${HYSCRIBE_DB_CONTAINER:-hyscribe-default-install-db}"
BASE="${HYSCRIBE_PHP_URL:-http://127.0.0.1:${HYSCRIBE_PHP_PORT:-8081}}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
OUT="$ROOT/crates/hyscribe-http/tests/golden/extension-commenter.tsv"
MU=/var/www/html/wp-content/mu-plugins
sql() { "$DOCKER" exec -i "$DB" mariadb -uroot -preference-only -N --raw wordpress; }
cleanup() { "$DOCKER" exec "$NAME" rm -f "$MU/hyscribe-comment-post.php" "$MU/hyscribe-test.php"; }
trap cleanup EXIT
"$DOCKER" exec "$NAME" mkdir -p "$MU"
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-comment-post.php" < "$ROOT/reference/comment-post/plugin.php"
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-test.php" < "$ROOT/reference/plugins/hyscribe-test/hyscribe-test.php"
sql < "$ROOT/reference/rest/users.sql"
echo "INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('ext_hooks', 'commenter', 'auto')" | sql
: > "$OUT"
for way in form rest; do
  for user in 0 1 704; do
    if [ "$way" = form ]; then
      curl -s -o /dev/null -b "hyscribe_user=$user" "$BASE/wp-comments-post.php" \
        -d "comment_post_ID=1&author=Ann&email=ann%40example.test&url=&comment=By+$user."
    else
      curl -s -o /dev/null -b "hyscribe_user=$user" "$BASE/?rest_route=/wp/v2/comments" -d "post=1&content=By+$user."
    fi
    ran=$(echo "SELECT option_value FROM wp_options WHERE option_name = 'ext_ran'" | sql)
    printf '%s\t%s\t%s\n' "$way" "$user" "$ran" >> "$OUT"
    echo "DELETE FROM wp_comments WHERE comment_ID > 1; DELETE FROM wp_options WHERE option_name = 'ext_ran'" | sql
  done
done
cat "$OUT"
