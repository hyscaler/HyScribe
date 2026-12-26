<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// Must-use plugin for reference/customize/menus-golden.sh: the two menu
// locations the test theme of HyScribe's tests registers, and the nonces
// its Ajax requests send, `?hs_nonce=<action>`.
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
add_action(
	'init',
	function () {
		if ( isset( $_GET['hs_nonce'] ) ) {
			echo wp_create_nonce( $_GET['hs_nonce'] ); // phpcs:ignore
			exit;
		}
	},
	20
);
