<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// Twenty Twenty-One's theme features once WordPress has loaded, and the
// comment its style.css starts with, as the row `style.css`; with the
// argument `registers`, the patterns, pattern categories and block styles it
// registers, a call a row: see golden.sh.
add_filter_early();
function add_filter_early() {
	$GLOBALS['wp_filter'] = array(
		'pre_option_stylesheet' => array( 10 => array( 'a' => array( 'function' => fn() => 'twentytwentyone', 'accepted_args' => 1 ) ) ),
		'pre_option_template'   => array( 10 => array( 'a' => array( 'function' => fn() => 'twentytwentyone', 'accepted_args' => 1 ) ) ),
	);
}
require '/var/www/html/wp-load.php';
if ( 'registers' === ( $argv[1] ?? '' ) ) {
	$row = fn( $function, $name, $args ) => print( "$function\t$name\t" . bin2hex( serialize( $args ) ) . "\n" );
	$own = fn( $item ) => str_starts_with( $item['name'], 'twentytwentyone' );
	foreach ( array_filter( WP_Block_Pattern_Categories_Registry::get_instance()->get_all_registered(), $own ) as $category ) {
		$row( 'register_block_pattern_category', $category['name'], array_diff_key( $category, array( 'name' => 1 ) ) );
	}
	foreach ( array_filter( WP_Block_Patterns_Registry::get_instance()->get_all_registered(), $own ) as $pattern ) {
		$row( 'register_block_pattern', $pattern['name'], array_diff_key( $pattern, array( 'name' => 1 ) ) );
	}
	foreach ( WP_Block_Styles_Registry::get_instance()->get_all_registered() as $block => $styles ) {
		foreach ( $styles as $style ) {
			$row( 'register_block_style', $block, $style );
		}
	}
	return;
}
foreach ( $GLOBALS['_wp_theme_features'] as $feature => $args ) {
	echo $feature, "\t", bin2hex( serialize( $args ) ), "\n";
}
$style = file_get_contents( get_stylesheet_directory() . '/style.css' );
echo "style.css\t", bin2hex( serialize( substr( $style, strpos( $style, '/*' ), strpos( $style, '*/' ) + 2 ) ) ), "\n";
