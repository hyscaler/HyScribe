<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// A must-use plugin for `reference/comment-callback/golden.sh arguments`:
// where the template loader has picked the classic theme's template, the
// first post's comments are listed with each line of arguments.list, a name
// and the arguments as JSON. A callback given as 1 is a closure that prints
// the links and the arguments it is given, an end-callback given as 2 one
// that prints the end. The comments are set up again before each list, from
// the comment page the request asked for. It only reads.
add_filter(
	'template_include',
	function () {
		hyscribe_remove_theme_callbacks();
		add_filter( 'comments_template', fn() => WP_CONTENT_DIR . '/index.php' );
		$callbacks = array(
			'callback'     => function ( $comment, $args, $depth ) {
				echo '<li>', get_comment_ID(), "\n";
				echo get_comment_link( $comment ), ' ', get_comment_link( $comment, $args ), ' ', get_comment_link( $comment->comment_ID, 3 ), ' ', get_comment_link( $comment, array( 'per_page' => 4 ) ), ' ', get_comment_link( $comment, array( 'cpage' => 7 ) ), "\n";
				echo wp_json_encode( array( $depth, array_diff_key( $args, array( 'callback' => 1, 'end-callback' => 1 ) ) ) ), "\n";
			},
			'end-callback' => function ( $comment, $args, $depth ) {
				echo '</li>', get_comment_ID(), ' ', $depth, "\n";
			},
		);
		$out  = array();
		$page = get_query_var( 'cpage' );
		the_post();
		foreach ( file( __DIR__ . '/hyscribe-arguments.list', FILE_IGNORE_NEW_LINES ) as $line ) {
			if ( '#' === $line[0] ) {
				continue;
			}
			list( $name, $args ) = explode( "\t", $line );
			$args = json_decode( $args, true );
			foreach ( $callbacks as $key => $callback ) {
				if ( is_array( $args ) && ! empty( $args[ $key ] ) ) {
					$args[ $key ] = $callback;
				}
			}
			set_query_var( 'cpage', $page );
			comments_template();
			$put = function ( $of, $value ) use ( &$out, $name ) {
				$out[] = "hyscribe-tag\t$name$of\t" . bin2hex( (string) $value );
			};
			ob_start();
			$returned = wp_list_comments( $args );
			$put( '', ob_get_clean() );
			if ( null !== $returned ) {
				$put( ':returned', $returned );
			}
			$put( ':links', get_previous_comments_link() . ' ' . get_next_comments_link() );
		}
		echo implode( "\n", $out ), "\n";
		exit;
	}
);
