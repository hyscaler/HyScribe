<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// The block styles a classic theme registers, with the theme HYSCRIBE_THEME
// names active (reference/themes/theme.php), for
// reference/block-styles/golden.sh:
//   call <TAB> block <TAB> JSON of the properties
//     each register_block_style() call, the theme's own first
//   script <TAB> JSON of the editor's inline script
//   styles <TAB> block <TAB> JSON of its `styles` in wp/v2/block-types
//   layout <TAB> JSON of a block's markup <TAB> JSON of how it renders
require '/var/www/html/wp-load.php';

function hyscribe_call( $block, $properties ) {
	echo 'call', "\t", $block, "\t", wp_json_encode( $properties ), "\n";
}
foreach ( WP_Block_Styles_Registry::get_instance()->get_all_registered() as $block => $styles ) {
	foreach ( $styles as $properties ) {
		hyscribe_call( $block, $properties );
	}
}
$more = array(
	array( 'core/button', array( 'name' => 'hs-plain' ) ),
	array( 'core/button', array( 'name' => 'hs-first', 'label' => 'First "one" <b>&</b>', 'is_default' => true ) ),
	array( 'core/paragraph', array( 'name' => 'hs-lead', 'label' => '' ) ),
	array( 'core/button', array( 'name' => 'hs-plain', 'label' => 'Plain', 'is_default' => false ) ),
	array( 'hs/none', array( 'name' => 'hs-lost', 'label' => 'Lost' ) ),
);
foreach ( $more as list( $block, $properties ) ) {
	hyscribe_call( $block, $properties );
	register_block_style( $block, $properties );
}

enqueue_editor_block_styles_assets();
echo 'script', "\t", wp_json_encode( wp_scripts()->print_inline_script( 'wp-block-styles', 'after', false ) ), "\n";

wp_set_current_user( 1 );
foreach ( array( 'core/button', 'core/paragraph', 'core/image', 'core/code' ) as $block ) {
	$answer = rest_do_request( new WP_REST_Request( 'GET', '/wp/v2/block-types/' . $block ) );
	echo 'styles', "\t", $block, "\t", wp_json_encode( $answer->get_data()['styles'] ), "\n";
}

$layouts = array(
	'<!-- wp:group {"layout":{"type":"constrained"}} --><div class="wp-block-group"><p>a</p></div><!-- /wp:group -->',
	'<!-- wp:group {"layout":{"inherit":true}} --><div class="wp-block-group"><p>a</p></div><!-- /wp:group -->',
	'<!-- wp:group {"layout":{"type":"flex","flexWrap":"nowrap"}} --><div class="wp-block-group"><p>a</p></div><!-- /wp:group -->',
	'<!-- wp:columns --><div class="wp-block-columns"><!-- wp:column --><div class="wp-block-column"><p>a</p></div><!-- /wp:column --></div><!-- /wp:columns -->',
	'<!-- wp:separator {"className":"is-style-wide"} --><hr class="wp-block-separator is-style-wide"/><!-- /wp:separator -->',
);
foreach ( $layouts as $layout ) {
	echo 'layout', "\t", wp_json_encode( $layout ), "\t", wp_json_encode( do_blocks( $layout ) ), "\n";
}
