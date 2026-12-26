#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records the Customizer's selective refresh as PHP answers it, for each
# request of reference/customize-refresh/cases.list, as
# crates/hyscribe-http/tests/golden/customize-refresh.tsv:
#   name<TAB>status<TAB>content type<TAB>no-store<TAB>body
# where body is the JSON, or die for a wp_die() page. A case of the page
# itself keeps what the page prints of the partials, newlines as ~: the
# theme's logo and header between its marks, the header video's settings,
# the partials' exports, and the ids of the script tags of the header video
# and the preview. Needs reference/default-install/php.sh up with
# HYSCRIBE_PHP_HOME=http://127.0.0.1:8081 over a fresh db.sh up; it adds
# users and media and logs in, so reset the database after.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
DB="${HYSCRIBE_DB_CONTAINER:-hyscribe-default-install-db}"
BASE="${HYSCRIBE_PHP_BASE:-http://127.0.0.1:${HYSCRIBE_PHP_PORT:-8081}}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
OUT="${HYSCRIBE_GOLDEN_OUT:-$ROOT/crates/hyscribe-http/tests/golden/customize-refresh.tsv}"
UUID=11111111-2222-4333-8444-555555555555
MU=/var/www/html/wp-content/mu-plugins
MEDIA=/var/www/html/wp-content/uploads/2026/11
TMP=$(mktemp -d)
cleanup() {
  rm -rf "$TMP"
  "$DOCKER" exec "$NAME" rm -rf "$MU/hyscribe-customize-refresh.php" "$MEDIA"
}
trap cleanup EXIT
# The header video's check reads the size of its file.
"$DOCKER" exec "$NAME" sh -c "mkdir -p $MU $MEDIA && echo clip > $MEDIA/clip.mp4 && echo photo > $MEDIA/photo.png"
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-customize-refresh.php" < "$ROOT/reference/customize-refresh/refresh.php"
"$DOCKER" exec "$DB" mariadb -uroot -preference-only wordpress -e "DELETE FROM wp_posts WHERE post_type = 'wp_navigation'"
for sql in rest/users.sql theme-tags/content.sql customize-refresh/content.sql; do
  "$DOCKER" exec -i "$DB" mariadb -uroot -preference-only wordpress < "$ROOT/reference/$sql"
done
ask() { curl -s -g -H 'Host: 127.0.0.1:8081' "$@"; }
ask -o /dev/null "$BASE/"
declare -A NONCE
for who in administrator editor subscriber; do
  login=$who
  [ "$who" = administrator ] && login=admin
  ask -o /dev/null -c "$TMP/$who.jar" -b 'wordpress_test_cookie=WP%20Cookie%20check' \
    --data-urlencode "log=$login" --data-urlencode 'pwd=reference-only-password' -d 'testcookie=1' "$BASE/wp-login.php"
  for kind in preview save; do
    NONCE[$who-$kind]=$(ask -b "$TMP/$who.jar" "$BASE/?hs_nonce=$kind")
  done
done
: > "$OUT"
while IFS=$'\t' read -r name who query partials customized nonce; do
  case "$name" in '#'*|'') continue ;; esac
  token=
  case "$nonce" in
    valid) token=${NONCE[$who-preview]:-} ;;
    save) token=${NONCE[$who-save]:-} ;;
    wrong) token=0000000000 ;;
  esac
  form=(--data-urlencode "customized=$customized")
  [ -z "$token" ] || form+=(--data-urlencode "nonce=$token")
  if [ "$partials" != page ]; then
    form+=(-d wp_customize_render_partials=1)
    [ "$partials" = - ] || form+=(--data-urlencode "partials=$partials")
  fi
  jar=()
  [ "$who" = visitor ] || jar=(-b "$TMP/$who.jar")
  ask -D "$TMP/h" -o "$TMP/b" ${jar[@]+"${jar[@]}"} "$BASE/?$query&customize_changeset_uuid=$UUID" "${form[@]}"
  status=$(head -1 "$TMP/h" | cut -d' ' -f2)
  kind=$(grep -i '^content-type:' "$TMP/h" | head -1 | cut -d' ' -f2- | tr -d '\r')
  store=no
  grep -i '^cache-control:' "$TMP/h" | grep -q no-store && store=yes
  if [ "$partials" = page ]; then
    flat=$(tr '\n\t' '~ ' < "$TMP/b")
    marks=$(grep -oP '<!--hs-->.*?<!--/hs-->' <<< "$flat" | head -1 || true)
    video=$(grep -oP 'var _wpCustomHeaderSettings = .*?;~' <<< "$flat" | head -1 || true)
    exports=$(grep -oP 'var _customizePartialRefreshExports = .*?</script>' <<< "$flat" | head -1 || true)
    ids=$(grep -oP '<script[^>]* id="\K[^"]*' "$TMP/b" | grep -E '^(wp-custom-header|customize-|wp-util|wp-a11y)' | paste -sd' ' || true)
    body="$marks|$video|$exports|$ids"
  elif grep -q 'wp-die-message' "$TMP/b"; then
    body=die
  else
    body=$(tr '\n\t' '~ ' < "$TMP/b")
  fi
  printf '%s\t%s\t%s\t%s\t%s\n' "$name" "$status" "$kind" "$store" "$body" >> "$OUT"
done < "$ROOT/reference/customize-refresh/cases.list"
