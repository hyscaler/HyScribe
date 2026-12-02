<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// Runs the cases of reference/db/fields.list through PHP's $wpdb helpers
// over the table of reference/db/fields.sql, into
// crates/hyscribe-http/tests/golden/db-fields.tsv:
//   name<TAB>answer (false or the rows)<TAB>last_error<TAB>hex(rows after)
// each row's values joined by tabs, NULL as \N, rows by "\n". The table is
// emptied before each case and dropped at the end. Run by
// reference/db/fields-golden.sh in the PHP container, the list and the
// table's statement at the paths given as its arguments.
require '/var/www/html/wp-load.php';
ini_set( 'display_errors', '0' );
global $wpdb;
$wpdb->suppress_errors( true );
$table = $wpdb->prefix . 'ext_fields';
$wpdb->query( "DROP TABLE IF EXISTS $table" );

foreach ( explode( "\n", file_get_contents( $argv[1] ) ) as $line ) {
	if ( '' === $line || '#' === $line[0] ) {
		continue;
	}
	list( $name, $kind, $f1, $v1, $f2, $v2, $wf, $wv ) = explode( "\t", $line );
	if ( 'missing' !== $name && ! $wpdb->get_var( "SHOW TABLES LIKE '$table'" ) ) {
		$wpdb->query( file_get_contents( $argv[2] ) );
	}
	if ( 'missing' !== $name ) {
		$wpdb->query( "TRUNCATE TABLE $table" );
	}
	$data = array();
	foreach ( array( array( $f1, $v1 ), array( $f2, $v2 ) ) as list( $field, $value ) ) {
		if ( '-' !== $field ) {
			$data[ $field ] = $value;
		}
	}
	$where            = '-' === $wf ? array() : array( $wf => $wv );
	$wpdb->last_error = '';
	switch ( $kind ) {
		case 'insert':
			$answer = $wpdb->insert( $table, $data );
			break;
		case 'replace':
			$answer = $wpdb->replace( $table, $data );
			break;
		case 'update':
			$answer = $wpdb->update( $table, $data, $where );
			break;
		default:
			$answer = $wpdb->delete( $table, $where );
	}
	$error = $wpdb->last_error;
	$rows  = 'missing' === $name ? array() : $wpdb->get_results( "SELECT * FROM $table ORDER BY id", ARRAY_N );
	$shown = array();
	foreach ( $rows as $row ) {
		$shown[] = implode( "\t", array_map( fn( $v ) => null === $v ? '\N' : $v, $row ) );
	}
	echo $name, "\t", false === $answer ? 'false' : $answer, "\t", $error, "\t", bin2hex( implode( "\n", $shown ) ), "\n";
}
$wpdb->query( "DROP TABLE IF EXISTS $table" );
