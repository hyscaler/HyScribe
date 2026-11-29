#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records the front end URLs the plugin the test extension stands in for
# (reference/plugins/hyscribe-test) answers, its rewrite rules and query
# vars on init and its parse_request and template_redirect callbacks, as
# PHP serves them to a visitor with plain permalinks and then with
# /%postname%/, the requests of requests.list:
# - crates/hyscribe-http/tests/golden/extension-front.tsv:
#   state<TAB>path<TAB>status<TAB>Content-Type<TAB>Location<TAB>X-Redirect-By<TAB>X-Robots-Tag<TAB>Pragma<TAB>Cache-Control<TAB>Expires<TAB>hex(body)
# - crates/hyscribe-http/tests/golden/extension-rules.tsv: the rewrite
#   rules under /%postname%/ with the plugin's, in order: regex<TAB>query
# The plugin is loaded as a must-use plugin, with cron off, for the run and
# removed after; the options table is put back after each state, as the
# first pretty request writes rewrite_rules. Needs php.sh up over a fresh
# db.sh up.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
DB="${HYSCRIBE_DB_CONTAINER:-hyscribe-default-install-db}"
BASE="${HYSCRIBE_PHP_URL:-http://127.0.0.1:8081}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
HERE="$ROOT/reference/front-routes"
OUT="$ROOT/crates/hyscribe-http/tests/golden/extension-front.tsv"
RULES="$ROOT/crates/hyscribe-http/tests/golden/extension-rules.tsv"
MU=/var/www/html/wp-content/mu-plugins
TMP=$(mktemp)
OPTIONS=$(mktemp)
sql() { "$DOCKER" exec -i "$DB" mariadb -uroot -preference-only wordpress "$@"; }
"$DOCKER" exec "$DB" mariadb-dump -uroot -preference-only wordpress wp_options > "$OPTIONS"
cleanup() {
  sql < "$OPTIONS"
  rm -f "$TMP" "$TMP.h" "$OPTIONS"
  "$DOCKER" exec "$NAME" rm -rf "$MU/hyscribe-front.php" "$MU/hyscribe-test"
}
trap cleanup EXIT
"$DOCKER" exec "$NAME" mkdir -p "$MU/hyscribe-test"
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-test/hyscribe-test.php" < "$ROOT/reference/plugins/hyscribe-test/hyscribe-test.php"
printf '<?php\ndefine( "DISABLE_WP_CRON", true );\nrequire __DIR__ . "/hyscribe-test/hyscribe-test.php";\n' |
  "$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-front.php"
# Apache's opcache looks for a changed file every two seconds.
sleep 3
header() { grep -i "^$1:" "$TMP.h" | head -1 | cut -d' ' -f2- | tr -d '\r' || true; }
: > "$OUT"
for state in plain pretty; do
  if [ "$state" = pretty ]; then
    printf "UPDATE wp_options SET option_value = '/%%postname%%/' WHERE option_name = 'permalink_structure';\nDELETE FROM wp_options WHERE option_name = 'rewrite_rules';\n" | sql
    # As wp_rewrite_rules() makes them, with $matches[n].
    "$DOCKER" exec "$NAME" php -r 'require "/var/www/html/wp-load.php"; $GLOBALS["wp_rewrite"]->matches = "matches"; foreach ( $GLOBALS["wp_rewrite"]->rewrite_rules() as $regex => $query ) { echo $regex, "\t", $query, "\n"; }' > "$RULES"
  fi
  grep -v '^#' "$HERE/requests.list" | awk -F'\t' -v s="$state" '$1 == s { print $2 }' | while read -r path; do
    : > "$TMP"
    : > "$TMP.h"
    curl -s -o "$TMP" -D "$TMP.h" "$BASE$path"
    status=$(head -1 "$TMP.h" | cut -d' ' -f2)
    printf '%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\n' "$state" "$path" "$status" \
      "$(header Content-Type)" "$(header Location)" "$(header X-Redirect-By)" "$(header X-Robots-Tag)" \
      "$(header Pragma)" "$(header Cache-Control)" "$(header Expires)" "$(xxd -p "$TMP" | tr -d '\n')" >> "$OUT"
  done
  sql < "$OPTIONS"
done
wc -l "$OUT" "$RULES"
