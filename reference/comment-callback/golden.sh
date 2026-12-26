#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records wp_list_comments() with a classic theme's callbacks (ADR 0023) as
# PHP prints it, into crates/hyscribe-http/tests/golden/comment-callback.tsv:
#   page<TAB>options<TAB>hex(path)<TAB>status
#   tag<TAB>name<TAB>hex(value)            the lines of reference/comment-callback/cases.php
# for each request of reference/comment-callback/cases.list, whose first
# column is the options, as reference/pages/options.php takes them, an
# option named _cookie sends the cookies it holds and one named _login logs
# in as that user of reference/rest/users.sql through wp-login.php. Hello Elementor is
# active over the default install with reference/theme-tags/content.sql and
# reference/comment-callback/content.sql, which it adds and deletes after.
#   reference/comment-callback/golden.sh [arguments]
# With `arguments`, records the lists of arguments.list by the arguments of
# wp_list_comments() instead, for the requests of argument-pages.list, over
# arguments.sql too, into comment-arguments.tsv: a list's markup, what it
# returned (`:returned`) and the older and newer links after it (`:links`),
# a text over 64 bytes as its SHA-256, kept whole in target/pages.
# The bare classic theme of reference/appearance/classic is active, put in the
# container for the run: no pinned theme is needed.
# HYSCRIBE_PHP_HOST names the host the requests ask for (127.0.0.1:8081 on a
# private port, where PHP answers as its home address says). Needs
# reference/themes/pin.sh hello-elementor before php.sh up; start from a fresh
# db.sh up (page views write) and reset it after.
set -euo pipefail

SLUG=hello-elementor
RECORD=callback
PLUGIN=cases.php
LIST=cases.list
if [ "${1:-}" = arguments ]; then
  SLUG=hyscribe-classic-fixture
  RECORD=arguments
  PLUGIN=arguments.php
  LIST=argument-pages.list
fi
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
DB="${HYSCRIBE_DB_CONTAINER:-hyscribe-default-install-db}"
BASE="${HYSCRIBE_PHP_BASE:-http://127.0.0.1:${HYSCRIBE_PHP_PORT:-8081}}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
OUT="$ROOT/crates/hyscribe-http/tests/golden/comment-$RECORD.tsv"
MU=/var/www/html/wp-content/mu-plugins
HOSTH=()
[ -z "${HYSCRIBE_PHP_HOST:-}" ] || HOSTH=(-H "Host: $HYSCRIBE_PHP_HOST")
TMP=$(mktemp -d)
HEADERS=$(mktemp)
BODY=$(mktemp)
sql() { "$DOCKER" exec -i "$DB" mariadb -uroot -preference-only wordpress; }
remove() {
  echo "DELETE FROM wp_posts WHERE ID BETWEEN 961 AND 966; DELETE FROM wp_comments WHERE comment_ID BETWEEN 961 AND 975; DELETE FROM wp_postmeta WHERE meta_id BETWEEN 961 AND 981;
    DELETE FROM wp_terms WHERE term_id IN (961, 962, 963); DELETE FROM wp_term_taxonomy WHERE term_taxonomy_id IN (961, 962, 963);
    DELETE FROM wp_term_relationships WHERE term_taxonomy_id IN (961, 962, 963) OR object_id IN (964, 965); DELETE FROM wp_options WHERE option_id IN (961, 962);" | sql
}
cleanup() {
  rm -rf "$HEADERS" "$BODY" "$TMP"
  remove
  echo "DELETE FROM wp_users WHERE ID BETWEEN 701 AND 704; DELETE FROM wp_usermeta WHERE user_id BETWEEN 701 AND 704;" | sql
  "$ROOT/reference/admin-look/look.sh" remove || true
  "$DOCKER" exec "$NAME" rm -f "$MU/hyscribe-options.php" "$MU/hyscribe-cases.php" "$MU/hyscribe-own.php" "$MU/hyscribe-arguments.list"
  [ "$RECORD" = callback ] || "$DOCKER" exec "$NAME" rm -rf "/var/www/html/wp-content/themes/$SLUG"
}
trap cleanup EXIT
"$ROOT/reference/admin-look/look.sh" add
"$DOCKER" exec "$NAME" mkdir -p "$MU"
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-options.php" < "$ROOT/reference/pages/options.php"
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-cases.php" < "$ROOT/reference/comment-callback/$PLUGIN"
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-own.php" < "$ROOT/reference/themes/own-callbacks.php"
sql < "$ROOT/reference/rest/users.sql"
sql < "$ROOT/reference/theme-tags/content.sql"
sql < "$ROOT/reference/comment-callback/content.sql"
if [ "$RECORD" = arguments ]; then
  "$DOCKER" cp "$ROOT/reference/appearance/classic/$SLUG" "$NAME:/var/www/html/wp-content/themes/$SLUG" >/dev/null
  "$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-arguments.list" < "$ROOT/reference/comment-callback/arguments.list"
  sql < "$ROOT/reference/comment-callback/arguments.sql"
fi
: > "$OUT"
while IFS= read -r line; do
  # Not by `read`, which drops a leading tab, and so empty options.
  options=${line%%$'\t'*}
  path=${line#*$'\t'}
  cookie=$(python3 -I -c 'import sys, urllib.parse as u; print(u.parse_qs(sys.argv[1], keep_blank_values=True).get("_cookie", [""])[0], end="")' "$options")
  login=$(python3 -I -c 'import sys, urllib.parse as u; print(u.parse_qs(sys.argv[1], keep_blank_values=True).get("_login", [""])[0], end="")' "$options")
  options="template=$SLUG&stylesheet=$SLUG${options:+&$options}"
  jar=()
  if [ -n "$login" ]; then
    rm -f "$TMP/jar"
    curl -s -o /dev/null -c "$TMP/jar" -b 'wordpress_test_cookie=WP%20Cookie%20check' "${HOSTH[@]}" \
      --data-urlencode "log=$login" --data-urlencode 'pwd=reference-only-password' -d 'testcookie=1' "$BASE/wp-login.php"
    jar=(-b "$TMP/jar")
  fi
  curl -g -s -D "$HEADERS" -o "$BODY" -H "X-HyScribe-Options: $options" "${HOSTH[@]}" ${cookie:+-b "$cookie"} "${jar[@]}" "$BASE$path"
  status=$(head -n 1 "$HEADERS" | cut -d ' ' -f 2)
  printf 'page\t%s\t%s\t%s\n' "$options" "$(printf '%s' "$path" | xxd -p | tr -d '\n')" "$status" >> "$OUT"
  grep '^hyscribe-tag' "$BODY" | sed 's/^hyscribe-tag/tag/' >> "$OUT" || true
done < "$ROOT/reference/comment-callback/$LIST"
if [ "$RECORD" = arguments ]; then
  mkdir -p "$ROOT/target/pages"
  cp "$OUT" "$ROOT/target/pages/comment-arguments.tsv"
  python3 -I -c '
import hashlib, sys
for line in open(sys.argv[1]):
    kind, name, value, *rest = line.rstrip("\n").split("\t")
    if kind == "tag" and len(value) > 128:
        value = "sha256:" + hashlib.sha256(bytes.fromhex(value)).hexdigest()
    print(kind, name, value, *rest, sep="\t")
' "$ROOT/target/pages/comment-arguments.tsv" > "$OUT"
fi
wc -l "$OUT"
