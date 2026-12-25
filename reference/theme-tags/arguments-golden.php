<?php
/**
 * What template tags answer for arguments the pages of golden.sh do not
 * give: page links under each kind of permalinks, a comments pagination of
 * each type, a list of categories by its arguments, the features of core's
 * post types and numbers of every kind. A line is a kind, its input and the
 * answer, both as JSON:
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
	array( 1234, -2 ), array( 999.995, 2 ), array( 0.5 ),
);
foreach ( $numbers as $number ) {
	put( 'number', $number, number_format_i18n( ...$number ) );
}
