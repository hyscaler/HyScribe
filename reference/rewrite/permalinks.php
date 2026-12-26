<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// A must-use plugin for the rewrite oracles: a request carrying
// X-HyScribe-Permalinks: structure|category base|tag base|page on front|page for posts|random base|off|comments
// (a random base of its own; `comments`, `oldest` or `newest`, pages the
// comments from that end; `off` as the seventh field turns the random content
// redirect off with the filter `wp_enable_random_content_redirect`)
// is served as on a site with those settings. They come from option
// filters, and the rewrite rules are built without being saved, so nothing
// is written to the database. X-HyScribe-Home is the site's address for the
// request. With X-HyScribe-Parse, the request ends after
// WP::parse_request() with what it found, as JSON.
if ( isset( $_SERVER['HTTP_X_HYSCRIBE_HOME'] ) ) {
	foreach ( array( 'home', 'siteurl' ) as $name ) {
		add_filter( "pre_option_$name", fn() => $_SERVER['HTTP_X_HYSCRIBE_HOME'] );
	}
}
if ( isset( $_SERVER['HTTP_X_HYSCRIBE_PERMALINKS'] ) ) {
	list( $structure, $category, $tag, $front, $posts, $random, $off, $comments ) = array_pad( explode( '|', $_SERVER['HTTP_X_HYSCRIBE_PERMALINKS'] ), 8, '' );
	$options = array(
		'permalink_structure' => $structure,
		'category_base'       => $category,
		'tag_base'            => $tag,
	);
	if ( '' !== $front || '' !== $posts ) {
		$options['page_on_front']  = $front;
		$options['page_for_posts'] = $posts;
		$options['show_on_front']  = 'page';
	}
	if ( '' !== $comments ) {
		$options['page_comments']         = '1';
		$options['default_comments_page'] = $comments;
	}
	if ( '' !== $random ) {
		$options['wp_random_base'] = $random;
	}
	foreach ( $options as $name => $value ) {
		// The taxonomy bases come in as the database holds them, so get_option()
		// runs its own filter over them (_wp_filter_taxonomy_base()).
		if ( in_array( $name, array( 'category_base', 'tag_base' ), true ) ) {
			add_filter( "option_$name", fn() => $value, 5 );
		} else {
			add_filter( "pre_option_$name", fn() => $value );
		}
	}
	if ( 'off' === $off ) {
		add_filter( 'wp_enable_random_content_redirect', '__return_false' );
	}
	add_filter(
		'pre_option_rewrite_rules',
		function () {
			$GLOBALS['wp_rewrite']->matches = 'matches';
			return $GLOBALS['wp_rewrite']->rewrite_rules();
		}
	);
}
if ( isset( $_SERVER['HTTP_X_HYSCRIBE_PARSE'] ) ) {
	add_action(
		'parse_request',
		function ( $wp ) {
			$vars = $wp->query_vars;
			ksort( $vars );
			header( 'Content-Type: application/json' );
			echo wp_json_encode(
				array(
					'rule'  => $wp->matched_rule,
					'query' => $wp->matched_query,
					'vars'  => $vars,
				),
				JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE
			);
			exit;
		},
		-1000
	);
}
