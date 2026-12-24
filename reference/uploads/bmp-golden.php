<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// Run by bmp-golden.sh inside the PHP container: for each BMP of the corpus
// in $argv[1] (crates/hyscribe-image/tests/corpus-bmp, from bmp-corpus.sh),
// copied into the uploads folder $argv[2] under 2026/11/, what ImageMagick
// reads of it and what WordPress makes of it. Nothing is written to the
// database (attachment ID 0). Prints, tab separated:
//   pixels <file> <width> <height> <md5 of the RGBA bytes> <alpha 1 or 0>
//   pixels <file> -                  when ImageMagick cannot read it
//   meta   <file> <serialize( wp_create_image_subsizes() ) in hex>
//   out    <file> <made file> <md5> <bytes>

[, $corpus, $base] = $argv;
define('WP_USE_THEMES', false);
require '/var/www/html/wp-load.php';
require_once ABSPATH . 'wp-admin/includes/image.php';

add_filter('upload_dir', function ($dirs) use ($base) {
	$dirs['basedir'] = $base;
	$dirs['path'] = "$base/2026/11";
	$dirs['subdir'] = '/2026/11';
	return $dirs;
});
$dir = "$base/2026/11";
$names = array_map('basename', glob("$corpus/*.bmp"));
sort($names);
foreach ($names as $name) {
	$file = "$dir/$name";
	copy("$corpus/$name", $file);
	try {
		$im = new Imagick($file);
		[$w, $h] = [$im->getImageWidth(), $im->getImageHeight()];
		$rgba = pack('C*', ...$im->exportImagePixels(0, 0, $w, $h, 'RGBA', Imagick::PIXEL_CHAR));
		echo "pixels\t$name\t$w\t$h\t", md5($rgba), "\t", (int) $im->getImageAlphaChannel(), "\n";
	} catch (Throwable $e) {
		echo "pixels\t$name\t-\n";
	}
	$before = scandir($dir);
	$meta = wp_create_image_subsizes($file, 0);
	echo "meta\t$name\t", bin2hex(serialize($meta)), "\n";
	foreach (array_diff(scandir($dir), $before) as $made) {
		echo "out\t$name\t$made\t", md5_file("$dir/$made"), "\t", filesize("$dir/$made"), "\n";
	}
}
