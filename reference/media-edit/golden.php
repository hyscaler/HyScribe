<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
// PHP's answers to POST wp/v2/media/<id>/edit, a JSON object a line: the case, the file, the request, the status, the
// error code or the answer's fields, the new attachment's row, meta and files.
// Run in the PHP container over a fresh db.sh up with `permalink_structure` set to /%postname%/, with the image corpus (crates/hyscribe-image/tests/corpus) in /tmp/imgedit and an
// empty /tmp/imgedit-out: `docker exec -i <php> php /dev/stdin < reference/media-edit/golden.php > media-edit.jsonl`. The edited
// images of the cases made with dump() are copied to /tmp/imgedit-out with turned.tsv, name, source and operations, for
// crates/hyscribe-image/tests/golden/turned.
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
$dump = null;
function dump( $name ) { global $dump; $dump = $name; }
function ops( $body ) {
	$out = array();
	foreach ( $body['modifiers'] ?? array() as $m ) {
		$a = $m['args'];
		$out[] = 'rotate' === $m['type'] ? 'turn:' . json_encode( $a['angle'] ) : 'crop:' . implode( ',', array( $a['left'], $a['top'], $a['width'], $a['height'] ) );
	}
	return implode( ';', $out );
}
function ask( $case, $name, $id, $body, $src = null, $user = 1 ) {
	global $made, $wpdb, $dump;
	wp_set_current_user( $user );
	$r = new WP_REST_Request( 'POST', "/wp/v2/media/$id/edit" );
	$r->set_header( 'content-type', 'application/json' );
	if ( is_string( $body ) ) { $r->set_body( str_replace( 'SRC', json_encode( wp_get_attachment_url( $id ) ), $body ) ); }
	else {
		if ( false !== $src ) { $body['src'] = $src ?? wp_get_attachment_url( $id ); }
		$r->set_body( json_encode( $body ) );
	}
	$a = rest_do_request( $r ); $d = $a->get_data();
	$row = array( 'case' => $case, 'file' => $name, 'original' => $id, 'request' => $body, 'status' => $a->get_status(), 'headers' => $a->get_headers() );
	if ( $a->get_status() >= 400 ) { $row['answer'] = $d; }
	else {
		$new = $d['id']; $made[] = $new; $row['answer'] = $d;
		$row['post'] = $wpdb->get_row( "SELECT * FROM $wpdb->posts WHERE ID = $new", ARRAY_A );
		$row['meta'] = $wpdb->get_results( "SELECT meta_key, meta_value FROM $wpdb->postmeta WHERE post_id = $new ORDER BY meta_id", ARRAY_N );
		$dir = dirname( get_attached_file( $new ) ); $stem = pathinfo( get_attached_file( $new ), PATHINFO_FILENAME );
		foreach ( glob( "$dir/" . preg_replace( '/-scaled$/', '', $stem ) . '*' ) as $f ) { $s = getimagesize( $f ); $row['files'][ basename( $f ) ] = array( $s[0], $s[1], $s['mime'] ); }
		if ( $dump ) {
			$file = $dump . '.' . pathinfo( get_attached_file( $new ), PATHINFO_EXTENSION );
			copy( get_attached_file( $new ), "/tmp/imgedit-out/$file" );
			file_put_contents( '/tmp/imgedit-out/turned.tsv', "$file\t$name\t" . ops( $body ) . "\n", FILE_APPEND );
			$row['dump'] = $file;
			$dump = null;
		}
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
ask( 'crop negative start', $n, $p, $m( $crop( -10, 0, 50, 50 ) ) );
ask( 'crop negative top', $n, $p, $m( $crop( 0, -10, 50, 50 ) ) );
ask( 'crop span past the end', $n, $p, $m( $crop( 90, 0, 20, 100 ) ) );
ask( 'crop negative start of no size', $n, $p, $m( $crop( -10, -10, 0, 0 ) ) );
ask( 'crop ending at the start', $n, $p, $m( $crop( -50, 0, 50, 100 ) ) );
ask( 'crop wholly before the start', $n, $p, $m( $crop( -50, 0, 10, 100 ) ) );
ask( 'crop negative start of the whole', $n, $p, $m( $crop( -10, -10, 100, 100 ) ) );
ask( 'crop negative start far out', $n, $p, $m( $crop( -150, 0, 200, 100 ) ) );
ask( 'crop one pixel overlap', $n, $p, $m( $crop( -50, 0, 50.2, 100 ) ) );
ask( 'crop wholly above', $n, $p, $m( $crop( 0, -50, 100, 50 ) ) );
ask( 'crop wholly above and left', $n, $p, $m( $crop( -50, -50, 10, 10 ) ) );
ask( 'crop last column', $n, $p, $m( $crop( 99.9, 0, 10, 100 ) ) );
ask( 'crop start below the end', $n, $p, $m( $crop( 0, 100, 50, 20 ) ) );
ask( 'crop negative top of no size', $n, $p, $m( $crop( 0, -10, 0, 0 ) ) );
ask( 'crop wholly before of no height', $n, $p, $m( $crop( -50, 0, 10, 0 ) ) );
ask( 'crop negative start after a crop', $n, $p, $m( $crop( 10, 10, 50, 50 ), $crop( -10, -10, 50, 50 ) ) );
dump( 'crop-wholly-before-jpg' ); ask( 'dump', $n, $p, $m( $crop( -50, 0, 10, 100 ) ) );
$png = up( 'rgba.png' );
dump( 'crop-wholly-before-png' ); ask( 'dump', 'rgba.png', $png, $m( $crop( -50, 0, 10, 100 ) ) );
ask( 'crop wholly before and below the end', $n, $p, $m( $crop( -50, 100, 10, 10 ) ) );
ask( 'crop right of the end and wholly above', $n, $p, $m( $crop( 100, -50, 10, 10 ) ) );
ask( 'crop negative width', $n, $p, $m( $crop( 10, 0, -10, 100 ) ) );
ask( 'crop negative height', $n, $p, $m( $crop( 0, 10, 50, -10 ) ) );
ask( 'crop negative width past the start', $n, $p, $m( $crop( -10, 0, -10, 100 ) ) );
ask( 'crop start at the end', $n, $p, $m( $crop( 100, 0, 20, 100 ) ) );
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

// Free angles: Imagick turns the image over a canvas that holds it.
$n = 'photo.jpg';
foreach ( array( 1, 7.5, 45, -30, 133, 200.25, 359.5, -0.5, 0.001, 90.00001, 450.5, 1e18, 1e300, 1e-11, 89.999999999 ) as $a ) { ask( 'free turn ' . json_encode( $a ), $n, $p, $m( $turn( $a ) ) ); }
ask( 'free turns twice', $n, $p, $m( $turn( 45 ), $turn( 45 ) ) );
ask( 'free turn then crop', $n, $p, $m( $turn( 30 ), $crop( 10, 20, 50, 40 ) ) );
ask( 'crop then free turn', $n, $p, $m( $crop( 10, 20, 50, 40 ), $turn( 30 ) ) );
ask( 'free turn then crop past the edge', $n, $p, $m( $turn( 30 ), $crop( 80, 80, 50, 50 ) ) );
ask( 'free turn then flip', $n, $p, $m( $turn( 30 ), $flip( true, false ) ) );
ask( 'old form free turn', $n, $p, array( 'rotation' => 12.5 ) );
ask( 'turn of infinity', $n, $p, '{"modifiers":[{"type":"rotate","args":{"angle":1e999}}],"src":SRC}' );
ask( 'turn of minus infinity', $n, $p, '{"modifiers":[{"type":"rotate","args":{"angle":-1e999}}],"src":SRC}' );
foreach ( array( 'small.jpg', 'rgba.png', 'rgb.png', 'indexed.png', 'still.gif', 'lossy.webp', 'alpha.webp', 'big-orient-6.jpg' ) as $n ) {
	$id = up( $n );
	ask( 'free turn 30', $n, $id, $m( $turn( 30 ) ) );
	ask( 'free turn -133', $n, $id, $m( $turn( -133 ) ) );
}
// The pixels of these are kept: the edited image of each, for the tests of the image crate.
$s = up( 'small.jpg' );
foreach ( array( 1, 7.5, 45, -30, 133 ) as $a ) { dump( 'small-turn-' . $a ); ask( 'dump', 'small.jpg', $s, $m( $turn( $a ) ) ); }
dump( 'small-turn-30-crop' ); ask( 'dump', 'small.jpg', $s, $m( $turn( 30 ), $crop( 10, 10, 80, 80 ) ) );
dump( 'small-crop-turn--20' ); ask( 'dump', 'small.jpg', $s, $m( $crop( 5, 5, 90, 90 ), $turn( -20 ) ) );
foreach ( array( array( 'rgba.png', 30 ), array( 'rgb.png', -133 ), array( 'indexed.png', 45 ), array( 'still.gif', 30 ), array( 'lossy.webp', 45 ), array( 'alpha.webp', 30 ) ) as $c ) {
	$id = up( $c[0] );
	dump( 'crop-turn-' . $c[0] . '-' . $c[1] ); ask( 'dump', $c[0], $id, $m( $crop( 0, 0, 25, 25 ), $turn( $c[1] ) ) );
}
// An alt text the request leaves null or empty: the argument's sanitizer makes null the empty text before `isset()`
// sees it, so it is set and the original's is not copied; only an argument left out copies it.
$q = up( 'small.jpg' );
update_post_meta( $q, '_wp_attachment_image_alt', 'Kept alt' );
ask( 'alt text of the original', 'small.jpg', $q, $m( $turn( 90 ) ) );
ask( 'alt text null', 'small.jpg', $q, $m( $turn( 90 ) ) + array( 'alt_text' => null ) );
ask( 'alt text empty', 'small.jpg', $q, $m( $turn( 90 ) ) + array( 'alt_text' => '' ) );
ask( 'alt text own', 'small.jpg', $q, $m( $turn( 90 ) ) + array( 'alt_text' => 'Own' ) );
// Null in the older arguments of numbers is no number: 400, not an argument left out.
ask( 'old crop y null', $n, $p, array( 'x' => 10, 'y' => null, 'width' => 50, 'height' => 40 ) );
ask( 'old crop x null', $n, $p, array( 'x' => null, 'y' => 20, 'width' => 50, 'height' => 40 ) );
ask( 'old crop width null', $n, $p, array( 'x' => 10, 'y' => 20, 'width' => null, 'height' => 40 ) );
ask( 'old rotation null', $n, $p, array( 'rotation' => null ) );
ask( 'modifiers null', $n, $p, array( 'modifiers' => null, 'rotation' => 90 ) );
$pdf = up( 'plain.txt' ); ask( 'not an image', 'plain.txt', $pdf, $m( $turn( 90 ) ) );
$bmp = up( 'photo.bmp' ); ask( 'crop', 'photo.bmp', $bmp, $m( $crop( 10, 20, 50, 40 ) ) );
wp_set_current_user( 1 );
foreach ( array_reverse( array_unique( $made ) ) as $id ) { wp_delete_attachment( $id, true ); }
