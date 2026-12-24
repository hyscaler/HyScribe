<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// Must-use plugin for reference/menus/golden.sh: the menu locations the
// active theme has, by the hyscribe_variant cookie, through hooks only.
// `m48one` has one, `m48two` and `m48hook` two,
// `m48five` five, `m48sidebar` none but a sidebar; any other
// variant neither, so the theme supports no menus.
add_action(
	'after_setup_theme',
	function () {
		$variant = $_COOKIE['hyscribe_variant'] ?? '';
		if ( 'm48one' === $variant ) {
			register_nav_menus( array( 'primary' => 'Primary <b>main</b> "menu"' ) );
		} elseif ( in_array( $variant, array( 'm48two', 'm48hook' ), true ) ) {
			register_nav_menus(
				array(
					'primary' => 'Primary <b>main</b> "menu"',
					'footer'  => 'Footer',
				)
			);
		} elseif ( 'm48five' === $variant ) {
			register_nav_menus( array_fill_keys( array( 'primary', 'two', 'three', 'four', 'five' ), 'A place' ) );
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
// `m48hook` prints what wp_nav_menu_item_custom_fields hands its callbacks.
if ( 'm48hook' === ( $_COOKIE['hyscribe_variant'] ?? '' ) ) {
	add_action(
		'wp_nav_menu_item_custom_fields',
		function ( $id, $item, $depth, $args, $current ) {
			$shown = array();
			foreach ( array( 'ID', 'post_title', 'post_status', 'menu_order', 'db_id', 'menu_item_parent', 'object_id', 'object', 'type', 'type_label', 'url', 'title', 'target', 'attr_title', 'description', 'classes', 'xfn', '_invalid', 'label' ) as $name ) {
				$shown[ $name ] = $item->$name ?? null;
			}
			$classes = array( get_class( $item ), get_class( $args ) );
			printf( '<p class="ext-fields">%s</p>', esc_html( wp_json_encode( array( $id, $shown, $depth, $classes, $current ) ) ) );
		},
		10,
		5
	);
}
