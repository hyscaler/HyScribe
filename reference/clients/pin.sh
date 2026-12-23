#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Unpacks WooCommerce's REST API authentication class from the pinned
# WooCommerce archive, checked against its SHA-256 first, into
# target/pinned-woocommerce/, which reference/clients/golden.sh puts beside
# its must-use plugin. Nothing from the archive is run on the host.
#   reference/clients/pin.sh
# HYSCRIBE_WOOCOMMERCE_ZIP=<file> reads the archive from there instead of
# downloading it. Needs curl, unzip and sha256sum.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
VERSION=11.3.2
SHA=fc14c4f29b37ce23074bddd243784dcffdd4f991cfe87c24c2a5ff3278881455
CLASS=woocommerce/includes/class-wc-rest-authentication.php
OUT="$ROOT/target/pinned-woocommerce"
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT

zip="${HYSCRIBE_WOOCOMMERCE_ZIP:-$WORK/woocommerce.$VERSION.zip}"
if [ -z "${HYSCRIBE_WOOCOMMERCE_ZIP:-}" ]; then
  curl -fsSL --proto =https --tlsv1.2 -o "$zip" "https://downloads.wordpress.org/plugin/woocommerce.$VERSION.zip"
fi
echo "$SHA  $zip" | sha256sum --check --status || { echo "woocommerce.$VERSION.zip: SHA-256 differs" >&2; exit 1; }
mkdir -p "$OUT"
unzip -p "$zip" "$CLASS" > "$OUT/class-wc-rest-authentication.php"
echo "pinned $CLASS of WooCommerce $VERSION in $OUT"
