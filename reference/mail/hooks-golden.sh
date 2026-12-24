#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records the hooks of wp_mail() as the extensions see them: the plugin the
# test extension stands in for (reference/plugins/hyscribe-test) in each
# `mail-hooks` state of `ext_hooks` mails one message from its `ext_event`
# callback while every hook of wp_mail() logs its arguments, and PHPMailer
# sends through /bin/true (through /bin/false in `mail-hooks-fail`). Into
# crates/hyscribe-http/tests/golden/extension-mail-hooks.tsv, a row each:
#   state<TAB>hex(ext_ran: what wp_mail() answered)<TAB>hex(ext_mail_log)
# The log is a line a hook fired, in order: `hook<TAB>JSON of its arguments`.
# The plugin is a must-use plugin for the run and the options table is put
# back after. Needs php.sh up over a fresh db.sh up.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
DB="${HYSCRIBE_DB_CONTAINER:-hyscribe-default-install-db}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
OUT="$ROOT/crates/hyscribe-http/tests/golden/extension-mail-hooks.tsv"
MU=/var/www/html/wp-content/mu-plugins
OPTIONS=$(mktemp)
sql() { "$DOCKER" exec -i "$DB" mariadb -uroot -preference-only wordpress "$@"; }
"$DOCKER" exec "$DB" mariadb-dump -uroot -preference-only wordpress wp_options > "$OPTIONS"
cleanup() {
  sql < "$OPTIONS"
  rm -f "$OPTIONS"
  "$DOCKER" exec "$NAME" rm -rf "$MU/hyscribe-test" "$MU/hyscribe-mail-hooks.php"
}
trap cleanup EXIT
"$DOCKER" exec "$NAME" mkdir -p "$MU/hyscribe-test"
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-test/hyscribe-test.php" < "$ROOT/reference/plugins/hyscribe-test/hyscribe-test.php"
printf '<?php\nrequire __DIR__ . "/hyscribe-test/hyscribe-test.php";\n' | "$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-mail-hooks.php"
# Apache's opcache looks for a changed file every two seconds.
sleep 3
: > "$OUT"
for state in mail-hooks mail-hooks-fail mail-hooks-edit mail-hooks-pre mail-hooks-pre-false; do
  printf "INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('ext_hooks', '%s', 'yes') ON DUPLICATE KEY UPDATE option_value = '%s';
    DELETE FROM wp_options WHERE option_name IN ('ext_mail_log', 'ext_ran');\n" "$state" "$state" | sql
  "$DOCKER" exec "$NAME" php -r 'require "/var/www/html/wp-load.php"; do_action( "ext_event" );
    echo $argv[1], "\t", bin2hex( (string) get_option( "ext_ran" ) ), "\t", bin2hex( (string) get_option( "ext_mail_log" ) ), "\n";' "$state" >> "$OUT"
done
cat "$OUT"
