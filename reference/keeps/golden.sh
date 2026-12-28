#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records what WordPress answers while a plugin (keeps.php, which the test
# extension crates/hyscribe-ext/guest/keeps stands in for) keeps things from
# visitors, in each state of `ext_hooks`, for the requests of requests.list as
# a visitor over content.sql, into crates/hyscribe-http/tests/golden/keeps.tsv:
#   state<TAB>url<TAB>status<TAB>headers<TAB>hex(body)
# (`body` of a page: its comments, by ID, its feed links and what the plugin printed or gave it; `headers`: Location, X-WP-Total, X-WP-TotalPages, Link and the plugin's own
# X-Keep-*, one JSON object). The plugin is a must-use plugin with cron off for
# the run; the content is deleted and the options table put back after. Needs
# php.sh up over a fresh db.sh up, answering as http://127.0.0.1:8081
# (HYSCRIBE_PHP_HOME when HYSCRIBE_PHP_PORT is another); needs jq.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
DB="${HYSCRIBE_DB_CONTAINER:-hyscribe-default-install-db}"
BASE=http://127.0.0.1:8081
PORT="${HYSCRIBE_PHP_PORT:-8081}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
OUT="$ROOT/crates/hyscribe-http/tests/golden/keeps.tsv"
MU=/var/www/html/wp-content/mu-plugins
TMP=$(mktemp)
HEADERS=$(mktemp)
OPTIONS=$(mktemp)
sql() { "$DOCKER" exec -i "$DB" mariadb -uroot -preference-only wordpress "$@"; }
"$DOCKER" exec "$DB" mariadb-dump -uroot -preference-only wordpress wp_options > "$OPTIONS"
cleanup() {
  sql <<'SQL'
DELETE FROM wp_comments WHERE comment_ID BETWEEN 871 AND 875;
DELETE FROM wp_term_relationships WHERE object_id BETWEEN 871 AND 876;
DELETE FROM wp_postmeta WHERE post_id BETWEEN 871 AND 876;
DELETE FROM wp_posts WHERE ID BETWEEN 871 AND 876;
DELETE FROM wp_term_taxonomy WHERE term_taxonomy_id = 870;
DELETE FROM wp_terms WHERE term_id = 870;
SQL
  sql < "$OPTIONS"
  rm -f "$TMP" "$HEADERS" "$OPTIONS"
  "$DOCKER" exec "$NAME" rm -rf "$MU/hyscribe-keeps.php" "$MU/hyscribe-keeps"
}
trap cleanup EXIT
sql < "$ROOT/reference/keeps/content.sql"
"$DOCKER" exec "$NAME" mkdir -p "$MU/hyscribe-keeps"
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-keeps/keeps.php" < "$ROOT/reference/keeps/keeps.php"
printf '<?php\ndefine( "DISABLE_WP_CRON", true );\nrequire __DIR__ . "/hyscribe-keeps/keeps.php";\n' |
  "$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-keeps.php"
# Apache's opcache looks for a changed file every two seconds.
sleep 3
: > "$OUT"
grep -v '^#' "$ROOT/reference/keeps/requests.list" | while IFS=$'\t' read -r state url; do
  value=$([ "$state" = - ] && echo '' || echo "$state")
  printf "DELETE FROM wp_options WHERE option_name = 'ext_hooks';\nINSERT INTO wp_options (option_name, option_value, autoload) VALUES ('ext_hooks', '%s', 'auto');\n" "$value" | sql
  status=$(curl -s -D "$HEADERS" --connect-to "127.0.0.1:8081:127.0.0.1:$PORT" -o "$TMP" -w '%{http_code}' "$BASE$url" < /dev/null)
  kept=$(tr -d '\r' < "$HEADERS" | grep -iE '^(location|x-wp-total|x-wp-totalpages|link|x-keep-[a-z_]+): ' |
    jq -Rnc '[inputs | capture("^(?<key>[^:]+): (?<value>.*)$") | .key |= ascii_downcase] | group_by(.key) | map({key: .[0].key, value: (map(.value) | join(", "))}) | from_entries')
  case "$url" in
    *rest_route=* | *feed=*) ;;
    *)
      grep -oE 'comment-[0-9]+|<!-- keep.*-->|--wp--custom--keep: [^;]*|<link rel="alternate" type="application/rss\+xml"[^>]*>|^@font-face.*Keep.*' "$TMP" > "$TMP.kept" || true
      mv "$TMP.kept" "$TMP"
      ;;
  esac
  printf '%s\t%s\t%s\t%s\t%s\n' "$state" "$url" "$status" "$kept" "$(xxd -p "$TMP" | tr -d '\n')" >> "$OUT"
done
cut -f1-4 "$OUT"
