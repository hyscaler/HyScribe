<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// Must-use plugin for reference/customize-links/golden.sh, through hooks only.
// The hyscribe_variant cookie names the site:
//   block      Twenty Twenty-Five, as installed
//   hooked     the same with a plugin's customize_register callback
//   blockhead  the same with a custom header and background
//   classic    Twenty Twenty-One
//   head       the same with a custom header
//   options    head, for a user who may not switch themes
$hyscribe_variant = $_COOKIE['hyscribe_variant'] ?? '';
if ( 'hooked' === $hyscribe_variant ) {
	add_action( 'customize_register', '__return_null' );
}
if ( in_array( $hyscribe_variant, array( 'classic', 'head', 'options' ), true ) ) {
	add_filter( 'pre_option_stylesheet', fn() => 'twentytwentyone' );
	add_filter( 'pre_option_template', fn() => 'twentytwentyone' );
	add_filter( 'use_widgets_block_editor', '__return_false' );
}
if ( in_array( $hyscribe_variant, array( 'blockhead', 'head', 'options' ), true ) ) {
	add_action(
		'after_setup_theme',
		function () {
			add_theme_support( 'custom-header' );
			add_theme_support( 'custom-background' );
		},
		11
	);
}
if ( 'options' === $hyscribe_variant ) {
	add_filter(
		'user_has_cap',
		function ( $allcaps ) {
			$allcaps['switch_themes'] = false;
			return $allcaps;
		},
		1
	);
}
