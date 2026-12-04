#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records wp_is_json_media_type() of the oracle's WordPress for each media
# type of reference/json-media/cases.list, as
# crates/hyscribe-rest/tests/golden/json-media.tsv:
#   hex(media type)<TAB>1 or 0
# Needs only the image: no database, nothing written but the golden.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
IMAGE="${WORDPRESS_IMAGE:-wordpress:7.1.5-php8.4-apache}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
OUT="$ROOT/crates/hyscribe-rest/tests/golden/json-media.tsv"
grep -v '^#' "$ROOT/reference/json-media/cases.list" | "$DOCKER" run --rm -i "$IMAGE" php -r '
  require "/usr/src/wordpress/wp-includes/load.php";
  while ( false !== ( $line = fgets( STDIN ) ) ) {
    $media = stripcslashes( rtrim( $line, "\n" ) );
    echo bin2hex( $media ), "\t", wp_is_json_media_type( $media ) ? 1 : 0, "\n";
  }' > "$OUT"
wc -l "$OUT"
