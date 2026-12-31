#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records what PHP makes of multipart/form-data bodies: each case of
# reference/multipart/cases.list POSTed to reference/multipart/echo.php,
# served by PHP's built-in server in the oracle's image (its RFC 1867
# reader and php.ini are the oracle's), as
# crates/hyscribe-http/tests/golden/multipart.tsv:
#   name<TAB>hex(body as listed)<TAB>hex(answer)
# Needs only the image: no database, nothing written but the golden.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
IMAGE="${WORDPRESS_IMAGE:-wordpress:7.2-php8.4-apache}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
HERE="$ROOT/reference/multipart"
OUT="$ROOT/crates/hyscribe-http/tests/golden/multipart.tsv"
NAME="hyscribe-multipart-$$"
TMP=$(mktemp -d)
cleanup() {
  rm -rf "$TMP"
  "$DOCKER" rm -fv "$NAME" >/dev/null 2>&1 || true
}
trap cleanup EXIT
"$DOCKER" run -d --name "$NAME" -p 127.0.0.1::8080 -v "$HERE/echo.php:/probe/index.php:ro" \
  "$IMAGE" php -S 0.0.0.0:8080 -t /probe >/dev/null
PORT=$("$DOCKER" port "$NAME" 8080/tcp | head -1 | sed 's/.*://')
until curl -s -o /dev/null "http://127.0.0.1:$PORT/"; do sleep 1; done
head -c 2097153 /dev/zero | tr '\0' x > "$TMP/big"
: > "$OUT"
LONG=$(head -c 6000 /dev/zero | tr '\0' x)
MANY=$(for n in $(seq 1015); do printf '%s' '--B\r\nContent-Disposition: form-data; name="n'"$n"'"\r\n\r\n'"$n"'\r\n'; done)
while IFS=$'\t' read -r name body; do
  sent="${body//%long%/$LONG}"
  sent="${sent//%many%/$MANY}"
  printf '%b' "${sent%%%big%*}" > "$TMP/body"
  if [[ "$sent" == *%big%* ]]; then
    cat "$TMP/big" >> "$TMP/body"
    printf '%b' "${sent#*%big%}" >> "$TMP/body"
  fi
  curl -s -o "$TMP/answer" -H 'Content-Type: multipart/form-data; boundary=B' --data-binary "@$TMP/body" "http://127.0.0.1:$PORT/"
  printf '%s\t%s\t%s\n' "$name" "$(printf '%s' "$body" | xxd -p | tr -d '\n')" "$(xxd -p < "$TMP/answer" | tr -d '\n')" >> "$OUT"
done < <(grep -v '^#' "$HERE/cases.list")
wc -l "$OUT"
