#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records the PHP oracle's answers to the Dashboard's Events and News
# widget with requests to other hosts blocked (WP_HTTP_BLOCK_EXTERNAL, by
# reference/events-news/blocked.php), as HyScribe's are while
# HTTP_OUTBOUND is off: each case of reference/events-news/cases.list as
# its role (reference/admin-menu/as-role.php), into
# crates/hyscribe-admin/tests/golden/events-news.tsv:
#   case<TAB>status<TAB>content type<TAB>hex(body)<TAB>hex(the news cache after)
# The news cache is the transient dash_v2_<md5> and its timeout's distance
# from the request, or - for none. The news cases run in order, the first
# filling the cache. Then the dashboard over that cache:
#   dashboard<TAB>200<TAB>-<TAB>hex(its div.wordpress-news)<TAB>-
# Writes transients and deletes them after: start from a fresh db.sh up,
# then php.sh up, and take both down after.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
DB="${HYSCRIBE_DB_CONTAINER:-hyscribe-default-install-db}"
BASE="${HYSCRIBE_PHP_URL:-http://127.0.0.1:8081}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
HERE="$ROOT/reference/events-news"
OUT="$ROOT/crates/hyscribe-admin/tests/golden/events-news.tsv"
MU=/var/www/html/wp-content/mu-plugins
TMP=$(mktemp -d)
sql() { "$DOCKER" exec -i "$DB" mariadb -uroot -preference-only wordpress "$@"; }
forget() { echo "DELETE FROM wp_options WHERE option_name LIKE '%transient%dash_v2_%' OR option_name LIKE '%transient%community-events%';" | sql; }
cleanup() {
  rm -rf "$TMP"
  forget
  "$DOCKER" exec "$NAME" rm -f "$MU/hyscribe-as-role.php" "$MU/hyscribe-blocked.php"
  "$ROOT/reference/admin-look/look.sh" remove || true
}
trap cleanup EXIT
"$ROOT/reference/admin-look/look.sh" add
"$DOCKER" exec -i "$NAME" sh -c "mkdir -p $MU && cat > $MU/hyscribe-as-role.php" < "$ROOT/reference/admin-menu/as-role.php"
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-blocked.php" < "$HERE/blocked.php"
forget
nonce=$("$DOCKER" exec "$NAME" php -r 'require "/var/www/html/wp-load.php"; wp_set_current_user( 1 ); echo wp_create_nonce( "community_events" );')
cache() {
  sql -N -e "SELECT CONCAT(option_name, '=', option_value) FROM wp_options WHERE option_name LIKE '_transient_dash_v2_%' UNION ALL SELECT CONCAT('timeout=', CAST(option_value AS SIGNED) - $1) FROM wp_options WHERE option_name LIKE '_transient_timeout_dash_v2_%'" < /dev/null
}
hex() { xxd -p | tr -d '\n'; }
: > "$OUT"
while IFS=$'\t' read -r case role method data sent; do
  data="action=$data"
  case $sent in
    valid) data="$data&_wpnonce=$nonce" ;;
    wrong) data="$data&_wpnonce=0123456789" ;;
  esac
  args=(-g -s -o "$TMP/body" -D "$TMP/head" -w '%{http_code}' -b "hyscribe_role=$role")
  url="$BASE/wp-admin/admin-ajax.php"
  if [ "$method" = POST ]; then
    args+=(-H 'Content-Type: application/x-www-form-urlencoded' --data-raw "$data")
  else
    url="$url?$data"
  fi
  now=$(date +%s)
  status=$(curl "${args[@]}" "$url")
  kind=$(grep -i '^content-type:' "$TMP/head" | tail -1 | cut -d' ' -f2- | tr -d '\r')
  kept=$(cache "$now")
  printf '%s\t%s\t%s\t%s\t%s\n' "$case" "$status" "${kind:--}" "$(hex < "$TMP/body")" "$( [ -n "$kept" ] && printf '%s' "$kept" | hex || echo -)" >> "$OUT"
done < <(grep -v '^#' "$HERE/cases.list")
curl -s -o "$TMP/page" -b 'hyscribe_role=administrator' "$BASE/wp-admin/index.php"
news=$(php -r '$p = file_get_contents( $argv[1] ); $at = strpos( $p, "<div class=\"wordpress-news hide-if-no-js\">" ); $end = strpos( $p, "<p class=\"community-events-footer\">", $at ); echo substr( $p, $at, $end - $at );' "$TMP/page")
printf 'dashboard\t200\t-\t%s\t-\n' "$(printf '%s' "$news" | hex)" >> "$OUT"
wc -l "$OUT"
