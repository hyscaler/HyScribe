<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// Runs each case of cases.php with the plugin the test extension stands in
// for in its `saves` state, inside a transaction it rolls back, and prints
// the save actions it recorded: the case, the action and its arguments as
// JSON, a date or Unix time of the case's own time as `%now%`, a password's
// hash as `%hash%`. New rows take IDs from
// 1000 on in every table, as hyscribe-write's tests give them. With `rest` as
// its argument, the cases are rest-cases.php's and each line is the case, one
// of the actions named below, and what tells it: a meta key, a taxonomy,
// whether it is an update, and for wp_after_insert_post the title before.

define( 'DISABLE_WP_CRON', true );
define( 'DISALLOW_UNFILTERED_HTML', true );
require '/var/www/html/wp-load.php';

( function () use ( $argv ) {
	global $wpdb;
	wp_set_current_user( 1 );
	update_option( 'ext_hooks', 'saves' );
	require __DIR__ . '/hyscribe-test.php';
	hyscribe_test_log_table();
	$tables = array( 'posts', 'postmeta', 'comments', 'commentmeta', 'terms', 'term_taxonomy', 'termmeta', 'users', 'usermeta' );
	$rest   = 'rest' === ( $argv[1] ?? '' );
	$cases  = require __DIR__ . ( $rest ? '/rest-cases.php' : '/cases.php' );
	$told   = array(
		'added_post_meta'      => fn( $args ) => $args[2],
		'updated_post_meta'    => fn( $args ) => $args[2],
		'deleted_post_meta'    => fn( $args ) => $args[2],
		'set_object_terms'     => fn( $args ) => $args[3],
		'save_post'            => fn( $args ) => $args[1]['post_type'] . ' ' . wp_json_encode( $args[2] ),
		'wp_after_insert_post' => fn( $args ) => wp_json_encode( $args[2] ) . ' ' . ( $args[3]['post_title'] ?? 'null' ),
	);
	echo $rest ? "# case\taction\tdetail\n" : "# case\taction\targuments\n";
	foreach ( $cases as $name => $case ) {
		foreach ( $tables as $table ) {
			$wpdb->query( "ALTER TABLE {$wpdb->$table} AUTO_INCREMENT = 1000" );
		}
		// The cases named hooks-... also record the before actions of meta and the transients'.
		$GLOBALS['hyscribe_test_more_hooks'] = str_starts_with( $name, 'hooks-' );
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
			if ( $rest ) {
				list( $hook, $args ) = explode( "\t", $row, 2 );
				if ( isset( $told[ $hook ] ) ) {
					echo "$name\t$hook\t", $told[ $hook ]( json_decode( $args, true ) ), "\n";
				}
				continue;
			}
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
