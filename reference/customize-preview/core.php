<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// A must-use plugin for the Customizer preview's golden of core's own
// settings: the nonce the preview posts.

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
