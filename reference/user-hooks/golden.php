<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// What user_has_cap is handed and what an answer decides, and when
// clear_auth_cookie fires, over users inserted in a transaction that is
// rolled back. Lines are
//   user<TAB>ID<TAB>hex(stored wp_capabilities)
//   has<TAB>user<TAB>capability<TAB>hex(serialized args)<TAB>hex(serialized answer)<TAB>hex(serialized arguments)<TAB>0 or 1
//   fired<TAB>case<TAB>hooks in order
// An answer is an array over $allcaps, or null in its place; the
// arguments keep $user's ID, caps, cap_key, roles and allcaps.
define( 'DISABLE_WP_CRON', true );
$_SERVER['REMOTE_ADDR'] = '127.0.0.1';
ob_start();
require '/var/www/html/wp-load.php';
require_once ABSPATH . 'wp-admin/includes/user.php';
global $wpdb;
$wpdb->query( 'START TRANSACTION' );
add_filter( 'send_auth_cookies', '__return_false' );
add_filter( 'pre_wp_mail', '__return_true' );

$ids = array(
	1,
	wp_insert_user( array( 'user_login' => 'has_author', 'user_pass' => 'x', 'role' => 'author' ) ),
	wp_insert_user( array( 'user_login' => 'has_subscriber', 'user_pass' => 'x', 'role' => 'subscriber' ) ),
);
( new WP_User( $ids[1] ) )->add_cap( 'ext_own' );
( new WP_User( $ids[1] ) )->add_cap( 'ext_off', false );
$lines = array();
foreach ( $ids as $id ) {
	$stored  = $wpdb->get_var( $wpdb->prepare( "SELECT meta_value FROM $wpdb->usermeta WHERE user_id = %d AND meta_key = %s", $id, $wpdb->prefix . 'capabilities' ) );
	$lines[] = "user\t$id\t" . bin2hex( $stored );
}

$answer = array();
$given  = null;
add_filter(
	'user_has_cap',
	function ( ...$args ) use ( &$answer, &$given ) {
		$user    = $args[3];
		$args[3] = array(
			'ID'      => $user->ID,
			'caps'    => $user->caps,
			'cap_key' => $user->cap_key,
			'roles'   => $user->roles,
			'allcaps' => $user->allcaps,
		);
		$given = $args;
		return is_array( $answer ) ? array_merge( $args[0], $answer ) : $answer;
	},
	10,
	4
);
$cases = array(
	array( 'ext_own', array(), array() ),
	array( 'ext_own', array(), array( 'ext_own' => false ) ),
	array( 'ext_own', array( 7 ), array( 'ext_own' => true ) ),
	array( 'ext_own', array( 7, 'more' ), array( 'ext_own' => 1 ) ),
	array( 'ext_own', array(), array( 'ext_own' => '0' ) ),
	array( 'ext_off', array(), array() ),
	array( 'ext_off', array(), array( 'ext_off' => 'yes' ) ),
	array( 'ext_own', array(), null ),
	array( 'exist', array(), array( 'exist' => false ) ),
	array( 'do_not_allow', array(), array( 'do_not_allow' => true ) ),
	array( 'edit_posts', array(), array() ),
	array( 'resume_plugins', array(), array() ),
	array( 'view_site_health_checks', array(), array() ),
	array( 1, array(), array() ),
	array( 'edit_post', array( 1 ), array() ),
);
foreach ( $ids as $id ) {
	foreach ( $cases as list( $cap, $args, $answer ) ) {
		$given   = null;
		$has     = @user_can( $id, $cap, ...$args );
		$lines[] = "has\t$id\t$cap\t" . bin2hex( serialize( $args ) ) . "\t" . bin2hex( serialize( $answer ) ) . "\t" . bin2hex( serialize( $given ) ) . "\t" . (int) $has;
	}
}
$answer = array();

$fired = array();
foreach ( array( 'clear_auth_cookie', 'set_auth_cookie', 'set_logged_in_cookie', 'wp_logout' ) as $hook ) {
	add_action(
		$hook,
		function () use ( $hook, &$fired ) {
			$fired[] = $hook;
		}
	);
}
$record = function ( $name, $run ) use ( &$fired, &$lines ) {
	$fired = array();
	$run();
	$lines[] = "fired\t$name\t" . implode( ' ', $fired );
};
wp_set_current_user( $ids[1] );
$record( 'own-password', fn() => wp_update_user( array( 'ID' => $ids[1], 'user_pass' => 'other' ) ) );
$record( 'own-name', fn() => wp_update_user( array( 'ID' => $ids[1], 'first_name' => 'Ann' ) ) );
$record( 'other-password', fn() => wp_update_user( array( 'ID' => $ids[2], 'user_pass' => 'other' ) ) );
$record( 'logout', fn() => wp_logout() );

$wpdb->query( 'ROLLBACK' );
ob_end_clean();
echo implode( "\n", $lines ), "\n";
