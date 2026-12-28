<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// A must-use plugin for reference/rest/part-areas-unsaved.list: the plugin the test
// extension stands in for, in the state that registers template part areas.
require __DIR__ . '/hyscribe-test/hyscribe-test.php';
add_filter( 'pre_option_ext_hooks', fn() => 'areas' );
