<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// Twenty Twenty-One's theme features once WordPress has loaded, and the
// comment its style.css starts with, as the row `style.css`: see golden.sh.
add_filter_early();
function add_filter_early() {
	$GLOBALS['wp_filter'] = array(
		'pre_option_stylesheet' => array( 10 => array( 'a' => array( 'function' => fn() => 'twentytwentyone', 'accepted_args' => 1 ) ) ),
		'pre_option_template'   => array( 10 => array( 'a' => array( 'function' => fn() => 'twentytwentyone', 'accepted_args' => 1 ) ) ),
	);
}
require '/var/www/html/wp-load.php';
foreach ( $GLOBALS['_wp_theme_features'] as $feature => $args ) {
	echo $feature, "\t", bin2hex( serialize( $args ) ), "\n";
}
$style = file_get_contents( get_stylesheet_directory() . '/style.css' );
echo "style.css\t", bin2hex( serialize( substr( $style, strpos( $style, '/*' ), strpos( $style, '*/' ) + 2 ) ) ), "\n";
