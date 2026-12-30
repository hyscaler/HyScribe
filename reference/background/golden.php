<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// Oracle for hyscribe-render's background support: wp_render_background_support()
// on synthetic blocks. Each line is
//   hex(name)<TAB>hex(attrs JSON)<TAB>hex(content)<TAB>hex(result)
// Run through golden.sh inside the PHP WordPress oracle; nothing is written
// to the database.

require '/var/www/html/wp-load.php';

function background_case( $name, $attrs, $content ) {
	$block  = array( 'blockName' => $name, 'attrs' => $attrs, 'innerHTML' => $content, 'innerBlocks' => array(), 'innerContent' => array( $content ) );
	$result = wp_render_background_support( $content, $block );
	echo bin2hex( $name ), "\t", bin2hex( wp_json_encode( (object) $attrs ) ), "\t", bin2hex( $content ), "\t", bin2hex( $result ), "\n";
}

$html    = '<div class="wp-block-group"><p>x</p></div>';
$image   = array( 'url' => 'https://example.test/a.jpg' );
$cases   = array(
	array(),
	array( 'style' => array() ),
	array( 'style' => array( 'background' => array() ) ),
	array( 'style' => array( 'background' => 'x' ) ),
	array( 'style' => 'x' ),
	array( 'style' => array( 'background' => array( 'backgroundImage' => $image ) ) ),
	array( 'style' => array( 'background' => array( 'backgroundImage' => $image, 'backgroundSize' => 'contain' ) ) ),
	array( 'style' => array( 'background' => array( 'backgroundImage' => $image, 'backgroundSize' => 'contain', 'backgroundPosition' => '10% 20%' ) ) ),
	array( 'style' => array( 'background' => array( 'backgroundImage' => $image, 'backgroundSize' => 'contain', 'backgroundPosition' => '0' ) ) ),
	array( 'style' => array( 'background' => array( 'backgroundImage' => $image, 'backgroundSize' => 'auto', 'backgroundRepeat' => 'no-repeat', 'backgroundAttachment' => 'fixed', 'backgroundPosition' => '50% 50%' ) ) ),
	array( 'style' => array( 'background' => array( 'backgroundSize' => 'contain', 'backgroundRepeat' => 'repeat', 'backgroundAttachment' => 'scroll', 'backgroundPosition' => 'top' ) ) ),
	array( 'style' => array( 'background' => array( 'backgroundImage' => 'https://example.test/b.png' ) ) ),
	array( 'style' => array( 'background' => array( 'backgroundImage' => 'url(https://example.test/b.png)' ) ) ),
	array( 'style' => array( 'background' => array( 'backgroundImage' => 'none' ) ) ),
	array( 'style' => array( 'background' => array( 'backgroundImage' => array( 'url' => '' ) ) ) ),
	array( 'style' => array( 'background' => array( 'backgroundImage' => array( 'id' => 5 ) ) ) ),
	array( 'style' => array( 'background' => array( 'backgroundImage' => array( 'url' => 'https://example.test/a b.jpg?x=1&y="2"' ) ) ) ),
	array( 'style' => array( 'background' => array( 'backgroundImage' => array( 'url' => "https://example.test/a');color:red;x:url('b" ) ) ) ),
	array( 'style' => array( 'background' => array( 'backgroundImage' => array( 'url' => 'javascript:alert(1)' ) ) ) ),
	array( 'style' => array( 'background' => array( 'backgroundImage' => array( 'url' => 'https://example.test/a.jpg);background:red' ) ) ) ),
	array( 'style' => array( 'background' => array( 'backgroundImage' => array( 'url' => '"><script>alert(1)</script>' ) ) ) ),
	array( 'style' => array( 'background' => array( 'backgroundImage' => array( 'url' => 'expression(alert(1))' ) ) ) ),
	array( 'style' => array( 'background' => array( 'backgroundImage' => array( 'url' => array( 'x' ) ) ) ) ),
	array( 'style' => array( 'background' => array( 'backgroundImage' => 7 ) ) ),
	array( 'style' => array( 'background' => array( 'backgroundImage' => array( 'url' => 5 ) ) ) ),
	array( 'style' => array( 'background' => array( 'backgroundImage' => $image, 'backgroundSize' => 'cover;color:red', 'backgroundPosition' => 'left"><b' ) ) ),
	array( 'style' => array( 'background' => array( 'backgroundImage' => $image, 'backgroundSize' => array( 'x' ), 'backgroundRepeat' => 5 ) ) ),
	array( 'style' => array( 'background' => array( 'gradient' => 'linear-gradient(135deg,#fff 0%,#000 100%)' ) ) ),
	array( 'style' => array( 'background' => array( 'gradient' => 'var:preset|gradient|vivid-red' ) ) ),
	array( 'style' => array( 'background' => array( 'gradient' => 'radial-gradient(red,blue);color:red' ) ) ),
	array( 'style' => array( 'background' => array( 'gradient' => 'url(javascript:alert(1))' ) ) ),
	array( 'style' => array( 'background' => array( 'gradient' => '' ) ) ),
	array( 'style' => array( 'background' => array( 'gradient' => '0' ) ) ),
	array( 'style' => array( 'background' => array( 'gradient' => 'linear-gradient(red,blue)', 'backgroundImage' => $image ) ) ),
	array( 'style' => array( 'background' => array( 'backgroundClip' => 'text' ) ) ),
	array( 'style' => array( 'background' => array( 'backgroundClip' => 'text', 'gradient' => 'linear-gradient(red,blue)' ) ) ),
	array( 'style' => array( 'background' => array( 'backgroundClip' => 'text', 'backgroundImage' => $image ) ) ),
	array( 'style' => array( 'background' => array( 'backgroundClip' => 'border-box', 'gradient' => 'linear-gradient(red,blue)' ) ) ),
	array( 'style' => array( 'background' => array( 'backgroundClip' => 'content-box' ) ) ),
	array( 'style' => array( 'background' => array( 'backgroundClip' => 'x"><b' ) ) ),
	array( 'style' => array( 'background' => array( 'backgroundClip' => array( 'text' ) ) ) ),
	array( 'style' => array( 'background' => array( 'backgroundImage' => $image ) ), 'className' => 'a' ),
	array( 'style' => array( 'background' => array( 'backgroundImage' => $image ), 'color' => array( 'background' => '#fff' ) ) ),
);
$bodies = array(
	$html,
	'<div class="wp-block-group has-background" style="color:red"><p>x</p></div>',
	'<div class="wp-block-group" style="color:red;"><p>x</p></div>',
	'<div class="wp-block-group" style=""><p>x</p></div>',
	'<div class="wp-block-group" style><p>x</p></div>',
	'text only',
	'',
	'<!-- c --><section style="x:y">a</section><div>b</div>',
);
foreach ( $cases as $attrs ) {
	foreach ( array( $bodies[0], $bodies[1] ) as $body ) {
		background_case( 'core/group', $attrs, $body );
	}
	background_case( 'core/heading', $attrs, '<h2 class="wp-block-heading">x</h2>' );
	background_case( 'core/button', $attrs, '<div class="wp-block-button"><a class="wp-block-button__link">x</a></div>' );
	background_case( 'core/separator', $attrs, '<hr class="wp-block-separator"/>' );
}
foreach ( array_slice( $bodies, 2 ) as $body ) {
	background_case( 'core/group', array( 'style' => array( 'background' => array( 'backgroundImage' => $image, 'gradient' => 'linear-gradient(red,blue)' ) ) ), $body );
}
background_case( 'core/search', array( 'style' => array( 'background' => array( 'gradient' => 'linear-gradient(red,blue)' ) ) ), '<form class="wp-block-search"></form>' );
background_case( 'core/post-title', array( 'style' => array( 'background' => array( 'gradient' => 'linear-gradient(red,blue)', 'backgroundSize' => 'contain' ) ) ), '<h2 class="wp-block-post-title">x</h2>' );
background_case( 'core/comments-title', array( 'style' => array( 'background' => array( 'gradient' => 'linear-gradient(red,blue)', 'backgroundImage' => $image ) ) ), '<h2>x</h2>' );
background_case( 'core/does-not-exist', array( 'style' => array( 'background' => array( 'gradient' => 'linear-gradient(red,blue)' ) ) ), '<div>x</div>' );
