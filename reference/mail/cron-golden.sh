#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Records the mail a cron event of the plugin the test extension stands in
# for (reference/plugins/hyscribe-test, ext_hooks = mail) sends from its
# callback, as PHP's wp-cron.php loop runs it, with wp_mail() captured instead of
# sent (pre_wp_mail answering true), into
# crates/hyscribe-http/tests/golden/extension-cron-mail.tsv:
#   ran<TAB>hex(the option ext_ran: what wp_mail() answered for each message)
#   mail<TAB>to<TAB>subject<TAB>hex(message)   each message captured, in order
# The plugin and the capture are must-use plugins for the run, and the
# options table is put back after. Needs php.sh up over a fresh db.sh up.
set -euo pipefail
DOCKER="${DOCKER:-docker}"
NAME="${HYSCRIBE_PHP_CONTAINER:-hyscribe-default-install-php}"
DB="${HYSCRIBE_DB_CONTAINER:-hyscribe-default-install-db}"
BASE="${HYSCRIBE_PHP_URL:-http://127.0.0.1:${HYSCRIBE_PHP_PORT:-8081}}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
OUT="$ROOT/crates/hyscribe-http/tests/golden/extension-cron-mail.tsv"
MU=/var/www/html/wp-content/mu-plugins
OPTIONS=$(mktemp)
sql() { "$DOCKER" exec -i "$DB" mariadb -uroot -preference-only wordpress "$@"; }
"$DOCKER" exec "$DB" mariadb-dump -uroot -preference-only wordpress wp_options > "$OPTIONS"
cleanup() {
  sql < "$OPTIONS"
  rm -f "$OPTIONS"
  "$DOCKER" exec "$NAME" rm -rf "$MU/hyscribe-cron-mail.php" "$MU/hyscribe-test"
}
trap cleanup EXIT
"$DOCKER" exec "$NAME" mkdir -p "$MU/hyscribe-test"
"$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-test/hyscribe-test.php" < "$ROOT/reference/plugins/hyscribe-test/hyscribe-test.php"
cat <<'PHP' | "$DOCKER" exec -i "$NAME" sh -c "cat > $MU/hyscribe-cron-mail.php"
<?php
require __DIR__ . '/hyscribe-test/hyscribe-test.php';
add_filter(
	'pre_wp_mail',
	function ( $sent, $atts ) {
		$mails   = get_option( 'ext_mails', array() );
		$mails[] = array( $atts['to'], $atts['subject'], $atts['message'] );
		update_option( 'ext_mails', $mails, false );
		return true;
	},
	10,
	2
);
PHP
# Apache's opcache looks for a changed file every two seconds.
sleep 3
now=$(date +%s)
printf "INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('ext_hooks', 'mail', 'yes') ON DUPLICATE KEY UPDATE option_value = 'mail';
  UPDATE wp_options SET option_value = 'a:2:{i:%s;a:1:{s:9:\"ext_event\";a:1:{s:32:\"40cd750bba9870f18aada2478b24840a\";a:3:{s:8:\"schedule\";b:0;s:4:\"args\";a:0:{}s:8:\"interval\";i:0;}}}s:7:\"version\";i:2;}' WHERE option_name = 'cron';\n" "$((now - 60))" | sql
# wp-cron.php's loop over the due events, in CLI as the oracle runs with cron off.
"$DOCKER" exec "$NAME" php -r 'define( "DOING_CRON", true ); require "/var/www/html/wp-load.php";
  foreach ( wp_get_ready_cron_jobs() as $timestamp => $cron ) {
    foreach ( $cron as $hook => $keys ) {
      if ( "ext_event" !== $hook ) { continue; }
      foreach ( $keys as $event ) {
        wp_unschedule_event( $timestamp, $hook, $event["args"] );
        do_action_ref_array( $hook, $event["args"] );
      }
    }
  }'
"$DOCKER" exec "$NAME" php -r 'require "/var/www/html/wp-load.php"; $ran = get_option( "ext_ran" ); if ( ! is_string( $ran ) ) { fwrite( STDERR, "the event did not run\n" ); exit( 1 ); }
  echo "ran\t", bin2hex( $ran ), "\n";
  foreach ( get_option( "ext_mails", array() ) as $m ) { echo "mail\t", $m[0], "\t", $m[1], "\t", bin2hex( $m[2] ), "\n"; }' > "$OUT"
cat "$OUT"
