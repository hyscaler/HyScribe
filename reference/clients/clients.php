<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// A must-use plugin of reference/clients/golden.sh: WooCommerce's REST API
// authentication (`WC_REST_Authentication` of the pinned WooCommerce that
// reference/clients/pin.sh unpacks beside it) without the rest of
// WooCommerce, the two helpers it calls, HTTPS for a request the script
// sends with X-Ext-Https (HyScribe takes it from a site URL that is https,
// which php.sh's constants fix), and the time PHP checks a key at, sent as
// X-Ext-Time.

if ( ! empty( $_SERVER['HTTP_X_EXT_HTTPS'] ) ) {
	$_SERVER['HTTPS'] = 'on';
}

/** `wc_api_hash()`: the hash the keys table keeps of a consumer key. */
function wc_api_hash( $data ) {
	return hash_hmac( 'sha256', $data, 'wc-api' );
}

/** `wc_rest_urlencode_rfc3986()`. */
function wc_rest_urlencode_rfc3986( $value ) {
	if ( is_array( $value ) ) {
		return array_map( 'wc_rest_urlencode_rfc3986', $value );
	}
	return str_replace( array( '+', '%7E' ), array( ' ', '~' ), rawurlencode( $value ) );
}

require __DIR__ . '/hyscribe-clients/class-wc-rest-authentication.php';

add_filter(
	'rest_authentication_errors',
	function ( $result ) {
		header( 'X-Ext-Time: ' . time() );
		return $result;
	},
	7
);
