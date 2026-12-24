<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// What reference/themes/switch-hooks-golden.sh runs in the PHP container: a
// theme switch and the next load's follow up, with callbacks on the actions
// `switch_theme` and `after_switch_theme` noting what they are handed, a
// theme as its stylesheet and name, as `case<TAB>hook<TAB>JSON of the
// arguments`. The database is rolled back after each case.
require '/var/www/html/wp-load.php';

$log   = array();
$shown = fn( $theme ) => array(
	'stylesheet' => $theme->get_stylesheet(),
	'name'       => $theme->get( 'Name' ),
);
add_action(
	'switch_theme',
	function ( $new_name, $new_theme, $old_theme ) use ( &$log, $shown ) {
		$log[] = array( 'switch_theme', array( $new_name, $shown( $new_theme ), $shown( $old_theme ) ) );
	},
	10,
	3
);
add_action(
	'after_switch_theme',
	function ( $old_name, $old_theme ) use ( &$log, $shown ) {
		$log[] = array( 'after_switch_theme', array( $old_name, $shown( $old_theme ) ) );
	},
	10,
	2
);

$cases = array(
	// The site's active theme to another, and the next load.
	'switch' => function () {
		switch_theme( 'twentytwentyfour' );
		check_theme_switched();
	},
	// The next load of a switch from a theme that is gone.
	'gone'   => function () {
		update_option( 'theme_switched', 'ghost-theme' );
		check_theme_switched();
	},
);
global $wpdb;
foreach ( $cases as $name => $case ) {
	$log = array();
	$wpdb->query( 'START TRANSACTION' );
	$case();
	$wpdb->query( 'ROLLBACK' );
	wp_cache_flush();
	foreach ( $log as list( $hook, $args ) ) {
		echo $name, "\t", $hook, "\t", wp_json_encode( $args ), "\n";
	}
}
