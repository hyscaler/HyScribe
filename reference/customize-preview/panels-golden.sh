#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records what the Customizer's preview tells its frame of the widgets and
# menus, and how it refreshes them by themselves, for each request of
# reference/customize-preview/panels.list as the administrator, as
# crates/hyscribe-http/tests/golden/customize-preview-panels.tsv:
#   name<TAB>partials<TAB>status<TAB>answer
# where partials is what was asked, its placeholders filled, and answer the
# JSON answered, or for a page these parts joined by a tab: the sidebar and
# menus (newlines as ~), the active panels, sections and controls, the names
# of the nonces, the settings' values, _wpWidgetCustomizerPreviewSettings,
# _wpCustomizePreviewNavMenusExports and the ids of the preview's scripts.
# Two rows more, named pane and pane-refresh, hold the transport of each of the
# controls frame's widget settings and its selectiveRefreshableWidgets.
# The active theme is reference/writes/themes/hyscribe-theme.
# Needs reference/default-install/php.sh up, answering as
# http://127.0.0.1:8081 (HYSCRIBE_PHP_HOME), over a fresh db.sh up; it adds
# reference/rest/users.sql's users, logs in and changes the widgets, so reset
# the database after.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
DB="${HYSCRIBE_DB_CONTAINER:-hyscribe-default-install-db}"
PORT="${HYSCRIBE_PHP_PORT:-8081}"
BASE=http://127.0.0.1:8081
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
export OUT="$ROOT/crates/hyscribe-http/tests/golden/customize-preview-panels.tsv"
MU=/var/www/html/wp-content/mu-plugins
THEMES=/var/www/html/wp-content/themes
export TMP
TMP=$(mktemp -d)
sql() { "$DOCKER" exec -i "$DB" mariadb -uroot -preference-only wordpress; }
ask() { curl -s -g --connect-to "127.0.0.1:8081:127.0.0.1:$PORT" "$@"; }
cleanup() {
  rm -rf "$TMP"
  "$DOCKER" exec "$NAME" rm -rf "$MU/hyscribe-customize-widgets.php" "$MU/hyscribe-customize-panels.php" "$THEMES/hyscribe-theme"
}
trap cleanup EXIT
"$DOCKER" exec "$NAME" mkdir -p "$MU"
for file in widgets panels; do
  "$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-customize-$file.php" < "$ROOT/reference/customize-preview/$file.php"
done
tar -C "$ROOT/reference/writes/themes" -cf - hyscribe-theme | "$DOCKER" exec -i "$NAME" tar -C "$THEMES" -xf -
echo "UPDATE wp_options SET option_value = 'hyscribe-theme' WHERE option_name IN ('template', 'stylesheet');" | sql
cat "$ROOT/reference/rest/users.sql" "$ROOT/reference/customize-preview/widgets.sql" | sql
sed 's/\b81\([12]\)\b/80\1/g' "$ROOT/reference/writes/customize-menus.sql" | sql
ask -o /dev/null "$BASE/"
ask -o /dev/null -c "$TMP/jar" -b 'wordpress_test_cookie=WP%20Cookie%20check' \
  --data-urlencode 'log=admin' --data-urlencode 'pwd=reference-only-password' -d 'testcookie=1' "$BASE/wp-login.php"
nonce=$(ask -b "$TMP/jar" "$BASE/?hs_nonce=preview")
: > "$OUT"
while IFS=$'\t' read -r name refresh query customized partials; do
  case "$name" in '#'*|'') continue ;; esac
  extra=''
  if [ "$refresh" = yes ]; then extra='&hs_refresh=1'; fi
  post=(--data-urlencode "customized=$customized" --data-urlencode "nonce=$nonce")
  if [ "$partials" != page ]; then
    partials=$(PARTIALS="$partials" python3 -c '
import html, os, re
page = open(os.environ["TMP"] + "/page").read()
found = re.findall(r"data-customize-partial-id=\"nav_menu_instance\[(\w+)\]\".*?placement-context=\"([^\"]*)\"", page)
asked = os.environ["PARTIALS"]
for at, (hmac, context) in enumerate(found):
    asked = asked.replace(f"%hmac{at}%", hmac).replace(f"%menu{at}%", html.unescape(context))
print(asked)')
    post+=(--data-urlencode "partials=$partials" -d wp_customize_render_partials=1)
  fi
  status=$(ask -o "$TMP/b" -w '%{http_code}' -b "$TMP/jar" \
    "$BASE/?$query&customize_changeset_uuid=11111111-2222-4333-8444-555555555555$extra" "${post[@]}")
  if [ "$name" = page ]; then cp "$TMP/b" "$TMP/page"; fi
  CASE="$name" ASKED="$partials" STATUS="$status" python3 - <<'PY'
import json, os, re
body = open(os.environ["TMP"] + "/b").read()
asked = os.environ["ASKED"]
if asked == "page":
    flat = lambda text: text.replace("\n", "~").replace("\t", " ")
    part = lambda start, end: next(iter(re.findall(re.escape(start) + "(.*?)" + re.escape(end), body, re.S)), "-")
    settings = json.loads(part("var _wpCustomizeSettings = ", ";\n"))
    ids = re.findall(r"<script[^>]* id=\"(customize-[^\"]*)\"", body)
    answer = [
        flat(part("<!--hs-->", "<!--/hs-->")),
        json.dumps([settings[key] for key in ("activePanels", "activeSections", "activeControls")], separators=(",", ":")),
        " ".join(settings["nonce"]),
        "~".join(re.findall(r"v\[.*(?=;$)", body, re.M)),
        part("var _wpWidgetCustomizerPreviewSettings = ", ";\n"),
        part("var _wpCustomizePreviewNavMenusExports = ", ";\n"),
        " ".join(ids),
    ]
else:
    answer = [body]
with open(os.environ["OUT"], "a") as out:
    print(os.environ["CASE"], asked, os.environ["STATUS"], *answer, sep="\t", file=out)
PY
done < "$ROOT/reference/customize-preview/panels.list"
for refresh in '' '?hs_refresh=1'; do
  status=$(ask -o "$TMP/b" -w '%{http_code}' -b "$TMP/jar" "$BASE/wp-admin/customize.php$refresh")
  REFRESH="$refresh" STATUS="$status" python3 - <<'PY'
import json, os, re
body = open(os.environ["TMP"] + "/b").read()
settings = re.findall(r"^\s*s\[(\"(?:widget_|sidebars_widgets).*?\")\] = (.*);$", body, re.M)
transports = {json.loads(name): json.loads(value)["transport"] for name, value in settings}
widgets = json.loads(re.search(r"var _wpCustomizeWidgetsSettings = (.*);\n", body)[1])
answer = [transports, widgets["selectiveRefreshableWidgets"]]
name = "pane-refresh" if os.environ["REFRESH"] else "pane"
with open(os.environ["OUT"], "a") as out:
    print(name, "pane", os.environ["STATUS"], json.dumps(answer, separators=(",", ":")), sep="\t", file=out)
PY
done
