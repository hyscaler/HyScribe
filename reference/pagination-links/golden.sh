#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records the page links PHP prints, under pretty permalinks, on the pages
# of the Theme Test Data fixture: the query pagination block's previous,
# numbers and next links, and the canonical, next and prev link tags, as
# crates/hyscribe-http/tests/golden/pagination-links.tsv:
#   options<TAB>hex(path and query)<TAB>status<TAB>location<TAB>SHA-256 of the addresses
# where the addresses are links.py's output (the home page, the posts
# page, category, tag, author, date, search and post type archives, and the
# page of reference/pagination-links/content.sql, whose query keeps its own
# `query-7-page` argument), the permalink structures with and without a
# trailing slash, with an /index.php/ prefix, and a site in a /blog folder.
# The addresses themselves are kept in target/pages/pagination-links.tsv.
#   HYSCRIBE_PHP_DB=wordpress_saves reference/default-install/php.sh up
#   over the fixture loaded into wordpress_saves with reference/pages/ttd-ties.sql
#   (as the Rust test loads it), and reference/pagination-links/content.sql
#   added here. Page views write: start from a fresh db.sh up.
set -euo pipefail

DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
DB="${HYSCRIBE_DB_CONTAINER:-hyscribe-default-install-db}"
BASE="${HYSCRIBE_PHP_BASE:-http://127.0.0.1:${HYSCRIBE_PHP_PORT:-8081}}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
OUT="$ROOT/crates/hyscribe-http/tests/golden/pagination-links.tsv"
RAW="$ROOT/target/pages/pagination-links.tsv"
DUMP="$ROOT/target/fixtures/theme-test-data/7.2-twentytwentyfive/database.sql"
MU=/var/www/html/wp-content/mu-plugins
TMP=$(mktemp)
HEADERS=$(mktemp)
LIST=$(mktemp)
cleanup() {
  rm -f "$TMP" "$HEADERS" "$LIST"
  "$DOCKER" exec "$NAME" rm -f "$MU/hyscribe-options.php"
}
trap cleanup EXIT
sql() { "$DOCKER" exec -i "$DB" mariadb -uroot -preference-only -N -B wordpress_saves -e "$1"; }
cat "$DUMP" "$ROOT/reference/pages/ttd-ties.sql" "$ROOT/reference/pagination-links/content.sql" |
  "$DOCKER" exec -i "$DB" mariadb -uroot -preference-only wordpress_saves
sql "DELETE FROM wp_posts WHERE post_type = 'wp_navigation'"
"$DOCKER" exec "$NAME" mkdir -p "$MU"
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-options.php" < "$ROOT/reference/pages/options.php"

PER_PAGE=$(sql "SELECT option_value FROM wp_options WHERE option_name = 'posts_per_page'")
POSTS="post_type = 'post' AND post_status = 'publish'"
SLUG="REGEXP '^[a-z0-9-]+\$'"
FOLDER='home=http%3A%2F%2F127.0.0.1%3A8081%2Fblog&siteurl=http%3A%2F%2F127.0.0.1%3A8081%2Fblog'
# The structures: with and without the trailing slash, under /index.php/,
# with dates, and in a folder.
STRUCTURES=(
  'permalink_structure=%2F%25postname%25%2F|'
  'permalink_structure=%2F%25postname%25|'
  'permalink_structure=%2Findex.php%2F%25postname%25%2F|'
  'permalink_structure=%2F%25year%25%2F%25monthnum%25%2F%25postname%25%2F|'
  "permalink_structure=%2F%25postname%25%2F&$FOLDER|/blog"
  "permalink_structure=%2Findex.php%2F%25postname%25%2F&$FOLDER|/blog"
  'permalink_structure=%2F%25postname%25%2F&category_base=topics&tag_base=labels|'
)
# Every page of a listing of $2 posts, under prefix $1.
paged() {
  printf '%s\n' "$1"
  local page last=$(((${2} + PER_PAGE - 1) / PER_PAGE))
  for ((page = 2; page <= last; page++)); do
    printf '%s/page/%s/\n' "${1%/}" "$page"
  done
}
# The archives of a setup whose category and tag bases are $1 and $2.
archives() {
  paged / "$(sql "SELECT COUNT(*) FROM wp_posts WHERE $POSTS")"
  sql "SELECT t.slug, tt.count FROM wp_terms t JOIN wp_term_taxonomy tt USING (term_id) WHERE tt.taxonomy = 'category' AND t.slug $SLUG ORDER BY t.term_id" |
    while read -r slug count; do paged "/$1/$slug/" "$count"; done
  sql "SELECT t.slug, tt.count FROM wp_terms t JOIN wp_term_taxonomy tt USING (term_id) WHERE tt.taxonomy = 'post_tag' AND t.slug $SLUG ORDER BY t.term_id" |
    while read -r slug count; do paged "/$2/$slug/" "$count"; done
  sql "SELECT user_nicename, (SELECT COUNT(*) FROM wp_posts WHERE $POSTS AND post_author = u.ID) FROM wp_users u WHERE user_nicename $SLUG ORDER BY ID" |
    while read -r name count; do paged "/author/$name/" "$count"; done
  for format in '%Y' '%Y/%m' '%Y/%m/%d'; do
    sql "SELECT DATE_FORMAT(post_date, '$format'), COUNT(*) FROM wp_posts WHERE $POSTS GROUP BY 1 ORDER BY 1" |
      while read -r date count; do paged "/$date/" "$count"; done
  done
  paged /search/lorem/ 30
  paged /search/a/ 80
  printf '%s\n' '/?s=a' '/?s=a&paged=2' '/?s=a&paged=3' '/page/2/?x=1&y%5B%5D=2' \
    '/own-pages/' '/own-pages/?query-7-page=2' '/own-pages/?query-7-page=3&x=1' '/own-pages/?query-7-page=99'
}
mkdir -p "$(dirname "$RAW")"
: > "$OUT"
: > "$RAW"
curl -s -o /dev/null -H "Host: 127.0.0.1:8081" "$BASE/"
for setup in "${STRUCTURES[@]}"; do
  options=${setup%%|*}
  folder=${setup#*|}
  # Under /index.php/ the structure's prefix is part of every address.
  index=
  case $options in *%2Findex.php%2F*) index=/index.php ;; esac
  category=category tag=tag
  case $options in *category_base=*) category=topics tag=labels ;; esac
  archives "$category" "$tag" | sort -u -o "$LIST"
  while IFS= read -r path; do
    # Without the structure's trailing slash PHP redirects to the address without it.
    if [ "$options" = 'permalink_structure=%2F%25postname%25' ]; then
      case $path in / | *\?*) ;; */) path=${path%/} ;; esac
    fi
    # A path with a query keeps it after the folder and the index file.
    case $path in
      /\?*) full="$folder$index/${path#/}" ;;
      *) full="$folder$index$path" ;;
    esac
    curl -g -s -D "$HEADERS" -o "$TMP" -H "Host: 127.0.0.1:8081" -H "X-HyScribe-Options: $options" "$BASE$full" > /dev/null
    status=$(head -n 1 "$HEADERS" | cut -d ' ' -f 2)
    location=$(grep -i '^location:' "$HEADERS" | cut -d ' ' -f 2 | tr -d '\r' || true)
    links=$(python3 -I "$ROOT/reference/pagination-links/links.py" "$TMP")
    key=$(printf '%s' "$full" | xxd -p | tr -d '\n')
    hash=$(printf '%s\n' "$links" | sha256sum | cut -d ' ' -f 1)
    printf '%s\t%s\t%s\t%s\t%s\n' "$options" "$key" "$status" "$location" "$hash" >> "$OUT"
    printf '%s\t%s\t%s\t%s\t%s\n' "$options" "$full" "$status" "$location" "$(printf '%s' "$links" | tr '\n' ' ')" >> "$RAW"
  done < "$LIST"
done
wc -l "$OUT"
