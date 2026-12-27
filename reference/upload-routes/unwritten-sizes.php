<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// A must-use plugin for the upload goldens: once an attachment is inserted,
// a folder takes the name of its medium size and of its -scaled copy, so
// PHP cannot write either and goes on without it. The folders go again at
// the end of the request.

add_action(
	'add_attachment',
	static function ( $id ) {
		ini_set( 'display_errors', '0' );
		$file = pathinfo( get_attached_file( $id ) );
		foreach ( array( '-300x225', '-300x30', '-scaled' ) as $suffix ) {
			$taken = $file['dirname'] . '/' . $file['filename'] . $suffix . '.' . $file['extension'];
			mkdir( $taken );
			register_shutdown_function( 'rmdir', $taken );
		}
	}
);
