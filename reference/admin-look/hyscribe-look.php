<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// hs-admin's own look (ADR 0008 amendment, 2026-11-20) in PHP's wp-admin and
// wp-login.php, through WordPress's own filters only, so the goldens of
// admin and login screens stay differential. look.sh adds and removes it.

// Settings, Writing without Post via email, whose mail HyScribe never
// collects: the section is hidden and options.php saves none of its mail
// server's options, as a site may do with the filter.
add_filter( 'enable_post_by_email_configuration', '__return_false' );

// HyScribe's scheme (reference/admin-colors), registered as core registers
// its own; look.sh puts its files and the brand's marks in wp-admin.
add_action(
	'admin_init',
	function () {
		$suffix  = is_rtl() ? '-rtl' : '';
		$suffix .= SCRIPT_DEBUG ? '' : '.min';
		wp_admin_css_color(
			'hyscribe',
			'HyScribe',
			admin_url( "css/colors/hyscribe/colors$suffix.css" ),
			array( '#131b26', '#003364', '#1a5fd0', '#c99a3a' ),
			array(
				'base'    => '#f1f2f3',
				'focus'   => '#fff',
				'current' => '#fff',
			)
		);
	},
	1
);

// The schemes hs-admin offers: `modern`, the near-black "Default", is left
// out, and a user without one of them is shown HyScribe. Nothing is written.
const HYSCRIBE_LOOK_SCHEMES = array( 'blue', 'coffee', 'ectoplasm', 'fresh', 'hyscribe', 'light', 'midnight', 'ocean', 'sunrise' );

add_filter(
	'get_user_option_admin_color',
	function ( $color ) {
		return in_array( $color, HYSCRIBE_LOOK_SCHEMES, true ) ? $color : 'hyscribe';
	}
);

// The picker lists the others by name, as admin_color_scheme_picker() does
// once `modern` is not registered.
add_action(
	'admin_color_scheme_picker',
	function () {
		global $_wp_admin_css_colors;
		unset( $_wp_admin_css_colors['modern'] );
	},
	9
);

add_filter(
	'login_body_class',
	function ( $classes ) {
		return array_map(
			function ( $class ) {
				return 'admin-color-modern' === $class ? 'admin-color-hyscribe' : $class;
			},
			$classes
		);
	}
);

// The mark in place of the WordPress logo, linked to the site with its name
// as the link's text; and the scheme's theme colour, which login has not.
add_filter(
	'login_headertext',
	function () {
		return 'HyScribe';
	}
);
add_filter(
	'login_headerurl',
	function () {
		return home_url( '/' );
	}
);
add_action(
	'login_head',
	function () {
		printf(
			"<style>.login h1 a{background-image:url(%s);}body.admin-color-hyscribe{--wp-admin-theme-color:#1a5fd0;--wp-admin-theme-color--rgb:26,95,208;--wp-admin-theme-color-darker-10:#1755b9;--wp-admin-theme-color-darker-10--rgb:23,85,185;--wp-admin-theme-color-darker-20:#144aa3;--wp-admin-theme-color-darker-20--rgb:20,74,163;}</style>\n",
			esc_url( admin_url( 'images/hyscribe-mark.svg' ) )
		);
	},
	100
);

// The small mark as the icon of admin and login pages when the site has no
// Site Icon, after where wp_site_icon() prints one.
function hyscribe_look_icon() {
	if ( ! has_site_icon() ) {
		printf( "<link rel=\"icon\" href=\"%s\" type=\"image/svg+xml\" />\n", esc_url( admin_url( 'images/hyscribe-mark-small.svg' ) ) );
	}
}
add_action( 'admin_head', 'hyscribe_look_icon' );
add_action( 'login_head', 'hyscribe_look_icon', 99 );

// A HyScribe item with the small mark in place of the WordPress logo menu: a
// link to the Dashboard, with About and Get Involved where the person may
// read, and the group of links to HyScribe's own sites. The mark is the
// icon's :before, as the admin bar's stylesheet takes every icon's own
// background image away.
add_action(
	'admin_bar_menu',
	function ( $bar ) {
		$bar->remove_node( 'wp-logo' );
		// Core's items of the logo menu share ids with HyScribe's: add_node()
		// would keep their place in the list.
		foreach ( array( 'about', 'contribute', 'wporg', 'documentation', 'learn', 'support-forums', 'feedback' ) as $id ) {
			$bar->remove_node( $id );
		}
		$bar->add_node(
			array(
				'id'    => 'hyscribe',
				'title' => '<span class="ab-icon" aria-hidden="true"></span><span class="screen-reader-text">HyScribe Dashboard</span>',
				'href'  => admin_url(),
				'meta'  => array( 'menu_title' => 'About HyScribe' ),
			)
		);
		if ( current_user_can( 'read' ) ) {
			$bar->add_node(
				array(
					'parent' => 'hyscribe',
					'id'     => 'about',
					'title'  => 'About HyScribe',
					'href'   => admin_url( 'about.php' ),
				)
			);
			$bar->add_node(
				array(
					'parent' => 'hyscribe',
					'id'     => 'contribute',
					'title'  => 'Get Involved',
					'href'   => admin_url( 'contribute.php' ),
				)
			);
		}
		$bar->add_node(
			array(
				'parent' => 'hyscribe-external',
				'id'     => 'hyscribe-site',
				'title'  => 'HyScribe.org',
				'href'   => 'https://hyscribe.org/',
			)
		);
		$bar->add_node(
			array(
				'parent' => 'hyscribe-external',
				'id'     => 'documentation',
				'title'  => 'Documentation',
				'href'   => 'https://docs.hyscribe.com',
			)
		);
		$bar->add_node(
			array(
				'parent' => 'hyscribe-external',
				'id'     => 'feedback',
				'title'  => 'Report an Issue',
				'href'   => 'https://github.com/hyscaler/HyScribe/issues',
			)
		);
	},
	11
);
// The group of the external links, where core adds its secondary groups.
add_action(
	'admin_bar_menu',
	function ( $bar ) {
		$bar->add_group(
			array(
				'parent' => 'hyscribe',
				'id'     => 'hyscribe-external',
				'meta'   => array( 'class' => 'ab-sub-secondary' ),
			)
		);
	},
	200
);
// No links to the screens hs-admin answers 501 for (Add Theme, the site
// editor of a theme that does not run, a classic theme's block widgets
// editor, and the background and header screens of before the Customizer):
// the toolbar's nodes and the Appearance submenu's items, which the Themes
// screen's buttons are made from. reference/appearance records its own
// classic theme as one that waits for approval.
add_action(
	'admin_bar_menu',
	function ( $bar ) {
		foreach ( array( 'widgets', 'background', 'header' ) as $node ) {
			if ( 'widgets' !== $node || wp_use_widgets_block_editor() ) {
				$bar->remove_node( $node );
			}
		}
	},
	999
);
add_action(
	'admin_menu',
	function () {
		global $submenu;
		foreach ( $submenu['themes.php'] ?? array() as $at => $item ) {
			$stopped       = ! wp_get_theme()->exists() || 'hyscribe-classic-fixture' === get_template();
			$editor        = $stopped && str_starts_with( $item[2], 'site-editor.php' );
			$block_widgets = 'widgets.php' === $item[2] && wp_use_widgets_block_editor();
			if ( $editor || $block_widgets || in_array( $item[2], array( 'custom-header', 'custom-background' ), true ) ) {
				unset( $submenu['themes.php'][ $at ] );
			}
		}
		// Only the fixtures of the term screens and of the types' editor include
		// the taxonomy submenus.
		if ( get_option( 'ext_term_screens' ) || 'terms' === get_option( 'ext_screens' ) ) {
			return;
		}
		foreach ( $submenu as $parent => $items ) {
			foreach ( $items as $at => $item ) {
				if ( str_starts_with( $item[2], 'edit-tags.php?taxonomy=' ) && str_contains( $item[2], '&amp;post_type=' ) ) {
					unset( $submenu[ $parent ][ $at ] );
				}
			}
		}
	},
	999
);
// The Live Preview of a classic theme that is not active, which the
// Customizer answers 501 for.
add_filter(
	'wp_prepare_themes_for_js',
	function ( $themes ) {
		foreach ( $themes as $slug => $theme ) {
			if ( ! $theme['blockTheme'] && ! $theme['active'] ) {
				$themes[ $slug ]['actions']['customize'] = null;
			}
		}
		return $themes;
	}
);
function hyscribe_look_bar_style() {
	wp_add_inline_style(
		'admin-bar',
		sprintf(
			'#wpadminbar #wp-admin-bar-hyscribe>.ab-item{padding:0 1px 0 7px}#wpadminbar #wp-admin-bar-hyscribe .ab-icon:before{content:"";display:block;width:20px;height:20px;background:url(%s) center/20px no-repeat}@media screen and (max-width:782px){#wpadminbar li#wp-admin-bar-hyscribe{display:block}#wpadminbar #wp-admin-bar-hyscribe>.ab-item{padding:0 13px}#wpadminbar #wp-admin-bar-hyscribe .ab-icon:before{width:26px;height:26px;margin-top:10px;background-size:26px}}@media screen and (max-width:600px){#wpadminbar li#wp-admin-bar-hyscribe{display:none}}',
			esc_url( admin_url( 'images/hyscribe-mark-small.svg' ) )
		)
	);
}
add_action( 'admin_enqueue_scripts', 'hyscribe_look_bar_style' );
add_action( 'wp_enqueue_scripts', 'hyscribe_look_bar_style' );

// The block editors' publish panel draws the WordPress logo as an svg of class
// components-site-icon when the site has no Site Icon (an img of the icon
// otherwise): the mark is painted over it and the logo's path hidden, so the
// bundle stays as released. Printed after the bar's style, as the admin bar's.
add_action(
	'admin_enqueue_scripts',
	function () {
		if ( get_current_screen()->is_block_editor() ) {
			wp_add_inline_style(
				'admin-bar',
				sprintf( 'svg.components-site-icon{background:url(%s) center/36px no-repeat}svg.components-site-icon path{display:none}', esc_url( admin_url( 'images/hyscribe-mark.svg' ) ) )
			);
		}
	}
);

// Core's own strings (the default text domain) on admin and login screens
// name HyScribe; content, themes and plugins never pass through here.
const HYSCRIBE_LOOK_TEXT = array(
	'Thank you for creating with <a href="%s">WordPress</a>.' => 'Thank you for creating with HyScribe. HyScribe is developed and supported by <a href="https://hyscaler.com">HyScaler</a>.',
	'WordPress %1$s running %2$s theme.' => 'Running %2$s theme.',
	'<strong>At a Glance</strong> &mdash; Displays a summary of the content on your site and identifies which theme and version of WordPress you are using.' => '<strong>At a Glance</strong> &mdash; Displays a summary of the content on your site and identifies which theme you are using.',
	'WordPress Events and News' => 'Events and News',
	'<strong>WordPress Events and News</strong> &mdash; Upcoming events near you as well as the latest news from the official WordPress project and the <a href="%s">WordPress Planet</a>.' => '<strong>Events and News</strong> &mdash; Upcoming events near you as well as the latest news.',
	'There are no events scheduled near %1$s at the moment. Would you like to <a href="%2$s">organize a WordPress event</a>?' => 'There are no events scheduled near %1$s at the moment. Would you like to <a href="%2$s">organize an event</a>?',
	'There are no events scheduled near you at the moment. Would you like to <a href="%s">organize a WordPress event</a>?' => 'There are no events scheduled near you at the moment. Would you like to <a href="%s">organize an event</a>?',
	'There is a new kind of WordPress theme, called a block theme, that lets you build the site you&#8217;ve always wanted &#8212; with blocks and styles.' => 'There is a new kind of theme, called a block theme, that lets you build the site you&#8217;ve always wanted &#8212; with blocks and styles.',
	'When a comment contains any of these words in its content, author name, URL, email, IP address, or browser&#8217;s user agent string, it will be held in the <a href="edit-comments.php?comment_status=moderated">moderation queue</a>. One word or IP address per line. It will match inside words, so &#8220;press&#8221; will match &#8220;WordPress&#8221;.' => 'When a comment contains any of these words in its content, author name, URL, email, IP address, or browser&#8217;s user agent string, it will be held in the <a href="edit-comments.php?comment_status=moderated">moderation queue</a>. One word or IP address per line. It will match inside words, so &#8220;scribe&#8221; will match &#8220;HyScribe&#8221;.',
	'When a comment contains any of these words in its content, author name, URL, email, IP address, or browser&#8217;s user agent string, it will be put in the Trash. One word or IP address per line. It will match inside words, so &#8220;press&#8221; will match &#8220;WordPress&#8221;.' => 'When a comment contains any of these words in its content, author name, URL, email, IP address, or browser&#8217;s user agent string, it will be put in the Trash. One word or IP address per line. It will match inside words, so &#8220;scribe&#8221; will match &#8220;HyScribe&#8221;.',
	'In previous versions of WordPress, all importers were built-in. They have been turned into plugins since most people only use them once or infrequently.' => 'Importers are plugins, since most people only use them once or infrequently.',
	'This format, which is called WordPress eXtended RSS or WXR, will contain your posts, pages, comments, custom fields, categories, and tags.' => 'This format, which is called eXtended RSS or WXR, will contain your posts, pages, comments, custom fields, categories, and tags.',
	'If you would like to see more plugins to choose from, click on the &#8220;Add Plugin&#8221; button and you will be able to browse or search for additional plugins from the <a href="%s">WordPress Plugin Directory</a>. Plugins in the WordPress Plugin Directory are designed and developed by third parties, and are compatible with the license WordPress uses. Oh, and they are free!' => 'If you would like to see more plugins to choose from, click on the &#8220;Add Plugin&#8221; button and you will be able to browse or search for additional plugins from the <a href="%s">Plugin Directory</a>. Plugins in the Plugin Directory are designed and developed by third parties, and are compatible with the license HyScribe uses. Oh, and they are free!',
	'The Site Icon is what you see in browser tabs, bookmark bars, and within the WordPress mobile apps. It should be square and at least <strong>%1$s by %2$s</strong> pixels.' => 'The Site Icon is what you see in browser tabs, bookmark bars, and within mobile apps. It should be square and at least <strong>%1$s by %2$s</strong> pixels.',
	// Stored in the `settings_errors` transient, so kept as PHP writes it (ADR 0003).
	'The WordPress address you entered did not appear to be a valid URL. Please enter a valid URL.' => 'The WordPress address you entered did not appear to be a valid URL. Please enter a valid URL.',
);

add_filter(
	'gettext',
	function ( $translation, $text, $domain ) {
		if ( 'default' !== $domain || false === strpos( $translation, 'WordPress' ) ) {
			return $translation;
		}
		if ( ! is_admin() && 'wp-login.php' !== ( $GLOBALS['pagenow'] ?? '' ) ) {
			return $translation;
		}
		return HYSCRIBE_LOOK_TEXT[ $text ] ?? preg_replace( '/WordPress(?!\.org)/', 'HyScribe', $translation );
	},
	10,
	3
);

// The footer's version line names HyScribe's version; look.sh writes it in.
add_filter(
	'update_footer',
	function () {
		return 'HyScribe @HYSCRIBE_VERSION@';
	},
	11
);

// The mailto link asking for porting help, as hs-admin builds it: the subject
// names the host (and port) of the home URL, the body the home URL and
// HyScribe's version; RFC 6068 encoding, then the attribute escaped.
function hyscribe_look_porting_mailto() {
	$home    = home_url( '/' );
	$parts   = wp_parse_url( $home );
	$domain  = $parts['host'] . ( isset( $parts['port'] ) ? ':' . $parts['port'] : '' );
	$subject = 'Porting help for ' . $domain;
	$body    = "Site: $home\r\nHyScribe version: @HYSCRIBE_VERSION@\r\n\r\nWhat I need help with:\r\n";
	return 'mailto:contact@hyscribe.com?subject=' . rawurlencode( $subject ) . '&amp;body=' . rawurlencode( $body );
}

// The footer's contact sentence, after the HyScaler credit.
add_filter(
	'admin_footer_text',
	function ( $text ) {
		return str_replace(
			'</a>.</span>',
			sprintf( '</a>. Need help porting your site or plugins? <a href="%s">Contact us</a>.</span>', hyscribe_look_porting_mailto() ),
			$text
		);
	},
	1
);

// The welcome banner: the release notes of HyScribe's version in place of
// the About page, and the contact line under it, by rewriting what
// wp_welcome_panel() prints (it has no filter); then the scheme's colours and
// the mark in place of core's artwork, on the dashboard.
add_action(
	'welcome_panel',
	function () {
		ob_start();
	},
	0
);
add_action(
	'welcome_panel',
	function () {
		$html  = ob_get_clean();
		$about = esc_url( admin_url( 'about.php' ) );
		$html  = str_replace( '<a href="' . $about . '">', '<a href="https://github.com/hyscaler/HyScribe/releases/tag/v@HYSCRIBE_VERSION@">', $html );
		$html  = preg_replace( '/Learn more about the [^ ]+ version\./', 'Learn more about the @HYSCRIBE_VERSION@ version.', $html, 1 );
		$html  = str_replace(
			"</p>\n\t\t</div>\n\t</div>\n\t<div class=\"welcome-panel-column-container\">",
			sprintf(
				"</p>\n\t\t\t<p class=\"hyscribe-porting\">Trying HyScribe out? If you need help porting your custom themes or plugins, write to <a href=\"%s\">contact@hyscribe.com</a>.</p>\n\t\t</div>\n\t</div>\n\t<div class=\"welcome-panel-column-container\">",
				hyscribe_look_porting_mailto()
			),
			$html
		);
		echo $html;
	},
	100
);
add_action(
	'admin_enqueue_scripts',
	function () {
		if ( 'dashboard' === get_current_screen()->id ) {
			wp_add_inline_style(
				'admin-bar',
				sprintf(
					'.welcome-panel-header-wrap{background-color:#131b26;border-bottom:4px solid #1a5fd0}.welcome-panel-header-image{display:none}.welcome-panel-header{background:url(%s) no-repeat right 48px center/96px 96px;padding-right:192px}.welcome-panel-header p a{color:#7db2ff;text-decoration:underline}.welcome-panel-header p.hyscribe-porting{font-size:16px}.welcome-panel-column>svg rect{fill:#1a5fd0}@media screen and (max-width:600px){.welcome-panel-header{background-image:none;padding-right:32px}}',
					esc_url( admin_url( 'images/hyscribe-mark.svg' ) )
				)
			);
		}
	}
);

// Block descriptions core translates with their context, as the editor's
// server-side block definitions carry them.
const HYSCRIBE_LOOK_BLOCK_TEXT = array(
	'Use the classic WordPress editor.' => 'Use the classic editor.',
	'Insert additional custom elements with a WordPress shortcode.' => 'Insert additional custom elements with a shortcode.',
	'Displays a link to edit the comment in the WordPress Dashboard. This link is only visible to users with the edit comment capability.' => 'Displays a link to edit the comment in the Dashboard. This link is only visible to users with the edit comment capability.',
);

add_filter(
	'gettext_with_context',
	function ( $translation, $text, $context, $domain ) {
		if ( 'default' !== $domain || 'block description' !== $context || ! is_admin() ) {
			return $translation;
		}
		return HYSCRIBE_LOOK_BLOCK_TEXT[ $text ] ?? $translation;
	},
	10,
	4
);

// Strings of WordPress's script bundles, given to wp.i18n as the locale data
// WordPress prints for a script's translations, so the bundles stay as released.
const HYSCRIBE_LOOK_SCRIPT_TEXT = array(
	'wp-block-editor'  => array(
		'Patterns are available from the <Link>WordPress.org Pattern Directory</Link>, bundled in the active theme, or created by users on this site. Only patterns created on this site can be synced.' => 'Patterns are available from the <Link>Pattern Directory</Link>, bundled in the active theme, or created by users on this site. Only patterns created on this site can be synced.',
	),
	'wp-block-library' => array(
		'A WordPress Commenter'          => 'A Commenter',
		'Reply to A WordPress Commenter' => 'Reply to A Commenter',
		'Site Icons are what you see in browser tabs, bookmark bars, and within the WordPress mobile apps. To use a custom icon that is different from your site logo, use the <a>Site Icon settings</a>.' => 'Site Icons are what you see in browser tabs, bookmark bars, and within mobile apps. To use a custom icon that is different from your site logo, use the <a>Site Icon settings</a>.',
	),
	'wp-edit-post'     => array(
		'In the WordPress editor, each paragraph, image, or video is presented as a distinct “block” of content.' => 'In the editor, each paragraph, image, or video is presented as a distinct “block” of content.',
	),
	'wp-edit-site'     => array(
		'%1$s ‹ %2$s ‹ Editor — WordPress' => '%1$s ‹ %2$s ‹ Editor — HyScribe',
	),
);

add_filter(
	'pre_load_script_translations',
	function ( $translations, $file, $handle, $domain ) {
		if ( 'default' !== $domain || ! is_admin() || ! isset( HYSCRIBE_LOOK_SCRIPT_TEXT[ $handle ] ) ) {
			return $translations;
		}
		$messages = array( '' => array( 'domain' => 'messages' ) );
		foreach ( HYSCRIBE_LOOK_SCRIPT_TEXT[ $handle ] as $text => $translation ) {
			$messages[ $text ] = array( $translation );
		}
		return wp_json_encode( array( 'locale_data' => array( 'messages' => $messages ) ) );
	},
	10,
	4
);
