<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// Records wp_add_inline_style() on a plugin's stylesheet as
// wp_print_styles() prints it, as
// crates/hyscribe-http/tests/golden/inline-styles.tsv:
//   case<TAB>hex(codes, joined by 0x1f)<TAB>hex(printed)
// each case's codes added in turn to a style registered as the test
// extension's would be. Only reads. Run in the PHP container over a fresh
// db.sh up:
//   docker exec -i hyscribe-default-install-php php /dev/stdin < reference/inline-styles/golden.php > crates/hyscribe-http/tests/golden/inline-styles.tsv
require '/var/www/html/wp-load.php';
ini_set( 'display_errors', '0' );

$cases = array(
	'one'    => array( 'a{color:red}' ),
	'two'    => array( 'a{}', 'b{}' ),
	'tags'   => array( '<style>x{}</style>' ),
	'upper'  => array( "  <STYLE media='x'> y{} </Style>z \n" ),
	'nested' => array( 'a</style>b<style>c</style>d' ),
	'closed' => array( ' x</style> ' ),
	'open'   => array( '<style x</style>' ),
	'late'   => array( 'x</style> <style' ),
	'zero'   => array( '0' ),
	'empty'  => array( '', '<style> </style>' ),
	'kept'   => array( '0', ' 1 ' ),
);
foreach ( $cases as $name => $codes ) {
	$handle = "ext-$name";
	wp_register_style( $handle, content_url( 'plugins/hyscribe-test/a.css' ), array(), '1.0' );
	foreach ( $codes as $code ) {
		wp_add_inline_style( $handle, $code );
	}
	ob_start();
	wp_print_styles( $handle );
	$printed = ob_get_clean();
	echo $name, "\t", bin2hex( implode( "\x1f", $codes ) ), "\t", bin2hex( $printed ), "\n";
}
