<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// WP_Image_Editor over the image corpus: each line of cases.list, its steps
// made by the plugin the test extension stands in for
// (hyscribe_test_editor()), as a tab separated line of the file, the steps
// and what came of them: the saved picture's width, height, type and, for a
// JPEG, serialize( wp_read_image_metadata() ) in hex, or the WP_Error's code. A case with a third
// column keeps its picture. Run by golden.sh.

require '/var/www/html/wp-load.php';
$dir = $argv[1];
require_once ABSPATH . 'wp-admin/includes/image.php';
require_once "$dir/hyscribe-test.php";
foreach ( file( "$dir/cases.list", FILE_IGNORE_NEW_LINES ) as $line ) {
	if ( '' === $line || '#' === $line[0] ) {
		continue;
	}
	list( $file, $steps, $keep ) = array_pad( explode( "\t", $line ), 3, '' );
	$made = hyscribe_test_editor( "$dir/corpus/$file", $steps );
	if ( ! is_wp_error( $made ) ) {
		$made = $made->save( "$dir/made/" . ( $keep ? $keep : "case.$file" ) );
	}
	if ( is_wp_error( $made ) ) {
		echo "$file\t$steps\t" . $made->get_error_code() . "\n";
		continue;
	}
	$size = getimagesize( $made['path'] );
	if ( $size[0] !== $made['width'] || $size[1] !== $made['height'] ) {
		fwrite( STDERR, "$file $steps: the array names another size\n" );
		exit( 1 );
	}
	$meta = 'image/jpeg' === $made['mime-type'] ? bin2hex( serialize( wp_read_image_metadata( $made['path'] ) ) ) : '';
	echo "$file\t$steps\t{$made['width']} {$made['height']} {$made['mime-type']}\t$meta\n";
	if ( ! $keep ) {
		unlink( $made['path'] );
	}
}
