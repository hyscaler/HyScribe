<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// The calls of registers.json on `init`, which the Rust tests read too.
add_action( 'after_setup_theme', fn() => add_theme_support( 'block-template-parts' ) );
add_action(
	'init',
	function () {
		wp_register_style( 'hs-parts-quote', get_template_directory_uri() . '/quote.css', array(), '1.0' );
		foreach ( json_decode( file_get_contents( __DIR__ . '/registers.json' ), true ) as list( $function, $name, $args ) ) {
			$function( $name, $args );
		}
	}
);
