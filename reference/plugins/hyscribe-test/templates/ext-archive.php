<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
/**
 * The extension's page template, as the SDK's plugin_templates adds it: the
 * theme's header and footer around a mark naming the file.
 *
 * @package hyscribe-test
 */

if ( ! get_option( 'ext_loop' ) ) {
	get_header();
	echo '<main class="ext-template">templates/ext-archive.php</main>';
	get_footer();
	return;
}
// The main query's loop, its paging and each post's comments, from the
// extension's own comments template.
if ( function_exists( 'hyscribe_remove_theme_callbacks' ) ) {
	hyscribe_remove_theme_callbacks();
}
add_filter( 'comments_template', fn() => __DIR__ . '/ext-comments.php' );
get_header();
echo '<main class="ext-template">';
global $wp_query;
$ext_loop = function () {
	while ( have_posts() ) {
		the_post();
		echo '<i>' . get_the_ID() . '</i>';
		if ( post_password_required() ) {
			echo get_the_password_form();
			continue;
		}
		if ( is_singular() ) {
			comments_template();
		}
	}
};
$ext_loop();
rewind_posts();
$ext_loop();
wp_reset_postdata();
echo '<u>' . get_the_ID() . '|' . $wp_query->max_num_pages . '|' . $wp_query->found_posts . '</u>';
echo paginate_links( array( 'total' => 3 ) );
echo get_pagenum_link( 2 );
echo wptexturize( '"Quoted" -- text' ) . make_clickable( ' http://example.test/a' );
echo '</main>';
get_footer();
