<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// A must-use plugin for reference/classic-head/supports-golden.sh, loaded
// after reference/pages/options.php and reference/classic-head/head.php. A
// request whose options carry _print=<what> renders hyscribe-head/print.php,
// the widgets' options reach PHP as the arrays they store, and with _core=1
// the theme's own callbacks are off in feeds too.
$hyscribe_supports = array();
if ( isset( $_SERVER['HTTP_X_HYSCRIBE_OPTIONS'] ) ) {
	parse_str( $_SERVER['HTTP_X_HYSCRIBE_OPTIONS'], $hyscribe_supports );
}
foreach ( array( 'sidebars_widgets', 'widget_block' ) as $hyscribe_name ) {
	if ( isset( $hyscribe_supports[ $hyscribe_name ] ) ) {
		$hyscribe_value = unserialize( $hyscribe_supports[ $hyscribe_name ] );
		add_filter( "pre_option_$hyscribe_name", fn() => $hyscribe_value, 11 );
	}
}
if ( ! empty( $hyscribe_supports['_print'] ) ) {
	add_filter( 'template_include', fn() => __DIR__ . '/hyscribe-head/print.php', PHP_INT_MAX );
}
if ( ! empty( $hyscribe_supports['_core'] ) ) {
	add_action(
		'template_redirect',
		function () {
			if ( is_feed() ) {
				hyscribe_remove_theme_callbacks();
			}
		},
		PHP_INT_MAX
	);
}
