<?php
// PHP's answers to POST wp/v2/media/<id>/edit, a JSON object a line: the case, the file, the request, the status, the
// error code or the answer's fields, the new attachment's row, meta and files.
define( 'REST_REQUEST', true );
require '/var/www/html/wp-load.php';
foreach ( array( 'file', 'media', 'image', 'post' ) as $f ) { require_once ABSPATH . "wp-admin/includes/$f.php"; }
wp_set_current_user( 1 );
$made = array();
function up( $name, $meta = array() ) {
	global $made;
	$tmp = wp_tempnam( $name ); copy( "/tmp/imgedit/$name", $tmp );
	$id = media_handle_sideload( array( 'name' => $name, 'tmp_name' => $tmp ), 0, null, $meta );
	if ( is_wp_error( $id ) ) { fwrite( STDERR, $name . ': ' . $id->get_error_message() . "\n" ); exit( 1 ); }
	$made[] = $id; return $id;
}
function ask( $case, $name, $id, $body, $src = null, $user = 1 ) {
	global $made, $wpdb;
	wp_set_current_user( $user );
	$r = new WP_REST_Request( 'POST', "/wp/v2/media/$id/edit" );
	$r->set_header( 'content-type', 'application/json' );
	if ( false !== $src ) { $body['src'] = $src ?? wp_get_attachment_url( $id ); }
	$r->set_body( json_encode( $body ) );
	$a = rest_do_request( $r ); $d = $a->get_data();
	$row = array( 'case' => $case, 'file' => $name, 'original' => $id, 'request' => $body, 'status' => $a->get_status(), 'headers' => $a->get_headers() );
	if ( $a->get_status() >= 400 ) { $row['answer'] = $d; }
	else {
		$new = $d['id']; $made[] = $new; $row['answer'] = $d;
		$row['post'] = $wpdb->get_row( "SELECT * FROM $wpdb->posts WHERE ID = $new", ARRAY_A );
		$row['meta'] = $wpdb->get_results( "SELECT meta_key, meta_value FROM $wpdb->postmeta WHERE post_id = $new ORDER BY meta_id", ARRAY_N );
		$dir = dirname( get_attached_file( $new ) ); $stem = pathinfo( get_attached_file( $new ), PATHINFO_FILENAME );
		foreach ( glob( "$dir/" . preg_replace( '/-scaled$/', '', $stem ) . '*' ) as $f ) { $s = getimagesize( $f ); $row['files'][ basename( $f ) ] = array( $s[0], $s[1], $s['mime'] ); }
	}
	echo json_encode( $row, JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE ), "\n";
	return $row['post']['ID'] ?? 0;
}
$crop = fn( $l, $t, $w, $h ) => array( 'type' => 'crop', 'args' => array( 'left' => $l, 'top' => $t, 'width' => $w, 'height' => $h ) );
$turn = fn( $a ) => array( 'type' => 'rotate', 'args' => array( 'angle' => $a ) );
$flip = fn( $v, $h ) => array( 'type' => 'flip', 'args' => array( 'flip' => array( 'vertical' => $v, 'horizontal' => $h ) ) );
$m = fn( ...$x ) => array( 'modifiers' => $x );
$p = up( 'photo.jpg', array( 'post_title' => 'A "title" & more', 'post_excerpt' => 'A caption', 'post_content' => 'A <em>text</em>' ) );
update_post_meta( $p, '_wp_attachment_image_alt', 'An alt text' );
$n = 'photo.jpg';
$e = ask( 'crop', $n, $p, $m( $crop( 10, 20, 50, 40 ) ) );
ask( 'crop again of the edited', $n, $e, $m( $crop( 0, 0, 50, 50 ) ) );
ask( 'crop a second time of the first', $n, $p, $m( $crop( 10, 20, 50, 40 ) ) );
ask( 'crop thirds', $n, $p, $m( $crop( 33.333, 33.333, 33.333, 33.333 ) ) );
ask( 'crop whole', $n, $p, $m( $crop( 0, 0, 100, 100 ) ) );
ask( 'crop past the edge', $n, $p, $m( $crop( 80, 80, 50, 50 ) ) );
ask( 'crop to nothing', $n, $p, $m( $crop( 10, 10, 0, 0 ) ) );
foreach ( array( 90, 180, 270, 360, 0, 45 ) as $a ) { ask( "turn $a", $n, $p, $m( $turn( $a ) ) ); }
ask( 'flip down', $n, $p, $m( $flip( true, false ) ) );
ask( 'flip across', $n, $p, $m( $flip( false, true ) ) );
ask( 'turn then crop', $n, $p, $m( $turn( 90 ), $crop( 10, 20, 50, 40 ) ) );
ask( 'crop then turn', $n, $p, $m( $crop( 10, 20, 50, 40 ), $turn( 90 ) ) );
ask( 'old form', $n, $p, array( 'rotation' => 90, 'x' => 10, 'y' => 20, 'width' => 50, 'height' => 40 ) );
ask( 'old form flip', $n, $p, array( 'flip' => array( 'horizontal' => true ) ) );
ask( 'own fields', $n, $p, $m( $turn( 90 ) ) + array( 'title' => 'New "title"', 'caption' => 'New caption', 'description' => 'New <b>text</b>', 'alt_text' => ' New <i>alt</i> ', 'post' => 1 ) );
ask( 'no modifiers', $n, $p, array() );
ask( 'empty modifiers', $n, $p, array( 'modifiers' => array() ) );
ask( 'unknown modifier', $n, $p, $m( array( 'type' => 'blur', 'args' => array() ) ) );
ask( 'crop over 100', $n, $p, $m( $crop( 0, 0, 101, 50 ) ) );
ask( 'no src', $n, $p, $m( $turn( 90 ) ), false );
ask( 'another src', $n, $p, $m( $turn( 90 ) ), 'http://127.0.0.1:8081/wp-content/uploads/none.jpg' );
ask( 'visitor', $n, $p, $m( $turn( 90 ) ), null, 0 );
ask( 'no such attachment', $n, 999999, $m( $turn( 90 ) ), 'http://x.test/a.jpg' );
ask( 'a post', $n, 1, $m( $turn( 90 ) ), 'http://x.test/a.jpg' );
foreach ( array( 'big.jpg', 'big-orient-6.jpg', 'orient-6.jpg', 'iptc.jpg', 'rgba.png', 'indexed.png', 'still.gif', 'anim.gif', 'lossy.webp', 'small.jpg' ) as $n ) {
	$id = up( $n );
	ask( 'crop', $n, $id, $m( $crop( 10, 20, 50, 40 ) ) );
	ask( 'turn 90', $n, $id, $m( $turn( 90 ) ) );
}
$pdf = up( 'plain.txt' ); ask( 'not an image', 'plain.txt', $pdf, $m( $turn( 90 ) ) );
$bmp = up( 'photo.bmp' ); ask( 'crop', 'photo.bmp', $bmp, $m( $crop( 10, 20, 50, 40 ) ) );
wp_set_current_user( 1 );
foreach ( array_reverse( array_unique( $made ) ) as $id ) { wp_delete_attachment( $id, true ); }
