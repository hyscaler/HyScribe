<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// Keeps parts of recorded pages: reads a golden TSV whose last field is a
// page in hex and prints each line with that page replaced by its
// fragments, every one from a start marker through the next end marker,
// pair by pair in argument order:
//   php fragments.php <tsv> <start> <end> [<start> <end> ...]
// For screens whose other markup carries the WordPress version.
foreach ( file( $argv[1], FILE_IGNORE_NEW_LINES ) as $line ) {
	$fields = explode( "\t", $line );
	$page   = hex2bin( array_pop( $fields ) );
	$out    = '';
	for ( $i = 2; $i + 1 < $argc; $i += 2 ) {
		$at = 0;
		while ( false !== ( $a = strpos( $page, $argv[ $i ], $at ) ) && false !== ( $b = strpos( $page, $argv[ $i + 1 ], $a ) ) ) {
			$at   = $b + strlen( $argv[ $i + 1 ] );
			$out .= substr( $page, $a, $at - $a );
		}
	}
	$fields[] = bin2hex( $out );
	echo implode( "\t", $fields ), "\n";
}
