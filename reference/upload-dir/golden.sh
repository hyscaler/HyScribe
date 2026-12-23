#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records where the PHP oracle puts an upload when a plugin's `upload_dir`
# and `wp_unique_filename` filters move it, as WooCommerce's do for a file
# posted with `type=downloadable_product`: the plugin the test extension
# stands in for (reference/plugins/hyscribe-test) active with its option
# ext_hooks `downloads`, the administrator uploading reference/upload-dir's
# cases through async-upload.php, into
# crates/hyscribe-http/tests/golden/upload-dir.tsv:
#   case<TAB>status<TAB>files<TAB>rows
# where files are the paths the request wrote under the uploads folder,
# space separated, and rows the new attachments' title, GUID and
# _wp_attached_file joined by | (the uploads folder of the month is %ym%).
# The cases: the form's type and the option uploads_use_yearmonth_folders
# (cases.list). The database is put back from a dump and the files deleted
# after each case. Needs a fresh db.sh up and php.sh up; take both down after.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
DB="${HYSCRIBE_DB_CONTAINER:-hyscribe-default-install-db}"
BASE="${HYSCRIBE_PHP_URL:-http://127.0.0.1:8081}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
HERE="$ROOT/reference/upload-dir"
OUT="$ROOT/crates/hyscribe-http/tests/golden/upload-dir.tsv"
CORPUS="$ROOT/crates/hyscribe-image/tests/corpus"
MU=/var/www/html/wp-content/mu-plugins
PLUGIN=/var/www/html/wp-content/plugins/hyscribe-test
UPLOADS=/var/www/html/wp-content/uploads
file=hyscribe-test/hyscribe-test.php
TMP=$(mktemp -d)
sql() { "$DOCKER" exec -i "$DB" mariadb -uroot -preference-only wordpress "$@"; }
files() { "$DOCKER" exec -u www-data "$NAME" sh -c "mkdir -p $UPLOADS && cd $UPLOADS && find . -type f | sed 's|^\./||' " | LC_ALL=C sort; }
cleanup() {
  rm -rf "$TMP"
  "$DOCKER" exec "$DB" rm -f /tmp/upload-dir.sql
  "$DOCKER" exec "$NAME" rm -rf "$MU/hyscribe-no-cron.php" "$PLUGIN"
  "$ROOT/reference/admin-look/look.sh" remove || true
}
trap cleanup EXIT
"$ROOT/reference/admin-look/look.sh" add
echo '<?php define( "DISABLE_WP_CRON", true );' | "$DOCKER" exec -i "$NAME" sh -c "mkdir -p $MU && cat > $MU/hyscribe-no-cron.php"
"$DOCKER" exec "$NAME" mkdir -p "$PLUGIN"
"$DOCKER" exec -i "$NAME" sh -c "cat > $PLUGIN/hyscribe-test.php" < "$ROOT/reference/plugins/hyscribe-test/hyscribe-test.php"
printf "UPDATE wp_options SET option_value = 'a:1:{i:0;s:31:\"%s\";}' WHERE option_name = 'active_plugins';\n" "$file" | sql
printf "INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('ext_hooks', 'downloads', 'auto');\n" | sql
curl -s -o /dev/null -c "$TMP/admin.jar" -b 'wordpress_test_cookie=WP%20Cookie%20check' \
  --data-urlencode 'log=admin' --data-urlencode 'pwd=reference-only-password' -d 'testcookie=1' "$BASE/wp-login.php"
cookie=$(awk -F'\t' '$6 ~ /^wordpress_logged_in_/ { print $6 "=" $7 }' "$TMP/admin.jar" | head -1)
nonce=$("$DOCKER" exec "$NAME" php -r '
  require "/var/www/html/wp-load.php";
  list( $name, $value ) = explode( "=", $argv[1], 2 );
  $_COOKIE[ $name ] = urldecode( $value );
  wp_set_current_user( wp_validate_logged_in_cookie( false ) );
  echo wp_create_nonce( "media-form" );' "$cookie")
[[ "$nonce" =~ ^[0-9a-f]{10}$ ]] || { echo "no media-form nonce" >&2; exit 1; }
"$DOCKER" exec "$DB" sh -c "mariadb-dump -uroot -preference-only wordpress > /tmp/upload-dir.sql"
kept=$(files)
rows() { sql --raw -N -e "SELECT CONCAT_WS('|', p.post_title, p.guid, IFNULL(m.meta_value, '')) FROM wp_posts p LEFT JOIN wp_postmeta m ON m.post_id = p.ID AND m.meta_key = '_wp_attached_file' WHERE p.post_type = 'attachment' ORDER BY p.ID" < /dev/null; }
: > "$OUT"
n=0
while IFS=$'\t' read -r flat fields; do
  n=$((n + 1))
  if [ "$flat" = flat ]; then
    sql -e "INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('uploads_use_yearmonth_folders', '0', 'auto') ON DUPLICATE KEY UPDATE option_value = '0'" < /dev/null
  fi
  args=(-g -s -o "$TMP/body" -w '%{http_code}' -b "$TMP/admin.jar" -F "async-upload=@$CORPUS/small.jpg;filename=small.jpg" --form-string "_wpnonce=$nonce")
  while IFS= read -r pair; do args+=(--form-string "$pair"); done < <(tr '&' '\n' <<< "$fields")
  start=$(date +%s)
  status=$(curl "${args[@]}" "$BASE/wp-admin/async-upload.php")
  made=$(LC_ALL=C comm -13 <(echo "$kept") <(files) | tr '\n' ' ' | sed 's/ $//')
  added=$(rows)
  "$DOCKER" exec "$DB" sh -c "mariadb -uroot -preference-only wordpress < /tmp/upload-dir.sql"
  for gone in $made; do "$DOCKER" exec "$NAME" rm -f "$UPLOADS/$gone"; done
  made=$(php -r 'echo str_replace( gmdate( "Y/m/", (int) $argv[2] ), "%ym%/", $argv[1] );' "$made" "$start")
  added=$(php -r 'echo str_replace( gmdate( "Y/m/", (int) $argv[2] ), "%ym%/", $argv[1] );' "$added" "$start" | tr '\n' ';')
  printf '%s\t%s\t%s\t%s\n' "$n" "$status" "$made" "$added" >> "$OUT"
done < <(grep -v '^#' "$HERE/cases.list")
[ "$(files)" = "$kept" ] || { echo "uploads were left behind" >&2; exit 1; }
wc -l "$OUT"
