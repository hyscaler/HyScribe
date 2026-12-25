#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records the PHP oracle's screens of installing a plugin from the browser
# (ADR 0024 amendment, EXTENSION_BROWSER_INSTALL) as
# crates/hyscribe-http/tests/golden/plugin-install.tsv:
#   variant<TAB>request<TAB>role<TAB>status<TAB>hex(body)
# The x30 variants are a site with the switch on (as-role.php lets plugins
# be installed and uploaded, and nothing else), with Add Plugins as
# registry.php shows the kept registry index, and the plugin the test
# extension stands in for installed and the only one listed (as
# reference/plugins/golden.sh puts it); x30none is the same site with no
# registry to use. The update_plugins transient PHP kept while recording
# names the image's two plugins, which Add Plugins prints. A request
# is a GET of a path, or `POST <path> <fields>` sent as a form with curl's
# -F arguments; the upload that installs is a zipped plugin made here. The
# live search of Add Plugins is the `search-install-plugins` Ajax request to
# admin-ajax.php, with the nonce of the `updates` action.
# The x30over variant is x30on where themes may be uploaded too: the plugin
# and the theme of reference/writes/themes uploaded again at a later and at
# an earlier version, then replaced. %package% is the attachment PHP kept the
# last upload as.
# Nonces are masked as %nonce:action%, and the Quick Draft's auto-draft ID
# as %auto-draft%; requests name the host as 127.0.0.1:8081, the home of
# HYSCRIBE_PHP_HOME=http://127.0.0.1:8081 on another port. An install writes
# the plugin's files, which are deleted after, so the Ajax requests come
# before the upload; start from a fresh db.sh up and php.sh up, and take both
# down after.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
BASE="${HYSCRIBE_PHP_URL:-http://127.0.0.1:8081}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
HERE="$ROOT/reference/plugin-install"
OUT="$ROOT/crates/hyscribe-http/tests/golden/plugin-install.tsv"
MU=/var/www/html/wp-content/mu-plugins
PLUGINS=/var/www/html/wp-content/plugins
THEMES=/var/www/html/wp-content/themes
TMP=$(mktemp)
NONCES=$(mktemp)
WORK=$(mktemp -d)
cleanup() {
  rm -rf "$TMP" "$NONCES" "$WORK"
  "$DOCKER" exec "$NAME" rm -rf "$MU/hyscribe-as-role.php" "$MU/hyscribe-variants.php" "$MU/hyscribe-registry.php" \
    "$PLUGINS/hyscribe-test" "$PLUGINS/hyscribe-forms" "$THEMES/hyscribe-theme"
  "$ROOT/reference/admin-look/look.sh" remove || true
}
trap cleanup EXIT
"$ROOT/reference/admin-look/look.sh" add
"$DOCKER" exec "$NAME" mkdir -p "$MU" "$PLUGINS/hyscribe-test"
"$DOCKER" exec -i "$NAME" sh -c "cat > $PLUGINS/hyscribe-test/hyscribe-test.php" < "$ROOT/reference/plugins/hyscribe-test/hyscribe-test.php"
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-as-role.php" < "$ROOT/reference/admin-menu/as-role.php"
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-variants.php" < "$ROOT/reference/plugins/variants.php"
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-registry.php" < "$HERE/registry.php"
# A plugin to upload, zipped as wordpress.org's are.
mkdir "$WORK/hyscribe-forms"
printf '%s\n' '<?php' '/**' ' * Plugin Name: hyscribe-forms' ' * Version: 0.3.0' ' */' > "$WORK/hyscribe-forms/hyscribe-forms.php"
(cd "$WORK" && zip -q -r hyscribe-forms.zip hyscribe-forms)
# The same plugin and the oracle's theme at other versions.
"$DOCKER" exec "$NAME" mkdir -p "$THEMES/hyscribe-theme"
for file in index.php style.css; do
  "$DOCKER" exec -i "$NAME" sh -c "cat > $THEMES/hyscribe-theme/$file" < "$ROOT/reference/writes/themes/hyscribe-theme/$file"
done
"$DOCKER" exec "$NAME" chown -R www-data:www-data "$THEMES/hyscribe-theme"
for version in 0.2.0 0.0.9; do
  mkdir -p "$WORK/$version/hyscribe-forms"
  sed "s/0\\.3\\.0/$version/" "$WORK/hyscribe-forms/hyscribe-forms.php" > "$WORK/$version/hyscribe-forms/hyscribe-forms.php"
  cp -r "$ROOT/reference/writes/themes/hyscribe-theme" "$WORK/$version/"
  sed -i "s/^Version: .*/Version: $version/" "$WORK/$version/hyscribe-theme/style.css"
  (cd "$WORK/$version" && zip -q -r "../forms-$version.zip" hyscribe-forms && zip -q -r "../theme-$version.zip" hyscribe-theme)
done
sed 's/0\.3\.0/0.4.0/' "$WORK/hyscribe-forms/hyscribe-forms.php" > "$WORK/0.2.0/hyscribe-forms/hyscribe-forms.php"
(cd "$WORK/0.2.0" && zip -q -r ../forms-0.4.0.zip hyscribe-forms)
printf 'A package.\n' > "$WORK/hyscribe-forms.hyx"
"$DOCKER" exec "$NAME" php -r 'require "/var/www/html/wp-load.php"; wp_set_current_user( 1 ); foreach ( array_slice( $argv, 1 ) as $action ) { echo wp_create_nonce( $action ), "\t", $action, "\n"; }' \
  log-out heartbeat-nonce wp_rest updates bulk-plugins screen-options-nonce plugin-upload install-plugin_hyscribe-forms \
  activate-plugin_hyscribe-test/hyscribe-test.php activate-plugin_hyscribe-forms/hyscribe-forms.php \
  welcome-panel-nonce replyto-comment add-post closedpostboxes meta-box-order approve-comment_1 delete-comment_1 \
  internal-linking community_events health-check-site-status health-check-site-status-result trash-post_1 \
  inlineeditnonce bulk-posts theme-upload plugin-upload-cancel-overwrite theme-upload-cancel-overwrite \
  switch-theme_hyscribe-theme > "$NONCES"
nonce() { awk -F'\t' -v a="$1" '$2 == a { print $1 }' "$NONCES"; }
mask() {
  php -r '
    $p = file_get_contents( $argv[1] );
    foreach ( file( $argv[2], FILE_IGNORE_NEW_LINES ) as $line ) {
      list( $nonce, $action ) = explode( "\t", $line );
      $p = str_replace( $nonce, "%nonce:$action%", $p );
    }
    $p = preg_replace( "/\"time\":\"[0-9]+\"/", "\"time\":\"%time%\"", $p );
    $p = preg_replace( "/([?&;]package=)[0-9]+/", "\\1%package%", $p );
    $p = preg_replace( "/(name=\"post_ID\" value=\")[0-9]+/", "\\1%auto-draft%", $p );
    echo bin2hex( $p );' "$1" "$NONCES"
}
: > "$OUT"
PACKAGE=
# A request as variant and role; a POST's fields have %nonce:action% and
# %work% (where the files to upload are) put in.
ask() {
  local variant=$1 request=$2 role=$3 args=()
  case "$request" in
    POST\ *)
      local rest=${request#POST } path fields
      path=${rest%% *} fields=${rest#* }
      for field in $fields; do
        while [[ $field =~ %nonce:([^%]*)% ]]; do field=${field//${BASH_REMATCH[0]}/$(nonce "${BASH_REMATCH[1]}")}; done
        args+=(-F "${field//%work%/$WORK}")
      done ;;
    *) local path=$request ;;
  esac
  local url=${path//%package%/$PACKAGE}
  while [[ $url =~ %nonce:([^%]*)% ]]; do url=${url//${BASH_REMATCH[0]}/$(nonce "${BASH_REMATCH[1]}")}; done
  : > "$TMP"
  status=$(curl -s -o "$TMP" -w '%{http_code}' -H 'Host: 127.0.0.1:8081' -b "hyscribe_role=$role; hyscribe_variant=$variant" ${args[@]+"${args[@]}"} "$BASE/wp-admin/$url")
  PACKAGE=$(grep -o 'package=[0-9]*' "$TMP" | head -1 | cut -d= -f2 || true)
  printf '%s\t%s\t%s\t%s\t%s\n' "$variant" "$request" "$role" "$status" "$(mask "$TMP")" >> "$OUT"
}
while IFS=$'\t' read -r variant request role; do
  ask "$variant" "$request" "$role"
done < <(grep -v '^#' "$HERE/requests.list")
"$DOCKER" exec "$NAME" test -f "$PLUGINS/hyscribe-forms/hyscribe-forms.php" || { echo "the upload installed nothing" >&2; exit 1; }
wc -l "$OUT"
