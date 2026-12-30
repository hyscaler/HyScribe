#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records PHP's wp_get_attachment_image() of an image with a medium size, as
# the front end and the media list ask for it, under each of six filters
# (wp_get_attachment_image_src, wp_calculate_image_srcset_meta,
# max_srcset_image_width, wp_calculate_image_srcset, wp_calculate_image_sizes
# and wp_img_tag_add_auto_sizes) answering with a change, false or nonsense
# (images.php), into crates/hyscribe-render/tests/golden/attachment-filters.tsv:
#   context<TAB>hook<TAB>case<TAB>hex(html)
# Needs reference/default-install/php.sh up over a fresh db.sh up; it adds
# an attachment and deletes it.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
OUT="${1:-$ROOT/crates/hyscribe-render/tests/golden/attachment-filters.tsv}"
"$DOCKER" exec -i "$NAME" php -d display_errors=0 < "$ROOT/reference/front-gaps/images.php" > "$OUT"
wc -l "$OUT"
