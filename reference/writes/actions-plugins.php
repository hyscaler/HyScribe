<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// The write oracle's Plugins screen actions (MVP 11.3), loaded beside
// actions.php: plugins.php's `activate` and `deactivate` cases, taken from
// WordPress's own source and run over the request hs-admin's handlers get,
// past their checks, on the plugin the test extension stands in for
// (reference/plugins/hyscribe-test), which each case puts in the plugins
// folder and takes out after, loaded as wp-settings.php loads it when it
// is active. `active_plugins`, `recently_activated` and the plugin's own
// `ext_hooks` are set as each case starts from; an activation whose hook
// ends in a fatal error writes what it wrote before it.

$plugins_file = 'hyscribe-test/hyscribe-test.php';

// plugins.php's case `$action` on `$plugin`, as the administrator's request,
// with the variables plugins.php sets before it; activate_plugin()'s early
// redirect for a fatal error, a header only, is left out, as the oracle's
// redirects end the case.
$plugins_run = function ( $action, $plugin ) use ( $admin_code, $admin_run ) {
	set_current_screen( 'plugins' );
	$_GET     = array(
		'action'        => $action,
		'plugin'        => $plugin,
		'plugin_status' => 'all',
		'paged'         => '1',
		's'             => '',
		'_wpnonce'      => wp_create_nonce( "$action-plugin_$plugin" ),
	);
	$_REQUEST = $_GET;
	$code     = $admin_code( 'plugins.php', "/\t\tcase '$action':\n(.*?)\n\t\tcase '/s" );
	$code     = str_replace( "self_admin_url( 'plugins.php?error=true&plugin=' . urlencode( \$plugin ) )", "''", $code );
	$vars     = '$plugin = wp_unslash( $_REQUEST["plugin"] ); $status = "all"; $page = 1; $s = ""; ';
	$admin_run( fn() => eval( $vars . $code ) );
};

// A view of the Plugins screen: its list's prepare_items(), which keeps
// what recently_activated holds of the last week, then, as plugins.php does
// once its header is printed, validate_active_plugins().
$plugins_view = function () {
	set_current_screen( 'plugins' );
	_get_list_table( 'WP_Plugins_List_Table', array( 'screen' => 'plugins' ) )->prepare_items();
	validate_active_plugins();
};

// A case: the plugin installed, the options as given, then the action; the
// plugin's folder removed once the case has run.
$plugins_case = function ( $active, $recent, $action, $hooks = null ) use ( $plugins_file, $plugins_run, $plugins_view ) {
	return array(
		'setup'  => function () use ( $active, $recent, $hooks ) {
			$folder = WP_PLUGIN_DIR . '/hyscribe-test';
			wp_mkdir_p( $folder );
			copy( __DIR__ . '/plugins/hyscribe-test.php', "$folder/hyscribe-test.php" );
			wp_clean_plugins_cache();
			update_option( 'active_plugins', $active );
			if ( null !== $recent ) {
				update_option( 'recently_activated', $recent, false );
			}
			if ( null !== $hooks ) {
				update_option( 'ext_hooks', $hooks );
			}
		},
		'action' => function () use ( $action, $active, $plugins_file, $plugins_run, $plugins_view ) {
			if ( in_array( $plugins_file, $active, true ) ) {
				include_once WP_PLUGIN_DIR . "/$plugins_file";
			}
			try {
				'view' === $action ? $plugins_view() : $plugins_run( $action, $plugins_file );
			} catch ( Error $fatal ) {
				unset( $fatal );
			}
			unlink( WP_PLUGIN_DIR . '/hyscribe-test/hyscribe-test.php' );
			array_map( 'unlink', glob( WP_PLUGIN_DIR . '/hyscribe-test/assets/*' ) );
			is_dir( WP_PLUGIN_DIR . '/hyscribe-test/assets' ) && rmdir( WP_PLUGIN_DIR . '/hyscribe-test/assets' );
			rmdir( WP_PLUGIN_DIR . '/hyscribe-test' );
		},
	);
};

// A case that starts with the Sample Page in the trash and its ID in `ext_probe`.
$plugins_trashed = function ( $case ) {
	$setup         = $case['setup'];
	$case['setup'] = function () use ( $setup ) {
		$setup();
		wp_trash_post( 2 );
		update_option( 'ext_probe', 2 );
	};
	return $case;
};

// A case whose plugin has its placeholder image, a picture of the corpus,
// and whose files in the uploads folder are deleted after.
$plugins_uploads = function ( $case ) {
	$setup          = $case['setup'];
	$action         = $case['action'];
	$case['setup']  = function () use ( $setup ) {
		$setup();
		wp_mkdir_p( WP_PLUGIN_DIR . '/hyscribe-test/assets' );
		copy( __DIR__ . '/corpus/large.png', WP_PLUGIN_DIR . '/hyscribe-test/assets/placeholder.png' );
	};
	$case['action'] = function () use ( $action ) {
		$action();
		$base = wp_upload_dir()['basedir'];
		array_map( 'unlink', glob( "$base/ext-placeholder*.png" ) );
		foreach ( array( 'ext_uploads', 'ext-logs' ) as $folder ) {
			array_map( 'unlink', glob( "$base/$folder/{,.}*[!.]", GLOB_BRACE ) );
			rmdir( "$base/$folder" );
		}
	};
	return $case;
};

// A case whose plugin edits images: the placeholder's and a photo turned by
// its EXIF orientation; every file it makes in the uploads folder is deleted.
$plugins_images = function ( $case ) {
	$setup          = $case['setup'];
	$action         = $case['action'];
	$files          = function () {
		$found = array();
		$base  = wp_upload_dir()['basedir'];
		foreach ( new RecursiveIteratorIterator( new RecursiveDirectoryIterator( $base, FilesystemIterator::SKIP_DOTS ) ) as $file ) {
			$found[] = $file->getPathname();
		}
		return $found;
	};
	$kept           = array();
	$case['setup']  = function () use ( $setup, $files, &$kept ) {
		$setup();
		$kept   = $files();
		$assets = WP_PLUGIN_DIR . '/hyscribe-test/assets';
		wp_mkdir_p( $assets );
		copy( __DIR__ . '/corpus/large.png', "$assets/placeholder.png" );
		copy( __DIR__ . '/corpus/orient-6.jpg', "$assets/side.jpg" );
	};
	$case['action'] = function () use ( $action, $files, &$kept ) {
		$action();
		array_map( 'unlink', array_diff( $files(), $kept ) );
		rmdir( wp_upload_dir()['basedir'] . '/ext_uploads' );
	};
	return $case;
};

// A case run by a user with a locale of their own, with the locale switcher
// made as wp-settings.php makes it in a request of theirs to the admin.
$plugins_own_locale = function ( $case ) {
	$setup         = $case['setup'];
	$case['setup'] = function () use ( $setup ) {
		$setup();
		update_user_meta( 1, 'locale', 'tlh' );
		set_current_screen( 'plugins' );
		$GLOBALS['wp_locale_switcher'] = new WP_Locale_Switcher();
		$GLOBALS['wp_locale_switcher']->init();
	};
	return $case;
};

// A case run with the site in New York's time zone.
$plugins_zoned = function ( $case ) {
	$setup         = $case['setup'];
	$case['setup'] = function () use ( $setup ) {
		$setup();
		update_option( 'timezone_string', 'America/New_York' );
	};
	return $case;
};

// A case run with the site in a language whose files are gone: WPLANG is
// written past sanitize_option(), which takes only an installed language.
$plugins_german = function ( $case ) {
	$setup         = $case['setup'];
	$case['setup'] = function () use ( $setup ) {
		$setup();
		update_option( 'WPLANG', '' );
		$GLOBALS['wpdb']->update( $GLOBALS['wpdb']->options, array( 'option_value' => 'de_DE' ), array( 'option_name' => 'WPLANG' ) );
		wp_cache_flush();
		$GLOBALS['locale'] = null;
		if ( 'de_DE' !== get_locale() ) {
			fwrite( STDERR, "the site's locale did not change\n" );
			exit( 1 );
		}
		load_default_textdomain( 'de_DE' );
		$GLOBALS['wp_locale'] = new WP_Locale();
	};
	return $case;
};

// A case whose random characters are `k`s: the key wp_hash() stores for a
// plugin's scheme, which the tests set theirs to once they have checked it.
$plugins_fixed_key = function ( $case ) {
	$setup         = $case['setup'];
	$case['setup'] = function () use ( $setup ) {
		$setup();
		add_filter( 'random_password', fn() => str_repeat( 'k', 64 ) );
	};
	return $case;
};

$plugins_recent = array(
	$plugins_file => 4102444800,
	'old/old.php' => 1000000000,
);

return array(
	'admin-plugins-activate'            => $plugins_case( array(), null, 'activate' ),
	'admin-plugins-activate-sorted'     => $plugins_case( array( 'wordfence/wordfence.php' ), null, 'activate' ),
	'admin-plugins-activate-recent'     => $plugins_case( array(), $plugins_recent, 'activate' ),
	'admin-plugins-activate-posts'      => $plugins_case( array(), null, 'activate', 'posts' ),
	'admin-plugins-activate-cron'       => $plugins_case( array(), null, 'activate', 'cron' ),
	'admin-plugins-activate-recurrence' => $plugins_case( array(), null, 'activate', 'recurrence' ),
	'admin-plugins-activate-edits'      => $plugins_case( array(), null, 'activate', 'edits' ),
	'admin-plugins-activate-user-options' => $plugins_case( array(), null, 'activate', 'user-options' ),
	'admin-plugins-activate-user-writes' => $plugins_case( array(), null, 'activate', 'user-writes' ),
	'admin-plugins-activate-dates'      => $plugins_case( array(), null, 'activate', 'dates' ),
	'admin-plugins-activate-dates-zoned' => $plugins_zoned( $plugins_case( array(), null, 'activate', 'dates' ) ),
	'admin-plugins-activate-dates-german' => $plugins_german( $plugins_case( array(), null, 'activate', 'dates' ) ),
	'admin-plugins-activate-locale'     => $plugins_case( array(), null, 'activate', 'locale' ),
	'admin-plugins-activate-locale-own' => $plugins_own_locale( $plugins_case( array(), null, 'activate', 'locale' ) ),
	'admin-plugins-activate-addresses'  => $plugins_case( array(), null, 'activate', 'addresses' ),
	'admin-plugins-activate-hash'       => $plugins_fixed_key( $plugins_case( array(), null, 'activate', 'hash' ) ),
	'admin-plugins-activate-usermeta'   => $plugins_case( array(), null, 'activate', 'usermeta-write' ),
	'admin-plugins-activate-roles'      => $plugins_case( array(), null, 'activate', 'roles' ),
	'admin-plugins-activate-uploads'    => $plugins_uploads( $plugins_case( array(), null, 'activate', 'uploads' ) ),
	'admin-plugins-activate-images'     => $plugins_images( $plugins_case( array(), null, 'activate', 'images' ) ),
	'admin-plugins-activate-shop'       => $plugins_case( array(), null, 'activate', 'shop' ),
	'admin-plugins-activate-reviews'    => $plugins_case( array(), null, 'activate', 'reviews' ),
	'admin-plugins-activate-counts'     => $plugins_case( array(), null, 'activate', 'counts' ),
	'admin-plugins-activate-statuses'   => $plugins_case( array(), null, 'activate', 'statuses' ),
	'admin-plugins-activate-untrash'    => $plugins_trashed( $plugins_case( array(), null, 'activate', 'untrash' ) ),
	'admin-plugins-activate-fresh'      => $plugins_case( array(), null, 'activate', 'fresh' ),
	'admin-plugins-deactivate'          => $plugins_case( array( $plugins_file ), null, 'deactivate' ),
	'admin-plugins-deactivate-kept'     => $plugins_case( array( $plugins_file, 'wordfence/wordfence.php' ), null, 'deactivate' ),
	'admin-plugins-deactivate-inactive' => $plugins_case( array(), $plugins_recent, 'deactivate' ),
	'admin-plugins-view'                => array( 'action' => $plugins_view ),
	// An active plugin whose path climbs is deactivated on the view; one
	// whose file is there keeps its place in the list, and an entry stored
	// apart from its plugin_basename() is left listed.
	'admin-plugins-view-unported'       => array(
		'setup'  => function () {
			wp_mkdir_p( WP_PLUGIN_DIR . '/gone' );
			file_put_contents( WP_PLUGIN_DIR . '/gone/gone.php', "<?php\n/* Plugin Name: Gone */\n" );
			wp_clean_plugins_cache();
			update_option( 'active_plugins', array( 'gone/gone.php', '../x.php', ' spaced/s.php', 'back\\slash.php', 'c:/y.php', '/lead/l.php', 'a//b.php', 'trail/', 'gone/gone.php' ) );
		},
		'action' => function () use ( $plugins_view ) {
			$plugins_view();
			unlink( WP_PLUGIN_DIR . '/gone/gone.php' );
			rmdir( WP_PLUGIN_DIR . '/gone' );
		},
	),
	'admin-plugins-view-valid'          => $plugins_case( array( $plugins_file ), null, 'view' ),
	'admin-plugins-view-recent'         => array(
		'setup'  => function () use ( $plugins_recent ) {
			update_option( 'recently_activated', $plugins_recent + array( 'x/x.php' => 'soon' ), false );
		},
		'action' => $plugins_view,
	),
);
