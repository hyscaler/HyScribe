#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records the PHP oracle's classic editor (edit-form-advanced.php) for the
# post types a plugin registers without the block editor, and what its form,
# preview, lock, autosave and Ajax actions answer and write, for the requests
# of cases.list as each role, with the plugin the test extension stands in
# for (reference/plugins/hyscribe-test) active:
#   crates/hyscribe-http/tests/golden/classic-editor.tsv
#     case<TAB>status<TAB>location<TAB>cookie<TAB>hex(answer), masked by mask.php
#   crates/hyscribe-http/tests/golden/classic-editor-rows.tsv
#     case<TAB>row, for each row of rows.sql a case named save-* leaves
# Every case starts from the default install's fixture, content.sql, its
# options and its SQL; the fixture is loaded again at the end. Every request
# sends the cookie wp-saving-post=1001-check, as the form's script sets it,
# from a browser the visual editor works in, a phone where its name has mobile.
# Needs php.sh up with HYSCRIBE_PHP_HOME=http://127.0.0.1:8081 over a fresh
# db.sh up; take both down after.
#   reference/classic-editor/golden.sh [case prefix]   (default: every case)
#   reference/classic-editor/golden.sh posts [case prefix]
# The second records posts.list, core's posts and pages in the classic editor
# as a plugin that turns the block editor off leaves them, over posts.sql too,
# into classic-posts.tsv and classic-posts-rows.tsv.
set -euo pipefail
# A form's `&` stays as it is where it replaces a word.
shopt -u patsub_replacement 2> /dev/null || true
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
DB="${HYSCRIBE_DB_CONTAINER:-hyscribe-default-install-db}"
PORT="${HYSCRIBE_PHP_PORT:-8081}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
HERE="$ROOT/reference/classic-editor"
LIST=cases
RECORDED=classic-editor
CONTENT=("$HERE/content.sql")
if [ "${1:-}" = posts ]; then
  LIST=posts
  RECORDED=classic-posts
  CONTENT+=("$HERE/posts.sql")
  shift
fi
OUT="$ROOT/crates/hyscribe-http/tests/golden/$RECORDED.tsv"
ROWS="$ROOT/crates/hyscribe-http/tests/golden/$RECORDED-rows.tsv"
FIXTURE="$ROOT/fixtures/default-install/7.2-twentytwentyfive/database.sql"
MU=/var/www/html/wp-content/mu-plugins
PLUGIN=/var/www/html/wp-content/plugins/hyscribe-test
ONLY="${1:-}"
TMP=$(mktemp -d)
sql() { "$DOCKER" exec -i "$DB" mariadb -uroot -preference-only -N --raw wordpress; }
cleanup() {
  sql < "$FIXTURE"
  rm -rf "$TMP"
  "$DOCKER" exec "$NAME" rm -rf "$MU/hyscribe-as-role.php" "$MU/hyscribe-no-cron.php" "$PLUGIN"
  "$ROOT/reference/admin-look/look.sh" remove || true
}
trap cleanup EXIT
"$ROOT/reference/admin-look/look.sh" add
"$DOCKER" exec "$NAME" mkdir -p "$MU" "$PLUGIN"
"$DOCKER" exec -i "$NAME" sh -c "cat > $PLUGIN/hyscribe-test.php" < "$ROOT/reference/plugins/hyscribe-test/hyscribe-test.php"
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-as-role.php" < "$ROOT/reference/admin-menu/as-role.php"
# No cron run beside a request, which would take the events it schedules.
echo "<?php remove_action( 'init', 'wp_cron' );" | "$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-no-cron.php"

actions="log-out heartbeat-nonce wp_rest screen-options-nonce closedpostboxes meta-box-order samplepermalink preview-post-link"
actions="$actions add-category add-post_tag add-ext_product_cat add-ext_cat_plain add-ext_cat_off add-ext_topic add-ext_mark add-ext_kept add-ext_shelf bulk-posts bulk-pages add-meta add-comment get-comments replyto-comment unfiltered-html-comment"
actions="$actions change-meta set-attachment-thumbnail fetch-list-WP_Post_Comments_List_Table internal-linking media-form media-send-to-editor inlineeditnonce lock-post_1001 lock-post_1008 autosave revisions-ajax-nonce restore-post_1015 restore-post_1016 restore-post_1018 restore-post_1025 add-post trash-post_2 trash-post_3"
for box in side normal late adv normal_core do dbx low page_side; do actions="$actions ext_box_ext_box_$box"; done
for id in 1 $(seq 1001 1030); do
  for action in update-post trash-post untrash-post delete-post lock-post set_post_thumbnail post_preview delete-comment approve-comment; do
    actions="$actions ${action}_$id"
  done
  actions="$actions set_post_thumbnail-$id update-post-nonce_$id"
done
for id in $(seq 1001 1015) 99999; do actions="$actions delete-meta_$id"; done
# shellcheck disable=SC2086
"$DOCKER" exec "$NAME" php -r 'require "/var/www/html/wp-load.php"; wp_set_current_user( 1 ); foreach ( array_slice( $argv, 1 ) as $action ) { echo wp_create_nonce( $action ), "\t", $action, "\n"; }' \
  $actions > "$TMP/nonces"

if [ -z "$ONLY" ]; then
  : > "$OUT"
  : > "$ROWS"
fi
declare -A words
desktop="Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0.0.0 Safari/537.36"
phone="Mozilla/5.0 (iPhone; CPU iPhone OS 18_5 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.5 Mobile/15E148 Safari/604.1"
while IFS=$'\t' read -r -u 3 case role options setup method target body; do
  case "$case" in
    '' | '#'*) continue ;;
    @*) words[${case#@}]=$role; continue ;;
  esac
  [[ "$case" == "$ONLY"* ]] || continue
  for word in "${!words[@]}"; do setup="${setup//"{$word}"/${words[$word]}}"; done
  {
    cat "$FIXTURE" "${CONTENT[@]}"
    printf "UPDATE wp_options SET option_value = 'a:1:{i:0;s:31:\"hyscribe-test/hyscribe-test.php\";}' WHERE option_name = 'active_plugins';\n"
    for option in ${options//,/ }; do
      printf "INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('%s', '%s', 'auto');\n" "${option%%=*}" "${option#*=}"
    done
    [ "$setup" = - ] || printf '%s;\n' "$setup"
  } | sql
  for word in "${!words[@]}"; do body="${body//"{$word}"/${words[$word]}}"; done
  while [[ "$target$body" =~ %nonce:([a-z_0-9-]+)% ]]; do
    action="${BASH_REMATCH[1]}"
    nonce=$(awk -F'\t' -v a="$action" '$2 == a { print $1; exit }' "$TMP/nonces")
    [ -n "$nonce" ] || { echo "no nonce for $action" >&2; exit 1; }
    target="${target//%nonce:$action%/$nonce}"
    body="${body//%nonce:$action%/$nonce}"
  done
  sent=()
  [ "$method" = POST ] && sent=(--data-raw "$body")
  agent=$desktop
  [[ "$case" != *mobile* ]] || agent=$phone
  [[ "$case" != *from-dashboard* ]] || sent+=(-e http://127.0.0.1:8081/wp-admin/index.php)
  : > "$TMP/page"
  status=$(curl -s -g -A "$agent" -o "$TMP/page" -D "$TMP/head" -w '%{http_code}' --connect-to "127.0.0.1:8081:127.0.0.1:$PORT" \
    -b "hyscribe_role=$role; wp-saving-post=1001-check" ${sent[@]+"${sent[@]}"} "http://127.0.0.1:8081/wp-admin/$target")
  location=$(sed -n 's/^[Ll]ocation: //p' "$TMP/head" | tr -d '\r')
  while IFS=$'\t' read -r nonce action; do location="${location//$nonce/%nonce:$action%}"; done < "$TMP/nonces"
  cookie=$(sed -nE 's/^[Ss]et-[Cc]ookie: (wp-saving-post=[^;]*).*/\1/p' "$TMP/head" | tr -d '\r')
  page=
  [ "$status" = 302 ] || page=$(php "$HERE/mask.php" "$TMP/page" "$case" "$TMP/nonces")
  if [ -n "$ONLY" ]; then
    printf '%s\t%s\t%s\t%s\t%s\n' "$case" "$status" "$location" "$cookie" "$(php -r "echo hex2bin( trim( stream_get_contents( STDIN ) ) );" <<< "${page}")"
    [[ "$case" != save-* ]] || sql < "$HERE/rows.sql"
    continue
  fi
  printf '%s\t%s\t%s\t%s\t%s\n' "$case" "$status" "$location" "$cookie" "$page" >> "$OUT"
  [[ "$case" != save-* ]] || sql < "$HERE/rows.sql" | sed "s/^/$case\t/" >> "$ROWS"
done 3< "$HERE/$LIST.list"
wc -lc "$OUT" "$ROWS"
