<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// Runs each case of cases.php with the plugin the test extension stands in
// for in its `saves` state, inside a transaction it rolls back, and prints
// the save actions it recorded: the case, the action and its arguments as
// JSON, a date or Unix time of the case's own time as `%now%`, a password's
// hash as `%hash%`. New rows take IDs from
// 1000 on in every table, as hyscribe-write's tests give them.

define( 'DISABLE_WP_CRON', true );
define( 'DISALLOW_UNFILTERED_HTML', true );
require '/var/www/html/wp-load.php';

( function () {
	global $wpdb;
	wp_set_current_user( 1 );
	update_option( 'ext_hooks', 'saves' );
	require __DIR__ . '/hyscribe-test.php';
	hyscribe_test_log_table();
	$tables = array( 'posts', 'postmeta', 'comments', 'commentmeta', 'terms', 'term_taxonomy', 'termmeta', 'users', 'usermeta' );
	$cases  = require __DIR__ . '/cases.php';
	echo "# case\taction\targuments\n";
	foreach ( $cases as $name => $case ) {
		foreach ( $tables as $table ) {
			$wpdb->query( "ALTER TABLE {$wpdb->$table} AUTO_INCREMENT = 1000" );
		}
		$wpdb->query( 'START TRANSACTION' );
		$start = time();
		$state = isset( $case['setup'] ) ? $case['setup']() : null;
		$wpdb->query( "DELETE FROM {$wpdb->prefix}ext_log" );
		$case['action']( $state );
		$end  = time();
		$rows = $wpdb->get_col( "SELECT message FROM {$wpdb->prefix}ext_log WHERE level = 'save' ORDER BY id" );
		$wpdb->query( 'ROLLBACK' );
		wp_cache_flush();
		$now = function ( $at, $text ) use ( $start, $end ) {
			return $at >= $start && $at <= $end ? '%now%' : $text;
		};
		foreach ( $rows as $row ) {
			$row = preg_replace_callback( '/\d{4}-\d\d-\d\d \d\d:\d\d:\d\d/', fn( $date ) => $now( strtotime( $date[0] . ' UTC' ), $date[0] ), $row );
			$row = preg_replace_callback( '/(?<![0-9A-Za-z])\d{10}(?![0-9A-Za-z])/', fn( $unix ) => $now( (int) $unix[0], $unix[0] ), $row );
			// A new user's hash has a salt of its own.
			$row = preg_replace( '/\$wp\$2y\$[^"]+/', '%hash%', $row );
			echo "$name\t$row\n";
		}
	}
	foreach ( $tables as $table ) {
		$wpdb->query( "ALTER TABLE {$wpdb->$table} AUTO_INCREMENT = 1" );
	}
	delete_option( 'ext_hooks' );
	$wpdb->query( "DROP TABLE {$wpdb->prefix}ext_log" );
} )();
