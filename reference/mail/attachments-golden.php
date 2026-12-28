<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// Oracle for the attachments of wp_mail(): the `attachments` its hooks are
// handed and the parts of the message PHPMailer makes, sent through /bin/true.
// Lines are, for each case of $cases below,
//   case <TAB> hook <TAB> JSON of its `attachments`
//   case <TAB> message <TAB> its Content-Type, without the boundary
//   case <TAB> part <TAB> JSON of the part's headers, unfolded, and its size
// Run in the PHP container, over any database; it writes only to a folder of
// /tmp it removes:
//   docker exec -i hyscribe-default-install-php php /dev/stdin \
//     < reference/mail/attachments-golden.php > crates/hyscribe-mail/tests/golden/attachments.tsv

require '/var/www/html/wp-load.php';

$dir = sys_get_temp_dir() . '/hyscribe-attachments';
wp_mkdir_p( "$dir/uploads/ext_uploads" );
chdir( $dir );
$pdf  = 'uploads/ext_uploads/cv.pdf';
$log  = 'uploads/ext_uploads/a.log';
$none = 'uploads/ext_uploads/none.pdf';
file_put_contents( $pdf, "%PDF-1.4\n" );
file_put_contents( $log, "one\r\n\0two" );

// The files attached, and what a `wp_mail` filter makes of them (null: no filter).
$cases = array(
	'one'          => array( array( $pdf ), null ),
	'missing'      => array( array( $pdf, $none, $log ), null ),
	'only-missing' => array( array( $none ), null ),
	'twice'        => array( array( $pdf, $log, $pdf ), null ),
	'taken-off'    => array( array( $pdf, $log ), array( $log ) ),
	'as-lines'     => array( array( $pdf, $log ), "$log\r\n$pdf" ),
	'all-off'      => array( array( $pdf, $log ), array() ),
	'text-off'     => array( array( $pdf, $log ), '' ),
);

add_action(
	'phpmailer_init',
	function ( $phpmailer ) {
		$phpmailer->isSendmail();
		$phpmailer->Sendmail = '/bin/true'; // phpcs:ignore WordPress.NamingConventions.ValidVariableName
	}
);
$show = function ( $what, $value ) use ( &$case ) {
	echo "$case\t$what\t", is_string( $value ) ? $value : wp_json_encode( $value, JSON_UNESCAPED_SLASHES ), "\n";
};
$answer = null;
add_filter(
	'wp_mail',
	function ( $atts ) use ( $show, &$answer ) {
		$show( 'wp_mail', $atts['attachments'] );
		return null === $answer ? $atts : array_merge( $atts, array( 'attachments' => $answer ) );
	}
);
add_filter(
	'pre_wp_mail',
	function ( $sent, $atts ) use ( $show ) {
		$show( 'pre_wp_mail', array( $atts['attachments'] ) );
		return $sent;
	},
	10,
	2
);
add_action( 'wp_mail_succeeded', fn( $data ) => $show( 'wp_mail_succeeded', $data['attachments'] ) );

foreach ( $cases as $case => list( $files, $answer ) ) {
	wp_mail( 'a@example.test', 'Hello', 'Hi there', '', $files );
	list( $head, $body ) = explode( "\r\n\r\n", str_replace( "\n", "\r\n", str_replace( "\r\n", "\n", $GLOBALS['phpmailer']->getSentMIMEMessage() ) ), 2 );
	preg_match( '/^Content-Type: ([^;\r]+)/m', $head, $type );
	$show( 'message', $type[1] );
	if ( ! preg_match( '/boundary="([^"]+)"/', $head, $boundary ) ) {
		continue;
	}
	foreach ( array_slice( explode( '--' . $boundary[1], $body ), 1, -1 ) as $n => $part ) {
		if ( 0 === $n ) {
			continue;
		}
		list( $headers, $data ) = explode( "\r\n\r\n", trim( $part ), 2 );
		$headers                = explode( "\r\n", preg_replace( '/\r\n\s+/', ' ', $headers ) );
		$show( 'part', array( $headers, strlen( base64_decode( $data ) ) ) );
	}
}
foreach ( array( $pdf, $log ) as $file ) {
	unlink( $file );
}
rmdir( 'uploads/ext_uploads' );
rmdir( 'uploads' );
rmdir( $dir );
