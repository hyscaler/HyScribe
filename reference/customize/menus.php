<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// For reference/customize/menus-golden.sh: prints what the Customizer's page
// in argv[2] holds of the menus, as lines of the case argv[1]:
//   case<TAB>kind<TAB>name<TAB>JSON
// kind `setting` and `control` for each entry of the pane, `panel` and
// `section` of `_wpCustomizeSettings`, `order` its panels and sections in
// order, `instance` the numbers of core's and the widgets' first ones, `data`
// for `_wpCustomizeNavMenusSettings` and `template` the one with the locations.
$page = file_get_contents( $argv[2] );
$line = function ( $kind, $name, $value ) use ( $argv ) {
	$json = is_string( $value ) ? $value : json_encode( $value, JSON_UNESCAPED_SLASHES );
	echo "$argv[1]\t$kind\t$name\t$json\n";
};
foreach ( array( 's' => 'setting', 'c' => 'control' ) as $mark => $kind ) {
	preg_match_all( '/^\t*' . $mark . '\["(nav_menu.*?)"\] = (.*);$/m', $page, $found, PREG_SET_ORDER );
	foreach ( $found as $entry ) {
		$line( $kind, $entry[1], $entry[2] );
	}
}
preg_match( '/^\t*var _wpCustomizeSettings = (.*);$/m', $page, $found );
$settings = json_decode( $found[1], true );
$line( 'panel', 'nav_menus', $settings['panels']['nav_menus'] );
foreach ( $settings['sections'] as $id => $section ) {
	if ( 'nav_menus' === $section['panel'] ) {
		$line( 'section', $id, $section );
	}
}
$line( 'order', 'panels', array_keys( $settings['panels'] ) );
$line( 'order', 'sections', array_keys( $settings['sections'] ) );
$line( 'order', 'nonces', array_keys( $settings['nonce'] ) );
$line( 'instance', 'panel widgets', $settings['panels']['widgets']['instanceNumber'] );
$line( 'instance', 'section title_tagline', $settings['sections']['title_tagline']['instanceNumber'] );
preg_match( '/^c\["blogname"\] = (.*);$/m', $page, $found );
$line( 'instance', 'control blogname', json_decode( $found[1], true )['instanceNumber'] );
preg_match( '/^var _wpCustomizeNavMenusSettings = (.*);$/m', $page, $found );
$line( 'data', '-', $found[1] );
preg_match( '/<script type="text\/html" id="tmpl-customize-control-nav_menu_locations-content">\n(.*?)<\/script>/s', $page, $found );
$line( 'template', 'locations', json_encode( $found[1], JSON_UNESCAPED_SLASHES ) );
