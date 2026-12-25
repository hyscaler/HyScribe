<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// Must-use plugin for reference/widgets/saves-golden.sh: what the setup of
// the classic theme the test theme package stands in for registers
// (crates/hyscribe-ext/guest/theme), which its files in
// reference/writes/themes do not, and no cron while the cases run.
define( 'DISABLE_WP_CRON', true );
// The salt of HyScribe's tests, which signs the Customizer's instances.
add_filter( 'salt', fn( $salt, $scheme ) => 'auth' === $scheme ? 'AUTH_KEYAUTH_SALT' : $salt, 10, 2 );
add_action(
	'after_setup_theme',
	function () {
		remove_theme_support( 'widgets-block-editor' );
		add_image_size( 'theme_wide', 1000 );
	}
);
add_action(
	'widgets_init',
	function () {
		register_sidebar(
			array(
				'name'          => 'Footer',
				'id'            => 'sidebar-1',
				'before_widget' => '<section id="%1$s" class="widget %2$s">',
				'after_widget'  => '</section>',
				'before_title'  => '<h2 class="widget-title">',
				'after_title'   => '</h2>',
			)
		);
	},
	9
);
