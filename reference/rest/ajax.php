<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// A must-use plugin for reference/rest/ajax.list: the plugin the test
// extension stands in for, which golden.sh copies beside it, loaded as an
// active plugin is, and the tests' auth salt.
require __DIR__ . '/hyscribe-test/hyscribe-test.php';
add_filter(
	'salt',
	function ( $salt, $scheme ) {
		return 'auth' === $scheme ? 'AUTH_KEYAUTH_SALT' : $salt;
	},
	10,
	2
);
