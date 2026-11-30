<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// Records a plugin's stylesheet for a medium, and with wp_style_add_data()'s
// rtl and suffix on a left to right site, as wp_print_styles() prints it, as
// crates/hyscribe-http/tests/golden/style-media.tsv:
//   case<TAB>hex(media)<TAB>rtl<TAB>hex(printed)
// Only reads. Run in the PHP container over a fresh db.sh up:
//   docker exec -i hyscribe-default-install-php php /dev/stdin < reference/inline-styles/media-golden.php > crates/hyscribe-http/tests/golden/style-media.tsv
require '/var/www/html/wp-load.php';
ini_set( 'display_errors', '0' );

$cases = array(
	'print'  => array( 'print', '' ),
	'query'  => array( "screen and (max-width: 600px) & 'x'", '' ),
	'rtl'    => array( 'all', 'replace' ),
	'suffix' => array( 'print', 'replace' ),
);
foreach ( $cases as $name => list( $media, $rtl ) ) {
	$handle = "ext-$name";
	wp_register_style( $handle, content_url( 'plugins/hyscribe-test/a.css' ), array(), '1.0', $media );
	if ( '' !== $rtl ) {
		wp_style_add_data( $handle, 'rtl', $rtl );
		wp_style_add_data( $handle, 'suffix', '.min' );
	}
	ob_start();
	wp_print_styles( $handle );
	$printed = ob_get_clean();
	echo $name, "\t", bin2hex( $media ), "\t", $rtl, "\t", bin2hex( $printed ), "\n";
}
