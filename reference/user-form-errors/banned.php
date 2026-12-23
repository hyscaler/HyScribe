<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// A must-use plugin for reference/user-form-errors/golden.sh: in the
// `banned` variant the site bans the logins `Banned` and `editor1` through
// illegal_user_logins, whatever their case.
if ( 'banned' === ( $_COOKIE['hyscribe_variant'] ?? '' ) ) {
	add_filter(
		'illegal_user_logins',
		function () {
			return array( 'banned', 'EDITOR1' );
		}
	);
}
