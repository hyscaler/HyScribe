<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// Must-use plugin for reference/widgets/golden.sh, through hooks only.
// Every w84 variant has Twenty Twenty-One active, without the image size and
// content width its setup sets (hs-admin reads neither of a classic theme
// extension), and the options of
// hyscribe-widgets-options.tsv (reference/widgets/options.tsv) for its name,
// w84rich those of w84all. w84block keeps the block widgets editor; the
// others turn it off as Classic Widgets does. w84access is w84tt1 for a user
// whose settings keep the accessibility mode. w84all and w84rich have two
// classic menus; w84three registers two more sidebars, w84new one the stored
// widgets do not list.
$hyscribe_variant = $_COOKIE['hyscribe_variant'] ?? '';
if ( str_starts_with( $hyscribe_variant, 'w84' ) ) {
	add_filter( 'pre_option_stylesheet', fn() => 'twentytwentyone' );
	add_filter( 'pre_option_template', fn() => 'twentytwentyone' );
	add_action(
		'after_setup_theme',
		function () {
			remove_image_size( 'post-thumbnail' );
			unset( $GLOBALS['content_width'] );
		},
		11
	);
	if ( 'w84block' !== $hyscribe_variant ) {
		add_filter( 'use_widgets_block_editor', '__return_false' );
	}
	foreach ( file( __DIR__ . '/hyscribe-widgets-options.tsv', FILE_IGNORE_NEW_LINES ) as $hyscribe_line ) {
		list( $hyscribe_for, $hyscribe_name, $hyscribe_value ) = explode( "\t", $hyscribe_line );
		if ( $hyscribe_for === ( array( 'w84rich' => 'w84all', 'w84access' => 'w84tt1' )[ $hyscribe_variant ] ?? $hyscribe_variant ) ) {
			$hyscribe_value = unserialize( hex2bin( $hyscribe_value ) );
			add_filter( "pre_option_$hyscribe_name", fn() => $hyscribe_value );
		}
	}
}
if ( 'w84access' === $hyscribe_variant ) {
	add_filter( 'get_user_option_user-settings', fn() => 'widgets_access=on' );
}
if ( 'w84all' === $hyscribe_variant || 'w84rich' === $hyscribe_variant ) {
	add_filter(
		'wp_get_nav_menus',
		fn() => array(
			new WP_Term( (object) array( 'term_id' => 7, 'name' => 'Main <b>&</b>' ) ),
			new WP_Term( (object) array( 'term_id' => 8, 'name' => 'Footer' ) ),
		)
	);
}
if ( 'w84three' === $hyscribe_variant || 'w84new' === $hyscribe_variant ) {
	add_action(
		'widgets_init',
		function () use ( $hyscribe_variant ) {
			if ( 'w84new' === $hyscribe_variant ) {
				register_sidebar( array( 'id' => 'w84-new' ) );
				return;
			}
			register_sidebar(
				array(
					'name'        => 'Header <b>&</b> "top"',
					'id'          => 'w84-a',
					'description' => 'Shown <em>above</em> & <script>x</script>',
				)
			);
			register_sidebar(
				array(
					'name'  => 'Below',
					'id'    => 'w84-b',
					'class' => 'extra "x"',
				)
			);
		},
		11
	);
}
