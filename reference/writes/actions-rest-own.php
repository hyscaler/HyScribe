<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// The writes of the posts of a type an extension registers through the REST
// API, over the types of the plugin the test extension stands in for in its
// `ext_screens` state: a ticket and its kinds.

$own_send = function ( $method, $route, $body = array(), $query = array() ) {
	$request = new WP_REST_Request( $method, $route );
	$request->set_query_params( $query );
	if ( $body ) {
		$request->set_header( 'Content-Type', 'application/json' );
		$request->set_body( wp_json_encode( $body ) );
	}
	$response = rest_do_request( $request );
	if ( $response->is_error() ) {
		fwrite( STDERR, wp_json_encode( $response->get_data() ) . "\n" );
		exit( 1 );
	}
};

// The types registered, and the ticket 970 of the status `$status` with a
// kind named Red.
$own_ticket = function ( $status ) {
	return function () use ( $status ) {
		require_once __DIR__ . '/plugins/hyscribe-test.php';
		update_option( 'ext_screens', 1 );
		hyscribe_test_screen_types();
		// Core registers it on `init` for the types there are by then.
		register_block_core_footnotes_post_meta();
		wp_insert_post(
			array(
				'import_id'    => 970,
				'post_title'   => 'A ext_ticket',
				'post_content' => 'Its content.',
				'post_status'  => $status,
				'post_type'    => 'ext_ticket',
				'post_author'  => 1,
			)
		);
		$term = wp_insert_term( 'Red', 'ext_ticket_kind' );
		wp_set_object_terms( 970, array( $term['term_id'] ), 'ext_ticket_kind' );
	};
};

$own_write = function ( $status, $method, $route, $body = array(), $query = array(), $marked = false ) use ( $own_send, $own_ticket, $mark_insert_data ) {
	return array(
		'setup'  => $own_ticket( $status ),
		'action' => function () use ( $own_send, $method, $route, $body, $query, $marked, $mark_insert_data ) {
			if ( $marked ) {
				$mark_insert_data();
			}
			if ( isset( $body['ext_ticket_kind'] ) && $body['ext_ticket_kind'] ) {
				$body['ext_ticket_kind'] = array( get_term_by( 'name', 'Red', 'ext_ticket_kind' )->term_id );
			}
			$own_send( $method, "/wp/v2/ext-tickets$route", $body, $query );
		},
	);
};

return array(
	'rest-own-create'         => $own_write(
		'publish',
		'POST',
		'',
		array(
			'title'           => 'A REST ticket',
			'content'         => 'Its text.',
			'excerpt'         => 'Short',
			'status'          => 'publish',
			'comment_status'  => 'closed',
			'date'            => '2026-01-02T03:04:05',
			'ext_ticket_kind' => array( 'Red' ),
			'meta'            => array( 'footnotes' => '[]' ),
		)
	),
	'rest-own-create-draft'   => $own_write( 'publish', 'POST', '', array( 'title' => 'A REST draft', 'slug' => 'a-ext_ticket' ) ),
	'rest-own-create-private' => $own_write( 'publish', 'POST', '', array( 'title' => 'A private ticket', 'status' => 'private' ) ),
	'rest-own-update'         => $own_write( 'publish', 'POST', '/970', array( 'title' => 'Renamed', 'ext_ticket_kind' => array() ) ),
	'rest-own-update-meta'    => $own_write( 'publish', 'POST', '/970', array( 'content' => 'Noted.', 'meta' => array( 'footnotes' => '[]' ) ) ),
	// The same with a `wp_insert_post_data` callback.
	'rest-own-create-data'    => $own_write( 'publish', 'POST', '', array( 'title' => 'A "REST" draft' ), array(), true ),
	'rest-own-update-data'    => $own_write( 'publish', 'POST', '/970', array( 'title' => 'Renamed' ), array(), true ),
	'rest-own-meta-data'      => $own_write( 'publish', 'POST', '/970', array( 'content' => 'Noted.', 'meta' => array( 'footnotes' => '[]' ) ), array(), true ),
	'rest-own-trash-data'     => $own_write( 'publish', 'DELETE', '/970', array(), array(), true ),
	'rest-own-publish'        => $own_write( 'draft', 'PATCH', '/970', array( 'status' => 'publish' ) ),
	'rest-own-schedule'       => $own_write( 'draft', 'POST', '/970', array( 'status' => 'publish', 'date' => '2030-01-02T03:04:05' ) ),
	'rest-own-create-future'  => $own_write( 'publish', 'POST', '', array( 'title' => 'A later ticket', 'status' => 'future', 'date' => '2030-01-02T03:04:05' ) ),
	'rest-own-trash'          => $own_write( 'publish', 'DELETE', '/970' ),
	'rest-own-delete'         => $own_write( 'publish', 'DELETE', '/970', array(), array( 'force' => 'true' ) ),
	'rest-own-autosave'       => $own_write( 'publish', 'POST', '/970/autosaves', array( 'title' => 'Autosaved', 'content' => 'Its content, later.' ) ),
	'rest-own-autosave-draft' => $own_write( 'draft', 'POST', '/970/autosaves', array( 'title' => 'Autosaved', 'content' => 'Its content, later.' ) ),
);
