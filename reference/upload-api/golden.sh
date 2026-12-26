#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records what PHP WordPress keeps of the files of a request, with the plugin
# the test extension stands in for (reference/plugins/hyscribe-test) active:
# for each request of this script, a multipart form POSTed to the front end
# as a visitor while its `ext_hooks` names a mode, the plugin shows in the
# body tag what `wp_handle_upload()` (`keep`, in a folder of its own in
# `keep-folder`) or `media_handle_upload()` (`keep-media`) answered for each
# file: its array as JSON, its attachment's URL and metadata, or PHP's error
# (`keep-forged`: a name of no uploaded file; `keep-twice` and
# `keep-media-twice`: each file kept twice; `keep-sideload` and
# `keep-sideload-filtered`: `wp_handle_sideload()`, the second with a
# prefilter; `keep-media-stopped`: stopped before an image's sizes are made),
# the uploads URL as %base% and
# the year and month folder as %ym%/. Into
# crates/hyscribe-http/tests/golden/extension-keeps.tsv:
#   state<TAB>hex(content type)<TAB>hex(body)<TAB>hex(body tag)
# The requests run in order, each upload kept as the one before left the
# folder (a name taken is numbered). Every request names the host
# 127.0.0.1:8081: start from a fresh db.sh up and php.sh up with
# HYSCRIBE_PHP_HOME at http://127.0.0.1:8081, and reset the database after
# (attachments are inserted). The files PHP wrote are deleted after.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
DB="${HYSCRIBE_DB_CONTAINER:-hyscribe-default-install-db}"
BASE="${HYSCRIBE_PHP_URL:-http://127.0.0.1:${HYSCRIBE_PHP_PORT:-8081}}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
OUT="$ROOT/crates/hyscribe-http/tests/golden/extension-keeps.tsv"
PLUGIN=/var/www/html/wp-content/plugins/hyscribe-test
UPLOADS=/var/www/html/wp-content/uploads
FILE=hyscribe-test/hyscribe-test.php
TMP=$(mktemp)
BODY=$(mktemp)
OPTIONS=$(mktemp)
sql() { "$DOCKER" exec -i "$DB" mariadb -uroot -preference-only wordpress "$@"; }
"$DOCKER" exec "$DB" mariadb-dump -uroot -preference-only wordpress wp_options > "$OPTIONS"
cleanup() {
  sql < "$OPTIONS"
  rm -f "$TMP" "$BODY" "$OPTIONS"
  "$DOCKER" exec "$NAME" sh -c "find $UPLOADS -type f -newer $PLUGIN/hyscribe-test.php -delete; rm -rf $UPLOADS/ext_uploads; rm -rf $PLUGIN"
}
trap cleanup EXIT
"$DOCKER" exec "$NAME" mkdir -p "$PLUGIN" "$UPLOADS"
"$DOCKER" exec -i "$NAME" sh -c "cat > $PLUGIN/hyscribe-test.php" < "$ROOT/reference/plugins/hyscribe-test/hyscribe-test.php"
"$DOCKER" exec "$NAME" chown -R www-data:www-data "$UPLOADS"
# The smallest PNG, 1 by 1.
PNG=$(mktemp)
printf 'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==' | base64 -d > "$PNG"
: > "$OUT"
# part <field> <filename> <type> <file>: one file of the body being made.
part() {
  printf -- '--B\r\nContent-Disposition: form-data; name="%s"; filename="%s"\r\nContent-Type: %s\r\n\r\n' "$1" "$2" "$3" >> "$BODY"
  cat "$4" >> "$BODY"
  printf '\r\n' >> "$BODY"
}
text() { printf '%s' "$1" > "$TMP.t"; echo "$TMP.t"; }
# send <state>: the body made, POSTed, and recorded.
send() {
  printf -- '--B--\r\n' >> "$BODY"
  printf "UPDATE wp_options SET option_value = 'a:1:{i:0;s:31:\"%s\";}' WHERE option_name = 'active_plugins';\n" "$FILE" | sql
  printf "DELETE FROM wp_options WHERE option_name = 'ext_hooks'; INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('ext_hooks', '%s', 'auto');\n" "$1" | sql
  : > "$TMP"
  status=$(curl -s -o "$TMP" -w '%{http_code}' -H 'Content-Type: multipart/form-data; boundary=B' -A 'HyScribe-Test/1.0' --data-binary "@$BODY" "$BASE/?p=1")
  [ "$status" = 200 ] || { echo "PHP answered $status for $1" >&2; exit 1; }
  tag=$(grep -o '<body class="[^"]*">' "$TMP" | tr -d '\n')
  [ -n "$tag" ] || { echo "no body tag for $1" >&2; exit 1; }
  printf '%s\t%s\t%s\t%s\n' "$1" "$(printf '%s' 'multipart/form-data; boundary=B' | xxd -p | tr -d '\n')" "$(xxd -p < "$BODY" | tr -d '\n')" "$(printf '%s' "$tag" | xxd -p | tr -d '\n')" >> "$OUT"
  sql < "$OPTIONS"
  : > "$BODY"
}
: > "$BODY"
part file-1 notes.txt text/plain "$(text 'Plain notes.')"
send keep
# The same name again is numbered, and two files keep as they come.
part file-1 notes.txt text/plain "$(text 'Plain notes.')"
part file-2 other.txt text/plain "$(text 'Other notes.')"
send keep
# What the media library refuses, in PHP's words.
part file-1 shell.php application/x-php "$(text '<?php echo 1;')"
part file-2 empty.txt text/plain "$(text '')"
part file-3 fake.png image/png "$(text 'not a picture')"
send keep
part file-1 notes.txt text/plain "$(text 'Plain notes.')"
send keep-folder
part file-1 tiny.png image/png "$PNG"
send keep-media
part file-1 notes.txt text/plain "$(text 'Plain notes.')"
part file-2 shell.php application/x-php "$(text '<?php echo 1;')"
send keep-media
part file-1 notes.txt text/plain "$(text 'Plain notes.')"
send keep-forged
# wp_handle_sideload() into a folder of its own: a good file, bytes that are
# not of the type their name says, and a name taken (numbered).
part file-1 side.txt text/plain "$(text 'Sideloaded notes.')"
send keep-sideload
part file-1 fake.png image/png "$(text 'not a picture')"
send keep-sideload
# A prefilter that refuses (names starting bad) and one that renames (old).
part file-1 bad.txt text/plain "$(text 'Refused notes.')"
part file-2 old.txt text/plain "$(text 'Renamed notes.')"
send keep-sideload-filtered
part file-1 side.txt text/plain "$(text 'Sideloaded notes.')"
send keep-sideload
# A file kept is moved: the second call finds none.
part file-1 twice.txt text/plain "$(text 'Kept twice.')"
send keep-twice
part file-1 twice.txt text/plain "$(text 'Kept twice.')"
send keep-media-twice
# A field of several files, and one of a deeper name.
part 'photos[]' one.txt text/plain "$(text 'First of a field.')"
part 'photos[]' shell.php application/x-php "$(text '<?php echo 1;')"
part 'photos[]' two.txt text/plain "$(text 'Third of a field.')"
part 'deep[a][b]' three.txt text/plain "$(text 'Below two names.')"
send keep
# Stopped before its sizes: an image, and one that gets a -scaled copy.
part file-1 small.jpg image/jpeg "$ROOT/crates/hyscribe-image/tests/corpus/small.jpg"
send keep-media-stopped
python3 - > "$PNG" <<'WIDE'
import struct, sys, zlib
chunk = lambda kind, data: struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))
rows = (b"\0" + b"\x20\x60\xa0" * 2600) * 8
sys.stdout.buffer.write(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", 2600, 8, 8, 2, 0, 0, 0)) + chunk(b"IDAT", zlib.compress(rows, 9)) + chunk(b"IEND", b""))
WIDE
part file-1 wide.png image/png "$PNG"
send keep-media-stopped
rm -f "$PNG" "$TMP.t"
wc -l "$OUT"
