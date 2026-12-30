<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// Oracle for hyscribe-render's layout support, apart from layout.tsv: grid
// values and layout sizes of other types than numbers and strings, and the
// blockGap of a registered block style variation over a user's global
// styles. Each line is
//   hex(name)<TAB>hex(attrs JSON)<TAB>hex(parentLayout JSON)<TAB>hex(content)<TAB>hex(result)<TAB>hex(block supports CSS)
// Read only.

require '/var/www/html/wp-load.php';

register_block_style( 'core/group', array( 'name' => 'airy' ) );
register_block_style( 'core/group', array( 'name' => 'plain' ) );
add_filter(
	'wp_theme_json_data_user',
	static fn( $data ) => $data->update_with(
		array(
			'version' => 3,
			'styles'  => array(
				'spacing' => array( 'blockGap' => '7px' ),
				'blocks'  => array(
					'core/group' => array(
						'spacing'    => array( 'blockGap' => '5px' ),
						'variations' => array(
							'airy'  => array( 'spacing' => array( 'blockGap' => '3px' ) ),
							'plain' => array( 'spacing' => array( 'blockGap' => 'bad(' ) ),
						),
					),
				),
			),
		)
	)
);

function layout_case( $block, $parent_layout ) {
	if ( null !== $parent_layout ) {
		$block['parentLayout'] = $parent_layout;
	}
	WP_Style_Engine_CSS_Rules_Store::remove_all_stores();
	$content = $block['innerHTML'];
	$result  = wp_render_layout_support_flag( $content, $block );
	$css     = wp_style_engine_get_stylesheet_from_context( 'block-supports', array( 'prettify' => false ) );
	echo bin2hex( $block['blockName'] ), "\t", bin2hex( wp_json_encode( (object) $block['attrs'] ) ), "\t", bin2hex( wp_json_encode( $parent_layout ) ), "\t", bin2hex( $content ), "\t", bin2hex( $result ), "\t", bin2hex( $css ), "\n";
}

$grids = array(
	'{"type":"grid","columnCount":"3","rowCount":"2"}',
	'{"type":"grid","columnCount":" 2.9 ","rowCount":3.7}',
	'{"type":"grid","columnCount":"2px","rowCount":5}',
	'{"type":"grid","columnCount":true,"rowCount":5}',
	'{"type":"grid","columnCount":[],"rowCount":5}',
	'{"type":"grid","columnCount":"0","minimumColumnWidth":"12rem"}',
	'{"type":"grid","columnCount":2,"rowCount":"x"}',
	'{"type":"constrained","contentSize":12,"wideSize":true,"justifyContent":[]}',
	'{"type":"constrained","contentSize":"600px","justifyContent":5}',
	'{"type":"flex","orientation":true,"justifyContent":42}',
);
foreach ( $grids as $layout ) {
	layout_case( parse_blocks( '<!-- wp:group {"layout":' . $layout . '} --><div class="wp-block-group"><!-- wp:paragraph --><p>x</p><!-- /wp:paragraph --></div><!-- /wp:group -->' )[0], null );
}
$children = array(
	'{"columnStart":"2","columnSpan":"3","rowStart":"1","rowSpan":"2"}',
	'{"columnSpan":"2px","columnStart":0.9,"rowStart":true,"rowSpan":[]}',
	'{"columnStart":"2e0","columnSpan":3.7,"rowStart":-2.5,"rowSpan":"4.2"}',
	'{"rowSpan":"4.2","rowStart":"0.1"}',
);
foreach ( $children as $child ) {
	foreach ( array( null, array( 'type' => 'grid', 'minimumColumnWidth' => '10rem' ) ) as $parent ) {
		layout_case( parse_blocks( '<!-- wp:paragraph {"style":{"layout":' . $child . '}} --><p>x</p><!-- /wp:paragraph -->' )[0], $parent );
	}
}
foreach ( array( '', 'is-style-airy', 'is-style-plain', 'is-style-nope is-style-airy', 'is-style-default', 'x is-style-plain is-style-airy' ) as $class ) {
	foreach ( array( 'flex', 'grid' ) as $type ) {
		$attrs = array( 'className' => $class, 'layout' => array( 'type' => $type ) );
		layout_case( parse_blocks( '<!-- wp:group ' . wp_json_encode( $attrs ) . ' --><div class="wp-block-group"><!-- wp:paragraph --><p>x</p><!-- /wp:paragraph --></div><!-- /wp:group -->' )[0], null );
	}
}
