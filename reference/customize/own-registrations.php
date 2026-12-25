<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// For reference/customize/golden.sh, the c48own variant: what a theme's
// customize_register callback adds (the crates/hyscribe-http tests add the
// same through the customize calls of the extension SDK). Kept beside the
// must-use plugins, not in them, and required by variants.php.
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
