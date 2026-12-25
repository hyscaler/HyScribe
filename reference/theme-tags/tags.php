<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// A must-use plugin for reference/theme-tags/golden.sh: where the template
// loader has picked the classic theme's template, the template tags the
// host answers for a theme (ADR 0023) are printed instead of the page, one
// line each, hyscribe-tag<TAB>name<TAB>hex(value), and nothing is rendered.
// The theme's own callbacks are taken off first: its port adds them through
// the same hooks, so the tags are recorded as core answers them. It only
// reads; the edit links come last, as users wp_set_current_user() sets.
add_filter(
	'template_include',
	function () {
		hyscribe_remove_theme_callbacks();
		$out  = array();
		$bool = fn( $value ) => $value ? 'true' : 'false';
		$put  = function ( $name, $value ) use ( &$out ) {
			$out[] = "hyscribe-tag\t" . $name . "\t" . bin2hex( (string) $value );
		};
		$conditionals = array( 'is_home', 'is_front_page', 'is_singular', 'is_single', 'is_page', 'is_attachment', 'is_archive', 'is_category', 'is_tag', 'is_tax', 'is_author', 'is_date', 'is_year', 'is_month', 'is_day', 'is_time', 'is_search', 'is_404', 'is_paged', 'is_preview', 'is_feed', 'is_embed', 'is_privacy_policy', 'is_page_template', 'is_admin', 'is_rtl', 'in_the_loop' );
		foreach ( $conditionals as $tag ) {
			$put( $tag, $bool( $tag() ) );
		}
		$put( 'is_singular:page', $bool( is_singular( 'page' ) ) );
		$put( 'is_singular:post', $bool( is_singular( 'post' ) ) );
		$ids = array();
		while ( have_posts() ) {
			the_post();
			$ids[] = get_the_ID() . ( in_the_loop() ? '' : '!' );
		}
		$put( 'loop', implode( ',', $ids ) );
		$put( 'in_the_loop:after', $bool( in_the_loop() ) );
		rewind_posts();
		$put( 'have_posts:rewound', $bool( have_posts() ) );
		wp_reset_postdata();
		ob_start();
		language_attributes();
		$put( 'language_attributes', ob_get_clean() );
		ob_start();
		body_class();
		$put( 'body_class', ob_get_clean() );
		ob_start();
		wp_body_open();
		$put( 'wp_body_open', ob_get_clean() );
		$put( 'has_custom_logo', $bool( has_custom_logo() ) );
		ob_start();
		the_custom_logo();
		$put( 'the_custom_logo', ob_get_clean() );
		foreach ( array( 'menu-1', 'menu-2' ) as $location ) {
			$menu = wp_nav_menu(
				array(
					'theme_location' => $location,
					'fallback_cb'    => false,
					'container'      => false,
					'echo'           => false,
				)
			);
			$put( "wp_nav_menu:$location", false === $menu ? 'false' : 'markup:' . $menu );
		}
		// The logo printed again in the header and the footer: its high
		// priority is taken once.
		foreach ( array( 'header', 'footer' ) as $part ) {
			do_action( "get_$part", null, array() );
			ob_start();
			the_custom_logo();
			$put( "the_custom_logo:$part", ob_get_clean() );
		}
		// The other tags a classic theme's templates call, after the
		// above, so their answers stay as they were.
		$print = function ( $name, $callback ) use ( $put ) {
			ob_start();
			$callback();
			$put( $name, ob_get_clean() );
		};
		$shows = array( 'name', 'description', 'charset', 'url', 'wpurl', 'html_type', 'language', 'rss2_url', 'atom_url', 'comments_rss2_url', 'pingback_url', 'nope' );
		foreach ( $shows as $show ) {
			$put( "get_bloginfo:$show", get_bloginfo( $show ) );
			$put( "get_bloginfo:$show:display", get_bloginfo( $show, 'display' ) );
		}
		$print( 'bloginfo:charset', fn() => bloginfo( 'charset' ) );
		$print( 'bloginfo:name', fn() => bloginfo( 'name' ) );
		$put( 'home_url', home_url() );
		$put( 'home_url:/', home_url( '/' ) );
		$samples = array( '#content', 'http://127.0.0.1:8081/?p=1&a=b', 'example.test/a b', 'javascript:alert(1)', "a\"b<c>&amp;'d", '<p onclick="x">Hi <script>x</script><a href="https://w.test/">w</a></p>' );
		foreach ( $samples as $at => $sample ) {
			$put( "esc_url:$at", esc_url( $sample ) );
			$put( "esc_attr:$at", esc_attr( $sample ) );
			$put( "esc_html:$at", esc_html( $sample ) );
			$put( "wp_kses_post:$at", wp_kses_post( $sample ) );
		}
		$print( 'the_archive_title', fn() => the_archive_title( '<h1 class="entry-title">', '</h1>' ) );
		$print( 'the_archive_description', fn() => the_archive_description( '<p class="archive-description">', '</p>' ) );
		$put( 'get_search_query', get_search_query() );
		$put( 'get_search_query:raw', get_search_query( false ) );
		global $wp_query;
		$put( 'max_num_pages', $wp_query->max_num_pages );
		$print( 'previous_posts_link', fn() => previous_posts_link( '<span class="meta-nav">&larr;</span> Previous' ) );
		$print( 'next_posts_link', fn() => next_posts_link( 'Next <span class="meta-nav">&rarr;</span>' ) );
		while ( have_posts() ) {
			the_post();
			$at = 'post:' . get_the_ID() . ':';
			$print( $at . 'the_title', fn() => the_title( '<h1 class="entry-title">', '</h1>' ) );
			$put( $at . 'get_the_title', get_the_title() );
			$put( $at . 'get_permalink', get_permalink() );
			$print( $at . 'the_permalink', fn() => the_permalink() );
			$print( $at . 'post_class', fn() => post_class( 'site-main' ) );
			$put( $at . 'get_post_type', get_post_type() );
			$put( $at . 'post_type_supports:comments', $bool( post_type_supports( get_post_type(), 'comments' ) ) );
			$put( $at . 'has_post_thumbnail', $bool( has_post_thumbnail() ) );
			$put( $at . 'get_the_post_thumbnail', get_the_post_thumbnail( null, 'large' ) );
			$print( $at . 'the_excerpt', fn() => the_excerpt() );
			$print( $at . 'the_content', fn() => the_content() );
			$print( $at . 'wp_link_pages', fn() => wp_link_pages() );
			$put( $at . 'has_tag', $bool( has_tag() ) );
			$print( $at . 'the_tags', fn() => the_tags( '<span class="tag-links">Tagged ', ', ', '</span>' ) );
			$put( $at . 'comments_open', $bool( comments_open() ) );
			$print( $at . 'comments_template', fn() => comments_template() );
			$put( $at . 'have_comments', $bool( have_comments() ) );
			$put( $at . 'get_comments_number', get_comments_number() );
			$print( $at . 'the_comments_navigation', fn() => the_comments_navigation() );
			$print( $at . 'wp_list_comments', fn() => wp_list_comments( array( 'style' => 'ol', 'short_ping' => true, 'avatar_size' => 42 ) ) );
			$print( $at . 'comment_form', fn() => comment_form( array( 'title_reply_before' => '<h2 id="reply-title" class="comment-reply-title">', 'title_reply_after' => '</h2>' ) ) );
		}
		// The tags of the theme interface added after the above, with the
		// arguments Twenty Twenty-One's templates give them.
		while ( have_posts() ) {
			the_post();
			$at = 'post:' . get_the_ID() . ':';
			$put( $at . 'get_the_date', get_the_date() );
			$put( $at . 'get_the_date:w3c', get_the_date( 'Y-m-d\TH:i:sP' ) );
			$put( $at . 'get_the_date:empty', get_the_date( '' ) );
			$put( $at . 'get_the_date:false', get_the_date( false ) );
			$put( $at . 'get_the_date:null', get_the_date( null ) );
			$put( $at . 'get_the_author', get_the_author() );
			foreach ( array( 'description', 'ID', 'display_name', 'nicename', 'login', 'first_name', 'last_name', 'url' ) as $field ) {
				$put( $at . "get_the_author_meta:$field", get_the_author_meta( $field ) );
			}
			$put( $at . 'get_author_posts_url', get_author_posts_url( get_the_author_meta( 'ID' ) ) );
			$print( $at . 'edit_post_link', fn() => edit_post_link( 'Edit <span class="screen-reader-text">' . get_the_title() . '</span>', '<span class="edit-link">', '</span>' ) );
			$put( $at . 'has_category', $bool( has_category() ) );
			$put( $at . 'get_the_category_list', get_the_category_list( wp_get_list_item_separator() ) );
			$put( $at . 'get_the_category_list:list', get_the_category_list() );
			$put( $at . 'get_the_tag_list',get_the_tag_list( '', wp_get_list_item_separator() ) );
			$print( $at . 'the_post_thumbnail', fn() => the_post_thumbnail( 'post-thumbnail' ) );
			$print( $at . 'the_post_thumbnail:unloaded', fn() => the_post_thumbnail( 'post-thumbnail', array( 'loading' => false ) ) );
			$put( $at . 'pings_open', $bool( pings_open() ) );
			$print( $at . 'the_post_navigation', fn() => the_post_navigation( array( 'next_text' => '<p class="meta-nav">Next post</p><p class="post-title">%title</p>', 'prev_text' => '<p class="meta-nav">Previous post</p><p class="post-title">%title</p>' ) ) );
			$print( $at . 'the_post_navigation:same', fn() => the_post_navigation( array( 'in_same_term' => true, 'screen_reader_text' => 'Around' ) ) );
		}
		// The tags that take a post, over the loop's post and over others
		// by ID (a published post, an attachment, one that is not there).
		$export = fn( $value ) => var_export( $value, true );
		while ( have_posts() ) {
			the_post();
			$at = 'post:' . get_the_ID() . ':';
			$print( $at . 'the_ID', fn() => the_ID() );
			$put( $at . 'get_the_title:1', get_the_title( 1 ) );
			$put( $at . 'get_the_title:gone', get_the_title( 99999 ) );
			$put( $at . 'get_permalink:1', get_permalink( 1 ) );
			$put( $at . 'get_the_permalink', get_the_permalink() );
			$put( $at . 'get_permalink:gone', $export( get_permalink( 99999 ) ) );
			$put( $at . 'get_the_time', get_the_time() );
			$put( $at . 'get_the_time:U', get_the_time( 'U' ) );
			$put( $at . 'get_the_modified_time:G', get_the_modified_time( 'G', 1 ) );
			$put( $at . 'get_the_time:g', get_the_time( 'g:i a' ) );
			$put( $at . 'get_the_time:1', get_the_time( 'Y', 1 ) );
			$print( $at . 'the_time', fn() => the_time( 'H:i' ) );
			$put( $at . 'get_the_modified_date', get_the_modified_date() );
			$put( $at . 'get_the_modified_date:1', get_the_modified_date( 'Y-m-d', 1 ) );
			$put( $at . 'get_the_modified_time', get_the_modified_time() );
			$print( $at . 'the_modified_date', fn() => the_modified_date( 'j M', '<b>', '</b>' ) );
			$print( $at . 'the_modified_time', fn() => the_modified_time( 'H:i' ) );
			$put( $at . 'get_the_date:1', get_the_date( 'F j, Y', 1 ) );
			$put( $at . 'get_the_date:gone', $export( get_the_date( 'Y', 99999 ) ) );
			$put( $at . 'has_post_thumbnail:1', $bool( has_post_thumbnail( 1 ) ) );
			$put( $at . 'has_post_thumbnail:2', $bool( has_post_thumbnail( 2 ) ) );
			$put( $at . 'get_post_thumbnail_id:1', get_post_thumbnail_id( 1 ) );
			$put( $at . 'get_the_post_thumbnail:1', get_the_post_thumbnail( 1, 'large' ) );
			$put( $at . 'get_the_post_thumbnail:attr', get_the_post_thumbnail( 1, 'thumbnail', array( 'class' => 'a b' ) ) );
			$put( $at . 'get_the_post_thumbnail_url:1', $export( get_the_post_thumbnail_url( 1, 'large' ) ) );
			$put( $at . 'get_the_post_thumbnail_url', $export( get_the_post_thumbnail_url( null, 'medium' ) ) );
			$put( $at . 'get_the_post_thumbnail_caption:1', get_the_post_thumbnail_caption( 1 ) );
			$put( $at . 'get_post_class', implode( ' ', get_post_class() ) );
			$put( $at . 'get_post_class:given', implode( ' ', get_post_class( 'x  y', 1 ) ) );
			$put( $at . 'get_post_class:gone', implode( ' ', get_post_class( array( 'x"', 'y' ), 99999 ) ) );
			$put( $at . 'pings_open:1', $bool( pings_open( 1 ) ) );
			$put( $at . 'has_excerpt', $bool( has_excerpt() ) );
			$put( $at . 'has_excerpt:1', $bool( has_excerpt( 1 ) ) );
			$put( $at . 'is_sticky', $bool( is_sticky() ) );
			$put( $at . 'is_sticky:1', $bool( is_sticky( 1 ) ) );
			$put( $at . 'get_post_mime_type', $export( get_post_mime_type() ) );
			$put( $at . 'get_post_mime_type:961', $export( get_post_mime_type( 961 ) ) );
			$put( $at . 'get_post_format', $export( get_post_format() ) );
			$put( $at . 'get_page_template_slug', $export( get_page_template_slug() ) );
			$put( $at . 'get_page_template_slug:2', $export( get_page_template_slug( 2 ) ) );
			$print( $at . 'previous_post_link', fn() => previous_post_link() );
			$print( $at . 'next_post_link', fn() => next_post_link() );
			$print( $at . 'previous_post_link:args', fn() => previous_post_link( '<span>%link</span>', '%title (%date)', true ) );
			$print( $at . 'next_post_link:args', fn() => next_post_link( '%link', 'Next: %title', true, '', 'post_tag' ) );
			$put( $at . 'get_previous_post_link', get_previous_post_link() );
			$put( $at . 'get_next_post_link', get_next_post_link() );
			// The posts next to this one, as the host hands one to a theme:
			// the fields below, the password never, the content and the
			// excerpt where the post asks the visitor for its password.
			$shape = function ( $found ) {
				if ( ! $found instanceof WP_Post ) {
					return var_export( $found, true );
				}
				$asks   = post_password_required( $found );
				$lines  = array();
				$fields = array( 'ID', 'post_author', 'post_date', 'post_date_gmt', 'post_title', 'post_status', 'comment_status', 'ping_status', 'post_name', 'post_modified', 'post_modified_gmt', 'post_parent', 'guid', 'menu_order', 'post_type', 'post_mime_type', 'comment_count', 'filter' );
				foreach ( $fields as $field ) {
					$lines[] = $field . '=' . var_export( $found->$field, true );
				}
				$lines[] = 'post_password=' . var_export( '', true );
				$lines[] = 'post_content=' . var_export( $asks ? '' : $found->post_content, true );
				$lines[] = 'post_excerpt=' . var_export( $asks ? '' : $found->post_excerpt, true );
				$lines[] = 'password_required=' . var_export( $asks, true );
				return implode( "\n", $lines );
			};
			$put( $at . 'get_adjacent_post', $shape( get_adjacent_post() ) );
			$put( $at . 'get_adjacent_post:next', $shape( get_adjacent_post( false, '', false ) ) );
			$put( $at . 'get_adjacent_post:same', $shape( get_adjacent_post( true ) ) );
			$put( $at . 'get_adjacent_post:tag', $shape( get_adjacent_post( true, '', false, 'post_tag' ) ) );
			$put( $at . 'get_adjacent_post:out', $shape( get_adjacent_post( false, '1', false ) ) );
			$put( $at . 'get_adjacent_post:tagout', $shape( get_adjacent_post( false, array( 963 ), true ) ) );
			$put( $at . 'get_adjacent_post:two', $shape( get_adjacent_post( false, '963,1', false ) ) );
			$put( $at . 'get_adjacent_post:and', $shape( get_adjacent_post( false, '1 and 963', true ) ) );
			$put( $at . 'get_adjacent_post:sameout', $shape( get_adjacent_post( true, '1', true ) ) );
			$put( $at . 'get_adjacent_post:nope', $shape( get_adjacent_post( false, '', true, 'nope' ) ) );
			$put( $at . 'get_previous_post', $shape( get_previous_post() ) );
			$put( $at . 'get_previous_post:same', $shape( get_previous_post( true ) ) );
			$put( $at . 'get_next_post:out', $shape( get_next_post( false, '963' ) ) );
			$put( $at . 'get_next_post:tag', $shape( get_next_post( true, array( 1 ), 'post_tag' ) ) );
			$print( $at . 'previous_post_link:out', fn() => previous_post_link( '%link', '%title', false, '963' ) );
			$print( $at . 'next_post_link:out', fn() => next_post_link( '%link', '%title', false, array( 1 ) ) );
			$print( $at . 'next_post_link:nope', fn() => next_post_link( '%link', '%title', false, '', 'nope' ) );
			$print( $at . 'the_post_navigation:out', fn() => the_post_navigation( array( 'excluded_terms' => '963' ) ) );
			$print( $at . 'the_post_navigation:sameout', fn() => the_post_navigation( array( 'in_same_term' => true, 'excluded_terms' => array( 1 ) ) ) );
			// Values as `show()` writes them: strings quoted, a term as its
			// fields, an array by its keys.
			$show = function ( $value ) use ( &$show ) {
				if ( $value instanceof WP_Term ) {
					$fields = array( (int) $value->term_id, $value->name, $value->slug, $value->taxonomy, $value->description, (int) $value->parent, (int) $value->count );
					if ( isset( $value->cat_ID ) ) {
						array_push( $fields, (int) $value->cat_ID, (int) $value->category_count, $value->category_description, $value->cat_name, $value->category_nicename, (int) $value->category_parent );
					}
					return 'term(' . implode( '|', $fields ) . ')';
				}
				if ( is_array( $value ) ) {
					$parts = array();
					foreach ( $value as $key => $item ) {
						$parts[] = var_export( $key, true ) . '=>' . $show( $item );
					}
					return '[' . implode( ',', $parts ) . ']';
				}
				return var_export( $value, true );
			};
			$id = get_the_ID();
			$put( $at . 'get_the_category', $show( get_the_category() ) );
			$put( $at . 'get_the_category:1', $show( get_the_category( 1 ) ) );
			$put( $at . 'get_the_category:gone', $show( get_the_category( 99999 ) ) );
			$put( $at . 'get_the_category:private', $show( get_the_category( 966 ) ) );
			$put( $at . 'wp_get_post_terms', $show( wp_get_post_terms( $id ) ) );
			$put( $at . 'wp_get_post_terms:1', $show( wp_get_post_terms( 1, 'post_tag' ) ) );
			$put( $at . 'wp_get_post_terms:category', $show( wp_get_post_terms( $id, 'category' ) ) );
			$put( $at . 'wp_get_post_terms:format', $show( wp_get_post_terms( $id, 'post_format' ) ) );
			$put( $at . 'wp_get_post_terms:zero', $show( wp_get_post_terms( 0, 'category' ) ) );
			foreach ( array( 'all', 'ids', 'names', 'slugs', 'id=>name', 'id=>slug', 'count' ) as $fields ) {
				$put( $at . 'wp_get_post_terms:' . $fields, $show( wp_get_post_terms( 1, 'post_tag', array( 'fields' => $fields ) ) ) );
				$put( $at . 'wp_get_post_categories:' . $fields, $show( wp_get_post_categories( $id, array( 'fields' => $fields ) ) ) );
			}
			$put( $at . 'wp_get_post_terms:order', $show( wp_get_post_terms( $id, 'category', array( 'orderby' => 'term_id', 'order' => 'DESC' ) ) ) );
			$put( $at . 'wp_get_post_terms:slug', $show( wp_get_post_terms( 1, 'post_tag', array( 'orderby' => 'slug', 'order' => 'asc' ) ) ) );
			$put( $at . 'wp_get_post_categories', $show( wp_get_post_categories() ) );
			$put( $at . 'wp_get_post_categories:1', $show( wp_get_post_categories( 1 ) ) );
			$put( $at . 'wp_get_object_terms', $show( wp_get_object_terms( $id, 'post_tag' ) ) );
			$put( $at . 'wp_get_object_terms:two', $show( wp_get_object_terms( array( $id, 1 ), 'category', array( 'fields' => 'ids' ) ) ) );
			$put( $at . 'wp_get_object_terms:string', $show( wp_get_object_terms( (string) $id, array( 'category' ), array( 'fields' => 'names' ) ) ) );
			$put( $at . 'wp_get_object_terms:private', $show( wp_get_object_terms( array( 966, 1 ), 'post_tag', array( 'fields' => 'ids' ) ) ) );
			$put( $at . 'wp_get_object_terms:none', $show( wp_get_object_terms( array(), 'post_tag' ) ) );
			$put( $at . 'get_the_content', get_the_content() );
			$put( $at . 'get_the_content:text', get_the_content( 'Read <b>more</b>' ) );
			$put( $at . 'get_the_content:empty', get_the_content( '' ) );
			$put( $at . 'get_the_content:strip', get_the_content( null, true ) );
			$put( $at . 'get_the_content:post', get_the_content( null, false, 1 ) );
			$put( $at . 'get_the_content:gone', get_the_content( null, false, 99999 ) );
			$put( $at . 'get_the_content:private', get_the_content( null, false, 966 ) );
			$put( $at . 'get_post_field:post_author', get_post_field( 'post_author' ) );
			$put( $at . 'get_post_field:post_author:1', get_post_field( 'post_author', 1 ) );
			$put( $at . 'get_post_field:post_excerpt', get_post_field( 'post_excerpt' ) );
			$put( $at . 'get_post_field:post_excerpt:protected', get_post_field( 'post_excerpt', 965 ) );
			$put( $at . 'get_post_field:post_excerpt:raw', get_post_field( 'post_excerpt', 1, 'raw' ) );
			$put( $at . 'get_post_field:post_excerpt:gone', get_post_field( 'post_excerpt', 99999 ) );
			$put( $at . 'wp_link_pages:get', wp_link_pages( array( 'echo' => 0 ) ) );
			$put( $at . 'wp_link_pages:args', wp_link_pages( array( 'echo' => 0, 'before' => '<nav>', 'after' => '</nav>', 'link_before' => '<i>', 'link_after' => '</i>', 'aria_current' => 'step', 'separator' => ' | ', 'pagelink' => 'Page %' ) ) );
			$put( $at . 'wp_link_pages:next', wp_link_pages( array( 'echo' => 0, 'next_or_number' => 'next', 'nextpagelink' => 'On', 'previouspagelink' => 'Back' ) ) );
			$put( $at . 'wp_link_pages:query', wp_link_pages( 'echo=0&before=<b>&after=</b>' ) );
			$print( $at . 'wp_link_pages:quiet', fn() => wp_link_pages( array( 'echo' => 0 ) ) );
			$print( $at . 'wp_link_pages:echo', fn() => wp_link_pages( array( 'before' => '<nav>', 'after' => '</nav>' ) ) );
			$put( $at . 'get_trackback_url', get_trackback_url() );
			$put( $at . 'wp_attachment_is_image', $bool( wp_attachment_is_image() ) );
			$put( $at . 'wp_attachment_is_image:1', $bool( wp_attachment_is_image( 1 ) ) );
			$put( $at . 'get_previous_image_link', get_previous_image_link() );
			$put( $at . 'get_next_image_link', get_next_image_link() );
			$put( $at . 'get_previous_image_link:medium', get_previous_image_link( 'medium' ) );
			$put( $at . 'get_next_image_link:none', get_next_image_link( 'none' ) );
			$print( $at . 'previous_image_link', fn() => previous_image_link() );
			$print( $at . 'next_image_link', fn() => next_image_link( 'thumbnail' ) );
			$put( $at . 'get_post_gallery', $show( get_post_gallery() ) );
			$put( $at . 'get_post_gallery:1', $show( get_post_gallery( 1 ) ) );
			$put( $at . 'get_post_gallery:gone', $show( get_post_gallery( 99999 ) ) );
			$put( $at . 'get_the_post_thumbnail_url', $show( get_the_post_thumbnail_url() ) );
		}
		$locations = array_keys( get_registered_nav_menus() );
		foreach ( array_merge( $locations, array( 'nope' ) ) as $location ) {
			$put( "has_nav_menu:$location", $bool( has_nav_menu( $location ) ) );
		}
		foreach ( $locations as $location ) {
			$print( "wp_nav_menu:print:$location", fn() => wp_nav_menu( array( 'theme_location' => $location, 'fallback_cb' => false ) ) );
		}
		$print( 'wp_nav_menu:print:primary-menu', fn() => wp_nav_menu( array( 'theme_location' => 'primary', 'menu_class' => 'menu-wrapper', 'container_class' => 'primary-menu-container', 'items_wrap' => '<ul id="primary-menu-list" class="%2$s">%3$s</ul>', 'fallback_cb' => false ) ) );
		$print( 'wp_nav_menu:print:footer-menu', fn() => wp_nav_menu( array( 'theme_location' => 'footer', 'items_wrap' => '%3$s', 'container' => false, 'depth' => 1, 'link_before' => '<span>', 'link_after' => '</span>', 'fallback_cb' => false ) ) );
		global $wp_registered_sidebars;
		$sidebars = array_unique( array_merge( array_keys( $wp_registered_sidebars ), array( 'sidebar-1', 'sidebar-2', 'nope' ) ) );
		foreach ( $sidebars as $index ) {
			$put( "is_active_sidebar:$index", $bool( is_active_sidebar( $index ) ) );
		}
		$put( 'is_active_sidebar:1', $bool( is_active_sidebar( 1 ) ) );
		foreach ( $sidebars as $index ) {
			$print( "dynamic_sidebar:$index", fn() => dynamic_sidebar( $index ) );
		}
		$put( 'get_template_directory_uri', get_template_directory_uri() );
		$put( 'wp_unique_id:search-form-', wp_unique_id( 'search-form-' ) );
		$put( 'wp_unique_id', wp_unique_id() );
		$print( 'the_posts_pagination', fn() => the_posts_pagination() );
		$print( 'the_posts_pagination:tt1', fn() => the_posts_pagination( array( 'before_page_number' => 'Page ', 'mid_size' => 0, 'prev_text' => '<span class="nav-prev-text">Newer <span class="nav-short">posts</span></span>', 'next_text' => '<span class="nav-next-text">Older <span class="nav-short">posts</span></span>' ) ) );
		$print( 'the_posts_pagination:all', fn() => the_posts_pagination( array( 'show_all' => true, 'prev_next' => false, 'add_fragment' => '#x', 'aria_current' => 'step', 'screen_reader_text' => 'Pages', 'type' => 'array', 'after_page_number' => '.' ) ) );
		$print( 'the_posts_pagination:ends', fn() => the_posts_pagination( array( 'end_size' => 0, 'mid_size' => -1 ) ) );
		// The search form, inline scripts, the comment form with Twenty
		// Twenty-One's arguments, and the edit links as two users.
		$put( 'get_search_form', get_search_form( array( 'echo' => false ) ) );
		$put( 'get_search_form:label', get_search_form( array( 'echo' => false, 'aria_label' => 'Site "search"' ) ) );
		$xhtml = fn() => 'xhtml';
		add_filter( 'search_form_format', $xhtml );
		$print( 'get_search_form:xhtml', fn() => get_search_form( array( 'aria_label' => 'Old' ) ) );
		remove_filter( 'search_form_format', $xhtml );
		$print( 'wp_print_inline_script_tag', fn() => wp_print_inline_script_tag( "\n  document.body.className += ' js'; // </script> <Script>\n " ) );
		$print( 'wp_print_inline_script_tag:attributes', fn() => wp_print_inline_script_tag( 'a < b && c', array( 'id' => 'x-js', 'async' => true, 'ID' => 'y', 'defer' => false, 'data-q' => '"q" & <q>' ) ) );
		while ( have_posts() ) {
			the_post();
			$at = 'post:' . get_the_ID() . ':';
			$print( $at . 'comment_form:tt1', fn() => comment_form( array( 'title_reply' => 'Leave a comment', 'title_reply_before' => '<h2 id="reply-title" class="comment-reply-title">', 'title_reply_after' => '</h2>' ) ) );
		}
		// The tags of the archive, term, author, link and text helpers, the
		// last of which read no page.
		$put( 'is_customize_preview', $bool( is_customize_preview() ) );
		foreach ( array( '961', 'Header', 'header', 'footer', '962', 'nope', '', '1' ) as $menu ) {
			$put( "is_nav_menu:$menu", $bool( is_nav_menu( $menu ) ) );
		}
		$put( 'found_posts', $wp_query->found_posts );
		$put( 'single_post_title', serialize( single_post_title( 'Title: ', false ) ) );
		$print( 'single_post_title:print', fn() => single_post_title( '> ' ) );
		$put( 'single_term_title', serialize( single_term_title( 'Term: ', false ) ) );
		$print( 'single_term_title:print', fn() => single_term_title() );
		$put( 'term_description', term_description() );
		foreach ( array( 1, 2, 3, 999, 0, -1, '1', 'abc' ) as $term ) {
			$put( "term_description:$term", serialize( term_description( $term ) ) );
		}
		$put( 'get_year_link', get_year_link( 2026 ) );
		$put( 'get_month_link', get_month_link( 2026, 3 ) );
		$put( 'get_day_link', get_day_link( 2026, 11, 2 ) );
		foreach ( array( 1, 2, 5 ) as $page ) {
			$put( "get_pagenum_link:$page", get_pagenum_link( $page ) );
		}
		foreach ( array( 1, 2, 5, 0, -3 ) as $page ) {
			$put( "get_pagenum_link:$page:raw", get_pagenum_link( $page, false ) );
		}
		$put( 'get_pagenum_link:0', get_pagenum_link( 0 ) );
		$put( 'get_previous_posts_link', serialize( get_previous_posts_link() ) );
		$put( 'get_previous_posts_link:label', serialize( get_previous_posts_link( 'Back & forth' ) ) );
		$put( 'get_next_posts_link', serialize( get_next_posts_link() ) );
		$put( 'get_next_posts_link:max', serialize( get_next_posts_link( 'More <b>posts</b>', 2 ) ) );
		$put( 'paginate_links', serialize( paginate_links() ) );
		$put( 'paginate_links:list', serialize( paginate_links( array( 'type' => 'list', 'prev_text' => 'Back', 'next_text' => 'On' ) ) ) );
		$put( 'paginate_links:array', serialize( paginate_links( array( 'type' => 'array', 'show_all' => true, 'before_page_number' => '#' ) ) ) );
		$put( 'paginate_links:ends', serialize( paginate_links( array( 'end_size' => 0, 'mid_size' => 0, 'prev_next' => false, 'add_fragment' => '#top' ) ) ) );
		$put( 'paginate_links:odd', serialize( paginate_links( array( 'type' => 'nope', 'mid_size' => -3 ) ) ) );
		$print( 'the_privacy_policy_link', fn() => the_privacy_policy_link( '<p>', '</p>' ) );
		$put( 'get_the_privacy_policy_link', get_the_privacy_policy_link() );
		while ( have_posts() ) {
			the_post();
			$at = 'post:' . get_the_ID() . ':';
			$print( $at . 'the_author_posts_link', fn() => the_author_posts_link() );
			$put( $at . 'get_the_author_posts_link', get_the_author_posts_link() );
			$print( $at . 'comments_number', fn() => comments_number() );
			$print( $at . 'comments_number:words', fn() => comments_number( 'none', 'one', '% many' ) );
			$put( $at . 'get_comment_pages_count', get_comment_pages_count() );
			$put( $at . 'get_previous_comments_link', serialize( get_previous_comments_link() ) );
			$put( $at . 'get_previous_comments_link:label', serialize( get_previous_comments_link( 'Back & forth' ) ) );
			$put( $at . 'get_next_comments_link', serialize( get_next_comments_link() ) );
			$put( $at . 'get_next_comments_link:max', serialize( get_next_comments_link( 'More', 5 ) ) );
			$print( $at . 'previous_comments_link', fn() => previous_comments_link( '&larr; Before' ) );
			$print( $at . 'next_comments_link', fn() => next_comments_link( 'After &rarr;', 9 ) );
			$print( $at . 'paginate_comments_links', fn() => paginate_comments_links() );
			$put( $at . 'paginate_comments_links:array', serialize( paginate_comments_links( array( 'type' => 'array', 'echo' => false ) ) ) );
			$put( $at . 'paginate_comments_links:list', serialize( paginate_comments_links( array( 'type' => 'list', 'echo' => false, 'prev_text' => '<', 'next_text' => '>', 'add_fragment' => '' ) ) ) );
			$put( $at . 'paginate_comments_links:own', serialize( paginate_comments_links( array( 'echo' => false, 'total' => 4, 'current' => 2, 'base' => '/c/%#%/', 'format' => '' ) ) ) );
			$print( $at . 'the_comments_pagination', fn() => the_comments_pagination() );
			$print( $at . 'the_comments_pagination:args', fn() => the_comments_pagination( array( 'prev_text' => 'Old', 'next_text' => 'New', 'screen_reader_text' => 'Pages', 'type' => 'array' ) ) );
			$print( $at . 'the_comments_navigation:args', fn() => the_comments_navigation( array( 'prev_text' => 'Back', 'next_text' => 'Forward', 'screen_reader_text' => 'Discussion', 'class' => 'discuss' ) ) );
			$print( $at . 'comments_popup_link', fn() => comments_popup_link() );
			$print( $at . 'comments_popup_link:args', fn() => comments_popup_link( 'none', 'one', '% many', 'css-class', 'off' ) );
			$print( $at . 'comments_popup_link:class', fn() => comments_popup_link( false, false, false, 'a "b"' ) );
			$pages = array(
				'default'      => array(),
				'plain'        => array( 'title_li' => '' ),
				'depth1'       => array( 'title_li' => '', 'depth' => 1 ),
				'flat'         => array( 'title_li' => '', 'depth' => -1 ),
				'depth2'       => array( 'title_li' => '', 'depth' => 2 ),
				'dates'        => array( 'title_li' => '', 'show_date' => 'modified', 'date_format' => 'Y-m-d' ),
				'created'      => array( 'title_li' => 'Made', 'show_date' => 'created', 'date_format' => 'j F' ),
				'exclude'      => array( 'title_li' => '', 'exclude' => '970, 974 x' ),
				'sorted'       => array( 'title_li' => '', 'sort_column' => 'post_title' ),
				'spans'        => array( 'title_li' => '', 'link_before' => '<span>', 'link_after' => '</span>' ),
				'discard'      => array( 'title_li' => '', 'item_spacing' => 'discard' ),
				'badspacing'   => array( 'title_li' => '', 'item_spacing' => 'nope' ),
			);
			foreach ( $pages as $name => $page_args ) {
				$page_args['echo'] = false;
				$put( $at . "wp_list_pages:$name", serialize( wp_list_pages( $page_args ) ) );
			}
			$put( $at . 'wp_list_pages:string', serialize( wp_list_pages( 'title_li=&depth=1&echo=0' ) ) );
			$print( $at . 'wp_list_pages:print', fn() => wp_list_pages( array( 'title_li' => '' ) ) );
			$print( $at . 'wp_list_pages:print-default', fn() => wp_list_pages() );
			$menus = array(
				'default'  => array(),
				'home'     => array( 'show_home' => true ),
				'words'    => array( 'show_home' => 'Start', 'link_before' => '<i>', 'link_after' => '</i>' ),
				'classes'  => array( 'menu_class' => 'a "b"', 'menu_id' => 'main', 'container' => 'nav' ),
				'ul'       => array( 'container' => 'ul', 'before' => '', 'after' => '' ),
				'spacing'  => array( 'item_spacing' => 'preserve', 'depth' => 1 ),
				'nocontain' => array( 'container' => '' ),
				'sorted'   => array( 'sort_column' => 'post_title', 'exclude' => '2' ),
			);
			foreach ( $menus as $name => $menu_args ) {
				$menu_args['echo'] = false;
				$put( $at . "wp_page_menu:$name", serialize( wp_page_menu( $menu_args ) ) );
			}
			$print( $at . 'wp_page_menu:print', fn() => wp_page_menu() );
			$print( $at . 'wp_nav_menu:fallback', fn() => wp_nav_menu( array( 'theme_location' => 'nowhere' ) ) );
			$print( $at . 'wp_nav_menu:fallback-args', fn() => wp_nav_menu( array( 'theme_location' => 'nowhere', 'container_class' => 'c', 'menu_class' => 'm', 'menu_id' => 'i', 'link_before' => '<b>', 'depth' => 1 ) ) );
			$print( $at . 'wp_nav_menu:fallback-ul', fn() => wp_nav_menu( array( 'theme_location' => 'nowhere', 'container' => 'ul' ) ) );
			$archives = array(
				'default'  => array(),
				'yearly'   => array( 'type' => 'yearly' ),
				'daily'    => array( 'type' => 'daily' ),
				'weekly'   => array( 'type' => 'weekly' ),
				'post'     => array( 'type' => 'postbypost' ),
				'alpha'    => array( 'type' => 'alpha' ),
				'count'    => array( 'show_post_count' => true ),
				'limit'    => array( 'limit' => 2, 'type' => 'daily' ),
				'asc'      => array( 'order' => 'asc', 'type' => 'yearly' ),
				'option'   => array( 'format' => 'option', 'before' => '[', 'after' => ']', 'show_post_count' => 1 ),
				'link'     => array( 'format' => 'link', 'type' => 'yearly' ),
				'custom'   => array( 'format' => 'p', 'before' => '<p>', 'after' => '</p>' ),
				'html'     => array( 'before' => '<b>', 'after' => '</b>', 'show_post_count' => 1 ),
				'empty'    => array( 'type' => '' ),
				'unknown'  => array( 'type' => 'nope' ),
				'zero'     => array( 'limit' => 'abc' ),
				'selected' => array( 'year' => 2026, 'monthnum' => 9, 'type' => 'monthly' ),
				'postlimit' => array( 'type' => 'alpha', 'limit' => 1, 'show_post_count' => 1 ),
			);
			foreach ( $archives as $name => $archive_args ) {
				$archive_args['echo'] = false;
				$put( $at . "wp_get_archives:$name", serialize( wp_get_archives( $archive_args ) ) );
			}
			$put( $at . 'wp_get_archives:string', serialize( wp_get_archives( 'type=yearly&limit=1&echo=0' ) ) );
			$print( $at . 'wp_get_archives:print', fn() => wp_get_archives( array( 'type' => 'yearly' ) ) );
			$print( $at . 'wp_get_archives:print-default', fn() => wp_get_archives() );
			$cats = array(
				'default'  => array(),
				'all'      => array( 'hide_empty' => 0 ),
				'count'    => array( 'orderby' => 'count', 'order' => 'DESC', 'hide_empty' => 0 ),
				'top'      => array( 'parent' => 0, 'hide_empty' => 0 ),
				'number'   => array( 'number' => 1, 'hide_empty' => 0 ),
				'exclude'  => array( 'exclude' => 1, 'hide_empty' => 0 ),
				'ids'      => array( 'fields' => 'ids', 'hide_empty' => 0 ),
				'names'    => array( 'fields' => 'names', 'hide_empty' => 0 ),
				'tags'     => array( 'taxonomy' => 'post_tag', 'hide_empty' => 0 ),
				'search'   => array( 'search' => 'Unc', 'hide_empty' => 0 ),
			);
			// The host does not read a term's group or taxonomy ID.
			$plain = function ( $terms ) {
				foreach ( $terms as $term ) {
					if ( is_object( $term ) ) {
						unset( $term->term_group, $term->term_taxonomy_id );
					}
				}
				return $terms;
			};
			foreach ( $cats as $name => $cat_args ) {
				$put( $at . "get_categories:$name", serialize( $plain( get_categories( $cat_args ) ) ) );
			}
			$put( $at . 'get_categories:string', serialize( $plain( get_categories( 'hide_empty=0&orderby=name&order=DESC' ) ) ) );
			$put( $at . 'get_categories:none', serialize( $plain( get_categories() ) ) );
			$put( $at . 'wp_login_url', wp_login_url() );
			$put( $at . 'wp_login_url:redirect', wp_login_url( 'http://example.org/a b?x=1&y=2' ) );
			$put( $at . 'wp_login_url:zero', wp_login_url( '0' ) );
			$put( $at . 'wp_login_url:reauth', wp_login_url( '/x/', true ) );
			$put( $at . 'wp_registration_url', wp_registration_url() );
			$print( $at . 'wp_loginout', fn() => wp_loginout() );
			$print( $at . 'wp_loginout:redirect', fn() => wp_loginout( '/back/?a=1&b=2' ) );
			$put( $at . 'wp_loginout:return', wp_loginout( '', false ) );
			$print( $at . 'wp_register', fn() => wp_register() );
			$put( $at . 'wp_register:return', wp_register( '<p>', '</p>', false ) );
			$put( $at . 'is_user_logged_in', $bool( is_user_logged_in() ) );
			$uid = get_the_author_meta( 'ID' );
			$avatars = array(
				'id'      => array( $uid ),
				'size'    => array( $uid, 48 ),
				'zero'    => array( $uid, 0 ),
				'neg'     => array( $uid, -20 ),
				'alt'     => array( $uid, 48, '', 'Alt <b>"x"</b>' ),
				'args'    => array( $uid, 32, '', '', array( 'class' => 'me you', 'extra_attr' => "data-x='1'" ) ),
				'over'    => array( $uid, 40, '', 'a', array( 'size' => 12, 'alt' => 'b', 'default' => 'identicon' ) ),
				'int'     => array( (int) $uid ),
				'missing' => array( 99999 ),
				'none'    => array( 0 ),
				'neg-id'  => array( -1 * (int) $uid ),
			);
			foreach ( $avatars as $name => $avatar_args ) {
				$got = get_avatar( ...$avatar_args );
				$put( $at . "get_avatar:$name", false === $got ? 'false' : $got );
			}
			$print( $at . 'comment_form:args', fn() => comment_form( array(
				'title_reply'          => 'Say <b>more</b>',
				'label_submit'         => 'Send',
				'class_submit'         => 'button big',
				'comment_notes_before' => '',
				'comment_notes_after'  => '<p class="after">After</p>',
				'id_form'              => 'discuss',
				'novalidate'           => true,
				'comment_field'        => '<p><textarea name="comment"></textarea></p>',
				'fields'               => array( 'author' => '<p>Name <input name="author" /></p>', 'email' => '<p>Mail <input name="email" /></p>' ),
				'must_log_in'          => '<p>Log in</p>',
				'logged_in_as'         => '<p>Hello</p>',
			) ) );
		}
		$texts = array( '', 'One two three four five six', "<p>Some <b>bold</b>\ttext,\nwith   spaces & more</p>", 'Ends here' );
		foreach ( $texts as $at => $text ) {
			$put( "wp_trim_words:$at", serialize( wp_trim_words( $text ) ) );
			$put( "wp_trim_words:$at:3", serialize( wp_trim_words( $text, 3 ) ) );
			$put( "wp_trim_words:$at:2:more", serialize( wp_trim_words( $text, 2, ' [...]' ) ) );
			$put( "wp_trim_words:$at:0", serialize( wp_trim_words( $text, 0 ) ) );
			$put( "wp_trim_words:$at:-1", serialize( wp_trim_words( $text, -1 ) ) );
		}
		$autop = array( "One\n\nTwo\nthree", '<div>Block</div>text', "<pre>a\n\nb</pre>\n\nc", '   ', "A<br />\n<br />B" );
		foreach ( $autop as $at => $text ) {
			$put( "wpautop:$at", wpautop( $text ) );
			$put( "wpautop:$at:nobr", wpautop( $text, false ) );
		}
		$emails = array( 'a@b.co', 'a@b', 'x.y+z@sub.example.com', 'a b@example.com', '@example.com', 'a@-b.com', '', 'ab@c.d' );
		foreach ( $emails as $at => $email ) {
			$put( "is_email:$at", serialize( is_email( $email ) ) );
		}
		foreach ( array( 0, 5, 1234, 1234567, -9876543, '12', true, 1234.5, 0.5, 2.5, 1.005, -1234.567, '1.5', 999.999, -0.001, 1.0E+20, '1e3', 7.0, 0.125 ) as $at => $number ) {
			$put( "number_format_i18n:$at", number_format_i18n( $number ) );
			$put( "number_format_i18n:$at:2", number_format_i18n( $number, 2 ) );
		}
		foreach ( array( '', 'post', 'data', 'strip', 'entities', 'user_description', 'pre_term_description', 'pre_user_description', 'nope', true, 0, array( 'b' => array(), 'a' => array( 'href' => true ) ) ) as $at => $context ) {
			$put( "wp_kses_allowed_html:$at", md5( serialize( wp_kses_allowed_html( $context ) ) ) );
		}
		$put( 'wp_kses_allowed_html:none', md5( serialize( wp_kses_allowed_html() ) ) );
		foreach ( array( 1, 750 ) as $user ) {
			wp_set_current_user( $user );
			while ( have_posts() ) {
				the_post();
				$at = "user:$user:post:" . get_the_ID() . ':';
				$put( $at . 'get_edit_post_link', (string) get_edit_post_link() );
				$print( $at . 'edit_post_link', fn() => edit_post_link( 'Edit <span class="screen-reader-text">' . get_the_title() . '</span>', '<span class="edit-link">', '</span>' ) );
				$print( $at . 'edit_post_link:default', fn() => edit_post_link() );
			}
		}
		wp_set_current_user( 0 );
		// The theme's mods and its custom logo's markup, after the loops.
		$put( 'get_theme_mods', serialize( get_theme_mods() ) );
		$mods = array(
			array( 'custom_logo', false ),
			array( 'background_color', 'D1E4DD' ),
			array( 'display_title_and_tagline', true ),
			array( 'nav_menu_locations', false ),
			array( 'oracle_null', 'kept' ),
			array( 'oracle_missing', false ),
			array( 'oracle_missing', '%s/a.png' ),
			array( 'oracle_missing', "%2\$s/b%" ),
			array( 'oracle_missing', "%1\$s|%2\$s%%" ),
			array( 'oracle_missing', "50%\n" ),
			array( 'oracle_missing', '50%' ),
		);
		foreach ( $mods as $at => list( $name, $default ) ) {
			$put( "get_theme_mod:$at", serialize( get_theme_mod( $name, $default ) ) );
		}
		$put( 'get_custom_logo', get_custom_logo() );
		// PHP keeps the answer in a transient, which the oracle starts without.
		delete_transient( 'is_multi_author' );
		$put( 'is_multi_author', $bool( is_multi_author() ) );
		// The custom header: first for a theme without one, then with the
		// support below, over theme mods answered by filter.
		$header_tags = function ( $case, $mods ) use ( $put, $print, $bool ) {
			foreach ( $mods as $name => $value ) {
				add_filter( "theme_mod_$name", fn() => $value );
			}
			$at = "header:$case:";
			$put( $at . 'get_header_image', serialize( get_header_image() ) );
			$put( $at . 'has_header_image', $bool( has_header_image() ) );
			$put( $at . 'get_header_textcolor', serialize( get_header_textcolor() ) );
			$put( $at . 'display_header_text', $bool( display_header_text() ) );
			$print( $at . 'header_image', fn() => header_image() );
			$print( $at . 'header_textcolor', fn() => header_textcolor() );
			$put( $at . 'get_custom_header', serialize( get_custom_header() ) );
			$print( $at . 'the_header_image_tag', fn() => the_header_image_tag() );
			$put( $at . 'has_custom_header', $bool( has_custom_header() ) );
			$put( $at . 'is_header_video_active', $bool( is_header_video_active() ) );
			$put( $at . 'has_header_video', $bool( has_header_video() ) );
			$put( $at . 'get_header_video_url', serialize( get_header_video_url() ) );
			$print( $at . 'the_header_video_url', fn() => the_header_video_url() );
			if ( ! ( is_header_video_active() && has_header_video() ) ) {
				$print( $at . 'the_custom_header_markup', fn() => the_custom_header_markup() );
			}
			foreach ( $mods as $name => $value ) {
				remove_all_filters( "theme_mod_$name" );
			}
		};
		$header_tags( 'none', array() );
		add_theme_support(
			'custom-header',
			array(
				'default-image'      => 'http://example.org/h.jpg',
				'width'              => 1000,
				'height'             => 250,
				'default-text-color' => '336699',
				'header-text'        => true,
				'video'              => true,
			)
		);
		add_theme_support( 'custom-header', array( '__jit' => true ) );
		$header_tags( 'default', array() );
		$header_tags( 'removed', array( 'header_image' => 'remove-header', 'header_textcolor' => 'blank' ) );
		$header_tags( 'custom', array(
			'header_image'      => 'https://cdn.example.org/a b.jpg?x=1&y=2',
			'header_textcolor'  => 'ff0000',
			'header_image_data' => array( 'url' => 'x', 'width' => '500', 'height' => '100.5', 'description' => 'd' ),
		) );
		$header_tags( 'random', array( 'header_image' => 'random-default-image' ) );
		$header_tags( 'scheme', array( 'header_image' => '//cdn.example.org/b.png' ) );
		$header_tags( 'bad', array( 'header_image' => 7 ) );
		$header_tags( 'empty', array( 'header_image' => '' ) );
		$header_tags( 'video', array( 'external_header_video' => 'https://example.org/v.mp4', 'header_image' => '' ) );
		$header_tags( 'videos', array( 'external_header_video' => 'http://example.org/v.webm', 'header_video' => 0 ) );
		echo implode( "\n", $out ), "\n";
		exit;
	},
	PHP_INT_MAX
);
