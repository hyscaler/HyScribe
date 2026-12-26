<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// A must-use plugin for `reference/theme-tags/golden.sh more`: where the
// template loader has picked the theme's template, the lines of the page's
// section of more.list are run and their answers printed instead of the
// page, one line each, hyscribe-tag<TAB>name<TAB>hex(value).
$GLOBALS['hyscribe_hierarchy'] = array();
add_filter(
	'all',
	function ( $hook, $files = null ) {
		if ( str_ends_with( $hook, '_template_hierarchy' ) ) {
			$GLOBALS['hyscribe_hierarchy'][] = array( $hook, $files );
		}
	},
	10,
	2
);
add_filter(
	'template_include',
	function () {
		hyscribe_remove_theme_callbacks();
		// The loop's place, without the output of a template.
		if ( have_posts() ) {
			the_post();
		}
		$out = array();
		$put = function ( $name, $value ) use ( &$out ) {
			$out[] = "hyscribe-tag\t" . $name . "\t" . bin2hex( (string) $value );
		};
		// The host does not hand out a term's group, taxonomy ID and filter.
		$plain = function ( $value ) use ( &$plain ) {
			if ( $value instanceof WP_Term ) {
				$value = $value->to_array();
				unset( $value['term_group'], $value['term_taxonomy_id'], $value['filter'] );
			}
			return is_array( $value ) ? array_map( $plain, $value ) : $value;
		};
		$at = 0;
		foreach ( file( __DIR__ . '/hyscribe-more.list', FILE_IGNORE_NEW_LINES ) as $line ) {
			$fields = explode( "\t", $line );
			if ( 'page' === $fields[0] ) {
				++$at;
				continue;
			}
			if ( '#' === $line[0] || (int) $GLOBALS['hyscribe_options']['_case'] !== $at ) {
				continue;
			}
			$kind = $fields[0];
			$name = $fields[1] ?? '';
			$given = isset( $fields[2] ) ? json_decode( $fields[2], true ) : null;
			switch ( $kind ) {
				case 'support':
					add_theme_support( $name, $given );
					add_theme_support( $name, array( '__jit' => true ) );
					break;
				case 'mod':
					remove_all_filters( "theme_mod_$name" );
					add_filter( "theme_mod_$name", fn() => $given );
					break;
				case 'watch':
					add_filter(
						$name,
						function ( ...$args ) use ( $put, $name, $plain ) {
							$put( "watch $name", wp_json_encode( $plain( $args ) ) );
							return $args[0];
						},
						10,
						9
					);
					break;
				case 'postpass':
					require_once ABSPATH . WPINC . '/class-phpass.php';
					$_COOKIE[ 'wp-postpass_' . COOKIEHASH ] = ( new PasswordHash( 8, true ) )->HashPassword( $given );
					break;
				case 'hierarchy':
					$put( 'hierarchy', wp_json_encode( $GLOBALS['hyscribe_hierarchy'] ) );
					break;
				case 'is':
				case 'get':
					ob_start();
					$got = $name( ...$given );
					$put( "$kind $name", wp_json_encode( array( $plain( $got ), ob_get_clean() ) ) );
					break;
				case 'print':
					ob_start();
					$name( ...$given );
					$put( "print $name", ob_get_clean() );
					break;
				case 'echo':
					$put( "echo $name", $name( ...$given ) );
					break;
				case 'scripts':
					ob_start();
					wp_scripts()->do_footer_items();
					$put( 'scripts', ob_get_clean() );
					break;
			}
		}
		echo implode( "\n", $out ), "\n";
		exit;
	},
	PHP_INT_MAX
);
