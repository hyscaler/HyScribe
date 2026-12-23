#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records the front end of an extension's post types and taxonomies: the
# plugin the test extension stands in for (reference/plugins/hyscribe-test)
# with the option `ext_catalog` set registers a shop's types, over
# content.sql, for a visitor with plain permalinks, /%postname%/ and
# /blog/%postname%/, the requests of requests.list:
# - crates/hyscribe-http/tests/golden/catalog.tsv:
#   state<TAB>path<TAB>status<TAB>Content-Type<TAB>Location<TAB>X-Redirect-By<TAB>body
#   where the body is hex for plain text and the SHA-256 of the page, the
#   RSD link and its newline taken out, otherwise; the pages are kept in target/pages/catalog
# - crates/hyscribe-http/tests/golden/catalog-rules.tsv: the rewrite rules
#   of each pretty structure, `setup<TAB>structure` then regex<TAB>query
# The plugin is a must-use plugin, with cron off, for the run; the content
# is deleted and the options table put back after each state. Needs
# php.sh up over a fresh db.sh up; HYSCRIBE_PHP_PORT reaches a PHP whose
# home stays http://127.0.0.1:8081. HYSCRIBE_CATALOG_ONLY, a regular
# expression, records only the requests whose path matches, into
# catalog.tsv.only, for plain text answers added to a recorded list.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
DB="${HYSCRIBE_DB_CONTAINER:-hyscribe-default-install-db}"
PORT="${HYSCRIBE_PHP_PORT:-8081}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
HERE="$ROOT/reference/catalog"
OUT="$ROOT/crates/hyscribe-http/tests/golden/catalog.tsv"
RULES="$ROOT/crates/hyscribe-http/tests/golden/catalog-rules.tsv"
PAGES="$ROOT/target/pages/catalog"
ONLY="${HYSCRIBE_CATALOG_ONLY:-}"
[ -z "$ONLY" ] || { OUT="$OUT.only"; RULES=/dev/null; }
MU=/var/www/html/wp-content/mu-plugins
TMP=$(mktemp)
OPTIONS=$(mktemp)
sql() { "$DOCKER" exec -i "$DB" mariadb -uroot -preference-only wordpress "$@"; }
"$DOCKER" exec "$DB" mariadb-dump -uroot -preference-only wordpress wp_options > "$OPTIONS"
remove() {
  sql <<'SQL'
DELETE FROM wp_term_relationships WHERE object_id BETWEEN 951 AND 970 OR term_taxonomy_id = 960;
DELETE FROM wp_posts WHERE ID BETWEEN 951 AND 970;
DELETE FROM wp_term_taxonomy WHERE term_taxonomy_id BETWEEN 951 AND 960;
DELETE FROM wp_terms WHERE term_id BETWEEN 951 AND 960;
SQL
  sql < "$OPTIONS"
}
cleanup() {
  remove
  rm -f "$TMP" "$TMP.h" "$OPTIONS"
  "$DOCKER" exec "$NAME" rm -rf "$MU/hyscribe-catalog.php" "$MU/hyscribe-test"
}
trap cleanup EXIT
"$DOCKER" exec "$NAME" mkdir -p "$MU/hyscribe-test"
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-test/hyscribe-test.php" < "$ROOT/reference/plugins/hyscribe-test/hyscribe-test.php"
printf '<?php\ndefine( "DISABLE_WP_CRON", true );\nrequire __DIR__ . "/hyscribe-test/hyscribe-test.php";\n' |
  "$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-catalog.php"
# Apache's opcache looks for a changed file every two seconds.
sleep 3
header() { grep -i "^$1:" "$TMP.h" | head -1 | cut -d' ' -f2- | tr -d '\r' || true; }
mkdir -p "$PAGES"
: > "$OUT"
: > "$RULES"
for state in plain pretty front; do
  sql < "$HERE/content.sql"
  structure=
  case "$state" in
    pretty) structure='/%postname%/' ;;
    front) structure='/blog/%postname%/' ;;
  esac
  if [ -n "$structure" ]; then
    printf "UPDATE wp_options SET option_value = '%s' WHERE option_name = 'permalink_structure';\nDELETE FROM wp_options WHERE option_name = 'rewrite_rules';\n" "$structure" | sql
    printf 'setup\t%s\n' "$structure" >> "$RULES"
    # As wp_rewrite_rules() makes them, with $matches[n].
    "$DOCKER" exec "$NAME" php -r 'require "/var/www/html/wp-load.php"; $GLOBALS["wp_rewrite"]->matches = "matches"; foreach ( $GLOBALS["wp_rewrite"]->rewrite_rules() as $regex => $query ) { echo $regex, "\t", $query, "\n"; }' >> "$RULES"
  fi
  n=0
  grep -v '^#' "$HERE/requests.list" | awk -F'\t' -v s="$state" '$1 == s { print $2 }' | { grep -E -e "${ONLY:-.}" || true; } | while read -r path; do
    : > "$TMP"
    : > "$TMP.h"
    curl -s -o "$TMP" -D "$TMP.h" --connect-to "127.0.0.1:8081:127.0.0.1:$PORT" "http://127.0.0.1:8081$path"
    status=$(head -1 "$TMP.h" | cut -d' ' -f2)
    type=$(header Content-Type)
    if [[ "$type" == text/plain* ]]; then
      body=$(xxd -p "$TMP" | tr -d '\n')
    else
      n=$((n + 1))
      perl -0pi -e 's#<link rel="EditURI".*?/>\n##gs' "$TMP"
      cp "$TMP" "$PAGES/$state-$n.html"
      body="sha256:$(sha256sum "$TMP" | cut -d' ' -f1)"
    fi
    printf '%s\t%s\t%s\t%s\t%s\t%s\t%s\n' "$state" "$path" "$status" "$type" \
      "$(header Location)" "$(header X-Redirect-By)" "$body" >> "$OUT"
  done
  remove
done
wc -l "$OUT" "$RULES"
