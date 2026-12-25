#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records what a classic theme's wp_head() prints for the site's Additional
# CSS, as reference/classic-head/golden.sh records the head: Twenty
# Twenty-One with its own callbacks taken off, over the custom_css posts of
# reference/pages/custom-css.sql, which it adds and deletes after. Each line
# of reference/custom-css/classic.list is the options of a state (the theme
# mod custom_css_post_id); each is requested for / and
# /?p=1. Into crates/hyscribe-http/tests/golden/classic-css-<slug>.tsv:
#   page<TAB>options<TAB>hex(path)<TAB>status<TAB>hex(body)
# Run reference/themes/pin.sh twentytwentyone before php.sh up; start from a
# fresh db.sh up and reset it after (the head writes the theme mod).
#   reference/custom-css/classic-golden.sh [slug]   (default twentytwentyone)
set -euo pipefail

SLUG="${1:-twentytwentyone}"
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
DB="${HYSCRIBE_DB_CONTAINER:-hyscribe-default-install-db}"
BASE="${HYSCRIBE_PHP_BASE:-http://127.0.0.1:8081}"
PORT="${HYSCRIBE_PHP_PORT:-8081}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
OUT="$ROOT/crates/hyscribe-http/tests/golden/classic-css-$SLUG.tsv"
MU=/var/www/html/wp-content/mu-plugins
HEADERS=$(mktemp)
BODY=$(mktemp)
sql() { "$DOCKER" exec -i "$DB" mariadb -uroot -preference-only wordpress; }
cleanup() {
  rm -f "$HEADERS" "$BODY"
  echo "DELETE FROM wp_posts WHERE post_type = 'custom_css';" | sql
  "$DOCKER" exec "$NAME" rm -rf "$MU/hyscribe-options.php" "$MU/hyscribe-head.php" "$MU/hyscribe-own.php" "$MU/hyscribe-head"
}
trap cleanup EXIT
"$DOCKER" exec "$NAME" mkdir -p "$MU/hyscribe-head"
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-options.php" < "$ROOT/reference/pages/options.php"
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-head.php" < "$ROOT/reference/classic-head/head.php"
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-own.php" < "$ROOT/reference/themes/own-callbacks.php"
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-head/page.php" < "$ROOT/reference/classic-head/page.php"
sql < "$ROOT/reference/pages/custom-css.sql"
: > "$OUT"
THEME="_css=1&_core=1&template=$SLUG&stylesheet=$SLUG"
while IFS= read -r options; do
  for path in / '/?p=1'; do
    options="$THEME${options:+&$options}"
    curl -g -s -D "$HEADERS" -o "$BODY" --connect-to "127.0.0.1:8081:127.0.0.1:$PORT" -H "X-HyScribe-Options: $options" "$BASE$path"
    status=$(head -n 1 "$HEADERS" | cut -d ' ' -f 2)
    printf 'page\t%s\t%s\t%s\t%s\n' "$options" "$(printf '%s' "$path" | xxd -p | tr -d '\n')" "$status" \
      "$(xxd -p < "$BODY" | tr -d '\n')" >> "$OUT"
    options=${options#"$THEME"}
    options=${options#&}
  done
done < "$ROOT/reference/custom-css/classic.list"
wc -l "$OUT"
