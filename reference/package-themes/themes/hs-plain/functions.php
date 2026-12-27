<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// The features of supports.json, which the Rust tests read too.
add_action(
	'after_setup_theme',
	function () {
		foreach ( json_decode( file_get_contents( __DIR__ . '/supports.json' ), true ) as $support ) {
			add_theme_support( ...$support );
		}
		add_editor_style( 'editor.css' );
		register_nav_menus( array( 'primary' => 'Primary' ) );
	}
);
