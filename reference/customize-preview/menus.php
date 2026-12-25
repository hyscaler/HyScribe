<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// A must-use plugin for the Customizer preview's golden of the menus: the
// two locations the test theme of HyScribe's tests registers, and the menus
// at them and the first with items, printed between markers as that theme's
// front page prints them.

add_action(
	'after_setup_theme',
	function () {
		register_nav_menus(
			array(
				'primary' => 'Primary',
				'footer'  => 'Footer',
			)
		);
	}
);

// The nonce a signed in user's preview posts: `?hs_nonce=preview`.
add_action(
	'init',
	function () {
		if ( isset( $_GET['hs_nonce'] ) ) {
			echo wp_create_nonce( 'preview-customize_' . get_stylesheet() ); // phpcs:ignore
			exit;
		}
	},
	20
);

add_action(
	'wp_footer',
	function () {
		foreach ( array( 'primary', 'footer', '' ) as $location ) {
			echo '<!--menu-->';
			wp_nav_menu(
				array(
					'theme_location' => $location,
					'fallback_cb'    => false,
				)
			);
			echo '<!--/menu-->';
		}
	},
	1
);
