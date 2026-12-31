#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records the PHP oracle's attachment edit screen for attachments whose
# metadata holds no usable filesize (reference/attachment-edit/size.sql, added
# to reference/attachment-edit/content.sql, whose users hold the edit lock), the
# size line falling back to the file or being left out, as the administrator,
# into crates/hyscribe-admin/tests/golden/attachment-edit-size.tsv, one row
# each as reference/attachment-edit/golden.sh:
#   variant<TAB>screen?query<TAB>role<TAB>hex(page)
# The script makes the attachments' files in the container's uploads folder
# and removes them after, with the posts. Start from a fresh db.sh up, then
# php.sh up, and take both down after.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
DB="${HYSCRIBE_DB_CONTAINER:-hyscribe-default-install-db}"
BASE="${HYSCRIBE_PHP_URL:-http://127.0.0.1:8081}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
MU=/var/www/html/wp-content/mu-plugins
UPLOADS=/var/www/html/wp-content/uploads/2026/07
OUT="$ROOT/crates/hyscribe-admin/tests/golden/attachment-edit-size.tsv"
TMP=$(mktemp)
NONCES=$(mktemp)
ids="841 842 843 844 845 846 847 848"
sql() { "$DOCKER" exec -i "$DB" mariadb -uroot -preference-only wordpress; }
cleanup() {
  rm -f "$TMP" "$TMP.head" "$NONCES"
  "$DOCKER" exec "$NAME" rm -rf "$UPLOADS"
  "$DOCKER" exec "$NAME" rm -f "$MU/hyscribe-as-role.php" "$MU/hyscribe-variants.php"
  echo "DELETE FROM wp_users WHERE ID IN (2, 3); DELETE FROM wp_usermeta WHERE umeta_id BETWEEN 801 AND 806;
    DELETE FROM wp_posts WHERE ID BETWEEN 801 AND 848; DELETE FROM wp_postmeta WHERE meta_id BETWEEN 801 AND 873;
    DELETE FROM wp_comments WHERE comment_ID = 801;" | sql
  "$ROOT/reference/admin-look/look.sh" remove || true
}
trap cleanup EXIT
"$ROOT/reference/admin-look/look.sh" add
"$DOCKER" exec -i "$NAME" sh -c "mkdir -p $MU && cat > $MU/hyscribe-as-role.php" < "$ROOT/reference/admin-menu/as-role.php"
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-variants.php" < "$ROOT/reference/attachment-edit/variants.php"
# PHP's opcache revalidates a changed file only every few seconds: without this pause a
# run right after another golden script is answered by that script's variants.
sleep 6
sql < "$ROOT/reference/attachment-edit/content.sql"
sql < "$ROOT/reference/attachment-edit/size.sql"
"$DOCKER" exec "$NAME" sh -c "mkdir -p $UPLOADS \
  && head -c 2048 /dev/zero > $UPLOADS/size-there.png \
  && : > $UPLOADS/size-empty.png \
  && head -c 1536 /dev/zero > $UPLOADS/size-text.png \
  && head -c 3072 /dev/zero > $UPLOADS/size-negative.png \
  && head -c 1000 /dev/zero > $UPLOADS/size-junk.png \
  && head -c 2048 /dev/zero > $UPLOADS/size-zero.png \
  && chmod -R a+rX $UPLOADS"
actions="log-out heartbeat-nonce wp_rest screen-options-nonce meta-box-order closedpostboxes
  media-form media-send-to-editor set-attachment-thumbnail
  samplepermalink get-comments replyto-comment internal-linking fetch-list-WP_Post_Comments_List_Table"
for id in $ids; do
  actions="$actions update-post_$id image_editor-$id delete-post_$id lock-post_$id post_preview_$id"
done
# shellcheck disable=SC2086
"$DOCKER" exec "$NAME" php -r 'require "/var/www/html/wp-load.php"; wp_set_current_user( 1 ); foreach ( array_slice( $argv, 1 ) as $action ) { echo wp_create_nonce( $action ), "\t", $action, "\n"; }' \
  $actions > "$NONCES"
: > "$OUT"
for id in $ids; do
  screen="post.php?post=$id&action=edit"
  status=$(curl -s -H "Host: 127.0.0.1:8081" -A curl -o "$TMP" -w '%{http_code}' -b "hyscribe_role=administrator; hyscribe_variant=a8lock" "$BASE/wp-admin/$screen")
  [ "$status" = 200 ] || { echo "PHP answered $status for $screen" >&2; exit 1; }
  page=$(php "$ROOT/reference/media/mask.php" "$TMP" "$NONCES" "" "$screen")
  printf '%s\t%s\t%s\t%s\n' a8lock "$screen" administrator "$page" >> "$OUT"
done
wc -l "$OUT"
