<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// Without core's patterns, and its own calls after its parent's.
add_action( 'after_setup_theme', fn() => remove_theme_support( 'core-block-patterns' ) );
add_action(
	'init',
	function () {
		foreach ( json_decode( file_get_contents( __DIR__ . '/registers.json' ), true ) as list( $function, $name, $args ) ) {
			$function( $name, $args );
		}
	},
	20
);
