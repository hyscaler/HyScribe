<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// For reference/customize/golden.sh, the c48own variant: what a theme's
// customize_register callback adds (the crates/hyscribe-http tests add the
// same through the customize calls of the extension SDK). Kept beside the
// must-use plugins, not in them, and required by variants.php.
if ( 'c48own2' === ( $_COOKIE['hyscribe_variant'] ?? '' ) ) {
	// The c48own2 variant: settings whose ids have brackets, a script value
	// callback, and controls with input attributes.
	function hyscribe_own_js( $value ) {
		return is_string( $value ) ? strtoupper( $value ) . ' &amp; js' : $value;
	}
	add_filter(
		'theme_mod_own_group',
		fn() => array(
			'title' => 'Stored <b>title</b>',
			'size'  => 7,
		)
	);
	add_filter( 'pre_option_own_opts', fn() => array( 'color' => 'teal' ) );
	add_action(
		'customize_register',
		function ( $wp_customize ) {
			$wp_customize->add_section(
				'own_attrs',
				array(
					'title'    => 'Own attributes',
					'priority' => 5,
				)
			);
			$settings = array(
				'own_group[title]' => array( 'default' => 'Group' ),
				'own_group[size]'  => array( 'default' => 3 ),
				'own_group[none]'  => array( 'default' => 'dflt' ),
				'own_opts[color]'  => array(
					'type'    => 'option',
					'default' => 'red',
				),
				'own_js'           => array(
					'default'             => 'say "hi" & <b>go</b>',
					'sanitize_js_callback' => 'hyscribe_own_js',
				),
				'own_js_int'       => array(
					'default'             => 4,
					'sanitize_js_callback' => 'hyscribe_own_js',
				),
				'own_range'        => array( 'default' => 5 ),
				'own_area'         => array( 'default' => 'Lines' ),
				'own_plain'        => array( 'default' => 'p' ),
				'own_given'        => array( 'default' => 'g' ),
			);
			foreach ( $settings as $id => $args ) {
				$wp_customize->add_setting( $id, $args );
			}
			$controls = array(
				'own_group[title]' => array( 'label' => 'Group title' ),
				'own_group[size]'  => array(
					'type'        => 'number',
					'label'       => 'Group size',
					'input_attrs' => array(
						'min'  => 1,
						'max'  => 9,
						'step' => 2,
					),
				),
				'own_group[none]'  => array( 'label' => 'Group none' ),
				'own_opts[color]'  => array( 'label' => 'Colour' ),
				'own_js'           => array(
					'label'       => 'Script value',
					'input_attrs' => array(
						'placeholder' => 'Say "x" & <y>',
						'class'       => 'own-input',
						'data-n'      => true,
					),
				),
				'own_js_int'       => array( 'label' => 'Script int' ),
				'own_range'        => array(
					'type'        => 'range',
					'label'       => 'Range',
					'input_attrs' => array( 'min' => 0 ),
				),
				'own_area'         => array(
					'type'        => 'textarea',
					'label'       => 'Area',
					'input_attrs' => array(
						'cols' => 20,
						'rows' => 3,
					),
				),
				'own_plain'        => array(
					'type'        => 'textarea',
					'label'       => 'Area plain',
					'input_attrs' => array( 'maxlength' => 40 ),
				),
				'own_given'        => array(
					'label'       => 'Given value',
					'input_attrs' => array( 'value' => 'fixed' ),
				),
			);
			foreach ( $controls as $id => $args ) {
				$args['section'] = 'own_attrs';
				$wp_customize->add_control( $id, $args );
			}
		},
		20
	);
	return;
}
add_action(
	'customize_register',
	function ( $wp_customize ) {
		if ( ! class_exists( 'Hyscribe_Own_Control' ) ) {
			class Hyscribe_Own_Control extends WP_Customize_Control {
				public $type = 'own_custom';
			
				protected function render_content() {
					echo '<span class="own">Custom ' . esc_html( $this->label ) . '</span>';
				}
			}
		}
		$wp_customize->add_panel(
			'own_panel',
			array(
				'title'       => 'Own panel & more',
				'description' => 'Panel <em>text</em>',
				'priority'    => 30,
			)
		);
		$wp_customize->add_section(
			'own_links',
			array(
				'title'       => 'Own links',
				'panel'       => 'own_panel',
				'priority'    => 40,
				'description' => 'Links section',
			)
		);
		$wp_customize->add_section(
			'own_top',
			array(
				'title'    => 'Own top',
				'priority' => 5,
			)
		);
		$wp_customize->add_section(
			'own_hidden',
			array(
				'title'           => 'Own hidden',
				'priority'        => 6,
				'active_callback' => '__return_false',
			)
		);
		$wp_customize->add_section(
			'own_denied',
			array(
				'title'      => 'Own denied',
				'capability' => 'manage_network',
			)
		);
		$settings = array(
			'own_text'   => array(
				'default'   => 'hello',
				'transport' => 'postMessage',
			),
			'own_note'   => array( 'default' => '<b>Note</b> & more' ),
			'own_flag'   => array( 'default' => true ),
			'own_choice' => array( 'default' => 'b' ),
			'own_radio'  => array( 'default' => 'r2' ),
			'own_page'   => array( 'default' => 2 ),
			'own_url'    => array( 'default' => 'https://example.com/' ),
			'own_opt'    => array(
				'type'       => 'option',
				'capability' => 'manage_options',
				'default'    => 'x',
			),
			'own_custom' => array( 'default' => 'c' ),
			'own_secret' => array(
				'capability' => 'manage_network',
				'default'    => 's',
			),
		);
		foreach ( $settings as $id => $args ) {
			$wp_customize->add_setting( $id, $args );
		}
		$wp_customize->add_control(
			'own_text',
			array(
				'section'     => 'own_links',
				'label'       => 'Own text',
				'description' => 'Say <em>hello</em>',
				'priority'    => 20,
			)
		);
		$wp_customize->add_control(
			'own_note',
			array(
				'section' => 'own_links',
				'type'    => 'textarea',
				'label'   => 'Note & co',
			)
		);
		$wp_customize->add_control(
			'own_flag',
			array(
				'section' => 'own_top',
				'type'    => 'checkbox',
				'label'   => 'Flag',
			)
		);
		$wp_customize->add_control(
			'own_choice',
			array(
				'section'     => 'own_top',
				'type'        => 'select',
				'label'       => 'Choice',
				'description' => 'Pick one',
				'choices'     => array(
					'a' => 'Alpha',
					'b' => 'Beta & co',
				),
			)
		);
		$wp_customize->add_control(
			'own_radio',
			array(
				'section' => 'own_top',
				'type'    => 'radio',
				'label'   => 'Radio',
				'choices' => array(
					'r1' => 'One',
					'r2' => 'Two',
				),
			)
		);
		$wp_customize->add_control(
			'own_page',
			array(
				'section' => 'own_links',
				'type'    => 'dropdown-pages',
				'label'   => 'Page',
			)
		);
		$wp_customize->add_control(
			'own_url',
			array(
				'section' => 'own_links',
				'type'    => 'url',
				'label'   => 'Address',
			)
		);
		$wp_customize->add_control(
			'own_opt',
			array(
				'section'  => 'own_top',
				'label'    => 'Option',
				'priority' => 5,
			)
		);
		$wp_customize->add_control(
			new Hyscribe_Own_Control(
				$wp_customize,
				'own_custom',
				array(
					'section' => 'own_top',
					'label'   => 'Thing',
				)
			)
		);
		$wp_customize->add_control(
			'own_secret',
			array(
				'section' => 'own_top',
				'label'   => 'Secret',
			)
		);
		$wp_customize->add_control(
			'own_hidden_control',
			array(
				'section'         => 'own_top',
				'label'           => 'Inactive',
				'settings'        => 'own_text',
				'active_callback' => '__return_false',
			)
		);
	},
	20
);
