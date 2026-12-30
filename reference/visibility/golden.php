<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// Oracle for hyscribe-render's block visibility support:
// wp_render_block_visibility_support() on synthetic blocks: a block hidden
// with false, hidden on some viewports (alone, together, with unknown sizes,
// with other values than false), with images inside, with no markup, and
// blocks that are not registered or do not support it. Each line is
//   hex(name)<TAB>hex(attrs JSON)<TAB>hex(content)<TAB>hex(result)<TAB>hex(block supports CSS)
// Run through golden.sh inside the PHP WordPress oracle; nothing is written
// to the database.

require '/var/www/html/wp-load.php';

function visibility_case( $name, $attrs, $content ) {
	WP_Style_Engine_CSS_Rules_Store::remove_all_stores();
	$block  = array( 'blockName' => $name, 'attrs' => $attrs, 'innerHTML' => $content, 'innerBlocks' => array(), 'innerContent' => array( $content ) );
	$result = wp_render_block_visibility_support( $content, $block );
	$css    = wp_style_engine_get_stylesheet_from_context( 'block-supports', array( 'prettify' => false ) );
	echo bin2hex( $name ), "\t", bin2hex( wp_json_encode( (object) $attrs ) ), "\t", bin2hex( $content ), "\t", bin2hex( $result ), "\t", bin2hex( $css ), "\n";
}

function vis( $value ) {
	return array( 'metadata' => array( 'blockVisibility' => $value ) );
}

$states = array(
	array(),
	array( 'metadata' => array() ),
	array( 'metadata' => 'x' ),
	vis( false ),
	vis( true ),
	vis( null ),
	vis( 'x' ),
	vis( 0 ),
	vis( array() ),
	vis( array( 'viewport' => array() ) ),
	vis( array( 'viewport' => 'x' ) ),
	vis( array( 'viewport' => array( 'mobile' => true ) ) ),
	vis( array( 'viewport' => array( 'mobile' => false ) ) ),
	vis( array( 'viewport' => array( 'tablet' => false ) ) ),
	vis( array( 'viewport' => array( 'desktop' => false ) ) ),
	vis( array( 'viewport' => array( 'mobile' => false, 'tablet' => false ) ) ),
	vis( array( 'viewport' => array( 'tablet' => false, 'mobile' => false, 'desktop' => false ) ) ),
	vis( array( 'viewport' => array( 'desktop' => false, 'mobile' => false ) ) ),
	vis( array( 'viewport' => array( 'mobile' => 0 ) ) ),
	vis( array( 'viewport' => array( 'mobile' => null ) ) ),
	vis( array( 'viewport' => array( 'mobile' => 'false' ) ) ),
	vis( array( 'viewport' => array( 'watch' => false ) ) ),
	vis( array( 'viewport' => array( 'watch' => false, 'tablet' => false ) ) ),
	vis( array( 'viewport' => array( 'Mobile' => false ) ) ),
	vis( array( 'viewport' => array( '@mobile' => false ) ) ),
	vis( array( 'viewport' => array( 0 => false ) ) ),
	vis( array( 'viewport' => array( 'mobile' => false ), 'other' => 1 ) ),
	vis( array( 'other' => array( 'mobile' => false ) ) ),
);
$html = '<div class="wp-block-group"><p>x</p></div>';
foreach ( array( 'core/group', 'core/paragraph', 'core/image', 'core/missing', 'hyscribe/none' ) as $name ) {
	foreach ( $states as $attrs ) {
		visibility_case( $name, $attrs, $html );
	}
}

$images = array(
	'<figure class="wp-block-image"><img src="a.png" alt="" fetchpriority="high" loading="lazy"/></figure>',
	'<div class="wp-block-group"><img src="a"><p><IMG src="b" fetchpriority="low"></p><img src="c" fetchpriority="auto"></div>',
	'<img src="a.png"/>',
	'text <b>before</b> <img src="a"> and after',
	'<div class="a b" data-x="1">x</div>',
	'<div class="wp-block-hidden-mobile">x</div>',
	'<!-- c --><div>x</div>',
	'',
	'0',
	'plain text',
);
$hide = array(
	vis( array( 'viewport' => array( 'mobile' => false ) ) ),
	vis( array( 'viewport' => array( 'tablet' => false, 'mobile' => false ) ) ),
	vis( array( 'viewport' => array( 'desktop' => false ) ) ),
	vis( false ),
);
foreach ( $images as $content ) {
	foreach ( $hide as $attrs ) {
		visibility_case( 'core/group', $attrs, $content );
	}
}
