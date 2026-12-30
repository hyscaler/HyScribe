<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// Prints do_blocks() for navigation markup. Each case starts with the
// renderer's static state reset. Lines are
//   hex(markup)<TAB>wp_unique_id() counter<TAB>queried object<TAB>pages<TAB>hex(html)<TAB>hex(block supports CSS)
// where the queried object is empty, post:<ID> or term:<ID>, and pages is
// "tree" where get_pages() gives the in-memory page tree below. The
// navigation fallback creates the wp_navigation post PHP creates on a page
// view, so run on a fresh fixture database.

require '/var/www/html/wp-load.php';

// Uploads under the fixture database's siteurl, which hyscribe's test reads.
$fixture_site = 'http://default-install.test';
add_filter(
	'upload_dir',
	function ( $dirs ) use ( $fixture_site ) {
		$dirs['url'] = "$fixture_site/wp-content/uploads";
		return $dirs;
	}
);

function nav( $attrs, $inner = '' ) {
	$json = $attrs ? ' ' . wp_json_encode( $attrs ) : '';
	return "<!-- wp:navigation$json -->$inner<!-- /wp:navigation -->";
}
function link_block( $attrs, $inner = '' ) {
	$json = ' ' . wp_json_encode( $attrs, JSON_UNESCAPED_SLASHES );
	return '' === $inner ? "<!-- wp:navigation-link$json /-->" : "<!-- wp:navigation-link$json -->$inner<!-- /wp:navigation-link -->";
}

function submenu( $attrs, $inner = '' ) {
	$json = ' ' . wp_json_encode( $attrs, JSON_UNESCAPED_SLASHES );
	return '' === $inner ? "<!-- wp:navigation-submenu$json /-->" : "<!-- wp:navigation-submenu$json -->$inner<!-- /wp:navigation-submenu -->";
}

$links  = link_block( array( 'label' => 'Blog', 'url' => '#' ) ) . link_block( array( 'label' => 'About', 'url' => '#' ) );
$never  = array( 'overlayMenu' => 'never' );
$cases  = array();
$add    = function ( $markup, $queried = '', $pages = '' ) use ( &$cases ) {
	$cases[] = array( $markup, $queried, $pages );
};

// ID, parent, menu order, title; 105's parent does not exist.
$tree = array();
foreach ( array( array( 101, 0, 0, 'Alpha' ), array( 102, 101, 0, 'Child' ), array( 103, 102, 0, 'Grandchild' ), array( 104, 0, 1, '0' ), array( 105, 999, 0, 'Orphan' ), array( 106, 0, 2, '<b>Bold</b> & co' ), array( 107, 101, 1, 'Second child' ) ) as list( $id, $parent, $order, $title ) ) {
	$page = new WP_Post(
		(object) array(
			'ID'          => $id,
			'post_parent' => $parent,
			'menu_order'  => $order,
			'post_title'  => $title,
			'post_type'   => 'page',
			'post_status' => 'publish',
			'post_name'   => "page-$id",
			'filter'      => 'raw',
		)
	);
	wp_cache_set( $id, $page, 'posts' );
	$tree[] = $page;
}
$tree_pages = function () use ( $tree ) {
	return get_page_children( 0, $tree );
};

$add( nav( array( 'overlayMenu' => 'never', 'layout' => array( 'type' => 'flex', 'orientation' => 'vertical' ) ), $links ) );
$add( nav( $never, $links ) . nav( $never, $links ) . nav( $never + array( 'ariaLabel' => 'Main' ), $links ) . nav( $never + array( 'ariaLabel' => 'Main' ), $links ) );
$add( nav( array(), $links ) );
$add( nav( array(), $links ) . nav( array( 'overlayMenu' => 'always' ), $links ) );
$add( nav( array( 'overlayBackgroundColor' => 'base', 'overlayTextColor' => 'contrast', 'layout' => array( 'type' => 'flex', 'justifyContent' => 'right', 'flexWrap' => 'wrap' ) ), $links ) );
$add( nav( array( 'hasIcon' => false ), $links ) );
$add( nav( array( 'icon' => 'menu' ), $links ) );
$add( nav( array( 'customOverlayTextColor' => '#123456', 'customOverlayBackgroundColor' => 'red; x:expression(1)' ), $links ) );
$add( nav( $never + array( 'textColor' => 'contrast', 'backgroundColor' => 'base', 'fontSize' => 'small' ), $links ) );
$add( nav( $never + array( 'customTextColor' => '#abcdef', 'customBackgroundColor' => '#fedcba', 'customFontSize' => 13 ), $links ) );
$add( nav( $never + array( 'rgbTextColor' => '#111111', 'rgbBackgroundColor' => '#222222' ), $links ) );
$add( nav( $never + array( 'rgbTextColor' => '#111111', 'textColor' => 'contrast' ), $links ) );
$add( nav( $never + array( 'layout' => array( 'type' => 'flex', 'justifyContent' => 'space-between', 'flexWrap' => 'nowrap' ) ), $links ) );
$add( nav( $never + array( 'layout' => array( 'type' => 'flex', 'justifyContent' => 'stretch' ) ), $links ) );
$add( nav( $never + array( 'style' => array( 'typography' => array( 'textDecoration' => 'var:preset|text-decoration|strikethrough', 'fontStyle' => 'var:preset|font-style|italic', 'textTransform' => 'uppercase', 'fontWeight' => '' ) ) ), $links ) );
$add( nav( $never + array( 'style' => array( 'typography' => array( 'textDecoration' => 'underline' ) ) ), $links ) );
$add( nav( $never + array( 'ariaLabel' => 'Footer "menu" <b>' ), $links ) );
$add( nav( $never + array( '_isWithinOverlayTemplatePart' => true, 'ariaLabel' => 'Inner' ), $links ) );
$add( nav( $never + array( 'isResponsive' => true ), $links ) );
$add( nav( $never + array( 'ref' => 999 ), $links ) );
$add( nav( $never, '<!-- wp:site-title /-->' . $links . '<!-- wp:paragraph --><p>Text</p><!-- /wp:paragraph -->' . $links ) );
$add( nav( $never, '<!-- wp:paragraph --><p>Text</p><!-- /wp:paragraph -->' ) );
$add( nav( $never, $links . nav( $never, $links ) ) );
$add( nav( $never, '<!-- wp:group --><div class="wp-block-group">' . nav( $never, $links ) . '</div><!-- /wp:group -->' ) );
$add( nav( $never, link_block( array( 'label' => 'Parent', 'url' => '/p' ), $links ) ) );
$add( nav( $never + array( 'showSubmenuIcon' => false ), link_block( array( 'label' => 'Parent', 'url' => '/p' ), $links ) ) );
$add( link_block( array( 'label' => 'Alone', 'url' => '/a' ), $links ) );
$add( link_block( array( 'label' => 'Empty child', 'url' => '/a' ), '<!-- wp:paragraph --><p> </p><!-- /wp:paragraph -->' ) );

$link_attrs = array(
	array( 'label' => '' ),
	array( 'label' => '0', 'url' => '#' ),
	array( 'label' => 'No URL' ),
	array( 'label' => '<strong>Bold</strong><script>x</script>', 'url' => '#', 'description' => 'About <em>us</em><img src=x onerror=1>' ),
	array( 'label' => 'Encoded', 'url' => 'https://example.com/?q=%2541&r=1' ),
	array( 'label' => 'Encoded once', 'url' => 'https://example.com/?q=%41' ),
	array( 'label' => 'Encoded array', 'url' => 'https://example.com/?q[]=%2541' ),
	array( 'label' => 'Encoded then plain', 'url' => 'https://example.com/?q=%2541&q=x' ),
	array( 'label' => 'Plus', 'url' => 'https://example.com/?q=a+b%252B' ),
	array( 'label' => 'Fragment', 'url' => 'https://example.com/#x?q=%2541' ),
	array( 'label' => 'Flag', 'url' => 'https://example.com/?flag' ),
	array( 'label' => 'No name', 'url' => 'https://example.com/?=%2541' ),
	array( 'label' => 'Dotted', 'url' => 'https://example.com/?a.b=%2541&a_b=x' ),
	array( 'label' => 'Open bracket', 'url' => 'https://example.com/?a[b=%2541&a_b=x' ),
	array( 'label' => 'Spaced name', 'url' => 'https://example.com/?+a+b=%2541&a_b=x' ),
	array( 'label' => 'Closing bracket', 'url' => 'https://example.com/?a]=%2541' ),
	array( 'label' => 'Lower hex', 'url' => 'https://example.com/?q=%2a%2' ),
	array( 'label' => 'Bad', 'url' => 'javascript:alert(1)' ),
	array( 'label' => 'PDF <object data="' . $fixture_site . '/wp-content/uploads/a.pdf" type="application/pdf"></object>', 'url' => '#' ),
	array( 'label' => 'Other PDF <object data="http://example.com/a.pdf" type="application/pdf"></object>', 'url' => '#' ),
	array( 'label' => 'Spaces', 'url' => ' /a b?c=d e' ),
	array( 'label' => 'New tab', 'url' => '#', 'opensInNewTab' => true ),
	array( 'label' => 'Rel', 'url' => '#', 'rel' => 'noopener "x"', 'nofollow' => true ),
	array( 'label' => 'Nofollow', 'url' => '#', 'nofollow' => true ),
	array( 'label' => 'Title', 'url' => '#', 'title' => 'The "title" & more' ),
	array( 'label' => 'Post', 'url' => '#', 'kind' => 'post-type', 'type' => 'post', 'id' => 1 ),
	array( 'label' => 'Page', 'url' => '#', 'type' => 'page', 'id' => 2 ),
	array( 'label' => 'Missing', 'url' => '#', 'type' => 'page', 'id' => 999 ),
	array( 'label' => 'Custom id', 'url' => '#', 'kind' => 'custom', 'id' => 999 ),
	array( 'label' => 'Category', 'url' => '#', 'kind' => 'taxonomy', 'type' => 'category', 'id' => 1 ),
);
foreach ( $link_attrs as $attrs ) {
	$add( nav( $never, link_block( $attrs ) ) );
}
$add( nav( $never, link_block( array( 'label' => 'Page', 'url' => '#', 'kind' => 'post-type', 'type' => 'page', 'id' => 2 ) ) ), 'post:2' );
$add( nav( $never, link_block( array( 'label' => 'Page', 'url' => '#', 'type' => 'page', 'id' => 2 ) ) ), 'post:2' );
$add( nav( $never, link_block( array( 'label' => 'Page', 'url' => '#', 'kind' => 'taxonomy', 'id' => 2 ) ) ), 'post:2' );
$add( nav( $never, link_block( array( 'label' => 'Other', 'url' => '#', 'kind' => 'post-type', 'id' => 1 ) ) ), 'post:2' );
$add( nav( $never, link_block( array( 'label' => 'Category', 'url' => '#', 'kind' => 'taxonomy', 'type' => 'category', 'id' => 1 ) ) ), 'term:1' );
$add( nav( $never, link_block( array( 'label' => 'Category', 'url' => '#', 'kind' => 'post-type', 'id' => 1 ) ) ), 'term:1' );

// Submenus.
$more = submenu( array( 'label' => 'More', 'url' => '/m' ), $links );
$add( nav( $never, $more ) );
$add( nav( array(), $more ) );
$add( nav( $never + array( 'submenuVisibility' => 'click' ), $more ) );
// A submenu's shadow style goes to its menu item (7.2).
$shadowed = submenu( array( 'label' => 'More', 'url' => '/m', 'style' => array( 'shadow' => '1px 2px 3px red' ) ), $links );
$add( nav( $never, $shadowed ) );
$add( nav( $never, submenu( array( 'label' => 'More', 'url' => '/m', 'style' => array( 'shadow' => 'var:preset|shadow|natural' ) ), $links ) ) );
$add( nav( $never + array( 'submenuVisibility' => 'always' ), $more ) );
$add( nav( $never + array( 'showSubmenuIcon' => false ), $more ) );
$add( nav( $never + array( 'openSubmenusOnClick' => true ), $more ) );
$add( nav( $never + array( 'openSubmenusOnClick' => false, 'submenuVisibility' => 'click' ), $more ) );
$add( nav( $never + array( 'overlayTextColor' => 'contrast', 'overlayBackgroundColor' => 'base' ), $more ) );
$add( nav( $never + array( 'customOverlayTextColor' => '#123456', 'customOverlayBackgroundColor' => '#abcdef' ), $more ) );
$add( nav( $never, submenu( array( 'label' => '' ), $links ) ) );
$add( nav( $never, submenu( array( 'label' => '<em>Em</em> & x', 'description' => 'D <b>b</b>', 'opensInNewTab' => true, 'rel' => 'me', 'title' => 'T "q"', 'kind' => 'post-type', 'type' => 'page', 'id' => 2, 'url' => '/p' ), $links ) ), 'post:2' );
$add( nav( $never, submenu( array( 'label' => 'Ancestor', 'nofollow' => true ), link_block( array( 'label' => 'Page', 'url' => '#', 'type' => 'page', 'id' => 2 ) ) ) ), 'post:2' );
$add( nav( $never + array( 'submenuVisibility' => 'click' ), submenu( array( 'label' => 'Ancestor' ), link_block( array( 'label' => 'Page', 'url' => '#', 'type' => 'page', 'id' => 2 ) ) ) ), 'post:2' );
$add( nav( $never, submenu( array( 'label' => 'Missing', 'type' => 'page', 'id' => 999 ), $links ) ) );
$add( nav( $never, submenu( array( 'label' => 'Childless', 'url' => '/c' ) ) ) );
$add( nav( $never + array( 'submenuVisibility' => 'click' ), submenu( array( 'label' => 'Childless' ) ) ) );
$add( nav( $never, submenu( array( 'label' => 'Outer' ), submenu( array( 'label' => 'Inner', 'url' => '/i' ), $links ) ) ) );
$add( submenu( array( 'label' => 'Alone', 'url' => '/a' ), $links ) );

$fallback = '<!-- wp:navigation /-->';
$add( $fallback );
$add( $fallback . $fallback );
$add( nav( $never, '<!-- wp:page-list /-->' ) );
$add( '<!-- wp:page-list /-->' );
$add( '<!-- wp:page-list /-->', '', 'tree' );
$add( '<!-- wp:page-list {"parentPageID":101} /-->', '', 'tree' );
$add( '<!-- wp:page-list {"parentPageID":999} /-->', '', 'tree' );
$add( '<!-- wp:page-list {"parentPageID":104} /-->', '', 'tree' );
$add( nav( $never, '<!-- wp:page-list /-->' ), 'post:103', 'tree' );
$add( nav( $never, '<!-- wp:page-list /-->' ), 'post:101', 'tree' );
$add( nav( $never + array( 'submenuVisibility' => 'click' ), '<!-- wp:page-list /-->' ), '', 'tree' );
$add( nav( $never + array( 'submenuVisibility' => 'always' ), '<!-- wp:page-list /-->' ), '', 'tree' );
$add( nav( $never + array( 'openSubmenusOnClick' => true ), '<!-- wp:page-list /-->' ), '', 'tree' );
$add( nav( $never + array( 'openSubmenusOnClick' => false, 'submenuVisibility' => 'click' ), '<!-- wp:page-list /-->' ), '', 'tree' );
$add( nav( $never + array( 'showSubmenuIcon' => false ), '<!-- wp:page-list /-->' ), '', 'tree' );
$add( nav( $never, '<!-- wp:page-list /-->' ) . nav( $never, '<!-- wp:page-list /-->' ), '', 'tree' );
$add( nav( $never, '<!-- wp:page-list /--><!-- wp:html --><li class="has-child">raw</li><!-- /wp:html -->' ), '', 'tree' );
$add( nav( $never + array( 'submenuVisibility' => 'click' ), '<!-- wp:page-list /--><!-- wp:html --><li class="has-child">raw</li><!-- /wp:html -->' ) );
// Directives outside interactive blocks stay as written; inside an
// unbalanced root, a nested interactive block is not processed either.
$add( '<!-- wp:html --><b data-wp-interactive="test" data-wp-bind--title="!state.x">h</b><!-- /wp:html -->' );
$add( nav( $never, '<!-- wp:html --></span><!-- /wp:html --><!-- wp:query {"query":{"perPage":1,"postType":"post","inherit":false}} --><div class="wp-block-query"><!-- wp:html --><b data-wp-interactive="test" data-wp-bind--title="!state.x">q</b><!-- /wp:html --></div><!-- /wp:query -->' ) );
$add( nav( $never + array( 'textColor' => 'accent-1', 'backgroundColor' => 'base', 'overlayTextColor' => 'contrast', 'overlayBackgroundColor' => 'accent-2' ), '<!-- wp:page-list /-->' ), '', 'tree' );
$add( nav( $never + array( 'customTextColor' => '#111', 'customBackgroundColor' => '#222', 'customOverlayTextColor' => '#333', 'customOverlayBackgroundColor' => '#444' ), '<!-- wp:page-list /-->' ), '', 'tree' );
$add( nav( $never + array( 'style' => array( 'color' => array( 'text' => '#555', 'background' => '#666' ) ) ), '<!-- wp:page-list /-->' ), '', 'tree' );
$add( nav( $never + array( 'rgbTextColor' => '#777' ) ), '', 'tree' );
$add( nav( array( 'overlayMenu' => 'never', 'rgbTextColor' => '#777' ), '<!-- wp:page-list /-->' ), '', 'tree' );

// Menu posts the fallback finds, given in memory through posts_pre_query.
$menus = array(
	'menu-links'  => "\n\n" . link_block( array( 'label' => 'Menu link', 'url' => '/m' ) ) . "\n\n",
	'menu-blank'  => "\n\n",
	'menu-global' => "\n\n" . link_block( array( 'label' => 'Menu link', 'url' => '/m' ) ) . "\n\n",
);
foreach ( array_keys( $menus ) as $menu ) {
	$add( $fallback, '', $menu );
}
// Menus named by `ref` (or `navigationMenuId`, as older blocks are saved):
// the post 900, a draft 901, which falls back, and a missing 999 or -1.
foreach ( array( 'ref', 'navigationMenuId' ) as $key ) {
	$add( nav( $never + array( $key => 900 ) ), '', 'menu-links' );
}
$add( nav( $never + array( 'ref' => 900 ) ) . nav( $never + array( 'ref' => 900 ) ), '', 'menu-links' );
$add( nav( $never + array( 'ref' => 900, 'ariaLabel' => 'Named' ) ), '', 'menu-links' );
$add( nav( $never + array( 'ref' => 900 ) ), '', 'menu-blank' );
$add( nav( $never + array( 'ref' => 901 ) ), '', 'menu-links' );
$add( nav( $never + array( 'ref' => 999 ) ), '', 'menu-links' );
$add( nav( $never + array( 'ref' => -1 ) ), '', 'menu-links' );
// get_post( 0 ) is the global post: none, or the menu 900 (menu-global).
$add( nav( $never + array( 'ref' => 0 ) ), '', 'menu-links' );
$add( nav( $never + array( 'ref' => 0 ) ), '', 'menu-global' );

// A block hidden from this view renders nothing and does not break the list.
$hidden = link_block( array( 'label' => 'Hidden', 'url' => '#', 'metadata' => array( 'blockVisibility' => false ) ) );
$add( nav( $never, $links . $hidden . $links ) );
$add( nav( $never, $hidden . $links ) );
$add( nav( $never, $hidden ) );
// State and custom CSS classes of the inner lists (a viewport layout's
// class is covered by the unit tests of the filter).
$hover = array( ':hover' => array( 'color' => array( 'text' => 'red' ) ) );
$add( nav( $never + array( 'style' => $hover ), $links ) );
$add( nav( $never + array( 'style' => $hover ), '<!-- wp:page-list /-->' ), '', 'tree' );
$mobile = array( '@mobile' => array( 'color' => array( 'text' => 'red' ) ) );
$add( nav( $never + array( 'style' => $mobile ), $links ) );
$add( nav( $never + array( 'style' => $mobile ), '<!-- wp:page-list /-->' ), '', 'tree' );
$add( nav( $never + array( 'style' => $mobile ), $links ) . nav( $never, $links ) );
$add( nav( $never + array( 'style' => array( '@mobile' => array( 'layout' => array() ) ) ), $links ) );
$add( nav( $never + array( 'style' => array( 'css' => 'color:red' ) ), $links ) );
$add( nav( $never + array( 'style' => array( 'css' => 'color:red' ) + $mobile ), $links ) );
$add( nav( array( 'style' => array( 'css' => 'color:red' ) ), $links ) );
$add( nav( $never + array( 'style' => array( 'css' => 'color:red' ) ), $links ) . nav( $never + array( 'style' => $hover ), $links ) );

// A Page List inside a submenu: `isParentSubmenu` (on by default) gives it
// `core/isInsideSubmenu`, so it prints no list of its own.
$overlay = array( 'overlayTextColor' => 'contrast', 'overlayBackgroundColor' => 'base' );
foreach ( array( array(), array( 'isParentSubmenu' => true ), array( 'isParentSubmenu' => false ) ) as $parent ) {
	$page_list = submenu( array( 'label' => 'Pages', 'url' => '/p' ) + $parent, '<!-- wp:page-list /-->' );
	$add( nav( $never, $page_list ), '', 'tree' );
	$add( nav( $never + $overlay, $page_list ), '', 'tree' );
	$add( nav( $never + array( 'submenuVisibility' => 'click' ) + $overlay, $page_list ), 'post:103', 'tree' );
}
$add( nav( $never + $overlay, submenu( array( 'label' => 'Outer' ), submenu( array( 'label' => 'Inner', 'isParentSubmenu' => false ), '<!-- wp:page-list /-->' ) . '<!-- wp:page-list /-->' ) ), '', 'tree' );

$renderer = new ReflectionClass( 'WP_Navigation_Block_Renderer' );
foreach ( $cases as list( $markup, $queried, $pages ) ) {
	remove_all_filters( 'get_pages' );
	remove_all_filters( 'posts_pre_query' );
	if ( isset( $menus[ $pages ] ) ) {
		$menu_post = new WP_Post(
			(object) array(
				'ID'           => 900,
				'post_type'    => 'wp_navigation',
				'post_status'  => 'publish',
				'post_title'   => 'Menu',
				'post_content' => $menus[ $pages ],
				'filter'       => 'raw',
			)
		);
		wp_cache_set( 900, $menu_post, 'posts' );
		$draft = clone $menu_post;
		$draft->ID          = 901;
		$draft->post_status = 'draft';
		wp_cache_set( 901, $draft, 'posts' );
		add_filter(
			'posts_pre_query',
			function ( $posts, $query ) use ( $menu_post ) {
				return 'wp_navigation' === $query->get( 'post_type' ) ? array( $menu_post ) : $posts;
			},
			10,
			2
		);
	}
	remove_all_filters( 'pre_option_page_on_front' );
	if ( 'tree' === $pages ) {
		add_filter( 'get_pages', $tree_pages );
		add_filter( 'pre_option_page_on_front', fn() => '101' );
	}
	$GLOBALS['post'] = 'menu-global' === $pages ? get_post( 900 ) : null;
	$renderer->getProperty( 'seen_menu_names' )->setValue( null, array() );
	$renderer->getProperty( 'has_submenus' )->setValue( null, false );
	$GLOBALS['wp_query'] = new WP_Query();
	if ( $queried ) {
		list( $kind, $id ) = explode( ':', $queried );
		$GLOBALS['wp_query']->queried_object    = 'post' === $kind ? get_post( (int) $id ) : get_term( (int) $id );
		$GLOBALS['wp_query']->queried_object_id = (int) $id;
	}
	WP_Style_Engine_CSS_Rules_Store::remove_all_stores();
	$counter = (int) wp_unique_id();
	$html    = do_blocks( $markup );
	$css     = wp_style_engine_get_stylesheet_from_context( 'block-supports', array( 'prettify' => false ) );
	echo bin2hex( $markup ), "\t", $counter, "\t", $queried, "\t", $pages, "\t", bin2hex( $html ), "\t", bin2hex( $css ), "\n";
}
