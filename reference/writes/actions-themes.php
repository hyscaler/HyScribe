<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// The write oracle's theme switches (MVP 10.2), loaded beside actions.php:
// themes.php's `activate` case, taken from WordPress's own source and run
// over the request hs-admin's handler gets, past the checks, with `exit` a
// return, in the admin as the oracle's web requests are, and what
// check_theme_switched() writes on the next load. A web request's own
// writes were compared with these: the switch writes the old theme's
// `sidebars_widgets` theme mod from the admin's `$sidebars_widgets`, and
// the next load carries the widgets and the menu locations over.

// The site every case starts from: PHP's first page view leaves a pattern
// cache, named after the server's folder, and the theme's mods, so those are
// put as the tests' fixture has them (no cache, and the mods a first view
// writes).
$themes_base = function () {
	global $wpdb;
	$wpdb->query( "DELETE FROM {$wpdb->options} WHERE option_name LIKE '%wp_theme_files_patterns-%' OR option_name IN ( 'theme_mods_twentytwentyfive', 'theme_mods_hyscribe-fixture-child' )" );
	wp_cache_flush();
	update_option( 'theme_mods_twentytwentyfive', array( 'custom_css_post_id' => -1 ) );
};

// A switch involving a child theme makes PHP scan its themes folder and keep
// the roots it finds in a transient, which depends on the folder and which
// HyScribe, with no folder, does not keep. Every case starts with that
// transient made and kept (before its transaction, as a first page view
// leaves it), so that a case finds it as it is and writes none, and the IDs
// the masks number from do not depend on the cases recorded before it.
$themes_roots = function () {
	delete_site_transient( 'theme_roots' );
	wp_cache_flush();
	search_theme_directories( true );
};

$themes_register = null;

// themes.php's activation of `$stylesheet`, as the administrator's request.
$themes_activate = function ( $stylesheet ) use ( $admin_code, $admin_run, &$themes_register ) {
	set_current_screen( 'themes' );
	$themes_register( get_stylesheet() );
	// What the admin has loaded before the screen's code runs.
	$GLOBALS['sidebars_widgets'] = wp_get_sidebars_widgets();
	$_GET     = array(
		'action'     => 'activate',
		'stylesheet' => $stylesheet,
		'_wpnonce'   => wp_create_nonce( 'switch-theme_' . $stylesheet ),
	);
	$_REQUEST = $_GET;
	$code     = $admin_code( 'themes.php', "/if \( 'activate' === \\\$_GET\['action'\] \) \{\n(.*?)\n\t\} elseif \( 'resume'/s" );
	$admin_run( fn() => eval( $code ) );
};

// The next load: a new process has no `$sidebars_widgets` yet, and registers
// the widgets the options hold now.
$themes_next_load = function () use ( &$themes_register ) {
	global $wp_widget_factory, $wp_registered_widgets;
	$themes_register( get_stylesheet() );
	unset( $GLOBALS['sidebars_widgets'] );
	$wp_registered_widgets = array();
	foreach ( $wp_widget_factory->widgets as $widget ) {
		$widget->_register();
	}
	check_theme_switched();
};

// What a request's active theme registered: `$wp_registered_sidebars` and
// `$_wp_registered_nav_menus` as the theme's setup leaves them, for a block
// theme the sidebars its `wp_classic_sidebars` mod kept. The classic themes of reference/writes/themes register what
// the test theme package does (its `widgets_init`), `hyscribe-theme-two`
// more, to map menus and widgets between classic themes.
$themes_register = function ( $stylesheet ) {
	$GLOBALS['wp_registered_sidebars']   = array();
	$GLOBALS['_wp_registered_nav_menus'] = array();
	if ( 'hyscribe-theme' === $stylesheet ) {
		register_sidebar(
			array(
				'name'          => 'Footer',
				'id'            => 'sidebar-1',
				'before_widget' => '<section id="%1$s" class="widget %2$s">',
				'after_widget'  => '</section>',
				'before_title'  => '<h2 class="widget-title">',
				'after_title'   => '</h2>',
			)
		);
	} elseif ( 'hyscribe-theme-two' === $stylesheet ) {
		register_nav_menus(
			array(
				'main-menu'  => 'Main',
				'site-footer' => 'Footer',
				'social'     => 'Social',
				7            => 'Numbered',
			)
		);
		register_sidebar( array( 'id' => 'left-column' ) );
		register_sidebar( array( 'id' => 'footer-area' ) );
		register_sidebar( array( 'id' => 'top' ) );
	}
	_wp_block_theme_register_classic_sidebars();
};

// A case: its setup after the site every case starts from, and its action.
$themes_case = function ( $setup, $action ) use ( $themes_base, $themes_roots ) {
	return array(
		'prepare' => $themes_roots,
		'setup'   => function () use ( $themes_base, $setup ) {
			$themes_base();
			if ( $setup ) {
				$setup();
			}
		},
		'action'  => $action,
	);
};

// Widgets in the states a site leaves them in: text widgets 2 and 3, one of
// them orphaned, one inactive, a widget gone, and an empty sidebar.
$themes_widgets = function () {
	update_option(
		'widget_text',
		array(
			2              => array(
				'title' => 'T',
				'text'  => 'x',
			),
			3              => array(
				'title' => 'U',
				'text'  => 'y',
			),
			'_multiwidget' => 1,
		)
	);
	update_option(
		'sidebars_widgets',
		array(
			'wp_inactive_widgets' => array( 'text-2' ),
			'orphaned_widgets_1'  => array( 'text-3' ),
			'sidebar-1'           => array( 'block-2', 'gone-2', 'block-3' ),
			'sidebar-2'           => array(),
			'array_version'       => 3,
		)
	);
};

// Widgets in the sidebars, one inactive.
$themes_kept = function () {
	update_option(
		'sidebars_widgets',
		array(
			'wp_inactive_widgets' => array( 'block-6' ),
			'sidebar-1'           => array( 'block-2', 'block-3' ),
			'sidebar-2'           => array( 'block-4', 'block-5' ),
			'array_version'       => 3,
		)
	);
};

return array(
	'admin-themes-activate-twentytwentyfour'  => $themes_case(
		null,
		fn() => $themes_activate( 'twentytwentyfour' )
	),
	'admin-themes-activate-twentytwentythree' => $themes_case(
		null,
		fn() => $themes_activate( 'twentytwentythree' )
	),
	// The fixture child of Twenty Twenty-Five (10.3, reference/themes/fixtures):
	// `template` is its parent, `stylesheet` its own, and back to the parent.
	'admin-themes-activate-hyscribe-fixture-child' => $themes_case(
		null,
		fn() => $themes_activate( 'hyscribe-fixture-child' )
	),
	'admin-themes-next-load-hyscribe-fixture-child' => $themes_case(
		fn() => $themes_activate( 'hyscribe-fixture-child' ),
		$themes_next_load
	),
	'admin-themes-child-to-parent'            => $themes_case(
		function () use ( $themes_activate, $themes_next_load ) {
			$themes_activate( 'hyscribe-fixture-child' );
			$themes_next_load();
		},
		fn() => $themes_activate( 'twentytwentyfive' )
	),
	'admin-themes-child-to-other'             => $themes_case(
		function () use ( $themes_activate, $themes_next_load ) {
			$themes_activate( 'hyscribe-fixture-child' );
			$themes_next_load();
		},
		fn() => $themes_activate( 'twentytwentyfour' )
	),
	'admin-themes-next-load-child-to-parent'  => $themes_case(
		function () use ( $themes_activate, $themes_next_load ) {
			$themes_activate( 'hyscribe-fixture-child' );
			$themes_next_load();
			$themes_activate( 'twentytwentyfive' );
		},
		$themes_next_load
	),
	'admin-themes-activate-active'            => $themes_case(
		null,
		fn() => $themes_activate( 'twentytwentyfive' )
	),
	'admin-themes-next-load-twentytwentyfour' => $themes_case(
		fn() => $themes_activate( 'twentytwentyfour' ),
		$themes_next_load
	),
	// Back to the theme the site had, which kept its widgets.
	'admin-themes-switch-back'                => $themes_case(
		function () use ( $themes_activate, $themes_next_load ) {
			$themes_activate( 'twentytwentyfour' );
			$themes_next_load();
		},
		fn() => $themes_activate( 'twentytwentyfive' )
	),
	'admin-themes-next-load-back'             => $themes_case(
		function () use ( $themes_activate, $themes_next_load ) {
			$themes_activate( 'twentytwentyfour' );
			$themes_next_load();
			$themes_activate( 'twentytwentyfive' );
		},
		$themes_next_load
	),
	// Widgets orphaned, inactive, gone and empty, carried to a block theme.
	'admin-themes-widgets-carried'            => $themes_case(
		$themes_widgets,
		function () use ( $themes_activate, $themes_next_load ) {
			$themes_activate( 'twentytwentyfour' );
			$themes_next_load();
		}
	),
	// Widgets back in the sidebars the theme had, but those still inactive.
	'admin-themes-widgets-revived'            => $themes_case(
		function () use ( $themes_kept, $themes_activate, $themes_next_load ) {
			$themes_kept();
			$themes_activate( 'twentytwentyfour' );
			$themes_next_load();
		},
		function () use ( $themes_activate, $themes_next_load ) {
			$themes_activate( 'twentytwentyfive' );
			$themes_next_load();
		}
	),
	// A site without a sidebar, which gets back to a theme that kept none.
	'admin-themes-no-sidebars'                => $themes_case(
		function () use ( $themes_activate, $themes_next_load ) {
			update_option( 'sidebars_widgets', array( 'array_version' => 3 ) );
			$themes_activate( 'twentytwentyfour' );
			$themes_next_load();
			$themes_activate( 'twentytwentyfive' );
		},
		$themes_next_load
	),
	// Menu locations the theme had, which a block theme has none to keep.
	'admin-themes-menu-locations'             => $themes_case(
		fn() => set_theme_mod( 'nav_menu_locations', array( 'primary' => 7 ) ),
		function () use ( $themes_activate, $themes_next_load ) {
			$themes_activate( 'twentytwentyfour' );
			$themes_next_load();
		}
	),
	// A site with no `sidebars_widgets` option at all.
	'admin-themes-no-widgets-option'          => $themes_case(
		fn() => delete_option( 'sidebars_widgets' ),
		function () use ( $themes_activate, $themes_next_load ) {
			$themes_activate( 'twentytwentyfour' );
			$themes_next_load();
		}
	),
	// Theme mods that are not an array.
	'admin-themes-broken-mods'                => $themes_case(
		fn() => update_option( 'theme_mods_twentytwentyfive', 'broken' ),
		fn() => $themes_activate( 'twentytwentyfour' )
	),
	// A site whose theme has no mods yet, with and without the theme's name kept.
	'admin-themes-no-mods'                    => $themes_case(
		fn() => delete_option( 'theme_mods_twentytwentyfive' ),
		fn() => $themes_activate( 'twentytwentyfour' )
	),
	'admin-themes-no-mods-named'              => $themes_case(
		function () {
			delete_option( 'theme_mods_twentytwentyfive' );
			update_option( 'current_theme', 'Twenty Twenty-Five' );
		},
		fn() => $themes_activate( 'twentytwentyfour' )
	),
	// A widget the theme had that is not inactive now, and a site that emptied every sidebar.
	'admin-themes-widgets-lost'               => $themes_case(
		function () use ( $themes_kept, $themes_activate, $themes_next_load ) {
			$themes_kept();
			$themes_activate( 'twentytwentyfour' );
			$themes_next_load();
			update_option(
				'sidebars_widgets',
				array(
					'wp_inactive_widgets' => array( 'block-3', 'block-4', 'block-5', 'block-6' ),
					'array_version'       => 3,
				)
			);
		},
		function () use ( $themes_activate, $themes_next_load ) {
			$themes_activate( 'twentytwentyfive' );
			$themes_next_load();
		}
	),
	'admin-themes-widgets-emptied'            => $themes_case(
		function () use ( $themes_kept, $themes_activate, $themes_next_load ) {
			$themes_kept();
			$themes_activate( 'twentytwentyfour' );
			$themes_next_load();
			update_option(
				'sidebars_widgets',
				array(
					'wp_inactive_widgets' => array(),
					'sidebar-1'           => array(),
					'array_version'       => 3,
				)
			);
		},
		function () use ( $themes_activate, $themes_next_load ) {
			$themes_activate( 'twentytwentyfive' );
			$themes_next_load();
		}
	),
	// Inactive and orphaned widgets listed after a sidebar.
	'admin-themes-widgets-order'              => $themes_case(
		function () {
			update_option(
				'sidebars_widgets',
				array(
					'sidebar-1'           => array( 'block-2' ),
					'wp_inactive_widgets' => array( 'block-3' ),
					'sidebar-2'           => array( 'block-4' ),
					'orphaned_widgets_2'  => array( 'block-5' ),
					'array_version'       => 3,
				)
			);
		},
		function () use ( $themes_activate, $themes_next_load ) {
			$themes_activate( 'twentytwentyfour' );
			$themes_next_load();
		}
	),
	// A switch the Customizer carried the menus and widgets over for.
	'admin-themes-via-customizer'             => $themes_case(
		function () use ( $themes_activate ) {
			$themes_activate( 'twentytwentyfour' );
			update_option( 'theme_switched_via_customizer', true );
		},
		$themes_next_load
	),
	// The pattern caches of the themes switched, as PHP leaves them, and
	// another's, which a switch leaves.
	'admin-themes-pattern-caches'             => $themes_case(
		function () {
			foreach ( array( 'twentytwentyfive', 'twentytwentyfour', 'other' ) as $stylesheet ) {
				$patterns = array( 'one.php' => array( 'slug' => "$stylesheet/one" ) );
				set_site_transient( 'wp_theme_files_patterns-' . md5( get_theme_root() . '/' . $stylesheet ), array( 'version' => '1', 'patterns' => $patterns ), DAY_IN_SECONDS );
			}
		},
		fn() => $themes_activate( 'twentytwentyfour' )
	),
	// To and from the classic themes of reference/writes/themes (ADR 0023):
	// widgets in two sidebars carried to one, a block theme keeping the
	// classic sidebars, and menus and widgets mapped between classic themes.
	'admin-themes-to-classic'                 => $themes_case(
		$themes_kept,
		fn() => $themes_activate( 'hyscribe-theme' )
	),
	'admin-themes-next-load-classic'          => $themes_case(
		function () use ( $themes_kept, $themes_activate ) {
			$themes_kept();
			$themes_activate( 'hyscribe-theme' );
		},
		$themes_next_load
	),
	'admin-themes-classic-to-block'           => $themes_case(
		function () use ( $themes_kept, $themes_activate, $themes_next_load ) {
			$themes_kept();
			$themes_activate( 'hyscribe-theme' );
			$themes_next_load();
		},
		fn() => $themes_activate( 'twentytwentyfive' )
	),
	'admin-themes-next-load-classic-to-block' => $themes_case(
		function () use ( $themes_kept, $themes_activate, $themes_next_load ) {
			$themes_kept();
			$themes_activate( 'hyscribe-theme' );
			$themes_next_load();
			$themes_activate( 'twentytwentyfive' );
		},
		$themes_next_load
	),
	// Widgets placed under the classic theme, through a block theme and back.
	'admin-themes-classic-through-block'      => $themes_case(
		function () use ( $themes_kept, $themes_activate, $themes_next_load ) {
			$themes_kept();
			$themes_activate( 'hyscribe-theme' );
			$themes_next_load();
			update_option(
				'sidebars_widgets',
				array(
					'wp_inactive_widgets' => array( 'block-2' ),
					'sidebar-1'           => array( 'block-6', 'block-5', 'block-3', 'block-4' ),
					'array_version'       => 3,
				)
			);
			$themes_activate( 'twentytwentyfive' );
			$themes_next_load();
		},
		function () use ( $themes_activate, $themes_next_load ) {
			$themes_activate( 'hyscribe-theme' );
			$themes_next_load();
		}
	),
	'admin-themes-classic-to-classic'         => $themes_case(
		function () use ( $themes_widgets, $themes_activate, $themes_next_load ) {
			$themes_widgets();
			$themes_activate( 'hyscribe-theme' );
			$themes_next_load();
			update_option(
				'sidebars_widgets',
				array(
					'wp_inactive_widgets' => array( 'text-2' ),
					'sidebar-1'           => array( 'block-2' ),
					'primary-sidebar'     => array( 'block-3' ),
					'left-bar'            => array( 'block-4' ),
					'header'              => array( 'block-5' ),
					'array_version'       => 3,
				)
			);
			set_theme_mod(
				'nav_menu_locations',
				array(
					'primary'    => 2,
					'menu-2'     => 3,
					'header-top' => 4,
					'social'     => 0,
					'footer'     => 5,
				)
			);
		},
		function () use ( $themes_activate, $themes_next_load ) {
			$themes_activate( 'hyscribe-theme-two' );
			$themes_next_load();
		}
	),
	// Back to a classic theme that kept its widgets and menus.
	'admin-themes-classic-back'               => $themes_case(
		function () use ( $themes_kept, $themes_activate, $themes_next_load ) {
			$themes_kept();
			$themes_activate( 'hyscribe-theme-two' );
			$themes_next_load();
			set_theme_mod( 'nav_menu_locations', array( 'main-menu' => 2 ) );
			$themes_activate( 'hyscribe-theme' );
			$themes_next_load();
		},
		function () use ( $themes_activate, $themes_next_load ) {
			$themes_activate( 'hyscribe-theme-two' );
			$themes_next_load();
		}
	),
	// A visitor's page view with a classic theme active (ADR 0023), whose
	// mods are not yet written: wp_head()'s `wp_custom_css_cb` looks up the
	// custom CSS post and keeps -1 for none (reference/themes/pin.sh first).
	'theme-classic-page-view'                 => $themes_case(
		function () {
			update_option( 'template', 'hello-elementor' );
			update_option( 'stylesheet', 'hello-elementor' );
			update_option( 'current_theme', 'Hello Elementor' );
			wp_set_current_user( 0 );
		},
		fn() => wp_custom_css_cb()
	),
	// A visitor's first page view after a switch to a block theme, whose
	// mods the switch wrote (the menu locations and widgets it carried
	// over, and two more): `wp_custom_css_cb()` of the head keeps -1 among
	// them, as it does for a classic theme.
	'theme-block-page-view'                   => $themes_case(
		function () {
			update_option( 'template', 'twentytwentyfour' );
			update_option( 'stylesheet', 'twentytwentyfour' );
			update_option( 'current_theme', 'Twenty Twenty-Four' );
			update_option(
				'theme_mods_twentytwentyfour',
				array(
					'nav_menu_locations' => array( 'primary' => 2 ),
					'sidebars_widgets'   => array(
						'time' => 1700000000,
						'data' => array( 'wp_inactive_widgets' => array() ),
					),
					'header_textcolor'   => 'blank',
					'custom_logo'        => 0,
				)
			);
			wp_set_current_user( 0 );
		},
		fn() => wp_custom_css_cb()
	),
);
