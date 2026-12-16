<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// Tools > Export as export.php runs it: the GET arguments of the download
// read as wp-admin/export.php reads them, then export_wp(). Run in the PHP
// container (WORDPRESS_DB_NAME names the fixture), read only.
//   php /dev/stdin xml <query>               the file export_wp() writes
//   php /dev/stdin ids <query> [state]       its post IDs, comma separated
//   php /dev/stdin language <query> [state]  its <language> text
// export_wp() declares functions, so one call is all a process makes. The
// state names what the locale filters answer: site=<locale> for WPLANG,
// user=<locale> for the administrator's own locale meta; several with commas.

define( 'WP_ADMIN', true );
error_reporting( E_ALL & ~E_WARNING & ~E_NOTICE & ~E_DEPRECATED );
require '/var/www/html/wp-load.php';
require_once ABSPATH . 'wp-admin/includes/export.php';
wp_set_current_user( 1 );

/** wp-admin/export.php's reading of the GET arguments, then export_wp(). */
function run_export( $query, $state ) {
	$_GET = array();
	parse_str( $query, $_GET );
	$_GET += array(
		'cat'                   => '',
		'post_author'           => '',
		'post_start_date'       => '',
		'post_end_date'         => '',
		'post_status'           => '',
		'page_author'           => '',
		'page_start_date'       => '',
		'page_end_date'         => '',
		'page_status'           => '',
		'attachment_start_date' => '',
		'attachment_end_date'   => '',
	);
	$args = array();
	if ( ! isset( $_GET['content'] ) || 'all' === $_GET['content'] ) {
		$args['content'] = 'all';
	} elseif ( 'posts' === $_GET['content'] ) {
		$args['content'] = 'post';
		if ( $_GET['cat'] ) {
			$args['category'] = (int) $_GET['cat'];
		}
		if ( $_GET['post_author'] ) {
			$args['author'] = (int) $_GET['post_author'];
		}
		if ( $_GET['post_start_date'] || $_GET['post_end_date'] ) {
			$args['start_date'] = $_GET['post_start_date'];
			$args['end_date']   = $_GET['post_end_date'];
		}
		if ( $_GET['post_status'] ) {
			$args['status'] = $_GET['post_status'];
		}
	} elseif ( 'pages' === $_GET['content'] ) {
		$args['content'] = 'page';
		if ( $_GET['page_author'] ) {
			$args['author'] = (int) $_GET['page_author'];
		}
		if ( $_GET['page_start_date'] || $_GET['page_end_date'] ) {
			$args['start_date'] = $_GET['page_start_date'];
			$args['end_date']   = $_GET['page_end_date'];
		}
		if ( $_GET['page_status'] ) {
			$args['status'] = $_GET['page_status'];
		}
	} elseif ( 'attachment' === $_GET['content'] ) {
		$args['content'] = 'attachment';
		if ( $_GET['attachment_start_date'] || $_GET['attachment_end_date'] ) {
			$args['start_date'] = $_GET['attachment_start_date'];
			$args['end_date']   = $_GET['attachment_end_date'];
		}
	} else {
		$args['content'] = $_GET['content'];
	}
	foreach ( array_filter( explode( ',', $state ) ) as $part ) {
		list( $kind, $locale ) = explode( '=', $part );
		if ( 'site' === $kind ) {
			// What get_locale() answers from the WPLANG option, which it has
			// read before this script can filter it.
			$GLOBALS['locale'] = $locale;
		} else {
			add_filter( 'get_user_metadata', static fn( $value, $id, $key ) => 'locale' === $key ? $locale : $value, 10, 3 );
		}
	}
	ob_start();
	export_wp( $args );
	return ob_get_clean();
}

$xml = run_export( $argv[2], $argv[3] ?? '' );
if ( 'ids' === $argv[1] ) {
	preg_match_all( '#<wp:post_id>(\d+)</wp:post_id>#', $xml, $found );
	echo implode( ',', $found[1] ), "\n";
} elseif ( 'language' === $argv[1] ) {
	preg_match( '#<language>(.*?)</language>#', $xml, $found );
	echo $found[1], "\n";
} else {
	echo $xml;
}
