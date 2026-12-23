<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// An API client's request of reference/clients/golden.sh, signed as a
// WooCommerce REST API client signs it (OAuth 1.0a, one-legged), at the
// time it runs: run in the PHP container as
//   php -- <scheme> <home> <method> <path> <body> <auth> < sign.php
// It prints the path to send, the Authorization header ('-' for none) and
// the time, separated by tabs. <auth> is '-', basic:<user>:<password>, or
// <how>:<key>:<secret>:<algorithm>:<nonce>:<offset>, where <how> is
// oauth-query, oauth-header or oauth-wrong (a signature that does not
// match), the timestamp `time() + <offset>`; oauth-part:<key> gives the key
// alone.

[ , $scheme, $home, $method, $path, $body, $auth ] = $argv;
$time   = time();
$header = '-';
$enc    = static function ( $value ) {
	return str_replace( array( '+', '%7E' ), array( ' ', '~' ), rawurlencode( $value ) );
};
[ $how ] = explode( ':', $auth );
if ( 'basic' === $how ) {
	[ , $user, $password ] = explode( ':', $auth, 3 );
	$header                = 'Basic ' . base64_encode( "$user:$password" );
} elseif ( 'oauth-part' === $how ) {
	[ , $key ] = explode( ':', $auth );
	$path     .= ( str_contains( $path, '?' ) ? '&' : '?' ) . 'oauth_consumer_key=' . rawurlencode( $key );
} elseif ( str_starts_with( $how, 'oauth-' ) ) {
	[ , $key, $secret, $algorithm, $nonce, $offset ] = explode( ':', $auth );
	$oauth = array(
		'oauth_consumer_key'     => $key,
		'oauth_nonce'            => $nonce,
		'oauth_signature_method' => $algorithm,
		'oauth_timestamp'        => (string) ( $time + (int) $offset ),
	);
	[ $route, $query ] = array_pad( explode( '?', $path, 2 ), 2, '' );
	parse_str( $query, $get );
	parse_str( '-' === $body ? '' : $body, $post );
	$params = array_merge( $get, $post, $oauth );
	uksort( $params, 'strcmp' );
	$pairs = array();
	foreach ( $params as $name => $value ) {
		$pairs[] = $enc( $enc( $name ) . '=' . $enc( $value ) );
	}
	// The site's URL with the path past its own, as WooCommerce takes it.
	$url       = "$scheme://" . host_of( $home ) . ( '/' === $route ? '' : '/' . ltrim( $route, '/' ) );
	$base      = strtoupper( $method ) . '&' . rawurlencode( $url ) . '&' . implode( '%26', $pairs );
	$hash      = strtolower( str_replace( 'HMAC-', '', $algorithm ) );
	$signature = base64_encode( hash_hmac( in_array( $hash, array( 'sha1', 'sha256' ), true ) ? $hash : 'sha1', $base, $secret . '&', true ) );
	if ( 'oauth-wrong' === $how ) {
		$signature = base64_encode( 'not the signature' );
	}
	$oauth['oauth_signature'] = $signature;
	if ( 'oauth-header' === $how ) {
		$parts = array();
		foreach ( $oauth as $name => $value ) {
			$parts[] = $name . '="' . rawurlencode( $value ) . '"';
		}
		$header = 'OAuth ' . implode( ', ', $parts );
	} else {
		$path .= ( str_contains( $path, '?' ) ? '&' : '?' ) . http_build_query( $oauth, '', '&', PHP_QUERY_RFC3986 );
	}
}

/** The host and port of a URL. */
function host_of( $url ) {
	$parts = parse_url( $url );
	return $parts['host'] . ( isset( $parts['port'] ) ? ':' . $parts['port'] : '' );
}

echo "$path\t$header\t$time\n";
