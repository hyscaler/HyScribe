<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// A must-use plugin for reference/theme-tags/golden.sh and
// reference/classic-head/golden.sh: takes the active theme's own callbacks
// off every hook, so what core prints is recorded as core prints it; a port
// adds them back through the same hooks.
function hyscribe_remove_theme_callbacks() {
	global $wp_filter;
	$roots = array( get_template_directory() . '/', get_stylesheet_directory() . '/' );
	$own   = array();
	foreach ( $wp_filter as $hook => $chain ) {
		foreach ( $chain->callbacks as $priority => $callbacks ) {
			foreach ( $callbacks as $callback ) {
				$function = $callback['function'];
				if ( is_array( $function ) ) {
					$reflection = new ReflectionMethod( $function[0], $function[1] );
				} elseif ( is_object( $function ) && ! $function instanceof Closure ) {
					$reflection = new ReflectionMethod( $function, '__invoke' );
				} elseif ( is_string( $function ) && str_contains( $function, '::' ) ) {
					$reflection = new ReflectionMethod( $function );
				} elseif ( is_string( $function ) && ! function_exists( $function ) ) {
					continue;
				} else {
					$reflection = new ReflectionFunction( $function );
				}
				$file = (string) $reflection->getFileName();
				if ( str_starts_with( $file, $roots[0] ) || str_starts_with( $file, $roots[1] ) ) {
					$own[] = array( $hook, $function, $priority );
				}
			}
		}
	}
	foreach ( $own as $callback ) {
		remove_filter( $callback[0], $callback[1], $callback[2] );
	}
}
