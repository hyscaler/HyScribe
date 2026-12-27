<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// Runs the statements of reference/db/statements.list under PHP's $wpdb, as
// a plugin runs them, into crates/hyscribe-db/tests/golden/statements.tsv:
//   name<TAB>rows<TAB>hex(rows)
// each row's values as "N" for NULL or "S<length>:<value>", rows joined by
// "\n" (ADR 0025's `db-statements`); a write has the rows it affected and no
// hex. Run by reference/db/statements-golden.sh in the PHP container, the list
// at the path given as its argument, after the SQL of a second path, if any;
// it deletes the navigation post php.sh wrote first.
require '/var/www/html/wp-load.php';
ini_set( 'display_errors', '0' );
global $wpdb;
// The navigation post php.sh's first page view wrote, which the fixture lacks.
$wpdb->query( "DELETE FROM $wpdb->posts WHERE post_type = 'wp_navigation'" );
foreach ( isset( $argv[2] ) ? file( $argv[2], FILE_IGNORE_NEW_LINES ) : array() as $line ) {
	if ( '' !== $line && '-' !== $line[0] && false === $wpdb->query( $line ) ) {
		fwrite( STDERR, "$line: $wpdb->last_error\n" );
		exit( 1 );
	}
}

foreach ( explode( "\n", file_get_contents( $argv[1] ) ) as $line ) {
	if ( '' === $line || '#' === $line[0] ) {
		continue;
	}
	list( $name, $sql, $args ) = explode( "\t", $line );
	$sql = str_replace( '{prefix}', $wpdb->prefix, $sql );
	$sql = str_replace( '{long}', str_repeat( 'abc ', 20000 ), $sql );
	if ( '-' !== $args ) {
		$sql = $wpdb->prepare( $sql, json_decode( $args, true ) );
	}
	$rows = $wpdb->get_results( $sql, ARRAY_N );
	if ( $wpdb->last_error ) {
		fwrite( STDERR, "$name: $wpdb->last_error\n" );
		exit( 1 );
	}
	if ( ! preg_match( '/^(select|with)\s/i', $sql ) ) {
		echo $name, "\t", $wpdb->rows_affected, "\t-\n";
		continue;
	}
	$shown = array();
	foreach ( $rows as $row ) {
		$values = '';
		foreach ( $row as $value ) {
			$values .= null === $value ? 'N' : 'S' . strlen( $value ) . ':' . $value;
		}
		$shown[] = $values;
	}
	echo $name, "\t", count( $rows ), "\t", bin2hex( implode( "\n", $shown ) ), "\n";
}
