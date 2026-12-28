<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// A must-use plugin for reference/admin-menu/golden.sh: the request is user
// 1's, with the capabilities of the role in the hyscribe_role cookie (set
// before core's own user_has_cap filters add to them), on a
// site with HyScribe's constants: no file changes from the browser
// (DISALLOW_FILE_MODS) and no unfiltered HTML, unless the
// hyscribe_unfiltered_html cookie asks for an owner's .env that allows it.
// It writes nothing, and offers no WordPress update, which hs-admin does not
// show. A variant named x30... is an owner's .env with
// EXTENSION_BROWSER_INSTALL=on: plugins may be installed and uploaded, and
// every other change of files is refused as hs-admin refuses it. A variant
// named x30del also lets plugins and themes be deleted, and x30over also
// lets themes be uploaded.
if ( 0 === strpos( $_COOKIE['hyscribe_variant'] ?? '', 'x30' ) ) {
	add_filter(
		'file_mod_allowed',
		function ( $allowed, $context ) {
			return 'capability_update_core' === $context;
		},
		10,
		2
	);
	add_filter(
		'map_meta_cap',
		function ( $caps, $cap ) {
			$mods = array( 'edit_files', 'edit_plugins', 'edit_themes', 'update_plugins', 'delete_plugins', 'update_themes', 'delete_themes', 'install_themes', 'upload_themes', 'update_core', 'update_php', 'install_languages', 'update_languages' );
			if ( 0 === strpos( $_COOKIE['hyscribe_variant'] ?? '', 'x30del' ) ) {
				$mods = array_diff( $mods, array( 'delete_plugins', 'delete_themes' ) );
			}
			if ( 'x30over' === ( $_COOKIE['hyscribe_variant'] ?? '' ) ) {
				$mods = array_diff( $mods, array( 'install_themes', 'upload_themes' ) );
			}
			return in_array( $cap, $mods, true ) ? array( 'do_not_allow' ) : $caps;
		},
		10,
		2
	);
} else {
	define( 'DISALLOW_FILE_MODS', true );
}
if ( ! isset( $_COOKIE['hyscribe_unfiltered_html'] ) ) {
	define( 'DISALLOW_UNFILTERED_HTML', true );
}
// A variant named e0... is an owner's .env with EMPTY_TRASH_DAYS=0.
if ( 0 === strpos( $_COOKIE['hyscribe_variant'] ?? '', 'e0' ) ) {
	define( 'EMPTY_TRASH_DAYS', 0 );
}

// The variants tt4 and tt3 are a site whose active theme is Twenty Twenty-Four
// or Twenty Twenty-Three, ip7 one whose active theme is Ipsum, and kid5 one
// whose active theme is the fixture
// child of Twenty Twenty-Five (reference/themes/fixtures), and pkplain,
// pkjson, pkchild, pkparts, pkpkid, pktt1 and pkwidgets one whose active theme is a classic one
// (reference/package-themes and the pinned Twenty Twenty-One), as an option
// filter has it (nothing is written): the stylesheet, then the template.
$hyscribe_themes = array(
	'tt4'  => array( 'twentytwentyfour', 'twentytwentyfour' ),
	'tt3'  => array( 'twentytwentythree', 'twentytwentythree' ),
	'ip7'  => array( 'ipsum', 'ipsum' ),
	'kid5' => array( 'hyscribe-fixture-child', 'twentytwentyfive' ),
	'pkplain' => array( 'hs-plain', 'hs-plain' ),
	'pkjson'  => array( 'hs-json', 'hs-json' ),
	'pkchild' => array( 'hs-json-child', 'hs-json' ),
	'pkparts' => array( 'hs-parts', 'hs-parts' ),
	'pkpkid'  => array( 'hs-parts-child', 'hs-parts' ),
	'pktt1'   => array( 'twentytwentyone', 'twentytwentyone' ),
	'pkwidgets' => array( 'hs-widgets', 'hs-widgets' ),
);
$hyscribe_theme  = $hyscribe_themes[ $_COOKIE['hyscribe_variant'] ?? '' ] ?? array();
if ( $hyscribe_theme ) {
	add_filter( 'pre_option_stylesheet', fn() => $hyscribe_theme[0] );
	add_filter( 'pre_option_template', fn() => $hyscribe_theme[1] );
}

function auth_redirect() {}

add_filter( 'determine_current_user', function () {
	return 1;
}, 99 );

add_filter( 'user_has_cap', function ( $allcaps ) {
	$role = get_role( isset( $_COOKIE['hyscribe_role'] ) ? $_COOKIE['hyscribe_role'] : 'administrator' );
	return $role ? $role->capabilities : array();
}, 0 );

add_filter( 'pre_site_transient_update_core', function () {
	return (object) array(
		'updates'         => array(),
		'version_checked' => $GLOBALS['wp_version'],
		'last_checked'    => time(),
	);
} );
