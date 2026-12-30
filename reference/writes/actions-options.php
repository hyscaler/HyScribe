<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// The write oracle's Settings saves (MVP 3.5), loaded beside actions.php:
// options.php, the Permalinks screen's save and the Privacy screen's
// actions, taken from WordPress's own source and run over the request
// hs-admin's handlers get, past the checks, with `exit` a return. The
// oracle defines WP_HOME and WP_SITEURL; these cases run as a site without
// them, as HyScribe's tests do, so the addresses can be saved.

// The addresses as the options hold them.
$admin = function () {
	remove_filter( 'option_home', '_config_wp_home' );
	remove_filter( 'option_siteurl', '_config_wp_siteurl' );
};

// `$_GET` and `$_POST` as wp_magic_quotes() leaves them.
$request = function ( $post, $get = array() ) {
	$_GET     = wp_slash( $get );
	$_POST    = wp_slash( $post );
	$_REQUEST = array_merge( $_GET, $_POST );
};

// The part of wp-admin/$file from $from up to $to.
$source = function ( $file, $from, $to ) use ( $admin_code ) {
	$code = $admin_code( $file, '/(' . preg_quote( $from, '/' ) . '.*?)' . preg_quote( $to, '/' ) . '/s' );
	return str_replace( array( "! defined( 'WP_SITEURL' )", "! defined( 'WP_HOME' )" ), 'true', $code );
};

// options.php's handling of its request, up to its page.
$options_php = function () use ( $source ) {
	eval( $source( 'options.php', '$action      =', "require_once ABSPATH . 'wp-admin/admin-header.php';" ) );
};

// A save of the options page $page with the fields $fields.
$save = function ( $page, $fields ) use ( $admin, $request, $options_php ) {
	$admin();
	$request(
		array_merge(
			array(
				'option_page'      => $page,
				'action'           => 'update',
				'_wpnonce'         => wp_create_nonce( "$page-options" ),
				'_wp_http_referer' => "/wp-admin/options-$page.php",
			),
			$fields
		)
	);
	$options_php();
};

// A pending change of the admin email, as update_option_new_admin_email() leaves it.
// Its admin hook is off here: it would replace the known hash with a random one.
$pending = function () {
	remove_action( 'add_option_new_admin_email', 'update_option_new_admin_email' );
	add_option(
		'adminhash',
		array(
			'hash'     => '0123456789abcdef0123456789abcdef',
			'newemail' => 'new@example.test',
		),
		'',
		false
	);
	add_option( 'new_admin_email', 'new@example.test' );
};

// Pretty permalinks, as a request on such a site starts with them: the
// taxonomies registered again add their archives' structures.
$postname = function () {
	$GLOBALS['wp_rewrite']->set_permalink_structure( '/%postname%/' );
	create_initial_taxonomies();
};

// What options.php keeps after a save.
$kept = function () {
	set_transient(
		'settings_errors',
		array(
			array(
				'setting' => 'general',
				'code'    => 'settings_updated',
				'message' => 'Settings saved.',
				'type'    => 'success',
			),
		),
		30
	);
};

// The settings the plugin the test extension stands in for registers on
// admin_init (reference/plugins/hyscribe-test), its own callbacks run alone.
$plugin_settings = function () {
	global $wp_filter;
	$before = isset( $wp_filter['admin_init'] ) ? $wp_filter['admin_init']->callbacks : array();
	include_once __DIR__ . '/plugins/hyscribe-test.php';
	foreach ( $wp_filter['admin_init']->callbacks as $priority => $callbacks ) {
		foreach ( array_diff_key( $callbacks, $before[ $priority ] ?? array() ) as $callback ) {
			$callback['function']();
		}
	}
};

// All Settings' save (options.php's own page) of $fields.
$save_all = function ( $fields ) use ( $admin, $request, $options_php ) {
	$admin();
	$request(
		array_merge(
			array(
				'option_page'      => 'options',
				'action'           => 'update',
				'_wpnonce'         => wp_create_nonce( 'options-options' ),
				'_wp_http_referer' => '/wp-admin/options.php',
			),
			$fields
		)
	);
	$options_php();
};

// options-head.php's settings_errors() on the screen sent back.
$shown = function () use ( $admin, $request ) {
	$admin();
	$request( array(), array( 'settings-updated' => 'true' ) );
	get_settings_errors();
};

// A permalink structure and bases as the Permalinks screen's save sets
// them, the taxonomies registered again as the next request registers them.
$permalinks_set = function ( $structure, $category_base = '', $tag_base = '' ) {
	return function () use ( $structure, $category_base, $tag_base ) {
		global $wp_rewrite;
		$wp_rewrite->set_permalink_structure( $structure );
		$wp_rewrite->set_category_base( $category_base );
		$wp_rewrite->set_tag_base( $tag_base );
		create_initial_taxonomies();
	};
};

// A view of the Permalinks screen, whose flush_rewrite_rules() refreshes
// the rules; soft, as the .htaccess a hard flush writes is no row.
$permalinks_view = function () use ( $admin ) {
	$admin();
	flush_rewrite_rules( false );
};

return array(
	// Every General field changed: a custom date format, a UTC offset, a new
	// admin email, which waits for its confirmation, and an HTTPS home on a
	// site no longer fresh, which then needs its content migrated and
	// refreshes the rewrite rules.
	'admin-options-general'        => array(
		'setup'  => function () use ( $postname ) {
			$postname();
			update_option( 'fresh_site', '0' );
		},
		'action' => function () use ( $save ) {
			$save(
				'general',
				array(
					'blogname'           => 'An "Oracle" <b>site</b> & co',
					'blogdescription'    => ' Just a tagline ',
					'siteurl'            => 'http://default-install.test',
					'home'               => 'https://default-install.test/',
					'new_admin_email'    => 'Oracle@Example.test',
					'users_can_register' => '1',
					'default_role'       => 'editor',
					'WPLANG'             => '',
					'timezone_string'    => 'UTC+5.5',
					'date_format'        => '\c\u\s\t\o\m',
					'date_format_custom' => 'j F Y',
					'time_format'        => 'H:i',
					'time_format_custom' => 'g:i A',
					'start_of_week'      => '0',
					'site_icon'          => '0',
				)
			);
		},
	),
	// Fields PHP refuses: an unknown time zone, a site address and an email
	// that are not one, each a settings error, and nothing saved of them; a
	// home on another host, which needs no HTTPS migration.
	'admin-options-general-errors' => array(
		'setup'  => function () {
			update_option( 'https_migration_required', true );
		},
		'action' => function () use ( $save ) {
			$save(
				'general',
				array(
					'blogname'        => 'HyScribe Default Install',
					'siteurl'         => 'default-install.test',
					'home'            => 'http://example.test',
					'new_admin_email' => 'not an email',
					'timezone_string' => 'Mars/Base',
					'date_format'     => 'F j, Y',
					'time_format'     => 'g:i a',
					'start_of_week'   => '1',
					'default_role'    => 'king',
				)
			);
		},
	),
	// A Site Icon chosen, posted as the hidden field holds it, with leading
	// zeros that absint() drops.
	'admin-options-general-icon'   => array(
		'action' => function () use ( $save ) {
			$save(
				'general',
				array(
					'blogname'        => 'HyScribe Default Install',
					'siteurl'         => 'http://default-install.test',
					'home'            => 'http://default-install.test',
					'new_admin_email' => get_option( 'admin_email' ),
					'timezone_string' => 'UTC',
					'date_format'     => 'F j, Y',
					'time_format'     => 'g:i a',
					'start_of_week'   => '1',
					'default_role'    => 'subscriber',
					'site_icon'       => '00961',
				)
			);
		},
	),
	// Post via email off, as hs-admin's look turns it off: its mail server
	// fields are posted and ignored.
	'admin-options-writing'        => array(
		'action' => function () use ( $save ) {
			add_filter( 'enable_post_by_email_configuration', '__return_false' );
			$save(
				'writing',
				array(
					'default_category'       => '2',
					'default_post_format'    => 'aside',
					'mailserver_url'         => 'mail.example.test<b>x</b>',
					'mailserver_port'        => '-995',
					'mailserver_login'       => 'oracle@example.test',
					'mailserver_pass'        => 'a <secret>',
					'default_email_category' => '1',
					'ping_sites'             => "https://rpc.pingomatic.com/\n\n  http://example.test/x  \njavascript:alert(1)",
				)
			);
		},
	),
	// A static front page, which refreshes the rewrite rules.
	'admin-options-reading'        => array(
		'setup'  => $postname,
		'action' => function () use ( $save ) {
			$save(
				'reading',
				array(
					'posts_per_page' => '-7',
					'posts_per_rss'  => '0',
					'rss_use_excerpt' => '1',
					'show_on_front'  => 'page',
					'page_on_front'  => '2',
					'page_for_posts' => '0',
					'blog_public'    => '0',
				)
			);
		},
	),
	// Unchecked boxes are not sent, and save as empty.
	'admin-options-discussion'     => array(
		'action' => function () use ( $save ) {
			$save(
				'discussion',
				array(
					'default_comment_status'  => 'open',
					'require_name_email'      => '1',
					'comment_max_links'       => '-3',
					'moderation_keys'         => "spam\n spam \n\nviagra",
					'disallowed_keys'         => "\n",
					'close_comments_days_old' => '14.5',
					'thread_comments'         => '1',
					'thread_comments_depth'   => '7',
					'comments_per_page'       => 'x',
					'default_comments_page'   => 'oldest',
					'comment_order'           => 'desc',
					'avatar_rating'           => 'PG',
					'avatar_default'          => 'identicon',
				)
			);
		},
	),
	'admin-options-media'          => array(
		'action' => function () use ( $save ) {
			$save(
				'media',
				array(
					'thumbnail_size_w' => '200',
					'thumbnail_size_h' => 'x',
					'medium_size_w'    => '300',
					'medium_size_h'    => '300',
					'large_size_w'     => '2048',
					'large_size_h'     => '1024.9',
				)
			);
		},
	),
	// The settings group of the plugin the test extension stands in for:
	// its option saved through its sanitize callback, a field it did not
	// register ignored.
	'admin-options-plugin'         => array(
		'action' => function () use ( $plugin_settings, $save ) {
			$plugin_settings();
			$save(
				'hyscribe_test',
				array(
					'ext_title' => ' Hello <b>World</b>! ',
					'ext_hooks' => 'admin',
				)
			);
		},
	),
	// All Settings: the options page_options names, trimmed, each saved as
	// update_option() sanitizes it, one not sent saved empty, a changed admin
	// email with its notice to the old address.
	'admin-options-all'            => array(
		'action' => function () use ( $save_all ) {
			$save_all(
				array(
					'page_options'    => 'blogname, blogdescription,admin_email,oracle_new,oracle_unsent,posts_per_page,blogname',
					'blogname'        => ' All <i>settings</i> & co ',
					'blogdescription' => "Two\nlines ",
					'admin_email'     => 'Oracle@Example.test',
					'oracle_new'      => '  kept as text ',
					'posts_per_page'  => '-4',
					'oracle_other'    => 'not listed',
				)
			);
		},
	),
	// All Settings without page_options: the save fails.
	'admin-options-all-none'       => array(
		'action' => function () use ( $save_all ) {
			$save_all( array( 'blogname' => 'Unsaved' ) );
		},
	),
	// The privacy group has no options left: the save fails.
	'admin-options-privacy'        => array(
		'action' => function () use ( $save ) {
			$save( 'privacy', array( 'blog_public' => '0' ) );
		},
	),
	'admin-options-permalink'      => array(
		'action' => function () use ( $admin, $request, $source ) {
			global $wp_rewrite;
			$admin();
			$request(
				array(
					'selection'           => 'custom',
					'permalink_structure' => 'archives//%post_id%#',
					'category_base'       => 'topics/ ',
					'tag_base'            => '#',
					'wp_random_base'      => '//any#/base',
					'_wpnonce'            => wp_create_nonce( 'update-permalink' ),
				)
			);
			// What the screen sets before, on Apache with mod_rewrite.
			$home_path           = ABSPATH;
			$iis7_permalinks     = false;
			$is_nginx            = false;
			$is_caddy            = false;
			$permalink_structure = get_option( 'permalink_structure' );
			$index_php_prefix    = '';
			$blog_prefix         = '';
			eval( $source( 'options-permalink.php', '$category_base = get_option', 'flush_rewrite_rules();' ) );
		},
	),
	// A pending email change confirmed with its key, and one dismissed.
	'admin-options-adminhash'      => array(
		'setup'  => $pending,
		'action' => function () use ( $admin, $request, $options_php ) {
			$admin();
			$request( array(), array( 'adminhash' => '0123456789abcdef0123456789abcdef' ) );
			$options_php();
		},
	),
	'admin-options-dismiss'        => array(
		'setup'  => $pending,
		'action' => function () use ( $admin, $request, $options_php ) {
			$admin();
			$request(
				array(),
				array(
					'dismiss'  => 'new_admin_email',
					'_wpnonce' => wp_create_nonce( 'dismiss-1-new_admin_email' ),
				)
			);
			$options_php();
		},
	),
	// options-privacy.php's new draft of the suggested policy.
	'admin-privacy-create'         => array(
		'action' => function () use ( $admin, $request, $source ) {
			$admin();
			$request(
				array(
					'action'   => 'create-privacy-page',
					'_wpnonce' => wp_create_nonce( 'create-privacy-page' ),
				)
			);
			$action = $_POST['action'];
			eval( $source( 'options-privacy.php', 'if ( ! empty( $action ) ) {', '// If a Privacy Policy page ID is available' ) );
		},
	),
	// The screen a save sends back shows the notices it kept and deletes
	// them, so a reload does not show them again; an expired one is deleted.
	'admin-options-notice-shown'   => array(
		'setup'  => $kept,
		'action' => $shown,
	),
	'admin-options-notice-expired' => array(
		'setup'  => function () use ( $kept ) {
			$kept();
			update_option( '_transient_timeout_settings_errors', time() - 60 );
		},
		'action' => $shown,
	),
	// The Permalinks screen's view under each structure it offers but plain
	// (whose rules stay empty), the rules left as the default install keeps
	// them: none.
	'admin-permalink-view-day'     => array(
		'setup'  => $permalinks_set( '/%year%/%monthnum%/%day%/%postname%/' ),
		'action' => $permalinks_view,
	),
	'admin-permalink-view-month'   => array(
		'setup'  => $permalinks_set( '/%year%/%monthnum%/%postname%/' ),
		'action' => $permalinks_view,
	),
	'admin-permalink-view-numeric' => array(
		'setup'  => $permalinks_set( '/archives/%post_id%' ),
		'action' => $permalinks_view,
	),
	'admin-permalink-view-postname' => array(
		'setup'  => $permalinks_set( '/%postname%/' ),
		'action' => $permalinks_view,
	),
	'admin-permalink-view-custom'  => array(
		'setup'  => $permalinks_set( '/%category%/%author%/%postname%/', '/topics', '/labels' ),
		'action' => $permalinks_view,
	),
	// A structure change after rules were stored: numeric permalinks with a
	// static front page, whose update_home_siteurl() flushes, then post names.
	'admin-permalink-view-changed' => array(
		'setup'  => function () use ( $permalinks_set, $admin ) {
			global $wp_rewrite;
			$admin();
			$permalinks_set( '/archives/%post_id%' )();
			$top = $wp_rewrite->extra_rules_top;
			update_option( 'show_on_front', 'page' );
			update_option( 'page_on_front', '2' );
			// rewrite_rules() merged the old taxonomy rules into extra_rules_top,
			// which the next request, the view, starts without.
			$wp_rewrite->extra_rules_top = $top;
			$permalinks_set( '/%postname%/' )();
		},
		'action' => $permalinks_view,
	),
);
