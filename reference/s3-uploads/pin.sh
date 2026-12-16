#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Installs Human Made's S3 Uploads and the AWS SDK for PHP it needs into
# target/s3-uploads, for the PHP oracle's bucket mode
# (HYSCRIBE_SWITCH_BACK_STORAGE=s3 reference/switch-back/run.sh), which mounts
# the folder read only. The versions and the archives' references are
# composer.lock's; no script and no Composer plugin of a package runs.
#   reference/s3-uploads/pin.sh
# Needs docker, and the network once. HyScribe itself uses none of it.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
IMAGE="${COMPOSER_IMAGE:-composer@sha256:72b7358043c66f61f85234610172b9878ba503d9a88c208a9cf7875cb3d9381c}"
HERE="$(cd "$(dirname "$0")" && pwd)"
OUT="$(cd "$HERE/../.." && pwd)/target/s3-uploads"
if [ -f "$OUT/vendor/autoload.php" ] && cmp -s "$HERE/composer.lock" "$OUT/composer.lock"; then
  echo "S3 Uploads is in $OUT"
  exit 0
fi
rm -rf "$OUT"
mkdir -p "$OUT"
cp "$HERE/composer.json" "$HERE/composer.lock" "$OUT/"
"$DOCKER" run --rm -v "$OUT:/app" -w /app -e COMPOSER_CACHE_DIR=/tmp/cache "$IMAGE" \
  install --no-dev --no-interaction --no-scripts --no-plugins --no-progress --prefer-dist --quiet
[ -f "$OUT/vendor/humanmade/s3-uploads/s3-uploads.php" ] || { echo "S3 Uploads did not install" >&2; exit 1; }
echo "S3 Uploads is in $OUT"
