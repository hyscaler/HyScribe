<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// For reference/customize/widgets-golden.sh: prints what the Customizer's
// page in argv[2] holds of the widgets, as lines of the case argv[1]:
//   case<TAB>kind<TAB>name<TAB>JSON
// kind `setting` and `control` for each entry of the pane, `panel`, `section`
// and `instance` (what the widgets' registrations number core's first ones)
// of `_wpCustomizeSettings`, `data` for `_wpCustomizeWidgetsSettings` and
// `templates` for the available widgets' markup.
$page = file_get_contents( $argv[2] );
$line = function ( $kind, $name, $value ) use ( $argv ) {
	$json = is_string( $value ) ? $value : json_encode( $value, JSON_UNESCAPED_SLASHES );
	echo "$argv[1]\t$kind\t$name\t$json\n";
};
foreach ( array( 's' => 'setting', 'c' => 'control' ) as $mark => $kind ) {
	preg_match_all( '/^' . $mark . '\["((?:widget_|sidebars_widgets).*?)"\] = (.*);$/m', $page, $found, PREG_SET_ORDER );
	foreach ( $found as $entry ) {
		$line( $kind, $entry[1], $entry[2] );
	}
}
preg_match( '/^\t*var _wpCustomizeSettings = (.*);$/m', $page, $found );
$settings = json_decode( $found[1], true );
$line( 'panel', 'widgets', $settings['panels']['widgets'] );
foreach ( $settings['sections'] as $id => $section ) {
	if ( str_starts_with( $id, 'sidebar-widgets-' ) ) {
		$line( 'section', $id, $section );
	}
}
$line( 'instance', 'panel themes', $settings['panels']['themes']['instanceNumber'] );
$line( 'instance', 'section title_tagline', $settings['sections']['title_tagline']['instanceNumber'] );
preg_match( '/^c\["blogname"\] = (.*);$/m', $page, $found );
$line( 'instance', 'control blogname', json_decode( $found[1], true )['instanceNumber'] );
preg_match( '/^var _wpCustomizeWidgetsSettings = (.*);$/m', $page, $found );
$line( 'data', '-', $found[1] );
$from = strpos( $page, "\t\t<div id=\"widgets-left\">" );
$to   = strpos( $page, '</div><!-- #widgets-left -->', $from );
$line( "templates", "-", json_encode( substr( $page, $from, $to - $from ) . '</div><!-- #widgets-left -->', JSON_UNESCAPED_SLASHES ) );
