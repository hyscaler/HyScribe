<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// The writes whose save actions run.php records, each as WordPress's own
// function the matching HyScribe write ports: an optional `setup`, whose
// actions are not recorded, then the `action`.

// The user the user cases add, as `wp_insert_user()` takes it.
$user = static fn() => array(
	'user_pass'  => 'secret',
	'user_login' => 'oracle-a',
	'user_email' => 'oracle-a@example.test',
	'role'       => 'editor',
);

// A visitor's comment, as the comment form's request gives it, `$_SERVER`
// slashed as wp_magic_quotes() leaves it.
$post_comment = function () {
	$_SERVER['REMOTE_ADDR']     = '127.0.0.1';
	$_SERVER['HTTP_USER_AGENT'] = wp_slash( "HyScribe's Test" );
	wp_new_comment(
		wp_slash(
			array(
				'comment_post_ID'      => 1,
				'comment_author'       => "Ann O'Neil",
				'comment_author_email' => 'ann@example.com',
				'comment_author_url'   => '',
				'comment_content'      => 'Great <b>stuff</b>, it\'s "new"',
				'comment_type'         => 'review',
				'comment_parent'       => 0,
				'user_id'              => 0,
			)
		),
		true
	);
};

// `$run` with `$answer` on the filter `$hook`.
$answering = function ( $hook, $answer, $run ) {
	$answer = fn() => $answer;
	add_filter( $hook, $answer );
	$run();
	remove_filter( $hook, $answer );
};

// An attachment's fields, as wp_insert_attachment() takes them.
$attachment = array(
	'post_title'     => 'Picture',
	'post_content'   => 'Text',
	'post_mime_type' => 'image/jpeg',
);

// A post of a type a plugin registered, in a status it registered.
$registered = function ( $shown, $structure ) {
	global $wp_rewrite;
	$kept = array( $wp_rewrite->permalink_structure, $wp_rewrite->use_trailing_slashes );
	// Filtered, as setting the option is a save of its own.
	$filter = fn() => $structure;
	add_filter( 'pre_option_permalink_structure', $filter );
	$wp_rewrite->permalink_structure  = $structure;
	$wp_rewrite->use_trailing_slashes = str_ends_with( $structure, '/' );
	register_post_status( 'ext_shown', array( 'public' => $shown ) );
	register_post_type( 'ext_item', array( 'public' => true ) );
	wp_insert_post(
		array(
			'post_type'   => 'ext_item',
			'post_title'  => 'Item',
			'post_status' => 'ext_shown',
		)
	);
	unregister_post_type( 'ext_item' );
	unset( $GLOBALS['wp_post_statuses']['ext_shown'] );
	remove_filter( 'pre_option_permalink_structure', $filter );
	list( $wp_rewrite->permalink_structure, $wp_rewrite->use_trailing_slashes ) = $kept;
};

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
	'post-update-author'  => array(
		'action' => fn() => wp_update_post(
			array(
				'ID'          => 1,
				'post_author' => 2,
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
	'post-untrash'        => array(
		'setup'  => fn() => wp_trash_post( 1 ),
		'action' => fn() => wp_untrash_post( 1 ),
	),
	// The trashed notice's Undo.
	'post-untrash-undo'   => array(
		'setup'  => fn() => wp_trash_post( 1 ),
		'action' => function () {
			add_filter( 'wp_untrash_post_status', 'wp_untrash_post_set_previous_status', 10, 3 );
			wp_untrash_post( 1 );
			remove_filter( 'wp_untrash_post_status', 'wp_untrash_post_set_previous_status', 10 );
		},
	),
	'post-untrash-refused' => array(
		'setup'  => fn() => wp_trash_post( 1 ),
		'action' => fn() => $answering( 'pre_untrash_post', false, fn() => wp_untrash_post( 1 ) ),
	),
	'post-untrash-pending' => array(
		'setup'  => fn() => wp_trash_post( 1 ),
		'action' => fn() => $answering( 'wp_untrash_post_status', 'pending', fn() => wp_untrash_post( 1 ) ),
	),
	'post-counted-private' => array(
		'action' => fn() => $answering(
			'update_post_term_count_statuses',
			array( 'publish', 'private' ),
			fn() => wp_update_post(
				array(
					'ID'          => 1,
					'post_status' => 'private',
				)
			)
		),
	),
	'post-counted-draft'  => array(
		'setup'  => fn() => wp_insert_post( array( 'post_title' => 'Draft' ) ),
		'action' => fn( $id ) => $answering(
			'update_post_term_count_statuses',
			array( 'pending' ),
			fn() => wp_update_post(
				array(
					'ID'          => $id,
					'post_status' => 'pending',
				)
			)
		),
	),
	'post-counted-mixed'  => array(
		'setup'  => fn() => wp_insert_post( array( 'post_title' => 'Draft' ) ),
		'action' => fn( $id ) => $answering(
			'update_post_term_count_statuses',
			array( 5, 'private' ),
			fn() => wp_update_post(
				array(
					'ID'          => $id,
					'post_status' => 'private',
				)
			)
		),
	),
	'post-counted-none'   => array(
		'action' => fn() => $answering( 'update_post_term_count_statuses', array(), fn() => wp_set_post_tags( 1, 'alpha' ) ),
	),
	'attachment-insert'   => array(
		'action' => fn() => wp_insert_attachment( $attachment, 'picture.jpg' ),
	),
	'attachment-update'   => array(
		'setup'  => fn() => wp_insert_attachment( $attachment, 'picture.jpg' ),
		'action' => fn( $id ) => wp_update_post(
			array(
				'ID'         => $id,
				'post_title' => 'Changed',
			)
		),
	),
	'attachment-untrash'  => array(
		'setup'  => function () use ( $attachment ) {
			$id = wp_insert_attachment( $attachment, 'picture.jpg' );
			wp_trash_post( $id );
			return $id;
		},
		'action' => fn( $id ) => wp_untrash_post( $id ),
	),
	'attachment-delete'   => array(
		'setup'  => fn() => wp_insert_attachment( $attachment, 'picture.jpg' ),
		'action' => fn( $id ) => wp_delete_attachment( $id, true ),
	),
	'type-shown-status'   => array(
		'action' => fn() => $registered( true, '' ),
	),
	'type-shown-status-pretty' => array(
		'action' => fn() => $registered( true, '/%postname%/' ),
	),
	'type-hidden-status'  => array(
		'action' => fn() => $registered( false, '/%postname%/' ),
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
	'post-unstick'        => array(
		'action' => function () {
			stick_post( 1 );
			stick_post( 1 );
			unstick_post( 1 );
			unstick_post( 1 );
		},
	),
	'post-import'         => array(
		'action' => fn() => wp_insert_post(
			array(
				'import_id'     => 950,
				'post_title'    => wp_slash( "Ann's post" ),
				'post_password' => 'secret',
			)
		),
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
	'user-update'           => array(
		'action' => fn() => wp_update_user(
			array(
				'ID'           => 1,
				'display_name' => 'Ann <b>Admin</b>',
				'first_name'   => 'Ann',
				'user_url'     => 'example.test/ann',
				'description'  => 'Bio',
			)
		),
	),
	'user-login'            => array(
		'action' => fn() => hyscribe_test_update_login( 1, 'oracle-admin' ),
	),
	'comment-meta'          => array(
		'action' => function () {
			update_comment_meta( 1, '_ext', 'a' );
			update_comment_meta( 1, '_ext', 'b' );
			delete_comment_meta( 1, '_ext' );
		},
	),
	// Meta and transients with the actions before a write and the older ones
	// (the `hooks-` cases record those too).
	'hooks-meta-add'                  => array(
		'action' => fn() => add_post_meta( 1, '_ext', 'a' ),
	),
	'hooks-meta-add-unique'           => array(
		'setup'  => fn() => add_post_meta( 1, '_ext', 'a' ),
		'action' => fn() => add_post_meta( 1, '_ext', 'b', true ),
	),
	'hooks-meta-update-changed'       => array(
		'setup'  => fn() => add_post_meta( 1, '_ext', 'a' ),
		'action' => fn() => update_post_meta( 1, '_ext', 'b' ),
	),
	'hooks-meta-update-unchanged'     => array(
		'setup'  => fn() => add_post_meta( 1, '_ext', 'a' ),
		'action' => fn() => update_post_meta( 1, '_ext', 'a' ),
	),
	'hooks-meta-update-previous'      => array(
		'setup'  => fn() => add_post_meta( 1, '_ext', 'a' ),
		'action' => fn() => update_post_meta( 1, '_ext', 'b', 'a' ),
	),
	'hooks-meta-update-previous-miss' => array(
		'setup'  => fn() => add_post_meta( 1, '_ext', 'a' ),
		'action' => fn() => update_post_meta( 1, '_ext', 'b', 'zz' ),
	),
	'hooks-meta-update-previous-same' => array(
		'setup'  => fn() => add_post_meta( 1, '_ext', 'a' ),
		'action' => fn() => update_post_meta( 1, '_ext', 'a', 'a' ),
	),
	'hooks-meta-update-two-rows'      => array(
		'setup'  => function () {
			add_post_meta( 1, '_ext', 'a' );
			add_post_meta( 1, '_ext', 'b' );
		},
		'action' => fn() => update_post_meta( 1, '_ext', 'c' ),
	),
	'hooks-meta-update-new'           => array(
		'action' => fn() => update_post_meta( 1, '_ext', 'a' ),
	),
	'hooks-meta-delete-key'           => array(
		'setup'  => fn() => add_post_meta( 1, '_ext', 'a' ),
		'action' => fn() => delete_post_meta( 1, '_ext' ),
	),
	'hooks-meta-delete-key-value'     => array(
		'setup'  => function () {
			add_post_meta( 1, '_ext', 'a' );
			add_post_meta( 1, '_ext', 'b' );
		},
		'action' => fn() => delete_post_meta( 1, '_ext', 'b' ),
	),
	'hooks-meta-delete-missing'       => array(
		'action' => fn() => delete_post_meta( 1, '_ext' ),
	),
	'hooks-meta-delete-row'           => array(
		'setup'  => fn() => add_post_meta( 1, '_ext', 'a' ),
		'action' => fn( $id ) => delete_metadata_by_mid( 'post', $id ),
	),
	'hooks-meta-delete-row-missing'   => array(
		'action' => fn() => delete_metadata_by_mid( 'post', 999999 ),
	),
	'hooks-meta-update-row'           => array(
		'setup'  => fn() => add_post_meta( 1, '_ext', 'a' ),
		'action' => function ( $id ) {
			update_metadata_by_mid( 'post', $id, 'a', '_ext' );
			update_metadata_by_mid( 'post', $id, 'b', '_ext' );
			update_metadata_by_mid( 'post', $id, 'b', '_ext2' );
			update_metadata_by_mid( 'post', 999999, 'b', '_ext' );
		},
	),
	'hooks-comment-meta'              => array(
		'action' => function () {
			add_comment_meta( 1, '_ext', 'a' );
			update_comment_meta( 1, '_ext', 'b' );
			update_comment_meta( 1, '_ext', 'b' );
			delete_comment_meta( 1, '_ext' );
		},
	),
	'hooks-comment-meta-row'          => array(
		'setup'  => fn() => add_comment_meta( 1, '_ext', 'a' ),
		'action' => function ( $id ) {
			update_metadata_by_mid( 'comment', $id, 'b', '_ext' );
			delete_metadata_by_mid( 'comment', $id );
		},
	),
	'hooks-term-meta'                 => array(
		'action' => function () {
			add_term_meta( 1, '_ext', 'a' );
			update_term_meta( 1, '_ext', 'b' );
			update_term_meta( 1, '_ext', 'b' );
			delete_term_meta( 1, '_ext' );
		},
	),
	'hooks-user-meta'                 => array(
		'action' => function () {
			add_user_meta( 1, '_ext', 'a' );
			update_user_meta( 1, '_ext', 'b' );
			update_user_meta( 1, '_ext', 'b' );
			delete_user_meta( 1, '_ext' );
		},
	),
	'hooks-transient'                 => array(
		'action' => function () {
			set_transient( 'ext_t', 'v', 0 );
			set_transient( 'ext_t', 'v', 0 );
			set_transient( 'ext_t', 'w', 0 );
			delete_transient( 'ext_t' );
			delete_transient( 'ext_t' );
		},
	),
	'hooks-site-transient'            => array(
		'action' => function () {
			set_site_transient( 'ext_t', 'v', 0 );
			set_site_transient( 'ext_t', 'v', 0 );
			set_site_transient( 'ext_t', 'w', 0 );
			delete_site_transient( 'ext_t' );
			delete_site_transient( 'ext_t' );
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
	// Its slug is empty, so the term is saved again with its ID as the slug.
	'term-insert-punctuation' => array(
		'action' => fn() => wp_insert_term( '!!!', 'post_tag' ),
	),
	'term-insert-zero'      => array(
		'action' => fn() => wp_insert_term( '0', 'post_tag' ),
	),
	'term-delete-parent'    => array(
		'setup'  => function () {
			$parent = wp_insert_term( 'Parent', 'category' )['term_id'];
			wp_insert_term( 'Child', 'category', array( 'parent' => $parent ) );
			wp_insert_term( 'Other', 'category', array( 'parent' => $parent ) );
			wp_set_object_terms( 1, array( $parent ), 'category' );
			return $parent;
		},
		'action' => fn( $id ) => wp_delete_term( $id, 'category' ),
	),
	'term-relate'           => array(
		'setup'  => fn() => wp_set_object_terms( 1, array( 'Alpha' ), 'post_tag' ),
		'action' => function () {
			wp_set_object_terms( 1, array( 'Alpha', 'Beta' ), 'post_tag', true );
			wp_insert_term( 'Gamma', 'post_tag' );
			wp_set_object_terms( 1, array( 'Beta', 'Gamma' ), 'post_tag' );
		},
	),
	'user-insert'           => array(
		'action' => fn() => wp_insert_user( $user() ),
	),
	'user-insert-update'    => array(
		'setup'  => fn() => wp_insert_user( $user() ),
		'action' => fn( $id ) => wp_insert_user(
			array(
				'ID'           => $id,
				'user_login'   => 'oracle-a',
				'display_name' => 'Changed',
			)
		),
	),
	'user-delete'           => array(
		'setup'  => fn() => wp_insert_user( $user() ),
		'action' => function ( $id ) {
			require_once ABSPATH . 'wp-admin/includes/user.php';
			wp_delete_user( $id );
		},
	),
	'user-delete-reassign'  => array(
		'setup'  => fn() => wp_insert_user( $user() ),
		'action' => function ( $id ) {
			require_once ABSPATH . 'wp-admin/includes/user.php';
			wp_delete_user( $id, 1 );
		},
	),
	'comment-insert'        => array(
		'action' => fn() => wp_insert_comment(
			wp_slash(
				array(
					'comment_post_ID'      => 1,
					'comment_author'       => 'Ann',
					'comment_author_email' => 'ann@example.com',
					'comment_content'      => 'Raw',
					'comment_type'         => 'review',
				)
			)
		),
	),
	'comment-new'           => array(
		'action' => fn() => $post_comment(),
	),
	// A plugin's `preprocess_comment` changing what it may.
	'comment-preprocess'    => array(
		'action' => function () use ( $post_comment ) {
			$change = fn( $data ) => array_merge(
				$data,
				wp_slash(
					array(
						'comment_author'     => "Bob O'Neil",
						'comment_author_url' => 'example.org',
						'comment_content'    => "It's <i>new</i> <script>x</script>",
						'comment_type'       => 'ext_review',
						'comment_parent'     => 1,
					)
				)
			);
			add_filter( 'preprocess_comment', $change );
			$post_comment();
			remove_filter( 'preprocess_comment', $change );
		},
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
	'comment-hold-zero'     => array(
		'action' => fn() => wp_set_comment_status( 1, '0' ),
	),
	'comment-approve'       => array(
		'setup'  => fn() => wp_set_comment_status( 1, 'hold' ),
		'action' => function () {
			wp_set_comment_status( 1, 'approve' );
			wp_set_comment_status( 1, 'approve' );
		},
	),
	'comment-unspam'        => array(
		'setup'  => fn() => wp_spam_comment( 1 ),
		'action' => fn() => wp_unspam_comment( 1 ),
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
	'user-insert-account'   => array(
		// Outside the admin, whose pointers' callback adds a meta of its own. The
		// last case, as the callback stays removed for the cases after it.
		'setup'  => fn() => remove_action( 'user_register', array( 'WP_Internal_Pointers', 'dismiss_pointers_for_new_users' ) ),
		'action' => fn() => wp_insert_user(
			array(
				'user_login'   => 'oracle-ann',
				'display_name' => 'Ann',
				'first_name'   => 'Ann',
				'last_name'    => 'O\\\'Neil',
				'user_pass'    => 'A pass phrase',
				'user_email'   => 'ann@shop.test',
				'role'         => 'subscriber',
			)
		),
	),
);
