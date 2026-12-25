<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// A must-use plugin for reference/rest/own-posts.list: registers post types
// of an extension (a ticket with capabilities of its own, supporting most
// features, with a taxonomy; a note supporting a
// title only, with core's capabilities; one not in REST) on init, and gives
// holders of manage_options the ticket capabilities, as the plugin the test
// extension stands in for does. Writes nothing.
add_action(
	'init',
	function () {
		register_taxonomy(
			'ext_ticket_kind',
			array( 'ext_ticket' ),
			array(
				'labels'       => array(
					'name'          => 'Kinds',
					'singular_name' => 'Kind',
				),
				'capabilities' => array( 'assign_terms' => 'ext_none_cap' ),
				'show_in_rest' => true,
			)
		);
		register_post_type(
			'ext_ticket',
			array(
				'labels'          => array(
					'name'          => 'Tickets',
					'singular_name' => 'Ticket',
				),
				'public'          => true,
				'show_in_rest'    => true,
				'rest_base'       => 'ext-tickets',
				'capability_type' => array( 'ticket', 'tickets' ),
				'map_meta_cap'    => true,
				'supports'        => array( 'title', 'editor', 'excerpt', 'author', 'custom-fields', 'revisions', 'comments', 'thumbnail' ),
				'taxonomies'      => array( 'ext_ticket_kind' ),
			)
		);
		register_post_type(
			'ext_note',
			array(
				'public'       => true,
				'show_in_rest' => true,
				'supports'     => array( 'title' ),
			)
		);
		register_post_type(
			'ext_fields',
			array(
				'public'       => true,
				'show_in_rest' => true,
				'supports'     => array( 'title', 'custom-fields' ),
			)
		);
		register_post_type(
			'ext_private',
			array(
				'public'       => false,
				'show_ui'      => true,
				'show_in_rest' => true,
				'supports'     => array( 'title' ),
			)
		);
		register_post_type(
			'ext_hidden',
			array(
				'public'       => true,
				'show_in_rest' => false,
			)
		);
		foreach ( array( 'ext_ticket', 'ext_note' ) as $type ) {
			register_post_meta(
				$type,
				'ext_priority',
				array(
					'type'         => 'string',
					'single'       => true,
					'show_in_rest' => true,
				)
			);
		}
		register_post_meta(
			'ext_ticket',
			'ext_labels',
			array(
				'type'         => 'string',
				'single'       => false,
				'show_in_rest' => true,
			)
		);
		register_post_meta(
			'ext_ticket',
			'ext_count',
			array(
				'type'         => 'integer',
				'single'       => true,
				'default'      => 3,
				'show_in_rest' => true,
			)
		);
		register_post_meta(
			'ext_ticket',
			'_ext_secret',
			array(
				'type'         => 'string',
				'single'       => true,
				'show_in_rest' => true,
			)
		);
		register_post_meta(
			'ext_ticket',
			'ext_unshown',
			array(
				'type'   => 'string',
				'single' => true,
			)
		);
	}
);
add_filter(
	'user_has_cap',
	function ( $allcaps ) {
		if ( ! empty( $allcaps['manage_options'] ) ) {
			foreach ( array( 'edit_tickets', 'edit_others_tickets', 'delete_tickets', 'publish_tickets', 'read_private_tickets', 'delete_private_tickets', 'delete_published_tickets', 'delete_others_tickets', 'edit_private_tickets', 'edit_published_tickets' ) as $cap ) {
				$allcaps[ $cap ] = true;
			}
		}
		return $allcaps;
	}
);
