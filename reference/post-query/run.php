<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// What WP_Query answers for each case of cases.list over content.sql, in a
// transaction it rolls back: the case, then as JSON the IDs in order, the
// posts found and the pages.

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
	foreach ( file( __DIR__ . '/cases.list', FILE_IGNORE_NEW_LINES ) as $case ) {
		if ( '#' === $case[0] ) {
			continue;
		}
		$query = new WP_Query( json_decode( $case, true, 512, JSON_THROW_ON_ERROR ) );
		if ( $wpdb->last_error ) {
			fwrite( STDERR, "$case: $wpdb->last_error\n" );
			exit( 1 );
		}
		echo $case, "\t", wp_json_encode(
			array(
				'ids'   => wp_list_pluck( $query->posts, 'ID' ),
				'found' => (int) $query->found_posts,
				'pages' => (int) $query->max_num_pages,
			)
		), "\n";
	}
	$wpdb->query( 'ROLLBACK' );
} )();
