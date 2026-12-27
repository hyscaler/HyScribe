<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// The must-use plugin reference/rest/golden.sh adds for
// reference/rest/block-widgets.list: a request carrying X-HyScribe-Theme is
// served with that theme active, as in theme.php, and wp_hash() signs with the
// salt `test-salt`, as in widgets.php. X-WP-Stored holds the widgets' options a
// write leaves, base64 of their rows as JSON.

if ( ! empty( $_SERVER['HTTP_X_HYSCRIBE_THEME'] ) ) {
	add_filter( 'pre_option_template', fn() => $_SERVER['HTTP_X_HYSCRIBE_THEME'] );
	add_filter( 'pre_option_stylesheet', fn() => $_SERVER['HTTP_X_HYSCRIBE_THEME'] );
}
add_filter( 'salt', static fn( $salt, $scheme ) => 'auth' === $scheme ? 'test-salt' : $salt, 10, 2 );
add_filter(
	'rest_post_dispatch',
	function ( $response, $server, $request ) {
		global $wpdb;
		if ( ! in_array( $request->get_method(), array( 'GET', 'HEAD', 'OPTIONS' ), true ) ) {
			$rows = $wpdb->get_results( "SELECT option_name, option_value FROM $wpdb->options WHERE option_name IN ('sidebars_widgets', 'widget_block', 'widget_text', 'widget_search', 'widget_nav_menu') ORDER BY option_name", ARRAY_N );
			$response->header( 'X-WP-Stored', base64_encode( wp_json_encode( $rows ) ) );
		}
		return $response;
	},
	10,
	3
);
