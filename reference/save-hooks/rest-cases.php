<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// The REST API's saves of posts, pages, attachments, templates, menu items
// and global styles whose save actions
// run.php records with `rest` as its argument, for where among them
// wp_after_insert_post fires. Uploads go to a folder of their own.

$uploads = __DIR__ . '/uploads';
add_filter(
	'upload_dir',
	fn( $dirs ) => array_merge(
		$dirs,
		array(
			'path'    => $uploads,
			'basedir' => $uploads,
			'subdir'  => '',
		)
	)
);

$send = function ( $route, $params ) {
	$request = new WP_REST_Request( 'POST', "/wp/v2/$route" );
	$request->set_header( 'Content-Type', 'application/json' );
	$request->set_body( wp_json_encode( $params ) );
	$response = rest_do_request( $request );
	if ( $response->is_error() ) {
		fwrite( STDERR, "$route: " . wp_json_encode( $response->get_data() ) . "\n" );
		exit( 1 );
	}
};
$upload = function ( $params ) {
	$request = new WP_REST_Request( 'POST', '/wp/v2/media' );
	$request->set_query_params( $params );
	$request->set_header( 'Content-Type', 'text/plain' );
	$request->set_header( 'Content-Disposition', 'attachment; filename="notes.txt"' );
	$request->set_body( "Plain notes.\n" );
	$response = rest_do_request( $request );
	if ( $response->is_error() ) {
		fwrite( STDERR, 'media: ' . wp_json_encode( $response->get_data() ) . "\n" );
		exit( 1 );
	}
};
$attached = function () {
	$id = wp_insert_attachment(
		array(
			'post_title'     => 'Before',
			'post_mime_type' => 'image/jpeg',
		),
		'before.jpg'
	);
	$meta = array(
		'width'    => 1200,
		'height'   => 800,
		'file'     => 'before.jpg',
		'filesize' => 100,
		'sizes'    => array(),
	);
	wp_update_attachment_metadata( $id, $meta );
	return $id;
};
$linked   = fn() => wp_update_nav_menu_item(
	0,
	0,
	array(
		'menu-item-title'  => 'Before',
		'menu-item-url'    => 'http://example.test/',
		'menu-item-status' => 'publish',
	)
);
$styled   = fn() => WP_Theme_JSON_Resolver::get_user_global_styles_post_id();

return array(
	'post-create'           => array(
		'action' => fn() => $send(
			'posts',
			array(
				'title'      => 'New',
				'status'     => 'publish',
				'categories' => array( 1 ),
				'format'     => 'aside',
				'meta'       => array( 'footnotes' => '[]' ),
			)
		),
	),
	'post-create-title'     => array(
		'action' => fn() => $send( 'posts', array( 'title' => 'New' ) ),
	),
	'page-create'           => array(
		'action' => fn() => $send(
			'pages',
			array(
				'title'    => 'New',
				'template' => 'page-no-title',
			)
		),
	),
	'post-update'           => array(
		'action' => fn() => $send(
			'posts/1',
			array(
				'title'      => 'Changed',
				'categories' => array( 1 ),
				'format'     => 'aside',
				'meta'       => array( 'footnotes' => '[]' ),
			)
		),
	),
	'post-update-terms'     => array(
		'action' => fn() => $send(
			'posts/1',
			array(
				'categories' => array( 1 ),
				'format'     => 'aside',
			)
		),
	),
	'page-update-template'  => array(
		'action' => fn() => $send( 'pages/2', array( 'template' => 'page-no-title' ) ),
	),
	'media-create'          => array(
		'action' => fn() => $upload(
			array(
				'title'    => 'New',
				'alt_text' => 'An alt',
			)
		),
	),
	'media-create-plain'    => array(
		'action' => fn() => $upload( array() ),
	),
	'media-update'          => array(
		'setup'  => $attached,
		'action' => fn( $id ) => $send(
			"media/$id",
			array(
				'title'    => 'After',
				'alt_text' => 'An alt',
			)
		),
	),
	'media-update-title'    => array(
		'setup'  => $attached,
		'action' => fn( $id ) => $send( "media/$id", array( 'title' => 'After' ) ),
	),
	'template-create'       => array(
		'action' => fn() => $send(
			'templates',
			array(
				'slug'    => 'ext-landing',
				'title'   => 'Landing',
				'content' => '<!-- wp:post-title /-->',
			)
		),
	),
	'template-customise'    => array(
		'action' => fn() => $send( 'templates/twentytwentyfive//page', array( 'content' => '<!-- wp:post-title /-->' ) ),
	),
	'template-update'       => array(
		'setup'  => fn() => $send( 'templates/twentytwentyfive//page', array( 'content' => '<!-- wp:post-title /-->' ) ),
		'action' => fn() => $send( 'templates/twentytwentyfive//page', array( 'title' => 'After' ) ),
	),
	'part-create'           => array(
		'action' => fn() => $send(
			'template-parts',
			array(
				'slug'    => 'ext-part',
				'title'   => 'Part',
				'area'    => 'header',
				'content' => '<!-- wp:site-title /-->',
			)
		),
	),
	'menu-item-create'      => array(
		'action' => fn() => $send(
			'menu-items',
			array(
				'title'  => 'Link',
				'url'    => 'http://example.test/',
				'status' => 'publish',
			)
		),
	),
	'menu-item-update'      => array(
		'setup'  => $linked,
		'action' => fn( $id ) => $send( "menu-items/$id", array( 'title' => 'After' ) ),
	),
	'styles-update'         => array(
		'setup'  => $styled,
		'action' => fn( $id ) => $send( "global-styles/$id", array( 'title' => 'After' ) ),
	),
);
