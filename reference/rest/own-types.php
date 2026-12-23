<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// A must-use plugin for reference/rest/own-types.list: registers custom post
// types and taxonomies on init (flat, hierarchical, custom capabilities,
// custom REST base and namespace, cross-associated with core objects, and
// unexposed) for golden.sh to record from PHP. Writes nothing.
add_action(
	'init',
	function () {
		register_post_type(
			'ext_book',
			array(
				'show_in_rest'   => true,
				'public'         => true,
				'label'          => 'Books',
				'labels'         => array( 'singular_name' => 'Book' ),
				'description'    => 'Shelf books.',
				'has_archive'    => 'books',
				'menu_icon'      => 'dashicons-book',
				'supports'       => array( 'title', 'editor', 'excerpt' ),
				'taxonomies'     => array( 'category' ),
				'rest_base'      => 'books',
				'rest_namespace' => 'shop/v1',
				'template'       => array( array( 'core/paragraph' ) ),
				'template_lock'  => 'all',
			)
		);
		register_post_type(
			'ext_page',
			array(
				'show_in_rest'    => true,
				'hierarchical'    => true,
				'capability_type' => 'page',
				'supports'        => array(),
			)
		);
		register_post_type(
			'ext_admin',
			array(
				'show_in_rest'    => true,
				'capability_type' => 'product',
				'capabilities'    => array( 'edit_posts' => 'manage_options' ),
				'supports'        => false,
			)
		);
		register_post_type(
			'ext_open',
			array(
				'show_in_rest' => true,
				'capabilities' => array( 'edit_posts' => 'read' ),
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
		// A capability a type maps to its own `edit_post` needs a post, so the
		// collection checks that name it deny; unmapped, the same name is an
		// ordinary capability. The administrator is granted both below.
		register_post_type(
			'ext_mapped',
			array(
				'show_in_rest'    => true,
				'capability_type' => 'mapped',
				'map_meta_cap'    => true,
				'capabilities'    => array( 'edit_posts' => 'edit_mapped' ),
				'supports'        => array( 'title' ),
			)
		);
		register_post_type(
			'ext_unmapped',
			array(
				'show_in_rest'    => true,
				'capability_type' => 'unmapped',
				'map_meta_cap'    => false,
				'capabilities'    => array( 'edit_posts' => 'edit_unmapped' ),
				'supports'        => array( 'title' ),
			)
		);
		// Everyone exists, a visitor too.
		register_post_type(
			'ext_exist',
			array(
				'show_in_rest' => true,
				'capabilities' => array( 'edit_posts' => 'exist' ),
				'supports'     => array( 'title' ),
			)
		);
		// A name is cleaned with sanitize_key(): this one is `extbook`.
		register_post_type(
			'Ext.Book',
			array(
				'show_in_rest' => true,
				'supports'     => array( 'title' ),
			)
		);
		register_taxonomy(
			'ext_mapped_tax',
			array( 'ext_mapped' ),
			array(
				'show_in_rest' => true,
				'capabilities' => array( 'assign_terms' => 'edit_mapped' ),
			)
		);
		register_taxonomy(
			'ext_unmapped_tax',
			array( 'ext_unmapped' ),
			array(
				'show_in_rest' => true,
				'capabilities' => array( 'assign_terms' => 'edit_unmapped' ),
			)
		);
		register_taxonomy(
			'ext_exist_tax',
			array( 'ext_exist' ),
			array(
				'show_in_rest' => true,
				'capabilities' => array( 'assign_terms' => 'exist' ),
			)
		);
		register_taxonomy(
			'ext_genre',
			array( 'ext_book', 'post' ),
			array(
				'show_in_rest'      => true,
				'hierarchical'      => true,
				'label'             => 'Genres',
				'labels'            => array( 'singular_name' => 'Genre' ),
				'description'       => 'Book genres.',
				'rest_base'         => 'genres',
				'rest_namespace'    => 'shop/v1',
				'show_admin_column' => true,
			)
		);
		register_taxonomy(
			'ext_tag',
			array( 'ext_open' ),
			array(
				'show_in_rest' => true,
				'capabilities' => array( 'assign_terms' => 'read' ),
				'helps'        => 'Comma separated.',
				'no_tagcloud'  => 'No tags yet.',
			)
		);
		register_taxonomy(
			'ext_admin_tax',
			array( 'ext_admin' ),
			array(
				'show_in_rest'   => true,
				'public'         => false,
				'show_ui'        => true,
				'capabilities'   => array( 'assign_terms' => 'manage_options' ),
				'rest_namespace' => '',
			)
		);
		register_taxonomy(
			'ext_secret',
			array( 'ext_book', 'post' ),
			array(
				'public'       => true,
				'show_in_rest' => false,
			)
		);
	}
);
add_filter(
	'user_has_cap',
	function ( $allcaps, $caps, $args, $user ) {
		if ( 1 === (int) $user->ID ) {
			$allcaps['edit_mapped']   = true;
			$allcaps['edit_unmapped'] = true;
		}
		return $allcaps;
	},
	10,
	4
);
