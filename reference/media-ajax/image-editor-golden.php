<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// wp_image_editor() of the oracle's own source, over stubs, for six states of an
// attachment: name<TAB>json_encode( html ), as
// crates/hyscribe-admin/tests/golden/image-editor.tsv. Plain PHP:
//   php reference/media-ajax/image-editor-golden.php <wordpress>/wp-admin/includes/image-edit.php \
//     > crates/hyscribe-admin/tests/golden/image-editor.tsv
$src = file_get_contents( $argv[1] );
preg_match( '/^function wp_image_editor\(.*?^}\n/ms', $src, $m );
eval( str_replace( 'rand( 1, 99999 )', '4242', $m[0] ) );
// wp_constrain_dimensions(), which the thumbnail settings size their preview with.
preg_match( '/^function wp_constrain_dimensions\(.*?^}\n/ms', file_get_contents( dirname( $argv[1], 3 ) . '/wp-includes/media.php' ), $c );
eval( $c[0] );
$GLOBALS['case'] = array();
function wp_create_nonce( $a ) { return 'abc123def4'; }
function wp_get_attachment_metadata( $id ) { return $GLOBALS['case']['meta']; }
function image_get_intermediate_size() { return $GLOBALS['case']['thumb'] ?? false; }
function get_post_meta( $id, $k, $s ) { return $GLOBALS['case']['backup']; }
function apply_filters( $t, $v ) { return 'image_edit_thumbnails_separately' === $t ? ( $GLOBALS['case']['separately'] ?? $v ) : $v; }
function __( $s ) { return $s; }
function _e( $s ) { echo $s; }
function esc_html_e( $s ) { echo $s; }
function esc_html_x( $s, $c ) { return $s; }
function esc_attr_e( $s ) { echo $s; }
function wp_image_editor_supports() { return $GLOBALS['case']['rotate']; }
function get_post_mime_type() { return 'image/jpeg'; }
function esc_url( $u ) { return $u; }
function admin_url( $p, $s ) { return '/wp-admin/' . $p; }
function wp_basename( $p ) { return basename( $p ); }
function esc_html( $s ) { return $s; }
function esc_attr( $s ) { return $s; }
$cases = array(
	'plain' => array( 'meta' => array( 'width' => 1200, 'height' => 600, 'file' => '2026/03/sunset.jpg' ), 'backup' => '', 'rotate' => true, 'msg' => false ),
	'restorable' => array( 'meta' => array( 'width' => 40, 'height' => 30, 'file' => '2026/03/sunset-e1.jpg' ), 'backup' => array( 'full-orig' => array( 'file' => 'sunset.jpg' ) ), 'rotate' => true, 'msg' => (object) array( 'msg' => 'Image restored successfully.' ) ),
	'unrotatable' => array( 'meta' => array( 'width' => 1000, 'height' => 1200, 'file' => 'a.jpg' ), 'backup' => '', 'rotate' => false, 'msg' => (object) array( 'error' => 'Cannot save image metadata.' ) ),
	'restored' => array( 'meta' => array( 'width' => 600, 'height' => 599, 'file' => '2026/03/sunset.jpg' ), 'backup' => array( 'full-orig' => array( 'file' => 'sunset.jpg' ) ), 'rotate' => true, 'msg' => false ),
	'backupless' => array( 'meta' => array( 'width' => 2560, 'height' => 1280 ), 'backup' => array( 'full-orig' => array( 'file' => 'sunset.jpg' ) ), 'rotate' => true, 'msg' => false ),
);
$cases['thumbnails'] = array(
	'meta'       => array( 'width' => 1200, 'height' => 600, 'file' => '2026/03/sunset.jpg', 'sizes' => array( 'thumbnail' => array( 'file' => 'sunset-150x150.jpg', 'width' => 150, 'height' => 150 ) ) ),
	'backup'     => '',
	'rotate'     => true,
	'msg'        => false,
	'separately' => true,
	'thumb'      => array( 'file' => 'sunset-150x150.jpg', 'width' => 300, 'height' => 200, 'url' => 'http://wp.test/wp-content/uploads/2026/03/sunset-150x75.jpg' ),
);
foreach ( $cases as $name => $case ) {
	$GLOBALS['case'] = $case;
	ob_start(); wp_image_editor( 801, $case['msg'] ); $html = ob_get_clean();
	echo $name, "\t", json_encode( $html ), "\n";
}
