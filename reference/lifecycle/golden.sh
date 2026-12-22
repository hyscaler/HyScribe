#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records the request lifecycle hooks of the plugin the test extension
# stands in for (reference/plugins/hyscribe-test), wp_loaded, wp and
# shutdown, as PHP fires them for the requests of requests.list over plain
# permalinks and then /%postname%/, into
# crates/hyscribe-http/tests/golden/extension-lifecycle.tsv:
#   state<TAB>path<TAB>status<TAB>Location<TAB>X-Redirect-By<TAB>hex(the lines the plugin logged in the option ext_life)
# Each logged line is the hook and, for wp_loaded, parse_request,
# send_headers, wp, template_redirect and shutdown, how many times each had
# fired by then. The plugin is loaded as a must-use plugin, with cron off,
# for the run and removed after; the options table is put back after each
# request. Needs php.sh up over a fresh db.sh up.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
DB="${HYSCRIBE_DB_CONTAINER:-hyscribe-default-install-db}"
BASE="${HYSCRIBE_PHP_URL:-http://127.0.0.1:8081}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
HERE="$ROOT/reference/lifecycle"
OUT="$ROOT/crates/hyscribe-http/tests/golden/extension-lifecycle.tsv"
MU=/var/www/html/wp-content/mu-plugins
TMP=$(mktemp)
OPTIONS=$(mktemp)
sql() { "$DOCKER" exec -i "$DB" mariadb -uroot -preference-only wordpress "$@"; }
"$DOCKER" exec "$DB" mariadb-dump -uroot -preference-only wordpress wp_options > "$OPTIONS"
cleanup() {
  sql < "$OPTIONS"
  rm -f "$TMP" "$TMP.h" "$OPTIONS"
  "$DOCKER" exec "$NAME" rm -rf "$MU/hyscribe-lifecycle.php" "$MU/hyscribe-test"
}
trap cleanup EXIT
"$DOCKER" exec "$NAME" mkdir -p "$MU/hyscribe-test"
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-test/hyscribe-test.php" < "$ROOT/reference/plugins/hyscribe-test/hyscribe-test.php"
printf '<?php\ndefine( "DISABLE_WP_CRON", true );\nrequire __DIR__ . "/hyscribe-test/hyscribe-test.php";\n' |
  "$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-lifecycle.php"
# Apache's opcache looks for a changed file every two seconds.
sleep 3
header() { grep -i "^$1:" "$TMP.h" | head -1 | cut -d' ' -f2- | tr -d '\r' || true; }
logged() { printf "SELECT IFNULL(HEX(option_value), '') FROM wp_options WHERE option_name = 'ext_life';\n" | sql -N; }
: > "$OUT"
for state in plain pretty; do
  if [ "$state" = pretty ]; then
    printf "UPDATE wp_options SET option_value = '/%%postname%%/' WHERE option_name = 'permalink_structure';\nDELETE FROM wp_options WHERE option_name = 'rewrite_rules';\n" | sql
  fi
  grep -v '^#' "$HERE/requests.list" | awk -F'\t' -v s="$state" '$1 == s { print $2 }' | while read -r path; do
    printf "DELETE FROM wp_options WHERE option_name = 'ext_life';\n" | sql
    : > "$TMP"
    : > "$TMP.h"
    curl -s -o "$TMP" -D "$TMP.h" "$BASE$path"
    status=$(head -1 "$TMP.h" | cut -d' ' -f2)
    # shutdown runs after the response is sent: wait for its line.
    seen=""
    for _ in $(seq 1 50); do
      seen=$(logged)
      case "$path" in *ext_life=*) printf '%s' "$seen" | xxd -r -p | grep -q '^shutdown ' && break ;; *) break ;; esac
      sleep 0.1
    done
    printf '%s\t%s\t%s\t%s\t%s\t%s\n' "$state" "$path" "$status" \
      "$(header Location)" "$(header X-Redirect-By)" "$seen" >> "$OUT"
  done
  sql < "$OPTIONS"
done
wc -l "$OUT"
