<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// For reference/package-themes/customize-widgets.sh: the salt of HyScribe's
// tests, which signs the Customizer's instances.
add_filter( 'salt', fn( $salt, $scheme ) => 'auth' === $scheme ? 'AUTH_KEYAUTH_SALT' : $salt, 10, 2 );
