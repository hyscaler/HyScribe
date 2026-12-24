<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// The write oracle's classic menus, loaded beside actions.php: the actions
// of nav-menus.php, taken from WordPress's own source and run over the
// request hs-admin's handler gets, past the checks, with `exit` a return;
// its Ajax actions; what its view writes; and what publishing a page and
// deleting what an item links to write. The theme has the locations
// `primary` and `footer`.

// `$_GET` and `$_POST` as wp_magic_quotes() leaves them.
$menus_request = function ( $post, $get = array() ) {
	$_GET     = wp_slash( $get );
	$_POST    = wp_slash( $post );
	$_REQUEST = array_merge( $_GET, $_POST );
};

// nav-menus.php from its action on: up to its page, or to its page's data.
$menus_run = function ( $post, $get = array(), $view = false ) use ( $admin_code, $admin_run, $menus_request ) {
	$nonces = array(
		'_wpnonce'                   => 'x',
		'menu-settings-column-nonce' => 'x',
		'update-nav-menu-nonce'      => 'x',
	);
	$menus_request( $post + ( $post ? $nonces : array() ), $get + $nonces );
	$from = $view ? '// Get all nav menus.' : '_wp_expand_nav_menu_post_data();';
	$to   = $view ? "if ( ! current_theme_supports( 'menus' ) && ! \$num_locations ) {" : '// Get all nav menus.';
	$code = $admin_code( 'nav-menus.php', '/' . preg_quote( $from, '/' ) . '(.*?)' . preg_quote( $to, '/' ) . '/s' );
	$code = preg_replace( '/check_admin_referer\([^;]*;/', '', $code );
	set_current_screen( 'nav-menus' );
	$admin_run(
		function () use ( $code, $view ) {
			if ( ! $view ) {
				_wp_expand_nav_menu_post_data();
			}
			global $nav_menu_selected_id, $current_user;
			$messages                = array();
			$nav_menu_selected_title = '';
			$nav_menu_selected_id    = isset( $_REQUEST['menu'] ) ? (int) $_REQUEST['menu'] : 0;
			$locations               = get_registered_nav_menus();
			$menu_locations          = get_nav_menu_locations();
			$num_locations           = count( array_keys( $locations ) );
			$action                  = $_REQUEST['action'] ?? 'edit';
			eval( $code );
		}
	);
};

// The site every case starts from: the menus Main, at `primary`, and Side.
// Main has the page 2, a link under it, a link under that, the category
// Uncategorized, and a last link; its first one's class and relations are set.
$menus_site = function ( $more = null ) {
	return function () use ( $more ) {
		require_once ABSPATH . 'wp-admin/includes/nav-menu.php';
		$GLOBALS['_wp_registered_nav_menus'] = array();
		register_nav_menus(
			array(
				'primary' => 'Primary',
				'footer'  => 'Footer',
			)
		);
		// PHP's first page view leaves the theme's mods, which the tests'
		// fixture does not have.
		global $wpdb;
		$wpdb->query( "DELETE FROM {$wpdb->options} WHERE option_name LIKE '%wp_theme_files_patterns-%' OR option_name = 'theme_mods_twentytwentyfive'" );
		wp_cache_flush();
		update_option( 'theme_mods_twentytwentyfive', array( 'custom_css_post_id' => -1 ) );
		$state = array(
			'main' => wp_create_nav_menu( 'Main' ),
			'side' => wp_create_nav_menu( 'Side' ),
		);
		$add   = function ( $name, $under, $args ) use ( &$state ) {
			$args            = $args + array(
				'menu-item-type'      => 'custom',
				'menu-item-title'     => $name,
				'menu-item-url'       => "http://example.test/$name",
				'menu-item-parent-id' => $under ? $state[ $under ] : 0,
				'menu-item-status'    => 'publish',
			);
			$state[ $name ] = wp_update_nav_menu_item( $state['main'], 0, wp_slash( $args ) );
		};
		$add(
			'page',
			null,
			array(
				'menu-item-type'      => 'post_type',
				'menu-item-object'    => 'page',
				'menu-item-object-id' => 2,
				'menu-item-title'     => '',
				'menu-item-classes'   => 'one two',
				'menu-item-xfn'       => 'friend met',
			)
		);
		$add( 'child', 'page', array( 'menu-item-title' => 'It\'s a "child" \\ here' ) );
		$add( 'deep', 'child', array() );
		$add(
			'term',
			null,
			array(
				'menu-item-type'      => 'taxonomy',
				'menu-item-object'    => 'category',
				'menu-item-object-id' => 1,
				'menu-item-title'     => 'News',
			)
		);
		$add( 'last', null, array() );
		set_theme_mod( 'nav_menu_locations', array( 'primary' => $state['main'] ) );
		if ( $more ) {
			$state = $more( $state );
		}
		return $state;
	};
};

// An item as the screen's form posts it, by field and ID.
$menus_post = function ( $items ) {
	$post = array();
	foreach ( $items as $id => $item ) {
		$item += array(
			'db-id'       => $id,
			'object-id'   => $id,
			'object'      => 'custom',
			'parent-id'   => 0,
			'position'    => 1,
			'type'        => 'custom',
			'title'       => '',
			'url'         => '',
			'description' => '',
			'attr-title'  => '',
			'target'      => '',
			'classes'     => '',
			'xfn'         => '',
		);
		foreach ( $item as $field => $value ) {
			$post[ "menu-item-$field" ][ $id ] = (string) $value;
		}
	}
	return $post;
};

// A page in the box Add menu items, checked or not.
$menus_boxes = function () {
	return array(
		'-1' => array(
			'menu-item-type'  => 'custom',
			'menu-item-url'   => ' https://example.test/?a=1&b=2 ',
			'menu-item-title' => 'A <b>link</b> & "more"',
		),
		'-2' => array(
			'menu-item-type'  => 'custom',
			'menu-item-url'   => 'https://',
			'menu-item-title' => 'No URL',
		),
		'-3' => array(
			'menu-item-object-id' => '2',
			'menu-item-db-id'     => '0',
			'menu-item-object'    => 'page',
			'menu-item-parent-id' => '0',
			'menu-item-type'      => 'post_type',
			'menu-item-title'     => 'Sample Page',
			'menu-item-url'       => 'http://example.test/x',
			'menu-item-target'    => '',
			'menu-item-classes'   => '',
			'menu-item-xfn'       => '',
		),
		'-4' => array(
			'menu-item-db-id'  => '0',
			'menu-item-object' => 'post',
			'menu-item-type'   => 'post_type',
			'menu-item-title'  => 'Not checked',
			'menu-item-url'    => 'http://example.test/y',
		),
		'-5' => array(
			'menu-item-object-id' => '1',
			'menu-item-db-id'     => '0',
			'menu-item-object'    => 'category',
			'menu-item-type'      => 'taxonomy',
			'menu-item-title'     => 'Uncategorized',
			'menu-item-url'       => '',
		),
	);
};

// A no-JavaScript link that moves the item `$name`.
$menus_move = function ( $way, $name, $menu = null ) use ( $menus_site, $menus_run ) {
	return array(
		'setup'  => $menus_site(),
		'action' => fn( $state ) => $menus_run(
			array(),
			array(
				'action'    => "move-$way-menu-item",
				'menu-item' => $state[ $name ],
			) + ( $menu ? array( 'menu' => $state[ $menu ] ) : array() )
		),
	);
};

// An Ajax action of admin-ajax.php over `$_POST`.
$menus_ajax = function ( $function, $post, $nonce = 'add-menu_item' ) use ( $admin_run, $menus_request ) {
	$menus_request( $post + array( 'menu-settings-column-nonce' => wp_create_nonce( $nonce ) ) );
	$admin_run( $function, true );
};

return array(
	'admin-menus-create'               => array(
		'setup'  => $menus_site(),
		'action' => fn() => $menus_run(
			array(
				'action'         => 'update',
				'menu'           => '0',
				'menu-name'      => ' It\'s <b>new</b> & "co" ',
				'menu-locations' => array( 'footer' => '0' ),
				'auto-add-pages' => '1',
			)
		),
	),
	'admin-menus-create-first'         => array(
		'setup'  => $menus_site(
			function ( $state ) use ( $menus_boxes ) {
				$state['orphans'] = wp_save_nav_menu_items( 0, array_values( $menus_boxes() ) );
				return $state;
			}
		),
		'action' => fn( $state ) => $menus_run(
			array(
				'action'          => 'update',
				'menu'            => '0',
				'menu-name'       => 'Menu 1',
				'zero-menu-state' => 'true',
			) + $menus_post(
				array(
					$state['orphans'][0] => array(
						'title' => 'A link',
						'url'   => 'https://example.test/?a=1&b=2',
					),
					$state['orphans'][1] => array(
						'title'     => 'Sample Page',
						'type'      => 'post_type',
						'object'    => 'page',
						'object-id' => 2,
						'parent-id' => $state['orphans'][0],
						'position'  => 2,
					),
				)
			)
		),
	),
	'admin-menus-create-use-location'  => array(
		'setup'  => $menus_site(),
		'action' => fn() => $menus_run(
			array(
				'action'       => 'update',
				'menu'         => '0',
				'menu-name'    => 'Foot',
				'use-location' => 'footer',
			)
		),
	),
	// Renamed, its items reordered, nested and changed, two of them gone, a
	// new one added, its location left and new pages added.
	'admin-menus-update'               => array(
		'setup'  => $menus_site(
			function ( $state ) use ( $menus_boxes ) {
				$state['orphan'] = wp_save_nav_menu_items( 0, array( $menus_boxes()['-5'] ) )[0];
				return $state;
			}
		),
		'action' => fn( $state ) => $menus_run(
			array(
				'action'         => 'update',
				'menu'           => (string) $state['main'],
				'menu-name'      => 'Main menu',
				'menu-locations' => array( 'footer' => (string) $state['main'] ),
				'auto-add-pages' => '1',
			) + $menus_post(
				array(
					$state['last']   => array(
						'title'       => 'It\'s "last" \\ first',
						'url'         => ' javascript:alert(1)',
						'description' => "Two <em>lines</em>\nof <script>x</script> text",
						'attr-title'  => 'A "tip"',
						'target'      => '_blank',
						'classes'     => 'a b! c',
						'xfn'         => 'me <x>',
					),
					$state['page']   => array(
						'type'      => 'post_type',
						'object'    => 'page',
						'object-id' => 2,
						'title'     => 'Sample Page',
						'parent-id' => $state['last'],
						'position'  => 2,
						'classes'   => 'one two',
						'xfn'       => 'friend met',
					),
					$state['term']   => array(
						'type'      => 'taxonomy',
						'object'    => 'category',
						'object-id' => 1,
						'title'     => 'Uncategorized',
						'parent-id' => $state['term'],
						'position'  => 3,
					),
					$state['orphan'] => array(
						'type'      => 'taxonomy',
						'object'    => 'category',
						'object-id' => 1,
						'title'     => 'Again',
						'position'  => 4,
					),
					$state['deep']   => array( 'title' => '' ),
				)
			)
		),
	),
	// The same menu without its items or its name, no longer given new pages.
	'admin-menus-update-emptied'       => array(
		'setup'  => $menus_site(
			function ( $state ) {
				update_option( 'nav_menu_options', array( 'auto_add' => array( $state['side'], $state['main'], 999 ) ) );
				return $state;
			}
		),
		'action' => fn( $state ) => $menus_run(
			array(
				'action'         => 'update',
				'menu'           => (string) $state['main'],
				'menu-name'      => ' ',
				'menu-locations' => array( 'primary' => (string) $state['main'] ),
			)
		),
	),
	// The form as nav-menu.js posts it: every field in `nav-menu-data`.
	'admin-menus-update-json'          => array(
		'setup'  => $menus_site(),
		'action' => function ( $state ) use ( $menus_run ) {
			$fields = array(
				'action'                                 => 'update',
				'menu'                                   => (string) $state['main'],
				'menu-name'                              => 'Main\'s "own"',
				"menu-item-db-id[{$state['page']}]"      => (string) $state['page'],
				"menu-item-title[{$state['page']}]"      => 'Home \\ "page"',
				"menu-item-type[{$state['page']}]"       => 'post_type',
				"menu-item-object[{$state['page']}]"     => 'page',
				"menu-item-object-id[{$state['page']}]"  => '2',
				"menu-item-parent-id[{$state['page']}]"  => '0',
				"menu-item-position[{$state['page']}]"   => '1',
				'menu-locations[primary]'                => (string) $state['main'],
				'auto-add-pages'                         => '1',
			);
			$data   = array();
			foreach ( $fields as $name => $value ) {
				$data[] = compact( 'name', 'value' );
			}
			$menus_run(
				array(
					'nav-menu-data' => wp_json_encode( $data ),
					'action'        => 'update',
					'menu'          => (string) $state['main'],
				)
			);
		},
	),
	'admin-menus-rename-taken'         => array(
		'setup'  => $menus_site(),
		'action' => fn( $state ) => $menus_run(
			array(
				'action'    => 'update',
				'menu'      => (string) $state['main'],
				'menu-name' => 'side',
			)
		),
	),
	'admin-menus-delete'               => array(
		'setup'  => $menus_site(),
		'action' => fn( $state ) => $menus_run(
			array(),
			array(
				'action' => 'delete',
				'menu'   => (string) $state['main'],
			)
		),
	),
	'admin-menus-delete-bulk'          => array(
		'setup'  => $menus_site(),
		'action' => fn( $state ) => $menus_run(
			array(),
			array(
				'action'       => 'delete_menus',
				'delete_menus' => array( (string) $state['side'], '999', (string) $state['main'] ),
			)
		),
	),
	'admin-menus-locations'            => array(
		'setup'  => $menus_site(),
		'action' => fn( $state ) => $menus_run(
			array(
				'menu-locations' => array(
					'primary' => '0',
					'footer'  => (string) $state['side'],
				),
			),
			array( 'action' => 'locations' )
		),
	),
	'admin-menus-add-items'            => array(
		'setup'  => $menus_site(),
		'action' => fn( $state ) => $menus_run(
			array(
				'action'    => 'add-menu-item',
				'menu'      => (string) $state['main'],
				'menu-item' => $menus_boxes(),
			)
		),
	),
	// The archive a post type's box offers, and a kind of item unknown.
	'admin-menus-add-archive'          => array(
		'setup'  => $menus_site(),
		'action' => fn( $state ) => $menus_run(
			array(
				'action'    => 'add-menu-item',
				'menu'      => (string) $state['side'],
				'menu-item' => array(
					'-1' => array(
						'menu-item-object-id' => '-9',
						'menu-item-db-id'     => '0',
						'menu-item-object'    => 'post',
						'menu-item-type'      => 'post_type_archive',
						'menu-item-title'     => 'Post Archives',
						'menu-item-url'       => 'http://example.test/',
					),
					'-2' => array(
						'menu-item-object-id' => '99999',
						'menu-item-object'    => 'thing',
						'menu-item-type'      => 'other',
						'menu-item-title'     => 'Other',
						'menu-item-url'       => 'http://example.test/',
					),
				),
			)
		),
	),
	// An item posted under a number not its ID is a new one.
	'admin-menus-update-copied'        => array(
		'setup'  => $menus_site(),
		'action' => fn( $state ) => $menus_run(
			array(
				'action'    => 'update',
				'menu'      => (string) $state['side'],
				'menu-name' => 'Side',
			) + $menus_post(
				array(
					77 => array(
						'db-id' => $state['last'],
						'title' => 'Copy',
						'url'   => '/copy',
					),
				)
			)
		),
	),
	'admin-menus-add-locations'        => array(
		'setup'  => $menus_site(),
		'action' => fn( $state ) => $menus_run(
			array(
				'action'             => 'add-menu-item',
				'nav-menu-locations' => 'Save',
				'menu-locations'     => array( 'footer' => '-' . $state['side'] ),
			)
		),
	),
	'admin-menus-delete-item'          => array(
		'setup'  => $menus_site(),
		'action' => fn( $state ) => $menus_run(
			array(),
			array(
				'action'    => 'delete-menu-item',
				'menu-item' => (string) $state['child'],
			)
		),
	),
	'admin-menus-move-down-first'      => $menus_move( 'down', 'page' ),
	'admin-menus-move-down-out'        => $menus_move( 'down', 'deep', 'main' ),
	'admin-menus-move-down-last'       => array(
		'setup'  => $menus_site(
			function ( $state ) {
				wp_delete_post( $state['term'], true );
				wp_delete_post( $state['last'], true );
				return $state;
			}
		),
		'action' => $menus_move( 'down', 'deep' )['action'],
	),
	'admin-menus-move-up-to-top'       => $menus_move( 'up', 'child' ),
	'admin-menus-move-up-to-parent'    => $menus_move( 'up', 'deep', 'main' ),
	'admin-menus-move-up-under'        => $menus_move( 'up', 'term' ),
	// Under an item not under another, with an item of another before it.
	'admin-menus-move-up-beside'       => array(
		'setup'  => $menus_site(
			function ( $state ) {
				update_post_meta( $state['last'], '_menu_item_menu_item_parent', (string) $state['term'] );
				return $state;
			}
		),
		'action' => $menus_move( 'up', 'last' )['action'],
	),
	// Under an item that is gone, or under one under it.
	'admin-menus-move-down-orphan' => array(
		'setup'  => $menus_site(
			function ( $state ) {
				update_post_meta( $state['child'], '_menu_item_menu_item_parent', '99999' );
				return $state;
			}
		),
		'action' => $menus_move( 'down', 'child' )['action'],
	),
	'admin-menus-move-down-loop' => array(
		'setup'  => $menus_site(
			function ( $state ) {
				update_post_meta( $state['page'], '_menu_item_menu_item_parent', (string) $state['child'] );
				return $state;
			}
		),
		'action' => $menus_move( 'down', 'child' )['action'],
	),
	'admin-menus-move-up-orphan' => array(
		'setup'  => $menus_site(
			function ( $state ) {
				update_post_meta( $state['last'], '_menu_item_menu_item_parent', (string) $state['term'] );
				update_post_meta( $state['deep'], '_menu_item_menu_item_parent', '99999' );
				return $state;
			}
		),
		'action' => $menus_move( 'up', 'last' )['action'],
	),
	'admin-menus-ajax-add'             => array(
		'setup'  => $menus_site(
			function ( $state ) {
				wp_update_term( 1, 'category', array( 'description' => 'It\'s "news"' ) );
				return $state;
			}
		),
		'action' => fn( $state ) => $menus_ajax(
			'wp_ajax_add_menu_item',
			array(
				'action'    => 'add-menu-item',
				'menu'      => (string) $state['main'],
				'menu-item' => $menus_boxes(),
			)
		),
	),
	'admin-menus-ajax-locations'       => array(
		'setup'  => $menus_site(),
		'action' => fn( $state ) => $menus_ajax(
			'wp_ajax_menu_locations_save',
			array(
				'action'         => 'menu-locations-save',
				'menu-locations' => array( 'footer' => (string) $state['side'] ),
			)
		),
	),
	// Two menus take new pages; one has the page already, as a draft item.
	'admin-menus-page-added'           => array(
		'setup'  => $menus_site(
			function ( $state ) {
				$state['new'] = wp_insert_post(
					array(
						'post_type'   => 'page',
						'post_title'  => 'A new page',
						'post_status' => 'draft',
					)
				);
				$third        = wp_create_nav_menu( 'Third' );
				wp_update_nav_menu_item(
					$third,
					0,
					array(
						'menu-item-type'      => 'post_type',
						'menu-item-object'    => 'page',
						'menu-item-object-id' => $state['new'],
					)
				);
				update_option( 'nav_menu_options', array( 'auto_add' => array( $state['main'], 999, $third, $state['side'] ) ) );
				return $state;
			}
		),
		'action' => fn( $state ) => wp_publish_post( $state['new'] ),
	),
	'admin-menus-page-deleted'         => array(
		'setup'  => $menus_site(),
		'action' => fn() => wp_delete_post( 2, true ),
	),
	// The category an item links to; an item of a tag of its ID stays.
	'admin-menus-term-deleted'         => array(
		'setup'  => $menus_site(
			function ( $state ) {
				$other = wp_insert_term( 'Other', 'category' )['term_id'];
				update_option( 'default_category', $other );
				wp_update_nav_menu_item(
					$state['side'],
					0,
					array(
						'menu-item-type'      => 'taxonomy',
						'menu-item-object'    => 'post_tag',
						'menu-item-object-id' => 1,
						'menu-item-status'    => 'publish',
					)
				);
				return $state;
			}
		),
		'action' => fn() => wp_delete_term( 1, 'category' ),
	),
	// The Menus screen's first view, by a user who never saw it.
	'admin-menus-first-view'           => array(
		'setup'  => $menus_site(),
		'action' => fn() => $menus_run( array(), array(), true ),
	),
	'admin-menus-orphans'              => array(
		'setup'  => $menus_site(
			function ( $state ) use ( $menus_boxes ) {
				$orphans = wp_save_nav_menu_items( 0, array( $menus_boxes()['-3'], $menus_boxes()['-5'] ) );
				update_post_meta( $orphans[0], '_menu_item_orphaned', '1000000000' );
				return $state;
			}
		),
		'action' => fn() => _wp_delete_orphaned_draft_menu_items(),
	),
);
