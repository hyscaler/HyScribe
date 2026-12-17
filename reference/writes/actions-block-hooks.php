<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// The write oracle's saves of posts whose blocks an extension hooked
// (WC-H61): the posts controller's update_item() with the plugin the test
// extension stands in for in its `blocks` state (reference/plugins/hyscribe-test,
// its block types hooked after `core/post-title` and last in `core/post-content`),
// where `update_ignored_hooked_blocks_postmeta()` stores the meta
// `_wp_ignored_hooked_blocks` and the anchors' `ignoredHookedBlocks`; and a
// save with no plugin of a post that has the meta, which writes it again.

$hooks_state = function ( $ignored, $on ) {
	return function () use ( $ignored, $on ) {
		if ( null !== $ignored ) {
			update_post_meta( 1, '_wp_ignored_hooked_blocks', wp_slash( $ignored ) );
		}
		if ( $on ) {
			update_option( 'ext_hooks', 'blocks' );
		}
	};
};

$hooks_save = function ( $on, $content ) {
	return function () use ( $on, $content ) {
		if ( $on ) {
			include_once __DIR__ . '/plugins/hyscribe-test.php';
		}
		$request = new WP_REST_Request( 'POST', '/wp/v2/posts/1' );
		$request->set_header( 'Content-Type', 'application/json' );
		$request->set_body( wp_json_encode( array( 'content' => $content ) ) );
		$response = rest_do_request( $request );
		if ( $response->is_error() ) {
			fwrite( STDERR, wp_json_encode( $response->get_data() ) . "\n" );
			exit( 1 );
		}
	};
};

$hooks_content = "<!-- wp:post-title /-->\n\n<!-- wp:paragraph -->\n<p>Hooked</p>\n<!-- /wp:paragraph -->";

return array(
	'rest-posts-update-hooked'          => array(
		'setup'  => $hooks_state( null, true ),
		'action' => $hooks_save( true, $hooks_content ),
	),
	'rest-posts-update-hooked-existing' => array(
		'setup'  => $hooks_state( '["hyscribe-test\/other"]', true ),
		'action' => $hooks_save( true, $hooks_content ),
	),
	'rest-posts-update-ignored-kept'    => array(
		'setup'  => $hooks_state( '["hyscribe-test\/hooked"]', false ),
		'action' => $hooks_save( false, $hooks_content ),
	),
);
