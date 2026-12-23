#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records the posts and comment feeds of the PHP oracle with a site icon,
# from reference/site-icon/content.sql, which it adds and deletes after, as
# crates/hyscribe-render/tests/golden/feed-icon.tsv:
#   site_icon option<TAB>path<TAB>hex(feed)
# (an option of - sets 0, none). Start from a fresh db.sh up, then
# php.sh up, and take both down after.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
DB="${HYSCRIBE_DB_CONTAINER:-hyscribe-default-install-db}"
BASE="${HYSCRIBE_PHP_BASE:-http://127.0.0.1:8081}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
OUT="$ROOT/crates/hyscribe-render/tests/golden/feed-icon.tsv"
sql() { "$DOCKER" exec -i "$DB" mariadb -uroot -preference-only wordpress; }
cleanup() {
  echo "DELETE FROM wp_posts WHERE ID BETWEEN 951 AND 954; DELETE FROM wp_postmeta WHERE meta_id BETWEEN 951 AND 958; UPDATE wp_options SET option_value = '0' WHERE option_name = 'site_icon';" | sql
}
trap cleanup EXIT
sql < "$ROOT/reference/site-icon/content.sql"
: > "$OUT"
for icon in 951 952 953 954 -; do
  value=$icon
  [ "$icon" = - ] && value=0
  echo "INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('site_icon', '$value', 'yes') ON DUPLICATE KEY UPDATE option_value = '$value';" | sql
  for path in '/?feed=rss2' '/?feed=rss2&p=1' '/?feed=rss2&cat=999' '/?feed=rss2&p=999' '/?feed=comments-rss2' '/?feed=atom' '/?feed=atom&cat=999' '/?feed=atom&p=1' '/?feed=comments-atom' '/?feed=rdf' '/?feed=rss'; do
    printf '%s\t%s\t%s\n' "$icon" "$path" "$(curl -sf "$BASE$path" | xxd -p | tr -d '\n')" >> "$OUT"
  done
done
wc -l "$OUT"
