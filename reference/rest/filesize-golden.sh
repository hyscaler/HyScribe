#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records the PHP oracle's REST answers for attachments whose metadata holds no usable
# filesize (reference/rest/filesize.list over reference/rest/filesize.sql), which PHP
# reads from the attachment's file, into crates/hyscribe-rest/tests/golden/filesize.tsv.
# The script makes the files of filesize.sql in the container's uploads folder and removes
# them after, then runs reference/rest/golden.sh. Start from a fresh db.sh up, then php.sh up,
# and take both down after.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
UPLOADS=/var/www/html/wp-content/uploads/2026/07
cleanup() { "$DOCKER" exec "$NAME" rm -rf "$UPLOADS"; }
trap cleanup EXIT
"$DOCKER" exec "$NAME" sh -c "mkdir -p $UPLOADS \
  && head -c 2048 /dev/zero > $UPLOADS/size-there.png \
  && : > $UPLOADS/size-empty.png \
  && head -c 1536 /dev/zero > $UPLOADS/size-text.png \
  && head -c 3072 /dev/zero > $UPLOADS/size-scaled.png \
  && head -c 100 /dev/zero > $UPLOADS/size-scaled-scaled.png \
  && head -c 700 /dev/zero > $UPLOADS/size-orphan-scaled.png \
  && head -c 2048 /dev/zero > $UPLOADS/size-zero.png \
  && head -c 1000 /dev/zero > $UPLOADS/size-junk.png \
  && chmod -R a+rX $UPLOADS"
cd "$ROOT"
"$ROOT/reference/rest/golden.sh" reference/rest/filesize.list
