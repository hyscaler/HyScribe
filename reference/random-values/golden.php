<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// Oracle for the shapes of WordPress's random values: what
// wp_generate_password(), wp_rand() and wp_generate_uuid4() draw from, by
// many draws of each in the oracle's PHP. Lines are
//   password <TAB> special <TAB> extra <TAB> length <TAB> hex(the characters seen, sorted)
//   rand <TAB> min <TAB> max <TAB> the lowest drawn <TAB> the highest drawn
//   uuid <TAB> position <TAB> the characters seen there, sorted
//   php golden.php <wordpress> > crates/hyscribe-auth/tests/golden/random.tsv
//   (reference/random-values/golden.sh runs it in the oracle's image)

define( 'ABSPATH', rtrim( $argv[1], '/' ) . '/' );
define( 'WPINC', 'wp-includes' );
require ABSPATH . WPINC . '/load.php';
require ABSPATH . WPINC . '/plugin.php';
require ABSPATH . WPINC . '/pluggable.php';
require ABSPATH . WPINC . '/functions.php';

$seen = function ( $text ) {
	$chars = array_unique( str_split( $text ) );
	sort( $chars, SORT_STRING );
	return implode( '', $chars );
};

foreach ( array( array( false, false ), array( true, false ), array( false, true ), array( true, true ) ) as list( $special, $extra ) ) {
	foreach ( array( 0, 12, 20000 ) as $length ) {
		$password = wp_generate_password( $length, $special, $extra );
		$shown    = 20000 === $length ? bin2hex( $seen( $password ) ) : '-';
		printf( "password\t%d\t%d\t%d\t%s\n", $special, $extra, strlen( $password ), $shown );
	}
}

foreach ( array( array( 0, 0 ), array( 5, 5 ), array( 3, 1 ), array( -5, -3 ), array( -2, 2 ), array( 0, 9 ) ) as list( $min, $max ) ) {
	$drawn = array();
	for ( $i = 0; $i < 2000; $i++ ) {
		$drawn[] = wp_rand( $min, $max );
	}
	printf( "rand\t%d\t%d\t%d\t%d\n", $min, $max, min( $drawn ), max( $drawn ) );
}

$positions = array();
for ( $i = 0; $i < 4000; $i++ ) {
	foreach ( str_split( wp_generate_uuid4() ) as $at => $char ) {
		$positions[ $at ][] = $char;
	}
}
foreach ( $positions as $at => $chars ) {
	printf( "uuid\t%d\t%s\n", $at, $seen( implode( '', $chars ) ) );
}
