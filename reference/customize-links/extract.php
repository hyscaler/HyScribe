<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// What a page links the Customizer with, for reference/customize-links/golden.sh:
// php extract.php <page> prints, tab separated and in hex, the Appearance
// menu, its commands in the command palette and the toolbar's Customize node,
// each empty where the page has none.
$page = file_get_contents( $argv[1] );
$cut  = function ( $start, $end ) use ( $page ) {
	$from = strpos( $page, $start );
	return false === $from ? '' : bin2hex( substr( $page, $from, strpos( $page, $end, $from ) + strlen( $end ) - $from ) );
};
preg_match_all( '/\{"label":"Appearance[^}]*\}/', $page, $commands );
echo $cut( "id=\"menu-appearance\">", '</ul></li>' ), "\t", bin2hex( implode( ',', $commands[0] ) ), "\t", $cut( "<li role='group' id='wp-admin-bar-customize'", '</li>' ), "\n";
