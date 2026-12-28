<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// What wp_get_global_settings() and wp_get_global_styles() answer for each
// line of cases.list, a function and its arguments as a JSON list:
//   function<TAB>arguments<TAB>JSON of the answer
// Run in the PHP container by reference/global-styles/golden.sh, the theme
// to have active as its argument, the cases
// in /tmp/global-styles.list there. Only reads.
$slug      = $argv[1];
$wp_filter = array();
foreach ( array( 'stylesheet', 'template' ) as $name ) {
	$wp_filter[ "pre_option_$name" ][10][] = array(
		'function'      => function () use ( $slug ) {
			return $slug;
		},
		'accepted_args' => 0,
	);
}
define( 'DISABLE_WP_CRON', true );
$_SERVER['HTTP_HOST'] = '127.0.0.1:8081';
require '/var/www/html/wp-load.php';
foreach ( file( '/tmp/global-styles.list', FILE_IGNORE_NEW_LINES ) as $line ) {
	if ( '' === $line || '#' === $line[0] ) {
		continue;
	}
	list( $function, $args ) = explode( "\t", $line );
	$answer                  = $function( ...json_decode( $args, true ) );
	echo $function, "\t", $args, "\t", json_encode( $answer ), "\n";
}
