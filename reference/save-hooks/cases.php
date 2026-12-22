<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// The writes whose save actions run.php records, each as WordPress's own
// function the matching HyScribe write ports: an optional `setup`, whose
// actions are not recorded, then the `action`.

return array(
	'post-insert-draft'   => array(
		'action' => fn() => wp_insert_post(
			array(
				'post_title'   => 'Draft',
				'post_content' => 'Text',
			)
		),
	),
	'post-insert-publish' => array(
		'action' => fn() => wp_insert_post(
			array(
				'post_title'   => 'Published',
				'post_content' => 'Text',
				'post_status'  => 'publish',
			)
		),
	),
	'page-insert-publish' => array(
		'action' => fn() => wp_insert_post(
			array(
				'post_type'    => 'page',
				'post_title'   => 'Page',
				'post_content' => 'Text',
				'post_status'  => 'publish',
			)
		),
	),
	'post-insert-meta'    => array(
		'action' => fn() => wp_insert_post(
			array(
				'post_title'  => 'Meta',
				'post_status' => 'publish',
				'meta_input'  => array( '_ext' => 'v' ),
			)
		),
	),
	'post-update'         => array(
		'action' => fn() => wp_update_post(
			array(
				'ID'         => 1,
				'post_title' => 'Changed',
			)
		),
	),
	'post-update-quiet'   => array(
		'action' => function () {
			$before = get_post( 1 );
			wp_update_post(
				array(
					'ID'         => 1,
					'post_title' => 'Quiet',
				),
				false,
				false
			);
			update_post_meta( 1, '_ext', 'v' );
			wp_after_insert_post( 1, true, $before );
		},
	),
	'post-publish-draft'  => array(
		'setup'  => fn() => wp_insert_post( array( 'post_title' => 'Draft' ) ),
		'action' => fn( $id ) => wp_update_post(
			array(
				'ID'          => $id,
				'post_status' => 'publish',
			)
		),
	),
	'page-trash'          => array(
		'action' => fn() => wp_trash_post( 2 ),
	),
	'page-untrash'        => array(
		'setup'  => fn() => wp_trash_post( 2 ),
		'action' => fn() => wp_untrash_post( 2 ),
	),
	'page-delete'         => array(
		'action' => fn() => wp_delete_post( 2, true ),
	),
	'post-trash'          => array(
		'action' => fn() => wp_trash_post( 1 ),
	),
	'post-delete'         => array(
		'action' => fn() => wp_delete_post( 1, true ),
	),
	'page-delete-children' => array(
		'setup'  => fn() => wp_insert_post(
			array(
				'post_type'   => 'page',
				'post_title'  => 'Child',
				'post_parent' => 2,
				'post_status' => 'publish',
			)
		),
		'action' => fn() => wp_delete_post( 2, true ),
	),
	'post-delete-revisions' => array(
		'setup'  => fn() => wp_update_post(
			array(
				'ID'           => 1,
				'post_content' => 'Changed',
			)
		),
		'action' => fn() => wp_delete_post( 1, true ),
	),
	'post-publish-future' => array(
		'setup'  => fn() => wp_insert_post(
			array(
				'post_title'  => 'Future',
				'post_status' => 'future',
				'post_date'   => '2099-01-01 00:00:00',
			)
		),
		'action' => fn( $id ) => wp_publish_post( $id ),
	),
	'post-delete-trashed' => array(
		'setup'  => fn() => wp_trash_post( 1 ),
		'action' => fn() => wp_delete_post( 1, true ),
	),
	'post-format'         => array(
		'action' => fn() => set_post_format( 1, 'aside' ),
	),
	'post-stick'          => array(
		'action' => fn() => stick_post( 1 ),
	),
	'post-insert-tags'      => array(
		'action' => fn() => wp_insert_post(
			array(
				'post_title'  => 'Tagged',
				'post_status' => 'publish',
				'tax_input'   => array( 'post_tag' => 'alpha, beta' ),
			)
		),
	),
	'meta-add'              => array(
		'action' => fn() => update_post_meta( 1, '_ext', 'a' ),
	),
	'meta-update'           => array(
		'setup'  => fn() => add_post_meta( 1, '_ext', 'a' ),
		'action' => fn() => update_post_meta( 1, '_ext', 'b' ),
	),
	'meta-update-previous'  => array(
		'setup'  => fn() => add_post_meta( 1, '_ext', 'a' ),
		'action' => fn() => update_post_meta( 1, '_ext', 'b', 'a' ),
	),
	'meta-delete'           => array(
		'setup'  => fn() => add_post_meta( 1, '_ext', 'a' ),
		'action' => fn() => delete_post_meta( 1, '_ext' ),
	),
	'term-meta'             => array(
		'action' => function () {
			update_term_meta( 1, '_ext', 'a' );
			update_term_meta( 1, '_ext', 'b' );
			delete_term_meta( 1, '_ext' );
		},
	),
	'user-meta'             => array(
		'action' => function () {
			update_user_meta( 1, '_ext', 'a' );
			update_user_meta( 1, '_ext', 'b' );
			delete_user_meta( 1, '_ext' );
		},
	),
	'comment-meta'          => array(
		'action' => function () {
			update_comment_meta( 1, '_ext', 'a' );
			update_comment_meta( 1, '_ext', 'b' );
			delete_comment_meta( 1, '_ext' );
		},
	),
	'option-add'            => array(
		'action' => fn() => add_option( 'ext_new', array( 'a' => 1 ) ),
	),
	'option-update'         => array(
		'action' => fn() => update_option( 'blogdescription', 'Changed' ),
	),
	'option-delete'         => array(
		'setup'  => fn() => add_option( 'ext_new', 'v' ),
		'action' => fn() => delete_option( 'ext_new' ),
	),
	'term-insert-category'  => array(
		'action' => fn() => wp_insert_term( 'News', 'category' ),
	),
	'term-insert-tag'       => array(
		'action' => fn() => wp_insert_term( 'Alpha', 'post_tag' ),
	),
	'term-update'           => array(
		'action' => fn() => wp_update_term( 1, 'category', array( 'name' => 'General' ) ),
	),
	'term-delete'           => array(
		'setup'  => fn() => wp_insert_term( 'Alpha', 'post_tag' )['term_id'],
		'action' => fn( $id ) => wp_delete_term( $id, 'post_tag' ),
	),
	'comment-update'        => array(
		'action' => fn() => wp_update_comment(
			array(
				'comment_ID'      => 1,
				'comment_content' => 'Changed',
			)
		),
	),
	'comment-update-status' => array(
		'action' => fn() => wp_update_comment(
			array(
				'comment_ID'       => 1,
				'comment_approved' => '0',
			)
		),
	),
	'comment-hold'          => array(
		'action' => fn() => wp_set_comment_status( 1, 'hold' ),
	),
	'comment-trash'         => array(
		'action' => fn() => wp_trash_comment( 1 ),
	),
	'comment-untrash'       => array(
		'setup'  => fn() => wp_trash_comment( 1 ),
		'action' => fn() => wp_untrash_comment( 1 ),
	),
	'comment-spam'          => array(
		'action' => fn() => wp_spam_comment( 1 ),
	),
	'comment-delete'        => array(
		'action' => fn() => wp_delete_comment( 1, true ),
	),
	'comment-delete-held'   => array(
		'setup'  => fn() => wp_set_comment_status( 1, 'hold' ),
		'action' => fn() => wp_delete_comment( 1, true ),
	),
	'comment-delete-spam'   => array(
		'setup'  => fn() => wp_spam_comment( 1 ),
		'action' => fn() => wp_delete_comment( 1, true ),
	),
	'menu-create'           => array(
		'action' => fn() => wp_create_nav_menu( wp_slash( "It's new" ) ),
	),
	'menu-rename'           => array(
		'setup'  => fn() => wp_create_nav_menu( 'Main' ),
		'action' => fn( $menu ) => wp_update_nav_menu_object( $menu, array( 'menu-name' => 'Renamed' ) ),
	),
	// The items as the Menus screen posts them.
	'menu-item-add'         => array(
		'setup'  => fn() => wp_create_nav_menu( 'Main' ),
		'action' => function ( $menu ) {
			require_once ABSPATH . 'wp-admin/includes/nav-menu.php';
			wp_save_nav_menu_items(
				$menu,
				array(
					-1 => array(
						'menu-item-type'  => 'custom',
						'menu-item-url'   => ' http://example.test/ ',
						'menu-item-title' => wp_slash( "It's a link" ),
					),
				)
			);
		},
	),
	'menu-item-update'      => array(
		'setup'  => function () {
			require_once ABSPATH . 'wp-admin/includes/nav-menu.php';
			$menu = wp_create_nav_menu( 'Main' );
			$link = array(
				'menu-item-type'  => 'custom',
				'menu-item-url'   => ' http://example.test/ ',
				'menu-item-title' => wp_slash( "It's a link" ),
			);
			wp_save_nav_menu_items( $menu, array( -1 => $link ) );
			return $menu;
		},
		'action' => fn( $menu ) => wp_save_nav_menu_items(
			$menu,
			array(
				1000 => array(
					'menu-item-db-id'       => '1000',
					'menu-item-object-id'   => '1000',
					'menu-item-object'      => 'custom',
					'menu-item-parent-id'   => '1000',
					'menu-item-position'    => '3',
					'menu-item-type'        => 'custom',
					'menu-item-title'       => wp_slash( "It's changed" ),
					'menu-item-url'         => 'http://example.test/',
					'menu-item-description' => '',
					'menu-item-attr-title'  => '',
					'menu-item-target'      => '_blank',
					'menu-item-classes'     => 'a b!',
					'menu-item-xfn'         => 'me <x>',
				),
			)
		),
	),
	'menu-page-added'       => array(
		'setup'  => function () {
			$menu = wp_create_nav_menu( 'Main' );
			update_option( 'nav_menu_options', array( 'auto_add' => array( $menu ) ) );
		},
		'action' => fn() => wp_insert_post(
			array(
				'post_type'   => 'page',
				'post_title'  => 'Page',
				'post_status' => 'publish',
			)
		),
	),
	'menu-delete'           => array(
		'setup'  => function () {
			require_once ABSPATH . 'wp-admin/includes/nav-menu.php';
			$menu = wp_create_nav_menu( 'Main' );
			$link = array(
				'menu-item-type'  => 'custom',
				'menu-item-url'   => ' http://example.test/ ',
				'menu-item-title' => wp_slash( "It's a link" ),
			);
			wp_save_nav_menu_items( $menu, array( -1 => $link ) );
			return $menu;
		},
		'action' => fn( $menu ) => wp_delete_nav_menu( $menu ),
	),
);
