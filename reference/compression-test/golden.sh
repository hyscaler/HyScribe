#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records the PHP oracle's answers to the admin footer's compression test,
# wp_ajax_wp_compression_test() at admin-ajax.php?action=wp-compression-test,
# as the case's role (reference/admin-menu/as-role.php), for each case of
# reference/compression-test/cases.list from its option can_compress_scripts,
# as crates/hyscribe-http/tests/golden/compression-test.tsv:
#   case<TAB>status<TAB>headers<TAB>hex(body)<TAB>option
# headers are Content-Type, Content-Encoding, Cache-Control and Expires, and
# Last-Modified when sent (as set), joined by |; a compressed body is kept
# decoded; option is the stored value and its autoload after, or - for none.
# Then the dashboard without the option, and with it at 0 and at 1:
#   page-<value><TAB>200<TAB>-<TAB>its loaders' c= arguments, and test when it prints the test<TAB><value>
# (the value none for no option).
# Writes the option: start from a fresh db.sh up, then php.sh up, and take
# both down after.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
DB="${HYSCRIBE_DB_CONTAINER:-hyscribe-default-install-db}"
BASE="${HYSCRIBE_PHP_URL:-http://127.0.0.1:8081}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
HERE="$ROOT/reference/compression-test"
OUT="$ROOT/crates/hyscribe-http/tests/golden/compression-test.tsv"
MU=/var/www/html/wp-content/mu-plugins
TMP=$(mktemp -d)
sql() { "$DOCKER" exec -i "$DB" mariadb -uroot -preference-only wordpress "$@"; }
cleanup() {
  rm -rf "$TMP"
  echo "DELETE FROM wp_options WHERE option_name = 'can_compress_scripts';" | sql
  "$DOCKER" exec "$NAME" rm -f "$MU/hyscribe-as-role.php"
  "$ROOT/reference/admin-look/look.sh" remove || true
}
trap cleanup EXIT
"$ROOT/reference/admin-look/look.sh" add
"$DOCKER" exec -i "$NAME" sh -c "mkdir -p $MU && cat > $MU/hyscribe-as-role.php" < "$ROOT/reference/admin-menu/as-role.php"
nonce=$("$DOCKER" exec "$NAME" php -r 'require "/var/www/html/wp-load.php"; wp_set_current_user( 1 ); echo wp_create_nonce( "update_can_compress_scripts" );')
option() {
  echo "DELETE FROM wp_options WHERE option_name = 'can_compress_scripts';" | sql
  [ "$1" = - ] || echo "INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('can_compress_scripts', '$1', 'on');" | sql
}
stored() {
  sql -N -e "SELECT CONCAT(option_value, ' ', autoload) FROM wp_options WHERE option_name = 'can_compress_scripts'" < /dev/null | grep . || echo -
}
: > "$OUT"
while IFS=$'\t' read -r case role query encoding sent before; do
  option "$before"
  posted=""
  case $query in post:*) posted="${query#post:}" query=- ;; esac
  url="$BASE/wp-admin/admin-ajax.php?action=wp-compression-test"
  [ "$query" = - ] || url="$url&$query"
  case $sent in
    valid) url="$url&_ajax_nonce=$nonce" ;;
    wpnonce) url="$url&_wpnonce=$nonce" ;;
    wrong) url="$url&_ajax_nonce=0123456789" ;;
  esac
  args=(-g -s -o "$TMP/body" -D "$TMP/head" -w '%{http_code}' -b "hyscribe_role=$role")
  [ -z "$posted" ] || args+=(--data "$posted")
  if [ "$encoding" != - ]; then
    IFS='|' read -ra lines <<< "$encoding"
    for line in "${lines[@]}"; do args+=(-H "Accept-Encoding: $line"); done
  fi
  status=$(curl "${args[@]}" "$url")
  fields=$(php -r '
    $head = array();
    foreach ( file( $argv[1], FILE_IGNORE_NEW_LINES ) as $line ) {
      $parts = explode( ":", rtrim( $line, "\r" ), 2 );
      if ( 2 === count( $parts ) ) { $head[ strtolower( $parts[0] ) ] = trim( $parts[1] ); }
    }
    $body = file_get_contents( $argv[2] );
    $encoding = $head["content-encoding"] ?? "";
    if ( "deflate" === $encoding ) { $body = gzinflate( $body ); }
    if ( "gzip" === $encoding ) { $body = gzdecode( $body ); }
    $shown = array();
    foreach ( array( "content-type", "content-encoding", "cache-control", "expires" ) as $name ) {
      $shown[] = $head[ $name ] ?? "-";
    }
    $shown[] = isset( $head["last-modified"] ) ? "last-modified" : "-";
    echo implode( "|", $shown ), "\t", bin2hex( $body );' "$TMP/head" "$TMP/body")
  printf '%s\t%s\t%s\t%s\n' "$case" "$status" "$fields" "$(stored)" >> "$OUT"
done < <(grep -v '^#' "$HERE/cases.list")
for value in - 0 1; do
  option "$value"
  curl -s -o "$TMP/page" -b 'hyscribe_role=administrator' "$BASE/wp-admin/index.php"
  seen=$(grep -oE 'load-(scripts|styles)\.php\?c=[^&]*' "$TMP/page" | sort -u | tr '\n' ' ')
  grep -q wp-compression-test "$TMP/page" && seen="${seen}test"
  [ "$value" != - ] || value=none
  printf 'page-%s\t200\t-\t%s\t%s\n' "$value" "${seen% }" "$value" >> "$OUT"
done
wc -l "$OUT"
