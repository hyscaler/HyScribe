<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// One step of reference/block-templates/saves.list for golden.sh, in the PHP
// container: `php /dev/stdin step who kind method route body < saves.php`,
// printing what the step answered and the rows of /tmp/bt-rows.sql after it,
// each `answer<TAB>status<TAB>body`, `choices<TAB>type<TAB>JSON` or
// `row<TAB>label<TAB>line`. Under HyScribe's `DISALLOW_UNFILTERED_HTML`.
define( 'DISALLOW_UNFILTERED_HTML', true );
define( 'DISABLE_WP_CRON', true );
require '/var/www/html/wp-load.php';
require_once ABSPATH . 'wp-admin/includes/admin.php';
require_once ABSPATH . 'wp-admin/includes/ajax-actions.php';

list( , $step, $who, $kind, $method, $route, $body ) = array_pad( $argv, 7, '-' );
wp_set_current_user( 'editor' === $who ? 701 : 1 );

if ( 'rest' === $kind ) {
	$fields = strpos( $route, '/wp/v2/templates' ) === 0
		? 'id,slug,theme,type,source,origin,title,description,status,wp_id,has_theme_file,is_custom,author,author_text,original_source,plugin,content,deleted,previous'
		: 'id,template,status';
	list( $path, $query ) = explode( '?', $route, 2 ) + array( '', '' );
	$request              = new WP_REST_Request( $method, $path );
	parse_str( $query, $params );
	$params['_fields'] ??= $fields;
	$request->set_query_params( $params );
	if ( '-' !== $body ) {
		$request->set_header( 'content-type', 'application/json' );
		$request->set_body( $body );
	}
	$server   = rest_get_server();
	$response = rest_do_request( $request );
	$response = apply_filters( 'rest_post_dispatch', rest_ensure_response( $response ), $server, $request );
	echo "answer\t", $response->get_status(), "\t", wp_json_encode( $server->response_to_data( $response, false ) ), "\n";
} elseif ( 'quick' === $kind ) {
	// Quick Edit of the sample page, as the form holds it.
	$fields = array(
		'post_title'    => 'Sample Page',
		'post_name'     => 'sample-page',
		'mm'            => '10',
		'jj'            => '27',
		'aa'            => '2026',
		'hh'            => '08',
		'mn'            => '08',
		'ss'            => '15',
		'post_author'   => '1',
		'post_password' => '',
		'_status'       => 'publish',
		'screen'        => 'edit-page',
		'post_view'     => 'list',
		'action'        => 'inline-save',
		'post_type'     => 'page',
		'post_ID'       => '2',
		'edit_date'     => 'true',
		'post_status'   => '',
		'post_parent'   => '0',
		'menu_order'    => '0',
		'page_template' => $route,
	);
	foreach ( array( 'mm', 'jj', 'aa', 'hh', 'mn' ) as $unit ) {
		$fields[ "hidden_$unit" ] = $fields[ $unit ];
	}
	$_GET     = array();
	$_POST    = wp_slash( $fields + array( '_inline_edit' => wp_create_nonce( 'inlineeditnonce' ) ) );
	$_REQUEST = $_POST;
	$stop     = fn() => fn() => throw new Exception( 'stopped' );
	add_filter( 'wp_die_ajax_handler', $stop );
	add_filter( 'wp_doing_ajax', '__return_true' );
	ob_start();
	try {
		wp_ajax_inline_save();
	} catch ( Exception $stopped ) {
		unset( $stopped );
	}
	ob_end_clean();
} elseif ( 'choices' === $kind ) {
	$list = wp_get_theme()->get_page_templates( null, $route );
	ksort( $list );
	echo "choices\t$route\t", wp_json_encode( $list ), "\n";
} elseif ( 'sql' === $kind ) {
	global $wpdb;
	$wpdb->query( $route );
}

if ( 'choices' !== $kind ) {
	global $wpdb;
	foreach ( file( '/tmp/bt-rows.sql', FILE_IGNORE_NEW_LINES ) as $line ) {
		list( $label, $sql ) = explode( "\t", $line, 2 );
		foreach ( $wpdb->get_col( $sql ) as $row ) {
			echo "row\t$label\t$row\n";
		}
	}
}
