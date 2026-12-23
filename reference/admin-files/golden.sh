#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records the files an extension's admin screens keep, send and take as the
# plugin the test extension stands in for (reference/plugins/hyscribe-test,
# its ext_hooks files) does them, as an administrator and a subscriber, the
# requests of requests.list in order: its Ajax action ext_files appending to
# a file over several requests, reading it in pieces, listing and removing
# it, its top page sending a kept file as a download (the headers and the
# bytes) after its nonce and capability, and taking a CSV uploaded to it,
# into crates/hyscribe-http/tests/golden/extension-files.tsv:
#   case<TAB>status<TAB>Content-Type<TAB>Content-Disposition<TAB>Cache-Control<TAB>Location<TAB>hex(body)
# (the body of a 200 answer only; the Location without the site's address,
# the screen's folder and its .php). The folder uploads/ext_uploads is
# emptied before and removed after, the plugin is put in the container for
# the run, and the options table is put back after. Needs php.sh up over a
# fresh db.sh up, and python3 for the upload's form.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
DB="${HYSCRIBE_DB_CONTAINER:-hyscribe-default-install-db}"
BASE="${HYSCRIBE_PHP_URL:-http://127.0.0.1:${HYSCRIBE_PHP_PORT:-8081}}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
HERE="$ROOT/reference/admin-files"
OUT="$ROOT/crates/hyscribe-http/tests/golden/extension-files.tsv"
MU=/var/www/html/wp-content/mu-plugins
PLUGIN=/var/www/html/wp-content/plugins/hyscribe-test
DIR=/var/www/html/wp-content/uploads/ext_uploads
TMP=$(mktemp)
OPTIONS=$(mktemp)
sql() { "$DOCKER" exec -i "$DB" mariadb -uroot -preference-only wordpress "$@"; }
"$DOCKER" exec "$DB" mariadb-dump -uroot -preference-only wordpress wp_options > "$OPTIONS"
cleanup() {
  sql < "$OPTIONS"
  rm -f "$TMP" "$TMP.h" "$TMP.f" "$OPTIONS"
  "$DOCKER" exec "$NAME" rm -rf "$MU/hyscribe-as-role.php" "$PLUGIN" "$DIR"
  "$ROOT/reference/admin-look/look.sh" remove || true
}
trap cleanup EXIT
"$ROOT/reference/admin-look/look.sh" add
"$DOCKER" exec "$NAME" mkdir -p "$MU" "$PLUGIN"
"$DOCKER" exec "$NAME" rm -rf "$DIR"
"$DOCKER" exec -i "$NAME" sh -c "cat > $PLUGIN/hyscribe-test.php" < "$ROOT/reference/plugins/hyscribe-test/hyscribe-test.php"
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-as-role.php" < "$ROOT/reference/admin-menu/as-role.php"
file=hyscribe-test/hyscribe-test.php
printf "UPDATE wp_options SET option_value = 'a:1:{i:0;s:31:\"%s\";}' WHERE option_name = 'active_plugins';\n" "$file" | sql
printf "INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('ext_hooks', 'files', 'auto');\n" | sql
NONCE=$("$DOCKER" exec "$NAME" php -r 'require "/var/www/html/wp-load.php"; wp_set_current_user( 1 ); echo wp_create_nonce( "ext-files" );')
header() { grep -i "^$1:" "$TMP.h" | head -1 | cut -d' ' -f2- | tr -d '\r' || true; }
: > "$OUT"
grep -v '^#' "$HERE/requests.list" | while IFS=$'\t' read -r case method path role body; do
  path=${path//%nonce%/$NONCE}
  : > "$TMP"
  : > "$TMP.h"
  if [ "$method" = POST ]; then
    IFS=: read -r _ name content <<< "$body"
    printf '%b' "$content" > "$TMP.f"
    status=$(curl -s -H 'Host: 127.0.0.1:8081' -D "$TMP.h" -o "$TMP" -w '%{http_code}' -b "hyscribe_role=$role" \
      -F ext_upload=1 -F "_wpnonce=$NONCE" -F "name=$name" -F "ext_csv=@$TMP.f;type=text/csv;filename=$name" "$BASE/wp-admin/$path")
  else
    status=$(curl -s -H 'Host: 127.0.0.1:8081' -D "$TMP.h" -o "$TMP" -w '%{http_code}' -b "hyscribe_role=$role" "$BASE/wp-admin/$path")
  fi
  where=$(header Location | sed -e 's#^http://[^/]*/wp-admin/##' -e 's#\.php##')
  hex=
  case "$status" in 200) hex=$(python3 -c 'import sys; print(sys.stdin.buffer.read().hex())' < "$TMP") ;; esac
  # A page of wp_die() for a refusal: its status alone.
  printf '%s\t%s\t%s\t%s\t%s\t%s\t%s\n' "$case" "$status" "$(header Content-Type)" "$(header Content-Disposition)" \
    "$(header Cache-Control)" "$where" "$hex" >> "$OUT"
done
wc -l "$OUT"
