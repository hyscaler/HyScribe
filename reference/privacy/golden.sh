#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records PHP carrying out personal data requests through admin-ajax.php,
# page by page, over reference/rest/users.sql and reference/privacy/content.sql,
# for each request of cases.list in order, each on what the ones before left, into
# crates/hyscribe-http/tests/golden/privacy.tsv:
#   who<TAB>flags<TAB>body sent<TAB>status<TAB>time<TAB>hex(answer)<TAB>hex(what it did)
# where time is the answer's Date in Unix seconds, and what it did are the
# lines of state.sql's rows that went, each after a `-`, and that came,
# after a `+`, sorted, then the mails handed to wp_mail() (capture.php)
# and the exports folder with the files written (files.php), each random
# key `%key%`. A field longer than 40,000 characters is `sha256:` and its
# hash, and is kept in target/pages/privacy.tsv. Then, with ip.list's
# addresses, wp_privacy_anonymize_ip() into
# crates/hyscribe-write/tests/golden/anonymize-ip.tsv:
#   address<TAB>anonymized, or `error` where PHP stops
# With `gaps` as its argument, gaps.list goes into privacy-gaps.tsv: lists over
# requests that expired, an export mailed in a named zone and under a changed
# expiry, and callbacks around core's on the two page filters (gaps.php).
# With `extension` as its argument, the plugin the test extension stands in
# for is active in its `personal` state (reference/plugins/hyscribe-test):
# the requests of extension.list go into privacy-extension.tsv, its `page`
# rows an admin page and what personal data has on it, a line each: the
# counts of exporters and erasers and the policy guide's sections.
# Needs reference/default-install/php.sh up over a fresh db.sh up; it logs in
# and leaves its rows, so reset the database after.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
DB="${HYSCRIBE_DB_CONTAINER:-hyscribe-default-install-db}"
BASE="${HYSCRIBE_PHP_URL:-http://127.0.0.1:${HYSCRIBE_PHP_PORT:-8081}}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
HERE="$ROOT/reference/privacy"
MODE="${1:-core}"
LIST="$HERE/cases.list"
OUT="$ROOT/crates/hyscribe-http/tests/golden/privacy.tsv"
RAW="$ROOT/target/pages/privacy.tsv"
if [ "$MODE" = extension ]; then
  LIST="$HERE/extension.list"
  OUT="$ROOT/crates/hyscribe-http/tests/golden/privacy-extension.tsv"
  RAW="$ROOT/target/pages/privacy-extension.tsv"
fi
if [ "$MODE" = gaps ]; then
  LIST="$HERE/gaps.list"
  OUT="$ROOT/crates/hyscribe-http/tests/golden/privacy-gaps.tsv"
  RAW="$ROOT/target/pages/privacy-gaps.tsv"
fi
OUT="${HYSCRIBE_GOLDEN_OUT:-$OUT}"
PLUGIN=/var/www/html/wp-content/plugins/hyscribe-test
MU=/var/www/html/wp-content/mu-plugins
HOST='Host: 127.0.0.1:8081'
TMP=$(mktemp -d)
sql() { "$DOCKER" exec -i "$DB" mariadb -uroot -preference-only wordpress "$@"; }
cleanup() {
  rm -rf "$TMP"
  "$DOCKER" exec "$NAME" rm -rf "$PLUGIN"
  "$DOCKER" exec "$NAME" rm -rf "$MU/hyscribe-capture.php" "$MU/hyscribe-gaps.php" /tmp/hyscribe-mails /tmp/hyscribe-seen \
    /var/www/html/wp-content/uploads/wp-personal-data-exports
}
trap cleanup EXIT
"$DOCKER" exec "$NAME" sh -c "mkdir -p $MU /var/www/html/wp-content/uploads && chown www-data /var/www/html/wp-content/uploads"
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-capture.php" < "$HERE/capture.php"
cat "$ROOT/reference/rest/users.sql" "$HERE/content.sql" | sql
if [ "$MODE" = gaps ]; then
  "$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-gaps.php" < "$HERE/gaps.php"
fi
if [ "$MODE" = extension ]; then
  "$DOCKER" exec "$NAME" mkdir -p "$PLUGIN"
  "$DOCKER" exec -i "$NAME" sh -c "cat > $PLUGIN/hyscribe-test.php" < "$ROOT/reference/plugins/hyscribe-test/hyscribe-test.php"
  printf "UPDATE wp_options SET option_value = 'a:1:{i:0;s:31:\"hyscribe-test/hyscribe-test.php\";}' WHERE option_name = 'active_plugins'; INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('ext_hooks', 'personal', 'auto');\n" | sql
fi
curl -s -o /dev/null -H "$HOST" "$BASE/"
for who in administrator editor subscriber keeper; do
  login=$who
  [ "$who" = administrator ] && login=admin
  curl -s -D "$TMP/login" -o /dev/null -H "$HOST" -b 'wordpress_test_cookie=WP%20Cookie%20check' \
    --data-urlencode "log=$login" --data-urlencode 'pwd=reference-only-password' -d 'testcookie=1' "$BASE/wp-login.php"
  grep -i '^set-cookie:' "$TMP/login" | sed -E 's/^[^:]+: ([^;]+);.*/\1/' | tr -d '\r' | paste -sd ';' > "$TMP/$who.jar"
done
: > "$TMP/visitor.jar"
masked() { sed -E 's/(wp-personal-data-file-)[A-Za-z0-9]{32}(\.zip)/\1%key%\2/g'; }
state() { sql -N -B --raw < "$HERE/state.sql" | masked | LC_ALL=C sort; }
state > "$TMP/before"
mkdir -p "$(dirname "$RAW")"
: > "$OUT"
: > "$RAW"
kept() {
  if [ "${#1}" -gt 40000 ]; then echo "sha256:$(printf '%s' "$1" | sha256sum | cut -c1-64)"; else printf '%s' "$1"; fi
}
while IFS=$'\t' read -r who flags body; do
  case $who in
    '#'*|'') continue ;;
    '!sql') printf '%s\n' "$body" | sql; state > "$TMP/before"; printf '%s\t%s\t%s\n' "$who" "$flags" "$body" >> "$OUT"; continue ;;
    '!expiry'|'!pages')
      opt=gaps_${who#!}
      printf "INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('%s', '%s', 'auto') ON DUPLICATE KEY UPDATE option_value = VALUES(option_value);\n" "$opt" "$body" | sql
      printf '%s\t%s\t%s\n' "$who" "$flags" "$body" >> "$OUT"; continue ;;
  esac
  if [ "$flags" = page ]; then
    curl -s -o "$TMP/body" -H "$HOST" -H "Cookie: $(cat "$TMP/$who.jar")" "$BASE/wp-admin/$body"
    answer=$(php -r 'preg_match_all( "#data-(?:exporters|erasers)-count=\"[0-9]+\"|<h4 class=\"privacy-settings-accordion-heading\">.*?</button>\s*</div>\s*</div>#s", file_get_contents( $argv[1] ), $m );
      echo implode( "\n", array_filter( $m[0], fn( $part ) => ! str_contains( $part, "accordion-block-1\"" ) ) );' "$TMP/body" | xxd -p | tr -d '\n')
    did=
    if [ "$MODE" = gaps ]; then
      state > "$TMP/after"
      did=$({ LC_ALL=C comm -23 "$TMP/before" "$TMP/after" | sed 's/^/-/'; LC_ALL=C comm -13 "$TMP/before" "$TMP/after" | sed 's/^/+/'; } | xxd -p | tr -d '\n')
      mv "$TMP/after" "$TMP/before"
    fi
    printf '%s\t%s\t%s\t200\t0\t%s\t%s\n' "$who" "$flags" "$body" "$answer" "$did" | tee -a "$RAW" >> "$OUT"
    continue
  fi
  kind=$(sed -E 's/^action=(wp-privacy-[a-z]+-personal-data).*/\1/' <<< "$body")
  id=$(grep -oE '&id=[^&]*' <<< "$body" | cut -d= -f2 || true)
  cookie=$(cat "$TMP/$who.jar")
  nonce=$(curl -s -G -H "$HOST" -H "Cookie: $cookie" --data-urlencode "hyscribe_nonce=$kind-$id" "$BASE/")
  mail=send
  [ "$flags" = nomail ] && mail=fail
  curl -s -D "$TMP/headers" -o "$TMP/body" -H "$HOST" -H "Cookie: $cookie" -H "X-HyScribe-Mail: $mail" \
    --data-raw "${body//%nonce%/$nonce}" "$BASE/wp-admin/admin-ajax.php"
  status=$(head -n 1 "$TMP/headers" | cut -d ' ' -f 2)
  date=$(date -u -d "$(grep -i '^date:' "$TMP/headers" | cut -d ' ' -f 2- | tr -d '\r')" +%s)
  answer=$(sed -E 's/(wp-personal-data-file-)[A-Za-z0-9]{32}(\.zip)/\1%key%\2/g' "$TMP/body" | xxd -p | tr -d '\n')
  state > "$TMP/after"
  did=$({
    LC_ALL=C comm -23 "$TMP/before" "$TMP/after" | sed 's/^/-/'
    LC_ALL=C comm -13 "$TMP/before" "$TMP/after" | sed 's/^/+/'
    "$DOCKER" exec -i "$NAME" php < "$HERE/files.php" | masked
  } | xxd -p | tr -d '\n')
  mv "$TMP/after" "$TMP/before"
  printf '%s\t%s\t%s\t%s\t%s\t' "$who" "$flags" "$body" "$status" "$date" | tee -a "$RAW" >> "$OUT"
  printf '%s\t%s\n' "$(kept "$answer")" "$(kept "$did")" >> "$OUT"
  printf '%s\t%s\n' "$answer" "$did" >> "$RAW"
done < "$LIST"
wc -l "$OUT"
[ "$MODE" = core ] || exit 0
"$DOCKER" exec -i "$NAME" sh -c 'cat > /tmp/ip.list' < "$HERE/ip.list"
"$DOCKER" exec "$NAME" php -d display_errors=0 -r 'require "/var/www/html/wp-load.php";
  foreach ( file( "/tmp/ip.list", FILE_IGNORE_NEW_LINES ) as $ip ) {
    try { $to = wp_privacy_anonymize_ip( $ip ); } catch ( Throwable $e ) { $to = "error"; }
    echo $ip, "\t", $to, "\n";
  }' 2>/dev/null \
  > "$ROOT/crates/hyscribe-write/tests/golden/anonymize-ip.tsv"
