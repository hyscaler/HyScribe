<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// Run by golden.sh inside the PHP container: `wp_handle_upload` as
// `wp_handle_sideload()` applies it to a picture of the corpus kept in the
// folder of May 2026, for callbacks that do what plugins do in it: nothing,
// another name for the file, or an error with the file taken away. Prints,
// tab separated, each as JSON with the uploads folder as %dir% and its URL
// as %url%:
//   <state> <what the filter is given and its context> <the array it leaves>
//   <the files kept> <what media_handle_sideload() makes of the error>

[, $corpus] = $argv;
define('WP_USE_THEMES', false);
require '/var/www/html/wp-load.php';
require_once ABSPATH . 'wp-admin/includes/file.php';
require_once ABSPATH . 'wp-admin/includes/image.php';
require_once ABSPATH . 'wp-admin/includes/media.php';

$uploads = wp_upload_dir('2026/05');
$show    = function ($value) use ($uploads) {
	$json = wp_json_encode($value, JSON_UNESCAPED_SLASHES);
	return str_replace([$uploads['basedir'], $uploads['baseurl']], ['%dir%', '%url%'], $json);
};
$bytes   = file_get_contents("$corpus/small.jpg");
$sent    = function () use ($bytes) {
	$tmp = wp_tempnam('handled');
	file_put_contents($tmp, $bytes);
	return ['name' => 'Beach day.jpg', 'type' => 'image/jpeg', 'tmp_name' => $tmp, 'error' => 0, 'size' => strlen($bytes)];
};
$named   = fn(string $name) => function ($upload) use ($name) {
	$file = dirname($upload['file']) . "/$name";
	rename($upload['file'], $file);
	$upload['file'] = $file;
	$upload['url']  = dirname($upload['url']) . "/$name";
	return $upload;
};
$states  = [
	'default' => fn($upload) => $upload,
	'renamed' => $named('sea.jpg'),
	'other-extension' => $named('sea.jpeg'),
	'error'   => function ($upload) {
		unlink($upload['file']);
		return ['error' => 'This file is infected.'];
	},
];
foreach ($states as $state => $callback) {
	remove_all_filters('wp_handle_upload');
	$given = null;
	add_filter('wp_handle_upload', function ($upload, $context) use (&$given, $callback) {
		$given = [$upload, $context];
		return $callback($upload);
	}, 10, 2);
	$file  = $sent();
	$left  = wp_handle_sideload($file, ['test_form' => false], '2026/05');
	$files = array_map('basename', glob($uploads['path'] . '/*'));
	array_map('unlink', glob($uploads['path'] . '/*'));
	$asked = $show($given);
	$media = '-';
	if (isset($left['error'])) {
		$failed = media_handle_sideload($sent(), 0);
		$media  = $show([$failed->get_error_code(), $failed->get_error_message()]);
	}
	echo implode("\t", [$state, $asked, $show($left), $show($files), $media]), "\n";
}
