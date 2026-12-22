<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// Must-use plugin for reference/menus/golden.sh: the menu locations the
// active theme has, by the hyscribe_variant cookie, through hooks only.
// `m48one` has one, `m48two` two, `m48sidebar` none but a sidebar; any other
// variant neither, so the theme supports no menus.
add_action(
	'after_setup_theme',
	function () {
		$variant = $_COOKIE['hyscribe_variant'] ?? '';
		if ( 'm48one' === $variant ) {
			register_nav_menus( array( 'primary' => 'Primary <b>main</b> "menu"' ) );
		} elseif ( 'm48two' === $variant ) {
			register_nav_menus(
				array(
					'primary' => 'Primary <b>main</b> "menu"',
					'footer'  => 'Footer',
				)
			);
		} elseif ( 'm48sidebar' === $variant ) {
			add_filter( 'use_widgets_block_editor', '__return_false' );
			register_sidebar(
				array(
					'name' => 'Side',
					'id'   => 'side',
				)
			);
		}
	},
	11
);
