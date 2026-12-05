#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records the toolbar of a classic theme's pages (ADR 0023) as each role
# logged in through wp-login.php shows it: what wp_head() and wp_footer()
# print, with the toolbar where PHP renders it (reference/classic-toolbar/
# toolbar.php: the footer for a template without wp_body_open(), and the
# body's start for one with it), for each path of reference/admin-bar/
# front.list over reference/rest/users.sql's users, reference/private-views/
# content.sql's posts and reference/admin-bar/front.sql, into
# crates/hyscribe-http/tests/golden/classic-toolbar-<slug>.tsv:
#   role<TAB>options<TAB>hex(path and query)<TAB>status<TAB>sha256(page)
# where the page has the logout link's nonce as %nonce%; the pages are kept
# in target/pages/classic-toolbar-<slug>.tsv for reading differences.
#   reference/classic-toolbar/golden.sh [slug]   (default twentytwentyone)
# Twenty Twenty-One is recorded plain and with custom-background and
# custom-header added (_support), Hello Elementor plain; each with the
# theme's own callbacks off (_core=1), as reference/classic-head does.
# hs-admin's look is added (reference/admin-look). Run
# reference/themes/pin.sh <slug> before php.sh up, which must answer as
# http://127.0.0.1:8081 (HYSCRIBE_PHP_HOME) whatever its port; start from a
# fresh db.sh up (logging in writes sessions) and reset it after.
set -euo pipefail
SLUG="${1:-twentytwentyone}"
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
DB="${HYSCRIBE_DB_CONTAINER:-hyscribe-default-install-db}"
BASE="${HYSCRIBE_PHP_BASE:-http://127.0.0.1:${HYSCRIBE_PHP_PORT:-8081}}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
OUT="$ROOT/crates/hyscribe-http/tests/golden/classic-toolbar-$SLUG.tsv"
RAW="$ROOT/target/pages/classic-toolbar-$SLUG.tsv"
MU=/var/www/html/wp-content/mu-plugins
TMP=$(mktemp -d)
cleanup() {
  rm -rf "$TMP"
  "$DOCKER" exec "$NAME" rm -rf "$MU/hyscribe-options.php" "$MU/hyscribe-toolbar.php" "$MU/hyscribe-own.php" "$MU/hyscribe-toolbar"
  "$ROOT/reference/admin-look/look.sh" remove || true
}
trap cleanup EXIT
"$ROOT/reference/admin-look/look.sh" add
"$DOCKER" exec "$NAME" mkdir -p "$MU/hyscribe-toolbar"
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-options.php" < "$ROOT/reference/pages/options.php"
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-toolbar.php" < "$(dirname "$0")/toolbar.php"
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-own.php" < "$ROOT/reference/themes/own-callbacks.php"
for page in page body; do
  "$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-toolbar/$page.php" < "$(dirname "$0")/$page.php"
done
"$DOCKER" exec "$DB" mariadb -uroot -preference-only wordpress -e "DELETE FROM wp_posts WHERE post_type = 'wp_navigation'"
cat "$ROOT/reference/rest/users.sql" "$ROOT/reference/private-views/content.sql" "$ROOT/reference/admin-bar/front.sql" |
  "$DOCKER" exec -i "$DB" mariadb -uroot -preference-only wordpress
THEME="_core=1&template=$SLUG&stylesheet=$SLUG"
VARIANTS=("$THEME")
[ "$SLUG" = twentytwentyone ] && VARIANTS+=("$THEME&_support=custom-background,custom-header")
# The first page view writes caches the later ones read.
curl -s -o /dev/null -H 'Host: 127.0.0.1:8081' "$BASE/"
mkdir -p "$(dirname "$RAW")"
: > "$OUT"
: > "$RAW"
for who in administrator editor author contributor subscriber; do
  login=$who
  [ "$who" = administrator ] && login=admin
  curl -s -o /dev/null -c "$TMP/jar" -b 'wordpress_test_cookie=WP%20Cookie%20check' -H 'Host: 127.0.0.1:8081' \
    --data-urlencode "log=$login" --data-urlencode 'pwd=reference-only-password' -d 'testcookie=1' "$BASE/wp-login.php"
  for variant in "${VARIANTS[@]}"; do
    for body in 0 1; do
      while IFS= read -r line; do
        # Not by `read`, which drops a leading tab, and so empty options.
        options=${line%%$'\t'*}
        path=${line#*$'\t'}
        options="_body=$body&$variant${options:+&$options}"
        status=$(curl -g -s -o "$TMP/body" -w '%{http_code}' -H 'Host: 127.0.0.1:8081' -H "X-HyScribe-Options: $options" -b "$TMP/jar" "$BASE$path")
        sed -i -E 's/_wpnonce=[0-9a-f]{10}/_wpnonce=%nonce%/g' "$TMP/body"
        { read -r page; read -r hash; } < <(python3 -I "$ROOT/reference/pages/ttd-body.py" "$TMP/body")
        key=$(printf '%s' "$path" | xxd -p | tr -d '\n')
        printf '%s\t%s\t%s\t%s\t%s\n' "$who" "$options" "$key" "$status" "$hash" >> "$OUT"
        printf '%s\t%s\t%s\t%s\t%s\n' "$who" "$options" "$key" "$status" "$page" >> "$RAW"
      done < "$ROOT/reference/admin-bar/front.list"
    done
  done
done
wc -l "$OUT"
