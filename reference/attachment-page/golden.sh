#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records the pages PHP answers for attachments, by ID and by name, with
# attachment pages off and on, over the default install with
# reference/attachment-edit/content.sql and reference/attachment-page/extra.sql,
# which it adds and deletes after, as
#   crates/hyscribe-http/tests/golden/attachment-pages.tsv:
#   options<TAB>hex(path and query)<TAB>status<TAB>location<TAB>hex(body)
# Options are reference/pages/options.php's; the last rows are under
# /%postname%/. It also records, into
#   crates/hyscribe-http/tests/golden/attachment-links.tsv:
#   options<TAB>ID<TAB>path of get_attachment_link()<TAB>status<TAB>location<TAB>attachment<TAB>404
# the link PHP gives each attachment (links.php) under four permalink
# structures with attachment pages off and on, and what PHP answers a visitor
# asking for that address (the location without the oracle's address): whether the page is an attachment's (`single-attachment`
# in its body classes) and whether it is the 404 page (`error404`). Page views write: the
# wp_navigation post php.sh up wrote is deleted first, so start from a fresh
# db.sh up with php.sh up, and take both down after.
set -euo pipefail

DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
DB="${HYSCRIBE_DB_CONTAINER:-hyscribe-default-install-db}"
BASE="${HYSCRIBE_PHP_BASE:-http://127.0.0.1:8081}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
OUT="$ROOT/crates/hyscribe-http/tests/golden/attachment-pages.tsv"
LINKS="$ROOT/crates/hyscribe-http/tests/golden/attachment-links.tsv"
MU=/var/www/html/wp-content/mu-plugins
TMP=$(mktemp)
HEADERS=$(mktemp)
sql() { "$DOCKER" exec -i "$DB" mariadb -uroot -preference-only wordpress; }
cleanup() {
  rm -f "$TMP" "$HEADERS"
  "$DOCKER" exec "$NAME" rm -f "$MU/hyscribe-options.php"
  echo "DELETE FROM wp_users WHERE ID IN (2, 3); DELETE FROM wp_usermeta WHERE umeta_id BETWEEN 801 AND 806;
    DELETE FROM wp_posts WHERE ID BETWEEN 801 AND 831 OR ID BETWEEN 9001 AND 9020;
    DELETE FROM wp_postmeta WHERE meta_id BETWEEN 801 AND 854 OR meta_id BETWEEN 9001 AND 9020;
    DELETE FROM wp_comments WHERE comment_ID = 801;" | sql
}
trap cleanup EXIT
"$DOCKER" exec "$NAME" mkdir -p "$MU"
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-options.php" < "$ROOT/reference/pages/options.php"
sql < "$ROOT/reference/attachment-edit/content.sql"
sql < "$ROOT/reference/attachment-page/extra.sql"
echo "DELETE FROM wp_posts WHERE post_type = 'wp_navigation'" | sql
curl -s -o /dev/null "$BASE/"
: > "$OUT"
record() {
  local options=$1 path=$2
  curl -g -s -D "$HEADERS" -o "$TMP" -H "X-HyScribe-Options: $options" "$BASE$path" > /dev/null
  local status location
  status=$(head -n 1 "$HEADERS" | cut -d ' ' -f 2)
  location=$(grep -i '^location:' "$HEADERS" | cut -d ' ' -f 2 | tr -d '\r' || true)
  printf '%s\t%s\t%s\t%s\t%s\n' "$options" "$(printf '%s' "$path" | xxd -p | tr -d '\n')" "$status" "$location" \
    "$(xxd -p "$TMP" | tr -d '\n')" >> "$OUT"
}
paths="12345"
for id in 801 802 803 804 805 806 807 808 809 810 811 812 813 814 815 816 817 818 819 820 821 822 823 824 825 826 828 829 830 \
  9001 9002 9003 9004 9005 9006 9007 9008; do
  paths="$paths $id"
done
for options in "" "wp_attachment_pages_enabled=1"; do
  for id in $paths; do
    record "$options" "/?attachment_id=$id"
  done
  record "$options" "/?attachment_id=801&x=y"
  record "$options" "/?attachment_id=802&preview=true"
  record "$options" "/?subpost_id=801"
  record "$options" "/?attachment_id=801&subpost_id=802"
  for path in '/?attachment=report' '/?attachment=twin' '/?attachment=nope' '/?attachment=a/report' '/?subpost=report' \
    '/?name=report&post_type=attachment' '/?name=twin&post_type=attachment' '/?name=nope&post_type=attachment' \
    '/?attachment=on-a-block' '/?attachment=orphan' '/?attachment=nowhere' '/?attachment=archive' '/?attachment=report&x=y'; do
    record "$options" "$path"
  done
  for id in 801 803 805 807 808 810 811 813 815 9002 9003 9004 9005 9015 9016; do
    record "$options" "/?p=$id"
  done
  for path in '/?p=801&x=y' '/?p=801&preview=true' '/?p=801&page=2' '/?p=801&post_type=attachment' \
    '/?p=807&post_type=attachment' '/?p=1&post_type=attachment' '/?p=801&post_type=attachment&feed=rss2' \
    '/?p=807&post_type=attachment&feed=rss2' '/?p=810.' '/?post_type=attachment&p=810.' \
    '/?p=-1&page_id=801' '/?page_id=801&post_type=attachment' '/?page_id=807&post_type=attachment' \
    '/?page_id=801' '/?page_id=803' '/?page_id=805' '/?page_id=807' '/?page_id=810' '/?page_id=811' \
    '/?page_id=813' '/?page_id=815' '/?page_id=9016'; do
    record "$options" "$path"
  done
done
for pages in 0 1; do
  options="permalink_structure=%2F%25postname%25%2F&wp_attachment_pages_enabled=$pages"
  for id in 801 802 9002 9003 9004 9005 9007 9011 9013 9015 9016; do
    record "$options" "/?attachment_id=$id"
  done
  record "$options" "/?attachment_id=801&x=y"
  record "$options" "/?attachment_id=9016&x=y"
  record "$options" "/?attachment=report"
  for id in 801 803 805 807 810 811 813 815 9002 9003 9004 9005 9015 9016; do
    record "$options" "/?p=$id"
  done
  for path in '/?p=801&x=y' '/?p=1&post_type=attachment' '/?p=801&post_type=attachment' \
    '/?p=807&post_type=attachment' '/?p=9005&post_type=attachment' '/?page_id=801' \
    '/?page_id=801&post_type=attachment' '/?page_id=807&post_type=attachment' '/?page_id=807' \
    '/?page_id=9016'; do
    record "$options" "$path"
  done
done
record "$options" "/sample-page/photo-on-page/"
wc -l "$OUT"
: > "$LINKS"
ids="801 802 803 805 807 9002 9005 9007 9011 9012 9013 9014 9015 9016 9017"
for structure in '' '%2F%25postname%25%2F' '%2Fblog%2F%25postname%25%2F' '%2F%25year%25%2F%25monthnum%25%2F%25postname%25%2F'; do
  for pages in 0 1; do
    options="wp_attachment_pages_enabled=$pages"
    [ -z "$structure" ] || options="permalink_structure=$structure&$options"
    "$DOCKER" exec -i -e HYSCRIBE_LINK_OPTIONS="$options" -e HYSCRIBE_LINK_IDS="$ids" "$NAME" php /dev/stdin \
      < "$ROOT/reference/attachment-page/links.php" | while IFS=$'\t' read -r id link; do
      path="/${link#http*://*/}"
      curl -g -s -D "$HEADERS" -o "$TMP" -H "X-HyScribe-Options: $options" "$BASE$path" > /dev/null
      status=$(head -n 1 "$HEADERS" | cut -d ' ' -f 2)
      location=$(grep -i '^location:' "$HEADERS" | cut -d ' ' -f 2 | tr -d '\r' | sed 's#^http://127\.0\.0\.1:[0-9]*##' || true)
      printf '%s\t%s\t%s\t%s\t%s\t%s\t%s\n' "$options" "$id" "$path" "$status" "$location" \
        "$(grep -c 'single-attachment' "$TMP" || true)" "$(grep -c 'error404' "$TMP" || true)" >> "$LINKS"
    done
  done
done
wc -l "$LINKS"
