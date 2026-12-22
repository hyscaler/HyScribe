#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records what PHP leaves of the indexes of reference/db/indexes.list on
# WordPress's tables, added and dropped as a plugin does it, into
# crates/hyscribe-db/tests/golden/indexes.tsv. Needs php.sh up over a fresh
# db.sh up; it drops what it adds.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
OUT="$ROOT/crates/hyscribe-db/tests/golden/indexes.tsv"
"$DOCKER" exec -i "$NAME" sh -c 'cat > /tmp/hyscribe-indexes.list' < "$ROOT/reference/db/indexes.list"
"$DOCKER" exec -i "$NAME" php /dev/stdin /tmp/hyscribe-indexes.list < "$ROOT/reference/db/indexes-golden.php" > "$OUT"
"$DOCKER" exec "$NAME" rm -f /tmp/hyscribe-indexes.list
wc -l "$OUT"
