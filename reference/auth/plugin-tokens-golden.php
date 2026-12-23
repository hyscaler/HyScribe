<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// Oracle for what a plugin signs with the site's salts without reading them
// (SDK 0.9): a token's HMAC under `'@' . wp_salt()`, as WooCommerce signs
// its cart tokens, and the nonces of a visitor whose `nonce_user_logged_out`
// filter answers a session's ID, as WooCommerce's session handler does for
// its own actions. WordPress's own wp_salt() and wp_create_nonce() run once
// per case in a fresh PHP process, with the case's constants defined, its
// options stubbed, and the current user and session token stubbed. Lines are
//   hmac <TAB> hex(constants JSON) <TAB> hex(options JSON) <TAB> hex(data) <TAB> hex(raw HMAC)
//   guest <TAB> hex(constants JSON) <TAB> hex(subject) <TAB> user ID <TAB> hex(token) <TAB> hex(action) <TAB> tick <TAB> nonce
//     the subject the filter answers for actions that start `ext_guest`,
//     and for no other, as WooCommerce answers for its own prefix
//   php plugin-tokens-golden.php <wordpress> > crates/hyscribe-auth/tests/golden/plugin-tokens.tsv

if ( isset( $argv[2] ) ) {
	define( 'ABSPATH', rtrim( $argv[1], '/' ) . '/' );
	define( 'WPINC', 'wp-includes' );
	define( 'DAY_IN_SECONDS', 86400 );
	foreach ( json_decode( $argv[2], true ) as $name => $value ) {
		define( $name, $value );
	}
	$GLOBALS['options'] = json_decode( $argv[3], true );
	function __( $text ) {
		return $text;
	}
	function get_site_option( $name ) {
		return $GLOBALS['options'][ $name ] ?? false;
	}
	function wp_prime_site_option_caches( $names ) {
	}
	function update_site_option( $name, $value ) {
		echo '~';
		exit;
	}
	function wp_generate_password() {
		return 'generated';
	}
	function wp_get_current_user() {
		return (object) array( 'ID' => (int) ( $GLOBALS['argv'][6] ?? 0 ) );
	}
	function wp_get_session_token() {
		return $GLOBALS['argv'][7] ?? '';
	}
	require ABSPATH . WPINC . '/plugin.php';
	require ABSPATH . WPINC . '/pluggable.php';
	if ( 'hmac' === $argv[4] ) {
		echo bin2hex( hash_hmac( 'sha256', hex2bin( $argv[5] ), '@' . wp_salt(), true ) );
		exit;
	}
	$subject = $argv[5];
	add_filter(
		'nonce_user_logged_out',
		function ( $uid, $action ) use ( $subject ) {
			return is_string( $action ) && str_starts_with( $action, 'ext_guest' ) ? $subject : $uid;
		},
		10,
		2
	);
	foreach ( json_decode( $argv[8], true ) as $action ) {
		echo bin2hex( (string) $action ), ' ', wp_nonce_tick( $action ), ' ', wp_create_nonce( $action ), "\n";
	}
	exit;
}

$run = static fn( ...$args ) => shell_exec( implode( ' ', array_map( 'escapeshellarg', array_merge( array( PHP_BINARY, __FILE__, $argv[1] ), $args ) ) ) );

$names   = array( 'AUTH_KEY', 'SECURE_AUTH_KEY', 'LOGGED_IN_KEY', 'NONCE_KEY', 'AUTH_SALT', 'SECURE_AUTH_SALT', 'LOGGED_IN_SALT', 'NONCE_SALT' );
$all     = array_combine( $names, array_map( static fn( $n ) => strtolower( $n ) . ' value', $names ) );
$options = array_combine( array_map( 'strtolower', $names ), array_map( static fn( $n ) => 'stored ' . strtolower( $n ), $names ) );
$salts   = array(
	array( $all, array() ),
	array( array( 'AUTH_KEY' => 'k', 'AUTH_SALT' => 's' ), array() ),
	array( array(), array( 'auth_key' => 'stored key', 'auth_salt' => 'stored salt' ) ),
	array( array( 'SECRET_KEY' => 'secret key value', 'SECRET_SALT' => 'secret salt value' ), $options ),
	array( array(), array( 'auth_key' => 'stored key' ) ),
);
$data    = array(
	'',
	'a',
	'eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJ1c2VyX2lkIjoidF8xMjMiLCJleHAiOjE4OTM0NTYwMDAsImlzcyI6InN0b3JlLWFwaSIsImlhdCI6MTg5MzI4MzIwMH0',
	str_repeat( 'x', 200 ),
	"\x00\xff|@",
);
foreach ( $salts as list( $constants, $stored ) ) {
	foreach ( $data as $bytes ) {
		$out = $run( json_encode( (object) $constants ), json_encode( (object) $stored ), 'hmac', bin2hex( $bytes ) );
		echo 'hmac', "\t", bin2hex( json_encode( (object) $constants ) ), "\t", bin2hex( json_encode( (object) $stored ) ), "\t", bin2hex( $bytes ), "\t", $out, "\n";
	}
}
$actions = json_encode( array( 'ext_guest_cart', 'ext_guest', 'ext_store', 'wp_rest', -1 ) );
$cases   = array(
	array( 't_3f2a9c0e5b7d1f4a8c6e2b0d9f7a5c', 0, '' ),
	array( 't_other', 0, '' ),
	array( 't_3f2a9c0e5b7d1f4a8c6e2b0d9f7a5c', 7, 'token' ),
);
foreach ( $cases as list( $subject, $user, $token ) ) {
	foreach ( explode( "\n", trim( $run( json_encode( $all ), '{}', 'guest', $subject, (string) $user, $token, $actions ) ) ) as $line ) {
		list( $action, $tick, $nonce ) = explode( ' ', $line );
		echo 'guest', "\t", bin2hex( json_encode( $all ) ), "\t", bin2hex( $subject ), "\t", $user, "\t", bin2hex( $token ), "\t", $action, "\t", $tick, "\t", $nonce, "\n";
	}
}
