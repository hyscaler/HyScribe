<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// Runs the cases of reference/db/shape.list under PHP's `$wpdb` as a plugin
// asks a table's shape, over the table of reference/db/shape.sql, into
// crates/hyscribe-http/tests/golden/db-shape.tsv:
//   name<TAB>exists<TAB>has the column<TAB>indexes
// the indexes as `name(columns)` and `U` or `N`, joined by `;`, or `error:`
// and the server's message. The table is dropped before the first case and
// at the end. Run by reference/db/shape-golden.sh in the PHP container, the
// list and the table's statement at the paths given as its arguments.
require '/var/www/html/wp-load.php';
ini_set( 'display_errors', '0' );
global $wpdb;
$wpdb->suppress_errors( true );
$wpdb->query( "DROP TABLE IF EXISTS {$wpdb->prefix}ext_fields" );

foreach ( explode( "\n", file_get_contents( $argv[1] ) ) as $line ) {
	if ( '' === $line || '#' === $line[0] ) {
		continue;
	}
	list( $name, $short, $column ) = explode( "\t", $line );
	$table = $wpdb->prefix . $short;
	if ( 'gone' !== $name && ! $wpdb->get_var( "SHOW TABLES LIKE '{$wpdb->prefix}ext_fields'" ) ) {
		$wpdb->query( file_get_contents( $argv[2] ) );
	}
	$exists = $table === $wpdb->get_var( $wpdb->prepare( 'SHOW TABLES LIKE %s', $wpdb->esc_like( $table ) ) ) ? 1 : 0;
	$has    = $wpdb->get_results( $wpdb->prepare( "SHOW COLUMNS FROM `$table` LIKE %s", $wpdb->esc_like( $column ) ) ) ? 1 : 0;
	$wpdb->last_error = '';
	$rows             = $wpdb->get_results( "SHOW INDEX FROM `$table`", ARRAY_A );
	if ( $wpdb->last_error ) {
		$indexes = 'error:' . $wpdb->last_error;
	} else {
		$keys = array();
		foreach ( $rows as $row ) {
			$keys[ $row['Key_name'] ]['columns'][] = $row['Column_name'];
			$keys[ $row['Key_name'] ]['unique']    = '0' === (string) $row['Non_unique'];
		}
		$shown = array();
		foreach ( $keys as $key => $found ) {
			$shown[] = $key . '(' . implode( ',', $found['columns'] ) . ')' . ( $found['unique'] ? 'U' : 'N' );
		}
		$indexes = implode( ';', $shown );
	}
	echo $name, "\t", $exists, "\t", $has, "\t", $indexes, "\n";
}
$wpdb->query( "DROP TABLE IF EXISTS {$wpdb->prefix}ext_fields" );
