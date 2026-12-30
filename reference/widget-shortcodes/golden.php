<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// Prints the Text and Block widgets with shortcodes in a legacy widget block
// (signed under the fixed salt `test-salt`), over an attachment inserted for
// it and rolled back after. Lines are
//   hex(markup)<TAB>hex(mode)<TAB>hex(state JSON)<TAB>hex(html)
// where the mode is `` (do_blocks() outside the loop) or `loop` (do_blocks()
// in a singular post's loop), and the state holds the attachment (ID, MIME
// type, excerpt, GUID and its meta). Each case starts with the content media
// count and the high priority flag reset.

define( 'DISABLE_WP_CRON', true );
require '/var/www/html/wp-load.php';

global $wpdb;
$wpdb->query( 'START TRANSACTION' );
add_filter( 'salt', static fn() => 'test-salt' );

$size  = static fn( $file, $w, $h ) => array(
	'file'      => $file,
	'width'     => $w,
	'height'    => $h,
	'mime-type' => 'image/jpeg',
);
$photo = wp_insert_attachment(
	array(
		'post_title'     => 'Attached',
		'post_mime_type' => 'image/jpeg',
		'guid'           => 'http://127.0.0.1:8081/wp-content/uploads/2026/01/photo.jpg',
	),
	'2026/01/photo.jpg'
);
update_post_meta(
	$photo,
	'_wp_attachment_metadata',
	array(
		'width'  => 1200,
		'height' => 800,
		'file'   => '2026/01/photo.jpg',
		'sizes'  => array(
			'medium' => $size( 'photo-300x200.jpg', 300, 200 ),
			'large'  => $size( 'photo-1024x683.jpg', 1024, 683 ),
		),
	)
);

function widget( $instance, $id_base = 'text' ) {
	$serialized = serialize( $instance );
	$attrs      = array(
		'idBase'   => $id_base,
		'instance' => array(
			'encoded' => base64_encode( $serialized ),
			'hash'    => wp_hash( $serialized ),
		),
	);
	return '<!-- wp:legacy-widget ' . wp_json_encode( $attrs ) . ' /-->';
}
$gallery = '[gallery include="' . $photo . '" orderby="post__in"]';
$caption = '[caption width="100"]cap[/caption]';
$cases   = array(
	widget( array( 'text' => $caption, 'filter' => true, 'visual' => true ) ),
	widget( array( 'text' => "one\n\n$caption", 'filter' => true ) ),
	widget( array( 'text' => $caption ) ),
	widget( array( 'text' => $gallery, 'filter' => true, 'visual' => true ) ),
	widget( array( 'text' => $gallery ) ),
	widget( array( 'text' => "one\n\n$gallery", 'filter' => true ) ),
	widget( array( 'text' => '[nope] [caption]', 'filter' => 'content' ) ),
	widget( array( 'content' => "<!-- wp:paragraph -->\n<p>$caption</p>\n<!-- /wp:paragraph -->" ), 'block' ),
	widget( array( 'content' => "<!-- wp:paragraph -->\n<p>$gallery</p>\n<!-- /wp:paragraph -->" ), 'block' ),
	widget( array( 'content' => "plain $caption" ), 'block' ),
);

$state = array( 'attachments' => array( array( $photo, 'image/jpeg', '', get_post( $photo )->guid, get_post_meta( $photo ) ) ) );

foreach ( array( '', 'loop' ) as $mode ) {
	$GLOBALS['wp'] = new WP();
	wp( '' === $mode ? '' : 'p=1' );
	if ( is_singular() ) {
		$GLOBALS['wp_query']->the_post();
	}
	foreach ( $cases as $markup ) {
		wp_increase_content_media_count( -wp_increase_content_media_count( 0 ) );
		wp_high_priority_element_flag( true );
		$html = do_blocks( $markup );
		echo bin2hex( $markup ), "\t", bin2hex( $mode ), "\t", bin2hex( wp_json_encode( $state ) ), "\t", bin2hex( $html ), "\n";
	}
}
$wpdb->query( 'ROLLBACK' );
