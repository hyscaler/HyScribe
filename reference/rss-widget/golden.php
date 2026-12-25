<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// Prints do_blocks() for the RSS widget in a legacy widget block (signed
// under the fixed salt `test-salt`), fetching from the test site
// reference/rss-widget/golden.sh serves as http://pages.test:8080. Lines are
//   option<TAB>name<TAB>hex(value)
//   case<TAB>name<TAB>role<TAB>flags<TAB>hex(markup)<TAB>hex(html)
// An option line holds from there to the end, or until the same name is set
// again; the role is visitor or admin (the user who may manage options);
// flags, comma separated, are html5 (navigation widgets in HTML5), mark (an
// rss_widget_feed_link callback that adds a comment), bare (one that makes
// the icon link nothing), xhtml (a navigation_widgets_format callback that
// answers xhtml), lazy-off (wp_lazy_loading_enabled answering false), keep
// (the feed cache of the case before is kept) or none. All is rolled back.

define( 'DISABLE_WP_CRON', true );
$_SERVER['HTTP_HOST'] = '127.0.0.1:8081';
require '/var/www/html/wp-load.php';

add_filter( 'salt', static fn() => 'test-salt' );
add_filter(
	'http_request_host_is_external',
	function ( $external, $host ) {
		return $external || 'pages.test' === $host;
	},
	10,
	2
);

$f = 'http://pages.test:8080/feed/';

function widget( $instance ) {
	$serialized = serialize( $instance );
	$attrs      = array(
		'idBase'   => 'rss',
		'instance' => array(
			'encoded' => base64_encode( $serialized ),
			'hash'    => wp_hash( $serialized ),
		),
	);
	return '<!-- wp:legacy-widget ' . wp_json_encode( $attrs ) . ' /-->';
}

global $wpdb;
$transients = "option_name LIKE '\\_site\\_transient\\_%feed\\_%'";

$all = array(
	'items'        => 10,
	'show_summary' => 1,
	'show_author'  => 1,
	'show_date'    => 1,
);

// array( name, instance, role, flags, options set before it ).
$cases = array(
	array( 'rss2', array( 'url' => "{$f}rss2.xml" ) ),
	array( 'rss2-cached', array( 'url' => "{$f}rss2.xml", 'items' => 2 ), 'visitor', 'keep' ),
	array( 'rss2-all', $all + array( 'url' => "{$f}rss2.xml", 'title' => 'My <b>feed</b> & more' ) ),
	array( 'rss2-two', array( 'url' => "{$f}rss2.xml", 'items' => 2, 'show_summary' => '1', 'show_author' => true ) ),
	array( 'atom-all', $all + array( 'url' => "{$f}atom.xml" ) ),
	array( 'many-default', array( 'url' => "{$f}many.xml", 'show_date' => 1 ) ),
	array( 'many-zero', array( 'url' => "{$f}many.xml", 'items' => 0 ) ),
	array( 'many-negative', array( 'url' => "{$f}many.xml", 'items' => -3 ) ),
	array( 'many-twenty', array( 'url' => "{$f}many.xml", 'items' => 20 ) ),
	array( 'many-over', array( 'url' => "{$f}many.xml", 'items' => 21 ) ),
	array( 'many-text', array( 'url' => "{$f}many.xml", 'items' => 'x' ) ),
	array( 'quotes', $all + array( 'url' => "{$f}quotes.xml" ) ),
	array( 'rss-quotes', $all + array( 'url' => "{$f}rss-quotes.xml" ) ),
	array( 'zero-title', array( 'url' => "{$f}rss2.xml", 'title' => '0', 'items' => 1 ) ),
	array( 'bad-title', array( 'url' => "{$f}rss2.xml", 'title' => "\xff", 'items' => 1 ) ),
	array( 'blank-title', array( 'url' => "{$f}rss2.xml", 'title' => ' ', 'items' => 1 ) ),
	array( 'junk-url', array( 'url' => " junk {$f}rss2.xml", 'items' => 1 ) ),
	array( 'upper-url', array( 'url' => "see HTTP://pages.test:8080/feed/rss2.xml", 'items' => 1 ) ),
	array( 'no-http', array( 'url' => 'ftp://pages.test:8080/feed/rss2.xml' ) ),
	array( 'zero-url', array( 'url' => '0' ) ),
	array( 'no-url', array( 'title' => 'Nothing' ) ),
	array( 'error-set', array( 'url' => "{$f}rss2.xml", 'error' => 'bad' ) ),
	array( 'error-zero', array( 'url' => "{$f}rss2.xml", 'error' => '0', 'items' => 1 ) ),
	array( 'own-home', array( 'url' => home_url( '/' ) ) ),
	array( 'own-site', array( 'url' => site_url() ) ),
	array( 'notfeed', array( 'url' => "{$f}notfeed.xml" ) ),
	array( 'notfeed-title', array( 'url' => "{$f}notfeed.xml", 'title' => 'Given' ), 'admin' ),
	array( 'notfeed-admin', array( 'url' => "{$f}notfeed.xml" ), 'admin' ),
	array( 'empty', array( 'url' => "{$f}empty.xml" ) ),
	array( 'page-admin', array( 'url' => "{$f}page.html" ), 'admin' ),
	array( 'broken-admin', array( 'url' => "{$f}broken.xml" ), 'admin' ),
	array( 'gone-admin', array( 'url' => "{$f}gone" ), 'admin' ),
	array( 'gone', array( 'url' => "{$f}gone" ) ),
	array( 'redirect', array( 'url' => "{$f}redirect", 'items' => 1 ) ),
	array( 'unresolved', array( 'url' => 'http://nowhere.example/feed' ) ),
	array( 'unresolved-admin', array( 'url' => 'http://nowhere.example/feed' ), 'admin' ),
	array( 'html5', array( 'url' => "{$f}rss2.xml", 'items' => 1 ), 'visitor', 'html5' ),
	array( 'html5-error', array( 'url' => "{$f}notfeed.xml" ), 'admin', 'html5' ),
	array( 'html5-blank', array( 'url' => "{$f}rss2.xml", 'title' => ' ', 'items' => 1 ), 'visitor', 'html5' ),
	array( 'html5-bad-title', array( 'url' => "{$f}rss2.xml", 'title' => "\xff", 'items' => 1 ), 'visitor', 'html5' ),
	array( 'html5-xhtml', array( 'url' => "{$f}rss2.xml", 'items' => 1 ), 'visitor', 'html5,xhtml' ),
	array( 'mark', array( 'url' => "{$f}rss2.xml", 'items' => 1 ), 'visitor', 'mark' ),
	array( 'bare', array( 'url' => "{$f}rss2.xml", 'items' => 1 ), 'visitor', 'bare' ),
	array( 'lazy-off', array( 'url' => "{$f}rss2.xml", 'items' => 1 ), 'visitor', 'lazy-off' ),
	array( 'dates-paris', $all + array( 'url' => "{$f}rss2.xml" ), 'visitor', 'none', array( 'timezone_string' => 'Europe/Paris', 'date_format' => 'D, d M Y H:i:s T e P I' ) ),
	array( 'dates-offset', $all + array( 'url' => "{$f}atom.xml" ), 'visitor', 'none', array( 'timezone_string' => '', 'gmt_offset' => '5.5', 'date_format' => 'j F Y, g:i a T P' ) ),
);

$wpdb->query( 'START TRANSACTION' );
wp_cache_flush();
foreach ( $cases as $case ) {
	list( $name, $instance ) = $case;
	$role    = $case[2] ?? 'visitor';
	$flags   = explode( ',', $case[3] ?? 'none' );
	$options = $case[4] ?? array();
	foreach ( $options as $option => $value ) {
		update_option( $option, $value );
		echo "option\t", $option, "\t", bin2hex( $value ), "\n";
	}
	if ( ! in_array( 'keep', $flags, true ) ) {
		$wpdb->query( "DELETE FROM $wpdb->options WHERE $transients" );
		wp_cache_flush();
	}
	wp_set_current_user( 'admin' === $role ? 1 : 0 );
	if ( in_array( 'html5', $flags, true ) ) {
		add_theme_support( 'html5', array( 'navigation-widgets' ) );
	}
	if ( in_array( 'xhtml', $flags, true ) ) {
		add_filter( 'navigation_widgets_format', static fn() => 'xhtml' );
	}
	if ( in_array( 'mark', $flags, true ) ) {
		add_filter( 'rss_widget_feed_link', static fn( $link, $instance ) => $link . '<!--feed-link:' . count( $instance ) . '-->', 10, 2 );
	}
	if ( in_array( 'bare', $flags, true ) ) {
		add_filter( 'rss_widget_feed_link', '__return_empty_string' );
	}
	if ( in_array( 'lazy-off', $flags, true ) ) {
		add_filter( 'wp_lazy_loading_enabled', '__return_false' );
	}
	$markup = widget( $instance );
	echo "case\t", $name, "\t", $role, "\t", implode( ',', $flags ), "\t", bin2hex( $markup ), "\t", bin2hex( do_blocks( $markup ) ), "\n";
	remove_all_filters( 'navigation_widgets_format' );
	remove_all_filters( 'rss_widget_feed_link' );
	remove_all_filters( 'wp_lazy_loading_enabled' );
	remove_theme_support( 'html5' );
}
$wpdb->query( 'ROLLBACK' );
