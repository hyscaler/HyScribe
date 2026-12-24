#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# The screenshot comparison (GOALS S8): every screen of screens.list,
# as each role, rendered by a headless Chromium (Playwright's image, pinned
# by digest, see Dockerfile) from PHP WordPress and from HyScribe over the same fixture
# database, then compared pixel by pixel (compare.py states the tolerance), a
# screen that differs photographed again on both sides from a fresh database,
# up to three retake rounds, until some picture of HyScribe's matches some
# picture of PHP's of it (the retakes are <screen>.<round>.png beside the
# first, and the report says which screens were retaken and how many pictures
# each side gave).
#   reference/screenshots/golden.sh [report folder]   (default target/screenshots)
# Both servers are containers of one network and answer to http://wp.test, so
# every URL on the page is the same on both sides; only the prefix differs
# (/wp-admin/<file>.php, /hs-admin/<file>, ADR 0008). Each side starts from
# a fresh db.sh up with seed.sql added (page views write), PHP first; the
# database is reset after. Each side first answers a visitor's page view of
# the home page (wait_for), which writes the navigation fallback post as PHP
# does; PHP's Site Health tests would otherwise make that view
# themselves, as loopback requests HyScribe does not run, at another point.
# The report folder gets php/ and hyscribe/ (the pictures), report.tsv,
# report.html and diff-<screen>.png for each screen that differs. Exit 0 when every screen matches, 1 when one differs.
# HYSCRIBE_BIN is the release binary to serve (default target/release/hyscribe,
# built with cargo when absent; it runs in the Playwright image, Ubuntu 24.04,
# so a musl build runs as well). Takes the same HYSCRIBE_DB_CONTAINER,
# HYSCRIBE_REF_NETWORK and HYSCRIBE_DB_PORT as db.sh. With
# HYSCRIBE_ORACLE_LOCK set it waits for that lock (flock), as the oracle's
# containers are shared. Needs docker, and network to pull the images once.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
HERE="$ROOT/reference/screenshots"
if [ -n "${HYSCRIBE_ORACLE_LOCK:-}" ] && [ -z "${HYSCRIBE_SHOTS_LOCKED:-}" ]; then
  export HYSCRIBE_SHOTS_LOCKED=1
  exec flock "$HYSCRIBE_ORACLE_LOCK" "$0" "$@"
fi
OUT="${1:-$ROOT/target/screenshots}"
IMAGE="${HYSCRIBE_SHOTS_IMAGE:-hyscribe-shots:1.49.1}"
BIN="${HYSCRIBE_BIN:-$ROOT/target/release/hyscribe}"
CARGO="${CARGO:-cargo}"
DB="${HYSCRIBE_DB_CONTAINER:-hyscribe-default-install-db}"
NETWORK="${HYSCRIBE_REF_NETWORK:-hyscribe-ref}"
PORT="${HYSCRIBE_DB_PORT:-33061}"
PHP_NAME="hs-shots-php-$PORT"
HS_NAME="hs-shots-hyscribe-$PORT"
SITE=wp.test
URL="http://$SITE"
DB_SH="$ROOT/reference/default-install/db.sh"

mkdir -p "$OUT"
OUT="$(cd "$OUT" && pwd)"
# HYSCRIBE_SHOTS_KEEP_PHP=1 reuses the PHP pictures of an earlier run, for fixing HyScribe.
KEEP_PHP=
if [ -n "${HYSCRIBE_SHOTS_KEEP_PHP:-}" ] && [ -n "$(ls -A "$OUT/php" 2>/dev/null)" ]; then KEEP_PHP=1; fi
if [ -n "$KEEP_PHP" ]; then
  # Keep the first-round pictures, but no retake pictures: only this run's retakes pair with this run's.
  rm -f "$OUT"/php/*.[0-9].png "$OUT"/php/*.[0-9].res
else
  rm -rf "$OUT/php"
fi
rm -rf "$OUT/hyscribe" "$OUT"/diff-*.png "$OUT"/report.* "$OUT/hyscribe-home" "$OUT/names.list"
mkdir -p "$OUT/php" "$OUT/hyscribe"
"$DOCKER" image inspect "$IMAGE" >/dev/null 2>&1 || "$DOCKER" build -t "$IMAGE" "$HERE"
if [ ! -x "$BIN" ]; then
  (cd "$ROOT" && "$CARGO" build --release -p hyscribe)
fi

fresh() {
  "$DB_SH" down >/dev/null 2>&1 || true
  "$DB_SH" up >/dev/null
  "$DOCKER" exec -i "$DB" mariadb -uroot -preference-only wordpress < "$HERE/seed.sql"
}
cleanup() {
  "$DOCKER" rm -fv "$PHP_NAME" "$HS_NAME" >/dev/null 2>&1 || true
  "$DB_SH" down >/dev/null 2>&1 || true
  "$DB_SH" up >/dev/null
}
trap cleanup EXIT

# Rootless Docker maps the container's root to the caller, so the browser
# runs as root there and writes files the caller owns; rootful Docker runs it as the caller.
AS_USER=(--user "$(id -u):$(id -g)")
if "$DOCKER" info --format '{{.SecurityOptions}}' 2>/dev/null | grep -q rootless; then AS_USER=(); fi

# The browser's container: a script of this folder, the output folder, the network.
browser() {
  "$DOCKER" run --rm --init --ipc=host --network "$NETWORK" ${AS_USER[@]+"${AS_USER[@]}"} -e HOME=/tmp \
    -v "$HERE:/shots:ro" -v "$OUT:/out" "$IMAGE" python3 "$@"
}

# The posts table after a side's pictures (posts-<side>.tsv), to compare what
# each server wrote while the pages were viewed.
posts() {
  "$DOCKER" exec "$DB" mariadb -uroot -preference-only wordpress -N \
    -e "SELECT ID, post_type, post_status, post_name, post_author FROM wp_posts ORDER BY ID" > "$OUT/posts-$1.tsv"
}

wait_for() {
  local tries=0
  until "$DOCKER" run --rm --network "$NETWORK" "$IMAGE" python3 -c \
    "import urllib.request as u; u.urlopen('$URL/', timeout=5)" >/dev/null 2>&1; do
    tries=$((tries + 1))
    [ "$tries" -lt 60 ] || { echo "$1 did not answer at $URL" >&2; exit 1; }
    sleep 1
  done
}

# One round of a side: a fresh database, the server, and the screens of the
# list ($1, a path inside the browser container) photographed into the side's
# folder. $2, when set, is a file of picture names to retake instead of the
# whole list; $3 is the suffix those retakes' pictures get.
php_round() {
  echo "PHP WordPress"
  fresh
  # 7.2 no longer bundles Twenty Twenty-Two; php.sh mounts the pinned copy.
  "$ROOT/reference/themes/pin.sh" twentytwentytwo >/dev/null
  HYSCRIBE_PHP_CONTAINER="$PHP_NAME" HYSCRIBE_PHP_PORT="$((PORT + 1))" HYSCRIBE_PHP_HOME="$URL" HYSCRIBE_PHP_ALIAS="$SITE" \
    HYSCRIBE_PHP_EXTRA="define( 'DISABLE_WP_CRON', true ); define( 'AUTOMATIC_UPDATER_DISABLED', true ); define( 'WP_HTTP_BLOCK_EXTERNAL', true ); define( 'DISALLOW_FILE_MODS', true ); define( 'DISALLOW_UNFILTERED_HTML', true );" \
    "$ROOT/reference/default-install/php.sh" up >/dev/null
  MU=/var/www/html/wp-content/mu-plugins
  "$DOCKER" exec -i "$PHP_NAME" sh -c "mkdir -p $MU && cat > $MU/hyscribe-screenshots.php" < "$HERE/mu-plugin.php"
  HYSCRIBE_PHP_CONTAINER="$PHP_NAME" "$ROOT/reference/admin-look/look.sh" add
  wait_for PHP
  browser /shots/capture.py php "$URL" "$1" /out/php "$2" "$3"
  # The posts table of a full viewing only makes sense for the first round.
  [ "$round" -eq 1 ] && posts php
  "$DOCKER" rm -fv "$PHP_NAME" >/dev/null
}

hyscribe_round() {
  echo "HyScribe"
  fresh
  HOME_DIR="$OUT/hyscribe-home/hyscribe"
  mkdir -p "$HOME_DIR"
  cp "$BIN" "$HOME_DIR/hyscribe"
  {
    printf 'DB_HOST=db\nDB_PORT=3306\nDB_NAME=wordpress\nDB_USER=wordpress\nDB_PASSWORD=reference-only\n'
    printf 'BIND_HOST=0.0.0.0\nPORT=80\nMODE=primary\nDISABLE_WP_CRON=true\nWP_HOME=%s\nWP_SITEURL=%s\n' "$URL" "$URL"
    for key in AUTH_KEY SECURE_AUTH_KEY LOGGED_IN_KEY NONCE_KEY AUTH_SALT SECURE_AUTH_SALT LOGGED_IN_SALT NONCE_SALT; do
      printf '%s=screenshots-%s\n' "$key" "$key"
    done
  } > "$HOME_DIR/.env"
  chmod 600 "$HOME_DIR/.env"
  # HyScribe refuses root: the container copies the folder, gives it to user 1000 and drops to it.
  "$DOCKER" run -d --name "$HS_NAME" --network "$NETWORK" --network-alias "$SITE" \
    --sysctl net.ipv4.ip_unprivileged_port_start=0 -v "$HOME_DIR:/seed:ro" "$IMAGE" sh -c \
    'cp -r /seed /run/hyscribe && chown -R 1000:1000 /run/hyscribe && cd /run/hyscribe && exec setpriv --reuid=1000 --regid=1000 --clear-groups ./hyscribe start' >/dev/null
  wait_for HyScribe
  browser /shots/capture.py hyscribe "$URL" "$1" /out/hyscribe "$2" "$3"
  [ "$round" -eq 1 ] && posts hyscribe
  "$DOCKER" logs "$HS_NAME" > "$OUT/hyscribe.log" 2>&1 || true
  "$DOCKER" exec "$HS_NAME" sh -c 'cat /run/hyscribe/logs/hyscribe.log 2>/dev/null' >> "$OUT/hyscribe.log" || true
  "$DOCKER" rm -fv "$HS_NAME" >/dev/null
  rm -rf "$OUT/hyscribe-home"
}

# Compare both sides' pictures, then retake the screens that still differ,
# both sides from a fresh database, up to three rounds; compare.py pairs every
# picture of one side with every picture of the other, so a screen passes as
# soon as any pair of it matches.
list=/shots/screens.list
names=
suffix=
round=1
status=0
while : ; do
  [ -n "$KEEP_PHP" ] || php_round "$list" "$names" "$suffix"
  hyscribe_round "$list" "$names" "$suffix"
  rm -f "$OUT/names.list"
  rm -f "$OUT"/diff-*.png
  echo "Comparison (report: $OUT/report.html)"
  status=0
  browser /shots/compare.py /out/php /out/hyscribe /out /shots/expected.list || status=$?
  [ "$status" -eq 0 ] && break
  # Three retake rounds at most, and only over the screens that differ.
  [ "$round" -eq 4 ] && break
  : > "$OUT/names.list"
  while IFS=$'\t' read -r screen state _; do
    if [ "$state" = "differs" ]; then printf '%s\n' "$screen" >> "$OUT/names.list"; fi
  done < "$OUT/report.tsv"
  [ -s "$OUT/names.list" ] || break
  round=$((round + 1))
  names=/out/names.list
  suffix=".$round"
  echo "Retake round $round"
done
exit "$status"
