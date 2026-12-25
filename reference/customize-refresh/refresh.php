<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// A must-use plugin for the selective refresh golden: the theme features,
// settings, partials and filters the test theme of HyScribe's tests
// (crates/hyscribe-ext/guest/theme) registers.

add_action(
	'after_setup_theme',
	function () {
		add_theme_support( 'custom-logo' );
		add_theme_support(
			'custom-header',
			array(
				'video'  => true,
				'width'  => 1000,
				'height' => 250,
			)
		);
		add_theme_support( 'custom-background' );
	}
);

// The nonces a signed in user's preview posts: `?hs_nonce=preview` or `save`.
add_action(
	'init',
	function () {
		if ( isset( $_GET['hs_nonce'] ) ) {
			$action = 'save' === $_GET['hs_nonce'] ? 'save-customize_' : 'preview-customize_';
			echo wp_create_nonce( $action . get_stylesheet() ); // phpcs:ignore
			exit;
		}
	},
	20
);

// After the manager, as a theme's functions.php comes: core's partials first.
add_action(
	'after_setup_theme',
	function () {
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

		add_action(
			'customize_register',
			function ( $manager ) {
				$manager->add_setting(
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
				$refresh = $manager->selective_refresh;
				$refresh->add_partial( 'hyscribe_text', array() );
				$refresh->add_partial(
					'hyscribe_mod',
					array(
						'selector'            => '.hyscribe-text',
						'settings'            => array( 'hyscribe_text' ),
						'container_inclusive' => true,
						'fallback_refresh'    => false,
						'render_callback'     => fn( $partial, $context ) => '<p>' . get_theme_mod( 'hyscribe_text' ) . '|' . $partial->id . '|' . wp_json_encode( $context ) . '</p>',
					)
				);
				$refresh->add_partial(
					'hyscribe_title',
					array(
						'selector'        => '.site-title',
						'settings'        => 'blogname',
						'type'            => 'hyscribe',
						'render_callback' => fn() => get_bloginfo( 'name', 'display' ),
					)
				);
				$refresh->add_partial(
					'hyscribe_silent',
					array(
						'settings'        => array( 'blogname' ),
						'render_callback' => function () {},
					)
				);
				$refresh->add_partial(
					'hyscribe_capped',
					array(
						'settings'        => array( 'blogname' ),
						'capability'      => 'hyscribe_nobody',
						'render_callback' => fn() => 'never',
					)
				);
				$refresh->add_partial(
					'hyscribe_missing',
					array(
						'settings'        => array( 'blogname', 'hyscribe_none' ),
						'primary_setting' => 'hyscribe_none',
						'render_callback' => fn() => 'never',
					)
				);
				$refresh->add_partial( 'hyscribe_gone', array( 'settings' => array( 'blogname' ) ) );
				$refresh->remove_partial( 'hyscribe_gone' );
			}
		);

		add_filter(
			'customize_dynamic_partial_args',
			function ( $args, $id ) {
				return 'hyscribe_dynamic' === $id ? array( 'settings' => array( 'blogname' ) ) : $args;
			},
			10,
			2
		);
		add_filter(
			'customize_partial_render',
			function ( $rendered, $partial, $context ) {
				return 'hyscribe_mod' === $partial->id ? $rendered . '<!--filtered-->' : $rendered;
			},
			10,
			3
		);
		add_filter(
			'customize_partial_render_hyscribe_dynamic',
			function ( $rendered, $partial, $context ) {
				return wp_json_encode( array( $rendered, $partial->id, $context ) );
			},
			10,
			3
		);
		add_filter(
			'customize_render_partials_response',
			function ( $response, $refresh, $partials ) {
				$response['hyscribe'] = count( $partials );
				return $response;
			},
			10,
			3
		);
	}
);

// What the test theme's template prints of its logo and header.
add_action(
	'wp_body_open',
	function () {
		echo '<!--hs-->';
		the_custom_logo();
		the_custom_header_markup();
		echo '<!--/hs-->';
	}
);
