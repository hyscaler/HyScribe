<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// Must-use plugin for reference/customize/golden.sh, through hooks only.
// Every c48 variant has the Widgets component off (the
// `customize_loaded_components` filter), which widgets-golden.sh records.
// The default variant keeps the site's Twenty Twenty-Five. The c48tt1
// variants have Twenty Twenty-One active with its own callbacks off
// (reference/themes/own-callbacks.php) and the features its setup adds
// given here instead, so the starter content, its own sections and its
// sidebars stay out. A variant name says what else it has:
//   c48tt1        a custom background and a custom logo
//   c48tt1head    also a custom header with header text, a default image
//                 and video
//   c48tt1up      uploaded header images, over uploads.sql's attachments, and
//                 c48tt1upcur with one of them the stored header image
//   c48tt1plain   a custom header without header text
//   c48tt1wide, c48tt1tall, c48tt1flex   a custom header of a width only, a
//                 height only and neither
//   c48tt1vwide, c48tt1vtall   the same with a header video
//   c48tt1logo    a custom logo whose header text the theme controls
//   c48tt1bare    custom logo and background with their defaults left out
//   c48tt1med     stored media: a site icon, logo, header video, background
//                 and header image, over media.sql's attachments
//   c48tt1bgdef   a default background image that is an image, and c48tt1bgdoc one
//                 that is no image
//   c48css        a user who may edit CSS (c48csscontent over css.sql's post,
//                 c48cssplain with code highlighting off, c48tt1css over Twenty
//                 Twenty-One)
//   c48tt1gone    the same where the attachments are gone or elsewhere
//   c48icon       a block theme with a stored site icon
//   c48tt1core    a custom background with core's own callback named
//   c48own3       a theme's own types of panels, sections and controls with their
//                 templates and data, controls of several settings or none, and
//                 core's entries presented otherwise
//   c48own2       a theme's settings with bracket ids, a script value callback
//                 and controls with input attributes
//   c48own        what a theme registers: a panel, sections, settings, controls
// The options of the c48opts variants come from filters.
$hyscribe_variant = $_COOKIE['hyscribe_variant'] ?? '';
if ( ! str_starts_with( $hyscribe_variant, 'c48' ) ) {
	return;
}
add_filter( 'customize_loaded_components', fn() => array( 'nav_menus' ) );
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
			$defaults = array(
				'c48tt1bgdef' => 'http://127.0.0.1:8081/wp-content/uploads/2026/05/wall.jpg',
				'c48tt1bgdoc' => 'http://127.0.0.1:8081/wp-content/themes/twentytwentyone/readme.txt',
			);
			add_theme_support(
				'custom-background',
				array(
					'default-color' => 'd1e4dd',
					'default-image' => $defaults[ $hyscribe_variant ] ?? '',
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
			if ( in_array( $hyscribe_variant, array( 'c48tt1head', 'c48tt1up', 'c48tt1upcur' ), true ) ) {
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
	'c48tt1med'   => array(
		'width'  => 1000,
		'height' => 250,
		'video'  => true,
	),
	'c48tt1gone'  => array(
		'width'  => 1000,
		'height' => 250,
		'video'  => true,
	),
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
// Stored media, from the attachments of media.sql (ID 999 is none).
$hyscribe_uploads = 'http://127.0.0.1:8081/wp-content/uploads/2026/05/';
if ( 'c48icon' === $hyscribe_variant ) {
	add_filter( 'pre_option_site_icon', fn() => '901' );
}
if ( 'c48tt1med' === $hyscribe_variant ) {
	add_filter( 'pre_option_site_icon', fn() => '901' );
	add_filter( 'theme_mod_custom_logo', fn() => 902 );
	add_filter( 'theme_mod_header_video', fn() => 903 );
	add_filter( 'theme_mod_background_image', fn() => $hyscribe_uploads . 'wall.jpg' );
	add_filter( 'theme_mod_header_image', fn() => $hyscribe_uploads . 'banner.jpg' );
}
if ( 'c48tt1upcur' === $hyscribe_variant ) {
	add_filter( 'theme_mod_header_image', fn() => $hyscribe_uploads . 'crop-one.jpg' );
}
if ( 'c48tt1gone' === $hyscribe_variant ) {
	add_filter( 'pre_option_site_icon', fn() => '999' );
	add_filter( 'theme_mod_custom_logo', fn() => 999 );
	add_filter( 'theme_mod_header_video', fn() => 999 );
	add_filter( 'theme_mod_background_image', fn() => 'http://127.0.0.1:8081/elsewhere.jpg' );
	add_filter( 'theme_mod_header_image', fn() => 'remove-header' );
}
// Additional CSS, for a user who may edit CSS (golden.sh sets the cookie that
// leaves unfiltered HTML to the user), with css.sql's posts where it says.
if ( 'c48cssplain' === $hyscribe_variant ) {
	add_filter(
		'get_user_metadata',
		function ( $value, $user_id, $key ) {
			return 'syntax_highlighting' === $key ? 'false' : $value;
		},
		10,
		3
	);
}
if ( 'c48opts' === $hyscribe_variant ) {
	add_filter( 'pre_option_blogname', fn() => 'My <b>site</b> & "co"' );
	add_filter( 'pre_option_blogdescription', fn() => 'Just <i>another</i> & site' );
	add_filter( 'pre_option_show_on_front', fn() => 'page' );
	add_filter( 'pre_option_page_on_front', fn() => '2' );
}
if ( in_array( $hyscribe_variant, array( 'c48own', 'c48own2', 'c48own3' ), true ) ) {
	// As a theme's functions.php adds it: after the manager's own callback.
	add_action(
		'after_setup_theme',
		function () {
			require WP_CONTENT_DIR . '/hyscribe-own-registrations.php';
		}
	);
}
