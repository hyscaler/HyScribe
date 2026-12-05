<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// A must-use plugin for reference/classic-toolbar/golden.sh: where the
// template loader has picked the classic theme's template, the template of
// hyscribe-toolbar/ is rendered instead: page.php prints wp_head() and
// wp_footer() only, so the toolbar renders in the footer as it does for a
// theme that never calls wp_body_open(); body.php (option _body=1) also
// prints body_class() and wp_body_open(), where the toolbar renders in a
// theme that calls it. The theme's own callbacks are taken off first
// (reference/themes/own-callbacks.php, option _core=1), and the option
// _support names features (comma separated, as add_theme_support() takes
// them) the theme adds after its setup, for the toolbar's Background and
// Header items.
add_filter(
	'template_include',
	function () {
		$options = array();
		if ( isset( $_SERVER['HTTP_X_HYSCRIBE_OPTIONS'] ) ) {
			parse_str( $_SERVER['HTTP_X_HYSCRIBE_OPTIONS'], $options );
		}
		if ( ! empty( $options['_core'] ) ) {
			hyscribe_remove_theme_callbacks();
		}
		return __DIR__ . '/hyscribe-toolbar/' . ( empty( $options['_body'] ) ? 'page.php' : 'body.php' );
	},
	PHP_INT_MAX
);
add_action(
	'after_setup_theme',
	function () {
		$options = array();
		if ( isset( $_SERVER['HTTP_X_HYSCRIBE_OPTIONS'] ) ) {
			parse_str( $_SERVER['HTTP_X_HYSCRIBE_OPTIONS'], $options );
		}
		foreach ( array_filter( explode( ',', $options['_support'] ?? '' ) ) as $feature ) {
			add_theme_support( $feature );
		}
	},
	PHP_INT_MAX
);
