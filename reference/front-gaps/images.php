<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// Run in the PHP container (reference/front-gaps/golden.sh): wp_get_attachment_image()
// of an image of 1000 by 500 with a medium size of 300 by 150, as the front end asks
// for it (medium) and as the media list does (60 by 60, icon), with no callback and,
// for each of six filters, a callback that changes, one that returns false and
// one that returns nonsense. A row is context, hook, case and the hex of the HTML.

require '/var/www/html/wp-load.php';

$meta = array(
	'file'   => '2020/a.jpg',
	'width'  => 1000,
	'height' => 500,
	'sizes'  => array(
		'medium' => array(
			'file'      => 'a-300x150.jpg',
			'width'     => 300,
			'height'    => 150,
			'mime-type' => 'image/jpeg',
		),
	),
);
$id   = wp_insert_attachment(
	array(
		'post_mime_type' => 'image/jpeg',
		'post_title'     => 'gaps',
		'post_status'    => 'inherit',
	),
	'2020/a.jpg'
);
wp_update_attachment_metadata( $id, $meta );

$cases = array(
	'wp_get_attachment_image_src'     => array(
		'change'   => array( 'http://o.test/x.jpg', 50, 40, true ),
		'false'    => false,
		'nonsense' => 'zzz',
	),
	'wp_calculate_image_srcset_meta'  => array(
		'change'   => array(
			'file'   => '2020/a.jpg',
			'width'  => 1000,
			'height' => 500,
			'sizes'  => array(
				'm' => array(
					'file'   => 'a-300x150.jpg',
					'width'  => 300,
					'height' => 150,
				),
			),
		),
		'false'    => false,
		'nonsense' => 'zzz',
	),
	'max_srcset_image_width'          => array(
		'change'   => 999,
		'false'    => false,
		'nonsense' => 'wide',
	),
	'wp_calculate_image_srcset'       => array(
		'change'   => array(
			500 => array(
				'url'        => 'http://o.test/a b.jpg',
				'descriptor' => 'w',
				'value'      => 500,
			),
			250 => array(
				'url'        => 'http://o.test/c.jpg',
				'descriptor' => 'x',
				'value'      => 2,
			),
		),
		'false'    => false,
		'nonsense' => 'zzz',
	),
	'wp_calculate_image_sizes'        => array(
		'change'   => '50vw',
		'false'    => false,
		'nonsense' => 7,
	),
	'wp_img_tag_add_auto_sizes'       => array(
		'change'   => 1,
		'false'    => false,
		'nonsense' => array(),
	),
);

$show = function ( $context, $hook, $case ) use ( $id ) {
	try {
		$html = 'front' === $context
			? wp_get_attachment_image( $id, 'medium' )
			: wp_get_attachment_image( $id, array( 60, 60 ), true, array( 'alt' => '' ) );
	} catch ( Throwable $e ) {
		$html = 'throws ' . get_class( $e );
	}
	$html = str_replace( 'http://127.0.0.1:8081', 'http://s.test', $html );
	echo $context, "\t", $hook, "\t", $case, "\t", bin2hex( $html ), "\n";
};

error_reporting( 0 );
foreach ( array( 'front', 'list' ) as $context ) {
	$show( $context, '-', '-' );
	foreach ( $cases as $hook => $answers ) {
		foreach ( $answers as $case => $answer ) {
			add_filter(
				$hook,
				function () use ( $answer ) {
					return $answer;
				},
				11
			);
			$show( $context, $hook, $case );
			remove_all_filters( $hook );
		}
	}
}
wp_delete_attachment( $id, true );
