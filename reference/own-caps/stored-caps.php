<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// A must-use plugin for reference/own-caps/golden.sh: the capabilities of the
// tickets count only where the user's stored ones have them.
add_filter(
	'user_has_cap',
	function ( $allcaps, $caps, $args, $user ) {
		foreach ( array_keys( $allcaps ) as $cap ) {
			if ( str_ends_with( $cap, '_tickets' ) && empty( $user->allcaps[ $cap ] ) ) {
				unset( $allcaps[ $cap ] );
			}
		}
		return $allcaps;
	},
	20,
	4
);
