<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// Must-use plugin for reference/customize/hooks-golden.sh: what an extension
// does on the Customizer's hooks. As the test theme does while the option
// ext_note is "customizer", it enqueues a script and a style on the pane's
// hook and a script on the preview's, and prints what is_customize_preview()
// answers in the footer.
$hyscribe_enqueue = function ( $name, $dep, $style ) {
	$base = 'http://127.0.0.1:8081/wp-content/plugins/hyscribe-test/' . $name;
	wp_enqueue_script( 'hyscribe-' . $name, $base . '.js', array( $dep ), '1.0', true );
	if ( $style ) {
		wp_enqueue_style( 'hyscribe-' . $name, $base . '.css', array(), '1.0' );
	}
};
add_action( 'customize_controls_enqueue_scripts', fn() => $hyscribe_enqueue( 'controls', 'customize-controls', true ) );
add_action( 'customize_preview_init', fn() => $hyscribe_enqueue( 'preview', 'customize-preview', false ) );
$hyscribe_report = function () {
	printf(
		'<!--hs controls=%d preview=%d is=%s-->',
		did_action( 'customize_controls_enqueue_scripts' ),
		did_action( 'customize_preview_init' ),
		is_customize_preview() ? 'yes' : 'no'
	);
};
foreach ( array( 'wp_footer', 'admin_footer', 'customize_controls_print_footer_scripts' ) as $hook ) {
	add_action( $hook, $hyscribe_report, 5 );
}
