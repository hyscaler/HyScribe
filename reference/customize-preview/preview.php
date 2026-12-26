<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// A must-use plugin for the Customizer preview's golden: the settings the
// test theme of HyScribe's tests (crates/hyscribe-ext/guest/theme) registers,
// with core's own registrations left out, and the probe line its templates
// print, which the golden records.

add_filter( 'customize_loaded_components', '__return_empty_array' );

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

add_action(
	'customize_register',
	function ( $manager ) {
		remove_action( 'customize_register', array( $manager, 'register_controls' ) );
		add_filter(
			'customize_sanitize_hyscribe_text',
			function ( $value ) {
				return $value . '5';
			},
			5
		);
		add_filter(
			'customize_sanitize_hyscribe_text',
			function ( $value ) {
				return $value . '20';
			},
			20
		);
		add_filter(
			'customize_validate_hyscribe_text',
			function ( $validity, $value ) {
				if ( 'worse' === $value ) {
					$validity->add( 'worse', 'Worse.' );
				}
				return $validity;
			},
			20,
			2
		);
		$manager->add_panel( 'hyscribe_panel', array( 'title' => 'Panel' ) );
		$manager->add_section(
			'hyscribe_links',
			array(
				'title' => 'Links',
				'panel' => 'hyscribe_panel',
			)
		);
		$manager->add_setting(
			'hyscribe_text',
			array(
				'default'           => 'hello',
				'transport'         => 'postMessage',
				'sanitize_callback' => function ( $value ) {
					return $value . '10';
				},
				'validate_callback' => function ( $validity, $value ) {
					if ( 'bad' === $value ) {
						$validity->add( 'bad', 'Too bad.' );
					}
					return $validity;
				},
			)
		);
		$manager->add_setting(
			'hyscribe_plain',
			array(
				'type'       => 'option',
				'capability' => 'manage_options',
				'default'    => null,
			)
		);
		$manager->add_setting(
			'hyscribe_broken',
			array(
				'sanitize_callback' => '__return_null',
			)
		);
		$manager->add_setting(
			'hyscribe_nested[a]',
			array(
				'default' => 'x',
			)
		);
		$manager->add_control(
			'hyscribe_text',
			array(
				'section' => 'hyscribe_links',
				'type'    => 'text',
			)
		);
	},
	0
);

add_action(
	'wp_head',
	function () {
		$text   = get_theme_mod( 'hyscribe_text', false );
		$plain  = get_option( 'hyscribe_plain', false );
		$nested = get_theme_mod( 'hyscribe_nested', false );
		printf(
			"<!--hs-probe preview=%s text=%s plain=%s nested=%s-->\n",
			is_customize_preview() ? 'yes' : 'no',
			false === $text ? '-' : $text,
			false === $plain ? '-' : $plain,
			false === $nested ? '-' : wp_json_encode( $nested )
		);
	}
);
