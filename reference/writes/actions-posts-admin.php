<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// The write oracle's actions of the posts and pages lists (MVP 3.1), from
// wp-admin's own code over the request hs-admin's handler gets, past the
// checks: post.php's trash, restore and delete cases, edit.php's bulk
// actions block, and wp_ajax_inline_save(). An `exit` is a return, a
// wp_die() an exception, and what the code prints is dropped.

// post.php's case `$action` on the post `$id`, with post.php's globals.
$posts_admin_post = function ( $id, $action ) use ( $admin_block, $admin_run ) {
	$_GET     = array(
		'post'     => (string) $id,
		'action'   => $action,
		'_wpnonce' => wp_create_nonce( "$action-post_$id" ),
	);
	$_POST    = array();
	$_REQUEST = $_GET;
	$code     = $admin_block( 'post.php', "\n\tcase '$action':\n", "\n\tcase '" );
	$admin_run(
		function () use ( $id, $code ) {
			global $post_type, $post_type_object, $post;
			$post_id          = $id;
			$post             = get_post( $id );
			$post_type        = $post->post_type;
			$post_type_object = get_post_type_object( $post_type );
			$sendback         = admin_url( 'edit.php' );
			eval( $code );
		}
	);
};

// edit.php's bulk actions over `$request`, as the posts list sends it.
$posts_admin_edit = function ( $request ) use ( $admin_code, $admin_run ) {
	$_GET     = $request + array( '_wpnonce' => wp_create_nonce( 'bulk-posts' ) );
	$_POST    = array();
	$_REQUEST = $_GET;
	$code     = $admin_code( 'edit.php', "/\nif \( \\\$doaction \) \{\n(.*?)\n\} elseif/s" );
	$admin_run(
		function () use ( $code ) {
			$post_type     = $_REQUEST['post_type'] ?? 'post';
			$parent_file   = 'post' === $post_type ? 'edit.php' : "edit.php?post_type=$post_type";
			$post_new_file = 'post' === $post_type ? 'post-new.php' : "post-new.php?post_type=$post_type";
			$pagenum       = 1;
			// WP_Posts_List_Table::current_action().
			$doaction = isset( $_REQUEST['delete_all'] ) ? 'delete_all' : $_REQUEST['action'];
			eval( $code );
		}
	);
};

// admin-ajax.php's inline-save over `$fields`, as Quick Edit sends them.
$posts_admin_inline = function ( $fields ) use ( $admin_run ) {
	$_GET     = array();
	$_POST    = wp_slash( $fields + array( '_inline_edit' => wp_create_nonce( 'inlineeditnonce' ) ) );
	$_REQUEST = $_POST;
	$admin_run( 'wp_ajax_inline_save', true );
};

// The post types of the test extension's `ext_screens` state, registered as
// its `init` does (this runs after `init`), whose option gives the administrator
// the capabilities of the tickets, and the posts
// `$posts` of them (type, status and a date), in their order, and a term of
// `ext_ticket_kind` of the names `$kind` gives some of them.
$posts_admin_own = function ( $posts, $kind = array() ) {
	return function () use ( $posts, $kind ) {
		require_once __DIR__ . '/plugins/hyscribe-test.php';
		hyscribe_test_screen_types();
		update_option( 'ext_screens', 1 );
		foreach ( $posts as $id => $post ) {
			$status = $post[1];
			wp_insert_post(
				array(
					'import_id'    => $id,
					'post_title'   => 'A ' . $post[0],
					'post_content' => 'Its content.',
					'post_status'  => 'trash' === $status ? 'publish' : $status,
					'post_type'    => $post[0],
					'post_author'  => 1,
				) + ( isset( $post[2] ) ? array( 'post_date' => $post[2] ) : array() )
			);
			if ( isset( $kind[ $id ] ) ) {
				$term = wp_insert_term( $kind[ $id ], 'ext_ticket_kind' );
				wp_set_object_terms( $id, array( $term['term_id'] ), 'ext_ticket_kind' );
			}
			if ( 'trash' === $status ) {
				wp_trash_post( $id );
			}
		}
	};
};

// Another user's fresh edit lock on the post `$id`.
$posts_admin_lock = function ( $id ) use ( $oracle_user ) {
	$user = $oracle_user( 'oracle-editing' );
	update_post_meta( $id, '_edit_lock', time() . ":$user" );
};

// Quick Edit's fields of the fixture's post 1 or page 2, as the form holds
// them: the page's comments closed, and it has no pings, format,
// categories or tags.
$posts_admin_quick = function ( $id ) {
	$fields = array(
		'post_title'     => 'Hello world!',
		'post_name'      => 'hello-world',
		'mm'             => '10',
		'jj'             => '27',
		'aa'             => '2026',
		'hh'             => '08',
		'mn'             => '08',
		'ss'             => '15',
		'post_author'    => '1',
		'post_password'  => '',
		'_status'        => 'publish',
		'screen'         => 'edit-post',
		'post_view'      => 'list',
		'action'         => 'inline-save',
		'post_type'      => 'post',
		'post_ID'        => (string) $id,
		'edit_date'      => 'true',
		'post_status'    => '',
		'comment_status' => 'open',
		'ping_status'    => 'open',
		'post_format'    => '0',
	);
	foreach ( array( 'mm', 'jj', 'aa', 'hh', 'mn' ) as $unit ) {
		$fields[ "hidden_$unit" ] = $fields[ $unit ];
	}
	if ( 2 === $id ) {
		unset( $fields['comment_status'], $fields['ping_status'], $fields['post_format'] );
	}
	return $fields;
};

// Quick Edit of the ticket 970 to `$status` at `$date` (year, month, day).
$posts_admin_own_dated = function ( $status, $date ) use ( $posts_admin_inline ) {
	$fields = array(
		'post_title'     => 'A ticket again',
		'post_name'      => 'a-ticket-again',
		'post_author'    => '1',
		'post_password'  => '',
		'_status'        => $status,
		'screen'         => 'edit-ext_ticket',
		'post_view'      => 'list',
		'action'         => 'inline-save',
		'post_type'      => 'ext_ticket',
		'post_ID'        => '970',
		'edit_date'      => 'true',
		'post_status'    => '',
		'comment_status' => 'open',
		'aa'             => $date[0],
		'mm'             => $date[1],
		'jj'             => $date[2],
		'hh'             => '10',
		'mn'             => '30',
		'ss'             => '00',
	);
	$posts_admin_inline( $fields );
};

// A scheduled ticket, 970, with a kind.
$posts_admin_own_future = $posts_admin_own( array( 970 => array( 'ext_ticket', 'future', '2030-01-01 10:00:00' ) ), array( 970 => 'Bug' ) );

// revision.php's restore case for the revision `$id`, over its request.
$revision_restore = function ( $id ) use ( $admin_block, $admin_run ) {
	$_GET     = array(
		'revision' => (string) $id,
		'action'   => 'restore',
		'_wpnonce' => wp_create_nonce( "restore-post_$id" ),
	);
	$_POST    = array();
	$_REQUEST = $_GET;
	$code     = $admin_block( 'revision.php', "\n\tcase 'restore':\n", "\n\tcase '" );
	$admin_run(
		function () use ( $id, $code ) {
			$revision_id = $id;
			$redirect    = 'edit.php';
			// The case's `break` leaves this switch.
			eval( 'switch ( 1 ) { default: ' . $code . ' }' );
		}
	);
};

// Post 1 edited twice, its first revision with footnotes and the post with
// others: the first revision's ID.
$revised_post = function () {
	wp_update_post(
		array(
			'ID'           => 1,
			'post_content' => 'First edit.',
		)
	);
	$first = array_key_last( wp_get_post_revisions( 1 ) );
	add_metadata( 'post', $first, 'footnotes', '[{"id":"n1","content":"A note."}]' );
	wp_update_post(
		array(
			'ID'           => 1,
			'post_title'   => 'Hello again',
			'post_content' => 'Second edit.',
			'post_excerpt' => 'Its excerpt.',
		)
	);
	add_post_meta( 1, 'footnotes', '[]' );
	return $first;
};

return array(
	// revision.php's restore of post 1's first revision.
	'admin-revision-restore'       => array(
		'setup'  => $revised_post,
		'action' => function ( $first ) use ( $revision_restore ) {
			$revision_restore( $first );
		},
	),
	// post.php's trash of the post with a comment, and its restore and
	// delete from the Trash.
	'admin-post-trash'             => array(
		'action' => function () use ( $posts_admin_post ) {
			$posts_admin_post( 1, 'trash' );
		},
	),
	'admin-post-untrash'           => array(
		'setup'  => function () {
			wp_trash_post( 1 );
		},
		'action' => function () use ( $posts_admin_post ) {
			$posts_admin_post( 1, 'untrash' );
		},
	),
	'admin-post-delete'            => array(
		'setup'  => function () {
			wp_trash_post( 1 );
		},
		'action' => function () use ( $posts_admin_post ) {
			$posts_admin_post( 1, 'delete' );
		},
	),
	// edit.php's bulk trash of two pages, one of them locked by another user.
	'admin-posts-bulk-trash'       => array(
		'setup'  => function () use ( $posts_admin_lock ) {
			$posts_admin_lock( 2 );
		},
		'action' => function () use ( $posts_admin_edit ) {
			$posts_admin_edit(
				array(
					'post_type' => 'page',
					'action'    => 'trash',
					'post'      => array( '2', '3' ),
				)
			);
		},
	),
	// The trashed notice's Undo: the post gets its status back.
	'admin-posts-bulk-undo'        => array(
		'setup'  => function () {
			wp_trash_post( 1 );
		},
		'action' => function () use ( $posts_admin_edit ) {
			$posts_admin_edit(
				array(
					'doaction' => 'undo',
					'action'   => 'untrash',
					'ids'      => '1',
				)
			);
		},
	),
	// A bulk delete: the trashed post is deleted, the page only trashed.
	'admin-posts-bulk-delete'      => array(
		'setup'  => function () {
			wp_trash_post( 1 );
		},
		'action' => function () use ( $posts_admin_edit ) {
			$posts_admin_edit(
				array(
					'action' => 'delete',
					'post'   => array( '1', '2' ),
				)
			);
		},
	),
	// Empty Trash of posts, which leaves the trashed page.
	'admin-posts-empty-trash'      => array(
		'setup'  => function () {
			wp_trash_post( 1 );
			wp_trash_post( 2 );
		},
		'action' => function () use ( $posts_admin_edit ) {
			$posts_admin_edit(
				array(
					'action'      => '-1',
					'delete_all'  => 'Empty Trash',
					'post_status' => 'trash',
				)
			);
		},
	),
	// Bulk Edit of two posts: pending, comments closed, sticky, a tag added.
	'admin-posts-bulk-edit'        => array(
		'setup'  => function () {
			return wp_insert_post(
				array(
					'import_id'    => 960,
					'post_title'   => 'A bulk edited post',
					'post_content' => 'Its content.',
					'post_status'  => 'draft',
					'post_author'  => 1,
				)
			);
		},
		'action' => function ( $id ) use ( $posts_admin_edit ) {
			$posts_admin_edit(
				array(
					'post_type'      => 'post',
					'action'         => 'edit',
					'bulk_edit'      => 'Update',
					'post'           => array( '1', (string) $id ),
					'post_category'  => array( '0' ),
					'tax_input'      => array( 'post_tag' => 'Bulk tag' ),
					'post_author'    => '-1',
					'comment_status' => 'closed',
					'ping_status'    => '',
					'_status'        => 'pending',
					'post_format'    => '-1',
					'sticky'         => 'sticky',
				)
			);
		},
	),
	// Quick Edit of the post: a new title and slug, a new date, tags and
	// sticky; and of the page: its parent, order and template.
	'admin-posts-inline-save'      => array(
		'action' => function () use ( $posts_admin_inline, $posts_admin_quick ) {
			$posts_admin_inline(
				array(
					'post_title'    => 'Hello again',
					'post_name'     => 'hello-again',
					'jj'            => '28',
					'post_category' => array( '0', '1' ),
					'tax_input'     => array( 'post_tag' => 'First tag, second , ,' ),
					'sticky'        => 'sticky',
				) + $posts_admin_quick( 1 )
			);
		},
	),
	// A title with HTML, filtered by kses, and as an owner's .env lets user 1
	// post it unfiltered (run.php leaves DISALLOW_UNFILTERED_HTML undefined).
	'admin-posts-inline-save-html' => array(
		'action' => function () use ( $posts_admin_inline, $posts_admin_quick ) {
			$posts_admin_inline( array( 'post_title' => '<b>Hi</b> <script>x()</script>' ) + $posts_admin_quick( 1 ) );
		},
	),
	'admin-posts-inline-save-html-unfiltered-html' => array(
		'action' => function () use ( $posts_admin_inline, $posts_admin_quick ) {
			$posts_admin_inline( array( 'post_title' => '<b>Hi</b> <script>x()</script>' ) + $posts_admin_quick( 1 ) );
		},
	),
	'admin-pages-inline-save'      => array(
		'setup'  => function () {
			return wp_insert_post(
				array(
					'post_title'  => 'A parent page',
					'post_type'   => 'page',
					'post_status' => 'publish',
					'post_author' => 1,
				)
			);
		},
		'action' => function ( $id ) use ( $posts_admin_inline, $posts_admin_quick ) {
			$posts_admin_inline(
				array(
					'post_title'    => 'Sample Page',
					'post_name'     => 'sample-page',
					'post_type'     => 'page',
					'screen'        => 'edit-page',
					'post_parent'   => (string) $id,
					'menu_order'    => '3',
					'page_template' => 'default',
				) + $posts_admin_quick( 2 )
			);
		},
	),
	// Quick Edit of the post and of the page with a `wp_insert_post_data`
	// callback, the post's title filtered by kses.
	'admin-posts-inline-save-data' => array(
		'action' => function () use ( $posts_admin_inline, $posts_admin_quick, $mark_insert_data ) {
			$mark_insert_data();
			$posts_admin_inline( array( 'post_title' => '<b>"Hi"</b> <script>x()</script>' ) + $posts_admin_quick( 1 ) );
		},
	),
	'admin-pages-inline-save-data' => array(
		'action' => function () use ( $posts_admin_inline, $posts_admin_quick, $mark_insert_data ) {
			$mark_insert_data();
			$posts_admin_inline(
				array(
					'post_title'    => 'A renamed page',
					'post_name'     => 'sample-page',
					'post_type'     => 'page',
					'screen'        => 'edit-page',
					'post_parent'   => '0',
					'menu_order'    => '3',
					'page_template' => 'default',
				) + $posts_admin_quick( 2 )
			);
		},
	),
	// The same on the posts of a type an extension registered, by its own
	// capabilities: post.php's trash, restore and delete of a ticket, the
	// list's bulk actions and Empty Trash, and a lease of a page's
	// capabilities with a child.
	'admin-own-post-trash'         => array(
		'setup'  => $posts_admin_own( array( 970 => array( 'ext_ticket', 'publish' ) ) ),
		'action' => function () use ( $posts_admin_post ) {
			$posts_admin_post( 970, 'trash' );
		},
	),
	'admin-own-post-untrash'       => array(
		'setup'  => $posts_admin_own( array( 970 => array( 'ext_ticket', 'trash' ) ) ),
		'action' => function () use ( $posts_admin_post ) {
			$posts_admin_post( 970, 'untrash' );
		},
	),
	'admin-own-post-delete'        => array(
		'setup'  => $posts_admin_own( array( 970 => array( 'ext_ticket', 'trash' ) ) ),
		'action' => function () use ( $posts_admin_post ) {
			$posts_admin_post( 970, 'delete' );
		},
	),
	'admin-own-lease-delete'       => array(
		'setup'  => $posts_admin_own(
			array(
				970 => array( 'ext_lease', 'trash' ),
				971 => array( 'ext_lease', 'publish' ),
			)
		),
		'action' => function () use ( $posts_admin_post ) {
			$posts_admin_post( 970, 'delete' );
		},
	),
	'admin-own-posts-bulk-trash'   => array(
		'setup'  => $posts_admin_own(
			array(
				970 => array( 'ext_ticket', 'publish' ),
				971 => array( 'ext_ticket', 'draft' ),
				972 => array( 'ext_ticket', 'publish' ),
			)
		),
		'action' => function () use ( $posts_admin_edit ) {
			$posts_admin_edit(
				array(
					'post_type' => 'ext_ticket',
					'action'    => 'trash',
					'post'      => array( '970', '971', '972' ),
				)
			);
		},
	),
	'admin-own-posts-bulk-undo'    => array(
		'setup'  => $posts_admin_own(
			array(
				970 => array( 'ext_ticket', 'trash' ),
				971 => array( 'ext_ticket', 'trash' ),
			)
		),
		'action' => function () use ( $posts_admin_edit ) {
			$posts_admin_edit(
				array(
					'post_type' => 'ext_ticket',
					'doaction'  => 'undo',
					'action'    => 'untrash',
					'ids'       => '970,971',
				)
			);
		},
	),
	'admin-own-posts-bulk-delete'  => array(
		'setup'  => $posts_admin_own(
			array(
				970 => array( 'ext_ticket', 'trash' ),
				971 => array( 'ext_ticket', 'publish' ),
				972 => array( 'ext_lease', 'publish' ),
			)
		),
		'action' => function () use ( $posts_admin_edit ) {
			$posts_admin_edit(
				array(
					'post_type' => 'ext_ticket',
					'action'    => 'delete',
					'post'      => array( '970', '971' ),
				)
			);
		},
	),
	'admin-own-posts-empty-trash'  => array(
		'setup'  => $posts_admin_own(
			array(
				970 => array( 'ext_ticket', 'trash' ),
				971 => array( 'ext_ticket', 'publish' ),
				972 => array( 'ext_lease', 'trash' ),
			)
		),
		'action' => function () use ( $posts_admin_edit ) {
			$posts_admin_edit(
				array(
					'post_type'   => 'ext_ticket',
					'action'      => '-1',
					'delete_all'  => 'Empty Trash',
					'post_status' => 'trash',
				)
			);
		},
	),
	// The scheduled tickets of the lists: trashed, restored and deleted, one
	// at a time and in bulk, edited in bulk, and scheduled, moved and
	// published by Quick Edit's date.
	'admin-own-future-trash'       => array(
		'setup'  => $posts_admin_own_future,
		'action' => fn() => $posts_admin_post( 970, 'trash' ),
	),
	'admin-own-future-untrash'     => array(
		'setup'  => function () use ( $posts_admin_own_future ) {
			$posts_admin_own_future();
			wp_trash_post( 970 );
		},
		'action' => fn() => $posts_admin_post( 970, 'untrash' ),
	),
	'admin-own-future-delete'      => array(
		'setup'  => $posts_admin_own_future,
		'action' => fn() => $posts_admin_post( 970, 'delete' ),
	),
	'admin-own-future-bulk-trash'  => array(
		'setup'  => $posts_admin_own(
			array(
				970 => array( 'ext_ticket', 'future', '2030-01-01 10:00:00' ),
				971 => array( 'ext_ticket', 'future', '2031-01-01 10:00:00' ),
			)
		),
		'action' => fn() => $posts_admin_edit(
			array(
				'post_type' => 'ext_ticket',
				'action'    => 'trash',
				'post'      => array( '970', '971' ),
			)
		),
	),
	'admin-own-future-bulk-edit'   => array(
		'setup'  => $posts_admin_own_future,
		'action' => fn() => $posts_admin_edit(
			array(
				'post_type'      => 'ext_ticket',
				'action'         => 'edit',
				'bulk_edit'      => 'Update',
				'post'           => array( '970' ),
				'post_author'    => '-1',
				'comment_status' => 'closed',
				'ping_status'    => '',
				'_status'        => '-1',
			)
		),
	),
	'admin-own-future-bulk-publish' => array(
		'setup'  => $posts_admin_own_future,
		'action' => fn() => $posts_admin_edit(
			array(
				'post_type'      => 'ext_ticket',
				'action'         => 'edit',
				'bulk_edit'      => 'Update',
				'post'           => array( '970' ),
				'post_author'    => '-1',
				'comment_status' => '',
				'ping_status'    => '',
				'_status'        => 'publish',
			)
		),
	),
	// post-new.php of a ticket with a `wp_insert_post_data` callback.
	'admin-own-new-data'           => array(
		'setup'  => function () use ( $posts_admin_own, $editor_viewed ) {
			$posts_admin_own( array() )();
			$editor_viewed();
		},
		'action' => function () use ( $editor_new, $mark_insert_data ) {
			$mark_insert_data();
			$editor_new( 'ext_ticket' )();
		},
	),
	'admin-own-inline-schedule'    => array(
		'setup'  => $posts_admin_own( array( 970 => array( 'ext_ticket', 'publish' ) ) ),
		'action' => fn() => $posts_admin_own_dated( 'publish', array( '2030', '02', '03' ) ),
	),
	'admin-own-inline-reschedule'  => array(
		'setup'  => $posts_admin_own_future,
		'action' => fn() => $posts_admin_own_dated( 'future', array( '2030', '02', '03' ) ),
	),
	'admin-own-inline-due'         => array(
		'setup'  => $posts_admin_own_future,
		'action' => fn() => $posts_admin_own_dated( 'future', array( '2026', '01', '02' ) ),
	),
	// The cron's jobs over tickets: one whose time has passed is published,
	// and one a long time in the trash deleted.
	'cron-own-publish-due'         => array(
		'setup'  => function () use ( $posts_admin_own_future ) {
			global $wpdb;
			$posts_admin_own_future();
			$date = '2026-01-01 10:00:00';
			$wpdb->update(
				$wpdb->posts,
				array(
					'post_date'     => $date,
					'post_date_gmt' => $date,
				),
				array( 'ID' => 970 )
			);
			clean_post_cache( 970 );
		},
		'action' => function () {
			wp_set_current_user( 0 );
			do_action( 'publish_future_post', 970 );
		},
	),
	'cron-own-scheduled-delete'    => array(
		'setup'  => function () use ( $posts_admin_own ) {
			$posts_admin_own( array( 970 => array( 'ext_ticket', 'trash' ) ), array( 970 => 'Bug' ) )();
			update_post_meta( 970, '_wp_trash_meta_time', 1767225600 );
		},
		'action' => function () {
			wp_set_current_user( 0 );
			do_action( 'wp_scheduled_delete' );
		},
	),
	// Quick Edit of a ticket, by the fields its list sends: a new title and
	// slug, comments left open, terms of its taxonomy by name; with a revision
	// as the type supports them. A lease of a page's capabilities, which
	// supports neither.
	'admin-own-post-inline-save'   => array(
		'setup'  => $posts_admin_own( array( 970 => array( 'ext_ticket', 'publish' ) ), array( 970 => 'Bug' ) ),
		'action' => function () use ( $posts_admin_inline ) {
			$posts_admin_inline(
				array(
					'post_title'     => 'A ticket again',
					'post_name'      => 'a-ticket-again',
					'post_author'    => '1',
					'post_password'  => '',
					'_status'        => 'publish',
					'screen'         => 'edit-ext_ticket',
					'post_view'      => 'list',
					'action'         => 'inline-save',
					'post_type'      => 'ext_ticket',
					'post_ID'        => '970',
					'post_status'    => '',
					'comment_status' => 'open',
					'tax_input'      => array( 'ext_ticket_kind' => 'Bug, Crash , ,' ),
				)
			);
		},
	),
	// The same with a `wp_insert_post_data` callback, on a title with quotes.
	'admin-own-post-inline-save-data' => array(
		'setup'  => $posts_admin_own( array( 970 => array( 'ext_ticket', 'publish' ) ) ),
		'action' => function () use ( $posts_admin_inline, $mark_insert_data ) {
			$mark_insert_data();
			$posts_admin_inline(
				array(
					'post_title'     => 'A "ticket" again\\',
					'post_name'      => 'a-ticket-again',
					'post_author'    => '1',
					'post_password'  => '',
					'_status'        => 'publish',
					'screen'         => 'edit-ext_ticket',
					'post_view'      => 'list',
					'action'         => 'inline-save',
					'post_type'      => 'ext_ticket',
					'post_ID'        => '970',
					'post_status'    => '',
					'comment_status' => 'open',
				)
			);
		},
	),
	'admin-own-posts-bulk-edit-data' => array(
		'setup'  => $posts_admin_own(
			array(
				970 => array( 'ext_ticket', 'draft' ),
				971 => array( 'ext_ticket', 'publish' ),
			)
		),
		'action' => function () use ( $posts_admin_edit, $mark_insert_data ) {
			$mark_insert_data();
			$posts_admin_edit(
				array(
					'post_type'      => 'ext_ticket',
					'action'         => 'edit',
					'bulk_edit'      => 'Update',
					'post'           => array( '970', '971' ),
					'post_author'    => '-1',
					'comment_status' => 'closed',
					'ping_status'    => '',
					'_status'        => 'pending',
				)
			);
		},
	),
	// The same with the taxonomy's terms as a list, which a flat taxonomy
	// reads as names.
	'admin-own-post-inline-save-list' => array(
		'setup'  => $posts_admin_own( array( 970 => array( 'ext_ticket', 'publish' ) ), array( 970 => 'Bug' ) ),
		'action' => function () use ( $posts_admin_inline ) {
			$posts_admin_inline(
				array(
					'post_title'     => 'A ticket again',
					'post_name'      => 'a-ticket-again',
					'post_author'    => '1',
					'post_password'  => '',
					'_status'        => 'publish',
					'screen'         => 'edit-ext_ticket',
					'post_view'      => 'list',
					'action'         => 'inline-save',
					'post_type'      => 'ext_ticket',
					'post_ID'        => '970',
					'post_status'    => '',
					'comment_status' => 'open',
					'tax_input'      => array( 'ext_ticket_kind' => array( 'Crash', '', 'Bug' ) ),
				)
			);
		},
	),
	'admin-own-lease-inline-save'  => array(
		'setup'  => $posts_admin_own( array( 970 => array( 'ext_lease', 'publish' ) ) ),
		'action' => function () use ( $posts_admin_inline ) {
			$posts_admin_inline(
				array(
					'post_title'    => 'A lease again',
					'post_name'     => 'a-lease-again',
					'post_author'   => '1',
					'post_password' => '',
					'_status'       => 'draft',
					'screen'        => 'edit-ext_lease',
					'post_view'     => 'list',
					'action'        => 'inline-save',
					'post_type'     => 'ext_lease',
					'post_ID'       => '970',
					'post_status'   => '',
					'post_parent'   => '0',
					'menu_order'    => '2',
					'page_template' => 'default',
				)
			);
		},
	),
	// Bulk Edit of two tickets: pending, comments closed, another author's
	// capability to publish not asked.
	'admin-own-posts-bulk-edit'    => array(
		'setup'  => $posts_admin_own(
			array(
				970 => array( 'ext_ticket', 'draft' ),
				971 => array( 'ext_ticket', 'publish' ),
			)
		),
		'action' => function () use ( $posts_admin_edit ) {
			$posts_admin_edit(
				array(
					'post_type'      => 'ext_ticket',
					'action'         => 'edit',
					'bulk_edit'      => 'Update',
					'post'           => array( '970', '971' ),
					'post_author'    => '-1',
					'comment_status' => 'closed',
					'ping_status'    => '',
					'_status'        => 'pending',
				)
			);
		},
	),
	// Their categories, tags and kinds, a hierarchical taxonomy of the
	// type's own beside them and one the user may not assign: the terms the
	// form sends are added to those each ticket has.
	'admin-own-posts-bulk-edit-terms' => array(
		'setup'  => function () use ( $posts_admin_own ) {
			$posts_admin_own(
				array(
					970 => array( 'ext_ticket', 'draft' ),
					971 => array( 'ext_ticket', 'publish' ),
				),
				array( 970 => 'Bug' )
			)();
			$hierarchical = array( 'hierarchical' => true );
			$held         = array( 'capabilities' => array( 'assign_terms' => 'ext_nobody' ) );
			register_taxonomy( 'ext_label', 'ext_ticket', $hierarchical );
			register_taxonomy( 'ext_held', 'ext_ticket', $hierarchical + $held );
			register_taxonomy_for_object_type( 'category', 'ext_ticket' );
			register_taxonomy_for_object_type( 'post_tag', 'ext_ticket' );
			$ids = array();
			foreach ( array( 'ext_label' => 'Red', 'ext_held' => 'Kept' ) as $taxonomy => $name ) {
				$ids[ $taxonomy ] = wp_insert_term( $name, $taxonomy )['term_id'];
			}
			$blue = wp_insert_term( 'Blue', 'ext_label' );
			wp_set_object_terms( 970, array( $blue['term_id'] ), 'ext_label' );
			return $ids;
		},
		'action' => function ( $ids ) use ( $posts_admin_edit ) {
			$posts_admin_edit(
				array(
					'post_type'      => 'ext_ticket',
					'action'         => 'edit',
					'bulk_edit'      => 'Update',
					'post'           => array( '970', '971' ),
					'post_author'    => '-1',
					'comment_status' => '',
					'ping_status'    => '',
					'_status'        => '-1',
					'post_category'  => array( '0', '1' ),
					'tax_input'      => array(
						'ext_label'       => array( '0', (string) $ids['ext_label'] ),
						'ext_held'        => array( '0', (string) $ids['ext_held'] ),
						'ext_ticket_kind' => 'Crash, Bug',
						'post_tag'        => 'Urgent',
					),
				)
			);
		},
	),
	// A type with tags and no categories: the category sent is left out.
	'admin-own-posts-bulk-edit-tags' => array(
		'setup'  => function () use ( $posts_admin_own ) {
			$posts_admin_own( array( 970 => array( 'ext_lease', 'publish' ) ) )();
			register_taxonomy_for_object_type( 'post_tag', 'ext_lease' );
		},
		'action' => function () use ( $posts_admin_edit ) {
			$posts_admin_edit(
				array(
					'post_type'      => 'ext_lease',
					'action'         => 'edit',
					'bulk_edit'      => 'Update',
					'post'           => array( '970' ),
					'post_author'    => '-1',
					'comment_status' => '',
					'ping_status'    => '',
					'_status'        => '-1',
					'post_category'  => array( '0', '1' ),
					'tax_input'      => array( 'post_tag' => 'Urgent' ),
				)
			);
		},
	),
	// A type with categories and no tags.
	'admin-own-posts-bulk-edit-categories' => array(
		'setup'  => function () use ( $posts_admin_own ) {
			register_post_type( 'ext_doc', array( 'public' => true, 'hierarchical' => true ) );
			$posts_admin_own( array( 970 => array( 'ext_doc', 'publish' ) ) )();
			register_taxonomy_for_object_type( 'category', 'ext_doc' );
		},
		'action' => function () use ( $posts_admin_edit ) {
			$posts_admin_edit(
				array(
					'post_type'      => 'ext_doc',
					'action'         => 'edit',
					'bulk_edit'      => 'Update',
					'post'           => array( '970' ),
					'post_author'    => '-1',
					'comment_status' => '',
					'ping_status'    => '',
					'_status'        => '-1',
					'post_category'  => array( '0', '1' ),
				)
			);
		},
	),
	// A ticket with a term of the type's taxonomy, whose count follows its
	// status and whose relationship goes with it.
	'admin-own-post-trash-term'    => array(
		'setup'  => $posts_admin_own( array( 970 => array( 'ext_ticket', 'publish' ) ), array( 970 => 'Bug' ) ),
		'action' => function () use ( $posts_admin_post ) {
			$posts_admin_post( 970, 'trash' );
		},
	),
	'admin-own-post-untrash-term'  => array(
		'setup'  => $posts_admin_own( array( 970 => array( 'ext_ticket', 'trash' ) ), array( 970 => 'Bug' ) ),
		'action' => function () use ( $posts_admin_post ) {
			$posts_admin_post( 970, 'untrash' );
		},
	),
	'admin-own-post-delete-term'   => array(
		'setup'  => $posts_admin_own( array( 970 => array( 'ext_ticket', 'trash' ) ), array( 970 => 'Bug' ) ),
		'action' => function () use ( $posts_admin_post ) {
			$posts_admin_post( 970, 'delete' );
		},
	),
	'admin-own-posts-delete-term'  => array(
		'setup'  => $posts_admin_own( array( 970 => array( 'ext_ticket', 'publish' ) ), array( 970 => 'Bug' ) ),
		'action' => function () use ( $posts_admin_edit ) {
			$posts_admin_edit(
				array(
					'post_type' => 'ext_ticket',
					'action'    => 'delete',
					'post'      => array( '970' ),
				)
			);
		},
	),
);
