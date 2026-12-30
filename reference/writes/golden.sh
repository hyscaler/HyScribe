#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records the write oracle: for each action in reference/writes/actions.php
# and the actions-*.php files beside it,
# the rows PHP WordPress adds, changes and deletes, masked as docs/TESTING.md
# says, as crates/hyscribe-testkit/tests/golden/writes/<action>.tsv. Each
# action runs in its own PHP process inside a transaction it rolls back.
# Needs reference/default-install/php.sh up over a fresh db.sh up; take both
# down after, as the auto increment counters keep the rolled back IDs.
#   reference/writes/golden.sh [action ...]   (default: every action)
set -euo pipefail

DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
OUT="$ROOT/crates/hyscribe-testkit/tests/golden/writes"
DIR=/tmp/hyscribe-writes
THEMES=/var/www/html/wp-content/themes
cleanup() {
  "$DOCKER" exec "$NAME" rm -rf "$DIR" "$THEMES/hyscribe-theme" "$THEMES/hyscribe-theme-two"
}
trap cleanup EXIT
"$DOCKER" exec "$NAME" mkdir -p "$DIR"
for path in "$ROOT"/reference/writes/*.php; do
  file="$(basename "$path")"
  "$DOCKER" exec -i "$NAME" sh -c "cat > $DIR/$file" < "$path"
done
# The image corpus the uploads upload (actions-uploads.php).
"$DOCKER" exec -i "$NAME" sh -c "cat > $DIR/no-pdf-preview.php" < "$ROOT/reference/uploads/no-pdf-preview.php"
"$DOCKER" exec "$NAME" mkdir -p "$DIR/corpus"
# Through tar: `docker cp` fails on a rootless daemon beside read-only mounts.
tar -C "$ROOT/crates/hyscribe-image/tests/corpus" -cf - . | "$DOCKER" exec -i "$NAME" tar -C "$DIR/corpus" -xf -
tar -C "$ROOT/crates/hyscribe-image/tests" -cf - media | "$DOCKER" exec -i "$NAME" tar -C "$DIR" -xf -
# The front end comment posts' cases and answers (actions-comment-post.php).
"$DOCKER" exec -i "$NAME" sh -c "cat > $DIR/comment-post-cases.list" < "$ROOT/reference/comment-post/cases.list"
"$DOCKER" exec -i "$NAME" sh -c "cat > $DIR/comment-post.tsv" < "$ROOT/crates/hyscribe-http/tests/golden/comment-post.tsv"
for state in site-writes template-writes autosaves editor-saves editor-meta comment-notes users own-more; do
  "$DOCKER" exec -i "$NAME" sh -c "cat > $DIR/$state.sql" < "$ROOT/reference/rest/$state.sql"
done
"$DOCKER" exec -i "$NAME" sh -c "cat > $DIR/customize-menus.sql" < "$ROOT/reference/writes/customize-menus.sql"
"$DOCKER" exec -i "$NAME" sh -c "cat > $DIR/customize-created.sql" < "$ROOT/reference/writes/customize-created.sql"
"$DOCKER" exec -i "$NAME" sh -c "cat > $DIR/attachment-edit.sql" < "$ROOT/reference/attachment-edit/content.sql"
# The plugin the test extension stands in for (actions-plugins.php).
"$DOCKER" exec "$NAME" mkdir -p "$DIR/plugins"
"$DOCKER" exec -i "$NAME" sh -c "cat > $DIR/plugins/hyscribe-test.php" < "$ROOT/reference/plugins/hyscribe-test/hyscribe-test.php"
# Its block types' block.json files (actions-block-hooks.php).
tar -C "$ROOT/reference/plugins/hyscribe-test" -cf - blocks | "$DOCKER" exec -i "$NAME" tar -C "$DIR/plugins" -xf -
# The classic themes of reference/writes/themes (actions-themes.php).
tar -C "$ROOT/reference/writes/themes" -cf - . | "$DOCKER" exec -i "$NAME" tar -C "$THEMES" -xf -
mkdir -p "$OUT"
# What the classic image editor's actions answer and leave on disk
# (actions-image-editor.php), one line a case.
ANSWERS="$ROOT/crates/hyscribe-http/tests/golden/image-editor-answers.tsv"
"$DOCKER" exec "$NAME" rm -f "$DIR/answers.tsv" "$DIR/customize-answers.tsv"
if [ $# -eq 0 ]; then
  set -- $("$DOCKER" exec "$NAME" php "$DIR/run.php")
fi
for action in "$@"; do
  "$DOCKER" exec "$NAME" php "$DIR/run.php" "$action" > "$OUT/$action.tsv"
  echo "$action: $(grep -vc '^#' "$OUT/$action.tsv") lines"
done
if "$DOCKER" exec "$NAME" test -f "$DIR/answers.tsv"; then
  "$DOCKER" exec "$NAME" sort "$DIR/answers.tsv" > "$ANSWERS"
fi
# What the Customizer's saves answer (actions-customize.php), one line a case.
if "$DOCKER" exec "$NAME" test -f "$DIR/customize-answers.tsv"; then
  "$DOCKER" exec "$NAME" sort "$DIR/customize-answers.tsv" > "$ROOT/crates/hyscribe-http/tests/golden/customize-answers.tsv"
fi
