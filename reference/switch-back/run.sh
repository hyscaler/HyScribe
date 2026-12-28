#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# The switch-back suite (MVP 8.5, GOALS S7): HyScribe writes, then PHP
# WordPress serves the same database and finds nothing lost or broken.
#   reference/switch-back/run.sh [log folder]      (default target/switch-back)
# 1. A fresh default install (db.sh up) is written by the release binary,
#    the requests of actions.list sent over HTTP with HyScribe's own login
#    (crates/hyscribe/tests/switch_back.rs, an ignored test), which saves
#    the answers of its REST writes in rest.tsv.
# 2. PHP WordPress (php.sh up, on the same database) runs check.php with
#    WordPress's own functions: options and meta unserialize, users load,
#    stored counts match what PHP recomputes, the rewrite rules work, and
#    PHP's REST read of each object HyScribe's REST API wrote matches the
#    answer HyScribe gave.
# 3. It logs in as the administrator and as the user HyScribe added, and
#    asks for every screen and page of pages.list: each must answer its
#    status, show its text and no PHP error or database error.
# WP_DEBUG and WP_DEBUG_LOG are on for the run (set in the container's
# wp-config.php, as WordPress defines WP_DEBUG before plugins load) with
# plugin.php as a must-use plugin; any line in debug.log fails the run.
# The database is reset with a fresh db.sh up after. With
# HYSCRIBE_ORACLE_LOCK set, the PHP part waits for that lock (flock), as
# the oracle container is shared. Takes the same HYSCRIBE_DB_CONTAINER,
# HYSCRIBE_REF_NETWORK, HYSCRIBE_DB_PORT and HYSCRIBE_DB_ENGINE as db.sh and php.sh, and
# HYSCRIBE_TEST_DB_PORT for the test (the same port); HYSCRIBE_PHP_CONTAINER
# and HYSCRIBE_PHP_PORT as php.sh, the port also the site's address that
# HyScribe writes.
# HYSCRIBE_SWITCH_BACK_FIXTURE=ttd runs the suite over the Theme Test Data
# database (wordpress_ttd, built by reference/theme-test-data/build.sh)
# with actions-ttd.list and pages-ttd.list. HyScribe's uploads folder is
# $OUT/uploads (a copy of the fixture's for ttd), which PHP serves from.
# HYSCRIBE_SWITCH_BACK_STORAGE=s3 keeps the uploads in a bucket (ADR 0029):
# HyScribe writes them to the MinIO db.sh starts, the uploads folder must
# stay empty, and PHP reads the same bucket with Human Made's S3 Uploads
# (reference/s3-uploads/pin.sh, run from here). The pages under
# /wp-content/uploads/ are asked of the bucket's address, as the site's links
# name it. Then bucket.php has PHP upload the same files, compares the two
# sites' attachments and deletes them all, which must empty the bucket.
# HYSCRIBE_SWITCH_BACK_EXT=<folder> runs it for an extension (a port, in any
# repository) over the default install, with the folder's own lists:
#   actions.list, pages.list   as the suite's, the extension's `INSTALL` line
#                              naming its built .hyx (a path in the folder,
#                              signed here with a test key the site trusts,
#                              then every permission approved), its activation
#                              and the rest of its actions
#   plugins/                   the PHP plugin it stands for, as plugins/<slug>/
#                              (the original's own files), copied into the
#                              PHP container's wp-content/plugins
#   active.txt                 the plugin files `active_plugins` must hold
#                              after the actions, one a line (`slug/file.php`)
#   check.php                  optional: more checks run by PHP after the core
#                              ones with the plugins loaded, adding a message
#                              to $failures for each fault; $wpdb is at hand
# The test extension and its plugin are then left out. No folder named: the
# suite is as it was, for the test extension.
# A "%case%" in pages.list is the ID that case's answer gave (ids.tsv), and
# "%ym%" the year and month folder of today's uploads; the text "-" asks for
# no text.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
CARGO="${CARGO:-cargo}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
DB="${HYSCRIBE_DB_CONTAINER:-hyscribe-default-install-db}"
# db.sh's engine: MySQL's image has its own client only.
CLIENT=mariadb DUMP=mariadb-dump
[ "${HYSCRIBE_DB_ENGINE:-mariadb}" != mysql ] || CLIENT=mysql DUMP=mysqldump
export HYSCRIBE_PHP_PORT="${HYSCRIBE_PHP_PORT:-8081}"
BASE="http://127.0.0.1:$HYSCRIBE_PHP_PORT"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
HERE="$ROOT/reference/switch-back"
OUT="${1:-$ROOT/target/switch-back}"
export HYSCRIBE_TEST_DB_PORT="${HYSCRIBE_TEST_DB_PORT:-${HYSCRIBE_DB_PORT:-33061}}"
FIXTURE="${HYSCRIBE_SWITCH_BACK_FIXTURE:-default}"
case "$FIXTURE" in
  default) DBNAME=wordpress; SUFFIX="" ;;
  ttd) DBNAME=wordpress_ttd; SUFFIX="-ttd" ;;
  *) echo "HYSCRIBE_SWITCH_BACK_FIXTURE is default or ttd" >&2; exit 2 ;;
esac
export HYSCRIBE_TEST_DB_NAME="$DBNAME" HYSCRIBE_PHP_DB="$DBNAME" HYSCRIBE_DB_CONTAINER="$DB"
export HYSCRIBE_SWITCH_BACK_LIST="$HERE/actions$SUFFIX.list"
PAGES="$HERE/pages$SUFFIX.list"
EXT="${HYSCRIBE_SWITCH_BACK_EXT:-}"
if [ -n "$EXT" ]; then
  [ "$FIXTURE" = default ] || { echo "HYSCRIBE_SWITCH_BACK_EXT runs over the default fixture" >&2; exit 2; }
  [ -d "$EXT" ] || { echo "HYSCRIBE_SWITCH_BACK_EXT is not a folder: $EXT" >&2; exit 2; }
  EXT="$(cd "$EXT" && pwd)"
  for f in actions.list pages.list active.txt; do
    [ -f "$EXT/$f" ] || { echo "$EXT has no $f" >&2; exit 2; }
  done
  export HYSCRIBE_SWITCH_BACK_EXT="$EXT"
  HYSCRIBE_SWITCH_BACK_LIST="$EXT/actions.list"
  PAGES="$EXT/pages.list"
fi
WP=/var/www/html
STORAGE="${HYSCRIBE_SWITCH_BACK_STORAGE:-local}"
BUCKET=switch-back
case "$STORAGE" in
  local) ;;
  s3) export HYSCRIBE_MINIO=on ;;
  *) echo "HYSCRIBE_SWITCH_BACK_STORAGE is local or s3" >&2; exit 2 ;;
esac
mkdir -p "$OUT"
OUT="$(cd "$OUT" && pwd)"
export HYSCRIBE_SWITCH_BACK_OUT="$OUT"
rm -rf "$OUT"/*.log "$OUT"/*.html "$OUT"/*.jar "$OUT"/rest.tsv "$OUT"/ids.tsv "$OUT/uploads"
mkdir -p "$OUT/uploads"
if [ "$FIXTURE" = ttd ]; then
  cp -r "$ROOT/target/fixtures/theme-test-data/${HYSCRIBE_WP_VERSION:-7.2-twentytwentyfive}/uploads/." "$OUT/uploads/"
fi
# PHP reads the uploads HyScribe wrote: its container mounts the folder, and
# HyScribe may run as another user than the one that copied the fixture's.
chmod -R a+rwX "$OUT/uploads"
export HYSCRIBE_PHP_UPLOADS="$OUT/uploads"

"$ROOT/reference/default-install/db.sh" up
# bucket make|list: reference/s3-uploads/bucket.php beside the bucket.
bucket() {
  "$DOCKER" run --rm --network "${HYSCRIBE_REF_NETWORK:-hyscribe-ref}" -v "$ROOT/target/s3-uploads:/opt/s3-uploads:ro" \
    -v "$ROOT/reference/s3-uploads/bucket.php:/bucket.php:ro" --entrypoint php \
    "${WORDPRESS_IMAGE:-wordpress:7.2-php8.4-apache}" /bucket.php "$1" "$BUCKET"
}
if [ "$STORAGE" = s3 ]; then
  "$ROOT/reference/s3-uploads/pin.sh"
  MINIO="http://127.0.0.1:$("$DOCKER" port "$DB-minio" 9000/tcp | head -n 1 | sed 's/.*://')"
  bucket make
  export HYSCRIBE_SWITCH_BACK_ENV="STORAGE=s3
STORAGE_BUCKET=$BUCKET
STORAGE_REGION=us-east-1
STORAGE_ENDPOINT=$MINIO
STORAGE_PATH_STYLE=yes
STORAGE_ALLOW_PRIVATE_ENDPOINT=yes
STORAGE_ACCESS_KEY_ID=hyscribe-test
STORAGE_SECRET_ACCESS_KEY=reference-only-secret
STORAGE_PUBLIC_URL=$MINIO/$BUCKET"
  export HYSCRIBE_PHP_S3_UPLOADS="$ROOT/target/s3-uploads"
  export HYSCRIBE_PHP_EXTRA="define( 'S3_UPLOADS_BUCKET', '$BUCKET' ); define( 'S3_UPLOADS_REGION', 'us-east-1' ); define( 'S3_UPLOADS_KEY', 'hyscribe-test' ); define( 'S3_UPLOADS_SECRET', 'reference-only-secret' ); define( 'S3_UPLOADS_BUCKET_URL', '$MINIO/$BUCKET' ); ${HYSCRIBE_PHP_EXTRA:-}"
fi
reset() { "$ROOT/reference/default-install/db.sh" down; "$ROOT/reference/default-install/db.sh" up; }
trap reset EXIT

echo "HyScribe writes (log: $OUT/hyscribe.log)"
if ! "$CARGO" test -p hyscribe --test switch_back -- --ignored --nocapture > "$OUT/hyscribe.log" 2>&1; then
  tail -n 40 "$OUT/hyscribe.log" >&2
  echo "HyScribe's side failed" >&2
  exit 1
fi
# The rules as HyScribe left them, which PHP's first request regenerates if empty.
"$DOCKER" exec "$DB" "$CLIENT" -uroot -preference-only -N -B -r "$DBNAME" \
  -e "SELECT option_value FROM wp_options WHERE option_name = 'rewrite_rules'" | head -c -1 > "$OUT/rewrite_rules.txt"
"$DOCKER" exec "$DB" "$DUMP" -uroot -preference-only "$DBNAME" > "$OUT/hyscribe.sql"
chmod -R a+rX "$OUT/uploads"
if [ "$STORAGE" = s3 ]; then
  bucket list > "$OUT/bucket.tsv"
  [ -s "$OUT/bucket.tsv" ] || { echo "FAIL HyScribe put nothing in the bucket" >&2; exit 1; }
  if [ "$FIXTURE" = default ] && [ -n "$(find "$OUT/uploads" -type f)" ]; then
    echo "FAIL HyScribe wrote uploads to the folder:" >&2
    find "$OUT/uploads" -type f >&2
    exit 1
  fi
fi

# PHP WordPress up on the database, checked, and down again.
php_side() {
  local status=0
  "$ROOT/reference/default-install/php.sh" up || status=1
  [ "$status" = 1 ] || php_checks || status=1
  "$ROOT/reference/default-install/php.sh" down
  return "$status"
}

# Called where errexit is off, so each step's failure is returned.
php_checks() {
  local failed=0
  "$DOCKER" exec "$NAME" sed -i \
    "s/^define( 'WP_DEBUG', .*/define( 'WP_DEBUG', true ); define( 'WP_DEBUG_LOG', true ); define( 'WP_DEBUG_DISPLAY', false );/" \
    "$WP/wp-config.php" || return 1
  "$DOCKER" exec "$NAME" grep -q "define( 'WP_DEBUG_LOG', true )" "$WP/wp-config.php" || return 1
  "$DOCKER" exec -i "$NAME" sh -c "mkdir -p $WP/wp-content/mu-plugins && cat > $WP/wp-content/mu-plugins/hyscribe-switch-back.php" < "$HERE/plugin.php" || return 1
  "$DOCKER" exec "$NAME" rm -f "$WP/wp-content/debug.log" || return 1
  if [ "$STORAGE" = s3 ]; then
    "$DOCKER" exec -i "$NAME" sh -c "cat > $WP/wp-content/mu-plugins/hyscribe-s3-uploads.php" < "$ROOT/reference/s3-uploads/plugin.php" || return 1
  fi
  local ext_env=()
  if [ -n "$EXT" ]; then
    # The plugin the extension HyScribe activated stands in for, the original's own files.
    if [ -d "$EXT/plugins" ]; then
      "$DOCKER" cp "$EXT/plugins/." "$NAME:$WP/wp-content/plugins/" || return 1
    fi
    ext_env=(-e HYSCRIBE_SB_EXT=1 -e "HYSCRIBE_SB_PLUGINS=$(grep -v '^#' "$EXT/active.txt" | paste -sd, -)")
    if [ -f "$EXT/check.php" ]; then
      "$DOCKER" exec -i "$NAME" sh -c 'cat > /tmp/hyscribe-ext-check.php' < "$EXT/check.php" || return 1
    fi
  else
    # The plugin the test extension HyScribe activated stands in for (MVP 11.3).
    "$DOCKER" exec "$NAME" mkdir -p "$WP/wp-content/plugins/hyscribe-test" || return 1
    "$DOCKER" exec -i "$NAME" sh -c "cat > $WP/wp-content/plugins/hyscribe-test/hyscribe-test.php" \
      < "$ROOT/reference/plugins/hyscribe-test/hyscribe-test.php" || return 1
  fi
  "$DOCKER" exec -i "$NAME" sh -c 'cat > /tmp/hyscribe-rewrite-rules' < "$OUT/rewrite_rules.txt" || return 1
  "$DOCKER" exec -i "$NAME" sh -c 'cat > /tmp/hyscribe-rest.tsv' < "$OUT/rest.tsv" || return 1

  echo "WordPress's checks (log: $OUT/check.log)"
  "$DOCKER" exec -i -e HYSCRIBE_SB_FIXTURE="$FIXTURE" "${ext_env[@]+"${ext_env[@]}"}" "$NAME" php < "$HERE/check.php" > "$OUT/check.log" 2>&1 || failed=1
  grep '^FAIL' "$OUT/check.log" >&2 || true

  # Logins through wp-login.php, the second with the password HyScribe hashed.
  log_in() {
    local status
    status=$(curl -s -o /dev/null -w '%{http_code}' -c "$OUT/$1.jar" -b 'wordpress_test_cookie=WP%20Cookie%20check' \
      --data-urlencode "log=$1" --data-urlencode "pwd=$2" -d testcookie=1 "$BASE/wp-login.php")
    [ "$status" = 302 ] || { echo "FAIL login as $1: $status" >&2; return 1; }
  }
  log_in admin reference-only-password || failed=1
  [ "$FIXTURE" != default ] || [ -n "$EXT" ] || log_in switchback 'Switch back 1!' || failed=1

  echo "Screens and pages (pages in $OUT)"
  local n=0 user path status text jar got id ym
  ym=$(date +%Y/%m)
  while IFS=$'\t' read -r user path status text; do
    case "$user" in '#'*|'') continue ;; esac
    n=$((n + 1))
    path="${path//\%ym\%/$ym}"
    text="${text//\%ym\%/$ym}"
    while IFS=$'\t' read -r case_name id; do
      path="${path//\%$case_name\%/$id}"
      text="${text//\%$case_name\%/$id}"
    done < "$OUT/ids.tsv"
    jar=()
    [ "$user" = visitor ] || jar=(-b "$OUT/$user.jar")
    local from="$BASE$path"
    if [ "$STORAGE" = s3 ]; then
      # The site and the bucket are one host on two ports here: PHP's guard
      # against chained redirects puts the site's port on the file's address
      # and keeps the attachment's page. A bucket without a port has the 301.
      case "$path" in /a-rest-post/rest-image/ | /\?attachment_id=*) status=200 ;; esac
      case "$path" in /wp-content/uploads/*) from="$MINIO/$BUCKET/uploads/${path#/wp-content/uploads/}" ;; esac
    fi
    got=$(curl -g -s -o "$OUT/page-$n.html" -w '%{http_code}' "${jar[@]}" "$from")
    if [ "$got" != "$status" ]; then
      echo "FAIL $user $path: $got, not $status (page-$n.html)" >&2; failed=1
    fi
    if [ "$text" != - ] && ! grep -aqF -- "$text" "$OUT/page-$n.html"; then
      echo "FAIL $user $path does not show: $text (page-$n.html)" >&2; failed=1
    fi
    if grep -qiE 'database error|Fatal error|<b>(Warning|Notice|Deprecated)</b>' "$OUT/page-$n.html"; then
      echo "FAIL $user $path shows an error (page-$n.html)" >&2; failed=1
    fi
  done < "$PAGES"
  echo "$n pages"

  if [ "$STORAGE" = s3 ]; then
    echo "PHP uploads the same files (log: $OUT/bucket.log)"
    "$DOCKER" cp "$ROOT/crates/hyscribe-image/tests/corpus" "$NAME:/tmp/hyscribe-corpus" >/dev/null || return 1
    "$DOCKER" exec -i "$NAME" php < "$HERE/bucket.php" > "$OUT/bucket.log" 2>&1 || failed=1
    grep '^FAIL' "$OUT/bucket.log" >&2 || true
    bucket list > "$OUT/bucket-after.tsv" || return 1
    if [ -s "$OUT/bucket-after.tsv" ]; then
      echo "FAIL the bucket still holds, after every attachment was deleted:" >&2
      cat "$OUT/bucket-after.tsv" >&2
      failed=1
    fi
  fi

  "$DOCKER" exec "$NAME" sh -c "cat $WP/wp-content/debug.log 2>/dev/null || true" > "$OUT/debug.log"
  if [ -s "$OUT/debug.log" ]; then
    echo "FAIL PHP's debug log ($OUT/debug.log):" >&2
    head -n 20 "$OUT/debug.log" >&2
    failed=1
  fi
  return "$failed"
}

status=0
if [ -n "${HYSCRIBE_ORACLE_LOCK:-}" ]; then
  ( flock 9; php_side ) 9> "$HYSCRIBE_ORACLE_LOCK" || status=1
else
  php_side || status=1
fi
if [ "$status" = 0 ]; then echo "switch back: PHP WordPress reads everything HyScribe wrote"; else echo "switch back: FAILED" >&2; fi
exit "$status"
