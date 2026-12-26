<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// The raw message PHPMailer makes of a wp_mail() call whose headers name
// List-Unsubscribe and List-Unsubscribe-Post, for reference/mail/golden.sh.
// A row each: case, PHPMailer's transport, the headers and the message, both
// escaped as run.php escapes, with the date and the message ID masked. PHP
// folds and encodes a header by its transport, so each case runs as `mail`,
// WordPress's default, and as `smtp`. Nothing is sent: no relay listens.
//   php -d sendmail_path=/bin/true unsubscribe.php

define( 'DISABLE_WP_CRON', true );
require '/var/www/html/wp-load.php';

( function () {
	$https = '<https://example.test/u?t=a1b2>';
	$post  = 'List-Unsubscribe-Post: List-Unsubscribe=One-Click';
	$long  = '<https://example.test/u?t=' . str_repeat( '0123456789abcdef', 40 ) . '>';
	$cases = array(
		'one-click'        => "List-Unsubscribe: $https\n$post",
		'one-click-crlf'   => "$post\r\nList-Unsubscribe: $https\r\n",
		'https-and-mailto' => "List-Unsubscribe: $https, <mailto:leave@example.test?subject=unsubscribe>\n$post",
		'https'            => "List-Unsubscribe: $https",
		'mailto'           => 'List-Unsubscribe: <mailto:leave@example.test?subject=unsubscribe>',
		'mailto-one-click' => "List-Unsubscribe: <mailto:leave@example.test>\n$post",
		'comma'            => "List-Unsubscribe: <https://example.test/u?ids=1,2>\n$post",
		'long'             => "List-Unsubscribe: $long\n$post",
		'lower-case'       => "list-unsubscribe: $https\nLIST-UNSUBSCRIBE-POST: List-Unsubscribe=One-Click",
		'repeated'         => "List-Unsubscribe: <https://example.test/first>\nList-Unsubscribe: $https\n$post",
		'repeated-case'    => "List-Unsubscribe: <https://example.test/first>\nlist-unsubscribe: $https\n$post",
		'repeated-bad'     => "List-Unsubscribe: $https\nList-Unsubscribe: nothing\n$post",
		'two-https'        => "List-Unsubscribe: $https, <https://example.test/b>\n$post",
		'http'             => "List-Unsubscribe: <http://example.test/u>\n$post",
		'bare'             => "List-Unsubscribe: https://example.test/u\n$post",
		'folded'           => "List-Unsubscribe: $https,\n <mailto:leave@example.test>\n$post",
		'post-alone'       => $post,
		'post-other'       => "List-Unsubscribe: $https\nList-Unsubscribe-Post: List-Unsubscribe=Yes",
		'post-case'        => "List-Unsubscribe: $https\nList-Unsubscribe-Post: list-unsubscribe=one-click",
		'empty'            => "List-Unsubscribe:\nList-Unsubscribe-Post:",
	);

	remove_all_filters( 'pre_wp_mail' );
	$transport = 'mail';
	add_action(
		'phpmailer_init',
		function ( $mailer ) use ( &$transport ) {
			$mailer->Mailer = $transport;
			$mailer->Host   = '127.0.0.1';
			$mailer->Port   = 1;
		}
	);
	$escape = fn( $value ) => strtr( $value, array( '\\' => '\\\\', "\t" => '\t', "\n" => '\n', "\r" => '\r' ) );
	foreach ( $cases as $name => $headers ) {
		foreach ( array( 'mail', 'smtp' ) as $transport ) {
			wp_mail( 'reader@example.test', 'News', "Hello\n", $headers );
			$raw = $GLOBALS['phpmailer']->getSentMIMEMessage();
			$raw = preg_replace( '/^(Date|Message-ID): .*?(\r?)$/m', '$1: %masked%$2', $raw );
			echo "$name\t$transport\t", $escape( $headers ), "\t", $escape( $raw ), "\n";
		}
	}
} )();
