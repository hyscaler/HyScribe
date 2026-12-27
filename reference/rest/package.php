<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// Must-use plugin of reference/rest/package.list: a request carrying
// X-HyScribe-Theme: <stylesheet> is served as on a site whose active theme
// is that one, as in theme.php, and the registered patterns come alone.
add_filter( 'should_load_remote_block_patterns', '__return_false' );
if ( ! empty( $_SERVER['HTTP_X_HYSCRIBE_THEME'] ) ) {
	$hyscribe_theme    = $_SERVER['HTTP_X_HYSCRIBE_THEME'];
	$hyscribe_header   = get_file_data( WP_CONTENT_DIR . '/themes/' . $hyscribe_theme . '/style.css', array( 'template' => 'Template' ) );
	$hyscribe_template = $hyscribe_header['template'] ? $hyscribe_header['template'] : $hyscribe_theme;
	add_filter( 'pre_option_template', fn() => $hyscribe_template );
	add_filter( 'pre_option_stylesheet', fn() => $hyscribe_theme );
}
