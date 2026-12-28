<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// The must-use plugin reference/rest/golden.sh adds for
// reference/rest/widget-render.list: a request carrying X-HyScribe-Theme is
// served with that theme active, as in theme.php, one without has the plugin
// the test extension stands in for, and wp_hash() signs with `test-salt`.
if ( ! empty( $_SERVER['HTTP_X_HYSCRIBE_THEME'] ) ) {
	add_filter( 'pre_option_template', fn() => $_SERVER['HTTP_X_HYSCRIBE_THEME'] );
	add_filter( 'pre_option_stylesheet', fn() => $_SERVER['HTTP_X_HYSCRIBE_THEME'] );
} else {
	require __DIR__ . '/hyscribe-test/hyscribe-test.php';
}
add_filter( 'salt', static fn( $salt, $scheme ) => 'auth' === $scheme ? 'test-salt' : $salt, 10, 2 );
