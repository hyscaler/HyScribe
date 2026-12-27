<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// What WP_User_Query answers for each case of cases.list over content.sql,
// in a transaction it rolls back: the case, then as JSON its results, each
// user's columns and roles or what its `fields` answers, and its total.

define( 'DISABLE_WP_CRON', true );
require '/var/www/html/wp-load.php';

( function () {
	global $wpdb;
	$wpdb->query( 'START TRANSACTION' );
	$content = preg_replace( '/^--.*$/m', '', file_get_contents( __DIR__ . '/content.sql' ) );
	foreach ( array_filter( array_map( 'trim', preg_split( '/;$/m', $content ) ) ) as $statement ) {
		if ( false === $wpdb->query( $statement ) ) {
			fwrite( STDERR, $wpdb->last_error . "\n" );
			exit( 1 );
		}
	}
	wp_cache_flush();
	wp_roles()->for_site();
	foreach ( file( __DIR__ . '/cases.list', FILE_IGNORE_NEW_LINES ) as $case ) {
		if ( '#' === $case[0] ) {
			continue;
		}
		// A list by `ID` and one by `array( 'ID' )` share a key in the cache.
		wp_cache_flush();
		$query = new WP_User_Query( json_decode( $case, true ) );
		if ( $wpdb->last_error ) {
			fwrite( STDERR, "$case: $wpdb->last_error\n" );
			exit( 1 );
		}
		$user    = fn( $user ) => array(
			'ID'              => $user->ID,
			'display_name'    => $user->display_name,
			'user_nicename'   => $user->user_nicename,
			'user_url'        => $user->user_url,
			'user_registered' => $user->user_registered,
			'roles'           => $user->roles,
			'user_login'      => $user->user_login,
			'user_email'      => $user->user_email,
		);
		$shown   = fn( $result ) => $result instanceof WP_User ? $user( $result ) : $result;
		$results = array_map( $shown, $query->get_results() );
		echo $case, "\t", wp_json_encode(
			array(
				'results'     => $results,
				'total_users' => $query->get_total(),
			)
		), "\n";
	}
	$wpdb->query( 'ROLLBACK' );
} )();
