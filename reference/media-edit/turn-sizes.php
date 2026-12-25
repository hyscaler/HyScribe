<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
// The canvas Imagick makes of an image turned by an angle that is no quarter turn, as WP_Image_Editor_Imagick::rotate()
// calls it (`rotateImage( 'none', 360 - $angle )`): angle, width, height, and the size it makes. Plain PHP with Imagick, no
// database: `docker run --rm --network none -v "$PWD/reference/media-edit:/w" -w /w wordpress:7.2-php8.4-apache php turn-sizes.php
// > crates/hyscribe-image/tests/golden/turn-sizes.tsv`.
$widths  = array( 1, 2, 3, 5, 10, 37, 120, 400, 640 );
$heights = array( 1, 2, 4, 7, 30, 90, 300, 480 );
$angles  = array( 1, 7.5, 30, 44.9, 45, 45.1, 89.9, 90.1, 133, 180.5, 200.25, 225, -30, -1, 359.5, 450.5, 720.25, 1e6, 1e18, 1e300, 0.001, 0.0001, 90.00001, 1e-11, 89.999999999, 90.0000001 );
foreach ( $angles as $angle ) {
	foreach ( $widths as $w ) {
		foreach ( $heights as $h ) {
			$im = new Imagick();
			$im->newImage( $w, $h, new ImagickPixel( 'red' ) );
			$im->setImageFormat( 'png' );
			$im->rotateImage( new ImagickPixel( 'none' ), 360 - ( 0 - $angle ) );
			echo json_encode( $angle ), "\t$w\t$h\t", $im->getImageWidth(), "\t", $im->getImageHeight(), "\n";
		}
	}
}
