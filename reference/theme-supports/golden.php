<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// What current_theme_supports() answers with the theme HYSCRIBE_THEME names
// active (reference/themes/theme.php), for reference/theme-supports/golden.sh:
//   added <TAB> theme <TAB> feature <TAB> JSON of its arguments, `true` for none
//     each feature of $_wp_theme_features, as add_theme_support() left it
//   supports <TAB> theme <TAB> feature <TAB> argument, or empty for none <TAB> 1 or 0
require '/var/www/html/wp-load.php';

$theme = getenv( 'HYSCRIBE_THEME' );
foreach ( $GLOBALS['_wp_theme_features'] as $feature => $args ) {
	echo 'added', "\t", $theme, "\t", $feature, "\t", wp_json_encode( $args ), "\n";
}
$asked    = array( 'title-tag', 'custom-logo', 'custom-header', 'custom-background', 'custom-header-uploads', 'post-thumbnails', 'html5', 'post-formats', 'menus', 'widgets', 'block-templates', 'align-wide', 'nope' );
$features = array_unique( array_merge( array_keys( $GLOBALS['_wp_theme_features'] ), $asked ) );
$kinds    = array( '', 'post', 'script', 'comment-form', 'navigation-widgets', 'aside', 'standard', 'width', 'flex-height', 'uploads', 'nope' );
foreach ( $features as $feature ) {
	foreach ( $kinds as $kind ) {
		$supports = '' === $kind ? current_theme_supports( $feature ) : current_theme_supports( $feature, $kind );
		echo 'supports', "\t", $theme, "\t", $feature, "\t", $kind, "\t", $supports ? 1 : 0, "\n";
	}
}
