#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records the PHP oracle's Plugins screen and actions with the plugin the
# test extension stands in for (reference/plugins/hyscribe-test, MVP 11.3),
# installed in the container's plugins folder for the run and the only
# plugin listed (variants.php):
# - the screen in the variants of variants.php (the x24 ones with update
#   rows) and query arguments, as
#   crates/hyscribe-admin/tests/golden/plugins.tsv:
#   variant<TAB>query<TAB>role<TAB>hex(page)
# - the actions of actions.list, each from the options as they were, as
#   crates/hyscribe-http/tests/golden/plugin-actions.tsv:
#   case<TAB>status<TAB>Location<TAB>hex(body)<TAB>active_plugins<TAB>recently_activated
#   (the Location's nonces masked as the body's)
#   the options as the action left them: value and autoload, or - for none,
#   recently_activated's times as %time%.
# - the block editor's assets (SDK 0.9) in x28editor, over x28admin's state;
# - the admin hooks of SDK 0.8 in x28admin (ext_hooks admin): the
#   extension's page and the Plugins screen, into the same
#   extension-admin.tsv
# - the media modal its `admin_enqueue_scripts` enqueues (SDK 0.9) in x31media
#   and x31mediapost, and its page asked with arguments of its own in x31path,
#   into the same extension-admin.tsv
# - the help tabs and the help sidebar its top page's load action sets
#   (SDK 0.10) in x49help (ext_hooks help), as the administrator and an
#   editor, into the same extension-admin.tsv
# - a page named like a file, a capability for either of two, and a load
#   action that answers a download (x84file and x84export, ext_hooks file),
#   into the same extension-admin.tsv
# - its top level page's load action (SDK 0.8) in x29die, x29die-plain,
#   x29redirect and x29away (ext_hooks die and so on): wp_die() and
#   wp_safe_redirect(), the page column led by the Location header sent
# - the settings page's save through options.php in x30save (the Location
#   header, then the page), the page it sends back to in x30saved, and the
#   save refused to an editor (x30editor), with an expired nonce
#   (x30expired) and for a group nothing registered (x30unknown), from the
#   x14page state, into the same extension-admin.tsv
# - forms posted to its top page (SDK 0.9) in x31get, x31stay, x31redirect,
#   x31expired, x31editor, x31upload and x31other (ext_hooks forms), the
#   Location header sent first, into the same extension-admin.tsv
# - the extension's admin pages (SDK 0.4) in the x14page variant, the
#   plugin active and ext_title set (a top level page asked under Media
#   by one without its capability: "Cannot load"), as
#   crates/hyscribe-http/tests/golden/extension-admin.tsv:
#   variant<TAB>path<TAB>role<TAB>status<TAB>hex(page)
# - the body tag of front end pages as a visitor with the plugin active and
#   its page hooks on (x13hooks) or set to trap (x13fail), and over more
#   pages (a 404 among them) with what its page context and escaping
#   answer (x16context, SDK 0.6; the `secret_key` option set, and a feed's
#   the_content marks too), as
#   crates/hyscribe-http/tests/golden/extension-pages.tsv:
#   variant<TAB>path<TAB>hex(body tag)[<TAB>hex(content type)<TAB>hex(body)]
#   (the last two for forms posted to the front end)
#   and, in x13hooks, what the_content filters of the plugin left of the
#   content, as x13hooks-content rows: from the first <!--ext9--> to the
#   last <!-- ext --> (newlines as they are), or nothing
#   (the auth salt is the tests' by the must-use plugin hyscribe-salt.php,
#   as the container's are random, so wp_hash() answers alike)
# - the front end's head in x22head, x22title and x22remove (the plugin's
#   ext_hooks), and a feed's first title, as extension-head.tsv: variant<TAB>path<TAB>hex(head)
#   and in x25scripts the page's script tags and its </head>, in order,
#   and in x25styles the link and style tags of the plugin's style with
#   no source (ext-inline), and
#   in x26vars the query vars its wp_head prints (its ext-vars meta tag)
# Nonces are masked as %nonce:action%, as reference/appearance/golden.sh
# masks them. The states are written with SQL and the options table is put
# back after every request, as viewing the screen writes; start from a
# fresh db.sh up and php.sh up, and take both down after.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
DB="${HYSCRIBE_DB_CONTAINER:-hyscribe-default-install-db}"
BASE="${HYSCRIBE_PHP_URL:-http://127.0.0.1:8081}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
HERE="$ROOT/reference/plugins"
SCREENS="$ROOT/crates/hyscribe-admin/tests/golden/plugins.tsv"
ACTIONS="$ROOT/crates/hyscribe-http/tests/golden/plugin-actions.tsv"
PAGES="$ROOT/crates/hyscribe-http/tests/golden/extension-pages.tsv"
ADMIN="$ROOT/crates/hyscribe-http/tests/golden/extension-admin.tsv"
HEAD="$ROOT/crates/hyscribe-http/tests/golden/extension-head.tsv"
MU=/var/www/html/wp-content/mu-plugins
PLUGIN=/var/www/html/wp-content/plugins/hyscribe-test
TMP=$(mktemp)
NONCES=$(mktemp)
OPTIONS=$(mktemp)
sql() { "$DOCKER" exec -i "$DB" mariadb -uroot -preference-only wordpress "$@"; }
"$DOCKER" exec "$DB" mariadb-dump -uroot -preference-only wordpress wp_options > "$OPTIONS"
cleanup() {
  sql < "$OPTIONS"
  rm -f "$TMP" "$TMP.h" "$TMP.p" "$NONCES" "$OPTIONS"
  "$DOCKER" exec "$NAME" rm -rf "$MU/hyscribe-as-role.php" "$MU/hyscribe-variants.php" "$MU/hyscribe-salt.php" "$MU/hyscribe-client.php" "$PLUGIN"
  "$ROOT/reference/admin-look/look.sh" remove || true
}
trap cleanup EXIT
"$ROOT/reference/admin-look/look.sh" add
"$DOCKER" exec "$NAME" mkdir -p "$MU" "$PLUGIN"
"$DOCKER" exec -i "$NAME" sh -c "cat > $PLUGIN/hyscribe-test.php" < "$HERE/hyscribe-test/hyscribe-test.php"
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-as-role.php" < "$ROOT/reference/admin-menu/as-role.php"
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-variants.php" < "$HERE/variants.php"
file=hyscribe-test/hyscribe-test.php
actions="ext-form log-out heartbeat-nonce wp_rest updates bulk-plugins screen-options-nonce activate-plugin_$file deactivate-plugin_$file activate-plugin_missing/missing.php activate-plugin_../x.php plugin-activation-error_$file hyscribe_test-options hyscribe_other-options addon_group-options"
# shellcheck disable=SC2086
"$DOCKER" exec "$NAME" php -r 'require "/var/www/html/wp-load.php"; wp_set_current_user( 1 ); foreach ( array_slice( $argv, 1 ) as $action ) { echo wp_create_nonce( $action ), "\t", $action, "\n"; }' \
  $actions > "$NONCES"
nonce() { awk -F'\t' -v a="$1" '$2 == a { print $1 }' "$NONCES"; }
mask() {
  php -r '
    $p = file_get_contents( $argv[1] );
    foreach ( file( $argv[2], FILE_IGNORE_NEW_LINES ) as $line ) {
      list( $nonce, $action ) = explode( "\t", $line );
      $p = str_replace( $nonce, "%nonce:$action%", $p );
    }
    $p = preg_replace( "/\"time\":\"[0-9]+\"/", "\"time\":\"%time%\"", $p );
    echo bin2hex( $p );' "$1" "$NONCES"
}
# The state of a variant, in SQL: active_plugins, recently_activated and the
# plugin's ext_hooks.
state() {
  local active='a:0:{}' recent='' hooks='' title='' key=''
  case "$1" in
    x13active | x24active) active="a:1:{i:0;s:31:\"$file\";}" ;;
    x14page) active="a:1:{i:0;s:31:\"$file\";}" title="Hello World" ;;
    x13hooks) active="a:1:{i:0;s:31:\"$file\";}" hooks=on ;;
    x22head) active="a:1:{i:0;s:31:\"$file\";}" hooks=head ;;
    x22title) active="a:1:{i:0;s:31:\"$file\";}" hooks=title ;;
    x22remove) active="a:1:{i:0;s:31:\"$file\";}" hooks=remove ;;
    x16context) active="a:1:{i:0;s:31:\"$file\";}" hooks=context key=1 ;;
    x25scripts) active="a:1:{i:0;s:31:\"$file\";}" hooks=scripts ;;
    x26vars) active="a:1:{i:0;s:31:\"$file\";}" hooks=vars ;;
    x28admin) active="a:1:{i:0;s:31:\"$file\";}" hooks=admin ;;
    x29die | x29die-plain | x29redirect | x29away) active="a:1:{i:0;s:31:\"$file\";}" hooks=${1#x29} ;;
    x84file | x84export) active="a:1:{i:0;s:31:\"$file\";}" hooks=file ;;
    x49help) active="a:1:{i:0;s:31:\"$file\";}" hooks=help ;;
    xaddon) active="a:1:{i:0;s:31:\"$file\";}" hooks=addon ;;
    x31forms) active="a:1:{i:0;s:31:\"$file\";}" hooks=forms ;;
    x31media) active="a:1:{i:0;s:31:\"$file\";}" title="Hello World" hooks=media ;;
    x31mediapost) active="a:1:{i:0;s:31:\"$file\";}" title="Hello World" hooks=media-post ;;
    x13fail) hooks=trap ;;
    x32refuse) hooks=refuse ;;
    x13missing) active="a:2:{i:0;s:31:\"$file\";i:1;s:19:\"missing/missing.php\";}" ;;
    x13other) active="a:1:{i:0;s:23:\"wordfence/wordfence.php\";}" ;;
    x13both) active="a:2:{i:0;s:31:\"$file\";i:1;s:23:\"wordfence/wordfence.php\";}" ;;
    x13recent) recent="a:2:{s:31:\"$file\";i:4102444800;s:11:\"old/old.php\";i:1000000000;}" ;;
  esac
  printf "UPDATE wp_options SET option_value = '%s' WHERE option_name = 'active_plugins';\n" "$active" | sql
  if [ -n "$recent" ]; then
    printf "INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('recently_activated', '%s', 'off');\n" "$recent" | sql
  fi
  if [ -n "$title" ]; then
    printf "INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('ext_title', '%s', 'auto');\n" "$title" | sql
  fi
  # The key wp_hash() signs a plugin's scheme under, which PHP would draw at random.
  if [ -n "$key" ]; then
    printf "INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('secret_key', 'A key the oracle stores.', 'auto');\n" | sql
  fi
  if [ -n "$hooks" ]; then
    printf "INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('ext_hooks', '%s', 'auto');\n" "$hooks" | sql
  fi
}
: > "$SCREENS"
# A view: variant, query as recorded, role, and the query asked if another.
screen() {
  state "$1"
  : > "$TMP"
  status=$(curl -s -o "$TMP" -w '%{http_code}' -b "hyscribe_role=$3; hyscribe_variant=$1" "$BASE/wp-admin/plugins.php${4:-$2}")
  [ "$status" = 200 ] || { echo "PHP answered $status for $1 $2" >&2; exit 1; }
  printf '%s\t%s\t%s\t%s\n' "$1" "$2" "$3" "$(mask "$TMP")" >> "$SCREENS"
  sql < "$OPTIONS"
}
screen x13inactive '' administrator
screen x13active '' administrator
screen x13missing '' administrator
screen x13recent '' administrator
screen x13active '?activate=true&plugin_status=all&paged=1&s=' administrator
screen x13inactive '?deactivate=true&plugin_status=all&paged=1&s=' administrator
screen x13active '?plugin_status=active' administrator
screen x13active '?plugin_status=inactive' administrator
screen x13inactive '?plugin_status=inactive' administrator
screen x13inactive '?plugin_status=search' administrator
screen x13recent '?plugin_status=recently_activated' administrator
screen x13hidden '' administrator
screen x13hooks '' administrator
screen x13inactive '?error=true&plugin=hyscribe-test%2Fhyscribe-test.php&_error_nonce=0123456789' administrator
# ADR 0024's update rows (variants.php).
for variant in x24update x24active x24revoked x24hidden; do screen "$variant" '' administrator; done
# The actions: each case's variant, role, and request with the nonce of
# the action named (- for none).
option() {
  printf "SELECT option_value, autoload FROM wp_options WHERE option_name = '%s';\n" "$1" | sql -N \
    | sed -E 's/i:[0-9]{10};/i:%time%;/g' | tr '\t' ' '
}
: > "$ACTIONS"
failed=
while IFS=$'\t' read -r case variant role query action; do
  state "$variant"
  case "$action" in
    -) ;;
    bad) query="$query&_wpnonce=0123456789" ;;
    *) query="$query&_wpnonce=$(nonce "${action/\%file\%/$file}")" ;;
  esac
  : > "$TMP"
  out=$(curl -s -o "$TMP" -D "$TMP.h" -w '%{http_code}' -b "hyscribe_role=$role; hyscribe_variant=$variant" "$BASE/wp-admin/plugins.php?$query")
  location=$(grep -i '^location:' "$TMP.h" | sed 's/^[Ll]ocation: //' | tr -d '\r' || true)
  [ "$case" = activate-fails ] && failed="?${location#*plugins.php?}"
  while IFS=$'\t' read -r value name; do location=${location//$value/%nonce:$name%}; done < "$NONCES"
  active=$(option active_plugins)
  recent=$(option recently_activated)
  printf '%s\t%s\t%s\t%s\t%s\t%s\n' "$case" "$out" "${location:--}" "$(mask "$TMP")" "${active:--}" "${recent:--}" >> "$ACTIONS"
  sql < "$OPTIONS"
done < <(grep -v '^#' "$HERE/actions.list")
# The screen the failed activation sends to, with the nonce it made.
masked="$failed"
while IFS=$'\t' read -r value name; do masked=${masked//$value/%nonce:$name%}; done < "$NONCES"
screen x13inactive "$masked" administrator "$failed"
# The extension's admin pages, each as a role.
: > "$ADMIN"
for asked in administrator:options-general.php?page=hyscribe-test administrator:admin.php?page=hyscribe-test-top \
  administrator:admin.php?page=hyscribe-test-sub editor:admin.php?page=hyscribe-test-top \
  editor:admin.php?page=hyscribe-test-sub editor:options-general.php?page=hyscribe-test \
  administrator:admin.php?page=hyscribe-test-admin editor:admin.php?page=hyscribe-test-admin \
  editor:tools.php?page=hyscribe-test-admin editor:upload.php?page=hyscribe-test-admin \
  administrator:tools.php?page=hyscribe-test administrator:admin.php?page=hyscribe-test-top\&post_type=page \
  administrator:admin.php?page=hyscribe-test-top\&post_type=nope; do
  role=${asked%%:*} path=${asked#*:}
  state x14page
  : > "$TMP"
  status=$(curl -s -o "$TMP" -w '%{http_code}' -b "hyscribe_role=$role; hyscribe_variant=x14page" "$BASE/wp-admin/$path")
  printf '%s\t%s\t%s\t%s\t%s\n' x14page "$path" "$role" "$status" "$(mask "$TMP")" >> "$ADMIN"
  sql < "$OPTIONS"
done
# The admin hooks of SDK 0.8 (x28admin): the extension's page, the
# dashboard and the Plugins screen as the administrator.
for path in admin.php?page=hyscribe-test-top plugins.php; do
  state x28admin
  : > "$TMP"
  status=$(curl -s -o "$TMP" -w '%{http_code}' -b "hyscribe_role=administrator; hyscribe_variant=x28admin" "$BASE/wp-admin/$path")
  printf '%s\t%s\t%s\t%s\t%s\n' x28admin "$path" administrator "$status" "$(mask "$TMP")" >> "$ADMIN"
  sql < "$OPTIONS"
done
# The media modal an extension's `admin_enqueue_scripts` enqueues (SDK 0.9)
# on its page, with and without a post (x31media, x31mediapost).
for variant in x31media x31mediapost; do
  state "$variant"
  : > "$TMP"
  status=$(curl -s -o "$TMP" -w '%{http_code}' -b "hyscribe_role=administrator; hyscribe_variant=$variant" "$BASE/wp-admin/admin.php?page=hyscribe-test-top")
  printf '%s\t%s\t%s\t%s\t%s\n' "$variant" admin.php?page=hyscribe-test-top administrator "$status" "$(mask "$TMP")" >> "$ADMIN"
  sql < "$OPTIONS"
done
# The help tabs and sidebar its page's load action sets (SDK 0.10, x49help).
for role in administrator editor; do
  state x49help
  : > "$TMP"
  status=$(curl -s -H "Host: ${HYSCRIBE_PHP_HOST:-127.0.0.1:8081}" -o "$TMP" -w '%{http_code}' -b "hyscribe_role=$role; hyscribe_variant=x49help" "$BASE/wp-admin/admin.php?page=hyscribe-test-top")
  printf '%s\t%s\t%s\t%s\t%s\n' x49help admin.php?page=hyscribe-test-top "$role" "$status" "$(mask "$TMP")" >> "$ADMIN"
  sql < "$OPTIONS"
done
# Its page asked with arguments of its own (x31path), as a React screen's `path`.
state x14page
: > "$TMP"
status=$(curl -s -o "$TMP" -w '%{http_code}' -b "hyscribe_role=administrator; hyscribe_variant=x14page" "$BASE/wp-admin/admin.php?page=hyscribe-test-top&path=%2Fhome&tab=a")
printf '%s\t%s\t%s\t%s\t%s\n' x31path 'admin.php?page=hyscribe-test-top&path=%2Fhome&tab=a' administrator "$status" "$(mask "$TMP")" >> "$ADMIN"

# A page named like a file, and a capability that depends on the user (x84file,
# ext_hooks file): its page and its submenu page, whose menu lists them, as the
# administrator, and the page as an editor, who has neither capability; then its load action's CSV download (x84export): the type and
# disposition headers, then the body.
for asked in administrator:admin.php?page=hyscribe-test-file.php administrator:admin.php?page=hyscribe-test-file-sub.php \
  editor:admin.php?page=hyscribe-test-file.php; do
  role=${asked%%:*} path=${asked#*:}
  state x84file
  : > "$TMP"
  status=$(curl -s -o "$TMP" -w '%{http_code}' -b "hyscribe_role=$role; hyscribe_variant=x84file" "$BASE/wp-admin/$path")
  printf '%s\t%s\t%s\t%s\t%s\n' x84file "$path" "$role" "$status" "$(mask "$TMP")" >> "$ADMIN"
  sql < "$OPTIONS"
done
export84='admin.php?page=hyscribe-test-file.php&ext_export=1'
state x84export
: > "$TMP"
status=$(curl -s -D "$TMP.h" -o "$TMP" -w '%{http_code}' -b "hyscribe_role=administrator; hyscribe_variant=x84export" "$BASE/wp-admin/$export84")
{ grep -iE '^content-(type|disposition):' "$TMP.h" | tr -d '\r' | sort || true; cat "$TMP"; } > "$TMP.p"
printf '%s\t%s\t%s\t%s\t%s\n' x84export "$export84" administrator "$status" "$(mask "$TMP.p")" >> "$ADMIN"
sql < "$OPTIONS"

# The block editor's assets of its own (SDK 0.9, x28editor): the lines of the
# post editor as the administrator that hold the plugin's enqueued assets.
state x28admin
: > "$TMP"
status=$(curl -s -o "$TMP" -w '%{http_code}' -b "hyscribe_role=administrator; hyscribe_variant=x28admin" "$BASE/wp-admin/post.php?post=1&action=edit")
printf '%s\t%s\t%s\t%s\t%s\n' x28editor "post.php?post=1&action=edit" administrator "$status" "$(grep -E 'ext-(editor|admin)-(css|js)' "$TMP" | xxd -p | tr -d '\n')" >> "$ADMIN"
sql < "$OPTIONS"
# Its top level page's load action (SDK 0.8) in x29die, x29die-plain,
# x29redirect and x29away: the Location header, if one is sent, then the page.
for variant in x29die x29die-plain x29redirect x29away; do
  state "$variant"
  : > "$TMP"
  status=$(curl -s -D "$TMP.h" -o "$TMP" -w '%{http_code}' -b "hyscribe_role=administrator; hyscribe_variant=$variant" "$BASE/wp-admin/admin.php?page=hyscribe-test-top")
  { grep -i '^location:' "$TMP.h" | tr -d '\r' || true; cat "$TMP"; } > "$TMP.p"
  printf '%s\t%s\t%s\t%s\t%s\n' "$variant" admin.php?page=hyscribe-test-top administrator "$status" "$(mask "$TMP.p")" >> "$ADMIN"
  sql < "$OPTIONS"
done
# The settings page's save (x30): its form's fields, the group and nonce given.
save_body() {
  printf 'option_page=%s&action=update&_wpnonce=%s&_wp_http_referer=%%2Fwp-admin%%2Foptions-general.php%%3Fpage%%3Dhyscribe-test&ext_title=+Hello+%%3Cb%%3EWorld%%3C%%2Fb%%3E%%21+&submit=Save+Changes' "$1" "$2"
}
for asked in x30save:administrator:hyscribe_test x30editor:editor:hyscribe_test x30expired:administrator:hyscribe_test x30unknown:administrator:hyscribe_other; do
  IFS=: read -r variant role group <<< "$asked"
  state x14page
  given=$(nonce "$group-options")
  [ "$variant" != x30expired ] || given=0123456789
  : > "$TMP"
  status=$(curl -s -D "$TMP.h" -o "$TMP" -w '%{http_code}' -b "hyscribe_role=$role; hyscribe_variant=x14page" \
    -H 'Content-Type: application/x-www-form-urlencoded' --data-raw "$(save_body "$group" "$given")" "$BASE/wp-admin/options.php")
  { grep -i '^location:' "$TMP.h" | tr -d '\r' || true; cat "$TMP"; } > "$TMP.p"
  printf '%s\t%s\t%s\t%s\t%s\n' "$variant" options.php "$role" "$status" "$(mask "$TMP.p")" >> "$ADMIN"
  if [ "$variant" = x30save ]; then
    : > "$TMP"
    path='options-general.php?page=hyscribe-test&settings-updated=true'
    status=$(curl -s -o "$TMP" -w '%{http_code}' -b "hyscribe_role=administrator; hyscribe_variant=x14page" "$BASE/wp-admin/$path")
    printf '%s\t%s\t%s\t%s\t%s\n' x30saved "$path" administrator "$status" "$(mask "$TMP")" >> "$ADMIN"
  fi
  sql < "$OPTIONS"
done
# The add-on's hook and return from options.php. The top page leaves
# the notice unread. Only the submenu calls settings_errors().
for slug in hyscribe-test-top ext-addon.php; do
  state xaddon
  group=hyscribe_test
  [ "$slug" != ext-addon.php ] || group=addon_group
  page="admin.php?page=$slug"
  back="/wp-admin/$page&settings-updated=true"
  status=$(curl -s -D "$TMP.h" -o "$TMP" -w '%{http_code}' -b hyscribe_role=administrator \
    --data-raw "option_page=$group&action=update&_wpnonce=$(nonce "$group-options")&_wp_http_referer=%2Fwp-admin%2Fadmin.php%3Fpage%3D$slug&ext_form_note=hello" "$BASE/wp-admin/options.php")
  [ "$status" = 302 ]
  grep -Fiq "Location: $back" "$TMP.h"
  status=$(curl -s -o "$TMP" -w '%{http_code}' -b hyscribe_role=administrator "$BASE$back")
  [ "$status" = 200 ]
  if [ "$slug" = ext-addon.php ]; then
    grep -Fq '<p>Child hyscribe-test_page_ext-addon</p><div class="notice notice-success' "$TMP"
    grep -Fq '<strong>Settings saved.</strong>' "$TMP"
    status=$(curl -s -o "$TMP" -w '%{http_code}' -b hyscribe_role=editor "$BASE/wp-admin/$page")
    [ "$status" = 403 ]
  else
    grep -Fq 'id="ext-top"' "$TMP"
    if grep -Fq '<strong>Settings saved.</strong>' "$TMP"; then exit 1; fi
  fi
  sql < "$OPTIONS"
done
# Forms posted to the extension's own page (SDK 0.9, x31forms): the page
# read and posted as urlencoded and multipart forms, its own nonce and
# capability, the note saved with a settings notice and the redirect back
# with its Location header sent first, then the page.
page31='admin.php?page=hyscribe-test-top&tab=general'
form31() {
  local variant=$1 role=$2 given=$3 extra=$4
  state x31forms
  : > "$TMP"
  status=$(curl -s -H 'Host: 127.0.0.1:8081' -D "$TMP.h" -o "$TMP" -w '%{http_code}' -b "hyscribe_role=$role; hyscribe_variant=x31forms" \
    -H 'Content-Type: application/x-www-form-urlencoded' \
    --data-raw "ext_form=1&_wpnonce=$given&ext_note=+Hello+%3Cb%3EWorld%3C%2Fb%3E%21+$extra" "$BASE/wp-admin/$page31")
  { grep -i '^location:' "$TMP.h" | tr -d '\r' || true; cat "$TMP"; } > "$TMP.p"
  printf '%s\t%s\t%s\t%s\t%s\n' "$variant" "$page31" "$role" "$status" "$(mask "$TMP.p")" >> "$ADMIN"
  sql < "$OPTIONS"
}
state x31forms
: > "$TMP"
status=$(curl -s -H 'Host: 127.0.0.1:8081' -o "$TMP" -w '%{http_code}' -b "hyscribe_role=administrator; hyscribe_variant=x31forms" "$BASE/wp-admin/$page31")
printf '%s\t%s\t%s\t%s\t%s\n' x31get "$page31" administrator "$status" "$(mask "$TMP")" >> "$ADMIN"
sql < "$OPTIONS"
form31 x31stay administrator "$(nonce ext-form)" '&ext_stay=1'
form31 x31redirect administrator "$(nonce ext-form)" ''
form31 x31expired administrator 0123456789 ''
form31 x31editor editor "$(nonce ext-form)" ''
state x31forms
: > "$TMP"
printf 'Plain notes.' > "$TMP.f"
status=$(curl -s -H 'Host: 127.0.0.1:8081' -D "$TMP.h" -o "$TMP" -w '%{http_code}' -b "hyscribe_role=administrator; hyscribe_variant=x31forms" \
  -F ext_form=1 -F "_wpnonce=$(nonce ext-form)" -F ext_stay=1 -F ext_note=With+file \
  -F "ext_file=@$TMP.f;type=text/plain;filename=notes.txt" "$BASE/wp-admin/$page31")
printf '%s\t%s\t%s\t%s\t%s\n' x31upload "$page31" administrator "$status" "$(mask "$TMP")" >> "$ADMIN"
sql < "$OPTIONS"
# A post of another form, which the page reads without saving.
state x31forms
: > "$TMP"
status=$(curl -s -H 'Host: 127.0.0.1:8081' -o "$TMP" -w '%{http_code}' -b "hyscribe_role=administrator; hyscribe_variant=x31forms" \
  -H 'Content-Type: application/x-www-form-urlencoded' --data-raw 'other=1&list%5B%5D=a&list%5B%5D=b' "$BASE/wp-admin/$page31")
printf '%s\t%s\t%s\t%s\t%s\n' x31other "$page31" administrator "$status" "$(mask "$TMP")" >> "$ADMIN"
sql < "$OPTIONS"
# The front end as a visitor: user 1 no longer logged in, the client
# 127.0.0.1 where Docker's gateway connects.
"$DOCKER" exec "$NAME" rm -f "$MU/hyscribe-as-role.php"
echo '<?php $_SERVER["REMOTE_ADDR"] = "127.0.0.1";' | "$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-client.php"
: > "$PAGES"
# A view: variant, path, and for a POST its content type and body (as
# printf '%b' reads it), sent with a user agent and a referer.
front() {
  state "$1"
  : > "$TMP"
  local args=()
  if [ -n "${3:-}" ]; then
    printf '%b' "$4" > "$TMP.h"
    args=(-H "Content-Type: $3" -A 'HyScribe-Test/1.0' -e 'http://127.0.0.1:8081/?p=1' --data-binary "@$TMP.h")
  fi
  status=$(curl -s -o "$TMP" -w '%{http_code}' ${args[@]+"${args[@]}"} "$BASE$2")
  [ "$status" = 200 ] || { echo "PHP answered $status for $1 $2" >&2; exit 1; }
  printf '%s\t%s\t%s' "$1" "$2" "$(grep -o '<body class="[^"]*">' "$TMP" | tr -d '\n' | xxd -p | tr -d '\n')" >> "$PAGES"
  [ -z "${3:-}" ] || printf '\t%s\t%s' "$(printf '%s' "$3" | xxd -p | tr -d '\n')" "$(xxd -p < "$TMP.h" | tr -d '\n')" >> "$PAGES"
  echo >> "$PAGES"
  sql < "$OPTIONS"
}
for variant in x13hooks x13fail; do
  for path in / '/?p=1'; do
    state "$variant"
    : > "$TMP"
    status=$(curl -s -o "$TMP" -w '%{http_code}' "$BASE$path")
    [ "$status" = 200 ] || { echo "PHP answered $status for $variant $path" >&2; exit 1; }
    printf '%s\t%s\t%s\n' "$variant" "$path" "$(grep -o '<body class="[^"]*">' "$TMP" | tr -d '\n' | xxd -p | tr -d '\n')" >> "$PAGES"
    if [ "$variant" = x13hooks ]; then
      cut=$(tr '\n' '\001' < "$TMP" | grep -a -o '<!--ext9-->.*<!-- ext -->' | tr '\001' '\n') || true
      printf '%s\t%s\t%s\n' "$variant-content" "$path" "$(printf '%s' "$cut" | xxd -p | tr -d '\n')" >> "$PAGES"
    fi
    sql < "$OPTIONS"
  done
done
# Forms posted to the front end, which the plugin reads on parse_request.
front x13hooks / application/x-www-form-urlencoded "_ext_form=1&your-name=Ann+O%27Neil&tags[]=a"
front x13hooks '/?p=1' 'multipart/form-data; boundary=B' '--B\r\nContent-Disposition: form-data; name="your-name"\r\n\r\nAnn\r\n--B\r\nContent-Disposition: form-data; name="file-1"; filename="notes.txt"\r\nContent-Type: text/plain\r\n\r\nPlain notes.\r\n--B\r\nContent-Disposition: form-data; name="none"; filename=""\r\n\r\n\r\n--B--\r\n'
"$DOCKER" exec "$NAME" rm -f "$MU/hyscribe-client.php"

# The front end's head as a visitor in each head variant, and a feed's
# first title.
: > "$HEAD"
for variant in x22head x22title x22remove; do
  for path in / '/?p=1' '/?page_id=2' '/?s=hello' '/?p=404404' '/?p=1&replytocom=1' '/?feed=rss2'; do
    state "$variant"
    : > "$TMP"
    curl -s -o "$TMP" "$BASE$path"
    head=$(php -r '$p = file_get_contents( $argv[1] ); $at = strpos( $p, "<head>" );
      if ( false === $at ) { preg_match( "#<title>.*?</title>#s", $p, $m ); echo $m[0]; }
      else { echo substr( $p, $at, strpos( $p, "</head>" ) + 7 - $at ); }' "$TMP" | xxd -p | tr -d '\n')
    printf '%s\t%s\t%s\n' "$variant" "$path" "$head" >> "$HEAD"
    sql < "$OPTIONS"
  done
done
# The plugin's scripts (SDK 0.6): each page's script tags and </head>.
for path in / '/?p=1'; do
  state x25scripts
  : > "$TMP"
  curl -s -o "$TMP" "$BASE$path"
  tags=$(php -r 'preg_match_all( "#<script\b.*?</script>|</head>#s", file_get_contents( $argv[1] ), $m );
    echo implode( "\n", $m[0] );' "$TMP" | xxd -p | tr -d '\n')
  printf '%s\t%s\t%s\n' x25scripts "$path" "$tags" >> "$HEAD"
  sql < "$OPTIONS"
done
# The plugin's style with no source and an inline style (SDK 0.6): its
# style element only, no link.
for path in / '/?p=1'; do
  state x25scripts
  : > "$TMP"
  curl -s -o "$TMP" "$BASE$path"
  tags=$(php -r 'preg_match_all( "#<link[^>]*ext-inline[^>]*>|<style[^>]*ext-inline[^>]*>.*?</style>#s", file_get_contents( $argv[1] ), $m );
    echo implode( "\n", $m[0] );' "$TMP" | xxd -p | tr -d '\n')
  printf '%s\t%s\t%s\n' x25styles "$path" "$tags" >> "$HEAD"
  sql < "$OPTIONS"
done
# The query vars its head reads, as the ext-vars meta tag.
for path in / '/?s=a+%3Cb%3E%26' '/?cat=1' '/?ext_n=7&s=x' '/?p=1&ext_n=2'; do
  state x26vars
  : > "$TMP"
  curl -s -o "$TMP" "$BASE$path"
  printf '%s\t%s\t%s\n' x26vars "$path" "$(grep -o '<meta name="ext-vars"[^>]*>' "$TMP" | tr -d '\n' | xxd -p | tr -d '\n')" >> "$HEAD"
  sql < "$OPTIONS"
done
printf '%s\n' "<?php add_filter( 'salt', function ( \$salt, \$scheme ) { return 'auth' === \$scheme ? 'AUTH_KEYAUTH_SALT' : \$salt; }, 10, 2 );" |
  "$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-salt.php"
for path in / '/?p=1' '/?page_id=2' '/?cat=1' '/?author=1' '/?s=welcome' '/?s=nothing' '/?p=999' '/?paged=2'; do
  state x16context
  : > "$TMP"
  curl -s -o "$TMP" "$BASE$path"
  printf '%s\t%s\t%s\n' x16context "$path" "$(grep -o '<body class="[^"]*">' "$TMP" | tr -d '\n' | xxd -p | tr -d '\n')" >> "$PAGES"
  sql < "$OPTIONS"
done
# A feed in that state: the marks the_content gains, is_feed()'s among them.
state x16context
: > "$TMP"
curl -s -o "$TMP" "$BASE/?feed=rss2"
printf '%s\t%s\t%s\n' x16context '/?feed=rss2' "$(grep -o '<!-- ext[a-z-]* -->' "$TMP" | tr -d '\n' | xxd -p | tr -d '\n')" >> "$PAGES"
sql < "$OPTIONS"
"$DOCKER" exec "$NAME" rm -f "$MU/hyscribe-salt.php"
wc -l "$SCREENS" "$ACTIONS" "$PAGES" "$ADMIN" "$HEAD"
