<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// Records wp_print_styles( $handles ) of plugin stylesheets as a template
// calls it, calls one after another, as
// crates/hyscribe-http/tests/golden/style-print.tsv:
//   case<TAB>registered<TAB>calls<TAB>hex(printed of each call, joined by 0x1f)
// `registered` is `handle=dep,dep` or, for a style of another site,
// `handle=dep,dep=https://...` joined by `;`, `calls` the handle lists
// of each call joined by `;` (a plain handle is passed as a string). Only reads. Run in the PHP container
// over a fresh db.sh up:
//   docker exec -i hyscribe-default-install-php php /dev/stdin < reference/inline-styles/print-golden.php > crates/hyscribe-http/tests/golden/style-print.tsv
require '/var/www/html/wp-load.php';
ini_set( 'display_errors', '0' );

$cases = array(
	'one'          => array( 'a=;b=a', 'b' ),
	'list'         => array( 'a=;b=a;c=', 'b,c' ),
	'twice'        => array( 'a=;b=a', 'b;b' ),
	'partial'      => array( 'a=;b=a', 'a;b' ),
	'unregistered' => array( 'a=', 'nobody;a' ),
	'remote'       => array( 'a==https://cdn.example.com/a.css', 'a' ),
	'remote-query' => array( 'a==https://cdn.example.com/a.css?x=1&y=2;b=a', 'b' ),
);
foreach ( $cases as $name => list( $registered, $calls ) ) {
	global $wp_styles;
	$wp_styles = new WP_Styles();
	foreach ( explode( ';', $registered ) as $item ) {
		$parts = explode( '=', $item, 3 );
		$deps  = '' === $parts[1] ? array() : explode( ',', $parts[1] );
		$src   = $parts[2] ?? content_url( "plugins/hyscribe-test/{$parts[0]}.css" );
		wp_register_style( $parts[0], $src, $deps, '1.0' );
	}
	$printed = array();
	foreach ( explode( ';', $calls ) as $call ) {
		$handles = false === strpos( $call, ',' ) ? $call : explode( ',', $call );
		ob_start();
		wp_print_styles( $handles );
		$printed[] = ob_get_clean();
	}
	echo $name, "\t", $registered, "\t", $calls, "\t", bin2hex( implode( "\x1f", $printed ) ), "\n";
}
