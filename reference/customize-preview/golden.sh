#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records the Customizer's preview as PHP answers it, for each request of
# reference/customize-preview/cases.list as a visitor and each role, as
# crates/hyscribe-http/tests/golden/customize-preview.tsv:
#   name<TAB>status<TAB>X-Robots-Tag<TAB>X-Frame-Options<TAB>no-store<TAB>refusal<TAB>text<TAB>nested<TAB>preview
# where refusal is the wp_die() message, none for a page, and text and
# nested are what the must-use plugin's wp_head probe printed for the
# setting hyscribe_text and the multidimensional theme mod hyscribe_nested
# (- for unset), and preview is is_customize_preview() there. The plugin registers the settings the test theme of
# crates/hyscribe-ext/guest/theme registers, without core's own.
# Needs reference/default-install/php.sh up over a fresh db.sh up; it adds
# reference/rest/users.sql's users and logs in, which writes sessions, so
# reset the database after.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
DB="${HYSCRIBE_DB_CONTAINER:-hyscribe-default-install-db}"
BASE="${HYSCRIBE_PHP_BASE:-http://127.0.0.1:8081}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
OUT="$ROOT/crates/hyscribe-http/tests/golden/customize-preview.tsv"
MU=/var/www/html/wp-content/mu-plugins
TMP=$(mktemp -d)
cleanup() {
  rm -rf "$TMP"
  "$DOCKER" exec "$NAME" rm -f "$MU/hyscribe-customize-preview.php"
}
trap cleanup EXIT
"$DOCKER" exec "$NAME" mkdir -p "$MU"
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-customize-preview.php" < "$ROOT/reference/customize-preview/preview.php"
"$DOCKER" exec "$DB" mariadb -uroot -preference-only wordpress -e "DELETE FROM wp_posts WHERE post_type = 'wp_navigation'"
"$DOCKER" exec -i "$DB" mariadb -uroot -preference-only wordpress < "$ROOT/reference/rest/users.sql"
curl -s -o /dev/null "$BASE/"
for who in administrator editor subscriber; do
  login=$who
  [ "$who" = administrator ] && login=admin
  curl -s -o /dev/null -c "$TMP/$who.jar" -b 'wordpress_test_cookie=WP%20Cookie%20check' \
    --data-urlencode "log=$login" --data-urlencode 'pwd=reference-only-password' -d 'testcookie=1' "$BASE/wp-login.php"
done
admin_nonce=$(curl -s -b "$TMP/administrator.jar" "$BASE/?hs_nonce=preview")
admin_save=$(curl -s -b "$TMP/administrator.jar" "$BASE/?hs_nonce=save")
: > "$OUT"
while IFS=$'\t' read -r name who method query customized nonce; do
  case "$name" in '#'*|'') continue ;; esac
  [ "$customized" != - ] || customized=
  jar=()
  [ "$who" = visitor ] || jar=(-b "$TMP/$who.jar")
  token=
  case "$nonce" in
    valid) token=$admin_nonce ;;
    save) token=$admin_save ;;
    wrong) token=0000000000 ;;
  esac
  if [ "$method" = POST ]; then
    # Another user's nonce is no nonce for them, so each role asks for its own.
    if [ "$nonce" = valid ] && [ "$who" != administrator ] && [ "$who" != visitor ]; then
      token=$(curl -s "${jar[@]}" "$BASE/?hs_nonce=preview")
    fi
    curl -s -g -D "$TMP/h" -o "$TMP/b" "${jar[@]}" "$BASE/?$query" \
      --data-urlencode "customized=$customized" --data-urlencode "nonce=$token"
  else
    curl -s -g -D "$TMP/h" -o "$TMP/b" "${jar[@]}" "$BASE/?$query"
  fi
  status=$(head -1 "$TMP/h" | cut -d' ' -f2)
  header() { grep -i "^$1:" "$TMP/h" | head -1 | cut -d' ' -f2- | tr -d '\r' || true; }
  robots=$(header x-robots-tag)
  frame=$(header x-frame-options)
  store=no
  header cache-control | grep -q no-store && store=yes
  refusal=$(sed -n 's/.*<div class="wp-die-message">\([^<]*\).*/\1/p' "$TMP/b" | head -1)
  [ -n "$refusal" ] || refusal=none
  text=$(sed -n 's/.*<!--hs-probe .* text=\([^ ]*\) plain=.*/\1/p' "$TMP/b" | head -1)
  nested=$(sed -n 's/.*nested=\(.*\)-->.*/\1/p' "$TMP/b" | head -1)
  preview=$(sed -n 's/.*<!--hs-probe preview=\([^ ]*\) .*/\1/p' "$TMP/b" | head -1)
  printf '%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\n' "$name" "$status" "$robots" "$frame" "$store" "$refusal" "${text:--}" "${nested:--}" "${preview:--}" >> "$OUT"
done < "$ROOT/reference/customize-preview/cases.list"
