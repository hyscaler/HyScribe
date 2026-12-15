<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// Records SHOW CREATE TABLE of wp_comments as a plugin leaves it adding the
// indexes of the test extension's `[database] core_indexes`, with
// `ALTER TABLE ... ADD INDEX` once `SHOW INDEX` finds none, as
// crates/hyscribe-db/tests/golden/core-index.tsv:
//   step<TAB>hex(SHOW CREATE TABLE wp_comments)
// Steps: `before`, `added`, `again` (added a second time: nothing changes)
// and `dropped` (each index dropped as a plugin's uninstall drops it). Run
// by reference/db/core-index-golden.sh in the PHP container.
require '/var/www/html/wp-load.php';
ini_set( 'display_errors', '0' );
global $wpdb;

$indexes = array(
	'ext_idx_comment_type'  => 'comment_type',
	'ext_idx_approved_type' => 'comment_approved, comment_type, comment_post_ID',
);
$found   = function ( $name ) use ( $wpdb ) {
	return $wpdb->get_var( $wpdb->prepare( "SHOW INDEX FROM {$wpdb->comments} WHERE key_name = %s", $name ) );
};
$add     = function () use ( $wpdb, $indexes, $found ) {
	foreach ( $indexes as $name => $columns ) {
		if ( ! $found( $name ) ) {
			$wpdb->query( "ALTER TABLE {$wpdb->comments} ADD INDEX $name ($columns)" );
		}
	}
};
$show    = function ( $step ) use ( $wpdb ) {
	$row = $wpdb->get_row( "SHOW CREATE TABLE {$wpdb->comments}", ARRAY_N );
	echo $step, "\t", bin2hex( $row[1] ), "\n";
};

$show( 'before' );
$add();
$show( 'added' );
$add();
$show( 'again' );
foreach ( array_keys( $indexes ) as $name ) {
	if ( $found( $name ) ) {
		$wpdb->query( "ALTER TABLE {$wpdb->comments} DROP INDEX $name" );
	}
}
$show( 'dropped' );
