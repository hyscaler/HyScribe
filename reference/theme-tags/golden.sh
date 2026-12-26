#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records the template tags the host answers for a classic theme (ADR 0023)
# as PHP answers them where its template loader has picked the template, for
# each request of reference/pages/default.list with the theme active, into
# crates/hyscribe-http/tests/golden/theme-tags-<slug>.tsv:
#   page<TAB>options<TAB>hex(path)<TAB>status
#   tag<TAB>name<TAB>hex(value)            the lines of reference/theme-tags/tags.php
# once over the default install, then with reference/theme-tags/content.sql
# (a custom logo, two menus, a featured image of 1500 by 1000 pixels, a tag, two more comments, a
# pingback and a trackback on the first post, an untitled post in pages, a
# password protected one and a description for the default category), which
# it adds and deletes after; those
# requests carry the option _tags=content, which is no option; then the
# author archives of reference/theme-tags/authors.list over the users and
# posts of reference/pages/authors.sql, added and deleted after, whose
# requests carry _tags=authors; then a post that asks for a password, with a
# comment (reference/theme-tags/protected.sql), whose requests carry
# _tags=protected; then a post with a gallery and three images, and their
# attachment pages (reference/theme-tags/media.sql, media.list; _tags=media);
# then pages in levels (reference/theme-tags/pages.sql),
# whose requests carry _tags=pages; then paging under /index.php/ permalinks:
# six posts of which five in a category, four comments on one
# (reference/theme-tags/paging.sql, paging.list; _tags=paging), and the lists
# a visitor's orderby and order give (ordering.list, over the same posts).
#   reference/theme-tags/golden.sh [slug]   (default hello-elementor)
# With `more` in place of the slug, records the calls of
# reference/theme-tags/more.list with their arguments, in the state each of
# its pages sets up, for Hello Elementor over media.sql and more.sql, into
# theme-tags-more.tsv (more.php).
# With `author`, the calls of reference/theme-tags/author.list, for Twenty
# Twenty-One over reference/pages/authors.sql, into theme-tags-author.tsv.
# With `lists`, the calls of reference/theme-tags/lists.list (the page lists,
# the archives of a post type and the avatars, by their arguments), for the
# bare classic theme of reference/appearance/classic, put in the container for
# the run, over pages.sql and reference/pages/authors.sql, into
# theme-tags-lists.tsv; no pinned theme is needed.
# With `ports`, the calls of reference/theme-tags/ports.list, for Twenty
# Twenty-One over media.sql, protected.sql and ports.sql, into
# theme-tags-ports.tsv.
# With `classes`, the calls of reference/theme-tags/classes.list (body_class()
# with classes, is_author() naming an author), for the same bare theme over
# reference/pages/authors.sql, into theme-tags-classes.tsv.
# HYSCRIBE_PHP_HOST names the host the requests ask for (127.0.0.1:8081 on a
# private port, where PHP answers as its home address says).
# The theme is active through the options of each request
# (reference/pages/options.php); the plugins, reference/themes/own-callbacks.php
# among them, are must-use plugins for the run, removed after. Needs reference/themes/pin.sh <slug> before php.sh up;
# start from a fresh db.sh up (page views write) and reset it after.
set -euo pipefail

RECORD="${1:-hello-elementor}"
SLUG="$RECORD"
PLUGIN=tags.php
if [ "$RECORD" = more ]; then
  SLUG=hello-elementor
  PLUGIN=more.php
elif [ "$RECORD" = lists ] || [ "$RECORD" = classes ]; then
  SLUG=hyscribe-classic-fixture
  PLUGIN=more.php
elif [ "$RECORD" = author ] || [ "$RECORD" = ports ]; then
  SLUG=twentytwentyone
  PLUGIN=more.php
fi
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
DB="${HYSCRIBE_DB_CONTAINER:-hyscribe-default-install-db}"
BASE="${HYSCRIBE_PHP_BASE:-http://127.0.0.1:${HYSCRIBE_PHP_PORT:-8081}}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
OUT="$ROOT/crates/hyscribe-http/tests/golden/theme-tags-$RECORD.tsv"
MU=/var/www/html/wp-content/mu-plugins
THEME=/var/www/html/wp-content/themes/$SLUG
HOSTH=()
[ -z "${HYSCRIBE_PHP_HOST:-}" ] || HOSTH=(-H "Host: $HYSCRIBE_PHP_HOST")
HEADERS=$(mktemp)
BODY=$(mktemp)
sql() { "$DOCKER" exec -i "$DB" mariadb -uroot -preference-only wordpress; }
remove() {
  echo "DELETE FROM wp_posts WHERE ID BETWEEN 961 AND 966; DELETE FROM wp_comments WHERE comment_ID BETWEEN 961 AND 964; DELETE FROM wp_postmeta WHERE meta_id BETWEEN 961 AND 981;
    DELETE FROM wp_terms WHERE term_id IN (961, 962, 963); DELETE FROM wp_term_taxonomy WHERE term_taxonomy_id IN (961, 962, 963);
    DELETE FROM wp_term_relationships WHERE term_taxonomy_id IN (961, 962, 963) OR object_id IN (964, 965); DELETE FROM wp_options WHERE option_id IN (961, 962);
    DELETE FROM wp_posts WHERE ID BETWEEN 780 AND 787; DELETE FROM wp_postmeta WHERE meta_id BETWEEN 780 AND 784; DELETE FROM wp_terms WHERE term_id BETWEEN 781 AND 784;
    DELETE FROM wp_term_taxonomy WHERE term_taxonomy_id BETWEEN 791 AND 794; DELETE FROM wp_term_relationships WHERE term_taxonomy_id BETWEEN 791 AND 794;
    DELETE FROM wp_users WHERE ID BETWEEN 750 AND 752; DELETE FROM wp_usermeta WHERE umeta_id BETWEEN 750 AND 761;
    DELETE FROM wp_posts WHERE ID BETWEEN 750 AND 757; DELETE FROM wp_posts WHERE ID = 965 OR ID BETWEEN 970 AND 974 OR ID BETWEEN 980 AND 983; DELETE FROM wp_postmeta WHERE meta_id BETWEEN 985 AND 990; UPDATE wp_options SET option_value = '0' WHERE option_name = 'wp_attachment_pages_enabled'; DELETE FROM wp_comments WHERE comment_ID = 963; UPDATE wp_term_taxonomy SET description = '' WHERE term_taxonomy_id = 1;
    DELETE FROM wp_posts WHERE ID BETWEEN 1101 AND 1106; DELETE FROM wp_comments WHERE comment_ID BETWEEN 1101 AND 1104;
    DELETE FROM wp_terms WHERE term_id = 1101; DELETE FROM wp_term_taxonomy WHERE term_taxonomy_id = 1101;
    DELETE FROM wp_term_relationships WHERE object_id BETWEEN 1101 AND 1106;
    UPDATE wp_term_taxonomy SET count = 1 WHERE term_taxonomy_id = 1;" | sql
}
cleanup() {
  rm -f "$HEADERS" "$BODY"
  remove
  "$DOCKER" exec "$NAME" rm -f "$MU/hyscribe-options.php" "$MU/hyscribe-tags.php" "$MU/hyscribe-own.php" "$MU/hyscribe-more.list"
  [ "$SLUG" != hyscribe-classic-fixture ] || "$DOCKER" exec "$NAME" rm -rf "$THEME"
}
trap cleanup EXIT
"$DOCKER" exec "$NAME" mkdir -p "$MU"
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-options.php" < "$ROOT/reference/pages/options.php"
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-tags.php" < "$ROOT/reference/theme-tags/$PLUGIN"
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-own.php" < "$ROOT/reference/themes/own-callbacks.php"
: > "$OUT"
record() {
  local theme="$1" list="$2" line options path status
  while IFS= read -r line; do
    # Not by `read`, which drops a leading tab, and so empty options.
    options=${line%%$'\t'*}
    path=${line#*$'\t'}
    options="$theme${options:+&$options}"
    curl -g -s -D "$HEADERS" -o "$BODY" -H "X-HyScribe-Options: $options" "${HOSTH[@]}" "$BASE$path"
    status=$(head -n 1 "$HEADERS" | cut -d ' ' -f 2)
    printf 'page\t%s\t%s\t%s\n' "$options" "$(printf '%s' "$path" | xxd -p | tr -d '\n')" "$status" >> "$OUT"
    # Only a page the loader reached prints the tags.
    if [ "$status" = 200 ] || [ "$status" = 404 ]; then
      grep '^hyscribe-tag' "$BODY" | sed 's/^hyscribe-tag/tag/' >> "$OUT" || true
    fi
  done < "$list"
}
if [ "$PLUGIN" = more.php ]; then
  LIST="$ROOT/reference/theme-tags/$RECORD.list"
  "$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-more.list" < "$LIST"
  if [ "$RECORD" = author ]; then
    sql < "$ROOT/reference/pages/authors.sql"
  elif [ "$SLUG" = hyscribe-classic-fixture ]; then
    "$DOCKER" cp "$ROOT/reference/appearance/classic/$SLUG" "$NAME:$THEME" >/dev/null
    sql < "$ROOT/reference/pages/authors.sql"
    [ "$RECORD" = classes ] || sql < "$ROOT/reference/theme-tags/pages.sql"
  else
    sql < "$ROOT/reference/theme-tags/media.sql"
    [ "$RECORD" = more ] || sql < "$ROOT/reference/theme-tags/protected.sql"
    sql < "$ROOT/reference/theme-tags/$RECORD.sql"
  fi
  PAGES=$(mktemp)
  awk -F '\t' '$1 == "page" { printf "_case=%d\t%s\n", ++n, $2 }' "$LIST" > "$PAGES"
  record "_tags=$RECORD&template=$SLUG&stylesheet=$SLUG" "$PAGES"
  rm -f "$PAGES"
  wc -l "$OUT"
  exit
fi
record "template=$SLUG&stylesheet=$SLUG" "$ROOT/reference/pages/default.list"
sql < "$ROOT/reference/theme-tags/content.sql"
record "_tags=content&template=$SLUG&stylesheet=$SLUG" "$ROOT/reference/pages/default.list"
remove
sql < "$ROOT/reference/pages/authors.sql"
record "_tags=authors&template=$SLUG&stylesheet=$SLUG" "$ROOT/reference/theme-tags/authors.list"
remove
sql < "$ROOT/reference/theme-tags/protected.sql"
record "_tags=protected&template=$SLUG&stylesheet=$SLUG" "$ROOT/reference/theme-tags/protected.list"
remove
sql < "$ROOT/reference/theme-tags/pages.sql"
record "_tags=pages&template=$SLUG&stylesheet=$SLUG" "$ROOT/reference/theme-tags/pages.list"
remove
sql < "$ROOT/reference/theme-tags/paging.sql"
record "_tags=paging&template=$SLUG&stylesheet=$SLUG" "$ROOT/reference/theme-tags/paging.list"
record "_tags=paging&template=$SLUG&stylesheet=$SLUG" "$ROOT/reference/theme-tags/ordering.list"
remove
sql < "$ROOT/reference/theme-tags/media.sql"
record "_tags=media&template=$SLUG&stylesheet=$SLUG" "$ROOT/reference/theme-tags/media.list"
wc -l "$OUT"
