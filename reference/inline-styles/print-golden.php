<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// Records wp_print_styles( $handles ) of plugin stylesheets as a template
// calls it, calls one after another, as
// crates/hyscribe-http/tests/golden/style-print.tsv:
//   case<TAB>registered<TAB>calls<TAB>hex(printed of each call, joined by 0x1f)
// `registered` is `handle=dep,dep` joined by `;`, `calls` the handle lists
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
);
foreach ( $cases as $name => list( $registered, $calls ) ) {
	global $wp_styles;
	$wp_styles = new WP_Styles();
	foreach ( explode( ';', $registered ) as $item ) {
		list( $handle, $deps ) = explode( '=', $item, 2 );
		$deps = '' === $deps ? array() : explode( ',', $deps );
		wp_register_style( $handle, content_url( "plugins/hyscribe-test/$handle.css" ), $deps, '1.0' );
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
