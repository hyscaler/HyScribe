<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// A must-use plugin for reference/privacy/golden.sh gaps: the export expiry
// the option gaps_expiry gives, and, with gaps_pages set, callbacks before
// and after core's at 10 on the two page filters that put what they were
// given and what they saw into the response.

add_filter(
	'wp_privacy_export_expiration',
	function ( $expiration ) {
		return get_option( 'gaps_expiry' ) ? (int) get_option( 'gaps_expiry' ) : $expiration;
	}
);

foreach ( array( 'wp_privacy_personal_data_export_page' => 7, 'wp_privacy_personal_data_erasure_page' => 6 ) as $hook => $count ) {
	add_filter(
		$hook,
		function ( $response, ...$args ) {
			if ( get_option( 'gaps_pages' ) && is_array( $response ) ) {
				$response['before'] = json_encode( $args );
			}
			return $response;
		},
		9,
		$count
	);
	add_filter(
		$hook,
		function ( $response ) {
			if ( get_option( 'gaps_pages' ) && is_array( $response ) ) {
				$response['after'] = implode( ',', array_keys( $response ) );
			}
			return $response;
		},
		11
	);
}
