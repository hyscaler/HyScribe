#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records the features of a post type after add_post_type_support() and
# remove_post_type_support() from the PHP WordPress oracle
# (reference/default-install/php.sh up) into
# crates/hyscribe-ext/tests/golden/post-type-support.tsv. Writes nothing to
# the database.
set -euo pipefail

DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
OUT="$ROOT/crates/hyscribe-ext/tests/golden/post-type-support.tsv"

"$DOCKER" exec -i "$NAME" php < "$ROOT/reference/post-type-support/golden.php" > "$OUT"
wc -l "$OUT"
