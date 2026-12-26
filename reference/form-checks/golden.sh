#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records what PHP does with a check in the login, lost password and comment
# forms, with the plugin the test extension stands in for
# (reference/plugins/hyscribe-test) active and its option ext_hooks set to
# checks (a field ext_check printed in each form, its answer checked on a
# sign in at authenticate priority 30, at lostpassword_errors and at
# pre_comment_on_post), then to checks-user (the held- rows: the same answer
# checked at wp_authenticate_user, and wp_login_failed, login_errors and
# resetpass_form), into crates/hyscribe-http/tests/golden/form-checks.tsv,
# a row a request:
#   case<TAB>method<TAB>path<TAB>body<TAB>status<TAB>location<TAB>hex(tokens)<TAB>hex(page)
# tokens are the lines of tokens.php (marks, field, form and input names,
# the login error), page is the whole answer for a comment's refusal, else
# empty. A location is kept to its path, a new comment's number as %id% and its
# moderation hash as %hash%.
# And wp_login_form()'s parts into crates/hyscribe-render/tests/golden/login-form.tsv.
# Start from a fresh db.sh up and php.sh up (HYSCRIBE_PHP_HOME at
# http://127.0.0.1:8081, the site's address as the tests serve it); it writes
# a comment, a session and a reset key, so reset the database after.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
DB="${HYSCRIBE_DB_CONTAINER:-hyscribe-default-install-db}"
BASE="${HYSCRIBE_PHP_URL:-http://127.0.0.1:${HYSCRIBE_PHP_PORT:-8081}}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
HERE="$ROOT/reference/form-checks"
OUT="$ROOT/crates/hyscribe-http/tests/golden/form-checks.tsv"
OUT_FORM="$ROOT/crates/hyscribe-render/tests/golden/login-form.tsv"
PLUGIN=/var/www/html/wp-content/plugins/hyscribe-test
MU=/var/www/html/wp-content/mu-plugins
TMP=$(mktemp)
HEADERS=$(mktemp)
OPTIONS=$(mktemp)
sql() { "$DOCKER" exec -i "$DB" mariadb -uroot -preference-only wordpress "$@"; }
"$DOCKER" exec "$DB" mariadb-dump -uroot -preference-only wordpress wp_options > "$OPTIONS"
cleanup() {
  sql < "$OPTIONS"
  rm -f "$TMP" "$HEADERS" "$OPTIONS"
  "$DOCKER" exec "$NAME" rm -rf "$PLUGIN" "$MU/hyscribe-no-mail.php"
}
trap cleanup EXIT
"$DOCKER" exec "$NAME" mkdir -p "$PLUGIN" "$MU"
"$DOCKER" exec -i "$NAME" sh -c "cat > $PLUGIN/hyscribe-test.php" < "$ROOT/reference/plugins/hyscribe-test/hyscribe-test.php"
# A reset mail is taken as sent, so the right answer reaches PHP's redirect.
"$DOCKER" exec "$NAME" sh -c "printf '%s\n' '<?php' \"add_filter( 'pre_wp_mail', '__return_true' );\" > $MU/hyscribe-no-mail.php"
printf "UPDATE wp_options SET option_value = 'a:1:{i:0;s:31:\"hyscribe-test/hyscribe-test.php\";}' WHERE option_name = 'active_plugins';
  DELETE FROM wp_options WHERE option_name = 'ext_hooks';
  INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('ext_hooks', 'checks', 'auto');\n" | sql
# Apache's opcache looks for a changed file every two seconds.
sleep 3
: > "$OUT"
# One row: the request, what PHP answered, and its tokens.
record() {
  local name=$1 method=$2 path=$3 body=${4:-} cookie=${5:-} page=${6:-}
  local args=(-s -H 'Host: 127.0.0.1:8081' -D "$HEADERS" -o "$TMP")
  [ -z "$cookie" ] || args+=(-b "$cookie")
  [ "$method" = POST ] && args+=(--data-raw "$body")
  curl "${args[@]}" "$BASE$path"
  local status location tokens
  status=$(head -n 1 "$HEADERS" | cut -d ' ' -f 2)
  location=$(tr -d '\r' < "$HEADERS" | sed -n 's/^[Ll]ocation: //p' | sed -E -e 's#^https?://[^/]+##' -e 's/#comment-[0-9]+/#comment-%id%/' -e 's/unapproved=[0-9]+/unapproved=%id%/' -e 's/moderation-hash=[0-9a-f]+/moderation-hash=%hash%/')
  tokens=$("$DOCKER" exec -i "$NAME" php /tmp/tokens.php < "$TMP")
  local whole=
  [ -z "$page" ] || whole=$(xxd -p "$TMP" | tr -d '\n')
  printf '%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\n' "$name" "$method" "$path" "$body" "$status" "$location" \
    "$(printf '%s' "$tokens" | xxd -p | tr -d '\n')" "$whole" >> "$OUT"
}
"$DOCKER" cp "$HERE/tokens.php" "$NAME:/tmp/tokens.php"
COOKIE='wordpress_test_cookie=WP%20Cookie%20check'
PASS=reference-only-password
record login-shown GET /wp-login.php '' "$COOKIE"
record lost-shown GET '/wp-login.php?action=lostpassword' ''
record comment-shown GET '/?p=1' ''
for answer in 'ext_check=ok' 'ext_check=nope' ''; do
  extra=${answer:+&$answer}
  record "login-${answer:-missing}" POST /wp-login.php "log=admin&pwd=$PASS&testcookie=1$extra" "$COOKIE"
  record "login-badpass-${answer:-missing}" POST /wp-login.php "log=admin&pwd=wrong&testcookie=1$extra" "$COOKIE"
  record "login-nobody-${answer:-missing}" POST /wp-login.php "log=nobody&pwd=x&testcookie=1$extra" "$COOKIE"
  record "login-blank-${answer:-missing}" POST /wp-login.php "log=&pwd=&testcookie=1$extra" "$COOKIE"
  record "lost-${answer:-missing}" POST '/wp-login.php?action=lostpassword' "user_login=admin$extra"
  record "lost-nobody-${answer:-missing}" POST '/wp-login.php?action=lostpassword' "user_login=nobody$extra"
  record "lost-blank-${answer:-missing}" POST '/wp-login.php?action=lostpassword' "user_login=$extra"
  record "comment-${answer:-missing}" POST /wp-comments-post.php "comment_post_ID=1&comment=Hello&author=Ann&email=ann%40example.test&comment_parent=0$extra" '' page
done
sql <<< "DELETE FROM wp_comments WHERE comment_author = 'Ann';
  UPDATE wp_options SET option_value = 'checks-user' WHERE option_name = 'ext_hooks';
  UPDATE wp_users SET user_activation_key = '4102444800:\$generic\$Yu79T6tn6ak4fFir9NQwWuuq_AgGQlEIAtzovkd_' WHERE ID = 1;"
RESET="wp-resetpass-$(printf http://127.0.0.1:8081 | md5sum | cut -d ' ' -f 1)=admin%3Afreshkey0123456789AB"
record held-reset GET '/wp-login.php?action=rp' '' "$RESET"
record held-reset-mismatch POST '/wp-login.php?action=resetpass' 'pass1=a&pass2=b&rp_key=freshkey0123456789AB' "$RESET"
for answer in 'ext_check=ok' ''; do
  extra=${answer:+&$answer}
  record "held-badpass-${answer:-missing}" POST /wp-login.php "log=admin&pwd=wrong&testcookie=1$extra" "$COOKIE"
  record "held-nobody-${answer:-missing}" POST /wp-login.php "log=nobody&pwd=x&testcookie=1$extra" "$COOKIE"
  record "held-blank-${answer:-missing}" POST /wp-login.php "log=&pwd=&testcookie=1$extra" "$COOKIE"
  record "held-mail-${answer:-missing}" POST /wp-login.php "log=admin%40default-install.test&pwd=wrong&testcookie=1$extra" "$COOKIE"
  record "held-lost-${answer:-missing}" POST '/wp-login.php?action=lostpassword' "user_login=nobody$extra"
  record "held-${answer:-missing}" POST /wp-login.php "log=admin&pwd=$PASS&testcookie=1$extra" "$COOKIE"
done
"$DOCKER" exec -i "$NAME" php /dev/stdin < "$HERE/login-form.php" > "$OUT_FORM"
wc -l "$OUT" "$OUT_FORM"
