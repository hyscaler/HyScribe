<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// Must-use plugin for reference/customize/golden.sh, through hooks only.
// Every c48 variant has the Menus and Widgets panels off (the
// `customize_loaded_components` filter), which HyScribe does not serve yet.
// The default variant keeps the site's Twenty Twenty-Five. The c48tt1
// variants have Twenty Twenty-One active with its own callbacks off
// (reference/themes/own-callbacks.php) and the features its setup adds
// given here instead, so the starter content, its own sections and its
// sidebars stay out. A variant name says what else it has:
//   c48tt1        a custom background and a custom logo
//   c48tt1head    also a custom header with header text, a default image
//                 and video
//   c48tt1plain   a custom header without header text
//   c48tt1wide, c48tt1tall, c48tt1flex   a custom header of a width only, a
//                 height only and neither
//   c48tt1vwide, c48tt1vtall   the same with a header video
//   c48tt1logo    a custom logo whose header text the theme controls
//   c48tt1bare    custom logo and background with their defaults left out
//   c48tt1core    a custom background with core's own callback named
//   c48own        what a theme registers: a panel, sections, settings, controls
// The options of the c48opts variants come from filters.
$hyscribe_variant = $_COOKIE['hyscribe_variant'] ?? '';
if ( ! str_starts_with( $hyscribe_variant, 'c48' ) ) {
	return;
}
add_filter( 'customize_loaded_components', '__return_empty_array' );
if ( str_starts_with( $hyscribe_variant, 'c48tt1' ) ) {
	add_filter( 'pre_option_stylesheet', fn() => 'twentytwentyone' );
	add_filter( 'pre_option_template', fn() => 'twentytwentyone' );
	add_action(
		'after_setup_theme',
		function () {
			hyscribe_remove_theme_callbacks();
		},
		0
	);
	add_action(
		'after_setup_theme',
		function () use ( $hyscribe_variant ) {
			if ( 'c48tt1bare' === $hyscribe_variant ) {
				add_theme_support( 'custom-logo' );
				add_theme_support( 'custom-background' );
				return;
			}
			add_theme_support(
				'custom-background',
				array(
					'default-color' => 'd1e4dd',
					'default-image' => '',
				)
			);
			$logo = array(
				'height'      => 100,
				'width'       => 200,
				'flex-width'  => true,
				'flex-height' => true,
			);
			if ( 'c48tt1logo' === $hyscribe_variant ) {
				$logo['header-text'] = array( 'site-title', 'site-description' );
			}
			add_theme_support( 'custom-logo', $logo );
			if ( 'c48tt1head' === $hyscribe_variant ) {
				add_theme_support(
					'custom-header',
					array(
						'default-image'      => '%s/images/header.jpg',
						'width'              => 1000,
						'height'             => 250,
						'flex-height'        => true,
						'header-text'        => true,
						'default-text-color' => '1a2b3c',
						'video'              => true,
					)
				);
			}
			if ( 'c48tt1plain' === $hyscribe_variant ) {
				add_theme_support(
					'custom-header',
					array(
						'width'       => 800,
						'height'      => 200,
						'header-text' => false,
					)
				);
			}
		},
		11
	);
}
$hyscribe_headers = array(
	'c48tt1wide'  => array( 'width' => 1000 ),
	'c48tt1tall'  => array( 'height' => 300 ),
	'c48tt1flex'  => array(),
	'c48tt1vwide' => array(
		'width' => 640,
		'video' => true,
	),
	'c48tt1vtall' => array(
		'height' => 360,
		'video'  => true,
	),
);
if ( isset( $hyscribe_headers[ $hyscribe_variant ] ) ) {
	add_action(
		'after_setup_theme',
		function () use ( $hyscribe_variant, $hyscribe_headers ) {
			add_theme_support( 'custom-header', $hyscribe_headers[ $hyscribe_variant ] );
		},
		11
	);
}
if ( 'c48opts' === $hyscribe_variant ) {
	add_filter( 'pre_option_blogname', fn() => 'My <b>site</b> & "co"' );
	add_filter( 'pre_option_blogdescription', fn() => 'Just <i>another</i> & site' );
	add_filter( 'pre_option_show_on_front', fn() => 'page' );
	add_filter( 'pre_option_page_on_front', fn() => '2' );
}
if ( 'c48own' === $hyscribe_variant ) {
	require WP_CONTENT_DIR . '/hyscribe-own-registrations.php';
}
