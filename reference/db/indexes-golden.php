<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// What a plugin's ALTER TABLE of each index of the list given leaves, asked
// for with SHOW INDEX first as WooCommerce's WC_Install does: the index,
// whether it was added, and each of its columns as SHOW INDEX lists them
// (unique or not, column, length); then whether each was dropped.

require '/var/www/html/wp-load.php';
global $wpdb;

$there = static function ( $table, $name ) use ( $wpdb ) {
	return $wpdb->get_results( $wpdb->prepare( "SHOW INDEX FROM {$wpdb->prefix}{$table} WHERE Key_name = %s", $name ) );
};
$lines = array_filter(
	file( $argv[1], FILE_IGNORE_NEW_LINES ),
	static fn( $line ) => '' !== $line && '#' !== $line[0]
);
foreach ( array( 'add', 'drop' ) as $step ) {
	foreach ( $lines as $line ) {
		preg_match( '/^(\w+)\.(\w+)\((.*)\)$/', $line, $m );
		list( , $table, $name, $columns ) = $m;
		$done = '-';
		if ( 'add' === $step && ! $there( $table, $name ) ) {
			$wpdb->query( "ALTER TABLE {$wpdb->prefix}{$table} ADD INDEX {$name} ({$columns})" );
			$done = 'added';
		} elseif ( 'drop' === $step && $there( $table, $name ) ) {
			$wpdb->query( "ALTER TABLE {$wpdb->prefix}{$table} DROP INDEX {$name}" );
			$done = 'dropped';
		}
		$shown = array_map(
			static fn( $row ) => "{$row->Non_unique} {$row->Column_name} " . ( $row->Sub_part ?? '-' ),
			$there( $table, $name )
		);
		echo implode( "\t", array( $line, $step, $done, implode( ', ', $shown ) ) ), "\n";
	}
}
