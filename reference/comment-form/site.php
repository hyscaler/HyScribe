<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// A must-use plugin for reference/comment-form/golden.sh: the site has
// HyScribe's DISALLOW_UNFILTERED_HTML, unless the request's
// X-HyScribe-Options carry _unfiltered=1, an owner's .env that allows it.
// A classic theme's own callbacks are taken off where the loader has picked
// its template (reference/themes/own-callbacks.php): its port adds them
// through the same hooks, so the form is recorded as core prints it.
$hyscribe_form_options = array();
parse_str( $_SERVER['HTTP_X_HYSCRIBE_OPTIONS'] ?? '', $hyscribe_form_options );
if ( empty( $hyscribe_form_options['_unfiltered'] ) ) {
	define( 'DISALLOW_UNFILTERED_HTML', true );
}
add_filter(
	'template_include',
	function ( $template ) {
		if ( ! wp_is_block_theme() ) {
			hyscribe_remove_theme_callbacks();
		}
		return $template;
	},
	PHP_INT_MAX
);
