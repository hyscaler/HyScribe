<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// The write oracle's database upgrade (OQ-98, ADR 0003's 2026-12-11
// amendment), loaded beside actions.php. It runs over a site whose
// db_version is 61833 (a 7.0 or 7.1 install, the default fixture):
// wp-admin/upgrade.php's `wp_upgrade()`, its page's
// `delete_site_transient( 'update_core' )`, and what the next admin page
// does once `db_upgraded` is set (wp-admin/admin.php).

require_once ABSPATH . 'wp-admin/includes/upgrade.php';

// The states a real site leaves: options of old versions, a default option
// deleted, an expired transient and the core block CSS list.
$upgrade_legacy = function () {
	global $wpdb;
	update_option( 'can_compress_scripts', '1' );
	update_option( 'rss_' . str_repeat( 'a', 32 ), 'cache' );
	update_option( 'rss_' . str_repeat( 'b', 32 ) . '_ts', 'cache' );
	update_option( 'rss_other', 'kept' );
	update_option( 'use_bbcode', '1' );
	update_option( 'link_manager_enabled', 1 );
	update_option( 'active_plugins', array( 'a/a.php', 'widgets.php', 'b/b.php' ) );
	set_transient( 'wp_core_block_css_files', array( 'a.css' ), DAY_IN_SECONDS );
	update_option( '_transient_old', 'x', false );
	update_option( '_transient_timeout_old', time() - 100, false );
	update_option( '_transient_new', 'y', false );
	update_option( '_transient_timeout_new', time() + 1000, false );
	delete_option( 'blogdescription' );
	delete_option( 'comment_previously_approved' );
	delete_option( 'wp_attachment_pages_enabled' );
	delete_option( 'initial_db_version' );
	delete_option( 'wp_random_base' );
	$wpdb->query( "DELETE FROM {$wpdb->options} WHERE option_name = 'fresh_site'" );
};

// The fixture as the tests have it: PHP's first page views leave pattern
// caches and the core block CSS list, which a database from a site never
// upgraded may have too, but which the cases below set when they need them.
$upgrade_base = function () {
	global $wpdb;
	$wpdb->query( "DELETE FROM {$wpdb->options} WHERE option_name LIKE '%wp_theme_files_patterns-%' OR option_name LIKE '%wp_core_block_css_files'" );
	wp_cache_flush();
};

$upgrade_run = function () {
	wp_set_current_user( 1 );
	wp_upgrade();
};

// wp-admin/admin.php's first lines once `db_upgraded` is set.
$upgrade_next_load = function () {
	if ( get_option( 'db_upgraded' ) ) {
		flush_rewrite_rules();
		update_option( 'db_upgraded', false, true );
		do_action( 'after_db_upgrade' );
	}
};

return array(
	'admin-upgrade'                   => array( 'prepare' => $upgrade_base, 'action' => $upgrade_run ),
	'admin-upgrade-legacy'            => array(
		'prepare' => $upgrade_base,
		'setup'  => $upgrade_legacy,
		'action' => $upgrade_run,
	),
	'admin-upgrade-next-load'         => array(
		'prepare' => $upgrade_base,
		'setup'  => $upgrade_run,
		'action' => $upgrade_next_load,
	),
	'admin-upgrade-next-load-pretty'  => array(
		'prepare' => $upgrade_base,
		'setup'  => function () use ( $upgrade_run ) {
			update_option( 'permalink_structure', '/%year%/%monthnum%/%day%/%postname%/' );
			$upgrade_run();
		},
		'action' => $upgrade_next_load,
	),
	'admin-upgrade-page'              => array(
		'prepare' => $upgrade_base,
		'setup'  => function () {
			set_site_transient( 'update_core', (object) array( 'last_checked' => 1 ) );
		},
		'action' => function () {
			delete_site_transient( 'update_core' );
		},
	),
	// A site whose version is current: PHP writes nothing.
	'admin-upgrade-current'           => array(
		'nothing' => true,
		'prepare' => $upgrade_base,
		'setup'  => $upgrade_run,
		'action' => $upgrade_run,
	),
);
