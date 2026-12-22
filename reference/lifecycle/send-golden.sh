#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records what the plugin the test extension stands in for
# (reference/plugins/hyscribe-test) sends from wp_loaded, wp and shutdown as
# PHP answers the requests of send.list, into
# crates/hyscribe-http/tests/golden/extension-lifecycle-send.tsv:
#   state<TAB>path<TAB>status<TAB>headers
# The headers are those of KEEP, names in lower case, sorted by name with
# " | " between them, a cookie's Max-Age that counts down as `%left%`.
# The state `buffered` runs PHP with output_buffering 4096, php.ini-production's
# value, which the script sets in the container and takes away after; the
# others run with PHP's default, 0. The plugin is a must-use plugin with cron
# off for the run, removed after; the options table is put back. Run with
# HYSCRIBE_PHP_HOME=http://127.0.0.1:8081 over php.sh up from a fresh
# db.sh up.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
DB="${HYSCRIBE_DB_CONTAINER:-hyscribe-default-install-db}"
BASE="${HYSCRIBE_PHP_URL:-http://127.0.0.1:${HYSCRIBE_PHP_PORT:-8081}}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
HERE="$ROOT/reference/lifecycle"
OUT="$ROOT/crates/hyscribe-http/tests/golden/extension-lifecycle-send.tsv"
MU=/var/www/html/wp-content/mu-plugins
INI=/usr/local/etc/php/conf.d/zz-hyscribe-buffering.ini
KEEP='^(set-cookie|cache-control|expires|pragma|location|x-ext-[a-z]+): '
TMP=$(mktemp)
OPTIONS=$(mktemp)
sql() { "$DOCKER" exec -i "$DB" mariadb -uroot -preference-only wordpress "$@"; }
"$DOCKER" exec "$DB" mariadb-dump -uroot -preference-only wordpress wp_options > "$OPTIONS"
restart() { "$DOCKER" exec "$NAME" apachectl -k graceful; sleep 3; }
cleanup() {
  sql < "$OPTIONS"
  rm -f "$TMP" "$OPTIONS"
  "$DOCKER" exec "$NAME" rm -rf "$MU/hyscribe-lifecycle.php" "$MU/hyscribe-test" "$INI"
  restart || true
}
trap cleanup EXIT
"$DOCKER" exec "$NAME" mkdir -p "$MU/hyscribe-test"
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-test/hyscribe-test.php" < "$ROOT/reference/plugins/hyscribe-test/hyscribe-test.php"
printf '<?php\ndefine( "DISABLE_WP_CRON", true );\nrequire __DIR__ . "/hyscribe-test/hyscribe-test.php";\n' |
  "$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-lifecycle.php"
# Apache's opcache looks for a changed file every two seconds.
sleep 3
: > "$OUT"
for state in plain pretty buffered; do
  case "$state" in
    pretty)
      printf "UPDATE wp_options SET option_value = '/%%postname%%/' WHERE option_name = 'permalink_structure';\nDELETE FROM wp_options WHERE option_name = 'rewrite_rules';\n" | sql ;;
    buffered)
      sql < "$OPTIONS"
      printf 'output_buffering=4096\n' | "$DOCKER" exec -i "$NAME" sh -c "cat > $INI"
      restart ;;
  esac
  grep -v '^#' "$HERE/send.list" | awk -F'\t' -v s="$state" '$1 == s { print $2 }' | while read -r path; do
    : > "$TMP"
    curl -s -o /dev/null -D "$TMP" -H "Host: 127.0.0.1:8081" "$BASE$path"
    status=$(head -1 "$TMP" | cut -d' ' -f2)
    kept=$(tr -d '\r' < "$TMP" | sed -E 's/^([^:]+):/\L\1:/' | { grep -E "$KEEP" || true; } \
      | sed -E 's/Max-Age=[1-9][0-9]*/Max-Age=%left%/' | sort -s -t: -k1,1 | sed ':a;N;$!ba;s/\n/ | /g')
    printf '%s\t%s\t%s\t%s\n' "$state" "$path" "$status" "$kept" >> "$OUT"
  done
done
wc -l "$OUT"
