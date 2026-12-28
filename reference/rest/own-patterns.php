<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// A must-use plugin for reference/rest/own-patterns.list: the plugin the test
// extension stands in for, whose `patterns` state (own-patterns.sql)
// registers block patterns and categories and takes some of core's out; no
// patterns of wordpress.org, as HyScribe asks it for none.
require __DIR__ . '/hyscribe-test/hyscribe-test.php';
add_filter( 'should_load_remote_block_patterns', '__return_false' );
