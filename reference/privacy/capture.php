<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// A must-use plugin for reference/privacy/golden.sh: keeps what wp_mail() is
// given in /tmp/hyscribe-mails instead of sending it, failing when the
// request has X-HyScribe-Mail: fail, and answers ?hyscribe_nonce=<action>
// with the user's nonce.

add_filter(
	'pre_wp_mail',
	function ( $sent, $atts ) {
		unset( $atts['attachments'], $atts['embeds'] );
		file_put_contents( '/tmp/hyscribe-mails', "mail|{$atts['to']}|{$atts['subject']}|{$atts['message']}\n", FILE_APPEND );
		return 'fail' !== ( $_SERVER['HTTP_X_HYSCRIBE_MAIL'] ?? '' );
	},
	10,
	2
);

add_action(
	'init',
	function () {
		if ( isset( $_GET['hyscribe_nonce'] ) ) {
			die( wp_create_nonce( wp_unslash( $_GET['hyscribe_nonce'] ) ) );
		}
	}
);
