#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records the excerpts of reference/package-themes/excerpts.sql, cut and ended
# by Twenty Twenty-One's `excerpt_more`, where no template of the theme prints
# them: the REST API, the feeds and the embed. One row each, into
# crates/hyscribe-http/tests/golden/package-excerpts.tsv:
#   request<TAB>excerpts, as a JSON array
# Run by reference/package-themes/golden.sh; its content and the active theme
# stay, so reset the database after.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
DB="${HYSCRIBE_DB_CONTAINER:-hyscribe-default-install-db}"
BASE="${HYSCRIBE_PHP_URL:-http://127.0.0.1:8081}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
OUT="$ROOT/crates/hyscribe-http/tests/golden/package-excerpts.tsv"
{
  cat "$ROOT/reference/package-themes/excerpts.sql"
  echo "UPDATE wp_options SET option_value = 'twentytwentyone' WHERE option_name IN ('template', 'stylesheet');"
} | "$DOCKER" exec -i "$DB" mariadb -uwordpress -preference-only wordpress
: > "$OUT"
record() {
  curl -sf -H "Host: ${HYSCRIBE_PHP_HOST:-127.0.0.1:8081}" "$BASE$1" | php -r '
    $page = stream_get_contents( STDIN );
    $json = json_decode( $page, true );
    if ( is_array( $json ) ) {
      $found = array_map( fn( $post ) => $post["excerpt"]["rendered"], $json );
    } else {
      preg_match_all( $argv[2], $page, $found );
      $found = $found[1];
    }
    count( $found ) or exit( 1 );
    echo $argv[1], "\t", json_encode( $found, JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE ), "\n";
  ' "$1" "${2:-//}" >> "$OUT"
}
record '/?rest_route=/wp/v2/posts&include=901,902'
record '/?feed=rss2' '#<item>.*?<description><!\[CDATA\[(.*?)\]\]>#s'
record '/?feed=atom' '#<summary type="html"><!\[CDATA\[(.*?)\]\]>#s'
record '/?p=901&embed=true' '#<div class="wp-embed-excerpt">(.*?)</div>#s'
wc -l "$OUT"
