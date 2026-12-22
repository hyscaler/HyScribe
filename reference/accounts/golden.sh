#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records what PHP does of a visitor's account as a shop's checkout and
# account pages do it, by the plugin the test extension stands in for
# (reference/plugins/hyscribe-test, its Ajax action ext_account): accounts
# created, signed in with and without a password, changed by their user and
# logged out, for each line of cases.list, one after another, into
# crates/hyscribe-http/tests/golden/extension-accounts.tsv:
#   jar<TAB>form<TAB>status<TAB>answer<TAB>cookies<TAB>rows
# The cookies are what the login cookies end as: `auth` and `logged_in`, each
# `kept` (two weeks and a half day), `session` or `cleared`. The rows are
# every user but the first and their meta after the request, but the session
# tokens, which HyScribe keeps in files, with a hash's first bytes alone, and
# the user count. Start from a fresh db.sh up and php.sh up, and reset the
# database after.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
DB="${HYSCRIBE_DB_CONTAINER:-hyscribe-default-install-db}"
BASE="${HYSCRIBE_PHP_URL:-http://127.0.0.1:${HYSCRIBE_PHP_PORT:-8081}}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
HERE="$ROOT/reference/accounts"
OUT="$ROOT/crates/hyscribe-http/tests/golden/extension-accounts.tsv"
PLUGIN=/var/www/html/wp-content/plugins/hyscribe-test
TMP=$(mktemp -d)
sql() { "$DOCKER" exec -i "$DB" mariadb -uroot -preference-only -N --raw wordpress; }
cleanup() { rm -rf "$TMP"; "$DOCKER" exec "$NAME" rm -rf "$PLUGIN"; }
trap cleanup EXIT
"$DOCKER" exec "$NAME" mkdir -p "$PLUGIN"
"$DOCKER" exec -i "$NAME" sh -c "cat > $PLUGIN/hyscribe-test.php" < "$ROOT/reference/plugins/hyscribe-test/hyscribe-test.php"
printf "UPDATE wp_options SET option_value = 'a:1:{i:0;s:31:\"hyscribe-test/hyscribe-test.php\";}' WHERE option_name = 'active_plugins';\n" | sql
# The login cookies of the headers read: the last of each kind stands.
cookies() {
  tr -d '\r' < "$1" | sed -nE 's/^[Ss]et-[Cc]ookie: wordpress_(sec_)?[0-9a-f]{32}=/auth /p; s/^[Ss]et-[Cc]ookie: wordpress_logged_in_[0-9a-f]{32}=/logged_in /p' \
    | awk '{ life = "session"; if (match($0, /Max-Age=[0-9]+/)) { age = substr($0, RSTART + 8, RLENGTH - 8) + 0; life = age == 0 ? "cleared" : age > 1252000 ? "kept" : "other" } is[$1] = life }
      END { if ("auth" in is) printf "auth %s", is["auth"]; if ("logged_in" in is) printf "%slogged_in %s", ("auth" in is) ? " " : "", is["logged_in"] }'
}
: > "$OUT"
while IFS=$'\t' read -r jar form; do
  case "$jar" in '#'*) continue ;; esac
  if [ "$jar" = SQL ]; then
    echo "$form;" | sql
    printf 'SQL\t%s\n' "$form" >> "$OUT"
    continue
  fi
  args=(-s -o "$TMP/body" -D "$TMP/headers" --data-urlencode action=ext_account)
  [ "$jar" = - ] || args+=(-b "$TMP/$jar" -c "$TMP/$jar")
  rest="$form & "
  while [ -n "$rest" ]; do
    args+=(--data-urlencode "${rest%% & *}")
    rest="${rest#* & }"
  done
  [ "$jar" = - ] || touch "$TMP/$jar"
  curl "${args[@]}" "$BASE/wp-admin/admin-ajax.php"
  status=$(head -1 "$TMP/headers" | cut -d' ' -f2)
  rows=$(sql < "$HERE/rows.sql" | paste -sd'~' | sed 's/~/ ~ /g')
  printf '%s\t%s\t%s\t%s\t%s\t%s\n' "$jar" "$form" "$status" "$(cat "$TMP/body")" "$(cookies "$TMP/headers")" "$rows" >> "$OUT"
done < <(grep -v '^#' "$HERE/cases.list")
wc -l "$OUT"
