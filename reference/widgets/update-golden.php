<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// Prints the instance each core widget's update() makes of the cases of
// reference/widgets/update.list, handed in the environment, and the link an
// RSS widget keeps of a feed: the case's number, then the instance
// serialized and in hexadecimal, or `fatal` where PHP throws. Run in the
// PHP container of reference/default-install/php.sh; it writes nothing.
//   docker exec -i -e CASES="$(cat reference/widgets/update.list)" \
//     hyscribe-default-install-php php /dev/stdin < reference/widgets/update-golden.php \
//     > crates/hyscribe-rest/tests/golden/widget-update.tsv
error_reporting( 0 );
require '/var/www/html/wp-load.php';

wp_set_current_user( 1 );
$unfiltered = false;
add_filter(
	'user_has_cap',
	function ( $caps ) use ( &$unfiltered ) {
		$caps['unfiltered_html'] = (bool) $unfiltered;
		return $caps;
	},
	99
);
// The feed a case fetches, in place of the network.
$link = null;
add_filter(
	'pre_http_request',
	function () use ( &$link ) {
		if ( null === $link ) {
			return new WP_Error( 'http_request_failed', 'Refused <b>here</b>' );
		}
		$body = '<?xml version="1.0"?><rss version="2.0"><channel><title>Feed</title><link>' . $link . '</link><item><title>One</title></item></channel></rss>';
		return array(
			'headers'  => new WpOrg\Requests\Utility\CaseInsensitiveDictionary( array( 'content-type' => 'application/rss+xml' ) ),
			'body'     => $body,
			'response' => array( 'code' => 200, 'message' => 'OK' ),
			'cookies'  => array(),
			'filename' => null,
		);
	}
);
global $wpdb, $wp_widget_factory;
$wpdb->query( 'START TRANSACTION' );
$widgets = array();
foreach ( $wp_widget_factory->widgets as $widget ) {
	$widgets[ $widget->id_base ] = $widget;
}
foreach ( explode( "\n", trim( getenv( 'CASES' ) ) ) as $n => $line ) {
	if ( str_starts_with( $line, '#' ) ) {
		continue;
	}
	$case = explode( "\t", $line );
	if ( 'link' === $case[0] ) {
		$link   = $case[1];
		$stored = wp_widget_rss_process( array( 'url' => "http://pages.test/link-$n" ) )['link'];
		echo $n + 1, "\t", bin2hex( $stored ), "\n";
		continue;
	}
	list( $base, $unfiltered, $query, $old, $feed ) = $case;
	parse_str( $query, $sent );
	$link = 'ok' === $feed ? 'http://pages.test/' : null;
	try {
		$new = $widgets[ $base ]->update( $sent['fields'] ?? array(), json_decode( $old, true ) );
		$new = bin2hex( serialize( $new ) );
	} catch ( Throwable $thrown ) {
		$new = 'fatal';
	}
	echo $n + 1, "\t", $new, "\n";
}
$wpdb->query( 'ROLLBACK' );
