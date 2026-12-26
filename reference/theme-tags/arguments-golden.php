<?php
/**
 * What template tags answer for arguments the pages of golden.sh do not
 * give: page links under each kind of permalinks, a comments pagination of
 * each type, a list of categories by its arguments, the features of core's
 * post types, numbers of every kind, archive links in each format, the pages
 * a list leaves out, a page menu's markup, conditional tags, the classes of
 * registered types' posts, the attributes a gallery is handed, a stylesheet
 * without an address, the comment link of a post in each state, links to pages
 * of posts and of comments, and the header image as the theme and the site
 * choose it. A line is a kind, its input and the answer, both as JSON:
 *   docker exec -i hyscribe-default-install-php php /dev/stdin < reference/theme-tags/arguments-golden.php > crates/hyscribe-render/tests/golden/tag-arguments.tsv
 * Needs php.sh up over a fresh db.sh up; its inserts are rolled back.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */

require '/var/www/html/wp-load.php';

ini_set( 'display_errors', '0' );
global $wpdb, $wp_query, $wp_rewrite;

add_filter( 'pre_option_home', fn() => 'http://example.test' );
add_filter( 'pre_option_siteurl', fn() => 'http://example.test' );

function put( $kind, $input, $answer ) {
	$flags = JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE | JSON_PRESERVE_ZERO_FRACTION;
	echo $kind, "\t", json_encode( $input, $flags ), "\t", json_encode( $answer, $flags ), "\n";
}

$wpdb->query( 'START TRANSACTION' );
$empty = wp_insert_term( 'Aaa empty', 'category' )['term_id'];
$zed   = wp_insert_term( 'Zed', 'category' )['term_id'];
wp_set_object_terms( 1, array( 1, $zed ), 'category' );
$queries = array(
	array( 'fields' => 'ids' ),
	array(),
	array( 'include' => '' ),
	array( 'include' => 0 ),
	array( 'include' => false ),
	array( 'include' => array() ),
	array( 'include' => "1 $zed" ),
	array( 'include' => "$zed,,1" ),
	array( 'include' => $zed ),
	array( 'include' => 'abc' ),
	array( 'exclude' => '' ),
	array( 'exclude' => "99 1" ),
	array( 'taxonomy' => array( 'category' ) ),
	array( 'fields' => 'names' ),
	array( 'number' => 1 ),
	array( 'hide_empty' => 0 ),
);
foreach ( $queries as $query ) {
	wp_cache_flush();
	$found = get_categories( $query );
	put( 'categories', $query, array_map( fn( $term ) => is_object( $term ) ? $term->name : $term, $found ) );
}
$second = wp_insert_post( array( 'post_title' => 'Two', 'post_status' => 'publish', 'post_category' => array( 1 ) ) );
put( 'term count', array( 1, 1 ), wp_get_object_terms( array( 1, 1 ), 'category', array( 'fields' => 'count' ) ) );
put( 'term count', array( 1, 2 ), wp_get_object_terms( array( 1, $second ), 'category', array( 'fields' => 'count' ) ) );
$wpdb->query( 'ROLLBACK' );
wp_cache_flush();

foreach ( get_post_types() as $type ) {
	$features = array_keys( get_all_post_type_supports( $type ) );
	sort( $features );
	put( 'supports', $type, $features );
}

foreach ( array( '', '/%postname%/', '/%postname%', '/index.php/%postname%/', '/index.php/%postname%' ) as $structure ) {
	$wp_rewrite->set_permalink_structure( $structure );
	$wp_rewrite->init();
	foreach ( array( '/', '/?a=b', '/category/news/', '/category/news', '/category/news/page/2/', '/page/2', '/?s=x&paged=2' ) as $uri ) {
		$_SERVER['REQUEST_URI']  = $uri;
		$wp_query->max_num_pages = 3;
		$wp_query->set( 'paged', str_contains( $uri, '2' ) ? 2 : 0 );
		put( 'pages', array( $structure, $uri ), paginate_links( array( 'type' => 'array' ) ) );
		$block = new WP_Block(
			array( 'blockName' => 'core/query-pagination-numbers', 'attrs' => array() ),
			array( 'query' => array( 'inherit' => true ) )
		);
		put( 'numbers', array( $structure, $uri ), render_block_core_query_pagination_numbers( array(), '', $block ) );
	}
}
$wp_rewrite->set_permalink_structure( '' );
$wp_rewrite->init();

query_posts( 'p=1' );
the_post();
$_SERVER['REQUEST_URI'] = '/?p=1';
foreach ( array( 'plain', 'list', 'array', 'odd' ) as $type ) {
	put( 'comments pagination', $type, get_the_comments_pagination( array( 'type' => $type, 'total' => 3 ) ) );
}
$comment = get_comment( 1 );
foreach ( array( array(), array( 'show_reply_to_text' => true ), array( 'add_below' => 'a"b<c' ), array( 'before' => '<i>', 'after' => '</i>', 'show_reply_to_text' => 0 ) ) as $args ) {
	put( 'reply', $args, get_comment_reply_link( $args + array( 'depth' => 1, 'max_depth' => 5 ), $comment ) );
}

$numbers = array(
	array( null ), array( true ), array( ' 5' ), array( "5 \n" ), array( '+5' ), array( '1e3', 1 ), array( '.5', 1 ), array( '5.', 1 ),
	array( '1234.567', 2 ), array( 1.005, 2 ), array( -0.4 ), array( 2.5 ), array( 1.45, 1 ), array( 0.285, 2 ), array( 1.955, 2 ),
	array( 1.0e-7, 3 ), array( 1e15 ), array( 1e20 ), array( 1.1e25 ), array( 1234567.891, 3 ), array( 0.1, 20 ), array( 1.1, 17 ),
	array( 123456789012345678.0 ), array( -123456789012345678.0, 1 ), array( '9223372036854775808' ), array( PHP_INT_MAX ),
	array( 1234, -2 ), array( 999.995, 2 ), array( 0.5 ), array( '9007199254740993' ),
);
foreach ( $numbers as $number ) {
	put( 'number', $number, number_format_i18n( ...$number ) );
}

$first = getdate( strtotime( get_post( 1 )->post_date_gmt . ' UTC' ) );
foreach ( array( 'link', 'option', 'html', 'custom', 'Link', '' ) as $format ) {
	$args = array( 'format' => $format, 'before' => '<i>', 'after' => '</i>' );
	put( 'archives', array( $first['year'], $first['mon'], $args ), wp_get_archives( $args + array( 'echo' => 0 ) ) );
}

$excluded = null;
add_filter( 'wp_list_pages_excludes', function ( $pages ) use ( &$excluded ) {
	$excluded = $pages;
	return $pages;
} );
foreach ( array( '', '0', 0, 3, '3', '3, 4x', '3 4', '-3,3', 'none', '00', ',', array(), array( 4, '3', 0, array( 5 ) ), null ) as $exclude ) {
	wp_list_pages( array( 'exclude' => $exclude, 'echo' => 0 ) );
	put( 'excluded pages', $exclude, $excluded );
}
add_filter( 'pre_option_show_on_front', fn() => 'page' );
add_filter( 'pre_option_page_on_front', fn() => 13 );
foreach ( array( '', '0', 3, '3 4', array( 4, '3' ), null ) as $exclude ) {
	wp_page_menu( array( 'exclude' => $exclude, 'show_home' => 1, 'echo' => 0 ) );
	put( 'excluded from the menu', $exclude, $excluded );
}
remove_all_filters( 'pre_option_show_on_front' );
remove_all_filters( 'pre_option_page_on_front' );
foreach ( array(
	array(),
	array( 'item_spacing' => 'preserve' ),
	array( 'before' => '<ol>', 'after' => '</ol>' ),
	array( 'before' => '<ol>', 'after' => '</ol>', 'fallback_cb' => 'wp_page_menu' ),
	array( 'before' => '<ol>', 'after' => '</ol>', 'fallback_cb' => 'wp_page_menu', 'container' => 'ul' ),
	array( 'before' => '<ol>', 'after' => '</ol>', 'fallback_cb' => 'other' ),
	array( 'fallback_cb' => 'wp_page_menu', 'item_spacing' => 'preserve' ),
) as $args ) {
	put( 'page menu', $args, wp_page_menu( $args + array( 'echo' => 0 ) ) );
}
foreach ( array( '/?a=1&b=2', 'javascript:alert(1)', '/a b"c' ) as $href ) {
	$own = fn( $attributes ) => array( 'href' => $href, 'title' => $href ) + $attributes;
	add_filter( 'page_menu_link_attributes', $own );
	put( 'page link', $href, wp_list_pages( array( 'title_li' => '', 'echo' => 0 ) ) );
	remove_filter( 'page_menu_link_attributes', $own );
}
add_filter( 'pre_option_page_for_posts', fn() => 2 );
foreach ( array( 'p=1', 'page_id=2', 'author=1' ) as $vars ) {
	query_posts( $vars );
	put( 'listed pages', $vars, wp_list_pages( array( 'title_li' => '', 'echo' => 0 ) ) );
}

$wpdb->query( 'START TRANSACTION' );
$menu = wp_create_nav_menu( 'Header' );
foreach ( array( 'Header', 'header', 'Footer', '' ) as $given ) {
	put( 'is_nav_menu', $given, is_nav_menu( $given ) );
}
$wpdb->query( 'ROLLBACK' );
wp_cache_flush();
add_filter( 'sidebars_widgets', fn() => array( 'sidebar-1' => array( 'search-2' ), 'sidebar-2' => array() ) );
foreach ( array( 1, 2, 3, 'sidebar-1', 'Sidebar 1', 'sidebar-2', 'nope' ) as $given ) {
	put( 'is_active_sidebar', $given, is_active_sidebar( $given ) );
}
put( 'is_customize_preview', null, is_customize_preview() );
ob_start();
the_custom_logo();
put( 'the_custom_logo', null, ob_get_clean() );
foreach ( array( " <b>a</b>\n b ", 'a<script>b</script>c<style>d</style>', '1 < 2', null, 5 ) as $given ) {
	put( 'wp_strip_all_tags', $given, wp_strip_all_tags( $given ) );
}

$wpdb->query( 'START TRANSACTION' );
$with = null;
add_filter( 'page_css_class', function ( $classes, $page, $depth, $args ) use ( &$with ) {
	$with = $args['pages_with_children'] ?? null;
	return $classes;
}, 10, 4 );
$tree = array();
foreach ( array( array( 20, 0 ), array( 21, 20 ), array( 22, 21 ), array( 23, 20 ), array( 24, 99 ) ) as $at => $page ) {
	wp_insert_post( array( 'import_id' => $page[0], 'post_parent' => $page[1], 'post_type' => 'page', 'post_title' => "A$at", 'post_status' => 'publish' ) );
	$tree[] = $page;
	$with   = null;
	wp_list_pages( array( 'exclude' => 2, 'echo' => 0 ) );
	put( 'pages with children', $tree, $with );
}
remove_all_filters( 'page_css_class' );
register_post_type( 'book', array( 'supports' => array( 'title', 'post-formats' ) ) );
register_post_type( 'film', array( 'supports' => array( 'title' ) ) );
foreach ( array( 31 => 'book', 32 => 'film' ) as $id => $type ) {
	wp_insert_post( array( 'import_id' => $id, 'post_type' => $type, 'post_title' => 'T', 'post_status' => 'publish' ) );
	put( 'post class', array( $id, $type ), get_post_class( '', $id ) );
}
$handed = array();
add_filter( 'post_gallery', function ( $output, $attributes ) use ( &$handed ) {
	$handed[] = $attributes;
	return 'G';
}, 10, 2 );
$content = '[gallery columns="2"] [gallery id="5"]';
wp_insert_post( array( 'import_id' => 18, 'post_title' => 'G', 'post_content' => $content, 'post_status' => 'publish' ) );
get_post_galleries( 18 );
put( 'gallery attributes', array( 18, $content ), $handed );
$wpdb->query( 'ROLLBACK' );
wp_cache_flush();
foreach ( array( 'src="long.png" src=\'c\'', '<img src="12345"src="b">', 'src="a"src="b' ) as $html ) {
	preg_match_all( '#src=([\'"])(.+?)\1#is', $html, $src, PREG_SET_ORDER );
	put( 'image sources', $html, array_column( $src, 2 ) );
}

foreach ( array( 'none' => false, 'empty' => '' ) as $name => $src ) {
	wp_register_style( "ext-$name", $src, array(), '1.0' );
	wp_add_inline_style( "ext-$name", 'b{}' );
	ob_start();
	wp_print_styles( "ext-$name" );
	put( 'style without address', "ext-$name", ob_get_clean() );
}

$wpdb->query( 'START TRANSACTION' );
foreach ( array( 0, 1, 2 ) as $count ) {
	foreach ( array( array( 'open', 'open' ), array( 'open', 'closed' ), array( 'closed', 'open' ), array( 'closed', 'closed' ) ) as $status ) {
		foreach ( array( '', 'a"b' ) as $class ) {
			$fields = array( 'comment_count' => $count, 'comment_status' => $status[0], 'ping_status' => $status[1] );
			$wpdb->update( $wpdb->posts, $fields, array( 'ID' => 1 ) );
			clean_post_cache( 1 );
			query_posts( 'p=1' );
			the_post();
			ob_start();
			comments_popup_link( 'None', 'One', 'Many', $class, 'Off' );
			put( 'comments link', array( $count, $status[0], $status[1], $class ), ob_get_clean() );
		}
	}
}
$wpdb->query( 'ROLLBACK' );
wp_cache_flush();

foreach ( array( 'p=1&cpage=2', 'author=1&cpage=2' ) as $vars ) {
	query_posts( $vars );
	the_post();
	$_SERVER['REQUEST_URI'] = '/?' . $vars;
	foreach ( array( '', null, 'B & C' ) as $label ) {
		put( 'older comments', array( $vars, $label ), get_previous_comments_link( $label ) );
	}
}
query_posts( 'p=1' );
the_post();
$_SERVER['REQUEST_URI'] = '/?p=1';
foreach ( array( 1, 2, 3 ) as $total ) {
	$args = array( 'total' => $total, 'current' => 1, 'echo' => false );
	put( 'comment pages', $args, paginate_comments_links( $args ) );
}
query_posts( 'author=1' );
put( 'comment pages of an archive', $args, paginate_comments_links( $args ) );

foreach ( array(
	array( 1, array() ),
	array( 2, array() ),
	array( 9, array( 'mid_size' => 0 ) ),
	array( 9, array( 'mid_size' => -1 ) ),
	array( 9, array( 'mid_size' => 1 ) ),
	array( 3, array( 'add_args' => array( 'a' => 'x', 'c' => 'y' ) ) ),
	array( 3, array( 'base' => '/list?b=2%_%', 'format' => '&page=%#%' ) ),
	array( 3, array( 'type' => 'list' ) ),
	array( 3, array( 'type' => 'array' ) ),
) as $case ) {
	query_posts( 'author=1' );
	$_SERVER['REQUEST_URI']  = '/?a=1&b=2&paged=5';
	$wp_query->max_num_pages = $case[0];
	$wp_query->set( 'paged', 5 );
	put( 'page links', $case, paginate_links( $case[1] ) );
	put( 'posts pagination', $case, get_the_posts_pagination( $case[1] ) );
}
foreach ( array(
	array( 'screen_reader_text' => 'S' ),
	array( 'screen_reader_text' => 'S', 'aria_label' => '' ),
	array( 'screen_reader_text' => 'S', 'aria_label' => 'L' ),
	array( 'aria_label' => 'L' ),
	array( 'screen_reader_text' => '' ),
) as $args ) {
	$wp_query->max_num_pages = 2;
	put( 'labelled pagination', $args, get_the_posts_pagination( $args ) );
}
foreach ( array( array( 'a b c', 2 ), array( 'a b c', 2, null ), array( 'a b c', 2, '!', 'more' ) ) as $args ) {
	put( 'wp_trim_words', $args, wp_trim_words( ...$args ) );
}

$wpdb->query( 'START TRANSACTION' );
wp_insert_post( array( 'post_title' => 'Old', 'post_status' => 'publish', 'post_date' => '2020-02-03 00:00:00' ) );
foreach ( array( '', 1, '2' ) as $limit ) {
	$links = wp_get_archives( array( 'limit' => $limit, 'echo' => 0 ) );
	put( 'archives up to', array( $first['year'], $first['mon'], $limit ), $links );
}
wp_insert_term( 'Below', 'category', array( 'parent' => 1 ) );
foreach ( array( '', 0, '0', 1, '1', null ) as $parent ) {
	$args = array( 'parent' => $parent, 'hide_empty' => 0, 'type' => 'post' );
	put( 'categories under', $args, array_map( fn( $term ) => $term->name, get_categories( $args ) ) );
}

// A header picked at random is kept for the process, so each case has its own.
$header = <<<'CODE'
require '/var/www/html/wp-load.php';
list( $support, $mod ) = json_decode( stream_get_contents( STDIN ), true );
register_default_headers( array( 'a' => array( 'url' => '%s/a.jpg', 'thumbnail_url' => '%s/a-t.jpg' ) ) );
add_theme_support( 'custom-header', $support );
add_filter( 'theme_mod_header_image', fn() => $mod );
echo json_encode( array( get_header_image(), get_custom_header() ) );
CODE;
foreach ( array( false, true ) as $random ) {
	foreach ( array( '', '%s/a.jpg', '%s/b.jpg' ) as $default ) {
		foreach ( array( '', 'random-default-image', 'http://example.test/own.jpg', 'remove-header' ) as $mod ) {
			$input = array( array( 'random-default' => $random, 'default-image' => $default, 'width' => 10, 'height' => 5 ), $mod );
			$run   = 'echo ' . escapeshellarg( json_encode( $input ) ) . ' | php -r ' . escapeshellarg( $header );
			put( 'header', $input, json_decode( shell_exec( $run ) ) );
		}
	}
}
