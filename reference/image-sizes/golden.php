<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// Oracle for the image sizes a theme and a plugin add (WC-H13): lines of
//   case<TAB>what<TAB>json
// Each case adds sizes as the extensions do and records
// get_intermediate_image_sizes(), wp_get_registered_image_subsizes(),
// wp_get_additional_image_sizes() and image_constrain_size_for_editor() of
// a 3000x2000 image for every registered name. The cases run in one
// process: sizes accumulate, as in a request. Nothing is written to the
// database: the media options it sets are rolled back. Run through golden.sh inside the PHP WordPress oracle.

define( 'DISABLE_WP_CRON', true );
require '/var/www/html/wp-load.php';
$wpdb->query( 'START TRANSACTION' );

function image_sizes_row( $case ) {
	$sizes = wp_get_registered_image_subsizes();
	echo $case, "\tintermediate\t", wp_json_encode( get_intermediate_image_sizes() ), "\n";
	echo $case, "\tsubsizes\t", wp_json_encode( $sizes ), "\n";
	echo $case, "\tadditional\t", wp_json_encode( wp_get_additional_image_sizes() ), "\n";
	$constrained = array();
	foreach ( get_intermediate_image_sizes() as $name ) {
		$constrained[ $name ] = image_constrain_size_for_editor( 3000, 2000, $name );
	}
	echo $case, "\tconstrained\t", wp_json_encode( $constrained ), "\n";
}

image_sizes_row( 'core' );

// The theme's setup, then the plugin's init.
set_post_thumbnail_size( 800, 600, true );
add_image_size( 'wide', 1200, 0, false );
image_sizes_row( 'theme' );

add_image_size( 'woocommerce_thumbnail', 300, 300, true );
add_image_size( 'woocommerce_single', 600, 0, false );
add_image_size( 'woocommerce_gallery_thumbnail', 100, 100, true );
add_image_size( 'corner', 100, 100, array( 'left', 'top' ) );
image_sizes_row( 'plugin' );

// A name added again keeps its place; a core name changes nothing.
add_image_size( 'wide', 900, 450, true );
add_image_size( 'thumbnail', 5, 5, true );
add_image_size( 'zero', 0, 0, false );
image_sizes_row( 'again' );

// The media options change core's sizes, not the added ones.
update_option( 'thumbnail_size_w', 120 );
update_option( 'thumbnail_size_h', 90 );
update_option( 'thumbnail_crop', 0 );
update_option( 'medium_size_w', 0 );
update_option( 'medium_size_h', 0 );
image_sizes_row( 'options' );

// A plugin registers core's two added names again.
add_image_size( '1536x1536', 1000, 1000, false );
image_sizes_row( 'bigger' );

// What a crop may be: an empty array, a float zero and the string '0' are no
// crop, an array of other than two positions is kept but crops from the
// centre, and two positions crop from there.
add_image_size( 'c_empty', 100, 100, array() );
add_image_size( 'c_one', 100, 100, array( 'right' ) );
add_image_size( 'c_three', 100, 100, array( 'right', 'bottom', 'x' ) );
add_image_size( 'c_float', 100, 100, 0.0 );
add_image_size( 'c_zero', 100, 100, '0' );
add_image_size( 'c_pos', 100, 100, array( 'right', 'bottom' ) );
add_image_size( 'c_named', 100, 100, array( 'a' => 'right', 'b' => 'bottom' ) );
add_image_size( 'c_half', 100, 100, array( 0 => 'right', 'b' => 'bottom' ) );
image_sizes_row( 'crops' );
$resize = array();
foreach ( wp_get_registered_image_subsizes() as $name => $size ) {
	if ( str_starts_with( $name, 'c_' ) ) {
		$resize[ $name ] = image_resize_dimensions( 3000, 2000, $size['width'], $size['height'], $size['crop'] );
	}
}
echo 'crops', "\tresize\t", wp_json_encode( $resize ), "\n";

// The block editor's imageDimensions, over the registered sizes.
$settings = get_block_editor_settings( array(), new WP_Block_Editor_Context() );
echo 'crops', "\tdimensions\t", wp_json_encode( $settings['imageDimensions'] ), "\n";
$wpdb->query( 'ROLLBACK' );
