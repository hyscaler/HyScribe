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
	$wp_customize->add_setting( 'ext_note', array( 'type' => 'option', 'default' => 'none' ) );
	add_filter(
		'sanitize_option_ext_note',
		function ( $value ) {
			if ( ! is_array( $value ) || ! isset( $value['size'] ) ) {
				return $value;
			}
			if ( 'refused' === $value['size'] ) {
				add_settings_error( 'ext_note', 'ext_size', 'That size is refused.' );
			} elseif ( 'warned' === $value['size'] ) {
				add_settings_error( 'ext_note', 'ext_size', 'That size is odd.', 'warning' );
			} elseif ( 'gone' === $value['size'] ) {
				unset( $value['size'] );
			}
			return $value;
		}
	);
};

// The settings of a theme kept inside an option and a mod, as `$autoload` stores the option.
$cz_nested = fn( $autoload = null ) => function ( $wp_customize ) use ( $autoload ) {
	foreach ( array( 'ext_note[size]', 'ext_note[deep][b]', 'ext_note[deep][c]', 'ext_note[]' ) as $id ) {
		$wp_customize->add_setting( $id, array( 'type' => 'option', 'default' => 5 ) + ( null === $autoload ? array() : array( 'autoload' => $autoload ) ) );
	}
	foreach ( array( 'hyscribe_group[a]', 'hyscribe_group[b][7]', 'hyscribe_group' ) as $id ) {
		$wp_customize->add_setting( $id, array( 'default' => 'x', 'sanitize_callback' => fn( $value ) => is_string( $value ) ? trim( $value ) : $value ) );
	}
};

// The answer with what depends on the run masked.
$cz_mask = function ( $text ) {
	$text = preg_replace( '/"next_changeset_uuid":"[0-9a-f-]{36}"/', '"next_changeset_uuid":"%uuid%"', $text );
	// A new menu's or item's ID: those of customize-menus.sql and the cases are fixed.
	return preg_replace( '/"(term_id|post_id)":(?!(?:801|802|900|901|2|800\d|8900),)\d+/', '"$1":%id%', $text );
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
	// The settings' callbacks are attached to hooks that outlive the manager: a second save in one process would run them twice.
	remove_all_filters( 'sanitize_option_ext_note' );
	foreach ( array( 'hyscribe_text' ) as $id ) {
		foreach ( array( 'customize_validate_', 'customize_sanitize_', 'customize_sanitize_js_' ) as $hook ) {
			remove_all_filters( $hook . $id );
		}
	}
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

// A changeset saved first with `$first` (as `$first_status`, or none) and then with `$data` as `$status`, the second save the case.
$cz_follow = function ( $name, $n, $first, $data, $status, $more = array(), $first_status = 'draft', $nothing = false ) use ( $cz_uuid, $cz_prepare, $cz_save ) {
	$case = array(
		'prepare' => $cz_prepare,
		'setup'   => function () use ( $n, $first, $first_status, $cz_uuid, $cz_save ) {
			$fields = array( 'customize_changeset_data' => wp_json_encode( $first ) );
			if ( null !== $first_status ) {
				$fields['customize_changeset_status'] = $first_status;
			}
			$cz_save( "customize-first-{$n}", $cz_uuid( $n ), $fields );
		},
		'action'  => function () use ( $name, $n, $data, $status, $more, $cz_uuid, $cz_save ) {
			$fields = array( 'customize_changeset_data' => wp_json_encode( $data ) ) + $more;
			if ( null !== $status ) {
				$fields['customize_changeset_status'] = $status;
			}
			$cz_save( $name, $cz_uuid( $n ), $fields );
		},
	);
	if ( $nothing ) {
		$case['nothing'] = true;
	}
	return $case;
};


// The Widgets panel's settings: `wp_hash()` signs an instance with the salt of the tests' site.
$cz_signs = function () use ( $cz_prepare ) {
	add_filter( 'salt', fn( $salt, $scheme ) => 'auth' === $scheme ? 'AUTH_KEYAUTH_SALT' : $salt, 10, 2 );
	$cz_prepare();
};
$cz_signed = fn( $serialized, $signed = null ) => array(
	'value' => array(
		'encoded_serialized_instance'   => base64_encode( $serialized ),
		'title'                         => '',
		'is_widget_customizer_js_value' => true,
		'instance_hash_key'             => hash_hmac( 'md5', $signed ?? $serialized, 'AUTH_KEYAUTH_SALT' ),
	),
);
$cz_widget = function ( $name, $n, $data, $more = array(), $nothing = false ) use ( $cz_case, $cz_signs ) {
	return array( 'prepare' => $cz_signs ) + $cz_case( $name, $n, $data, $more, 1, $nothing );
};
$cz_text = serialize( array( 'title' => 'Signed', 'text' => '<b>x</b>', 'filter' => true, 'visual' => true ) );

// The settings of `$cz_nested` saved over `$note`, what the option holds, and `$group`, what the mod does.
$cz_inside = function ( $name, $n, $data, $note = null, $group = null, $more = array(), $nothing = false, $autoload = null ) use ( $cz_case, $cz_nested ) {
	$setup = function () use ( $cz_nested, $note, $group, $autoload ) {
		if ( null !== $note ) {
			update_option( 'ext_note', $note, true );
		}
		if ( null !== $group ) {
			set_theme_mod( 'hyscribe_group', $group );
		}
		add_action( 'customize_register', $cz_nested( $autoload ) );
	};
	return array( 'setup' => $setup ) + $cz_case( $name, $n, $data, $more, 1, $nothing );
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
	'customize-theme-option'          => $cz_case( 'customize-theme-option', 7, array( 'ext_note' => array( 'value' => 'y' ) ) ),
	// Settings kept inside an option or a mod: each update puts its value in what the one before left.
	'customize-inside-option'         => $cz_inside( 'customize-inside-option', 130, array( 'ext_note[size]' => array( 'value' => '9' ), 'ext_note[deep][b]' => array( 'value' => array( 'x' => 1 ) ) ) ),
	'customize-inside-option-stored'  => $cz_inside( 'customize-inside-option-stored', 131, array( 'ext_note[size]' => array( 'value' => '9' ), 'ext_note[deep][b]' => array( 'value' => 'new' ), 'ext_note[]' => array( 'value' => 'unnamed' ) ), array( 'kept' => 1, 'size' => 3, 'deep' => 'text' ) ),
	'customize-inside-option-text'    => $cz_inside( 'customize-inside-option-text', 132, array( 'ext_note[deep][c]' => array( 'value' => false ) ), 'a text' ),
	'customize-inside-option-same'    => $cz_inside( 'customize-inside-option-same', 133, array( 'ext_note[size]' => array( 'value' => 3 ) ), array( 'size' => 3 ) ),
	'customize-inside-option-whole'   => $cz_inside( 'customize-inside-option-whole', 134, array( 'ext_note' => array( 'value' => array( 'other' => 1 ) ), 'ext_note[size]' => array( 'value' => '9' ) ), array( 'kept' => 1 ) ),
	'customize-inside-option-lazy'    => $cz_inside( 'customize-inside-option-lazy', 135, array( 'ext_note[size]' => array( 'value' => '9' ) ), null, null, array(), false, false ),
	'customize-inside-option-refused' => $cz_inside( 'customize-inside-option-refused', 136, array( 'ext_note[size]' => array( 'value' => 'refused' ), 'ext_note[deep][b]' => array( 'value' => 'x' ) ), array( 'kept' => 1 ), null, array(), true ),
	'customize-inside-option-gone'    => $cz_inside( 'customize-inside-option-gone', 137, array( 'ext_note[size]' => array( 'value' => 'gone' ) ), null, null, array(), true ),
	'customize-inside-option-warned'  => $cz_inside( 'customize-inside-option-warned', 138, array( 'ext_note[size]' => array( 'value' => 'warned' ) ) ),
	'customize-inside-option-draft'   => $cz_inside( 'customize-inside-option-draft', 139, array( 'ext_note[size]' => array( 'value' => '9' ), 'hyscribe_group[a]' => array( 'value' => 'm' ) ), null, null, array( 'customize_changeset_status' => 'draft' ) ),
	'customize-inside-mod'            => $cz_inside( 'customize-inside-mod', 140, array( 'hyscribe_group[a]' => array( 'value' => 'm' ), 'hyscribe_group[b][7]' => array( 'value' => 'n' ) ) ),
	'customize-inside-mod-stored'     => $cz_inside( 'customize-inside-mod-stored', 141, array( 'hyscribe_group[a]' => array( 'value' => 'm' ), 'hyscribe_group[b][7]' => array( 'value' => 'n' ), 'blogname' => array( 'value' => 'With both' ) ), null, array( 'b' => array( 7 => 'old', 'k' => 1 ), 'z' => 2 ) ),
	'customize-inside-unknown'        => $cz_inside( 'customize-inside-unknown', 142, array( 'ext_note[other]' => array( 'value' => 'x' ) ), null, null, array(), true ),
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

	// Drafts and auto-drafts: the post a save leaves unpublished, its lock and its updates.
	'customize-draft'                 => $cz_case( 'customize-draft', 101, array( 'blogname' => array( 'value' => 'Draft name' ), 'hyscribe_text' => array( 'value' => 'x' ) ), array( 'customize_changeset_status' => 'draft' ) ),
	'customize-pending'               => $cz_case( 'customize-pending', 102, array( 'blogname' => array( 'value' => 'Pending name' ) ), array( 'customize_changeset_status' => 'pending' ) ),
	'customize-auto-draft'            => $cz_case( 'customize-auto-draft', 103, array( 'blogname' => array( 'value' => 'Auto name' ) ), array( 'customize_changeset_status' => null ) ),
	'customize-auto-draft-invalid'    => $cz_case( 'customize-auto-draft-invalid', 104, array( 'hyscribe_text' => array( 'value' => 'bad' ), 'blogdescription' => array( 'value' => 'Kept' ), 'no_such_setting' => array( 'value' => 'x' ) ), array( 'customize_changeset_status' => null ) ),
	'customize-draft-invalid'         => $cz_case( 'customize-draft-invalid', 105, array( 'hyscribe_text' => array( 'value' => 'bad' ) ), array( 'customize_changeset_status' => 'draft' ), 1, true ),
	'customize-draft-update'          => $cz_follow( 'customize-draft-update', 106, array( 'blogname' => array( 'value' => 'One' ), 'blogdescription' => array( 'value' => 'Tag' ) ), array( 'blogname' => array( 'value' => 'Two' ), 'hyscribe_text' => array( 'value' => 'x' ) ), 'draft', array( 'customize_changeset_title' => 'A title' ) ),
	'customize-draft-update-unchanged' => $cz_follow( 'customize-draft-update-unchanged', 107, array( 'blogname' => array( 'value' => 'One' ) ), array( 'blogname' => array( 'value' => 'One' ) ), 'draft' ),
	'customize-draft-remove'          => $cz_follow( 'customize-draft-remove', 108, array( 'blogname' => array( 'value' => 'One' ), 'blogdescription' => array( 'value' => 'Tag' ) ), array( 'blogname' => null ), 'draft' ),
	'customize-draft-publish'         => $cz_follow( 'customize-draft-publish', 109, array( 'blogname' => array( 'value' => 'One' ), 'hyscribe_text' => array( 'value' => 'x' ) ), array( 'blogdescription' => array( 'value' => 'Tag' ) ), 'publish' ),
	'customize-draft-pending'         => $cz_follow( 'customize-draft-pending', 110, array( 'blogname' => array( 'value' => 'One' ) ), array( 'blogname' => array( 'value' => 'Two' ) ), 'pending' ),
	'customize-auto-draft-publish'    => $cz_follow( 'customize-auto-draft-publish', 111, array( 'blogname' => array( 'value' => 'One' ) ), array( 'blogdescription' => array( 'value' => 'Tag' ) ), 'publish', array(), null ),
	'customize-auto-draft-draft'      => $cz_follow( 'customize-auto-draft-draft', 112, array( 'blogname' => array( 'value' => 'One' ) ), array( 'blogdescription' => array( 'value' => 'Tag' ) ), 'draft', array(), null ),
	'customize-draft-no-status'       => $cz_follow( 'customize-draft-no-status', 113, array( 'blogname' => array( 'value' => 'One' ) ), array( 'blogdescription' => array( 'value' => 'Tag' ) ), null ),
	'customize-draft-invalid-update'  => $cz_follow( 'customize-draft-invalid-update', 114, array( 'blogname' => array( 'value' => 'One' ) ), array( 'hyscribe_text' => array( 'value' => 'bad' ) ), 'draft', array(), 'draft', true ),
	'customize-dismissed-by-draft'    => array(
		'prepare' => $cz_prepare,
		'setup'   => function () use ( $cz_uuid ) {
			$id = wp_insert_post( array( 'post_type' => 'customize_changeset', 'post_status' => 'auto-draft', 'post_name' => $cz_uuid( 118 ), 'post_content' => '{}', 'post_author' => 1 ) );
			return $id;
		},
		'action'  => function () use ( $cz_uuid, $cz_save ) {
			$cz_save( 'customize-dismissed-by-draft', $cz_uuid( 119 ), array( 'customize_changeset_status' => 'draft', 'customize_changeset_data' => wp_json_encode( array( 'blogname' => array( 'value' => 'One' ) ) ) ) );
		},
	),

	'customize-draft-customized'      => $cz_case( 'customize-draft-customized', 120, null, array( 'customize_changeset_status' => 'draft', 'customized' => wp_json_encode( array( 'blogname' => 'From customized' ) ) ) ),
	'customize-empty-params'          => $cz_case( 'customize-empty-params', 121, array( 'blogdescription' => array() ), array( 'customize_changeset_status' => 'draft' ) ),
	'customize-draft-update-params'   => $cz_follow( 'customize-draft-update-params', 122, array( 'blogname' => array( 'value' => 'One', 'note' => 'n' ) ), array( 'blogname' => array( 'note' => 'm' ) ), 'draft' ),
	'customize-draft-publish-title'   => $cz_follow( 'customize-draft-publish-title', 123, array( 'blogname' => array( 'value' => 'One' ) ), array( 'blogdescription' => array( 'value' => 'Tag' ) ), 'publish', array( 'customize_changeset_title' => 'Published title' ), 'draft' ),
	// A lock of a user who is gone, or one run out, is the user's to refresh or not: the foreign one stays.
	'customize-draft-lock-refreshed'  => array(
		'prepare' => $cz_prepare,
		'setup'   => function () use ( $cz_uuid, $cz_save ) {
			global $wpdb;
			$cz_save( 'customize-draft-lock-refreshed-first', $cz_uuid( 124 ), array( 'customize_changeset_status' => 'draft', 'customize_changeset_data' => wp_json_encode( array( 'blogname' => array( 'value' => 'One' ) ) ) ) );
			$wpdb->query( "UPDATE {$wpdb->postmeta} SET meta_value = '1000:1' WHERE meta_key = '_edit_lock'" );
			wp_cache_flush();
		},
		'action'  => function () use ( $cz_uuid, $cz_save ) {
			$cz_save( 'customize-draft-lock-refreshed', $cz_uuid( 124 ), array( 'customize_changeset_status' => 'draft', 'customize_changeset_data' => wp_json_encode( array( 'blogname' => array( 'value' => 'Two' ) ) ) ) );
		},
	),
	'customize-draft-foreign-lock'    => array(
		'prepare' => $cz_prepare,
		'setup'   => function () use ( $cz_uuid, $cz_save ) {
			global $wpdb;
			$cz_save( 'customize-draft-foreign-lock-first', $cz_uuid( 125 ), array( 'customize_changeset_status' => 'draft', 'customize_changeset_data' => wp_json_encode( array( 'blogname' => array( 'value' => 'One' ) ) ) ) );
			$wpdb->query( "UPDATE {$wpdb->postmeta} SET meta_value = '1000:99' WHERE meta_key = '_edit_lock'" );
			wp_cache_flush();
		},
		'action'  => function () use ( $cz_uuid, $cz_save ) {
			$cz_save( 'customize-draft-foreign-lock', $cz_uuid( 125 ), array( 'customize_changeset_status' => 'draft', 'customize_changeset_data' => wp_json_encode( array( 'blogname' => array( 'value' => 'Two' ) ) ) ) );
		},
	),
	// A site with a permalink structure: a published changeset's GUID is its pretty link, a draft's is not.
	'customize-publish-pretty'        => array(
		'prepare' => $cz_prepare,
		'setup'   => function () {
			$GLOBALS['wp_rewrite']->set_permalink_structure( '/%postname%/' );
		},
		'action'  => function () use ( $cz_uuid, $cz_save ) {
			$cz_save( 'customize-publish-pretty', $cz_uuid( 126 ), array( 'customize_changeset_status' => 'publish', 'customize_changeset_data' => wp_json_encode( array( 'blogname' => array( 'value' => 'Pretty' ) ) ) ) );
		},
	),
	'customize-draft-pretty'          => array(
		'prepare' => $cz_prepare,
		'setup'   => function () {
			$GLOBALS['wp_rewrite']->set_permalink_structure( '/%postname%/' );
		},
		'action'  => function () use ( $cz_uuid, $cz_save ) {
			$cz_save( 'customize-draft-pretty', $cz_uuid( 127 ), array( 'customize_changeset_status' => 'draft', 'customize_changeset_data' => wp_json_encode( array( 'blogname' => array( 'value' => 'Pretty draft' ) ) ) ) );
		},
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
	// The Widgets panel: a sidebar's widgets, and instances signed by the site or sent whole by the block editor.
	'customize-widget-sidebar'        => $cz_widget( 'customize-widget-sidebar', 201, array( 'sidebars_widgets[wp_inactive_widgets]' => array( 'value' => array( 'text-2', 'Te xt_3<', 7 ) ) ) ),
	'customize-widget-new-sidebar'    => $cz_widget( 'customize-widget-new-sidebar', 202, array( 'sidebars_widgets[footer]' => array( 'value' => array( 'text-2' ) ), 'widget_text[2]' => $cz_signed( $cz_text ) ) ),
	'customize-widget-bad-hash'       => $cz_widget( 'customize-widget-bad-hash', 203, array( 'widget_text[2]' => $cz_signed( $cz_text, 'other' ) ), array(), true ),
	'customize-widget-unsigned'       => $cz_widget( 'customize-widget-unsigned', 204, array( 'widget_text[2]' => array( 'value' => array( 'title' => 'Unsigned' ) ) ), array(), true ),
	'customize-widget-signed-false'   => $cz_widget( 'customize-widget-signed-false', 205, array( 'widget_text[2]' => $cz_signed( 'b:0;' ) ), array(), true ),
	'customize-widget-empty'          => $cz_widget( 'customize-widget-empty', 206, array( 'widget_search[3]' => array( 'value' => array() ) ) ),
	'customize-widget-raw'            => $cz_widget( 'customize-widget-raw', 207, array( 'widget_search[3]' => array( 'value' => array( 'raw_instance' => array( 'title' => 'Raw' ) ) ) ) ),
	'customize-widget-raw-block'      => $cz_widget( 'customize-widget-raw-block', 208, array( 'widget_block[2]' => array( 'value' => array( 'raw_instance' => array( 'content' => '<p>x</p><script>y</script>' ) ) ) ) ),
	'customize-widget-raw-unfiltered-html' => $cz_widget( 'customize-widget-raw-unfiltered-html', 209, array( 'widget_custom_html[4]' => array( 'value' => array( 'raw_instance' => array( 'title' => 'T', 'content' => '<script>y</script>' ) ) ) ) ),
	'customize-widget-draft'          => $cz_widget( 'customize-widget-draft', 210, array( 'widget_text[2]' => $cz_signed( $cz_text ), 'sidebars_widgets[wp_inactive_widgets]' => array( 'value' => array( 'text-2' ) ) ), array( 'customize_changeset_status' => 'draft' ) ),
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
