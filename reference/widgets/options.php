<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// Prints reference/widgets/options.tsv, the options the w84 variants of
// reference/widgets/variants.php give the site: variant, option name and
// hex of the serialized value. Run with any PHP:
//   php reference/widgets/options.php > reference/widgets/options.tsv
$all = array(
	'widget_archives' => array( 2 => array( 'title' => 'Old <b>"posts"</b>', 'count' => 1, 'dropdown' => 1 ), 3 => array( 'title' => '', 'count' => 0, 'dropdown' => 0 ), '_multiwidget' => 1 ),
	'widget_calendar' => array( 2 => array( 'title' => 'Cal & Co' ), '_multiwidget' => 1 ),
	'widget_categories' => array( 2 => array( 'title' => 'Cats', 'count' => 1, 'hierarchical' => 1, 'dropdown' => 0 ), 3 => array( 'dropdown' => '1', 'hierarchical' => 'x' ), '_multiwidget' => 1 ),
	'widget_custom_html' => array( 2 => array( 'title' => 'HTML', 'content' => "<p>Hi & </textarea> there</p>" ), '_multiwidget' => 1 ),
	'widget_media_audio' => array( 2 => array( 'preload' => 'auto', 'loop' => true, 'mp3' => 'http://example.test/a.mp3', 'attachment_id' => 5, 'url' => 'http://example.test/a.mp3', 'title' => 'Song' ), '_multiwidget' => 1 ),
	'widget_media_image' => array( 2 => array( 'size' => 'full', 'width' => 100, 'height' => 50, 'caption' => 'Cap <i>', 'alt' => 'Alt "x"', 'link_type' => 'custom', 'link_url' => 'http://example.test/?a=1&b=2', 'url' => 'http://example.test/i.png', 'title' => 'Img', 'extra' => 'kept' ), '_multiwidget' => 1 ),
	'widget_media_gallery' => array( 2 => array( 'ids' => array( 3, 4 ), 'columns' => 2, 'size' => 'medium', 'link_type' => 'file', 'orderby_random' => true, 'title' => 'Gal' ), '_multiwidget' => 1 ),
	'widget_media_video' => array( 2 => array( 'content' => 'track', 'mp4' => 'http://example.test/v.mp4', 'title' => 'Vid', 'loop' => false ), '_multiwidget' => 1 ),
	'widget_meta' => array( 2 => array( 'title' => 'Meta' ), '_multiwidget' => 1 ),
	'widget_nav_menu' => array( 2 => array( 'title' => 'Menu', 'nav_menu' => 7 ), '_multiwidget' => 1 ),
	'widget_pages' => array( 2 => array( 'title' => 'Pages', 'sortby' => 'menu_order', 'exclude' => '1, 2' ), '_multiwidget' => 1 ),
	'widget_recent-comments' => array( 2 => array( 'title' => 'RC', 'number' => 7 ), '_multiwidget' => 1 ),
	'widget_recent-posts' => array( 2 => array( 'title' => 'RP <x>', 'number' => '3abc', 'show_date' => 1 ), '_multiwidget' => 1 ),
	'widget_rss' => array( 2 => array( 'title' => 'Feed', 'url' => 'http://example.test/feed?a=1&b=2', 'items' => 25, 'show_summary' => 1, 'show_author' => 0, 'show_date' => 1, 'error' => 'WP HTTP Error: <x>' ), 3 => array(), '_multiwidget' => 1 ),
	'widget_search' => array( 2 => array( 'title' => 'Find' ), '_multiwidget' => 1 ),
	'widget_tag_cloud' => array( 2 => array( 'title' => 'Tags', 'taxonomy' => 'category', 'count' => 1 ), 3 => array( 'taxonomy' => 'nope' ), '_multiwidget' => 1 ),
	'widget_text' => array(
		2 => array( 'title' => 'Txt', 'text' => '<p>Visual & text</p>', 'filter' => 'content', 'visual' => true ),
		3 => array( 'title' => 'Legacy', 'text' => "line1\nline2", 'filter' => false ),
		4 => array( 'title' => '', 'text' => 'a', 'filter' => 1, 'visual' => false ),
		5 => array( 'title' => 'Empty', 'text' => '' ),
		6 => array( 'title' => 'Comment', 'text' => '<!-- c --> x', 'filter' => 1 ),
		'_multiwidget' => 1,
	),
	'widget_block' => array( 2 => array( 'content' => '<!-- wp:search /-->' ), 7 => array( 'content' => '<!-- wp:paragraph --><p>A & </textarea></p><!-- /wp:paragraph -->' ), '_multiwidget' => 1 ),
	'sidebars_widgets' => array(
		'wp_inactive_widgets' => array( 'archives-3', 'categories-3', 'rss-3', 'tag_cloud-3', 'text-4', 'text-5', 'text-6', 'block-7' ),
		'sidebar-1' => array( 'archives-2', 'calendar-2', 'categories-2', 'custom_html-2', 'media_audio-2', 'media_image-2', 'media_gallery-2', 'media_video-2', 'meta-2', 'nav_menu-2', 'pages-2', 'recent-comments-2', 'recent-posts-2', 'rss-2', 'search-2', 'tag_cloud-2', 'text-2', 'text-3', 'block-2' ),
		'array_version' => 3,
	),
);
$three = array(
	'sidebars_widgets' => array(
		'wp_inactive_widgets' => array( 'block-6' ),
		'sidebar-1' => array( 'block-2', 'gone-3' ),
		'w84-a' => array( 'block-3', 'block-4' ),
		'w84-b' => array(),
		'orphaned_widgets_1' => array( 'block-5' ),
		'gone' => array(),
		'array_version' => 3,
	),
);
// The states of reference/widgets/saves.list: a sidebar the theme registers
// that no widget list has, the widgets the theme had when it was last
// active, a null instance, one that is text, and inactive widgets no class has, a sidebar
// that is no list, and lists without the inactive widgets.
$gone = array(
	'sidebars_widgets' => array(
		'wp_inactive_widgets' => array( 'block-6' ),
		'old-sidebar' => array( 'block-2', 'gone-3', 'block-3' ),
		'empty-sidebar' => array(),
		'array_version' => 3,
	),
);
$mods = array(
	'theme_mods_hyscribe-theme' => array( 'custom_css_post_id' => -1, 'sidebars_widgets' => array( 'time' => 1, 'data' => array( 'sidebar-1' => array( 'block-4', 'block-5' ), 'wp_inactive_widgets' => array( 'block-2' ) ) ) ),
	'sidebars_widgets' => array( 'wp_inactive_widgets' => array( 'block-4', 'block-6' ), 'sidebar-1' => array(), 'array_version' => 3 ),
);
$odd = array(
	'widget_block' => array( 2 => null, '_multiwidget' => 1, 3 => array( 'content' => 'last' ) ),
	'widget_text' => array( '_multiwidget' => 1, 2 => array( 'text' => 'x' ) ),
	'sidebars_widgets' => array( 'wp_inactive_widgets' => array( 4 => 'block-3', 7 => 'nodash', 8 => 'gone-3', 9 => 'text-x-2' ), 'sidebar-1' => array( 'block-2' ), 'array_version' => 3 ),
);
$string = array(
	'widget_block' => array( 2 => 'x', '_multiwidget' => 1 ),
	'sidebars_widgets' => array( 'wp_inactive_widgets' => array( 'block-2' ), 'array_version' => 3 ),
);
$text = array( 'widget_rss' => 'x', 'sidebars_widgets' => array( 'wp_inactive_widgets' => array(), 'sidebar-1' => 'x', 'array_version' => 3 ) );
$bare = array( 'sidebars_widgets' => array( 'sidebar-1' => array( 'block-2' ), 'array_version' => 3 ) );
foreach ( array( 'w84all' => $all, 'w84three' => $three, 'saves-gone' => $gone, 'saves-mods' => $mods, 'saves-odd' => $odd, 'saves-string' => $string, 'saves-text' => $text, 'saves-bare' => $bare ) as $variant => $options ) {
	foreach ( $options as $name => $value ) {
		echo $variant, "\t", $name, "\t", bin2hex( serialize( $value ) ), "\n";
	}
}
echo "w84empty\tsidebars_widgets\t", bin2hex( serialize( array() ) ), "\n";
