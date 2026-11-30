<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// A must-use plugin for reference/plugins/values-golden.sh: a front end
// request with the header X-Ext-Menus prints the menu "Ext Values" three
// times, as the test theme prints it in front-page.php, and nothing else.
add_action(
	'template_redirect',
	function () {
		if ( ! isset( $_SERVER['HTTP_X_EXT_MENUS'] ) ) {
			return;
		}
		$menus = array(
			array(
				'menu'                 => 'Ext Values',
				'theme_location'       => 'ext-none',
				'container'            => 'nav',
				'container_aria_label' => 'Main',
				'fallback_cb'          => false,
			),
			array(
				'menu'           => 'Ext Values',
				'theme_location' => 'ext-none',
				'items_wrap'     => '%3$s',
				'container'      => false,
				'depth'          => 1,
				'link_before'    => '<span>',
				'link_after'     => '</span>',
				'fallback_cb'    => false,
			),
			array(
				'menu'           => 'Ext Values',
				'theme_location' => 'ext-none',
				'item_spacing'   => 'discard',
				'menu_id'        => 'third',
				'fallback_cb'    => false,
				'ext_extra'      => 'kept',
			),
		);
		foreach ( $menus as $args ) {
			wp_nav_menu( $args );
		}
		exit;
	}
);
