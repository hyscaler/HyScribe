<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// Records what the queues of WP_Styles and WP_Scripts answer after a
// plugin's calls, as crates/hyscribe-http/tests/golden/asset-queue.tsv:
//   case<TAB>calls<TAB>enqueued<TAB>hex(hints)<TAB>hex(screen)
// `calls` are words: `+s:handle|deps|src` registers a style (`j` a script),
// `>s:handle` enqueues it and `<s:handle` dequeues it; `enqueued` is
// wp_style_is( $handle, 'enqueued' ) of `a`, `b` and `c`, `hints` what
// wp_resource_hints() prints, `screen` what admin_print_styles prints on an
// admin screen. Only reads. Run in the PHP container over a fresh db.sh up:
//   docker exec -i hyscribe-default-install-php php /dev/stdin < reference/inline-styles/queue-golden.php > crates/hyscribe-http/tests/golden/asset-queue.tsv
$_SERVER['SERVER_NAME'] = '127.0.0.1';
require '/var/www/html/wp-load.php';
require ABSPATH . 'wp-admin/includes/admin.php';
ini_set( 'display_errors', '0' );

$cdn   = 'https://cdn.example.com';
$cases = array(
	'none'             => '+s:a||a.css',
	'one'              => '+s:a||a.css >s:a',
	'needed'           => '+s:a||a.css +s:b|a|b.css +s:c|b|c.css >s:c',
	'dequeued'         => '+s:a||a.css +s:b|a|b.css >s:b <s:b',
	'needed-kept'      => '+s:a||a.css +s:b|a|b.css >s:b >s:a <s:a',
	'dequeued-one'     => '+s:a||a.css +s:b||b.css >s:a >s:b <s:a',
	'unregistered'     => '+s:a||a.css >s:b',
	'registered-later' => '>s:b +s:a||a.css +s:b|a|b.css',
	'left-before'      => '>s:b <s:b +s:a||a.css +s:b|a|b.css',
	'far-style'        => "+s:a||$cdn/a.css?x=1&y=2 >s:a",
	'far-needed'       => "+s:a||$cdn/a.css +s:b|a|b.css >s:b",
	'far-dequeued'     => "+s:a||$cdn/a.css >s:a <s:a",
	'far-both'         => "+s:a||$cdn/a.css +s:b||https://fonts.example.com/b.css +j:d||https://js.example.com/d.js >s:a >s:b >j:d",
	'far-same-host'    => "+s:a||$cdn/a.css +s:b||$cdn/b.css +j:d||$cdn/d.js >s:a >s:b >j:d",
	'far-self'         => '+s:a||https://127.0.0.1/a.css +s:b||b.css >s:a >s:b',
);
foreach ( $cases as $name => $calls ) {
	$GLOBALS['wp_styles']  = new WP_Styles();
	$GLOBALS['wp_scripts'] = new WP_Scripts();
	foreach ( explode( ' ', $calls ) as $call ) {
		$kind  = 'j' === $call[1] ? 'script' : 'style';
		$parts = explode( '|', substr( $call, 3 ), 3 );
		if ( '+' === $call[0] ) {
			$deps = '' === $parts[1] ? array() : explode( ',', $parts[1] );
			$src  = 0 === strpos( $parts[2], 'https://' ) ? $parts[2] : content_url( "plugins/hyscribe-test/{$parts[2]}" );
			( "wp_register_$kind" )( $parts[0], $src, $deps, '1.0' );
		} else {
			( ( '>' === $call[0] ? 'wp_enqueue_' : 'wp_dequeue_' ) . $kind )( $parts[0] );
		}
	}
	$is = array();
	foreach ( array( 'a', 'b', 'c' ) as $handle ) {
		$is[] = $handle . '=' . (int) wp_style_is( $handle, 'enqueued' );
	}
	ob_start();
	wp_resource_hints();
	$hints = ob_get_clean();
	ob_start();
	do_action( 'admin_print_styles' );
	$screen = ob_get_clean();
	echo $name, "\t", $calls, "\t", implode( ' ', $is ), "\t", bin2hex( $hints ), "\t", bin2hex( $screen ), "\n";
}
