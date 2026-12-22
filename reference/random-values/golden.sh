#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records reference/random-values/golden.php in the oracle's image (no database)
# into crates/hyscribe-auth/tests/golden/random.tsv.
#   reference/random-values/golden.sh
set -euo pipefail

DOCKER="${DOCKER:-docker}"
IMAGE="${WORDPRESS_IMAGE:-wordpress:7.2-php8.4-apache}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
"$DOCKER" run --rm -i "$IMAGE" php /dev/stdin /usr/src/wordpress \
  < "$ROOT/reference/random-values/golden.php" > "$ROOT/crates/hyscribe-auth/tests/golden/random.tsv"
