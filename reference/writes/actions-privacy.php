<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// The write oracle's actions of personal data requests (MVP 8.3), beside
// actions.php: WordPress's own functions over what wp-login.php hands them,
// with mail taken as sent, as HyScribe answers until its transport sends it.

// Privacy requests written raw, as the cron oracle writes them: a pending
// export and erasure, a failed one, a confirmed one nobody was told of, one
// they were told of, and a completed one.
$privacy_requests = function () {
	global $wpdb;
	$ids = array();
	foreach ( array(
		array( 'export_personal_data', 'request-pending' ),
		array( 'remove_personal_data', 'request-pending' ),
		array( 'export_personal_data', 'request-failed' ),
		array( 'export_personal_data', 'request-confirmed' ),
		array( 'remove_personal_data', 'request-confirmed' ),
		array( 'export_personal_data', 'request-completed' ),
		array( 'export_personal_data', 'request-pending' ),
	) as list( $name, $status ) ) {
		$wpdb->insert(
			$wpdb->posts,
			array(
				'post_author'           => 0,
				'post_date'             => '2020-01-01 00:00:00',
				'post_date_gmt'         => '2020-01-01 00:00:00',
				'post_content'          => '[]',
				'post_title'            => 'reader@example.test',
				'post_excerpt'          => '',
				'post_status'           => $status,
				'post_password'         => 'a-request-key',
				'post_name'             => $name,
				'to_ping'               => '',
				'pinged'                => '',
				'post_modified'         => '2020-01-01 00:00:00',
				'post_modified_gmt'     => '2020-01-01 00:00:00',
				'post_content_filtered' => '',
				'post_type'             => 'user_request',
				'comment_status'        => 'closed',
				'ping_status'           => 'closed',
			)
		);
		$ids[] = $wpdb->insert_id;
	}
	// The erasure confirmed already told the admin.
	update_post_meta( $ids[4], '_wp_admin_notified', true );
	return $ids;
};

$forms = array();
foreach ( array( 'add', 'confirmed', 'retry', 'resend', 'complete', 'delete' ) as $case ) {
	$forms[ "admin-privacy-$case" ] = array(
		'setup'  => function () use ( $case ) {
			require_once ABSPATH . 'wp-admin/includes/admin.php';
			add_filter( 'pre_wp_mail', '__return_true' );
			if ( in_array( $case, array( 'add', 'confirmed' ), true ) ) {
				return 0;
			}
			return wp_create_user_request( 'visitor@example.test', 'export_personal_data', array(), 'confirmed' );
		},
		'action' => function ( $id ) use ( $case ) {
			if ( ! $id ) {
				$kind = 'add' === $case ? 'export' : 'remove';
				$_POST = array(
					'action'                                => "add_{$kind}_personal_data_request",
					'type_of_action'                        => "{$kind}_personal_data",
					'username_or_email_for_privacy_request' => 'add' === $case ? 'visitor@example.test' : 'admin',
					'_wpnonce'                              => wp_create_nonce( 'personal-data-request' ),
				);
				if ( 'add' === $case ) {
					$_POST['send_confirmation_email'] = '1';
				}
			} elseif ( 'retry' === $case ) {
				$_POST = array( 'privacy_action_email_retry' => array( $id => '' ), '_wpnonce' => wp_create_nonce( 'bulk-privacy_requests' ) );
			} else {
				$_POST = array( 'action' => $case, 'request_id' => array( $id ), '_wpnonce' => wp_create_nonce( 'bulk-privacy_requests' ) );
			}
			$_REQUEST = $_POST;
			_wp_personal_data_handle_actions();
			_wp_personal_data_cleanup_requests();
			if ( isset( $_REQUEST['request_id'] ) ) {
				set_current_screen( 'export-personal-data' );
				$table = _get_list_table( 'WP_Privacy_Data_Export_Requests_List_Table', array( 'plural' => 'privacy_requests', 'singular' => 'privacy_request' ) );
				$table->process_bulk_action();
			}
		},
	);
}

return $forms + array(
	// The confirmation link: each request, a post that is no request, and a
	// pending request under a negative ID, whose status wp_update_post() leaves.
	'login-confirm-request' => array(
		'setup'  => $privacy_requests,
		'action' => function ( $ids ) {
			add_filter( 'pre_wp_mail', '__return_true' );
			foreach ( array_merge( array_slice( $ids, 0, 6 ), array( 1, -$ids[6] ) ) as $id ) {
				do_action( 'user_request_action_confirmed', $id );
			}
		},
	),
);
