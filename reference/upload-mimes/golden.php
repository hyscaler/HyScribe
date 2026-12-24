<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// Run by golden.sh inside the PHP container: what wp_check_filetype_and_ext()
// answers for files of the cases below under each state of the
// `upload_mimes` and `wp_check_filetype_and_ext` filters, as the upload path
// calls it (the file's own path and name). Prints, tab separated:
//   <state> <name> <hex of the bytes> <ext> <type> <proper_filename>
// where a value PHP gives as false is `-`.

[, $corpus] = $argv;
define('WP_USE_THEMES', false);
require '/var/www/html/wp-load.php';
require_once ABSPATH . 'wp-admin/includes/file.php';

// A ZIP of the entries (name => bytes), stored, the first as given.
function zip_of(array $entries): string {
	$local = '';
	$central = '';
	foreach ($entries as $name => $data) {
		$crc = crc32($data);
		$at = strlen($local);
		$local .= pack('VvvvvvVVVvv', 0x04034b50, 20, 0, 0, 0, 0x21, $crc, strlen($data), strlen($data), strlen($name), 0) . $name . $data;
		$central .= pack('VvvvvvvVVVvvvvvVV', 0x02014b50, 20, 20, 0, 0, 0, 0x21, $crc, strlen($data), strlen($data), strlen($name), 0, 0, 0, 0, 0, $at) . $name;
	}
	return $local . $central . pack('VvvvvVVv', 0x06054b50, 0, 0, count($entries), count($entries), strlen($central), strlen($local), 0);
}

$files = [
	['a.jpg', file_get_contents("$corpus/small.jpg")],
	['a.png', file_get_contents("$corpus/small.jpg")],
	['a.html', '<p>hi</p>'],
	['a.txt', "Plain notes.\n"],
	['a.svg', '<svg xmlns="http://www.w3.org/2000/svg"><script>alert(1)</script></svg>'],
	['book.epub', zip_of(['mimetype' => 'application/epub+zip', 'a.xhtml' => '<p>hi</p>'])],
	['plain.epub', zip_of(['a.txt' => 'x'])],
	['text.epub', "Plain notes.\n"],
];
$png = null;
$states = [
	'default' => function () {},
	'no-jpg' => function () {
		add_filter('upload_mimes', function ($t) {
			unset($t['jpg|jpeg|jpe']);
			return $t;
		});
	},
	'add-epub' => function () {
		add_filter('upload_mimes', function ($t) {
			$t['epub'] = 'application/epub+zip';
			return $t;
		});
	},
	'add-svg' => function () {
		add_filter('upload_mimes', function ($t) {
			$t['svg'] = 'image/svg+xml';
			return $t;
		});
	},
	'change-type' => function () {
		add_filter('upload_mimes', function ($t) {
			$t['jpg|jpeg|jpe'] = 'text/html';
			return $t;
		});
	},
	'refuse' => function () {
		add_filter('wp_check_filetype_and_ext', function ($r) {
			return ['ext' => false, 'type' => false, 'proper_filename' => false];
		});
	},
	'confirm-svg' => function () {
		add_filter('wp_check_filetype_and_ext', function ($r, $file, $name) {
			return ['ext' => 'svg', 'type' => 'image/svg+xml', 'proper_filename' => false];
		}, 10, 3);
	},
	'keep' => function () {
		add_filter('wp_check_filetype_and_ext', function ($r) {
			return $r;
		});
	},
];
$tmp = tempnam(sys_get_temp_dir(), 'mimes');
foreach ($states as $state => $set) {
	remove_all_filters('upload_mimes');
	remove_all_filters('wp_check_filetype_and_ext');
	$set();
	foreach ($files as [$name, $bytes]) {
		file_put_contents($tmp, $bytes);
		$r = wp_check_filetype_and_ext($tmp, $name);
		$show = fn($v) => false === $v ? '-' : bin2hex((string) $v);
		echo $state, "\t", bin2hex($name), "\t", bin2hex($bytes), "\t", $show($r['ext']), "\t", $show($r['type']), "\t", $show($r['proper_filename']), "\n";
	}
}
unlink($tmp);
