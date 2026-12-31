#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records the PHP oracle's Export Personal Data and Erase Personal Data
# screens over reference/privacy-requests/content.sql, which it adds and
# deletes after, with filters from reference/privacy-requests/variants.php,
# as crates/hyscribe-admin/tests/golden/privacy-requests.tsv:
#   variant<TAB>screen?query<TAB>role<TAB>hex(page)
# A refusal is kept as 403<TAB>page and a redirect as 302<TAB>location. Masks
# as reference/users-list/golden.sh. The content's pending requests are
# fresh, so no view marks one failed. Start from a fresh db.sh up, then
# php.sh up, and take both down after.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
BASE="${HYSCRIBE_PHP_URL:-http://127.0.0.1:8081}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
OUT="$ROOT/crates/hyscribe-admin/tests/golden/privacy-requests.tsv"
DB="${HYSCRIBE_DB_CONTAINER:-hyscribe-default-install-db}"
MU=/var/www/html/wp-content/mu-plugins
TMP=$(mktemp)
NONCES=$(mktemp)
sql() { "$DOCKER" exec -i "$DB" mariadb -uroot -preference-only wordpress; }
cleanup() {
  rm -f "$TMP" "$TMP.head" "$NONCES"
  echo "DELETE FROM wp_postmeta WHERE post_id BETWEEN 861 AND 874;
    DELETE FROM wp_posts WHERE ID BETWEEN 861 AND 874 OR
      (post_type = 'user_request' AND ID > 874 AND post_title IN ('visitor@example.test','admin@default-install.test'));" | sql
  "$DOCKER" exec "$NAME" rm -f "$MU/hyscribe-as-role.php" "$MU/hyscribe-variants.php"
  "$ROOT/reference/admin-look/look.sh" remove || true
}
trap cleanup EXIT
"$ROOT/reference/admin-look/look.sh" add
"$DOCKER" exec -i "$NAME" sh -c "mkdir -p $MU && cat > $MU/hyscribe-as-role.php" < "$ROOT/reference/admin-menu/as-role.php"
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-variants.php" < "$ROOT/reference/privacy-requests/variants.php"
sql < "$ROOT/reference/privacy-requests/content.sql"
actions="log-out heartbeat-nonce wp_rest screen-options-nonce personal-data-request
  bulk-privacy_requests"
for id in 861 862 863 864 865; do
  actions="$actions wp-privacy-export-personal-data-$id"
done
for id in 871 872 873 874; do
  actions="$actions wp-privacy-erase-personal-data-$id"
done
# shellcheck disable=SC2086
"$DOCKER" exec "$NAME" php -r 'require "/var/www/html/wp-load.php"; wp_set_current_user( 1 ); foreach ( array_slice( $argv, 1 ) as $action ) { echo wp_create_nonce( $action ), "\t", $action, "\n"; }' \
  $actions > "$NONCES"
record() {
  : > "$TMP"
  status=$(curl -s -o "$TMP" -D "$TMP.head" -w '%{http_code}' -b "hyscribe_role=$3; hyscribe_variant=$1" "$BASE/wp-admin/$2")
  case "$status" in
    200) ;;
    302) printf '302\t%s' "$(grep -i '^location:' "$TMP.head" | cut -d' ' -f2 | tr -d '\r')" > "$TMP" ;;
    403) { printf '403\t'; cat "$TMP"; } > "$TMP.403" && mv "$TMP.403" "$TMP" ;;
    *) echo "PHP answered $status for $2" >&2; exit 1 ;;
  esac
  page=$(php -r '
    $p = file_get_contents( $argv[1] );
    foreach ( file( $argv[2], FILE_IGNORE_NEW_LINES ) as $line ) {
      list( $nonce, $action ) = explode( "\t", $line );
      $p = str_replace( $nonce, "%nonce:$action%", $p );
    }
    $p = preg_replace( "/\"time\":\"[0-9]+\"/", "\"time\":\"%time%\"", $p );
    echo bin2hex( $p );' "$TMP" "$NONCES")
  printf '%s\t%s\t%s\t%s\n' "$1" "$2" "$3" "$page" >> "$OUT"
}
: > "$OUT"
for screen in export-personal-data.php erase-personal-data.php; do
  record default "$screen" administrator
  record default "$screen" editor
  for status in request-pending request-confirmed request-completed request-failed unknown; do
    record default "$screen?filter-status=$status" administrator
  done
  record j9hidden "$screen" administrator
  for page in 1 2 3 9; do
    record j9pp "$screen?paged=$page" administrator
  done
done
for query in 'orderby=requester' 'orderby=requester&order=desc' 'orderby=requested' 'orderby=requested&order=asc' \
  'order=asc' 'orderby=other' 's=pending' 's=nothing' 's=example&filter-status=request-pending' \
  'orderby=requester&filter-status=request-pending&paged=1'; do
  record default "export-personal-data.php?$query" administrator
done
wc -l "$OUT"
# Requests whose addresses hold markup, which WordPress 7.1.4 escapes, in the
# x22req variant: the rows, kept as fragments by
# reference/admin-page/fragments.php into privacy-requests-escape.tsv, as the
# rest of these pages carries the WordPress version.
echo "UPDATE wp_posts SET post_title = 'done<b>&</b>\"''@example.test' WHERE ID IN (863, 873);" | sql
OUT=$(mktemp)
for screen in export-personal-data.php erase-personal-data.php; do
  record x22req "$screen" administrator
done
php "$ROOT/reference/admin-page/fragments.php" "$OUT" '<tr id="request-' '</tr>' \
  > "$ROOT/crates/hyscribe-admin/tests/golden/privacy-requests-escape.tsv"
rm -f "$OUT"
wc -l "$ROOT/crates/hyscribe-admin/tests/golden/privacy-requests-escape.tsv"

# The notices and the visible requests after each submission. The IDs of
# newly added requests depend on the database's auto increment counter.
echo "UPDATE wp_posts SET post_title = 'done@example.test' WHERE ID = 863;
  UPDATE wp_posts SET post_title = 'erase-done@example.test' WHERE ID = 873;" | sql
OUT="$ROOT/crates/hyscribe-http/tests/golden/privacy-forms.tsv"
: > "$OUT"
while read -r name screen method form fields; do
  [[ "$name" == \#* || -z "$name" ]] && continue
  action=bulk-privacy_requests
  if [ "$form" = add ]; then action=personal-data-request; fi
  nonce=$(awk -v action="$action" '$2 == action { print $1 }' "$NONCES")
  args=()
  if [ "$method" = GET ]; then args=(-G); fi
  curl -fsS "${args[@]}" -b "hyscribe_role=administrator; hyscribe_variant=form-$name" \
    --data-raw "$fields&_wpnonce=$nonce" "$BASE/wp-admin/$screen-personal-data.php" > "$TMP"
  php -r '
    $page = file_get_contents( $argv[1] );
    preg_match_all( "~<div class=\"notice [^\"]*settings-error\" id=\"setting-error-[^\"]+\">.*?</div>~s", $page, $messages );
    preg_match_all( "~<tr id=\"request-[0-9]+\" class=\"status-([^\"]+)\">.*?<a href=\"mailto:[^\"]+\">([^<]*)</a>~s", $page, $rows, PREG_SET_ORDER );
    if ( ! $messages[0] || ! $rows ) { exit( 1 ); }
    $items = array_map( fn( $row ) => $row[1] . ":" . $row[2], $rows );
    sort( $items, SORT_STRING );
    echo $argv[2], "\t", bin2hex( implode( "", $messages[0] ) ), "\t", implode( ",", $items ), "\n";
  ' "$TMP" "$name" >> "$OUT"
done < "$ROOT/reference/privacy-requests/forms.list"
wc -l "$OUT"
