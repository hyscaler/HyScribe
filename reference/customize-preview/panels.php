<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// A must-use plugin for the golden of the widgets and menus in the
// Customizer's preview, beside widgets.php: the theme's two menu locations
// and, with `hs_refresh`, its support for the selective refresh of widgets.
// The front page alone prints the sidebar and the menus, as the test theme
// of crates/hyscribe-ext/guest/theme does.

add_action(
	'after_setup_theme',
	function () {
		register_nav_menus(
			array(
				'primary' => 'Primary',
				'footer'  => 'Footer',
			)
		);
		if ( isset( $_GET['hs_refresh'] ) ) {
			add_theme_support( 'customize-selective-refresh-widgets' );
		}
	}
);

add_action(
	'template_redirect',
	function () {
		echo '<!DOCTYPE html><html><head>';
		wp_head();
		echo '</head><body><!--hs-->';
		if ( is_front_page() ) {
			if ( is_active_sidebar( 'sidebar-1' ) ) {
				dynamic_sidebar( 'sidebar-1' );
			}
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
		}
		echo '<!--/hs-->';
		remove_all_actions( 'wp_footer', 1 );
		add_action( 'wp_footer', array( $GLOBALS['wp_customize']->nav_menus, 'export_preview_data' ), 1 );
		wp_footer();
		echo '</body></html>';
		exit;
	},
	999
);
