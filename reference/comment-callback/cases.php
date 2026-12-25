<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// A must-use plugin for reference/comment-callback/golden.sh: where the
// template loader has picked the classic theme's template, the first post's
// comments are listed by wp_list_comments() with a theme's callback and
// end-callback, as a theme such as GeneratePress passes them, and with none,
// one line each, hyscribe-tag<TAB>name<TAB>hex(value). The callbacks print
// what a theme's would from the comment tags and the arguments they are
// given. The theme's own callbacks and comments.php are left out. It only reads.
add_filter(
	'template_include',
	function () {
		hyscribe_remove_theme_callbacks();
		// The theme's own comments.php would list the comments first.
		add_filter( 'comments_template', fn() => WP_CONTENT_DIR . '/index.php' );
		$item = function ( $comment, $args, $depth ) {
			$tag = 'div' === $args['style'] ? 'div' : 'li';
			echo "<$tag id=\"comment-";
			comment_ID();
			echo '" ';
			comment_class( $args['has_children'] ? 'parent' : '', $comment );
			echo ">\n";
			echo get_avatar( $comment, 24 ), "\n";
			echo '<b class="fn">';
			comment_author_link();
			echo "</b>\n";
			echo '<a href="', esc_url( get_comment_link( $comment ) ), '">';
			comment_date();
			echo ' ';
			comment_time( 'H:i' );
			echo "</a>\n";
			edit_comment_link( 'Edit', '<span class="edit">', '</span>' );
			echo "\n", get_comment_type(), ' ', get_comment_author(), ' ', get_comment_author_url(), ' ', get_comment_ID(), ' ', get_comment_date( 'Y-m-d' ), ' ', get_comment_time( 'H:i' ), ' ', $comment->comment_approved, ' ', $comment->user_id, "\n";
			echo get_comment_text(), "\n";
			echo '<div class="text">';
			comment_text();
			echo "</div>\n";
			comment_reply_link(
				array_merge(
					$args,
					array(
						'add_below' => 'comment',
						'depth'     => $depth,
						'max_depth' => $args['max_depth'],
						'before'    => '<div class="reply">',
						'after'     => '</div>',
					)
				)
			);
			echo "\n", wp_json_encode( array( $depth, array_diff_key( $args, array( 'callback' => 1, 'end-callback' => 1 ) ) ) ), "\n";
		};
		$end = function ( $comment, $args, $depth ) {
			$tag = 'div' === $args['style'] ? 'div' : 'li';
			echo "</$tag><!-- end ", $comment->comment_ID, ' global ', get_comment_ID(), ' depth ', $depth, ' ', wp_json_encode( $args['has_children'] ), " -->\n";
		};
		$cases = array(
			'callback-ol'      => array( 'style' => 'ol', 'callback' => $item ),
			'callback-div-end' => array( 'style' => 'div', 'callback' => $item, 'end-callback' => $end ),
			'callback-extra'   => array( 'callback' => $item, 'end-callback' => $end, 'avatar_size' => 24, 'short_ping' => true, 'theme_own' => 'x' ),
			'end-only'         => array( 'style' => 'ul', 'end-callback' => $end ),
			'div-core'         => array( 'style' => 'div' ),
			'div-short-ping'   => array( 'style' => 'div', 'short_ping' => true ),
		);
		$out = array();
		while ( have_posts() ) {
			the_post();
			comments_template();
			foreach ( $cases as $name => $args ) {
				ob_start();
				wp_list_comments( $args );
				$out[] = "hyscribe-tag\t" . get_the_ID() . ":$name\t" . bin2hex( ob_get_clean() );
			}
		}
		echo implode( "\n", $out ), "\n";
		exit;
	}
);
