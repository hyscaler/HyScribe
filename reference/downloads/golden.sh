#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records the files the plugin the test extension stands in for
# (reference/plugins/hyscribe-test) sends from the uploads folder
# ext_downloads as a shop's download handler sends them (its headers, one
# Range read as the handler reads it, 206 and 416 answers), to a visitor,
# the requests of requests.list, into
# crates/hyscribe-http/tests/golden/extension-downloads.tsv:
#   case<TAB>range<TAB>status<TAB>Content-Type<TAB>Content-Disposition<TAB>Content-Length<TAB>Content-Range<TAB>Accept-Ranges<TAB>Cache-Control<TAB>Expires<TAB>X-Robots-Tag<TAB>Content-Description<TAB>Content-Transfer-Encoding<TAB>sha256 of the body (none for a page of wp_die())
# The files are made here and removed after, and the plugin is a must-use
# plugin with cron off for the run. The bytes are those the test builds
# (a.pdf, a.unknown, empty.txt, 2026/12/deep.txt, big.bin of 9 MiB and 17
# bytes of (n * 31 mod 251)). Needs php.sh up over a fresh db.sh up and python3.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
BASE="${HYSCRIBE_PHP_URL:-http://127.0.0.1:${HYSCRIBE_PHP_PORT:-8081}}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
HERE="$ROOT/reference/downloads"
OUT="$ROOT/crates/hyscribe-http/tests/golden/extension-downloads.tsv"
MU=/var/www/html/wp-content/mu-plugins
DIR=/var/www/html/wp-content/uploads/ext_downloads
TMP=$(mktemp)
cleanup() {
  rm -f "$TMP" "$TMP.h"
  "$DOCKER" exec "$NAME" rm -rf "$MU/hyscribe-downloads.php" "$MU/hyscribe-test" "$DIR"
}
trap cleanup EXIT
put() { "$DOCKER" exec -i "$NAME" sh -c "mkdir -p \"\$(dirname $1)\" && cat > $1 && chmod 644 $1 && chown -R www-data: $DIR"; }
printf '0123456789abcdefghij' | put "$DIR/a.pdf"
printf 'x' | put "$DIR/a.unknown"
printf '' | put "$DIR/empty.txt"
printf 'deep file\n' | put "$DIR/2026/12/deep.txt"
python3 -c 'import sys; n = (9 << 20) + 17; sys.stdout.buffer.write(bytes((i * 31 % 251) for i in range(n)))' | put "$DIR/big.bin"
"$DOCKER" exec "$NAME" mkdir -p "$MU/hyscribe-test"
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-test/hyscribe-test.php" < "$ROOT/reference/plugins/hyscribe-test/hyscribe-test.php"
printf '<?php\ndefine( "DISABLE_WP_CRON", true );\nrequire __DIR__ . "/hyscribe-test/hyscribe-test.php";\n' |
  "$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-downloads.php"
# Apache's opcache looks for a changed file every two seconds.
sleep 3
header() { grep -i "^$1:" "$TMP.h" | head -1 | cut -d' ' -f2- | tr -d '\r' || true; }
: > "$OUT"
grep -v '^#' "$HERE/requests.list" | while IFS=$'\t' read -r case range; do
  : > "$TMP"
  : > "$TMP.h"
  if [ -n "$range" ]; then
    curl -s -H "Range: $range" -o "$TMP" -D "$TMP.h" "$BASE/?ext_file=$case"
  else
    curl -s -o "$TMP" -D "$TMP.h" "$BASE/?ext_file=$case"
  fi
  status=$(head -1 "$TMP.h" | cut -d' ' -f2)
  sum=$(sha256sum "$TMP" | cut -d' ' -f1)
  case "$status" in 200 | 206 | 416) ;; *) sum= ;; esac
  printf '%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\n' "$case" "$range" "$status" \
    "$(header Content-Type)" "$(header Content-Disposition)" "$(header Content-Length)" \
    "$(header Content-Range)" "$(header Accept-Ranges)" "$(header Cache-Control)" "$(header Expires)" \
    "$(header X-Robots-Tag)" "$(header Content-Description)" "$(header Content-Transfer-Encoding)" "$sum" >> "$OUT"
done
wc -l "$OUT"
