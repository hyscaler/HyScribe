#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records the pages of a classic theme whose template prints the content of
# a post of blocks (reference/classic-head/blocks.php, over
# reference/classic-head/blocks.sql, which it adds and deletes): the head
# with the core block styles the content enqueued, which WordPress 6.9's
# template output buffer hoists into it. Into
# crates/hyscribe-http/tests/golden/classic-blocks-<slug>.tsv:
#   page<TAB>options<TAB>hex(path)<TAB>status<TAB>hex(body)
#   reference/classic-head/blocks-golden.sh [slug] [core]   (default hello-elementor)
# For hs-parts (reference/package-themes/golden.sh front) it is one page, of a
# post with the patterns, template parts and block styles that theme has
# (reference/package-themes/front.sql).
# As reference/classic-head/golden.sh: run reference/themes/pin.sh <slug>
# before php.sh up, start from a fresh db.sh up and reset it after.
set -euo pipefail

SLUG="${1:-hello-elementor}"
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
DB="${HYSCRIBE_DB_CONTAINER:-hyscribe-default-install-db}"
BASE="${HYSCRIBE_PHP_BASE:-http://127.0.0.1:${HYSCRIBE_PHP_PORT:-8081}}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
OUT="$ROOT/crates/hyscribe-http/tests/golden/classic-blocks-$SLUG.tsv"
MU=/var/www/html/wp-content/mu-plugins
HEADERS=$(mktemp)
BODY=$(mktemp)
sql() { "$DOCKER" exec -i "$DB" mariadb -uroot -preference-only wordpress; }
cleanup() {
  rm -f "$HEADERS" "$BODY"
  echo "DELETE FROM wp_posts WHERE ID = 972;" | sql
  "$DOCKER" exec "$NAME" rm -rf "$MU/hyscribe-options.php" "$MU/hyscribe-head.php" "$MU/hyscribe-own.php" "$MU/hyscribe-head"
}
trap cleanup EXIT
CONTENT=reference/classic-head/blocks.sql
PATHS=('/?p=972' / '/?p=1' '/?page_id=2' '/?s=blocks')
if [ "$SLUG" = hs-parts ]; then
  CONTENT=reference/package-themes/front.sql
  PATHS=('/?p=972')
fi
"$DOCKER" exec "$NAME" mkdir -p "$MU/hyscribe-head"
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-options.php" < "$ROOT/reference/pages/options.php"
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-head.php" < "$ROOT/reference/classic-head/head.php"
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-own.php" < "$ROOT/reference/themes/own-callbacks.php"
for page in page fatal blocks; do
  "$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-head/$page.php" < "$ROOT/reference/classic-head/$page.php"
done
sql < "$ROOT/$CONTENT"
: > "$OUT"
record() {
  local options="$1" path="$2" status
  curl -g -s -D "$HEADERS" -o "$BODY" ${HYSCRIBE_PHP_HOME:+-H "Host: ${HYSCRIBE_PHP_HOME#http://}"} -H "X-HyScribe-Options: $options" "$BASE$path"
  status=$(head -n 1 "$HEADERS" | cut -d ' ' -f 2)
  printf 'page\t%s\t%s\t%s\t%s\n' "$options" "$(printf '%s' "$path" | xxd -p | tr -d '\n')" "$status" \
    "$(xxd -p < "$BODY" | tr -d '\n')" >> "$OUT"
}
THEME="${2:+_core=1&}template=$SLUG&stylesheet=$SLUG"
# The post alone, the posts' list (the post among them), and a page of the
# default install, whose content is blocks too.
for path in "${PATHS[@]}"; do
  record "_blocks=1&$THEME" "$path"
done
wc -l "$OUT"
