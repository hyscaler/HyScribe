#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records the pages of a classic theme whose posts' blocks leave block
# supports styles (reference/classic-head/supports.sql, which it adds and
# deletes): the layout classes, and the core-block-supports and
# core-block-supports-duotone styles, which WordPress prints in a classic
# theme's footer and its template output buffer hoists into the head. The
# template (reference/classic-head/print.php) prints the_content(), the
# content filtered by hand, the_excerpt() or a sidebar with a block widget;
# the posts' feed is recorded after them. Into
# crates/hyscribe-http/tests/golden/classic-supports-<slug>.tsv:
#   page|feed<TAB>options<TAB>hex(path)<TAB>status<TAB>hex(body)
#   reference/classic-head/supports-golden.sh [slug]   (default twentytwentyone)
# The theme's own callbacks are off. As reference/classic-head/golden.sh: run
# reference/themes/pin.sh <slug> before php.sh up, which answers as
# http://127.0.0.1:8081 (HYSCRIBE_PHP_HOME), start from a fresh db.sh up and
# reset it after.
set -euo pipefail

SLUG="${1:-twentytwentyone}"
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
DB="${HYSCRIBE_DB_CONTAINER:-hyscribe-default-install-db}"
BASE="${HYSCRIBE_PHP_BASE:-http://127.0.0.1:${HYSCRIBE_PHP_PORT:-8081}}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
OUT="$ROOT/crates/hyscribe-http/tests/golden/classic-supports-$SLUG.tsv"
MU=/var/www/html/wp-content/mu-plugins
HEADERS=$(mktemp)
BODY=$(mktemp)
sql() { "$DOCKER" exec -i "$DB" mariadb -uroot -preference-only wordpress; }
cleanup() {
  rm -f "$HEADERS" "$BODY"
  echo "DELETE FROM wp_posts WHERE ID BETWEEN 973 AND 976;" | sql
  "$DOCKER" exec "$NAME" rm -rf "$MU/hyscribe-options.php" "$MU/hyscribe-head.php" "$MU/hyscribe-own.php" "$MU/hyscribe-supports.php" "$MU/hyscribe-head"
}
trap cleanup EXIT
"$DOCKER" exec "$NAME" mkdir -p "$MU/hyscribe-head"
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-options.php" < "$ROOT/reference/pages/options.php"
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-head.php" < "$ROOT/reference/classic-head/head.php"
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-own.php" < "$ROOT/reference/themes/own-callbacks.php"
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-supports.php" < "$ROOT/reference/classic-head/supports.php"
for page in page fatal blocks print; do
  "$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-head/$page.php" < "$ROOT/reference/classic-head/$page.php"
done
sql < "$ROOT/reference/classic-head/supports.sql"
: > "$OUT"
record() {
  local kind="$1" options="$2" path="$3" status
  curl -g -s -D "$HEADERS" -o "$BODY" -H "Host: 127.0.0.1:8081" -H "X-HyScribe-Options: $options" "$BASE$path"
  status=$(head -n 1 "$HEADERS" | cut -d ' ' -f 2)
  printf '%s\t%s\t%s\t%s\t%s\n' "$kind" "$options" "$(printf '%s' "$path" | xxd -p | tr -d '\n')" "$status" \
    "$(xxd -p < "$BODY" | tr -d '\n')" >> "$OUT"
}
THEME="_core=1&template=$SLUG&stylesheet=$SLUG"
for print in content filter; do
  for path in '/?p=973' '/?p=974' '/?p=975' '/?p=976' /; do
    record page "_print=$print&$THEME" "$path"
  done
done
record page "_print=excerpt&$THEME" /
# The footer sidebar with the Columns block of the first post as its widget.
WIDGETS=$("$DOCKER" exec -i "$NAME" php <<'PHP'
<?php
$columns = '<!-- wp:columns --><div class="wp-block-columns"><!-- wp:column --><div class="wp-block-column"></div><!-- /wp:column --></div><!-- /wp:columns -->';
echo http_build_query(
	array(
		'sidebars_widgets' => serialize( array( 'sidebar-1' => array( 'block-2' ), 'array_version' => 3 ) ),
		'widget_block'     => serialize( array( 2 => array( 'content' => $columns ), '_multiwidget' => 1 ) ),
	)
);
PHP
)
record page "_print=sidebar&$WIDGETS&$THEME" '/?p=1'
record feed "$THEME" '/?feed=rss2'
wc -l "$OUT"
