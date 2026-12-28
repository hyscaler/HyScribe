<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// What WP_Theme_JSON::resolve_variables() makes of a style, for each text
// below and the values it is given:
//   text<TAB>result, both as JSON
//   docker exec -i hyscribe-default-install-php php /dev/stdin \
//     < reference/theme-json/variables-golden.php \
//     > crates/hyscribe-theme-json/tests/golden/variables.tsv
// Only reads.
require '/var/www/html/wp-load.php';

$values = array(
	'var(--a)'   => '#aaa',
	'var(--b)'   => 'var(--a)',
	'var(--n)'   => 12,
	'var()'      => 'none',
	'--a'        => 'bare',
	'var(--c d)' => 'spaced',
);
$texts  = array(
	'var(--a)', 'var(--b)', 'var(--n)', 'var(--gone)', 'var()', 'var(', 'var(--a', 'a var(--a) b var(--a)',
	'var(--a) var(--gone) var(--b)', 'calc(var(--a))', 'calc(var(--a) + 1px)', 'calc(1px + var(--a))',
	'var(--gone, red)', 'var(--gone,red)', 'var(--a, red) red', 'var(--gone, --a)', 'var(--gone, var(--a))',
	'var(--gone, var(--a), 1)', 'var(--gone,  red)', "var(--gone,\tred)", 'var(--gone, a b)', 'var(--a ,red)',
	'var(--c d)', 'var(--c d) x)', 'color-mix(in srgb, var(--a) 85%, transparent)', 'var(--a)var(--b)',
	'var(--a);var(--b) var(--n)', 'xvar(--a)y', 'var(--a,)', 'var(--gone, )', 'var((--a))', 'var(var(--a))',
	'rgb(1,2,3)', '0', '', 'var(--é, red)', 'linear-gradient(var(--a),var(--b))', "var(--a)\nvar(--b)",
	"var(--a)\u{a0}x)", 'var(--gone, var(--gone, var(--a)))',
);
$convert = new ReflectionMethod( 'WP_Theme_JSON', 'convert_variables_to_value' );
$flags   = JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE;
foreach ( $texts as $text ) {
	$made = $convert->invoke( null, array( 'in' => array( 'x' => $text ), 'n' => 3 ), $values );
	echo json_encode( $text, $flags ), "\t", json_encode( $made['in']['x'], $flags ), "\n";
}
