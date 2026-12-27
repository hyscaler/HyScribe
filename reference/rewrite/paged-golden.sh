#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records where redirect_canonical() sends a paged list asked for in ways
# other than its link, over the Theme Test Data, as
# crates/hyscribe-http/tests/golden/paged.tsv:
#   site address<TAB>permalink structure<TAB>path and query<TAB>status<TAB>location
# PHP rebuilds a paged address without its port, so its guard against
# chained redirects turns every such redirect down where the site's address
# has one: each request is asked of a site with a port and one without.
# One structure is that of a site with a static front page, 701, and a posts
# page, 703, the last two of sites that page their comments.
# reference/rewrite/permalinks.php is a must-use plugin for the run and sets
# the options by filter. Needs HYSCRIBE_PHP_DB=wordpress_ttd php.sh up over a
# fresh db.sh up; only reads.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
BASE="${HYSCRIBE_PHP_URL:-http://127.0.0.1:${HYSCRIBE_PHP_PORT:-8081}}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
OUT="$ROOT/crates/hyscribe-http/tests/golden/paged.tsv"
MU=/var/www/html/wp-content/mu-plugins
HEADERS=$(mktemp)
cleanup() {
  rm -f "$HEADERS"
  "$DOCKER" exec "$NAME" rm -f "$MU/hyscribe-permalinks.php"
}
trap cleanup EXIT
"$DOCKER" exec "$NAME" mkdir -p "$MU"
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-permalinks.php" < "$ROOT/reference/rewrite/permalinks.php"
PATHS=(
  '/index.php?paged=1' '/index.php?paged=2' '/index.php/?paged=1' '/index.php/?paged=2' '/index.php/page/2/'
  '/?paged=1' '/?paged=2' '/?paged=0' '/?paged=999' '/?paged=2&x=1' '/?x=1&paged=1' '/?paged=2&orderby=title'
  /page/1/ /page/1 /page/2/ /page/2 '/page/2/?x=1' '/page/2/?paged=2' '/page/2/?paged=3' /page/999/
  '/?s=test' '/?s=test&paged=2' '/?s=test&paged=1' '/search/test/?paged=2' /search/test/page/2/
  '/?cat=1&paged=1' '/category/uncategorized/?paged=1' '/category/uncategorized/page/1/' '/?category_name=uncategorized&paged=1'
  '/?author=1&paged=1' '/?author=1&paged=2' '/?year=2010&paged=1' '/?m=2010&paged=1'
  '/page2/?paged=3' '/2010/08/?paged=2' '/template-comments/?paged=1' '/template-comments/?paged=2' '/?p=1148&paged=2'
  '/template-comments/comment-page-2/?paged=2' '/template-comments/comment-page-1/?paged=2' '/template-comments/comment-page-2/' /template-comments/comment-page-2 '/template-comments/comment-page-1/?paged=0' '/template-comments/comment-page-2/?x=a+b' '/?p=1148&cpage=2&paged=2'
  '/?p=1148&cpage=2' '/template-comments/?cpage=2' '/template-comments/comment-page-1/' '/about/comment-page-2/' '/?cpage=2'
  '/about/?paged=1' '/about/?paged=2' '/?page_id=2&paged=2'
  '/about/page-markup-and-formatting/?paged=2' '/?page_id=701&paged=2'
  '/feed/?feed=&paged=1' '/feed/?feed=&paged=2' '/comments/feed/?feed=&paged=2' '/category/uncategorized/feed/atom/?feed=&paged=1' '/feed/rss/?feed=&paged=2'
  '/nothing-here/?feed=' '/?p=-1&feed='
)
: > "$OUT"
for home in http://wp.test http://127.0.0.1:8081; do
  for structure in '/%postname%/' '/%postname%' '/index.php/%postname%/' '' '/%postname%/|||701|703' '/%postname%/|||||||oldest' '/%postname%/|||||||newest'; do
    for path in "${PATHS[@]}"; do
      curl -s -D "$HEADERS" -o /dev/null -H "Host: ${home#http://}" -H "X-HyScribe-Home: $home" -H "X-HyScribe-Permalinks: $structure" "$BASE$path"
      status=$(head -n 1 "$HEADERS" | cut -d ' ' -f 2)
      location=$(grep -i '^location:' "$HEADERS" | cut -d ' ' -f 2 | tr -d '\r' || true)
      printf '%s\t%s\t%s\t%s\t%s\n' "$home" "$structure" "$path" "$status" "$location" >> "$OUT"
    done
  done
done
wc -l "$OUT"
