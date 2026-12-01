<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// Records $wpdb->prepare() for the cases below as
// crates/hyscribe-sqlcheck/tests/golden/prepare.tsv:
//   name<TAB>hex query<TAB>hex serialize( args )<TAB>hex result, or `null`
// `null` where prepare() answers null or '' (its errors). Run in the PHP
// container over a fresh db.sh up; only reads (the connection escapes):
//   docker exec -i hyscribe-default-install-php php /dev/stdin < reference/db/prepare-golden.php > crates/hyscribe-sqlcheck/tests/golden/prepare.tsv
require '/var/www/html/wp-load.php';
ini_set( 'display_errors', '0' );
global $wpdb;

$where = 'SELECT a FROM wp_log WHERE a = ';
$cases = array(
	array( 's', $where . '%s', array( 'x' ) ),
	array( 's-single-quoted', $where . "'%s'", array( 'x' ) ),
	array( 's-double-quoted', $where . '"%s"', array( 'x' ) ),
	array( 's-quotes-in-value', $where . '%s', array( "O'Reilly \"x\" \\ \0 \n\r \x1a" ) ),
	array( 's-unicode', $where . '%s', array( "é ✓ \u{1D11E}" ) ),
	array( 's-int', $where . '%s', array( 5 ) ),
	array( 's-float', $where . '%s', array( 0.1 + 0.2 ) ),
	array( 's-float-big', $where . '%s', array( 1e25 ) ),
	array( 's-true', $where . '%s', array( true ) ),
	array( 's-false', $where . '%s', array( false ) ),
	array( 's-null', $where . '%s', array( null ) ),
	array( 's-in-backticks', 'SELECT `%s` FROM wp_log', array( 'a' ) ),
	array( 's-inside-literal', "SELECT 'a %s b'", array( 'x' ) ),
	array( 'd', $where . '%d', array( '12abc' ) ),
	array( 'd-int', $where . '%d', array( 5 ) ),
	array( 'd-negative', $where . '%d', array( '-7' ) ),
	array( 'd-float', $where . '%d', array( 3.9 ) ),
	array( 'd-float-huge', $where . '%d', array( 1e30 ) ),
	array( 'd-space', $where . '%d', array( ' 12' ) ),
	array( 'd-newline', $where . '%d', array( "\n12" ) ),
	array( 'd-exponent', $where . '%d', array( '1e3' ) ),
	array( 'd-huge', $where . '%d', array( '99999999999999999999' ) ),
	array( 'd-null', $where . '%d', array( null ) ),
	array( 'd-true', $where . '%d', array( true ) ),
	array( 'd-quoted', "SELECT '%d'", array( 5 ) ),
	array( 'd-after-minus', 'SELECT 5-%d', array( -3 ) ),
	array( 'f', $where . '%f', array( 1.5 ) ),
	array( 'F-string', $where . '%F', array( '2.25abc' ) ),
	array( 'f-negative', $where . '%f', array( -1.5 ) ),
	array( 'f-negative-zero', $where . '%f', array( -0.0 ) ),
	array( 'f-big', $where . '%f', array( 1e20 ) ),
	array( 'f-tiny', $where . '%f', array( 0.0000004 ) ),
	array( 'f-exponent-string', $where . '%F', array( '1e3' ) ),
	array( 'f-infinite', $where . '%F', array( INF ) ),
	array( 'i', 'SELECT %i FROM wp_log', array( 'a' ) ),
	array( 'i-table', 'SELECT a FROM %i', array( 'wp_log' ) ),
	array( 'i-int', 'SELECT %i FROM wp_log', array( 5 ) ),
	array( 'i-backtick', 'SELECT %i FROM wp_log', array( 'a`b' ) ),
	array( 'i-quoted', "SELECT '%i'", array( 'a' ) ),
	array( 'i-numbered', 'SELECT %1$i, %2$s FROM wp_log', array( 'a', 'b' ) ),
	array( 'i-and-s', 'SELECT %1$i FROM wp_log WHERE a = %1$s', array( 'a' ) ),
	array( 'like-wrapped', 'SELECT a FROM wp_log WHERE a LIKE %s', array( '%' . $wpdb->esc_like( '50%_off\\' ) . '%' ) ),
	array( 'like-inside-quotes', "SELECT a FROM wp_log WHERE a LIKE '%%%s%%'", array( "it's" ) ),
	array( 'like-percent-literal', "SELECT a FROM wp_log WHERE a LIKE 'x%%'", array() ),
	array( 'numbered', $where . '%1$s', array( 'x' ) ),
	array( 'numbered-quoted', $where . "'%1\$s'", array( 'x' ) ),
	array( 'numbered-reused', $where . "'%1\$s' OR b = '%1\$s'", array( 'x' ) ),
	array( 'numbered-two', $where . "'%2\$s' AND b = %1\$d", array( '5', 'x' ) ),
	array( 'numbered-in-like', "SELECT a FROM wp_log WHERE a LIKE '%%%1\$s%%'", array( 'x' ) ),
	array( 'numbered-and-not', $where . "%2\$d AND b = %s AND c = %s", array( 'x', 3 ) ),
	array( 'more-args', $where . '%s', array( 'x', 'y' ) ),
	array( 'fewer-args', $where . '%s AND b = %s', array( 'x' ) ),
	array( 'no-placeholder', 'SELECT 1', array() ),
	array( 'width', $where . '%5s', array( 'x' ) ),
	array( 'precision', $where . '%.2f', array( 1.234 ) ),
	array( 'flag-plus', $where . '%+d', array( 5 ) ),
	array( 'padding', $where . "'%'x5s'", array( 'y' ) ),
	array( 'unknown-percent', "SELECT 'a%b'", array() ),
	array( 'percent-end', "SELECT 'a%'", array() ),
	array( 'percent-space', "SELECT 'a % b'", array() ),
	array( 'percent-zero-dollar', "SELECT 'a %0\$s'", array() ),
	array( 'escaped-s', "SELECT '%%s'", array() ),
	array( 'four-percents-s', "SELECT '%%%%s'", array( 'x' ) ),
	array( 'three-percents-s', "SELECT '%%%s'", array( 'x' ) ),
	array( 'three-percents-d', 'SELECT %%%d', array( 5 ) ),
	array( 'three-percents-f', "SELECT a FROM wp_log WHERE a LIKE '%%%foo%%'", array() ),
	array( 'four-percents-f', "SELECT a FROM wp_log WHERE a LIKE '%%%%foo'", array() ),
	array( 'five-percents-f', "SELECT a FROM wp_log WHERE a LIKE '%%%%%foo'", array() ),
	array( 'start-percent', '%s', array( 'x' ) ),
	array( 'backslash-before', "SELECT 'a\\%s'", array( "'x" ) ),
	array( 'mixed', 'SELECT a FROM wp_log WHERE a IN (%d, %d, %s) AND b LIKE %s LIMIT %d, %d', array( 1, '2', 'x', '%y%', 0, 10 ) ),
	array( 's-glued', 'SELECT a FROM wp_log WHERE a=%s AND b=%d', array( 'x', 4 ) ),
	array( 's-after-name', 'SELECT a%s FROM wp_log', array( 'x' ) ),
);

foreach ( $cases as $case ) {
	list( $name, $query, $args ) = $case;
	$result = $wpdb->prepare( $query, ...$args );
	$result = ( null === $result || '' === $result ) ? 'null' : bin2hex( $wpdb->remove_placeholder_escape( $result ) );
	echo $name, "\t", bin2hex( $query ), "\t", bin2hex( serialize( $args ) ), "\t", $result, "\n";
}
