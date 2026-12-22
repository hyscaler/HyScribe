<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// A must-use plugin for reference/rest/batch-extension.list: the plugin the test
// extension stands in for, which golden.sh copies beside it, loaded as an
// active plugin is, so its REST routes are registered; wp_mail() succeeds
// without sending, as the tests' transport does.
require __DIR__ . '/hyscribe-test/hyscribe-test.php';
add_filter( 'pre_wp_mail', '__return_true' );
// The client the tests serve, where Docker's gateway connects.
$_SERVER['REMOTE_ADDR'] = '127.0.0.1';
