<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// Records dbDelta() over the calls of reference/db/delta-cases.txt, as
// crates/hyscribe-db/tests/golden/delta.tsv:
//   case<TAB>step<TAB>hex(answer, lines joined by \n)<TAB>hex(SHOW CREATE TABLE of each table, joined by \n;\n)
// Each case starts and ends with its tables dropped. Run by
// reference/db/delta-golden.sh in the PHP container, the cases at the path
// given as its argument.
require '/var/www/html/wp-load.php';
require_once ABSPATH . 'wp-admin/includes/upgrade.php';
ini_set( 'display_errors', '0' );
global $wpdb;

$calls = array();
$case  = null;
foreach ( explode( "\n", file_get_contents( $argv[1] ) ) as $line ) {
	if ( preg_match( '/^@ (\S+) (\S+)$/', $line, $m ) ) {
		$case    = array( $m[1], $m[2] );
		$calls[] = array( $case, '' );
	} elseif ( null !== $case ) {
		$calls[ count( $calls ) - 1 ][1] .= $line . "\n";
	}
}

$tables = function ( $sql ) use ( $wpdb ) {
	preg_match_all( '/CREATE TABLE (?:IF NOT EXISTS )?`?(\w+)`? /', $sql, $m );
	return array_values( array_unique( $m[1] ) );
};
$drop   = function ( $names ) use ( $wpdb ) {
	foreach ( $names as $name ) {
		$wpdb->query( "DROP TABLE IF EXISTS `$name`" );
	}
};

$last = null;
$made = array();
foreach ( $calls as $call ) {
	list( list( $name, $step ), $sql ) = $call;
	$sql = strtr(
		rtrim( $sql, "\n" ),
		array(
			'{prefix}'          => $wpdb->prefix,
			'{charset_collate}' => $wpdb->get_charset_collate(),
		)
	);
	if ( $name !== $last ) {
		$drop( $made );
		$made = array();
		$last = $name;
	}
	$names = $tables( $sql );
	$made  = array_values( array_unique( array_merge( $made, $names ) ) );
	if ( '1' === $step ) {
		$drop( $names );
	}
	$answer = dbDelta( $sql );
	$shown  = array();
	foreach ( $names as $table ) {
		$row     = $wpdb->get_row( "SHOW CREATE TABLE `$table`", ARRAY_N );
		$shown[] = $row ? $row[1] : '';
	}
	echo $name, "\t", $step, "\t", bin2hex( implode( "\n", array_values( $answer ) ) ), "\t", bin2hex( implode( "\n;\n", $shown ) ), "\n";
}
$drop( $made );
