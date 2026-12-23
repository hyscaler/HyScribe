#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records what the PHP oracle answers the password form of a protected post
# and what it then shows, over reference/postpass/content.sql (post 1 and
# page 2 with the password pw and a comment each, which it adds and removes):
#   crates/hyscribe-http/tests/golden/postpass-submit.tsv
#     case<TAB>status<TAB>Location<TAB>wp-postpass Set-Cookie lines, joined by |
#     <TAB>Cache-Control<TAB>hex(body)
#     for each line of submit.list; the hash is %hash% once PHP's phpass has
#     verified it against the password posted (mask.py), the date %expires%.
#   crates/hyscribe-http/tests/golden/postpass-views.tsv
#     path<TAB>Referer<TAB>state<TAB>status<TAB>Location<TAB>Content-Type<TAB>Cache-Control
#     <TAB>sha256(body)   for each line of views.list with no cookie, a
#     wrong one (the hash of another password), a plain one (the password
#     itself) and the right one (what PHP's own submit set; its salt is random, so no cookie is kept); the pages are
#     kept as hex in target/pages/postpass.tsv.
# Start from a fresh db.sh up and php.sh up (HYSCRIBE_PHP_HOME=http://127.0.0.1:8081
# with the slot's own HYSCRIBE_PHP_PORT, the requests carrying that Host),
# and take both down after: page views write the navigation post.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
DB="${HYSCRIBE_DB_CONTAINER:-hyscribe-default-install-db}"
BASE="http://127.0.0.1:${HYSCRIBE_PHP_PORT:-8081}"
HOST="${HYSCRIBE_PHP_HOME:-http://127.0.0.1:8081}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
HERE="$ROOT/reference/postpass"
GOLDEN="$ROOT/crates/hyscribe-http/tests/golden"
PAGES="$ROOT/target/pages/postpass.tsv"
TMP=$(mktemp -d)
sql() { "$DOCKER" exec -i "$DB" mariadb -uroot -preference-only wordpress "$@"; }
MU=/var/www/html/wp-content/mu-plugins
cleanup() {
  sql < "$HERE/undo.sql" || true
  "$DOCKER" exec "$NAME" rm -f "$MU/hyscribe-options.php"
  rm -rf "$TMP"
}
trap cleanup EXIT
"$DOCKER" exec "$NAME" mkdir -p "$MU"
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-options.php" < "$ROOT/reference/pages/options.php"
sql -e "DELETE FROM wp_posts WHERE post_type = 'wp_navigation'"
sql < "$HERE/content.sql"
HASH=$(printf '%s' "$HOST" | md5sum | cut -d' ' -f1)
COOKIE="wp-postpass_$HASH"
mkdir -p "$(dirname "$PAGES")"

# send <method> <target> <referer or -> <kind> <body>: the answer in $TMP/head and $TMP/body.
send() {
  local method=$1 target=$2 referer=$3 kind=$4 body=$5; shift 5
  local args=(-g -s -o "$TMP/body" -D "$TMP/head" -A 'HyScribe oracle' -H "Host: ${HOST#http://}")
  [ "$referer" = - ] || args+=(-e "$referer")
  case $kind in
    form) args+=(-H 'Expect:' -H 'Content-Type: application/x-www-form-urlencoded' --data-binary "$body") ;;
    json) args+=(-H 'Expect:' -H 'Content-Type: application/json' --data-binary "$body") ;;
  esac
  if [ "$method" = HEAD ]; then args+=(--head); else args+=(-X "$method"); fi
  curl "${args[@]}" "$@" "$BASE$target"
  head -1 "$TMP/head" | cut -d' ' -f2
}
header() { { grep -i "^$1:" "$TMP/head" || true; } | head -1 | cut -d' ' -f2- | tr -d '\r'; }

: > "$GOLDEN/postpass-submit.tsv"
while IFS=$'\t' read -r case method target referer kind body; do
  printf '%s' "$body" > "$TMP/sent"
  status=$(send "$method" "$target" "$referer" "$kind" "$body")
  location=$(header location)
  cookies=$(python3 -I "$HERE/mask.py" "$TMP/head" "$kind" "$TMP/sent" "$DOCKER" "$NAME")
  [ "$method" = HEAD ] && : > "$TMP/body"
  printf '%s\t%s\t%s\t%s\t%s\t%s\n' "$case" "$status" "$location" "$cookies" "$(header cache-control)" \
    "$(xxd -p < "$TMP/body" | tr -d '\n')" >> "$GOLDEN/postpass-submit.tsv"
done < <(grep -v '^#' "$HERE/submit.list")
wc -l "$GOLDEN/postpass-submit.tsv"

# What PHP's own submit sets for a password: the cookie's value as sent.
given() {
  send POST /wp-login.php?action=postpass - form "post_password=$1&redirect_to=%2F%3Fp%3D1" > /dev/null
  grep -i "^set-cookie: $COOKIE=" "$TMP/head" | head -1 | sed -E "s/^[^=]*=([^;]*);.*/\1/"
}
right=$(given pw)
wrong=$(given other)
plain=pw
: > "$GOLDEN/postpass-views.tsv"
: > "$PAGES"
while IFS=$'\t' read -r path referer; do
  [ "$referer" != self ] || referer="$HOST$path"
  for state in none wrong plain right; do
    case $state in
      none) value= ;;
      wrong) value=$wrong ;;
      plain) value=$plain ;;
      right) value=$right ;;
    esac
    jar=()
    [ -z "$value" ] || jar=(-b "$COOKIE=$value")
    status=$(send GET "$path" "$referer" none '' ${jar[@]+"${jar[@]}"})
    # An embed has random IDs and secrets: only its classes and excerpt are kept.
    case $path in
      *embed=true*) grep -E 'class="wp-embed post-|class="wp-embed-excerpt"' "$TMP/body" > "$TMP/kept" || true; mv "$TMP/kept" "$TMP/body" ;;
    esac
    # The page without its RSD link, which HyScribe does not print, and its hash.
    { read -r page; read -r hash; } < <(python3 -I "$ROOT/reference/pages/ttd-body.py" "$TMP/body")
    printf '%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\n' "$path" "$referer" "$state" "$status" "$(header location)" \
      "$(header content-type)" "$(header cache-control)" "$hash" >> "$GOLDEN/postpass-views.tsv"
    printf '%s\t%s\t%s\t%s\n' "$path" "$referer" "$state" "$page" >> "$PAGES"
  done
done < <(grep -v '^#' "$HERE/views.list")
wc -l "$GOLDEN/postpass-views.tsv"
