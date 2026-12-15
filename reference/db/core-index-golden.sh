#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records SHOW CREATE TABLE of wp_comments before and after a plugin adds
# the test extension's declared core indexes with ALTER TABLE, again, and
# after it drops them (ADR 0003's amendment), into
# crates/hyscribe-db/tests/golden/core-index.tsv, or core-index-mysql.tsv
# over db.sh's MySQL (HYSCRIBE_DB_ENGINE=mysql). Needs php.sh up over a
# fresh db.sh up; it leaves wp_comments as it found it.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
OUT="$ROOT/crates/hyscribe-db/tests/golden/core-index.tsv"
[ "${HYSCRIBE_DB_ENGINE:-mariadb}" = mysql ] && OUT="${OUT%.tsv}-mysql.tsv"
"$DOCKER" exec -i "$NAME" php /dev/stdin < "$ROOT/reference/db/core-index-golden.php" > "$OUT"
wc -l "$OUT"
