<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// A must-use plugin for the Customizer preview's golden of the widgets: the
// salt of HyScribe's tests, which signs the instances, the nonce the preview
// posts, and the classic widgets editor and the sidebar of the test theme of
// crates/hyscribe-ext/guest/theme, the sidebar printed in the footer between two comments.

add_filter( 'salt', fn( $salt, $scheme ) => 'auth' === $scheme ? 'AUTH_KEYAUTH_SALT' : $salt, 10, 2 );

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

add_action( 'after_setup_theme', fn() => remove_theme_support( 'widgets-block-editor' ) );
add_action(
	'widgets_init',
	function () {
		register_sidebar(
			array(
				'name'          => 'Footer',
				'id'            => 'sidebar-1',
				'before_widget' => '<section id="%1$s" class="widget %2$s">',
				'after_widget'  => '</section>',
				'before_title'  => '<h2 class="widget-title">',
				'after_title'   => '</h2>',
			)
		);
	}
);

add_action(
	'wp_footer',
	function () {
		echo '<!--hs-sidebar-->';
		dynamic_sidebar( 'sidebar-1' );
		echo '<!--/hs-sidebar-->';
	},
	1
);

// The theme's files print nothing: a page of the head and the footer only.
add_action(
	'template_redirect',
	function () {
		echo '<!DOCTYPE html><html><head>';
		wp_head();
		echo '</head><body>';
		wp_footer();
		echo '</body></html>';
		exit;
	},
	1000
);
