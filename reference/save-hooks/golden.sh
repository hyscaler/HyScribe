#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records the save actions PHP WordPress fires for each write of cases.php,
# as the plugin the test extension stands in for records them in its
# `saves` state, into crates/hyscribe-write/tests/golden/save-hooks.tsv, and
# for the REST API's saves of rest-cases.php, in short, into
# crates/hyscribe-http/tests/golden/rest-save-hooks.tsv.
# Needs reference/default-install/php.sh up over a fresh db.sh up; each case
# is rolled back, and the auto increment counters are reset after.
set -euo pipefail

DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
DIR=/tmp/hyscribe-save-hooks
cleanup() { "$DOCKER" exec "$NAME" rm -rf "$DIR"; }
trap cleanup EXIT
"$DOCKER" exec "$NAME" mkdir -p "$DIR"
for file in run.php cases.php rest-cases.php; do
  "$DOCKER" exec -i "$NAME" sh -c "cat > $DIR/$file" < "$ROOT/reference/save-hooks/$file"
done
"$DOCKER" exec -i "$NAME" sh -c "cat > $DIR/hyscribe-test.php" < "$ROOT/reference/plugins/hyscribe-test/hyscribe-test.php"
"$DOCKER" exec "$NAME" php "$DIR/run.php" > "$ROOT/crates/hyscribe-write/tests/golden/save-hooks.tsv"
echo "save-hooks: $(grep -vc '^#' "$ROOT/crates/hyscribe-write/tests/golden/save-hooks.tsv") lines"
REST="$ROOT/crates/hyscribe-http/tests/golden/rest-save-hooks.tsv"
"$DOCKER" exec "$NAME" php "$DIR/run.php" rest > "$REST"
echo "rest-save-hooks: $(grep -vc '^#' "$REST") lines"
