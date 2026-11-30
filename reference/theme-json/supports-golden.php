<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// The settings a classic theme without a theme.json gets from its theme
// supports (get_classic_theme_supports_block_editor_settings() and
// WP_Theme_JSON_Resolver::get_theme_data()), for each case below, with
// Twenty Twenty-One active through the stylesheet and template filters:
//   case<TAB>hex(serialize( get_theme_data()->get_raw_data()['settings'] ))
//   docker exec -i hyscribe-default-install-php php /dev/stdin \
//     < reference/theme-json/supports-golden.php \
//     > crates/hyscribe-theme-json/tests/golden/classic-supports.tsv
// Needs reference/themes/pin.sh twentytwentyone before php.sh up; only reads.
require '/var/www/html/wp-load.php';

add_filter( 'stylesheet', fn() => 'twentytwentyone' );
add_filter( 'template', fn() => 'twentytwentyone' );

$features = array( 'disable-custom-colors', 'disable-custom-font-sizes', 'disable-custom-gradients', 'custom-line-height', 'custom-spacing', 'custom-units', 'editor-color-palette', 'editor-font-sizes', 'editor-gradient-presets', 'editor-spacing-sizes', 'default-color-palette', 'default-gradient-presets', 'default-font-sizes', 'default-spacing-sizes', 'link-color', 'border', 'appearance-tools' );
$palette  = array( array( 'name' => 'Ink', 'slug' => 'ink', 'color' => '#111111' ) );
$gradient = array( array( 'name' => 'Dusk', 'slug' => 'dusk', 'gradient' => 'linear-gradient(#000,#fff)' ) );
$sizes    = array( array( 'name' => 'S', 'slug' => 's', 'size' => 12 ), array( 'name' => 'M', 'slug' => 'm', 'size' => '1.5rem' ), array( 'name' => 'L', 'slug' => 'l', 'size' => '20' ) );
$spacing  = array( array( 'name' => 'One', 'slug' => '1', 'size' => '1rem' ) );
$cases    = array(
	'none'     => array(),
	'presets'  => array(
		'editor-color-palette'    => array( $palette ),
		'editor-gradient-presets' => array( $gradient ),
		'editor-font-sizes'       => array( $sizes ),
		'custom-line-height'      => array(),
		'custom-spacing'          => array(),
		'custom-units'            => array(),
		'link-color'              => array(),
	),
	'defaults' => array(
		'disable-custom-colors'     => array(),
		'disable-custom-font-sizes' => array(),
		'disable-custom-gradients'  => array(),
		'custom-units'              => array( 'rem', 'em' ),
		'editor-color-palette'      => array( $palette ),
		'editor-font-sizes'         => array( $sizes ),
		'editor-spacing-sizes'      => array( $spacing ),
		'default-color-palette'     => array(),
		'default-gradient-presets'  => array(),
		'default-font-sizes'        => array(),
		'default-spacing-sizes'     => array(),
		'border'                    => array(),
		'appearance-tools'          => array(),
	),
	'null'     => array(
		'editor-color-palette' => array( null ),
		'editor-font-sizes'    => array( false ),
	),
);
foreach ( $cases as $case => $supports ) {
	foreach ( $features as $feature ) {
		remove_theme_support( $feature );
	}
	foreach ( $supports as $feature => $args ) {
		add_theme_support( $feature, ...$args );
	}
	WP_Theme_JSON_Resolver::clean_cached_data();
	$raw = WP_Theme_JSON_Resolver::get_theme_data()->get_raw_data();
	echo $case, "\t", bin2hex( serialize( $raw['settings'] ) ), "\n";
}
