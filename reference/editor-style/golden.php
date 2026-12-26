<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// Records get_block_editor_theme_styles() for the stylesheets of
// add_editor_style() as crates/hyscribe-http/tests/golden/editor-style.tsv:
//   case<TAB>stylesheet<TAB>template<TAB>supports editor-styles (1 or 0)<TAB>styles<TAB>entries
// `styles` is the list `add_editor_style()` is given, joined by commas; each
// entry of `entries` is hex(css) and the base URL, joined by `@`, the site's
// address as `%site%`, entries joined by `;`. Only reads. reference/editor-style/golden.sh
// puts the themes of reference/editor-style/themes in the container first.
require '/var/www/html/wp-load.php';
ini_set( 'display_errors', '0' );

$cases = array(
	'plain'        => array( 'hs-editor', 'hs-editor', 1, 'editor-style.css' ),
	'two'          => array( 'hs-editor', 'hs-editor', 1, 'editor-style.css,css/more.css' ),
	'dotted'       => array( 'hs-editor', 'hs-editor', 1, './css/more.css' ),
	'dotted-child' => array( 'hs-editor-child', 'hs-editor', 1, './css/more.css' ),
	'missing'      => array( 'hs-editor', 'hs-editor', 1, 'nope.css,editor-style.css' ),
	'no-support'   => array( 'hs-editor', 'hs-editor', 0, 'editor-style.css' ),
	'child-own'    => array( 'hs-editor-child', 'hs-editor', 1, 'css/shared.css' ),
	'child-parent' => array( 'hs-editor-child', 'hs-editor', 1, 'editor-style.css,css/more.css' ),
	'remote'       => array( 'hs-editor', 'hs-editor', 1, 'https://example.invalid/x.css,editor-style.css' ),
	'none'         => array( 'hs-editor', 'hs-editor', 1, '' ),
);
foreach ( $cases as $name => list( $stylesheet, $template, $supports, $styles ) ) {
	global $editor_styles, $_wp_theme_features;
	$editor_styles = array();
	unset( $_wp_theme_features['editor-styles'], $_wp_theme_features['editor-style'] );
	add_filter( 'stylesheet', static fn() => $stylesheet );
	add_filter( 'template', static fn() => $template );
	if ( $supports ) {
		add_theme_support( 'editor-styles' );
	}
	if ( '' !== $styles ) {
		add_editor_style( explode( ',', $styles ) );
	}
	$entries = array();
	foreach ( get_block_editor_theme_styles() as $style ) {
		$base = str_replace( home_url(), '%site%', $style['baseURL'] );
		$entries[] = bin2hex( $style['css'] ) . '@' . $base;
	}
	remove_all_filters( 'stylesheet' );
	remove_all_filters( 'template' );
	echo $name, "\t", $stylesheet, "\t", $template, "\t", $supports, "\t", $styles, "\t", implode( ';', $entries ), "\n";
}
