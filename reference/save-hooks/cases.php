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
);
