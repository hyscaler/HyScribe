<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// The write oracle's Customizer saves of the Menus panel's settings, loaded
// after actions-customize.php, whose `$cz_case` it runs: the locations, the
// menus and their items (WP_Customize_Nav_Menu_Setting and
// WP_Customize_Nav_Menu_Item_Setting) over customize-menus.sql, with the
// locations `primary` and `footer`.

$czm_site = function () {
	global $wpdb;
	register_nav_menus(
		array(
			'primary' => 'Primary',
			'footer'  => 'Footer',
		)
	);
	$sql = preg_replace( '/^--.*\n/m', '', file_get_contents( __DIR__ . '/customize-menus.sql' ) );
	foreach ( explode( ";\n", trim( $sql ) ) as $statement ) {
		$wpdb->query( rtrim( $statement, ';' ) );
	}
	wp_cache_flush();
};

// `$values` (setting => value) published as the changeset `$n`.
$czm = function ( $name, $n, $values, $more = array(), $nothing = false ) use ( $cz_case, $czm_site ) {
	$data = array_map( fn( $value ) => array( 'value' => $value ), $values );
	return array( 'setup' => $czm_site ) + $cz_case( $name, $n, $data, $more, 1, $nothing );
};

$czm_link = fn( $title, $menu, $more = array() ) => $more + array(
	'type'             => 'custom',
	'title'            => $title,
	'url'              => 'http://example.test/' . sanitize_title( $title ),
	'nav_menu_term_id' => $menu,
	'position'         => 1,
);

// The same over the posts of customize-created.sql.
$czm_created = function ( $name, $n, $values, $more = array() ) use ( $czm, $czm_site ) {
	$setup = function () use ( $czm_site ) {
		global $wpdb;
		$czm_site();
		$sql = preg_replace( '/^--.*\n/m', '', file_get_contents( __DIR__ . '/customize-created.sql' ) );
		foreach ( explode( ";\n", trim( $sql ) ) as $statement ) {
			$wpdb->query( rtrim( $statement, ';' ) );
		}
		wp_cache_flush();
	};
	return array( 'setup' => $setup ) + $czm( $name, $n, $values, $more );
};

// `WP_Customize_Nav_Menus::insert_auto_draft_post()` for the changeset `$n`.
$czm_insert = fn( $n, $type, $title ) => array(
	'action' => function () use ( $n, $type, $title, $cz_uuid ) {
		require_once ABSPATH . WPINC . '/class-wp-customize-manager.php';
		wp_set_current_user( 1 );
		$manager = new WP_Customize_Manager( array( 'changeset_uuid' => $cz_uuid( $n ) ) );
		$manager->nav_menus->insert_auto_draft_post(
			array(
				'post_type'  => $type,
				'post_title' => $title,
			)
		);
	},
);

return array(
	'customize-menus-locations'       => $czm( 'customize-menus-locations', 201, array( 'nav_menu_locations[primary]' => '802', 'nav_menu_locations[footer]' => 801 ) ),
	'customize-menus-location-text'   => $czm( 'customize-menus-location-text', 202, array( 'nav_menu_locations[primary]' => ' 12abc' ) ),
	'customize-menus-no-location'     => $czm( 'customize-menus-no-location', 203, array( 'nav_menu_locations[nowhere]' => 801 ), array(), true ),
	'customize-menus-rename'          => $czm(
		'customize-menus-rename',
		204,
		array(
			'nav_menu[801]' => array(
				'name'        => ' New <b>name</b> & "it\'s" \\ ',
				'description' => 'A <i>description</i> \\ it\'s',
				'auto_add'    => false,
				'other'       => 'x',
			),
		)
	),
	'customize-menus-name-taken'      => $czm( 'customize-menus-name-taken', 205, array( 'nav_menu[801]' => array( 'name' => 'Side', 'auto_add' => true ) ) ),
	'customize-menus-unnamed'         => $czm( 'customize-menus-unnamed', 206, array( 'nav_menu[802]' => array( 'name' => ' ', 'auto_add' => '1' ) ) ),
	'customize-menus-delete'          => $czm( 'customize-menus-delete', 207, array( 'nav_menu[801]' => false ) ),
	// The locations were read before the menu was deleted, so saving one puts the deleted menu back at the others.
	'customize-menus-delete-location' => $czm( 'customize-menus-delete-location', 208, array( 'nav_menu[802]' => false, 'nav_menu_locations[footer]' => 801 ) ),
	'customize-menus-invalid'         => $czm( 'customize-menus-invalid', 209, array( 'nav_menu[801]' => 'text' ), array(), true ),
	'customize-menus-gone'            => $czm( 'customize-menus-gone', 210, array( 'nav_menu[900]' => array( 'name' => 'Ghost' ), 'nav_menu[901]' => false ) ),
	'customize-menus-no-parent'       => $czm( 'customize-menus-no-parent', 211, array( 'nav_menu[801]' => array( 'name' => 'Main', 'parent' => 999 ) ) ),
	'customize-menus-draft'           => $czm( 'customize-menus-draft', 212, array( 'nav_menu[801]' => array( 'name' => 'Drafted' ), 'nav_menu_locations[footer]' => 802 ), array( 'customize_changeset_status' => 'draft' ) ),

	// New menus and items, named by placeholder IDs below zero.
	'customize-menus-new'             => $czm(
		'customize-menus-new',
		221,
		array(
			'nav_menu_item[-7]'           => $czm_link( 'Child', -5, array( 'menu_item_parent' => -6, 'position' => 2, 'classes' => 'a b!', 'xfn' => 'me', 'target' => '_blank', 'attr_title' => 'Tip', 'description' => 'Said' ) ),
			'nav_menu_item[-6]'           => array( 'type' => 'post_type', 'object' => 'page', 'object_id' => 2, 'title' => 'Sample Page', 'nav_menu_term_id' => -5, 'position' => 1 ),
			'nav_menu_locations[primary]' => -5,
			'nav_menu[-5]'                => array( 'name' => 'Main', 'auto_add' => true ),
			'nav_menu_locations[footer]'  => -5,
		)
	),
	'customize-menus-item'            => $czm( 'customize-menus-item', 222, array( 'nav_menu_item[8002]' => $czm_link( 'Moved', 802, array( 'status' => 'pending' ) ), 'nav_menu_item[8004]' => $czm_link( ' last ', 801, array( 'position' => 4, 'menu_item_parent' => 8001 ) ) ) ),
	'customize-menus-items-deleted'   => $czm( 'customize-menus-items-deleted', 223, array( 'nav_menu_item[8003]' => false, 'nav_menu_item[-3]' => false, 'nav_menu[-4]' => false, 'nav_menu_item[8900]' => false ) ),
	'customize-menus-item-errors'     => $czm(
		'customize-menus-item-errors',
		224,
		array(
			'nav_menu_item[-8]'   => $czm_link( 'No menu', -99 ),
			'nav_menu_item[-9]'   => $czm_link( 'No parent', 801, array( 'menu_item_parent' => -98 ) ),
			'nav_menu_item[8002]' => $czm_link( 'Gone menu', 900 ),
			'nav_menu_item[2]'    => $czm_link( 'Not an item', 801 ),
			'nav_menu[-20]'       => array( 'name' => 'Lost', 'parent' => 999 ),
			'nav_menu_item[-21]'  => $czm_link( 'In a lost menu', -20 ),
			'nav_menu[-22]'       => false,
			'nav_menu_item[-23]'  => $czm_link( 'In a deleted menu', -22 ),
		)
	),
	'customize-menus-item-cycle'      => $czm( 'customize-menus-item-cycle', 225, array( 'nav_menu_item[-10]' => $czm_link( 'One', 801, array( 'menu_item_parent' => -11 ) ), 'nav_menu_item[-11]' => $czm_link( 'Two', 801, array( 'menu_item_parent' => -10 ) ) ) ),
	'customize-menus-item-url'        => $czm( 'customize-menus-item-url', 226, array( 'nav_menu_item[-1]' => array( 'title' => 'x', 'url' => 'javascript:alert(1)', 'nav_menu_term_id' => 801 ), 'nav_menu_item[-2]' => 'text' ), array(), true ),
	'customize-menus-item-markup'     => $czm( 'customize-menus-item-markup', 227, array( 'nav_menu_item[-1]' => $czm_link( 'A <b>link</b> <script>x</script> \\ it\'s "q"', 801, array( 'position' => 9, 'classes' => array( 'one', 'two' ), 'description' => '<p>P</p><script>y</script>', 'attr_title' => '<i>t</i>' ) ) ) ),
	'customize-menus-item-orphan'     => $czm( 'customize-menus-item-orphan', 228, array( 'nav_menu_item[-1]' => $czm_link( 'Orphan', 0 ) ) ),

	// The posts made for the changeset's menus.
	'customize-menus-created'         => $czm_created(
		'customize-menus-created',
		231,
		array(
			'nav_menus_created_posts' => array( 8101, 8102, 8103, 8104, 2, 999999 ),
			'nav_menu_item[-1]'       => array( 'type' => 'post_type', 'object' => 'page', 'object_id' => 8101, 'title' => 'Sample page', 'nav_menu_term_id' => 802, 'position' => 2 ),
		)
	),
	'customize-menus-created-draft'   => $czm_created( 'customize-menus-created-draft', 232, array( 'nav_menus_created_posts' => array( 8101, 8103, 2, 999999 ) ), array( 'customize_changeset_status' => 'draft' ) ),
	'customize-menus-created-auto'    => $czm_created( 'customize-menus-created-auto', 233, array( 'nav_menus_created_posts' => array( 8101, 8103, 2 ) ), array( 'customize_changeset_status' => null ) ),
	// Saved by a user who is gone, the posts are not published: the draft goes to the trash with the changeset.
	'customize-menus-created-trash'   => $czm_created( 'customize-menus-created-trash', 234, array() ),
	'customize-menus-insert-page'     => $czm_insert( 235, 'page', 'New & <i>page</i> \\ it\'s' ),
	'customize-menus-insert-post'     => $czm_insert( 236, 'post', 'Post' ),
);
