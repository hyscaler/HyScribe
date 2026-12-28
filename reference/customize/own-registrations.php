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
		}
	);
	return;
}
if ( 'c48own3' === ( $_COOKIE['hyscribe_variant'] ?? '' ) ) {
	// The c48own3 variant: panel, section and control types of a theme's own
	// with their templates and the data they add, controls with several
	// settings or none, what cannot be shown beside them, and core's entries
	// presented otherwise.
	add_action(
		'customize_register',
		function ( $wp_customize ) {
			class Hyscribe_Own_Panel extends WP_Customize_Panel {
				public $type = 'own-panel';
				public function json() {
					return array_merge( parent::json(), array( 'badge' => 'New <b>&</b>' ) );
				}
				protected function render_template() {
					echo '<li id="accordion-panel-{{ data.id }}">{{ data.badge }}</li>';
				}
				protected function content_template() {
					echo '<li>{{{ data.description }}}</li>';
				}
			}
			class Hyscribe_Own_Section extends WP_Customize_Section {
				public $type    = 'own-upsell';
				public $pro_url = '';
				public function json() {
					$json            = parent::json();
					$json['pro_url'] = esc_url_raw( $this->pro_url );
					$json['id']      = $this->id;
					return $json;
				}
				protected function render_template() {
					echo '<li class="own-{{ data.type }}"><# if ( data.pro_url ) { #><a href="{{ data.pro_url }}">{{ data.title }}</a><# } #></li>';
				}
			}
			class Hyscribe_Own_Range extends WP_Customize_Control {
				public $type  = 'own-range';
				public $units = array();
				public function to_json() {
					parent::to_json();
					$this->json['units'] = $this->units;
					$this->json['label'] = 'Label: ' . $this->label;
					foreach ( $this->settings as $key => $setting ) {
						$this->json[ $key ] = array(
							'link'    => $this->get_link( $key ),
							'value'   => $this->value( $key ),
							'default' => $setting->default,
						);
					}
				}
				protected function content_template() {
					echo '<label>{{ data.label }}</label><# _.each( data.units, function( unit ) { #>{{ unit }}<# } ); #>';
				}
				protected function render_content() {}
			}
			class Hyscribe_Own_Color extends WP_Customize_Color_Control {
				public $type    = 'own-color';
				public $palette = array( '#000000', '#ffffff' );
				public function to_json() {
					parent::to_json();
					$this->json['palette'] = $this->palette;
				}
			}
			class Hyscribe_Own_Note extends WP_Customize_Control {
				public $type = 'own-note';
				protected function render_content() {
					echo '<h3>' . esc_html( $this->label ) . '</h3>';
				}
			}
			$wp_customize->register_panel_type( 'Hyscribe_Own_Panel' );
			$wp_customize->register_section_type( 'Hyscribe_Own_Section' );
			$wp_customize->register_control_type( 'Hyscribe_Own_Range' );
			$wp_customize->register_control_type( 'Hyscribe_Own_Color' );

			$wp_customize->get_setting( 'blogname' )->transport        = 'postMessage';
			$wp_customize->get_setting( 'blogdescription' )->transport = 'postMessage';
			$wp_customize->get_control( 'blogname' )->priority         = 3;
			$wp_customize->get_control( 'blogname' )->label            = 'Name & <b>all</b>';
			$wp_customize->get_control( 'blogdescription' )->section     = 'own_named';
			$wp_customize->get_control( 'blogdescription' )->description = 'Say <em>it</em>';
			$wp_customize->get_section( 'title_tagline' )->title    = 'Identity &amp; more';
			$wp_customize->get_section( 'title_tagline' )->priority = 130;
			$wp_customize->get_section( 'static_front_page' )->description = '';
			$wp_customize->get_section( 'static_front_page' )->panel       = 'own_panel3';

			$wp_customize->add_panel( new Hyscribe_Own_Panel( $wp_customize, 'own_panel3', array( 'title' => 'Own three', 'description' => 'About' ) ) );
			$wp_customize->add_section( new Hyscribe_Own_Section( $wp_customize, 'own_upsell', array( 'title' => 'More', 'pro_url' => 'https://example.com/?a=1&b=2', 'priority' => 0 ) ) );
			$wp_customize->add_section( 'own_named', array( 'title' => 'Named', 'panel' => 'own_panel3' ) );
			$wp_customize->add_section( 'own_denied', array( 'title' => 'Denied', 'capability' => 'manage_network' ) );
			$wp_customize->add_section( 'own_in_themes', array( 'title' => 'In themes', 'panel' => 'themes' ) );
			$settings = array(
				'own_desktop' => array( 'default' => 20 ),
				'own_mobile'  => array( 'default' => '5' ),
				'own_tint'    => array( 'default' => '#ff0000' ),
				'own_shade'   => array( 'default' => '' ),
				'own_picture' => array( 'default' => 'https://example.com/a.png' ),
				'own_file'    => array(),
				'own_kind'    => array(
					'type'    => 'own_storage',
					'default' => array( 'x' => 1 ),
				),
			);
			foreach ( $settings as $id => $args ) {
				$wp_customize->add_setting( $id, $args );
			}
			$both = array(
				'desktop' => 'own_desktop',
				'mobile'  => 'own_mobile',
			);
			$wp_customize->add_control( new Hyscribe_Own_Range( $wp_customize, 'own_range[both]', array( 'section' => 'own_named', 'label' => 'Width', 'settings' => $both, 'units' => array( 'px', '%' ) ) ) );
			$wp_customize->add_control( new Hyscribe_Own_Color( $wp_customize, 'own_tint', array( 'section' => 'own_named', 'label' => 'Tint' ) ) );
			$wp_customize->add_control( new WP_Customize_Color_Control( $wp_customize, 'own_shade', array( 'section' => 'own_named', 'label' => 'Shade', 'mode' => 'hue' ) ) );
			$wp_customize->add_control( new WP_Customize_Image_Control( $wp_customize, 'own_picture', array( 'section' => 'own_named', 'label' => 'Picture &amp; frame' ) ) );
			$wp_customize->add_control( new WP_Customize_Upload_Control( $wp_customize, 'own_file', array( 'section' => 'own_named', 'label' => 'File' ) ) );
			$wp_customize->add_control( new Hyscribe_Own_Note( $wp_customize, 'own_note[none]', array( 'section' => 'title_tagline', 'label' => 'A note', 'settings' => array() ) ) );
			$controls = array(
				'own_plain_both'   => array( 'settings' => $both ),
				'own_plain_list'   => array( 'settings' => array( 'own_desktop' ) ),
				'own_plain_none'   => array( 'settings' => array(), 'type' => 'checkbox' ),
				'own_plain_radio'  => array( 'settings' => $both, 'type' => 'radio', 'choices' => array( 'a' => 'A' ) ),
				'own_plain_select' => array( 'settings' => $both, 'type' => 'select', 'choices' => array( 'a' => 'A' ) ),
				'own_plain_area'   => array( 'settings' => $both, 'type' => 'textarea' ),
				'own_plain_pages'  => array( 'settings' => $both, 'type' => 'dropdown-pages' ),
				'own_no_setting'   => array(),
				'own_one_missing'  => array( 'settings' => array( 'default' => 'own_tint', 'other' => 'own_gone' ) ),
				'own_other_kind'   => array( 'settings' => 'own_kind', 'type' => 'hidden' ),
				'own_no_section'   => array( 'settings' => 'own_tint', 'section' => 'own_gone' ),
				'own_in_denied'    => array( 'settings' => 'own_tint', 'section' => 'own_denied' ),
			);
			foreach ( $controls as $id => $args ) {
				$wp_customize->add_control( $id, $args + array( 'section' => 'own_named', 'label' => $id ) );
			}
		}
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
	}
);
