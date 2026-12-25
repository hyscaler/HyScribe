<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// What the write oracle's actions share, required by actions.php before
// the actions-*.php files, which see these variables.

// The admin's code and hooks, loaded for every action: get_editable_roles(),
// the Ajax handlers, wp_delete_user(), set_current_screen() and the like.
require_once ABSPATH . 'wp-admin/includes/admin.php';
require_once ABSPATH . 'wp-admin/includes/ajax-actions.php';

// The code of `wp-admin/$file` that `$pattern` captures first, with its
// `exit;` and `die();` a return.
$admin_code = function ( $file, $pattern ) {
	preg_match( $pattern, file_get_contents( ABSPATH . "wp-admin/$file" ), $found );
	return str_replace( array( 'exit;', 'die();' ), 'return;', $found[1] );
};

// The code of `wp-admin/$file` after `$from` up to `$to`.
$admin_block = function ( $file, $from, $to ) use ( $admin_code ) {
	return $admin_code( $file, '/' . preg_quote( $from, '/' ) . '(.*?)' . preg_quote( $to, '/' ) . '/s' );
};

// Runs `$run` with what it prints dropped, and wp_die() or a redirect
// ending it as exit would; as an admin-ajax.php request with `$ajax`.
$admin_run = function ( $run, $ajax = false ) {
	$stop     = fn() => fn() => throw new Exception( 'stopped' );
	$redirect = fn() => throw new Exception( 'redirected' );
	add_filter( 'wp_die_handler', $stop );
	add_filter( 'wp_die_ajax_handler', $stop );
	add_filter( 'wp_redirect', $redirect );
	if ( $ajax ) {
		add_filter( 'wp_doing_ajax', '__return_true' );
	}
	ob_start();
	try {
		$run();
	} catch ( Exception $stopped ) {
		unset( $stopped );
	}
	ob_end_clean();
	remove_filter( 'wp_die_handler', $stop );
	remove_filter( 'wp_die_ajax_handler', $stop );
	remove_filter( 'wp_redirect', $redirect );
	remove_filter( 'wp_doing_ajax', '__return_true' );
};

// A user named `$login`, with `$more` of wp_insert_user()'s fields, made as
// outside the admin: without the admin's `dismissed_wp_pointers` hook.
$oracle_user = function ( $login, $more = array() ) {
	$pointers = array( 'WP_Internal_Pointers', 'dismiss_pointers_for_new_users' );
	remove_action( 'user_register', $pointers );
	$id = wp_insert_user(
		array_merge(
			array(
				'user_login' => $login,
				'user_pass'  => 'A pass phrase',
				'user_email' => "$login@example.test",
			),
			$more
		)
	);
	add_action( 'user_register', $pointers );
	return $id;
};

// A `wp_insert_post_data` callback that keeps what the save of a post, a page
// or a ticket hands it in the excerpt, an ID of the oracle's own as `other`.
$mark_insert_data = function () {
	add_filter(
		'wp_insert_post_data',
		function ( $data, $postarr, $unsanitized, $update ) {
			if ( in_array( $data['post_type'], array( 'post', 'page', 'ext_ticket' ), true ) ) {
				$data['post_excerpt'] = implode(
					'|',
					array(
						in_array( $postarr['ID'], array( 0, 1, 2, 970, 971 ), true ) ? $postarr['ID'] : 'other',
						$postarr['post_title'],
						$unsanitized['post_title'],
						$postarr['post_content'],
						$postarr['post_status'],
						$postarr['comment_status'],
						$postarr['post_author'],
						$postarr['post_name'] ?? '',
						$postarr['menu_order'],
						implode( ',', $postarr['post_category'] ?? array() ),
						$postarr['page_template'] ?? '',
						$update ? 'update' : 'new',
					)
				);
			}
			return $data;
		},
		10,
		4
	);
};
