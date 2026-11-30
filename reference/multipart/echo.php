<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// What PHP made of a request's body for reference/multipart/golden.sh, as
// JSON: $_POST, $_FILES with each tmp_name that names a file replaced by
// "TMP:" and the file's bytes (tmp_name is a random path), and
// php://input, which WP_REST_Request::get_body() reads.

function hyscribe_tmp( $tmp ) {
	if ( is_array( $tmp ) ) {
		return array_map( 'hyscribe_tmp', $tmp );
	}
	return '' === $tmp ? '' : 'TMP:' . file_get_contents( $tmp );
}

$files = $_FILES;
foreach ( $files as &$file ) {
	$file['tmp_name'] = hyscribe_tmp( $file['tmp_name'] );
}
unset( $file );
echo json_encode(
	array(
		'post'  => $_POST,
		'files' => $files,
		'input' => file_get_contents( 'php://input' ),
	)
);
