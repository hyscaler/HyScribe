#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records the pieces of the PHP oracle's block editor page, post-new.php
# and post.php?action=edit for posts and pages, for each role that reaches
# it, as crates/hyscribe-admin/tests/golden/post-editor.tsv, one row each:
#   case<TAB>part<TAB>value
# The parts: `post` (the type and ID the editor starts with), `settings.<key>`
# for each key of the editor's settings, `edits` (the initial edits),
# `categories`, `bindings` and `blocks` (the inline scripts of wp-blocks),
# `body` (hex of the page's `block-editor` div, with the meta boxes area),
# `preloads` (the paths PHP preloads) and `html` (hex of the page, its
# preloads' data left out). Another value over 2000 bytes is kept as
# `sha256:<hex> <length>`. Nonces become %nonce:<action>%, the edit lock's
# and the user settings' times %time%. With RAW=<dir> each page is kept
# there, also masked. The views write (the auto-drafts, the edit locks, the
# theme's global styles post): start from a fresh db.sh up and php.sh up,
# and take both down after. A case ending in -tt4 or -tt3 is recorded with Twenty
# Twenty-Four or Twenty Twenty-Three active (reference/admin-menu/as-role.php).
# A case ending in -boxes or -boxesorder is recorded with the meta boxes of the
# plugin the test extension stands in for (reference/plugins/hyscribe-test, a
# must-use plugin for those cases, its `ext_boxes` option set by cookie), the
# second with the user's box order and closed boxes (SDK 0.10).
# With the argument `own` it records instead the editor of the post types the
# same plugin registers, over reference/rest/own-terms.sql, which it adds and
# deletes, with their capabilities given to holders of edit_others_posts, as
# post-editor-own.tsv; a refusal is one row, `refused`, its status and page.
# With the argument `templates` it records of those types, as
# post-editor-templates.tsv, the editor of one registered with a `template` and
# a `template_lock`, and of one a filter gives the block editor although it has
# no REST items or no `editor`: the parts `post`, `edits`, `preloads` and the
# settings `template` and `templateLock` only.
# With the argument `packages` it records the editor with each classic theme of
# reference/package-themes active, which that folder's golden.sh puts in the
# container first and runs it for, as post-editor-packages.tsv.
# With the argument `states` it records as post-editor-states.tsv the editor
# with the arguments an action sends back, and of a post another person has
# open, 701 of reference/rest/users.sql, with avatars and without; the row
# `lock` is the user the post's lock names after the view.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
BASE="${HYSCRIBE_PHP_URL:-http://127.0.0.1:8081}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
MU=/var/www/html/wp-content/mu-plugins
OWN="${1:-}"
OUT="$ROOT/crates/hyscribe-admin/tests/golden/post-editor${OWN:+-$OWN}.tsv"
DB="${HYSCRIBE_DB_CONTAINER:-hyscribe-default-install-db}"
CONTENT="$ROOT/reference/rest/own-terms.sql"
sql() { "$DOCKER" exec -i "$DB" mariadb -uroot -preference-only wordpress; }
TMP=$(mktemp -d)
cleanup() {
  rm -rf "$TMP"
  [ "$OWN" != own ] && [ "$OWN" != templates ] || sed -n '/^-- cleanup$/,$p' "$CONTENT" | sql
  "$DOCKER" exec "$NAME" rm -rf "$MU/hyscribe-as-role.php" "$MU/hyscribe-boxes.php" "$MU/hyscribe-own.php" "$MU/hyscribe-test"
  "$ROOT/reference/admin-look/look.sh" remove || true
}
trap cleanup EXIT
"$ROOT/reference/admin-look/look.sh" add
"$DOCKER" exec -i "$NAME" sh -c "mkdir -p $MU && cat > $MU/hyscribe-as-role.php" < "$ROOT/reference/admin-menu/as-role.php"
DESKTOP='Mozilla/5.0 (X11; Linux x86_64)'
CHROME='Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0.0.0 Safari/537.36'
: > "$OUT"
record() {
  local case=$1 target=$2 role=$3 agent=$4 variant=${5:-}
  status=$(curl -s -H "Host: ${HYSCRIBE_PHP_HOST:-127.0.0.1:8081}" -o "$TMP/page" -w '%{http_code}' -A "$agent" -b "hyscribe_role=$role; hyscribe_variant=$variant${BOXES:+; hyscribe_boxes=$BOXES}" "$BASE/wp-admin/$target")
  if [ -n "$OWN" ] && [ "$status" != 200 ]; then
    printf '%s\trefused\t%s\n' "$case" "$({ printf '%s\t' "$status"; cat "$TMP/page"; } | od -An -v -tx1 | tr -d ' \n')" >> "$OUT"
    return
  fi
  [ "$status" = 200 ] || { echo "PHP answered $status for $target as $role" >&2; exit 1; }
  [ -z "${RAW:-}" ] || cp "$TMP/page" "$RAW/$case.html"
  id=$(grep -oP "initializeEditor\( 'editor', \"[a-z_]+\", \K[0-9]+" "$TMP/page")
  # User 1's nonces, without a session as the requests have none.
  "$DOCKER" exec "$NAME" php -r 'require "/var/www/html/wp-load.php"; wp_set_current_user( 1 ); foreach ( array_slice( $argv, 1 ) as $action ) { echo wp_create_nonce( $action ), "\t", $action, "\n"; }' \
    "lock-post_$id" "update-post_$id" meta-box-loader meta-box-order closedpostboxes samplepermalink \
    toggle-custom-fields install-plugin_classic-editor wp_rest heartbeat-nonce log-out media-form \
    media-send-to-editor set-attachment-thumbnail internal-linking \
    screen-options-nonce "image_editor-$id" "set_post_thumbnail-$id" \
    ext_box_ext_box_side ext_box_ext_box_normal ext_box_ext_box_late ext_box_ext_box_adv \
    ext_box_ext_box_normal_core ext_box_ext_box_page_side > "$TMP/nonces"
  php "$ROOT/reference/post-edit/editor-parts.php" "$TMP/page" "$TMP/nonces" "$case" ${RAW:+"$RAW"} >> "$OUT"
}
if [ "$OWN" = packages ]; then
  for variant in pkplain pkjson pkchild pktt1; do
    record "new-post-administrator-$variant" post-new.php administrator "$DESKTOP" "$variant"
    record "edit-post-administrator-$variant" 'post.php?post=1&action=edit' administrator "$DESKTOP" "$variant"
    record "edit-post-author-$variant" 'post.php?post=1&action=edit' author "$DESKTOP" "$variant"
    record "edit-page-editor-$variant" 'post.php?post=2&action=edit' editor "$DESKTOP" "$variant"
  done
  wc -l "$OUT"
  exit 0
fi
if [ "$OWN" = states ]; then
  sql < "$ROOT/reference/rest/users.sql"
  shown() {
    record "$@"
    printf '%s\tlock\t%s\n' "$1" "$(echo "SELECT SUBSTRING_INDEX(meta_value, ':', -1) FROM wp_postmeta WHERE meta_key = '_edit_lock' AND post_id = $id" | "$DOCKER" exec -i "$DB" mariadb -uroot -preference-only -N wordpress)" >> "$OUT"
  }
  shown edit-post-administrator-message 'post.php?post=1&action=edit&message=6' administrator "$DESKTOP"
  shown edit-post-author-message 'post.php?post=1&action=edit&message=10' author "$DESKTOP"
  shown edit-page-editor-message 'post.php?post=2&action=edit&message=1' editor "$DESKTOP"
  shown edit-post-administrator-revision 'post.php?post=1&action=edit&message=5&revision=3' administrator "$DESKTOP"
  for held in 1 2; do
    sql <<< "DELETE FROM wp_postmeta WHERE meta_key = '_edit_lock' AND post_id = $held; INSERT INTO wp_postmeta (post_id, meta_key, meta_value) VALUES ($held, '_edit_lock', CONCAT(UNIX_TIMESTAMP() + 100000, ':701'));"
  done
  shown edit-post-administrator-locked 'post.php?post=1&action=edit' administrator "$DESKTOP"
  shown edit-post-author-locked 'post.php?post=1&action=edit&message=1' author "$DESKTOP"
  shown edit-page-editor-locked 'post.php?post=2&action=edit' editor "$DESKTOP"
  sql <<< "UPDATE wp_options SET option_value = '' WHERE option_name = 'show_avatars';"
  shown edit-post-administrator-locked-plain 'post.php?post=1&action=edit' administrator "$DESKTOP"
  sql <<< "UPDATE wp_options SET option_value = '1' WHERE option_name = 'show_avatars'; DELETE FROM wp_users WHERE ID BETWEEN 701 AND 704; DELETE FROM wp_usermeta WHERE user_id BETWEEN 701 AND 704; DELETE FROM wp_postmeta WHERE meta_key = '_edit_lock';"
  wc -l "$OUT"
  exit 0
fi
if [ -n "$OWN" ]; then
  "$DOCKER" exec "$NAME" mkdir -p "$MU/hyscribe-test"
  "$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-test/hyscribe-test.php" < "$ROOT/reference/plugins/hyscribe-test/hyscribe-test.php"
  "$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-own.php" <<'PHP'
<?php
define( 'DISABLE_WP_CRON', true );
require __DIR__ . '/hyscribe-test/hyscribe-test.php';
add_filter(
	'user_has_cap',
	function ( $allcaps ) {
		foreach ( empty( $allcaps['edit_others_posts'] ) ? array() : array( 'ext_ticket', 'ext_lease' ) as $type ) {
			foreach ( (array) ( get_post_type_object( $type )->cap ?? array() ) as $cap ) {
				$allcaps[ $cap ] = true;
			}
		}
		return $allcaps;
	}
);
PHP
  sed '/^-- cleanup$/,$d' "$CONTENT" | sql
  sleep 3
  if [ "$OWN" = templates ]; then
    # The plugin's option `ext_classic`, which filters what it registers.
    filtered() {
      echo "DELETE FROM wp_options WHERE option_name = 'ext_classic'; INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('ext_classic', '$2', 'on');" | sql
      record "$1" "$3" administrator "$DESKTOP"
    }
    sed '/^#/d' "$ROOT/reference/post-edit/templates.list" > "$TMP/templates"
    while IFS=$'\t' read -r -u 3 case target spec; do
      filtered "$case" "$spec" "$target"
    done 3< "$TMP/templates"
    echo "DELETE FROM wp_options WHERE option_name = 'ext_classic';" | sql
    awk -F '\t' '$2 ~ /^(post|edits|preloads|refused|settings\.template(Lock)?)$/' "$OUT" > "$TMP/kept"
    cp "$TMP/kept" "$OUT"
    wc -l "$OUT"
    exit 0
  fi
  for role in administrator editor; do
    record "new-ticket-$role" 'post-new.php?post_type=ext_ticket' "$role" "$DESKTOP"
    record "edit-ticket-$role" 'post.php?post=9801&action=edit' "$role" "$DESKTOP"
  done
  record edit-draft-administrator 'post.php?post=9803&action=edit' administrator "$DESKTOP"
  record edit-private-administrator 'post.php?post=9805&action=edit' administrator "$DESKTOP"
  record new-lease-administrator 'post-new.php?post_type=ext_lease' administrator "$DESKTOP"
  record edit-lease-editor 'post.php?post=9811&action=edit' editor "$DESKTOP"
  for role in author subscriber; do
    record "new-ticket-$role" 'post-new.php?post_type=ext_ticket' "$role" "$DESKTOP"
    record "edit-ticket-$role" 'post.php?post=9801&action=edit' "$role" "$DESKTOP"
  done
  record edit-trashed-administrator 'post.php?post=9806&action=edit' administrator "$DESKTOP"
  record new-closed-administrator 'post-new.php?post_type=ext_closed' administrator "$DESKTOP"
  record edit-closed-administrator 'post.php?post=9815&action=edit' administrator "$DESKTOP"
  wc -l "$OUT"
  exit 0
fi
for role in administrator editor author contributor; do
  record "new-post-$role" post-new.php "$role" "$DESKTOP"
done
record new-post-chrome post-new.php administrator "$CHROME"
for role in administrator editor; do
  record "new-page-$role" 'post-new.php?post_type=page' "$role" "$DESKTOP"
done
for role in administrator editor author; do
  record "edit-post-$role" 'post.php?post=1&action=edit' "$role" "$DESKTOP"
done
for role in administrator editor; do
  record "edit-page-$role" 'post.php?post=2&action=edit' "$role" "$DESKTOP"
done
for variant in tt4 tt3; do
  record "new-post-administrator-$variant" post-new.php administrator "$DESKTOP" "$variant"
  record "edit-post-administrator-$variant" 'post.php?post=1&action=edit' administrator "$DESKTOP" "$variant"
done
# The plugin's meta boxes, its `ext_boxes` option answered from a cookie.
"$DOCKER" exec "$NAME" mkdir -p "$MU/hyscribe-test"
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-test/hyscribe-test.php" < "$ROOT/reference/plugins/hyscribe-test/hyscribe-test.php"
printf '<?php\ndefine( "DISABLE_WP_CRON", true );\nadd_filter( "pre_option_ext_boxes", fn() => $_COOKIE["hyscribe_boxes"] ?? false );\nrequire __DIR__ . "/hyscribe-test/hyscribe-test.php";\n' |
  "$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-boxes.php"
# Apache's opcache looks for a changed file every two seconds.
sleep 3
BOXES=on
record new-post-administrator-boxes post-new.php administrator "$DESKTOP"
record edit-post-author-boxes 'post.php?post=1&action=edit' author "$DESKTOP"
record edit-post-administrator-boxes 'post.php?post=1&action=edit' administrator "$DESKTOP"
record new-page-editor-boxes 'post-new.php?post_type=page' editor "$DESKTOP"
record edit-page-administrator-boxes 'post.php?post=2&action=edit' administrator "$DESKTOP"
BOXES=order
record edit-post-administrator-boxesorder 'post.php?post=1&action=edit' administrator "$DESKTOP"
record edit-page-editor-boxesorder 'post.php?post=2&action=edit' editor "$DESKTOP"
wc -l "$OUT"
