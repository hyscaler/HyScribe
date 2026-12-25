<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// wp_login_form() with the test extension's marks on its three parts: the
// form as hex on a line after `form`, and the arguments its filters are
// handed as JSON after `args`.
$_SERVER['HTTP_HOST'] = '127.0.0.1:8081';
require '/var/www/html/wp-load.php';
update_option( 'ext_hooks', 'checks' );
add_filter(
	'login_form_top',
	function ( $content, $args ) {
		echo "args\t", wp_json_encode( $args ), "\n";
		return $content;
	},
	11,
	2
);
$form = wp_login_form( array( 'echo' => false, 'redirect' => 'http://127.0.0.1:8081/x' ) );
echo "form\t", bin2hex( $form ), "\n";
delete_option( 'ext_hooks' );
