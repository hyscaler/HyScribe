<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// The write oracle's meta box saves of the block editor (SDK 0.10): the
// request its `requestMetaBoxUpdates()` posts to `post.php?post=<id>&
// action=edit&meta-box-loader=1`, with the base form's fields, the fields
// of the boxes of the plugin the test extension stands in for
// (reference/plugins/hyscribe-test, in its `ext_boxes` state) and the
// `comment_status`, `ping_status`, `sticky` and `post_author` it adds, run
// as post.php's case editpost runs it, past the checks, as the user the
// case names. users.sql (reference/rest/users.sql) adds an editor, an
// author, a contributor and a subscriber (701 to 704).

// The users of reference/rest/users.sql.
$boxes_users = function () {
	global $wpdb;
	$sql = preg_replace( '/^--.*$/m', '', file_get_contents( __DIR__ . '/users.sql' ) );
	foreach ( array_filter( array_map( 'trim', explode( ";\n", $sql ) ) ) as $statement ) {
		$wpdb->query( rtrim( $statement, ';' ) );
	}
	foreach ( array( 701, 702, 703, 704 ) as $id ) {
		clean_user_cache( $id );
	}
};

// A post of `$type` and `$status` by `$author`.
$boxes_post = function ( $type, $status, $author ) {
	return wp_insert_post(
		array(
			'post_type'    => $type,
			'post_title'   => 'A meta box post',
			'post_content' => 'Its content.',
			'post_status'  => $status,
			'post_author'  => $author,
		),
		true
	);
};

// The editor's request for the post `$id` as user `$user`: the fields of
// the boxes `$names` valid, a bad nonce for `$bad`, and `$more` as given.
$boxes_save = function ( $id, $user, $names, $more = array(), $bad = array() ) use ( $admin_block, $admin_run ) {
	wp_set_current_user( $user );
	update_option( 'ext_boxes', 'on' );
	include_once __DIR__ . '/plugins/hyscribe-test.php';
	$post   = get_post( $id );
	$fields = array();
	foreach ( $names as $name => $value ) {
		$fields[ $name . '_nonce' ] = in_array( $name, $bad, true ) ? '0123456789' : wp_create_nonce( 'ext_box_' . $name );
		$fields[ $name ]            = $value;
	}
	$_GET     = array(
		'post'                  => (string) $id,
		'action'                => 'edit',
		'meta-box-loader'       => '1',
		'meta-box-loader-nonce' => wp_create_nonce( 'meta-box-loader' ),
	);
	$_POST    = wp_slash(
		$fields + $more + array(
			'_wpnonce'              => wp_create_nonce( "update-post_$id" ),
			'_wp_http_referer'      => "/wp-admin/post.php?post=$id&action=edit",
			'user_ID'               => (string) $user,
			'action'                => 'editpost',
			'originalaction'        => 'editpost',
			'post_type'             => $post->post_type,
			'original_post_status'  => $post->post_status,
			'referredby'            => '',
			'post_ID'               => (string) $id,
			'meta-box-order-nonce'  => wp_create_nonce( 'meta-box-order' ),
			'closedpostboxesnonce'  => wp_create_nonce( 'closedpostboxes' ),
			'samplepermalinknonce'  => wp_create_nonce( 'samplepermalink' ),
			'comment_status'        => $post->comment_status,
			'ping_status'           => $post->ping_status,
			'post_author'           => (string) $post->post_author,
		)
	);
	$_REQUEST = array_merge( $_GET, $_POST );
	$code     = $admin_block( 'post.php', "\n\tcase 'editpost':\n", "\n\tcase '" );
	$admin_run(
		function () use ( $id, $code ) {
			global $post_type, $post_type_object, $post;
			$post_id          = $id;
			$post             = get_post( $id );
			$post_type        = $post->post_type;
			$post_type_object = get_post_type_object( $post_type );
			eval( $code );
		}
	);
};

$boxes_values = array(
	'ext_box_side'        => 'A "side" value & <b>more</b>',
	'ext_box_normal'      => 'Normal',
	'ext_box_late'        => 'Late \\ slash',
	'ext_box_adv'         => 'Advanced',
	'ext_box_normal_core' => 'Core',
);

return array(
	'admin-meta-boxes-post'              => array(
		'setup'  => $boxes_users,
		'action' => function () use ( $boxes_save, $boxes_values ) {
			$boxes_save( 1, 1, $boxes_values, array( 'sticky' => 'true' ) );
		},
	),
	'admin-meta-boxes-page'              => array(
		'setup'  => $boxes_users,
		'action' => function () use ( $boxes_save ) {
			$boxes_save(
				2,
				1,
				array(
					'ext_box_normal'    => 'Page normal',
					'ext_box_page_side' => 'Page side',
					'ext_box_adv'       => 'Page advanced',
				)
			);
		},
	),
	'admin-meta-boxes-editor-other-post' => array(
		'setup'  => $boxes_users,
		'action' => function () use ( $boxes_save, $boxes_values ) {
			$boxes_save( 1, 701, $boxes_values );
		},
	),
	'admin-meta-boxes-author-own'        => array(
		'setup'  => function () use ( $boxes_users, $boxes_post ) {
			$boxes_users();
			return $boxes_post( 'post', 'publish', 702 );
		},
		'action' => function ( $id ) use ( $boxes_save, $boxes_values ) {
			$boxes_save( $id, 702, $boxes_values );
		},
	),
	'admin-meta-boxes-author-other'      => array(
		'setup'  => $boxes_users,
		'action' => function () use ( $boxes_save, $boxes_values ) {
			$boxes_save( 1, 702, $boxes_values );
		},
	),
	'admin-meta-boxes-author-other-page' => array(
		'setup'  => $boxes_users,
		'action' => function () use ( $boxes_save ) {
			$boxes_save( 2, 702, array( 'ext_box_normal' => 'Normal' ) );
		},
	),
	'admin-meta-boxes-contributor-draft' => array(
		'setup'  => function () use ( $boxes_users, $boxes_post ) {
			$boxes_users();
			return $boxes_post( 'post', 'draft', 703 );
		},
		'action' => function ( $id ) use ( $boxes_save, $boxes_values ) {
			$boxes_save( $id, 703, $boxes_values, array( 'sticky' => 'true' ) );
		},
	),
	'admin-meta-boxes-bad-nonce'         => array(
		'setup'  => $boxes_users,
		'action' => function () use ( $boxes_save, $boxes_values ) {
			$boxes_save( 1, 1, $boxes_values, array(), array( 'ext_box_side', 'ext_box_adv' ) );
		},
	),
	'admin-meta-boxes-new-post'          => array(
		'setup'  => function () use ( $boxes_users, $boxes_post ) {
			$boxes_users();
			return $boxes_post( 'post', 'auto-draft', 1 );
		},
		'action' => function ( $id ) use ( $boxes_save, $boxes_values ) {
			$boxes_save( $id, 1, $boxes_values, array( 'auto_draft' => '1' ) );
		},
	),
);
