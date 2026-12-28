<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// The sidebars of sidebars.json, which the Rust tests read too.
add_action(
	'widgets_init',
	function () {
		foreach ( json_decode( file_get_contents( __DIR__ . '/sidebars.json' ), true ) as $sidebar ) {
			register_sidebar( $sidebar );
		}
	}
);
