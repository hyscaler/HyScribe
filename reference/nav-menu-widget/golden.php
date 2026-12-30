<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// Prints the Navigation Menu widget over classic menus made in a transaction
// that is rolled back: the widget in a legacy widget block (signed under the
// fixed salt `test-salt`), and in a sidebar. Lines:
//   menu<TAB>term ID<TAB>json(name)<TAB>json(slug)
//   item<TAB>menu ID<TAB>json(the post's fields and its _menu_item_* meta)
//   post<TAB>json(ID, title, name, type, status, parent) of a page made here
//   option<TAB>name<TAB>json(value)
//   case<TAB>name<TAB>flags<TAB>hex(markup)<TAB>hex(html)
//   sidebar<TAB>name<TAB>flags<TAB>widget ID<TAB>json(instance)<TAB>hex(html)
// The flags, comma separated, are html5 (the theme supports HTML5 for
// navigation widgets), xhtml (a navigation_widgets_format callback answers
// xhtml), a name that starts with args- (a widget_nav_menu_args callback)
// or none. The widgets print in the sidebar `ws`; the cases are asked for
// as a visitor on the front page.

define( 'DISABLE_WP_CRON', true );
$_SERVER['HTTP_HOST'] = '127.0.0.1:8081';
require '/var/www/html/wp-load.php';

add_filter( 'salt', static fn() => 'test-salt' );

global $wpdb;
$wpdb->query( 'START TRANSACTION' );
wp_set_current_user( 1 );
wp_update_post( array( 'ID' => 3, 'post_status' => 'publish' ) );

$posts = array();
$page  = function ( $title, $status ) use ( &$posts ) {
	$id = wp_insert_post( array( 'post_title' => $title, 'post_type' => 'page', 'post_status' => $status, 'post_content' => 'x' ) );
	$posts[] = $id;
	return $id;
};
$private = $page( 'Private Page', 'private' );
$draft   = $page( 'Draft Page', 'draft' );
$trashed = $page( 'Trashed Page', 'publish' );
$gone    = $page( 'Gone Page', 'publish' );
$live    = $page( 'Live Page', 'publish' );

$menus = array();
$make  = function ( $name, $items ) use ( &$menus ) {
	$menu_id = wp_create_nav_menu( $name );
	$ids     = array();
	foreach ( $items as $item ) {
		$parent = isset( $item['parent'] ) ? $ids[ $item['parent'] ] : 0;
		unset( $item['parent'] );
		$ids[] = wp_update_nav_menu_item(
			$menu_id,
			0,
			$item + array(
				'menu-item-type'      => 'custom',
				'menu-item-status'    => 'publish',
				'menu-item-parent-id' => $parent,
			)
		);
	}
	$menus[] = $menu_id;
	return $menu_id;
};
$link = function ( $object_id, $position ) {
	return array( 'menu-item-type' => 'post_type', 'menu-item-object' => 'page', 'menu-item-object-id' => $object_id, 'menu-item-position' => $position );
};

$main   = $make(
	'Main',
	array(
		array( 'menu-item-title' => 'Home', 'menu-item-url' => home_url( '/' ), 'menu-item-position' => 1 ),
		$link( 2, 2 ),
		array( 'menu-item-title' => 'Child & "kin"', 'menu-item-url' => 'https://example.test/child?a=1&b=2', 'parent' => 0, 'menu-item-position' => 3 ),
		$link( $live, 4 ),
		$link( $private, 5 ),
		$link( $draft, 6 ),
		$link( $trashed, 7 ),
		$link( $gone, 8 ),
		array( 'menu-item-title' => 'Hidden', 'menu-item-url' => '/hidden', 'menu-item-status' => 'draft', 'menu-item-position' => 9 ),
		array( 'menu-item-title' => 'After', 'menu-item-url' => '/after', 'menu-item-position' => 10 ),
	)
);
$footer = $make(
	'Footer links',
	array(
		array( 'menu-item-title' => 'Privacy', 'menu-item-url' => get_permalink( 3 ), 'menu-item-position' => 1 ),
		array( 'menu-item-title' => 'Contact', 'menu-item-url' => 'mailto:hi@example.test', 'menu-item-position' => 2 ),
	)
);
$empty  = $make( 'Empty', array() );
wp_trash_post( $trashed );
wp_delete_post( $gone, true );
wp_cache_flush();

foreach ( $menus as $menu_id ) {
	$term = get_term( $menu_id, 'nav_menu' );
	echo "menu\t$menu_id\t" . wp_json_encode( $term->name ) . "\t" . wp_json_encode( $term->slug ) . "\n";
	foreach ( get_objects_in_term( $menu_id, 'nav_menu' ) as $item ) {
		$post   = get_post( $item );
		$fields = array(
			'ID'           => $post->ID,
			'post_title'   => $post->post_title,
			'post_excerpt' => $post->post_excerpt,
			'post_content' => $post->post_content,
			'post_parent'  => $post->post_parent,
			'menu_order'   => $post->menu_order,
			'post_status'  => $post->post_status,
		);
		foreach ( get_post_meta( $item ) as $key => $values ) {
			$fields[ $key ] = $values[0];
		}
		echo "item\t$menu_id\t" . wp_json_encode( $fields ) . "\n";
	}
}
foreach ( $posts as $id ) {
	$post = get_post( $id );
	if ( $post ) {
		echo "post\t" . wp_json_encode( array( $post->ID, $post->post_title, $post->post_name, $post->post_type, $post->post_status, $post->post_parent ) ) . "\n";
	}
}
foreach ( array( 'stylesheet', 'theme_mods_twentytwentyfive', 'wp_page_for_privacy_policy', 'permalink_structure' ) as $name ) {
	echo "option\t$name\t" . wp_json_encode( get_option( $name ) ) . "\n";
}

function widget( $instance ) {
	$serialized = serialize( $instance );
	$attrs      = array(
		'idBase'   => 'nav_menu',
		'instance' => array(
			'encoded' => base64_encode( $serialized ),
			'hash'    => wp_hash( $serialized ),
		),
	);
	return '<!-- wp:legacy-widget ' . wp_json_encode( $attrs ) . ' /-->';
}

// What a callback on `widget_nav_menu_args` does, by name.
$changes = array(
	'args-class' => function ( $args, $menu, $widget_args, $instance ) {
		$args['menu_class'] = 'w' . count( $widget_args ) . '-' . $menu->slug . '-' . count( $instance ) . '-' . ( $widget_args['widget_id'] ?? 'none' ) . '-' . ( $widget_args['widget_name'] ?? 'none' ) . '-' . count( $args );
		return $args;
	},
	'args-ids'   => function ( $args, $menu, $widget_args ) {
		$args['menu_class'] = ( $widget_args['widget_id'] ?? 'none' ) . '-' . ( $widget_args['widget_name'] ?? 'none' ) . '-' . $widget_args['before_widget'];
		return $args;
	},
	'args-depth' => function ( $args ) {
		$args['depth'] = 1;
		return $args;
	},
	'args-echo'  => function ( $args ) {
		$args['echo'] = false;
		return $args;
	},
	'args-menu'  => function ( $args ) {
		$args['menu'] = 'Footer links';
		return $args;
	},
	'args-fallback' => function ( $args ) {
		$args['fallback_cb'] = 'wp_page_menu';
		$args['menu']        = 'Empty';
		return $args;
	},
	'args-extra' => function ( $args ) {
		$args['container']       = 'nav';
		$args['container_class'] = 'extra';
		$args['before']          = '<i>';
		return $args;
	},
);

$cases = array(
	array( 'main', array( 'title' => 'Menu', 'nav_menu' => $main ) ),
	array( 'main-no-title', array( 'nav_menu' => $main ) ),
	array( 'main-markup-title', array( 'title' => 'The <b>menu</b> & "more"', 'nav_menu' => $main ) ),
	array( 'main-zero-title', array( 'title' => '0', 'nav_menu' => $main ) ),
	array( 'main-string-id', array( 'title' => 'Menu', 'nav_menu' => (string) $main ) ),
	array( 'footer', array( 'title' => 'Footer', 'nav_menu' => $footer ) ),
	array( 'by-slug', array( 'title' => 'Slug', 'nav_menu' => 'footer-links' ) ),
	array( 'by-name', array( 'title' => 'Name', 'nav_menu' => 'Footer links' ) ),
	array( 'empty', array( 'title' => 'Empty', 'nav_menu' => $empty ) ),
	array( 'missing', array( 'title' => 'Missing', 'nav_menu' => 99999 ) ),
	array( 'zero', array( 'title' => 'Zero', 'nav_menu' => 0 ) ),
	array( 'none', array( 'title' => 'None' ) ),
	array( 'html5', array( 'title' => 'Menu', 'nav_menu' => $main ), 'html5' ),
	array( 'html5-no-title', array( 'nav_menu' => $main ), 'html5' ),
	array( 'html5-markup-title', array( 'title' => ' The <b>menu</b> & "more" ', 'nav_menu' => $footer ), 'html5' ),
	array( 'html5-xhtml', array( 'title' => 'Menu', 'nav_menu' => $footer ), 'html5,xhtml' ),
	array( 'html5-empty', array( 'title' => 'Empty', 'nav_menu' => $empty ), 'html5' ),
	array( 'html5-missing', array( 'title' => 'Missing', 'nav_menu' => 99999 ), 'html5' ),
	array( 'class', array( 'title' => 'Menu', 'nav_menu' => $footer, 'extra' => 1 ), 'args-class' ),
	array( 'class-html5', array( 'title' => 'Menu', 'nav_menu' => $footer ), 'html5,args-class' ),
	array( 'depth', array( 'title' => 'Menu', 'nav_menu' => $main ), 'args-depth' ),
	array( 'echo', array( 'title' => 'Menu', 'nav_menu' => $main ), 'args-echo' ),
	array( 'swap', array( 'title' => 'Menu', 'nav_menu' => $main ), 'args-menu' ),
	array( 'fallback', array( 'title' => 'Menu', 'nav_menu' => $main ), 'args-fallback' ),
	array( 'extra', array( 'title' => 'Menu', 'nav_menu' => $main ), 'args-extra' ),
	array( 'ids', array( 'title' => 'Menu', 'nav_menu' => $footer ), 'args-ids' ),
	array( 'extra-html5', array( 'title' => 'Menu', 'nav_menu' => $main ), 'html5,args-extra' ),
);

$run = function ( $flags, $render ) use ( $changes ) {
	$flags = explode( ',', $flags );
	foreach ( $flags as $flag ) {
		if ( 'html5' === $flag ) {
			add_theme_support( 'html5', array( 'navigation-widgets' ) );
		} elseif ( 'xhtml' === $flag ) {
			add_filter( 'navigation_widgets_format', static fn() => 'xhtml' );
		} elseif ( str_starts_with( $flag, 'args-' ) ) {
			add_filter( 'widget_nav_menu_args', $changes[ $flag ], 10, 4 );
		}
	}
	$html = $render();
	remove_all_filters( 'navigation_widgets_format' );
	remove_all_filters( 'widget_nav_menu_args' );
	remove_theme_support( 'html5' );
	return $html;
};

wp_set_current_user( 0 );
foreach ( $cases as $case ) {
	list( $name, $instance ) = $case;
	$flags                   = $case[2] ?? 'none';
	query_posts( '' );
	$_SERVER['REQUEST_URI'] = '/';
	$markup                 = widget( $instance );
	$html                   = $run( $flags, fn() => do_blocks( $markup ) );
	echo "case\t$name\t$flags\t" . bin2hex( $markup ) . "\t" . bin2hex( $html ) . "\n";
}

register_sidebar(
	array(
		'id'            => 'ws',
		'name'          => 'Widgets',
		'before_widget' => '<section id="%1$s" class="widget %2$s">',
		'after_widget'  => '</section>',
		'before_title'  => '<h2>',
		'after_title'   => '</h2>',
	)
);
$sidebars = array(
	array( 'sidebar', array( 'title' => 'Menu', 'nav_menu' => $main ), 'none' ),
	array( 'sidebar-html5', array( 'title' => 'Menu', 'nav_menu' => $footer ), 'html5' ),
	array( 'sidebar-ids', array( 'title' => 'Menu', 'nav_menu' => $footer ), 'args-ids' ),
	array( 'sidebar-html5-ids', array( 'title' => 'Menu', 'nav_menu' => $main ), 'html5,args-ids' ),
);
foreach ( $sidebars as list( $name, $instance, $flags ) ) {
	update_option( 'widget_nav_menu', array( 2 => $instance, '_multiwidget' => 1 ) );
	update_option( 'sidebars_widgets', array( 'ws' => array( 'nav_menu-2' ), 'array_version' => 3 ) );
	$GLOBALS['_wp_sidebars_widgets'] = array( 'ws' => array( 'nav_menu-2' ), 'array_version' => 3 );
	( new WP_Nav_Menu_Widget() )->_register();
	if ( ! isset( $GLOBALS['wp_registered_widgets']['nav_menu-2'] ) ) {
		fwrite( STDERR, 'nav_menu-2 is not registered among ' . implode( ' ', array_keys( $GLOBALS['wp_registered_widgets'] ) ) . "\n" );
		exit( 1 );
	}
	if ( ! is_active_sidebar( 'ws' ) ) {
		fwrite( STDERR, "ws is not active\n" );
		exit( 1 );
	}
	$html = $run(
		$flags,
		function () {
			ob_start();
			dynamic_sidebar( 'ws' );
			return ob_get_clean();
		}
	);
	echo "sidebar\t$name\t$flags\tnav_menu-2\t" . wp_json_encode( $instance ) . "\t" . bin2hex( $html ) . "\n";
}

$wpdb->query( 'ROLLBACK' );
