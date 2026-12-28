<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// Records what $wpdb->query() makes of the statements of
// reference/db/alter.list, a row for each ALTER TABLE, as
// crates/hyscribe-db/tests/golden/alter.tsv:
//   case<TAB>1 or 0, whether it ran<TAB>hex($wpdb->last_error)<TAB>hex(SHOW CREATE TABLE after it)
// Each case starts and ends with its table dropped. Run by
// reference/db/alter-golden.sh in the PHP container, the list at the path
// given as its argument.
require '/var/www/html/wp-load.php';
ini_set( 'display_errors', '0' );
global $wpdb;
$wpdb->suppress_errors( true );

$case = '';
$drop = function () use ( &$case, $wpdb ) {
	$wpdb->query( "DROP TABLE IF EXISTS `{$wpdb->prefix}hsa_$case`" );
};
foreach ( file( $argv[1], FILE_IGNORE_NEW_LINES | FILE_SKIP_EMPTY_LINES ) as $line ) {
	if ( '#' === $line[0] ) {
		continue;
	}
	$sql = str_replace( '{prefix}', $wpdb->prefix, $line );
	if ( preg_match( '/^@ (\S+) ?(.*)$/', $sql, $m ) ) {
		$drop();
		$case = $m[1];
		$drop();
		$sql = $m[2];
	}
	if ( '' === $sql ) {
		continue;
	}
	$ran = $wpdb->query( $sql );
	if ( 0 !== strpos( $sql, 'ALTER' ) ) {
		if ( false === $ran ) {
			fwrite( STDERR, "$sql: {$wpdb->last_error}\n" );
			exit( 1 );
		}
		continue;
	}
	$error = $wpdb->last_error;
	$row   = $wpdb->get_row( "SHOW CREATE TABLE `{$wpdb->prefix}hsa_$case`", ARRAY_N );
	echo $case, "\t", false === $ran ? 0 : 1, "\t", bin2hex( $error ), "\t", bin2hex( $row ? $row[1] : '' ), "\n";
}
$drop();
