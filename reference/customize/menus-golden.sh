#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records the Customizer's Menus panel over the menus of
# reference/writes/customize-menus.sql, each term's two IDs the same (as
# reference/customize-preview/menus-golden.sh has them), and
# reference/customize/menus.sql, in crates/hyscribe-http/tests/golden:
#   customize-menus.tsv: what the screen shows of them, in the lines of
#     reference/customize/menus.php: the site as stored (case `stored`), then
#     with menus.sql's changeset of the menus opened (case `changeset`)
#   customize-menus-ajax.tsv: what the panel's Ajax actions answer each
#     request of menus-ajax.list, name<TAB>status<TAB>body, a new post's ID
#     as %id%
# The active theme is reference/writes/themes/hyscribe-theme with the setup of
# reference/widgets/saves.php and menus-oracle.php. Needs
# reference/default-install/php.sh up, answering as http://127.0.0.1:8081
# (HYSCRIBE_PHP_HOME) whatever its port, over a fresh db.sh up; reset the
# database after.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
DB="${HYSCRIBE_DB_CONTAINER:-hyscribe-default-install-db}"
PORT="${HYSCRIBE_PHP_PORT:-8081}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
GOLDEN="$ROOT/crates/hyscribe-http/tests/golden"
OUT="$GOLDEN/customize-menus.tsv"
AJAX="$GOLDEN/customize-menus-ajax.tsv"
PAGES="$ROOT/target/pages/customize-menus"
MU=/var/www/html/wp-content/mu-plugins
THEMES=/var/www/html/wp-content/themes
sql() { "$DOCKER" exec -i "$DB" mariadb -uroot -preference-only wordpress; }
ask() { curl -s -g --connect-to "127.0.0.1:8081:127.0.0.1:$PORT" "$@"; }
cleanup() {
  "$DOCKER" exec "$NAME" rm -rf "$MU/hyscribe-as-role.php" "$MU/hyscribe-saves.php" "$MU/hyscribe-menus.php" "$THEMES/hyscribe-theme"
  "$ROOT/reference/admin-look/look.sh" remove || true
}
trap cleanup EXIT
"$ROOT/reference/admin-look/look.sh" add
tar -C "$ROOT/reference/writes/themes" -cf - hyscribe-theme | "$DOCKER" exec -i "$NAME" tar -C "$THEMES" -xf -
"$DOCKER" exec "$NAME" mkdir -p "$MU"
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-as-role.php" < "$ROOT/reference/admin-menu/as-role.php"
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-saves.php" < "$ROOT/reference/widgets/saves.php"
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-menus.php" < "$ROOT/reference/customize/menus-oracle.php"
echo "UPDATE wp_options SET option_value = 'hyscribe-theme' WHERE option_name IN ('template', 'stylesheet');" | sql
sed 's/\b81\([12]\)\b/80\1/g' "$ROOT/reference/writes/customize-menus.sql" | sql
sql < "$ROOT/reference/customize/menus.sql"
mkdir -p "$PAGES"
: > "$OUT"
: > "$AJAX"
nonce() { ask -b "hyscribe_role=$1" "http://127.0.0.1:8081/?hs_nonce=$2"; }
# Nothing a request writes is there for the next.
echo "CREATE TABLE hs_options AS SELECT * FROM wp_options; CREATE TABLE hs_posts AS SELECT * FROM wp_posts;" | sql
restore() {
  echo "DELETE FROM wp_options; INSERT INTO wp_options SELECT * FROM hs_options;
    DELETE FROM wp_posts; INSERT INTO wp_posts SELECT * FROM hs_posts;" | sql
}
while IFS=$'\t' read -r name role state token action body; do
  case "$name" in '#'*|'') continue ;; esac
  if [ "$state" = front ]; then
    echo "UPDATE wp_options SET option_value = 'page' WHERE option_name = 'show_on_front';
      UPDATE wp_options SET option_value = '2' WHERE option_name = 'page_on_front';
      UPDATE wp_options SET option_value = '9301' WHERE option_name = 'page_for_posts';" | sql
  fi
  form=(-d "action=$action" -d wp_customize=on)
  case "$token" in
    valid) form+=(-d "customize-menus-nonce=$(nonce "$role" customize-menus)") ;;
    wrong) form+=(-d customize-menus-nonce=0000000000) ;;
  esac
  body=${body//%preview%/$(nonce "$role" preview-customize_hyscribe-theme)}
  IFS='&' read -ra pairs <<< "${body//&amp;/%amp%}"
  for pair in "${pairs[@]}"; do
    form+=(--data-urlencode "${pair//%amp%/&amp;}")
  done
  answer=$(ask -w '\t%{http_code}' -b "hyscribe_role=$role" "http://127.0.0.1:8081/wp-admin/admin-ajax.php" "${form[@]}" | tr -d '\n')
  answer=$(printf '%s' "$answer" | sed -E 's/"post_id":[0-9]+/"post_id":%id%/; s/(\?p=|\?page_id=)[0-9]{4,}(","?\}|"\}\})/\1%id%\2/')
  printf '%s\t%s\t%s\n' "$name" "${answer##*$'\t'}" "${answer%$'\t'*}" >> "$AJAX"
  restore
done < "$ROOT/reference/customize/menus-ajax.list"
record() {
  ask -o "$PAGES/$1.html" -b 'hyscribe_role=administrator' "http://127.0.0.1:8081/wp-admin/customize.php$2"
  php "$ROOT/reference/customize/menus.php" "$1" "$PAGES/$1.html" >> "$OUT"
}
echo "UPDATE wp_posts SET post_status = 'trash' WHERE post_type = 'customize_changeset';" | sql
record stored ''
restore
record changeset '?changeset_uuid=c0ffee00-0000-4000-8000-000000000402'
wc -l "$OUT" "$AJAX"
