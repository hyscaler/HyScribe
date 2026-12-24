<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// The write oracle's Customizer saves (ADR 0037, GitHub 48), loaded beside
// actions.php: wp_ajax_customize_save() as WP_Customize_Manager::save() runs
// it for the administrator, over the manager PHP builds for a request that
// names a changeset, with the test theme package's registrations
// (crates/hyscribe-ext/guest/theme) standing in as PHP code and the test
// theme active. Each case's JSON answer is kept in customize-answers.tsv
// (golden.sh copies it to crates/hyscribe-http/tests/golden/), masked as the
// rows are: the next changeset's UUID is random.

$cz_uuid = fn( $n ) => sprintf( 'c0ffee00-0000-4000-8000-%012d', $n );

// The test theme active, as the tests' `active` SQL makes it: its mods are
// those of a theme with none stored.
$cz_prepare = function () {
	global $wpdb;
	$wpdb->query( "DELETE FROM {$wpdb->options} WHERE option_name LIKE '%wp_theme_files_patterns-%' OR option_name = 'theme_mods_hyscribe-theme'" );
	$wpdb->query( "UPDATE {$wpdb->options} SET option_value = 'hyscribe-theme' WHERE option_name IN ( 'template', 'stylesheet' )" );
	wp_cache_flush();
};

// What the test theme's `customize_register` adds, as PHP code.
$cz_theme = function ( $wp_customize ) {
	$wp_customize->add_setting(
		'hyscribe_text',
		array(
			'default'           => 'hello',
			'transport'         => 'postMessage',
			'sanitize_callback' => fn( $value ) => $value . '10',
			'validate_callback' => function ( $validity, $value ) {
				if ( 'bad' === $value ) {
					$validity->add( 'invalid_value', 'Too bad.' );
				}
				return $validity;
			},
		)
	);
	add_filter( 'customize_sanitize_hyscribe_text', fn( $value ) => $value . '5', 5 );
	add_filter( 'customize_sanitize_hyscribe_text', fn( $value ) => $value . '20', 20 );
	add_filter(
		'customize_validate_hyscribe_text',
		function ( $validity, $value ) {
			if ( 'worse' === $value ) {
				$validity->add( 'invalid_value', 'Worse.' );
			}
			return $validity;
		},
		20,
		2
	);
	$wp_customize->add_setting( 'hyscribe_plain', array( 'type' => 'option', 'capability' => 'manage_options' ) );
};

// The answer with what depends on the run masked.
$cz_mask = function ( $text ) {
	return preg_replace( '/"next_changeset_uuid":"[0-9a-f-]{36}"/', '"next_changeset_uuid":"%uuid%"', $text );
};

// admin-ajax.php's customize_save over `$fields`: the answer it printed.
$cz_save = function ( $name, $uuid, $fields, $user = 1 ) use ( $cz_theme, $cz_mask ) {
	require_once ABSPATH . WPINC . '/class-wp-customize-manager.php';
	wp_set_current_user( $user );
	$_GET     = array();
	$_POST    = wp_slash(
		$fields + array(
			'action'                   => 'customize_save',
			'customize_changeset_uuid' => $uuid,
			'nonce'                    => wp_create_nonce( 'save-customize_' . get_stylesheet() ),
		)
	);
	$_REQUEST = $_POST;
	// wp_die() prints its message, as the Ajax handler does, and stops.
	$stop     = fn() => function ( $message ) {
		echo is_scalar( $message ) ? $message : '';
		throw new Exception( 'stopped' );
	};
	add_filter( 'wp_die_handler', $stop );
	add_filter( 'wp_die_ajax_handler', $stop );
	add_filter( 'wp_doing_ajax', '__return_true' );
	add_action( 'customize_register', $cz_theme );
	$GLOBALS['wp_customize'] = new WP_Customize_Manager(
		array(
			'changeset_uuid'     => $uuid,
			'settings_previewed' => false,
		)
	);
	$manager = $GLOBALS['wp_customize'];
	ob_start();
	try {
		$manager->setup_theme();
		$manager->wp_loaded();
		$manager->save();
	} catch ( Exception $stopped ) {
		unset( $stopped );
	}
	$out = ob_get_clean();
	remove_action( 'customize_register', $cz_theme );
	remove_filter( 'wp_die_handler', $stop );
	remove_filter( 'wp_die_ajax_handler', $stop );
	remove_filter( 'wp_doing_ajax', '__return_true' );
	unset( $GLOBALS['wp_customize'] );
	file_put_contents( __DIR__ . '/customize-answers.tsv', $name . "\t" . $cz_mask( $out ) . "\n", FILE_APPEND );
};

// A case: `$data` (setting => params) published as a new changeset, or with `$more` of the request's fields.
$cz_case = function ( $name, $n, $data, $more = array(), $user = 1, $nothing = false ) use ( $cz_uuid, $cz_prepare, $cz_save ) {
	$case = array(
		'prepare' => $cz_prepare,
		'action'  => function () use ( $name, $n, $data, $more, $user, $cz_uuid, $cz_save ) {
			$fields = $more + array( 'customize_changeset_status' => 'publish' );
			if ( null === $fields['customize_changeset_status'] ) {
				unset( $fields['customize_changeset_status'] );
			}
			if ( null !== $data ) {
				$fields['customize_changeset_data'] = wp_json_encode( $data );
			}
			$cz_save( $name, $cz_uuid( $n ), $fields, $user );
		},
	);
	if ( $nothing ) {
		$case['nothing'] = true;
	}
	return $case;
};

$cz_editor = null;

return array(
	'customize-blogname'              => $cz_case( 'customize-blogname', 1, array( 'blogname' => array( 'value' => 'A new name' ) ) ),
	'customize-blogdescription'       => $cz_case( 'customize-blogdescription', 2, array( 'blogdescription' => array( 'value' => 'A new tagline' ) ) ),
	'customize-blogname-unchanged'    => $cz_case( 'customize-blogname-unchanged', 3, array( 'blogname' => array( 'value' => get_option( 'blogname' ) ) ) ),
	'customize-front-page'            => $cz_case(
		'customize-front-page',
		4,
		array(
			'show_on_front' => array( 'value' => 'page' ),
			'page_on_front' => array( 'value' => '2' ),
			'page_for_posts' => array( 'value' => '0' ),
		)
	),
	'customize-site-icon'             => $cz_case( 'customize-site-icon', 5, array( 'site_icon' => array( 'value' => '7' ) ) ),
	'customize-theme-setting'         => $cz_case( 'customize-theme-setting', 6, array( 'hyscribe_text' => array( 'value' => 'x' ) ) ),
	'customize-theme-option'          => $cz_case( 'customize-theme-option', 7, array( 'hyscribe_plain' => array( 'value' => 'y' ) ) ),
	'customize-customized-field'      => $cz_case( 'customize-customized-field', 8, null, array( 'customized' => wp_json_encode( array( 'blogname' => 'From customized', 'hyscribe_text' => 'z' ) ) ) ),
	'customize-invalid-value'         => $cz_case( 'customize-invalid-value', 9, array( 'hyscribe_text' => array( 'value' => 'bad' ), 'blogname' => array( 'value' => 'Kept out' ) ), array(), 1, true ),
	'customize-unrecognized'          => $cz_case( 'customize-unrecognized', 10, array( 'no_such_setting' => array( 'value' => 'x' ) ), array(), 1, true ),
	'customize-late-invalid'          => $cz_case( 'customize-late-invalid', 11, array( 'hyscribe_text' => array( 'value' => 'worse' ) ), array(), 1, true ),
	'customize-null-value'            => $cz_case( 'customize-null-value', 12, array( 'blogname' => array( 'value' => null ), 'blogdescription' => array( 'value' => 'Tagline' ) ) ),
	'customize-removed-setting'       => $cz_case( 'customize-removed-setting', 13, array( 'blogname' => null, 'blogdescription' => array( 'value' => 'Tagline' ) ) ),
	'customize-unsupported-setting'   => $cz_case( 'customize-unsupported-setting', 14, array( 'header_textcolor' => array( 'value' => 'fff' ), 'blogdescription' => array( 'value' => 'Tagline' ) ) ),
	'customize-empty-data'            => $cz_case( 'customize-empty-data', 15, array() ),
	'customize-titled'                => $cz_case( 'customize-titled', 16, array( 'blogname' => array( 'value' => 'Titled' ) ), array( 'customize_changeset_title' => ' A <b>title</b> ' ) ),
	'customize-extra-params'          => $cz_case( 'customize-extra-params', 19, array( 'blogname' => array( 'value' => 'Extra', 'note' => array( 'a' => 1 ), 'type' => 'bogus' ), 'page_on_front' => array( 'value' => 2 ) ) ),
	'customize-json-escapes'          => $cz_case( 'customize-json-escapes', 20, array( 'blogname' => array( 'value' => "A/B \u{e9} \"q\" <i>x</i> \u{2028}" ) ) ),
	'customize-dismiss-auto-drafts'   => array(
		'prepare' => $cz_prepare,
		'setup'   => function () use ( $cz_uuid ) {
			foreach ( array( array( 31, 1, false ), array( 32, 1, true ), array( 33, 99, false ) ) as list( $n, $author, $dismissed ) ) {
				$id = wp_insert_post(
					array(
						'post_type'    => 'customize_changeset',
						'post_status'  => 'auto-draft',
						'post_name'    => $cz_uuid( $n ),
						'post_content' => '{}',
						'post_author'  => $author,
					)
				);
				if ( $dismissed ) {
					update_post_meta( $id, '_customize_restore_dismissed', true );
				}
			}
		},
		'action'  => function () use ( $cz_uuid, $cz_save ) {
			$cz_save( 'customize-dismiss-auto-drafts', $cz_uuid( 34 ), array( 'customize_changeset_status' => 'publish', 'customize_changeset_data' => wp_json_encode( array( 'blogname' => array( 'value' => 'Dismissed' ) ) ) ) );
		},
	),
	'customize-second-publish'        => array(
		'prepare' => $cz_prepare,
		'setup'   => function () use ( $cz_uuid, $cz_save ) {
			$cz_save( 'customize-second-publish-first', $cz_uuid( 17 ), array( 'customize_changeset_status' => 'publish', 'customize_changeset_data' => wp_json_encode( array( 'blogname' => array( 'value' => 'First' ) ) ) ) );
		},
		'action'  => function () use ( $cz_uuid, $cz_save ) {
			$cz_save( 'customize-second-publish', $cz_uuid( 17 ), array( 'customize_changeset_status' => 'publish', 'customize_changeset_data' => wp_json_encode( array( 'blogname' => array( 'value' => 'Second' ) ) ) ) );
		},
		'nothing' => true,
	),
	// An editor who may customize but not manage options.
	'customize-unauthorized'          => array(
		'prepare' => $cz_prepare,
		'setup'   => function () use ( $oracle_user ) {
			$id = $oracle_user( 'cz-designer', array( 'role' => 'editor' ) );
			get_userdata( $id )->add_cap( 'edit_theme_options' );
			return $id;
		},
		'action'  => function ( $designer ) use ( $cz_uuid, $cz_save ) {
			$data = array( 'blogname' => array( 'value' => 'Not allowed' ), 'hyscribe_text' => array( 'value' => 'ok' ) );
			$cz_save( 'customize-unauthorized', $cz_uuid( 21 ), array( 'customize_changeset_status' => 'publish', 'customize_changeset_data' => wp_json_encode( $data ) ), $designer );
		},
		'nothing' => true,
	),

	// Additional CSS, kept in the stylesheet's custom_css post: made on the first save,
	// found by its theme mod or its name after. Only a user who may add unfiltered HTML
	// has edit_css, so the successes run as the owner who allows it.
	'customize-css-unfiltered-html'   => $cz_case( 'customize-css-unfiltered-html', 51, array( 'custom_css[hyscribe-theme]' => array( 'value' => 'a { color: red; }' ) ) ),
	'customize-css-denied'            => $cz_case( 'customize-css-denied', 52, array( 'custom_css[hyscribe-theme]' => array( 'value' => 'a { color: red; }' ) ), array(), 1, true ),
	'customize-css-markup-unfiltered-html' => $cz_case( 'customize-css-markup-unfiltered-html', 53, array( 'custom_css[hyscribe-theme]' => array( 'value' => 'a {} </style><script>' ) ), array(), 1, true ),
	'customize-css-empty-unfiltered-html' => $cz_case( 'customize-css-empty-unfiltered-html', 54, array( 'custom_css[hyscribe-theme]' => array( 'value' => '0' ) ) ),
	'customize-css-quotes-unfiltered-html' => $cz_case( 'customize-css-quotes-unfiltered-html', 55, array( 'custom_css[hyscribe-theme]' => array( 'value' => "a::before { content: \"\\201C\"; }\n/* it's */" ) ) ),
	'customize-css-with-others-unfiltered-html' => $cz_case(
		'customize-css-with-others-unfiltered-html',
		56,
		array(
			'blogname'                  => array( 'value' => 'With CSS' ),
			'custom_css[hyscribe-theme]' => array( 'value' => 'b { margin: 0; }' ),
			'hyscribe_text'             => array( 'value' => 'x' ),
		)
	),
	'customize-css-customized-unfiltered-html' => $cz_case( 'customize-css-customized-unfiltered-html', 57, null, array( 'customized' => wp_json_encode( array( 'custom_css[hyscribe-theme]' => 'c { top: 0; }' ) ) ) ),
	'customize-css-update-unfiltered-html' => array(
		'prepare' => $cz_prepare,
		'setup'   => function () use ( $cz_uuid, $cz_save ) {
			$cz_save( 'customize-css-update-first', $cz_uuid( 58 ), array( 'customize_changeset_status' => 'publish', 'customize_changeset_data' => wp_json_encode( array( 'custom_css[hyscribe-theme]' => array( 'value' => 'a { color: red; }' ) ) ) ) );
		},
		'action'  => function () use ( $cz_uuid, $cz_save ) {
			$cz_save( 'customize-css-update-unfiltered-html', $cz_uuid( 59 ), array( 'customize_changeset_status' => 'publish', 'customize_changeset_data' => wp_json_encode( array( 'custom_css[hyscribe-theme]' => array( 'value' => 'a { color: blue; }' ) ) ) ) );
		},
	),
	'customize-css-unchanged-unfiltered-html' => array(
		'prepare' => $cz_prepare,
		'setup'   => function () use ( $cz_uuid, $cz_save ) {
			$cz_save( 'customize-css-unchanged-first', $cz_uuid( 60 ), array( 'customize_changeset_status' => 'publish', 'customize_changeset_data' => wp_json_encode( array( 'custom_css[hyscribe-theme]' => array( 'value' => 'a { color: red; }' ) ) ) ) );
		},
		'action'  => function () use ( $cz_uuid, $cz_save ) {
			$cz_save( 'customize-css-unchanged-unfiltered-html', $cz_uuid( 61 ), array( 'customize_changeset_status' => 'publish', 'customize_changeset_data' => wp_json_encode( array( 'custom_css[hyscribe-theme]' => array( 'value' => 'a { color: red; }' ) ) ) ) );
		},
	),
	// A custom_css post of the stylesheet's name that no theme mod points to.
	'customize-css-found-by-name-unfiltered-html' => array(
		'prepare' => $cz_prepare,
		'setup'   => function () {
			wp_insert_post( array( 'post_type' => 'custom_css', 'post_status' => 'publish', 'post_title' => 'hyscribe-theme', 'post_name' => 'hyscribe-theme', 'post_content' => 'old {}' ) );
		},
		'action'  => function () use ( $cz_uuid, $cz_save ) {
			$cz_save( 'customize-css-found-by-name-unfiltered-html', $cz_uuid( 62 ), array( 'customize_changeset_status' => 'publish', 'customize_changeset_data' => wp_json_encode( array( 'custom_css[hyscribe-theme]' => array( 'value' => 'new {}' ) ) ) ) );
		},
	),
	'customize-editor'                => array(
		'prepare' => $cz_prepare,
		'setup'   => function () use ( $oracle_user ) {
			return $oracle_user( 'cz-editor', array( 'role' => 'editor' ) );
		},
		'action'  => function ( $editor ) use ( $cz_uuid, $cz_save ) {
			$cz_save( 'customize-editor', $cz_uuid( 18 ), array( 'customize_changeset_status' => 'publish', 'customize_changeset_data' => wp_json_encode( array( 'blogname' => array( 'value' => 'Not allowed' ) ) ) ), $editor );
		},
		'nothing' => true,
	),
);
