<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// Oracle for hyscribe-render's typography render filter:
// wp_render_typography_support() on synthetic blocks: a custom font size made
// fluid in the saved markup (units, spacing around the colon, a semicolon
// or none, the size twice, a size not in the markup, a size fluid cannot
// change), and a block with fit text, which keeps its static size and gets
// the directives. Each line is
//   hex(name)<TAB>hex(attrs JSON)<TAB>hex(content)<TAB>hex(result)
// Run through golden.sh inside the PHP WordPress oracle (Twenty Twenty-Five
// is active, with fluid typography on); nothing is written to the database.

require '/var/www/html/wp-load.php';

function typography_case( $name, $attrs, $content ) {
	$block  = array( 'blockName' => $name, 'attrs' => $attrs, 'innerHTML' => $content, 'innerBlocks' => array(), 'innerContent' => array( $content ) );
	$result = wp_render_typography_support( $content, $block );
	echo bin2hex( $name ), "\t", bin2hex( wp_json_encode( (object) $attrs ) ), "\t", bin2hex( $content ), "\t", bin2hex( $result ), "\n";
}

function size( $size, $more = array() ) {
	return array_merge( array( 'style' => array( 'typography' => array( 'fontSize' => $size ) ) ), $more );
}

$sizes = array( '2.5rem', '40px', '1.5em', '14px', '1rem', '20', 20, 2.5, '0', 0, '', null, 'large', 'var:preset|font-size|large', 'var(--wp--preset--font-size--large)', 'clamp(1rem, 2vw, 3rem)', '3vw', '2.5REM', ' 2rem', '100px', '0.5rem', '999rem', 'a.b' );
foreach ( $sizes as $value ) {
	$text = is_scalar( $value ) ? (string) $value : 'x';
	foreach ( array(
		'<p class="has-x" style="font-size:' . $text . '">a</p>',
		'<h2 style="color:red;font-size: ' . $text . ' ;margin:0">a</h2>',
		'<p style="font-size :' . $text . ';">a</p>',
		'<p style="font-size:' . $text . '">a</p><p style="font-size:' . $text . '">b</p>',
		'<p style="font-size:3rem">a</p>',
		'<p>a</p>',
		'',
	) as $content ) {
		typography_case( 'core/paragraph', size( $value ), $content );
	}
}
typography_case( 'core/paragraph', array(), '<p style="font-size:2.5rem">a</p>' );
typography_case( 'core/paragraph', array( 'style' => array( 'typography' => array() ) ), '<p style="font-size:2.5rem">a</p>' );
typography_case( 'core/paragraph', array( 'style' => array( 'typography' => array( 'fontSize' => array( 'a' ) ) ) ), '<p style="font-size:2.5rem">a</p>' );
typography_case( 'core/missing', size( '2.5rem' ), '<p style="font-size:2.5rem">a</p>' );

foreach ( array( true, 1, 'yes', '0', 0, false, null, array( 'a' ), array() ) as $fit ) {
	foreach ( array(
		'<h2 class="wp-block-heading" style="font-size:2.5rem">Hi</h2>',
		'<h2 data-wp-interactive="x/y" style="font-size:2.5rem">Hi</h2>',
		'<h2 data-wp-interactive>Hi</h2>',
		'Hi',
		'',
		'0',
	) as $content ) {
		typography_case( 'core/heading', size( '2.5rem', array( 'fitText' => $fit ) ), $content );
	}
}
typography_case( 'core/heading', array( 'fitText' => true ), '<h2>Hi</h2>' );
